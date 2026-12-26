//! How much memory is used, for `--memory` and `--share-menu`.

use super::helpers::{
    OtherApp, copy, in_maccy, look_at_board, make_maccy, origin, painting, press, press_in, resized, spin, titles,
    wait, wait_long, write, written,
};
use super::{ALERTS, FAILED, HELPER, IMPORTED, LATER, MACCY, REHEARSAL, maccy_history};
use crate::app::app;
use crate::maccy::End;
use crate::strings::tr;
use crate::{maccy, system};
use copylatch_core::maccy::Left;
use copylatch_core::{Arrangement, Look, PanelPosition, Query, Settings, uti};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSBitmapImageFileType, NSColor, NSEventModifierFlags, NSPasteboard, NSWorkspace};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSDictionary, NSRunLoop, NSString, ns_string};
use std::cell::Cell;
use std::ffi::c_void;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;

/// Memory promised in the README. Tests fail above these.
const MAX_IDLE_MB: f64 = 30.0;
const MAX_USED_MB: f64 = 40.0;
/// What the window to change a text may leave behind, closed for the fifteenth time.
const MAX_LEFT_MB: f64 = 3.0;
const MAX_GROWTH_MB: f64 = 0.5;
/// In 20 openings: 10 KB for each one. People open the panel all day.
const MAX_OPENING_GROWTH_MB: f64 = 0.2;
/// On top of what the usual panel takes while it is open.
const MAX_LARGE_MB: f64 = 25.0;
/// Of 56 and 86 MB. What `NSPasteboard` has read stays for as long as it can be pasted.
const MAX_LARGE_COPY_MB: f64 = 10.0;
/// Of both together.
const MAX_LARGE_COPY_GROWTH_MB: f64 = 2.0;
/// Reading in the app itself would take more than 100.
const MAX_READING_MB: f64 = 10.0;

/// Two steps of 2 MB, and a picture being drawn small.
const MAX_IMPORT_MB: f64 = 50.0;
/// Two clips of 30 MB, with the copies that SQLite makes to read one and to write the other.
const MAX_LARGE_IMPORT_MB: f64 = 200.0;
/// The main thread. Longer than this one notices.
const MAX_STOP_MS: f64 = 100.0;
/// With nothing more in use: what malloc has not given back yet.
const MAX_IMPORT_LEFT_MB: f64 = 5.0;

fn footprint() -> f64 {
    footprint_of(std::process::id() as i32)
}

fn footprint_of(pid: i32) -> f64 {
    // SAFETY: fills a plain struct, or leaves it empty if there is no such process.
    unsafe {
        let mut info: libc::rusage_info_v4 = std::mem::zeroed();
        libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut info).cast());
        info.ri_phys_footprint as f64 / 1_048_576.0
    }
}

/// What was allocated and not freed yet. The footprint also counts what the app has
/// given back and macOS has not taken yet, which goes up and down by several MB.
/// macOS may keep the pictures it draws in memory that it empties when it likes, so
/// that one does not count.
fn in_use() -> f64 {
    #[repr(C)]
    #[derive(Default)]
    struct Statistics {
        blocks: u32,
        in_use: usize,
        most: usize,
        reserved: usize,
    }
    unsafe extern "C" {
        fn malloc_zone_statistics(zone: *mut c_void, out: *mut Statistics);
        fn malloc_default_purgeable_zone() -> *mut c_void;
    }
    let (mut all, mut purgeable) = (Statistics::default(), Statistics::default());
    // SAFETY: fills plain structs. A null zone means "all zones".
    unsafe {
        malloc_zone_statistics(std::ptr::null_mut(), &mut all);
        malloc_zone_statistics(malloc_default_purgeable_zone(), &mut purgeable);
    }
    (all.in_use as f64 - purgeable.in_use as f64) / 1_048_576.0
}

/// What is left once the system has freed the last picture shown. That can take
/// it several seconds, and would look like growth.
fn settled(mtm: MainThreadMarker) -> f64 {
    let sample = |_| {
        spin(mtm, 0.1);
        footprint()
    };
    (0..80).map(sample).fold(f64::MAX, f64::min)
}

