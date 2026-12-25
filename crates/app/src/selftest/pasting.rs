//! Pasting in the right window, one by one, and sharing.

use super::helpers::{
    Item, copy, find, items, key_event, look_at_board, meddle, newest, painting, press, spin, titles, unpin_all, wait,
};
use super::{FAILED, FRONT, HELPER, PRESSED, QUIT, REFUSES, REHEARSAL};
use crate::app::app;
use crate::share::Contents;
use crate::strings::tr;
use crate::system;
use copylatch_core::{PanelPosition, Query, Settings, uti};
use objc2::MainThreadMarker;
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::{
    NSApplication, NSBitmapImageFileType, NSButton, NSEventModifierFlags, NSPasteboard, NSPasteboardItem, NSWindow,
};
use objc2_foundation::NSString;
use std::cell::Cell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

// MARK: Pasting

/// ⌘V comes a moment after a clip is chosen, and is only for the app it was chosen in.
pub(super) fn aiming(mtm: MainThreadMarker, board: &NSPasteboard) {
    let none = NSEventModifierFlags::empty();
    let read = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string()).unwrap_or_default();
    app().clear();
    ["uno", "due", "tre"].iter().for_each(|t| copy(mtm, board, "Notes", &[&[(uti::TEXT, t.as_bytes())]]));
    let sounding = |name: &str| {
        let sound_name = name.into();
        app().apply(Settings { paste_directly: true, sound: true, sound_name, ..Settings::default() });
    };
    // The last one heard is not the one of a copy.
    sounding("dot");
    app().play_sound();
    sounding("glass");
    // The loop does not turn here, so ⌘V waits however slow the Mac is.
    let send_at_once = |window: Retained<NSWindow>, code: u16, chars: &str, flags| {
        let event = key_event(&window, code, chars, flags, false).expect("a key");
        autoreleasepool(|_| window.sendEvent(&event));
    };
    let at_once = |code: u16, chars: &str, flags| {
        send_at_once(app().with_panel(|p| p.windows().0).expect("a panel"), code, chars, flags);
    };
    let choose = |flags| {
        autoreleasepool(|_| app().open_panel(false));
        app().with_panel(|p| p.select_first());
        press(mtm, 125, "\u{F701}", none);
        at_once(36, "\r", flags);
    };
    // Whether ⌘V was pressed, with this app in front by then.
    let pressed = |then: i32| {
        PRESSED.set(0);
        let waiting = app().is_pasting();
        FRONT.set(Some(then).filter(|pid| *pid != 0));
        assert!(waiting && wait(mtm, &|| !app().is_pasting()), "a clip was chosen");
        PRESSED.get()
    };

    FRONT.set(Some(1));
    choose(none);
    check!("⌘V is pressed in the app that was in front", pressed(1) == 1 && read() == "due");
    check!("which makes no sound", app().last_sound() == Some("dot"));
    choose(none);
    check!("not if another one has come in front since then", pressed(2) == 0);
    check!(
        "the clip is there to be pasted, and heard as a copy",
        read() == "tre" && app().last_sound() == Some("glass")
    );
    choose(none);
    check!("the next one is for the new app", pressed(2) == 1 && read() == "due");

    FRONT.set(None);
    choose(none);
    check!("nor if nobody knows who is in front, not even both times", pressed(0) == 0 && read() == "tre");
    FRONT.set(Some(2));

    // Quicker than ⌘V. It is not lost: the panel stays, to choose it again.
    let id = newest();
    assert!(app().use_clip(id, false, true), "a clip to paste");
    let (first, beeps) = (read(), app().beeps());
    FRONT.set(Some(3));
    let is_open = || app().with_panel(|_| ()).is_some();
    // The second clip of the list, alone or with the third.
    let refused = [none, NSEventModifierFlags::Command, NSEventModifierFlags::Option].into_iter().all(|flags| {
        autoreleasepool(|_| app().open_panel(false));
        app().with_panel(|p| p.select_first());
        at_once(125, "\u{F701}", none);
        if flags == NSEventModifierFlags::Option {
            at_once(125, "\u{F701}", NSEventModifierFlags::Shift);
        }
        at_once(36, "\r", flags);
        is_open() && read() == first && app().is_pasting()
    });
    check!("nothing takes the place of what is about to be pasted", refused && app().beeps() == beeps + 3);
    check!("which is not pasted in the app of the second choice", pressed(3) == 0 && read() == first);
    at_once(36, "\r", none);
    check!("then the second one can be chosen", !is_open() && pressed(3) == 1 && read() != first);

    crate::voice::heard::listen(true);
    let said = |then: i32| {
        crate::voice::heard::take();
        let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
        app().use_clips(&ids[..2], false, true);
        let before = crate::voice::heard::take();
        pressed(then);
        (before, crate::voice::heard::take())
    };
    let words = |done: &str| vec![format!("{done}, {}", (tr().found)(2))];
    check!("pasting is said once, while there is a window to say it from", said(3) == (words(tr().did_paste), vec![]));
    check!("and corrected if nothing was pasted", said(2) == (words(tr().did_paste), words(tr().did_copy)));
    crate::voice::heard::listen(false);

    let edit = || {
        autoreleasepool(|_| app().open_panel(false));
        app().edit(newest());
        app().editors().into_iter().rfind(|e| !e.is_closed()).expect("a text to change")
    };
    let use_text = |text: &str| {
        let e = edit();
        e.text().setString(&NSString::from_str(text));
        e.text().didChangeText();
        send_at_once(e.window(), 36, "\r", NSEventModifierFlags::Command);
    };
    use_text("cambiato");
    check!("the same goes for a text that was changed", pressed(3) == 0 && read() == "cambiato");
    use_text("cambiato ancora");
    check!("which is pasted where it was written", pressed(3) == 1 && read() == "cambiato ancora");

    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    app().use_clips(&ids[..2], false, true);
    check!("for several clips together", pressed(4) == 0 && read() == "cambiato ancora\ncambiato");
    app().use_in_turn(&ids[..2], false, true);
    let held = pressed(5) == 0;
    check!("and for those one by one, which all wait", held && app().queue().left() == 2);
    app().queue().stop();

    // Quitting waits for ⌘V, also when there is none.
    use_text("prima di uscire");
    QUIT.set(false);
    PRESSED.set(0);
    FRONT.set(Some(6));
    NSApplication::sharedApplication(mtm).terminate(None);
    check!("quitting does not wait for ever", PRESSED.get() == 0 && wait(mtm, &|| QUIT.take()));
    FRONT.set(Some(1));
    app().apply(Settings::default());
    app().clear();
    spin(mtm, 0.6);
}