/// Asleep or locked. Then macOS never turns to the GPU, and never ends its
/// animations: every opening leaves a thread behind, which looks like growth.
fn display_asleep() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayIsAsleep(display: u32) -> u32;
        fn CGSessionCopyCurrentDictionary() -> *mut NSDictionary<NSString, AnyObject>;
    }
    // SAFETY: they only answer, the last one with a dictionary to release, or null.
    let (asleep, session) = unsafe {
        let asleep = CGDisplayIsAsleep(CGMainDisplayID()) != 0;
        (asleep, Retained::from_raw(CGSessionCopyCurrentDictionary()))
    };
    // The key is there only while the screen is locked.
    asleep || session.is_some_and(|s| s.objectForKey(ns_string!("CGSSessionScreenIsLocked")).is_some())
}

/// Opens and closes the real menu, on the screen. Nothing is chosen, and nothing sent.
/// Keep off the mouse: a click elsewhere, or on the menu, is not what it expects.
pub(super) fn share_menu(mtm: MainThreadMarker, board: &NSPasteboard) {
    const SECONDS: f64 = 1.5;
    /// With the menu in this process, the first one alone leaves 6 MB.
    const MAX_LEFT_MB: f64 = 3.0;
    let front = || NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier());
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Testo di prova")]]);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(1600, 1000, 1, NSBitmapImageFileType::PNG))]]);
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    REHEARSAL.set(("--shown", SECONDS));
    let cycle = |id: i64| {
        autoreleasepool(|_| app().open_panel(false));
        spin(mtm, 0.2);
        HELPER.store(0, Relaxed);
        let behind = front();
        let start = std::time::Instant::now();
        autoreleasepool(|_| app().share(id));
        let helper = || HELPER.load(Relaxed);
        let forward = wait(mtm, &|| helper() != 0 && front() == Some(helper() as i32));
        let ready = start.elapsed().as_millis();
        spin(mtm, SECONDS * 0.8);
        let (ours, theirs) = (footprint(), footprint_of(helper() as i32));
        let ended = wait(mtm, &|| app().shares().count() == 0);
        let back = wait(mtm, &|| front() == behind);
        println!("     in front after {ready} ms, {theirs:.1} MB, while we take {ours:.1} MB");
        [forward, ended, back]
    };
    // The panel alone fills a few caches the first times.
    for _ in 0..5 {
        autoreleasepool(|_| app().open_panel(false));
        spin(mtm, 0.2);
        autoreleasepool(|_| app().close_panel());
        spin(mtm, 0.1);
    }
    let before = settled(mtm);
    println!("     before the menu: {before:.1} MB");
    let mut rounds = vec![cycle(ids[0])];
    let once = settled(mtm);
    rounds.extend((1..5).map(|i| cycle(ids[i % ids.len()])));
    let after = settled(mtm);
    println!("     after opening it once: {once:.1} MB, five times: {after:.1} MB");
    check!("the menu comes to the front", rounds.iter().all(|r| r[0]));
    check!("its process quits once it is closed", rounds.iter().all(|r| r[1]));
    check!("the app behind it comes back", rounds.iter().all(|r| r[2]));
    check!(format!("it leaves less than {MAX_LEFT_MB} MB"), after - before < MAX_LEFT_MB);
}

/// Large copies from another app. Nothing of them may stay, although they are still on the
/// pasteboard.
pub(super) fn measure_large(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"piccola")]]);
    let (first, held) = (settled(mtm), in_use());
    for (kind, before) in [("large picture", Some(first)), ("large text", None)] {
        // Again for the second: what macOS keeps of the first can come and go meanwhile. If the
        // app itself kept something, it would be in use.
        let before = before.unwrap_or_else(|| settled(mtm));
        let other = OtherApp::copies(board, kind, 0.0, "");
        let count = app().store().usage().expect("usage").0;
        let mut most = 0.0f64;
        let start = std::time::Instant::now();
        app().check_pasteboard(origin("Preview"));
        let asked = start.elapsed().as_secs_f64() * 1000.0;
        while app().pending() > 0 && start.elapsed().as_secs() < 60 {
            most = most.max(footprint());
            spin(mtm, 0.01);
        }
        let took = start.elapsed().as_secs_f64();
        let after = settled(mtm);
        println!("     {kind}: {before:.1} MB before, {most:.1} MB at most, then {after:.1} MB, in {took:.1} s");
        println!("     the main thread took {asked:.1} ms to look at it");
        check!(format!("a {kind} is stored"), app().store().usage().expect("usage").0 == count + 1);
        check!(format!("and leaves no more than {MAX_LARGE_COPY_MB} MB behind"), after - before < MAX_LARGE_COPY_MB);
        drop(other);
        let growth = in_use() - held;
        println!("     in use: {held:.1} MB before both, {growth:.2} MB more now");
        check!(format!("and no more than {MAX_LARGE_COPY_GROWTH_MB} MB in use"), growth < MAX_LARGE_COPY_GROWTH_MB);
    }
}

/// Reads a queue of screenshots. The work is in another process: here only the image
/// goes by, and nothing may stay.
pub(super) fn measure_reading(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    let (white, black) = (NSColor::whiteColor(), NSColor::blackColor());
    for i in 0..16 {
        let lines: Vec<String> = (0..30).map(|n| format!("Riga {n} della schermata {i}, con del testo")).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        copy(mtm, board, "Safari", &[&[(uti::PNG, &written(2560, 1440, 26.0, Some(&white), &black, &lines))]]);
    }
    let found = || app().store().rows(&Query::parse("schermata"), None).expect("rows").len();
    let most = Cell::new(0.0f64);
    let read = |many: usize| {
        wait_long(mtm, &|| {
            most.set(most.get().max(footprint()));
            if found() < many {
                app().reader().read_others();
            }
            found() >= many && !app().reader().is_busy()
        })
    };
    let quiet = settled(mtm);
    app().reader().hold(false);
    let mut all = read(8);
    let held = in_use();
    let start = std::time::Instant::now();
    all &= read(16);
    let each = start.elapsed().as_secs_f64() / 8.0;
    let (growth, after) = (in_use() - held, settled(mtm));
    println!("     before reading: {quiet:.1} MB, while it reads: {:.1} MB at most, then: {after:.1} MB", most.get());
    println!("     in use: {held:.1} MB after 8 screenshots, and {growth:.2} MB more after 16");
    println!("     each one takes {each:.1} s");
    check!("a queue of images is read to the end", all && found() == 16);
    check!(format!("reading adds no more than {MAX_READING_MB} MB to the app"), most.get() - quiet < MAX_READING_MB);
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 8 readings"), growth < MAX_GROWTH_MB);
}