/// Several clips, pasted one by one.
pub(super) fn in_turn(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let none = NSEventModifierFlags::empty();
    let (command, option) = (NSEventModifierFlags::Command, NSEventModifierFlags::Option);
    let shift = NSEventModifierFlags::Shift;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let is_open = || app().with_panel(|_| ()).is_some();
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    let open = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let choose = |title: &str| {
        let nth = titles("").iter().position(|t| t == title).expect("a clip");
        app().with_panel(|p| {
            let row = (0..1000).filter(|r| p.is_clip(*r)).nth(nth).expect("a row");
            p.click(row, command);
        });
    };
    // Chooses these clips, and begins to paste them one by one.
    let start = |all: &[&str], flags| {
        open();
        all.iter().for_each(|t| choose(t));
        press(mtm, 36, "\r", option | flags);
        spin(mtm, 0.05);
    };
    let left = || app().queue().left();
    let offers = |kind: &str| crate::pasteboard::types(board).iter().any(|t| t == kind);
    let temporary = || offers("org.nspasteboard.TransientType");
    // An app reads the pasteboard: by itself, or because somebody pastes.
    let read = |kind: &str| {
        let data = autoreleasepool(|_| board.dataForType(&NSString::from_str(kind)).map(|d| d.to_vec()));
        data.unwrap_or_default()
    };
    let paste = |kind: &str| {
        let before = left();
        app().set_pressing(1);
        let got = read(kind);
        // After the last one there is nothing to wait for.
        if before == 0 {
            spin(mtm, 0.2);
        } else {
            wait(mtm, &|| left() < before);
        }
        got
    };
    let paste_all =
        |n: usize| (0..n).map(|_| String::from_utf8_lossy(&paste(uti::TEXT)).into_owned()).collect::<Vec<_>>();

    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    ["uno", "due", "tre", "quattro"].into_iter().for_each(text);
    open();
    let usual = footer();
    let before = titles("");
    start(&["uno", "due", "tre"], none);
    check!("option-return closes the panel, with three to paste", !is_open() && left() == 3);
    check!("the pasteboard says that it is only for a moment", temporary());
    open();
    check!("the panel says how many are left", footer() == (tr().still_to_paste)(3));
    app().close_panel();
    check!("each paste gives the next one", paste_all(3) == ["uno", "due", "tre"] && left() == 0);
    check!("without sounds it ends in silence", app().last_sound() != Some("done"));
    check!("the last one can be pasted again", paste_all(1) == ["tre"]);
    look_at_board(mtm, "Notes");
    check!("they are used like any other clip", titles("")[..3] == ["tre", "due", "uno"]);
    check!("and nothing is saved twice", titles("").len() == before.len());
    open();
    check!("the footer is the usual one again", footer() == usual);
    // Also where macOS puts off all other timers, as on GitHub's machines.
    use std::time::Instant;
    thread_local! { static RANG: Cell<Option<Instant>> = const { Cell::new(None) }; }
    extern "C" fn ring(_: *mut c_void) {
        RANG.set(Some(Instant::now()));
    }
    let alarm = system::Alarm::new(ring);
    let mut late = [0; 5].map(|_| {
        let start = Instant::now();
        alarm.set(0.05);
        spin(mtm, 0.12);
        RANG.take().map_or(1.0, |r| (r - start).as_secs_f64() - 0.05)
    });
    late.sort_by(f64::total_cmp);
    check!("the next clip is never late", (0.0..0.015).contains(&late[2]));

    let id = |t: &str| app().store().rows(&Query::parse(t), None).expect("rows")[0].id;

    // Who only looks at the pasteboard.
    start(&["uno", "due"], none);
    let looks = |n: usize| {
        (0..n).all(|_| {
            let before = board.changeCount();
            read(uti::TEXT) == b"uno" && wait(mtm, &|| board.changeCount() > before) && left() == 2
        })
    };
    check!("a look is not a paste", looks(3) && paste_all(1) == ["uno"] && left() == 1);
    check!("the number next to the icon keeps its room", app().queue().begun() == 2 && left() == 1);
    app().set_pressing(0);
    [0; 4].iter().for_each(|_| {
        read(uti::TEXT);
        spin(mtm, 0.2);
    });
    let count = board.changeCount();
    read(uti::TEXT);
    spin(mtm, 0.2);
    check!("whoever reads all that is copied is left alone", board.changeCount() == count && left() == 1);
    check!("and the clip is still there", read(uti::TEXT) == b"due");

    // The end is heard, because nobody is looking at the number next to the icon.
    let sounds = |sound| app().apply(Settings { sound, sound_name: "glass".into(), ..app().settings() });
    sounds(true);
    start(&["uno", "due"], none);
    check!("the first one sounds like a copy", app().last_sound() == Some("glass"));
    check!("one in the middle is silent", paste_all(1) == ["uno"] && app().last_sound() == Some("glass"));
    check!("the last one has a sound of its own", paste_all(1) == ["due"] && app().last_sound() == Some("done"));
    app().play_sound();
    check!("heard once", paste_all(1) == ["due"] && app().last_sound() == Some("glass"));
    start(&["uno", "due"], none);
    app().queue().stop();
    check!("stopped by hand it ends in silence", left() == 0 && app().last_sound() == Some("glass"));
    start(&["uno", "due"], none);
    app().delete(&[id("due")]);
    app().queue().forget(&[id("uno")]);
    check!("and so when they are deleted", left() == 0 && app().last_sound() == Some("glass"));
    ["uno", "due"].into_iter().for_each(text);
    start(&["uno", "due"], none);
    REFUSES.set(1);
    let first = paste_all(1) == ["uno"];
    let refused = REFUSES.replace(0) == 0;
    check!("and when macOS refuses the last one", {
        first && refused && left() == 0 && app().last_sound() == Some("glass")
    });
    sounds(false);

    // What ends it.
    start(&["uno", "due", "tre"], none);
    let menu = app().icon_menu();
    check!("the menu of the icon can stop it", items(&menu)[0].0 == tr().stop_one_by_one);
    open();
    let gear = items(&app().gear_menu());
    check!("and the one of the gear, next to where it is said", {
        gear[0].0 == tr().stop_one_by_one && gear[1].0.is_empty() && gear[2].0 == tr().new_text
    });
    app().close_panel();
    paste(uti::TEXT);
    menu.performActionForItemAtIndex(0);
    check!("the next one stays there for good", left() == 0 && !temporary() && read(uti::TEXT) == b"due");
    check!("and the menu is the usual one", items(&app().icon_menu())[0].0 == tr().new_text);
    check!("also in the panel", items(&app().gear_menu())[0].0 == tr().new_text);
    start(&["uno", "due", "tre"], none);
    paste(uti::TEXT);
    text("copiato intanto");
    check!("another copy ends it", left() == 0 && titles("")[0] == "copiato intanto");
    start(&["uno", "due", "tre"], none);
    app().use_clip(id("quattro"), false, true);
    check!("and so does another clip", left() == 0 && !temporary() && read(uti::TEXT) == b"quattro");

    // macOS does not take one. It is not as if it was gone: what comes after it would be
    // pasted in its place.
    let stops = |what: &dyn Fn()| {
        start(&["uno", "due", "tre"], none);
        let beeps = app().beeps();
        REFUSES.set(1);
        what();
        spin(mtm, 0.2);
        let refused = REFUSES.replace(0) == 0;
        refused && left() == 0 && app().beeps() == beeps + 1 && read(uti::TEXT).is_empty()
    };
    check!("the next one, refused by macOS, ends it with a beep", stops(&|| assert!(paste(uti::TEXT) == b"uno")));
    let looks = || {
        app().set_pressing(0);
        read(uti::TEXT);
    };
    check!("and so does the same one after a look", stops(&looks));
    check!("or after deleting the one whose turn it was", stops(&|| app().delete(&[id("uno")])));
    text("uno");
    // The history cannot be read for a while, which is not the same as a clip that is gone.
    let unreadable = |what: &dyn Fn()| {
        start(&["uno", "due", "tre"], none);
        let beeps = app().beeps();
        what();
        meddle(dir, "ALTER TABLE reps RENAME TO away");
        spin(mtm, 0.3);
        meddle(dir, "ALTER TABLE away RENAME TO reps");
        left() == 0 && app().beeps() == beeps + 1 && read(uti::TEXT).is_empty()
    };
    let pastes = || {
        app().set_pressing(1);
        read(uti::TEXT);
    };
    check!("one that cannot be read ends it with a beep too", unreadable(&pastes));
    check!("also after a look", unreadable(&looks));
    start(&["uno", "due", "tre"], none);
    let beeps = app().beeps();
    meddle(dir, "ALTER TABLE reps RENAME TO away");
    app().set_pressing(1);
    let nothing = read(uti::TEXT).is_empty();
    meddle(dir, "ALTER TABLE away RENAME TO reps");
    spin(mtm, 0.3);
    check!("or when an app asks for it", nothing && left() == 0 && app().beeps() == beeps + 1);
    // Gone while an app was only having a look, as the oldest ones may be.
    start(&["uno", "due", "tre"], none);
    looks();
    meddle(dir, &format!("PRAGMA foreign_keys = ON; DELETE FROM clips WHERE id = {}", id("uno")));
    spin(mtm, 0.3);
    check!("one that is gone after a look is skipped", left() == 2 && paste_all(2) == ["due", "tre"]);
    text("uno");

    // Deleted while they wait.
    let again = || ["uno", "due", "tre"].into_iter().for_each(text);
    start(&["uno", "due", "tre"], none);
    app().delete(&[id("due")]);
    check!("one that is deleted is skipped", left() == 2 && paste_all(2) == ["uno", "tre"]);
    again();
    start(&["uno", "due", "tre"], none);
    app().delete(&[id("uno"), id("due")]);
    check!("also when it is its turn", left() == 1 && paste_all(1) == ["tre"] && left() == 0);
    again();
    start(&["uno", "due"], none);
    app().delete(&[id("uno"), id("due")]);
    check!("with all of them gone it ends", left() == 0 && !temporary() && read(uti::TEXT) == b"uno");
    again();

    // The other ways to begin.
    start(&["due"], none);
    check!("one alone is an ordinary clip", left() == 0 && !temporary() && read(uti::TEXT) == b"due");
    open();
    ["uno", "due"].into_iter().for_each(choose);
    app().with_panel(|p| p.update_preview());
    let side = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("the preview");
    let button = find::<NSButton>(&side).into_iter().find(|b| b.title().to_string() == tr().one_by_one);
    // SAFETY: a click with no sender is allowed.
    unsafe { button.expect("a button").performClick(None) };
    spin(mtm, 0.05);
    check!("the button in the preview begins too", !is_open() && paste_all(2) == ["uno", "due"] && left() == 0);
    app().apply(Settings { paste_directly: true, ..app().settings() });
    let pastes = app().times_pasted();
    start(&["uno", "due"], none);
    check!("the first is pasted right away, if chosen so", app().times_pasted() == pastes + 1 && left() == 2);
    start(&["uno", "due"], command);
    check!("but not with command", app().times_pasted() == pastes + 1 && paste_all(2) == ["uno", "due"]);
    app().apply(Settings { paste_directly: false, ..app().settings() });

    // Whatever they are.
    copy(mtm, board, "Mail", &[&[(uti::TEXT, b"grassetto"), (uti::HTML, b"<b>grassetto</b>")]]);
    let urls = ["file:///tmp/a.pdf", "file:///tmp/b.pdf"];
    let files = urls.map(|f| [(uti::FILE_URL, f.as_bytes())]);
    copy(mtm, board, "Finder", &files.each_ref().map(|f| &f[..]));
    let png = painting(300, 200, 3, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Preview", &[&[(uti::PNG, &png)]]);
    let picture = titles("")[0].clone();
    let several = titles("")[1].clone();
    start(&[&picture, "grassetto", &several, "uno"], none);
    check!("texts, pictures and files wait together", left() == 4 && offers(uti::PNG) && !offers(uti::TEXT));
    check!("a picture is pasted whole", paste(uti::PNG) == png);
    check!("a formatted text keeps its formats", paste(uti::HTML) == b"<b>grassetto</b>");
    app().set_pressing(1);
    let items = board.pasteboardItems().map(|i| i.to_vec()).unwrap_or_default();
    let url = |i: &Retained<NSPasteboardItem>| i.stringForType(&NSString::from_str(uti::FILE_URL));
    let given: Vec<String> = items.iter().filter_map(url).map(|u| u.to_string()).collect();
    check!("files copied together stay together", given == urls);
    spin(mtm, 0.2);
    check!("and count as one", left() == 1 && paste_all(1) == ["uno"]);
    start(&["grassetto", "uno"], none);
    let slow = paste(uti::HTML) == b"<b>grassetto</b>" && left() == 1 && read(uti::TEXT) == b"grassetto";
    check!("an app that is slow to paste one gets nothing of the next", slow);
    spin(mtm, 0.2);
    check!("which is still to be pasted", left() == 1 && paste_all(1) == ["uno"] && left() == 0);
    // Pressed three times at once: the app was busy, and does the other two later.
    start(&["uno", "due", "tre", "quattro"], none);
    app().set_pressing(3);
    let read_all = |n: usize| {
        let one = || {
            let (before, got) = (left(), read(uti::TEXT));
            wait(mtm, &|| left() < before);
            String::from_utf8_lossy(&got).into_owned()
        };
        (0..n).map(|_| one()).collect::<Vec<_>>()
    };
    check!("an app that is behind gets one for each time", read_all(3) == ["uno", "due", "tre"] && left() == 1);
    let more = read(uti::TEXT);
    spin(mtm, 0.2);
    check!("and no more than that", more == b"tre" && left() == 1 && paste_all(1) == ["quattro"]);
    start(&["grassetto", "uno"], shift);
    check!("with shift they are plain", !offers(uti::HTML) && paste_all(2) == ["grassetto", "uno"]);
    app().close_panel();
    spin(mtm, 0.05);
    app().apply(Settings::default());
}

// MARK: Sharing

fn running(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    pid != 0 && unsafe { libc::kill(pid as i32, 0) } == 0
}

/// What would be shared, and the process that shares it, without its menu.
pub(super) fn sharing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    app().store().clear().expect("cleared");
    let shared = |items: &[Item]| {
        copy(mtm, board, "Notes", items);
        let id = newest();
        let clip = app().store().clip(id).expect("clip").expect("exists");
        app().can_share(&clip).then(|| app().to_share(id))
    };
    let text = Contents::Text("Nota da\ncondividere".into());
    check!("a text is shared as it is", shared(&[&[(uti::TEXT, b"Nota da\ncondividere")]]) == Some(Some(text)));
    let link = Contents::Link("https://example.com/a".into());
    check!("a link as an address", shared(&[&[(uti::TEXT, b"https://example.com/a ")]]) == Some(Some(link)));
    check!("only formatting is not offered", shared(&[&[(uti::HTML, b"<b>Solo HTML</b>")]]).is_none());

    let [one, two] = [1, 2].map(|seed| painting(64, 48, seed, NSBitmapImageFileType::PNG));
    let pictures = shared(&[&[(uti::PNG, &one)], &[(uti::PNG, &two)]]);
    let pictures = match pictures {
        Some(Some(Contents::Files(f))) => f,
        _ => Vec::new(),
    };
    let read: Vec<_> = pictures.iter().filter_map(|f| std::fs::read(f).ok()).collect();
    check!("every picture of a clip as a file", read == [one, two]);

    let paths = ["Relazione finale.txt", "bozza.txt"].map(|n| dir.join(n));
    paths.iter().for_each(|p| std::fs::write(p, "testo").expect("sample file"));
    let urls = paths.each_ref().map(|p| format!("file://{}", p.display()).replace(' ', "%20"));
    let files: [Item; 2] = [&[(uti::FILE_URL, urls[0].as_bytes())], &[(uti::FILE_URL, urls[1].as_bytes())]];
    check!("every file of a clip", shared(&files) == Some(Some(Contents::Files(paths.to_vec()))));
    std::fs::remove_file(&paths[0]).expect("deleted");
    let left = Contents::Files(vec![paths[1].clone()]);
    check!("without the ones that are gone", app().to_share(newest()) == Some(left));
    std::fs::remove_file(&paths[1]).expect("deleted");
    check!("and nothing when they all are", app().to_share(newest()).is_none());
    app().open_panel(false);
    app().share(newest());
    check!("then no menu opens", app().shares().count() == 0 && app().with_panel(|_| ()).is_none());

    // A process that shows nothing, for a second.
    shared(&[&[(uti::PNG, &painting(80, 60, 3, NSBitmapImageFileType::PNG))]]);
    let id = newest();
    let files = || app().image_files(id, 0);
    let exists = |f: &[PathBuf]| !f.is_empty() && f.iter().all(|f| f.exists());
    REHEARSAL.set(("--hidden", 1.0));
    HELPER.store(0, Relaxed);
    app().open_panel(false);
    app().share(id);
    check!("sharing closes the panel", app().with_panel(|_| ()).is_none() && app().shares().count() == 1);
    let written = files();
    check!("another process does it", wait(mtm, &|| running(HELPER.load(Relaxed))));
    app().delete(&[id]);
    app().clear();
    check!("its files stay as long as it runs, even without the clip", exists(&written) && app().shares().count() == 1);
    check!("then it quits by itself", wait(mtm, &|| app().shares().count() == 0) && !running(HELPER.load(Relaxed)));
    app().purge();
    check!("its files last a little longer", exists(&written));
    app().clear();
    check!("and go away with the history", !written.iter().any(|f| f.exists()));
    // As when Messages takes over, in a window of its own.
    REHEARSAL.set(("--handed-over", 0.0));
    let start = std::time::Instant::now();
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Ancora una nota")]]);
    app().share(newest());
    let handed = (0..300).any(|_| {
        spin(mtm, 0.05);
        app().shares().count() == 0
    });
    let seconds = start.elapsed().as_secs_f64();
    check!(format!("handed over to another app, it lasts a little ({seconds:.0} s)"), handed && seconds > 9.0);
    REHEARSAL.set(("--hidden", 0.0));
}