/// The history of Maccy: a thousand clips, a hundred of them Retina screenshots. Twice, and
/// what the second time adds would be there after every other.
pub(super) fn measure_import(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let mut sql = String::new();
    for i in 1..=1000usize {
        sql += &if i % 10 == 0 {
            // Unlike those of `measure`.
            let name = format!("{i}.png");
            let mut png = painting(2560, 1440, i as u32 / 10, NSBitmapImageFileType::PNG);
            // As large as a real one: noise after its end changes nothing of the picture.
            let mut noise = i as u64;
            png.extend((0..1_000_000).map(|_| {
                noise = noise.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (noise >> 56) as u8
            }));
            std::fs::write(dir.join(&name), &png).expect("written");
            in_maccy(i, i, "com.apple.Safari", "", "", uti::PNG, &format!("readfile('{name}')"))
        } else {
            let text = format!("Appunto numero {i}. {}", "Testo di prova abbastanza lungo. ".repeat(20));
            in_maccy(i, i, "com.apple.Notes", "", "Appunto", uti::TEXT, &text)
        };
    }
    make_maccy(dir, &sql);
    let megabytes = std::fs::metadata(maccy_history().expect("its place")).map_or(0, |m| m.len()) / 1_000_000;
    let (most, longest) = (Cell::new(0.0f64), Cell::new(0.0f64));
    let import = |clips: u64| {
        longest.set(0.0);
        app().store().clear().expect("cleared");
        app().store().release_memory();
        ALERTS.take();
        let start = std::time::Instant::now();
        let going = Arc::new(AtomicBool::new(true));
        // On a thread of its own, or what storing a step takes would not be seen.
        let highest = std::thread::spawn({
            let going = going.clone();
            move || {
                let mut highest = 0.0f64;
                while going.load(Relaxed) {
                    highest = highest.max(footprint());
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                highest
            }
        });
        app().imports().start(false);
        while app().imports().is_running() && start.elapsed().as_secs() < 120 {
            let turn = std::time::Instant::now();
            autoreleasepool(|_| {
                let until = NSDate::dateWithTimeIntervalSinceNow(0.001);
                // SAFETY: a constant of Foundation.
                NSRunLoop::currentRunLoop().runMode_beforeDate(unsafe { NSDefaultRunLoopMode }, &until);
            });
            longest.set(longest.get().max(turn.elapsed().as_secs_f64() * 1000.0));
        }
        let took = start.elapsed().as_secs_f64();
        going.store(false, Relaxed);
        most.set(highest.join().expect("measured"));
        spin(mtm, 0.5);
        let said = ALERTS.take();
        if said != [(tr().imported)(clips)] {
            println!("     told {said:?}");
        }
        (said == [(tr().imported)(clips)], took)
    };
    app().close_panel();
    // What macOS keeps for itself after the first pictures and the first alert is not of this.
    let outcome = maccy::Outcome { new: 1, left: Left::default(), end: End::Whole };
    autoreleasepool(|_| drop(maccy::alert(mtm, &outcome)));
    for i in 0..5u32 {
        let mut png = painting(2560, 1440, i, NSBitmapImageFileType::PNG);
        png.extend(i.to_le_bytes());
        copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
    }
    let quiet = settled(mtm);
    let (first, took) = import(1000);
    let (most_first, longest_first) = (most.get(), longest.get());
    let (held, after_one) = (in_use(), settled(mtm));
    let (second, took_again) = import(1000);
    let most_mb = most.get().max(most_first);
    // Something else on the same Mac can make one stop long, and that is only printed. The check
    // fails when both imports have one at or above the limit.
    let (longest_second, stop) = (longest.get(), longest.get().min(longest_first));
    let (growth, after) = (in_use() - held, settled(mtm));
    println!("     before an import: {quiet:.1} MB, during it: {most_mb:.1} MB at most");
    println!("     then: {after_one:.1} MB, and after another: {after:.1} MB, {growth:.2} MB more in use");
    println!("     1000 clips, {megabytes} MB, in {took:.1} s and {took_again:.1} s");
    println!("     longest stops: {longest_first:.0} ms and {longest_second:.0} ms");
    check!("a thousand clips are imported, twice", first && second);
    check!(format!("an import adds no more than {MAX_IMPORT_MB} MB"), most_mb - quiet < MAX_IMPORT_MB);
    check!(format!("and leaves less than {MAX_IMPORT_LEFT_MB} MB"), after - quiet < MAX_IMPORT_LEFT_MB);
    check!(format!("nor does what is in use grow over {MAX_GROWTH_MB} MB"), growth < MAX_GROWTH_MB);
    check!(format!("the main thread does not stop for {MAX_STOP_MS} ms in both"), stop < MAX_STOP_MS);

    // Four texts that are too large, and four that are nearly so.
    let large = |i: usize| {
        let half = if i <= 4 { 45_000_000 } else { 15_000_000 } + i;
        in_maccy(i, i, "com.apple.Notes", "", "", uti::TEXT, &format!("hex(zeroblob({half}))"))
    };
    make_maccy(dir, &(1..=8).map(large).collect::<String>());
    let (done, took) = import(4);
    let left = IMPORTED.take().map(|o| o.left.unwanted);
    let (most_mb, stop, after) = (most.get(), longest.get(), settled(mtm));
    println!("     large texts: {most_mb:.1} MB at most, then {after:.1} MB, in {took:.1} s, {stop:.0} ms at a time");
    check!("of eight large texts the four of 90 MB are left out", done && left == Some(4));
    check!(format!("and they add no more than {MAX_LARGE_IMPORT_MB} MB"), most_mb - quiet < MAX_LARGE_IMPORT_MB);
    check!(format!("nor leave more than {MAX_LARGE_COPY_MB} MB"), after - quiet < MAX_LARGE_COPY_MB);
    MACCY.set(None);
}

/// A thousand clips, a hundred of them Retina screenshots, then forty openings
/// and a large one.
pub(super) fn measure(mtm: MainThreadMarker, board: &NSPasteboard) {
    println!("     empty: {:.1} MB", footprint());
    for i in 0..1000u32 {
        if i % 10 == 0 {
            // Different pixels every time, or they would count as the same clip.
            let mut png = painting(2560, 1440, i / 10, NSBitmapImageFileType::PNG);
            png.extend(i.to_le_bytes());
            copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
        } else if i % 10 == 5 {
            // Half of them transparent.
            let color = if i % 20 == 5 { format!("#{:06X}", i * 5003) } else { format!("#{:06X}80", i * 5003) };
            copy(mtm, board, "Notes", &[&[(uti::TEXT, color.as_bytes())]]);
        } else {
            let text = format!("Appunto numero {i}. {}", "Testo di prova abbastanza lungo. ".repeat(20));
            copy(mtm, board, "Notes", &[&[(uti::TEXT, text.as_bytes())]]);
        }
    }
    check!("a thousand clips stored", app().store().usage().expect("usage").0 == 1000);
    spin(mtm, 0.5);
    system::trim_memory();
    let idle = footprint();
    println!("     with 1000 clips, never opened: {idle:.1} MB");

    // In the middle, so the room for the preview does not depend on the pointer.
    app().apply(Settings { position: copylatch_core::PanelPosition::Center, ..app().settings() });
    let mut opening = Vec::new();
    let pictures = Cell::new(true);
    let cycle = |opening: &mut Vec<f64>| {
        let t = std::time::Instant::now();
        autoreleasepool(|_| app().open_panel(false));
        opening.push(t.elapsed().as_secs_f64() * 1000.0);
        autoreleasepool(|_| {
            app().with_panel(|p| p.select_first());
            for _ in 0..12 {
                press(mtm, 121, "\u{F72D}", NSEventModifierFlags::empty());
            }
            // Ends on a picture, the heaviest thing to preview.
            for _ in 0..3 {
                press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
            }
        });
        autoreleasepool(|_| app().with_panel(|p| p.point_at(p.selected())));
        let shown = resized(mtm, true);
        // In a pool of its own: asked how large it is, AppKit would keep every picture to the end.
        let sharp = autoreleasepool(|_| app().with_panel(|p| p.preview()).flatten().is_some_and(|p| p.is_sharp()));
        pictures.set(pictures.get() && sharp && shown.is_some_and(|f| f.size.width > crate::preview::WIDTH));
        spin(mtm, 0.15);
        let open = footprint();
        autoreleasepool(|_| app().close_panel());
        spin(mtm, 0.15);
        open
    };
    let mut open = 0.0f64;
    let mut asleep = display_asleep();
    for _ in 0..10 {
        open = open.max(cycle(&mut opening));
    }
    let after_ten = settled(mtm);
    for _ in 0..10 {
        open = open.max(cycle(&mut opening));
    }
    // By now macOS has filled its own caches.
    let held = in_use();
    for _ in 0..20 {
        open = open.max(cycle(&mut opening));
    }
    let (after_forty, growth) = (settled(mtm), in_use() - held);
    // The clip on top is a text, and the tenth is a picture.
    let rows = app().store().rows(&Query::default(), None).expect("rows");
    let share = |i: usize| {
        autoreleasepool(|_| app().open_panel(false));
        spin(mtm, 0.05);
        autoreleasepool(|_| app().share(rows[i].id));
        wait(mtm, &|| app().shares().count() == 0)
    };
    let mut shared = 0;
    let mut five = || {
        shared += (1..=5).filter(|i| share(i * 2)).count();
        in_use()
    };
    // The pictures shown before go away one at a time, and would hide a growth.
    let (mut before, mut held_sharing) = (in_use(), five());
    let mut sharings = 5;
    while held_sharing < before - 0.1 && sharings < 60 {
        (before, held_sharing) = (held_sharing, five());
        sharings += 5;
    }
    five();
    let growth_sharing = five() - held_sharing;
    sharings += 10;
    let after_sharing = settled(mtm);
    asleep |= display_asleep();
    opening.sort_by(f64::total_cmp);
    println!("     panel open on a picture: {open:.1} MB at most");
    println!("     closed after 10 openings: {after_ten:.1} MB, after 40: {after_forty:.1} MB");
    println!("     in use: {held:.1} MB, and {growth:.2} MB more after 20 openings");
    println!("     opening takes {:.0} ms (median)", opening[opening.len() / 2]);
    println!(
        "     after sharing {sharings} clips: {after_sharing:.1} MB, {growth_sharing:.2} MB more in use in the last ten"
    );
    check!("a large picture was shown every time", pictures.get());
    check!("every clip was shared", shared == sharings);
    check!(format!("idle under {MAX_IDLE_MB} MB"), idle < MAX_IDLE_MB);
    check!(format!("under {MAX_USED_MB} MB after forty openings"), after_forty < MAX_USED_MB);
    choose_many(mtm, board, open);
    if asleep {
        return println!("skip: growth and large panels, which take a display that is on and not locked");
    }
    check!(format!("no growth over {MAX_OPENING_GROWTH_MB} MB in 20 openings"), growth < MAX_OPENING_GROWTH_MB);
    check!("nor in sharing 10 clips", growth_sharing < MAX_GROWTH_MB);

    let (found, typing) = search(mtm);
    println!("     with a search: {found:.1} MB, {typing:.1} ms for each letter");

    // Wide rows with something drawn in them would make macOS turn to the GPU.
    let large_text = Look { lines: 3, text_size: 150, ..Look::default() };
    for (name, width, look) in [("the widest panel", 10_000, Look::default()), ("large text", 900, large_text)] {
        let panel = Arrangement { width: Some(width), height: Some(900), ..Arrangement::default() };
        app().apply(Settings { panel, look, ..app().settings() });
        let large = cycle(&mut opening);
        println!("     {name}, on the same picture: {large:.1} MB");
        check!(format!("{name} takes no more than {MAX_LARGE_MB} MB over that"), large - open < MAX_LARGE_MB);
        let (found, typing) = search(mtm);
        println!("     {name}, with a search: {found:.1} MB, {typing:.1} ms for each letter");
        check!(format!("nor does a search in {name}"), found - open < MAX_LARGE_MB);
    }
    editors(mtm);
}

/// The window to change a text, on one that fills it.
fn editors(mtm: MainThreadMarker) {
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let (before, first) = (settled(mtm), in_use());
    let cycle = || {
        autoreleasepool(|_| {
            app().open_panel(false);
            app().with_panel(|p| p.type_text("numero 999"));
            press(mtm, 14, "e", NSEventModifierFlags::Command);
        });
        spin(mtm, 0.3);
        let open = footprint();
        autoreleasepool(|_| app().editors().iter().for_each(|e| e.window().close()));
        spin(mtm, 0.6);
        open
    };
    let mut open = (0..5).map(|_| cycle()).fold(0.0, f64::max);
    let held = in_use();
    open = (0..10).map(|_| cycle()).fold(open, f64::max);
    let (after, growth) = (settled(mtm), in_use() - held);
    // What it takes while it is open is not checked: macOS may turn to the GPU for a long
    // text, until the window closes.
    println!("     changing a text: {open:.1} MB, closed {after:.1} MB, before {before:.1} MB");
    // The rest of what was left is not ours: macOS has not taken it back yet.
    println!("     in use: {first:.1} MB before the fifteen, {:.2} MB more after them", in_use() - first);
    // Compared with what was in use before, which the large pictures have already raised.
    check!(format!("changing fifteen texts leaves less than {MAX_LEFT_MB} MB"), after - before < MAX_LEFT_MB);
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 10 texts ({growth:.2} MB)"), growth < MAX_GROWTH_MB);
    measure_new_texts(mtm);
    measure_names(mtm);
    measure_hidden(mtm);
}

/// The same window, with two places to write.
fn measure_new_texts(mtm: MainThreadMarker) {
    let cycle = |n: u32| {
        autoreleasepool(|_| {
            app().open_panel(false);
            press(mtm, 45, "n", NSEventModifierFlags::Command);
        });
        spin(mtm, 0.15);
        autoreleasepool(|_| {
            for e in app().editors().iter().filter(|e| !e.is_closed()) {
                e.text().setString(&NSString::from_str(&format!("Testo {n}")));
                e.window().close();
            }
        });
        spin(mtm, 0.6);
    };
    (0..5).for_each(cycle);
    let held = in_use();
    (5..15).for_each(cycle);
    settled(mtm);
    let growth = in_use() - held;
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 10 new texts ({growth:.2} MB)"), growth < MAX_GROWTH_MB);
}

/// Every name takes the keyboard from the search, and gives it back.
fn measure_names(mtm: MainThreadMarker) {
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let cycle = |n: u32| {
        autoreleasepool(|_| {
            app().open_panel(false);
            app().with_panel(|p| p.select_first());
            press(mtm, 15, "r", NSEventModifierFlags::Command);
            write(&format!("Nome {n}"));
            press(mtm, 36, "\r", NSEventModifierFlags::empty());
        });
        spin(mtm, 0.15);
        autoreleasepool(|_| app().close_panel());
        spin(mtm, 0.15);
    };
    // The pictures shown before go away one at a time, and would hide a growth.
    let mut written = 0;
    let mut five = || {
        (written..written + 5).for_each(cycle);
        written += 5;
        in_use()
    };
    let (mut before, mut held) = (in_use(), five());
    for _ in 0..12 {
        if held > before - 0.1 {
            break;
        }
        (before, held) = (held, five());
    }
    let steady = held > before - 0.1;
    five();
    let growth = five() - held;
    println!("     in use: {held:.1} MB, and {growth:.2} MB more after 10 names, {written} in all");
    check!("the last name is there", titles(&format!("nome {}", written - 1)).len() == 1);
    check!("the memory is steady before measuring names", steady);
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 10 names"), growth < MAX_GROWTH_MB);
}

/// Hidden clips are only in memory, and must not stay there.
fn measure_hidden(mtm: MainThreadMarker) {
    let (mut made, mut hidden, mut written) = (0, true, true);
    let mut twenty = || {
        for _ in 0..20 {
            made += 1;
            let key = format!("{}{made:0>8}aB3dE5fG7hJ9kL1mN2pQ4rS6tU8v", "ghp_");
            copy(mtm, app().board(), "Terminal", &[&[(uti::TEXT, key.as_bytes())]]);
        }
        let rows = app().store().rows(&Query::default(), None).expect("rows");
        hidden &= rows.iter().take(20).all(|r| app().store().is_hidden(r.id).expect("read"));
        LATER.fetch_add(11 * 60_000, Relaxed);
        autoreleasepool(|_| app().let_expired_go());
        wait(mtm, &|| app().deleted().is_empty());
        in_use()
    };
    twenty();
    let held = twenty();
    (0..3).for_each(|_| _ = twenty());
    let growth = twenty() - held;
    println!("     in use: {held:.1} MB, and {growth:.2} MB more after 80 hidden clips");
    check!("the keys are hidden", hidden);
    check!("all of them are gone", app().store().expired_hidden(i64::MAX).is_ok_and(|ids| ids.is_empty()));
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 80 hidden clips"), growth < MAX_GROWTH_MB);

    // Written by hand in a window, which keeps what it needs to undo it until it closes.
    let mut five = || {
        for _ in 0..5 {
            made += 1;
            let key = format!("{}{made:0>8}aB3dE5fG7hJ9kL1mN2pQ4rS6tU8v", "ghp_");
            autoreleasepool(|_| {
                app().open_panel(false);
                app().with_panel(|p| p.type_text("numero 999"));
                press(mtm, 14, "e", NSEventModifierFlags::Command);
                let e = app().editors().pop().expect("an editor");
                let text = e.text();
                // SAFETY: what the keyboard does, in place of all there is.
                let _: () = unsafe {
                    text.selectAll(None);
                    msg_send![&*text, insertText: &*NSString::from_str(&key), replacementRange: text.selectedRange()]
                };
                press_in(mtm, e.window(), 36, "\r", NSEventModifierFlags::Command);
            });
            spin(mtm, 0.6);
            written &= app().editors().is_empty() && titles("").iter().any(|t| t.ends_with("tU8v") && t.len() < 40);
            LATER.fetch_add(11 * 60_000, Relaxed);
            autoreleasepool(|_| app().let_expired_go());
        }
        in_use()
    };
    let held = five();
    five();
    let growth = five() - held;
    println!("     in use: {held:.1} MB, and {growth:.2} MB more after 10 keys written by hand");
    check!("the keys written by hand are hidden", written);
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 10 keys written by hand"), growth < MAX_GROWTH_MB);
}

/// All the thousand clips selected, and the hundred pictures copied together. `open` is
/// what the panel takes with one of them.
fn choose_many(mtm: MainThreadMarker, board: &NSPasteboard, open: f64) {
    let choose = |filter: usize, count: usize| {
        autoreleasepool(|_| {
            app().open_panel(false);
            app().with_panel(|p| p.set_filter(filter));
            app().with_panel(|p| p.select_first());
        });
        let t = std::time::Instant::now();
        (1..count).for_each(|_| autoreleasepool(|_| app().with_panel(|p| p.extend(true))).unwrap_or(()));
        let each = t.elapsed().as_secs_f64() * 1000.0 / count as f64;
        spin(mtm, 0.4);
        (app().with_panel(|p| p.chosen().len()) == Some(count), each)
    };
    let close = || {
        autoreleasepool(|_| app().close_panel());
        spin(mtm, 0.15);
    };
    let (mut all, mut each) = choose(0, 1000);
    let many = footprint();
    close();
    let held = in_use();
    for _ in 0..5 {
        let (whole, time) = choose(0, 1000);
        (all, each) = (all && whole, each.max(time));
        close();
    }
    let growth = in_use() - held;
    println!("     1000 clips selected: {many:.1} MB, {each:.1} ms for each one, {growth:.2} MB more after 5 times");
    check!("a thousand clips are selected", all);
    check!("they take no more than one", many - open < 5.0);
    check!("nor does selecting them leave anything behind", growth < MAX_GROWTH_MB);

    let (whole, _) = choose(2, 100);
    let t = std::time::Instant::now();
    press(mtm, 36, "\r", NSEventModifierFlags::empty());
    let time = t.elapsed().as_secs_f64() * 1000.0;
    let pasted = footprint();
    println!("     100 pictures copied together: {pasted:.1} MB, in {time:.0} ms");
    check!("a hundred pictures are copied", whole && board.pasteboardItems().is_some_and(|i| i.len() == 100));
    check!("without having them all in memory", pasted - open < 5.0);
    look_at_board(mtm, "Finder");

    // More than once: the first time macOS also gets ready to draw the numbers next to
    // the icon, and keeps that. On CI it also has about 1 MB that comes and goes. Something
    // left behind would be there every time: more after each 60 pictures, not only once.
    let left = || app().queue().left();
    let thirty = || {
        let (whole, _) = choose(2, 30);
        press(mtm, 36, "\r", NSEventModifierFlags::Option);
        spin(mtm, 0.15);
        let pasted = (0..30)
            .take_while(|_| {
                let before = left();
                app().set_pressing(1);
                let png = autoreleasepool(|_| board.dataForType(&NSString::from_str(uti::PNG)).map_or(0, |d| d.len()));
                png > 0 && wait(mtm, &|| left() < before)
            })
            .count();
        (whole && pasted == 30 && left() == 0, in_use())
    };
    let before = in_use();
    let rounds = [(); 5].map(|()| thirty());
    let after = footprint();
    let held = rounds.map(|(_, held)| held - before);
    let growth = held.windows(3).map(|w| w[2] - w[0]).fold(f64::INFINITY, f64::min);
    println!("     30 pictures pasted one by one: {after:.1} MB, and more in use after each time: {held:.2?}");
    check!("pictures are pasted one by one", rounds.iter().all(|(pasted, _)| *pasted));
    check!("each one only when it is asked for", growth < MAX_GROWTH_MB && after - open < 5.0);
    app().queue().stop();
}

/// Types two words that are many times in every text. Gives the memory with the
/// panel open on what they find, and the time a letter takes to be on the screen.
fn search(mtm: MainThreadMarker) -> (f64, f64) {
    autoreleasepool(|_| app().open_panel(false));
    let words = "testo prova";
    let mut typing: Vec<f64> = (1..=words.len())
        .map(|typed| {
            let t = std::time::Instant::now();
            autoreleasepool(|_| {
                app().with_panel(|p| p.type_text(&words[..typed]));
                app().with_panel(|p| p.windows().0.displayIfNeeded());
            });
            let took = t.elapsed().as_secs_f64() * 1000.0;
            spin(mtm, 0.05);
            took
        })
        .collect();
    spin(mtm, 0.5);
    let open = footprint();
    autoreleasepool(|_| app().close_panel());
    spin(mtm, 0.15);
    typing.sort_by(f64::total_cmp);
    (open, typing[typing.len() / 2])
}
