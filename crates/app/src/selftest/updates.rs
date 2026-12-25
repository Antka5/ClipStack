//! Updating, moving, uninstalling the app and opening it at login.

use super::helpers::{copy, find, key_event, keys_of, release, release_json, spin, titles, wait};
use super::{FAILED, HIDDEN, MEANWHILE, NO_SWAP, ON_FLUSH, OnFlush, PAUSE, WORK};
use crate::app::app;
use crate::strings::{Language, tr};
use crate::uninstall::Question;
use crate::update::Place;
use crate::{login, settings_file, strings, system, uninstall, update};
use copylatch_core::settings::modifier;
use copylatch_core::{Hotkey, Keep, Look, Query, Settings, Store, Theme, Tint, Version, uti};
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertThirdButtonReturn, NSApplication, NSButton,
    NSEventModifierFlags, NSNormalWindowLevel, NSPasteboard, NSRunningApplication, NSWindow, NSWindowButton,
    NSWorkspace,
};
use objc2_foundation::{NSNotification, ns_string};
use objc2_service_management::SMAppServiceStatus;
use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;

// MARK: Updates

pub(super) fn updates(mtm: MainThreadMarker, dir: &Path) {
    let good = release("99.0.0");
    check!("a release is read", good.version.to_string() == "99.0.0" && good.notes == "• Faster search.\n• See #12.");
    let refused = |json: String| update::parse(json.as_bytes()).is_none();
    let zip = "Copylatch-99.0.0.zip";
    check!("a file from elsewhere is refused", refused(release_json("99.0.0", zip, "https://example.com/a.zip")));
    check!("a release without the app is refused", refused(release_json("99.0.0", "a.zip", "https://x.y/a.zip")));
    check!("an answer that is not a release is refused", refused("[]".into()) && refused("oops".into()));

    let u = app().updates();
    let window = || u.window().map(|w| w.window());
    let close = |index: usize| {
        if let Some(w) = u.window() {
            w.click(index);
        }
        spin(mtm, 0.1);
    };
    u.offer(good.clone(), None, false);
    let seen = window().is_some_and(|w| w.isVisible());
    check!("a new version opens a window", seen);
    if HIDDEN.with(Cell::get) {
        println!("skip: hidden windows never take the keyboard");
    } else {
        check!("which does not take the keyboard", window().is_some_and(|w| !w.isKeyWindow()));
    }
    close(1);
    check!("remind me later closes it", window().is_none() && app().settings().skipped_version.is_empty());
    u.offer(good.clone(), None, false);
    close(0);
    check!("skip remembers the version", window().is_none() && app().settings().skipped_version == "99.0.0");
    u.offer(good.clone(), None, false);
    check!("a skipped version stays quiet", window().is_none());
    u.offer(release("99.0.1"), None, false);
    check!("the one after it does not", window().is_some());
    close(1);
    u.offer(good, None, true);
    check!("asking shows a skipped version too", window().is_some());
    close(1);

    let same = release(&update::current().to_string());
    u.told.take();
    u.offer(same.clone(), None, false);
    check!("no news, no window", window().is_none() && u.told.borrow().is_empty());
    u.offer(same, None, true);
    check!("unless the user asked", window().is_none() && !u.told.borrow().is_empty());

    // The whole way, with a local file in place of GitHub.
    let feed = dir.join("feed.json");
    let url = format!("file://{}", dir.join(zip).display());
    std::fs::write(&feed, release_json("99.0.0", zip, &url)).expect("feed");
    let wait = |done: &dyn Fn() -> bool| {
        for _ in 0..100 {
            if done() {
                return true;
            }
            spin(mtm, 0.05);
        }
        false
    };
    app().apply(Settings { last_update_check: 0, ..app().settings() });
    // SAFETY: no other thread reads the environment at this point.
    unsafe { std::env::set_var("COPYLATCH_FEED", format!("file://{}", feed.display())) };
    u.check(true);
    check!("checking finds the new version", wait(&|| window().is_some()));
    check!("and remembers when", system::now() - app().settings().last_update_check < 10_000);
    close(1);
    u.told.take();
    // SAFETY: as above, the previous check is over.
    unsafe { std::env::set_var("COPYLATCH_FEED", "file:///nowhere.json") };
    u.check(true);
    check!("a failed check says so", wait(&|| !u.told.borrow().is_empty()) && window().is_none());
    let expected = format!("{}\n{}", tr().cannot_look, tr().check_connection);
    check!("and what to do, not what curl printed", *u.told.borrow() == expected);
    u.told.take();
    u.check(false);
    spin(mtm, 0.5);
    check!("but only when the user asked", u.told.borrow().is_empty());

    app().apply(Settings::default());
    let setting = app().settings().check_updates;
    app().open_settings();
    if let Some(p) = app().prefs() {
        p.click_daily_check();
    }
    check!("the daily check can be turned off", setting && !app().settings().check_updates);
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

fn tool(program: &str, args: &[&OsStr]) -> bool {
    std::process::Command::new(program).args(args).output().is_ok_and(|o| o.status.success())
}

/// A small made-up app, signed on the spot.
fn make_app(at: &Path, id: &str, version: &str) {
    let contents = at.join("Contents");
    std::fs::create_dir_all(contents.join("MacOS")).expect("bundle");
    std::fs::copy("/usr/bin/true", contents.join("MacOS/Copylatch")).expect("program");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
        <key>CFBundleExecutable</key><string>Copylatch</string><key>CFBundlePackageType</key><string>APPL</string>
        <key>CFBundleIdentifier</key><string>{id}</string>
        <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
    );
    std::fs::write(contents.join("Info.plist"), plist).expect("plist");
    let sign = ["--force", "--sign", "-"].map(OsStr::new);
    assert!(tool("/usr/bin/codesign", &[&sign[..], &[at.as_os_str()]].concat()), "signing");
}

fn zip_app(app: &Path, zip: &Path) {
    let pack = ["-c", "-k", "--keepParent"].map(OsStr::new);
    assert!(tool("/usr/bin/ditto", &[&pack[..], &[app.as_os_str(), zip.as_os_str()]].concat()), "zip");
}

/// Whether a made-up app is the new one, and whole.
fn is_two(at: &Path) -> bool {
    let plist = std::fs::read_to_string(at.join("Contents/Info.plist")).unwrap_or_default();
    plist.contains("<string>2.0.0</string>") && at.join("Contents/MacOS/Copylatch").exists()
}

/// Whether an app was whole each time somebody looked, while `what` went on. Its version may
/// change, but it can never be missing.
fn always_whole(app: &Path, what: &dyn Fn()) -> bool {
    let stop = AtomicBool::new(false);
    std::thread::scope(|threads| {
        let watching = threads.spawn(|| {
            let mut whole = true;
            while !stop.load(Relaxed) {
                let plist = std::fs::read_to_string(app.join("Contents/Info.plist")).unwrap_or_default();
                whole &= plist.ends_with("</plist>") && app.join("Contents/MacOS/Copylatch").exists();
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
            whole
        });
        what();
        stop.store(true, Relaxed);
        watching.join().expect("it only looks")
    })
}

/// Swaps made-up apps.
pub(super) fn replacing(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let root = dir.join("updates");
    let installed = root.join("Applications/Copylatch.app");
    make_app(&installed, "test.copylatch", "1.0.0");
    check!("a copy built from source updates by hand", Place::at(&installed).is_none());
    let place = || Place::trusting(&installed, "identifier \"test.copylatch\"");
    let two = Version::parse("2.0.0").expect("a version");
    let begin = Cell::new(true);
    let attempt = |name: &str, id: &str, version: &str, damage: bool| {
        let source = root.join(name).join("Copylatch.app");
        make_app(&source, id, version);
        if damage {
            std::fs::write(source.join("Contents/MacOS/Copylatch"), "something else").expect("damage");
        }
        let zip = root.join(format!("{name}.zip"));
        zip_app(&source, &zip);
        let work = update::work_dir(&installed).expect("work folder");
        let done = update::replace(&zip, &work, two, &place(), &|| begin.get());
        let _ = std::fs::remove_dir_all(&work);
        done
    };
    let untouched = || installed.exists() && !is_two(&installed);
    check!("someone else's app is refused", attempt("other", "test.other", "2.0.0", false).is_err() && untouched());
    check!("a damaged app is refused", attempt("damaged", "test.copylatch", "2.0.0", true).is_err() && untouched());
    check!(
        "an unexpected version is refused",
        attempt("old", "test.copylatch", "0.9.0", false).is_err() && untouched()
    );
    begin.set(false);
    check!("so is any, once cancelled", attempt("late", "test.copylatch", "2.0.0", false).is_err() && untouched());
    begin.set(true);
    let folder = root.join("Applications");
    let lock = |mode| std::fs::set_permissions(&folder, PermissionsExt::from_mode(mode)).expect("permissions");
    let locked = || {
        lock(0o555);
        // The folder to work in is another one, and still there.
        begin.get()
    };
    let zip = root.join("late.zip");
    let work = update::work_dir(&installed).expect("work folder");
    let done = update::replace(&zip, &work, two, &place(), &locked);
    lock(0o755);
    check!("without the permission nothing moves", done.is_err() && untouched() && !work.join("old.app").exists());
    let _ = std::fs::remove_dir_all(&work);

    // Halfway through it stops for a while, if there is a halfway.
    PAUSE.store(300, Relaxed);
    let done = Cell::new(false);
    let whole = always_whole(&installed, &|| done.set(attempt("new", "test.copylatch", "2.0.0", false).is_ok()));
    check!("a genuine update takes its place", done.get());
    check!("and is complete", is_two(&installed));
    check!("the app is there at every moment", whole);
    PAUSE.store(0, Relaxed);

    std::fs::remove_dir_all(&installed).expect("removed");
    make_app(&installed, "test.copylatch", "1.0.0");
    NO_SWAP.store(true, Relaxed);
    let done = attempt("moved", "test.copylatch", "2.0.0", false);
    NO_SWAP.store(false, Relaxed);
    check!("a disk that cannot swap gets the update too", done.is_ok() && is_two(&installed));
    crossing(&root);
    flushes(&root);
}

/// Another version takes the place of the app while an update is on its way.
fn crossing(root: &Path) {
    let installed = root.join("Applications/Copylatch.app");
    let has = |version: &str| {
        let plist = std::fs::read_to_string(installed.join("Contents/Info.plist")).unwrap_or_default();
        plist.contains(&format!("<string>{version}</string>")) && installed.join("Contents/MacOS/Copylatch").exists()
    };
    let zips = ["2.0.0", "3.0.0"].map(|version| {
        let (app, zip) = (root.join(version).join("Copylatch.app"), root.join(format!("{version}.zip")));
        make_app(&app, "test.copylatch", version);
        zip_app(&app, &zip);
        (version, zip)
    });
    for (no_swap, late) in [(false, false), (false, true), (true, false), (true, true)] {
        for [slow, fast] in [[0, 1], [1, 0]] {
            let _ = std::fs::remove_dir_all(&installed);
            make_app(&installed, "test.copylatch", "1.0.0");
            let place = Place::trusting(&installed, "identifier \"test.copylatch\"");
            let update = |(version, zip): &(&str, PathBuf), begin: &dyn Fn() -> bool| {
                let work = update::work_dir(&installed).expect("work folder");
                let version = Version::parse(version).expect("a version");
                let done = update::replace(zip, &work, version, &place, begin);
                let _ = std::fs::remove_dir_all(&work);
                done
            };
            NO_SWAP.store(no_swap, Relaxed);
            let (other, its_place, its_bundle) = (zips[fast].clone(), place.clone(), installed.clone());
            let overtake = move || {
                let work = update::work_dir(&its_bundle).expect("work folder");
                let version = Version::parse(other.0).expect("a version");
                update::replace(&other.1, &work, version, &its_place, &|| true).expect("the faster one");
                let _ = std::fs::remove_dir_all(&work);
            };
            let done = if late {
                MEANWHILE.set(Some(Box::new(overtake)));
                update(&zips[slow], &|| true)
            } else {
                update(&zips[slow], &|| {
                    overtake();
                    true
                })
            };
            NO_SWAP.store(false, Relaxed);
            let how = if no_swap { "two moves" } else { "a swap" };
            let when = if late { "right before" } else { "meanwhile" };
            check!(
                format!("{} stays, installed {when} {how} to {}", zips[fast].0, zips[slow].0),
                done.is_err() && has(zips[fast].0)
            );
        }
    }

    // One takes the place of the app right before the swap, and another right before the way back.
    let _ = std::fs::remove_dir_all(&installed);
    make_app(&installed, "test.copylatch", "1.0.0");
    let place = Place::trusting(&installed, "identifier \"test.copylatch\"");
    let (bundle, aside) = (installed.clone(), root.join("aside"));
    std::fs::create_dir_all(&aside).expect("a folder");
    let install = move |version: &str| {
        std::fs::rename(&bundle, aside.join(version)).expect("out of the way");
        make_app(&bundle, "test.copylatch", version);
    };
    MEANWHILE.set(Some(Box::new(move || {
        install("3.0.0");
        MEANWHILE.set(Some(Box::new(move || install("4.0.0"))));
    })));
    let work = update::work_dir(&installed).expect("work folder");
    let done = update::replace(&zips[0].1, &work, Version::parse("2.0.0").expect("a version"), &place, &|| true);
    update::clean_up(&work);
    let kept = std::fs::read_to_string(work.join("old.app/Contents/Info.plist")).unwrap_or_default();
    check!("with two others at once, one is in place", done.is_err() && has("3.0.0"));
    check!("and the other is kept, and said where", {
        let said = done.is_err_and(|why| why.contains(&*work.to_string_lossy()));
        said && kept.contains("<string>4.0.0</string>")
    });
    let _ = std::fs::remove_dir_all(&work);
}

/// What an update writes to the disk for good, and what happens if it cannot.
fn flushes(root: &Path) {
    let installed = root.join("Applications/Copylatch.app");
    let applications = root.join("Applications");
    let zip = root.join("2.0.0.zip");
    let two = Version::parse("2.0.0").expect("a version");
    let attempt = |on_flush: OnFlush| {
        let _ = std::fs::remove_dir_all(&installed);
        make_app(&installed, "test.copylatch", "1.0.0");
        let place = Place::trusting(&installed, "identifier \"test.copylatch\"");
        let work = update::work_dir(&installed).expect("work folder");
        ON_FLUSH.set(Some(on_flush));
        let done = update::replace(&zip, &work, two, &place, &|| true);
        ON_FLUSH.set(None);
        let _ = std::fs::remove_dir_all(&work);
        (done.is_ok(), is_two(&installed), work)
    };
    for (what, error) in [("a broken disk", libc::EIO), ("a full disk", libc::ENOSPC)] {
        let (done, new, _) = attempt(Box::new(move |_| Some(error)));
        check!(format!("{what} stops the update before the app is touched"), !done && !new && installed.exists());
    }
    for error in [libc::ENOTSUP, libc::EOPNOTSUPP, libc::ENOTTY, libc::EINVAL] {
        let (done, new, _) = attempt(Box::new(move |_| Some(error)));
        check!(format!("a disk that cannot empty its memory does not: {error}"), done && new);
    }
    let its_own = applications.clone();
    let (done, new, _) = attempt(Box::new(move |path| (path == its_own).then_some(libc::EIO)));
    check!("once the new version is in place, an error does not undo it", done && new);

    let seen: Rc<RefCell<Vec<PathBuf>>> = Rc::default();
    let list = seen.clone();
    let (_, _, work) = attempt(Box::new(move |path| {
        list.borrow_mut().push(path.into());
        None
    }));
    let after = [work.join("new"), work, applications];
    check!("the folders that changed are written too", seen.borrow().ends_with(&after));

    // The last thing written before the app is touched is the folder around it.
    let (done, new, _) = attempt(Box::new(|path| {
        let program = path.join("Copylatch.app/Contents/MacOS/Copylatch");
        if path.ends_with("new") && program.exists() {
            std::fs::write(program, "something else").expect("damage");
        }
        None
    }));
    check!("the checks come after the writing", !done && !new);
}

/// A server on this Mac that answers once. It can then leave the line open, as a stalled
/// one does, and says when the other side has hung up.
fn serve(answer: Vec<u8>, stall: bool) -> (String, std::sync::mpsc::Receiver<()>) {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a server");
    let url = format!("http://{}/Copylatch-2.0.0.zip", server.local_addr().expect("its address"));
    let (send, gone) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let Ok((mut line, _)) = server.accept() else { return };
        let (mut asked, mut some) = (Vec::new(), [0; 1024]);
        while !asked.ends_with(b"\r\n\r\n") {
            match line.read(&mut some) {
                Ok(n) if n > 0 => asked.extend_from_slice(&some[..n]),
                _ => return,
            }
        }
        let _ = line.write_all(&answer);
        while stall && line.read(&mut some).is_ok_and(|n| n > 0) {}
        let _ = send.send(());
    });
    (url, gone)
}

/// What is written to the log meanwhile.
fn logged(file: &Path, what: &dyn Fn()) -> String {
    use std::os::fd::AsRawFd;
    let to = std::fs::File::create(file).expect("a file");
    // SAFETY: plain descriptors, and the standard error goes back to where it was.
    unsafe {
        let before = libc::dup(2);
        libc::dup2(to.as_raw_fd(), 2);
        what();
        libc::dup2(before, 2);
        libc::close(before);
    }
    std::fs::read_to_string(file).unwrap_or_default()
}

/// Downloads made-up updates from this Mac, in all the ways it can end.
pub(super) fn downloading(mtm: MainThreadMarker, dir: &Path) {
    use std::time::{Duration, Instant};
    let root = dir.join("downloads");
    let installed = root.join("Applications/Copylatch.app");
    make_app(&installed, "test.copylatch", "1.0.0");
    let place = || Place::trusting(&installed, "identifier \"test.copylatch\"");
    let zipped = |name: &str, id: &str| {
        let (app, zip) = (root.join(name).join("Copylatch.app"), root.join(format!("{name}.zip")));
        make_app(&app, id, "2.0.0");
        zip_app(&app, &zip);
        std::fs::read(zip).expect("zip")
    };
    let (good, other) = (zipped("good", "test.copylatch"), zipped("other", "test.other"));
    let answer = |whole: &[u8], sent: usize| {
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", whole.len());
        [head.as_bytes(), &whole[..sent]].concat()
    };
    // Large enough for `curl` to write what has come so far.
    let large = format!("{} ", std::process::id()).repeat(50_000).into_bytes();
    let half = || answer(&large, large.len() / 2);
    let work = || WORK.lock().expect("a folder").clone();
    let cleared = || work().is_some_and(|w| !w.exists());
    let started = || work().is_some_and(|w| std::fs::metadata(w.join("update.zip")).is_ok_and(|m| m.len() > 0));

    let u = app().updates();
    let begin = |answer: Vec<u8>, stall: bool| {
        let (url, gone) = serve(answer, stall);
        let json = release_json("2.0.0", "Copylatch-2.0.0.zip", &url);
        u.offer(update::parse(json.as_bytes()).expect("a release"), Some(place()), true);
        u.told.take();
        WORK.lock().expect("a folder").take();
        let window = u.window().expect("the update");
        window.click(2);
        (window, gone)
    };
    let waits = |what: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !what() && start.elapsed().as_secs() < 30 {
            spin(mtm, 0.05);
        }
        what()
    };
    let untouched = || installed.exists() && !is_two(&installed);
    let failures = [
        ("a download cut short", half(), false, tr().check_connection),
        ("a stalled download", half(), true, tr().check_connection),
        ("a server that does not even answer", Vec::new(), true, tr().check_connection),
        (
            "a file that is not there",
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".into(),
            false,
            tr().bad_answer,
        ),
        ("an update signed by others", answer(&other, other.len()), false, tr().not_genuine),
    ];
    for (what, answer, stall, why) in failures {
        let (window, _gone) = begin(answer, stall);
        if stall {
            let there = !window.cancel_button().isHiddenOrHasHiddenAncestor();
            check!(format!("{what} can be cancelled"), there && window.cancel_button().isEnabled());
        }
        let start = Instant::now();
        let said = waits(&|| !u.told.borrow().is_empty());
        println!("     over after {:.1} s", start.elapsed().as_secs_f64());
        check!(format!("{what} says why"), said && *u.told.borrow() == format!("{}\n{why}", tr().update_not_installed));
        check!(format!("{what} leaves the app as it was"), untouched() && cleared());
        let back = window.cancel_button().isHiddenOrHasHiddenAncestor() && u.window().is_some();
        check!(format!("{what} can be tried again"), back);
        window.click(1);
        spin(mtm, 0.1);
    }

    let escape = |w: &NSWindow| {
        let event = key_event(w, 53, "\u{1b}", NSEventModifierFlags::empty(), false);
        event.is_some_and(|e| w.performKeyEquivalent(&e))
    };
    let quit = || {
        // SAFETY: the method takes a notification, with no object, and returns nothing.
        unsafe {
            let news = NSNotification::notificationWithName_object(ns_string!("test"), None);
            let _: () = msg_send![app(), leaving: &*news];
        }
    };
    for how in ["Cancel", "the close button", "Escape", "Quit"] {
        let (window, gone) = begin(half(), true);
        check!(format!("{how}: half a file is there"), waits(&started));
        if HIDDEN.with(Cell::get) {
            println!("skip: hidden windows are below all others");
        } else {
            check!("a busy window does not stay above the others", window.window().level() == NSNormalWindowLevel);
        }
        if how == "Cancel" {
            // SAFETY: a click with no sender is allowed.
            unsafe { window.cancel_button().performClick(None) };
        } else if how == "Escape" {
            escape(&window.window());
        } else if how == "Quit" {
            quit();
            u.close();
        } else {
            window.window().performClose(None);
        }
        check!(format!("{how} closes the window"), waits(&|| u.window().is_none()));
        check!(format!("{how} ends the download"), gone.recv_timeout(Duration::from_secs(2)).is_ok());
        // Right away: once the app has quit nobody deletes anything.
        let clean = if how == "Quit" { cleared() } else { waits(&cleared) };
        check!(format!("{how} leaves nothing behind"), clean && untouched());
        spin(mtm, 0.3);
        check!(format!("{how} is no error"), u.told.borrow().is_empty());
    }

    let (window, _gone) = begin(half(), true);
    waits(&started);
    // SAFETY: a click with no sender is allowed.
    unsafe { window.cancel_button().performClick(None) };
    quit();
    check!("quitting right after Cancel leaves nothing behind", cleared() && untouched());

    PAUSE.store(600, Relaxed);
    begin(answer(&good, good.len()), false);
    let unpacked = || work().is_some_and(|w| w.join("new/Copylatch.app/Contents/Info.plist").exists());
    check!("an update is unpacked", waits(&unpacked));
    quit();
    check!("quitting then leaves nothing behind", cleared() && untouched());
    u.close();
    spin(mtm, 0.1);

    // Where the update takes two moves, there is something to wait for.
    NO_SWAP.store(true, Relaxed);
    begin(answer(&good, good.len()), false);
    check!("for a moment there is no app", waits(&|| !installed.exists()));
    quit();
    check!("quitting then waits for the new one", is_two(&installed));
    u.close();
    spin(mtm, 0.7);
    PAUSE.store(0, Relaxed);
    let _ = std::fs::remove_dir_all(work().expect("a folder"));

    // Once the app has moved, a path that goes through it leads nowhere: neither the new
    // one nor the old one can take its place.
    std::fs::remove_dir_all(&installed).expect("removed");
    make_app(&installed, "test.copylatch", "1.0.0");
    let (url, _gone) = serve(answer(&good, good.len()), false);
    let json = release_json("2.0.0", "Copylatch-2.0.0.zip", &url);
    let lost = || Place::trusting(&installed.join("../Copylatch.app"), "identifier \"test.copylatch\"");
    u.offer(update::parse(json.as_bytes()).expect("a release"), Some(lost()), true);
    u.told.take();
    WORK.lock().expect("a folder").take();
    u.window().expect("the update").click(2);
    check!("an update that cannot be undone says so", waits(&|| !u.told.borrow().is_empty()) && !installed.exists());
    let folder = work().expect("a folder");
    let kept = folder.join("old.app");
    check!("the only copy left is kept", kept.join("Contents/MacOS/Copylatch").exists() && !is_two(&kept));
    check!("and the message says where", u.told.borrow().contains(&*folder.to_string_lossy()));
    u.close();
    spin(mtm, 0.1);
    let _ = std::fs::remove_dir_all(folder);
    make_app(&installed, "test.copylatch", "1.0.0");

    // The same while quitting, when there is nobody to tell.
    PAUSE.store(600, Relaxed);
    let (url, _gone) = serve(answer(&good, good.len()), false);
    let json = release_json("2.0.0", "Copylatch-2.0.0.zip", &url);
    u.offer(update::parse(json.as_bytes()).expect("a release"), Some(lost()), true);
    u.told.take();
    u.window().expect("the update").click(2);
    waits(&|| !installed.exists());
    let log = logged(&root.join("log.txt"), &quit);
    let folder = work().expect("a folder");
    check!("quitting then keeps the only copy too", folder.join("old.app/Contents/Info.plist").exists());
    check!("and the log says where", log.contains(&*folder.to_string_lossy()));
    u.close();
    spin(mtm, 0.1);
    check!("without a message", u.told.borrow().is_empty());
    let _ = std::fs::remove_dir_all(folder);
    make_app(&installed, "test.copylatch", "1.0.0");

    // One that was cancelled and hangs, and one that hangs too, but only once it has taken
    // the place of the app.
    PAUSE.store(9000, Relaxed);
    begin(answer(&good, good.len()), false);
    waits(&unpacked);
    let hanging = work().expect("a folder");
    check!("an update can be cancelled while it is unpacked", u.cancel());
    u.close();
    spin(mtm, 0.1);
    PAUSE.store(600, Relaxed);
    begin(answer(&good, good.len()), false);
    waits(&|| !installed.exists());
    PAUSE.store(9000, Relaxed);
    let start = Instant::now();
    quit();
    let seconds = start.elapsed().as_secs_f64();
    check!(format!("quitting does not wait for those that hang: {seconds:.1} s"), seconds < 5.6);
    check!("but does for the one that replaces the app", is_two(&installed));
    let folder = work().expect("a folder");
    check!("and the old version is left to be deleted", u.to_delete.borrow().contains(&folder));
    u.close();
    PAUSE.store(0, Relaxed);
    waits(&|| !hanging.exists());
    let _ = std::fs::remove_dir_all(work().expect("a folder"));
    std::fs::remove_dir_all(&installed).expect("removed");
    make_app(&installed, "test.copylatch", "1.0.0");

    NO_SWAP.store(false, Relaxed);

    // A link to itself cannot be read, which does not mean that nothing is there.
    let folder = root.join("unreadable");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::os::unix::fs::symlink("old.app", folder.join("old.app")).expect("a link");
    update::clean_up(&folder);
    check!("what cannot be read is not deleted", folder.exists());
    let _ = std::fs::remove_file(folder.join("old.app"));
    update::clean_up(&folder);
    check!("what is not needed is", !folder.exists());

    let (window, _gone) = begin(answer(&good, good.len()), false);
    check!("after a cancelled one, an update can be installed", waits(&|| is_two(&installed)));
    let cancel = window.cancel_button();
    check!("once the app is replaced it is too late to cancel", waits(&|| !cancel.isEnabled()) && !u.cancel());
    let close = window.window().standardWindowButton(NSWindowButton::CloseButton);
    check!("or to close the window", close.is_some_and(|b| !b.isEnabled()) && u.window().is_some());
    check!("no error either", u.told.borrow().is_empty());
    let old = work().expect("a folder").join("new/Copylatch.app");
    check!("the old version is in the folder to delete", old.exists() && !is_two(&old));
    u.close();
    spin(mtm, 0.1);
    // In the real app the next one deletes it.
    std::fs::remove_dir_all(work().expect("a folder")).expect("the old version");
}

/// Settings go to a file and come back, as they would on another Mac.
pub(super) fn moving(mtm: MainThreadMarker, dir: &Path) {
    let language = strings::language();
    let (file, other) = (dir.join("Copylatch Settings.json"), dir.join("other.json"));
    let there = Settings {
        hotkey: Hotkey { key_code: 9, modifiers: modifier::CONTROL | modifier::OPTION },
        look: Look { theme: Theme::Dark, tint: Tint::Green, lines: 3, text_size: 115 },
        image_days: 7,
        ignored_apps: vec!["com.example.\"quoted\"".into(), "com.example.due".into()],
        skipped_version: "9.9.9".into(),
        ..Settings::default()
    };
    app().apply(there.clone());
    let mut pairs = settings_file::current();
    pairs.insert("language".into(), "pl".into());
    check!("settings are exported", settings_file::write(&file, &pairs).is_ok());
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    check!("without what is about this Mac", text.contains("\"image_days\"") && !text.contains("9.9.9"));
    check!("and read back as they were", settings_file::read(&file).is_ok_and(|p| p == pairs));

    app().apply(Settings::default());
    app().open_settings();
    if let Some(p) = app().prefs() {
        p.select_tab(0);
    }
    let before = app().prefs().map(|p| p.window());
    let done = settings_file::read(&file).map(|p| settings_file::apply(&p));
    // Except the apps never to save from, which are added to those of this Mac.
    let ignored_apps = [Settings::default().ignored_apps, there.ignored_apps.clone()].concat();
    let here = Settings { skipped_version: String::new(), ignored_apps, ..there };
    check!("importing them changes everything", done == Ok(Ok(())) && app().settings() == here);
    check!("the language too", strings::language() == Language::Polish);
    let window = app().prefs().map(|p| p.window());
    let page = window.as_ref().filter(|w| w.isVisible()).and_then(|w| w.contentView());
    let shown = page.is_some_and(|p| find::<NSButton>(&p).iter().any(|b| b.title().to_string() == "⌃⌥V"));
    check!("and the open window shows them", shown && before != window);

    // One that is gone since then.
    let old = settings_file::Pairs::from([("sound_name".into(), "paper".into())]);
    let taken = settings_file::apply(&old).is_ok();
    let chosen = app().prefs().and_then(|p| p.chosen_sound());
    check!("a sound of an older version becomes the nearest", taken && chosen.as_deref() == Some(tr().sounds.latch));
    let window = app().prefs().map(|p| p.window());
    let here = app().settings();

    let refused = |contents: &str| {
        std::fs::write(&other, contents).expect("a file");
        settings_file::read(&other).map_or(true, |p| settings_file::apply(&p).is_err()) && app().settings() == here
    };
    let wrong = ["", "[]", "{}", r#"{"settings":{"sound":"1"}}"#, r#"{"copylatch":"1.0.0","settings":{}}"#];
    check!("other files change nothing", wrong.into_iter().all(refused));
    check!("nor do huge ones", refused(&format!(r#"{{"copylatch":"1.0.0","x":"{}"}}"#, "x".repeat(1_000_000))));
    check!("nor files that are gone", settings_file::read(&dir.join("nowhere.json")).is_err());

    // Nobody shares a file to tell others to protect themselves less.
    strings::speak(Some(language));
    let file = |pairs: &[(&str, &str)]| -> settings_file::Pairs {
        [&[("lines", "1"), ("ignored_apps", "")], pairs]
            .concat()
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect()
    };
    let start = Settings { paste_directly: false, check_updates: true, ..here };
    // What was asked, and the settings after an answer.
    let import = |start: &Settings, pairs: &[(&str, &str)], answer: isize| {
        app().apply(start.clone());
        let question = RefCell::new(None);
        let done = settings_file::import_pairs(&file(pairs), |alert| {
            *question.borrow_mut() = Some((alert.informativeText().to_string(), keys_of(alert)));
            answer
        });
        (question.into_inner(), done.is_ok(), app().settings())
    };
    let (rest, all, cancel) = (NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertThirdButtonReturn);
    let both = [("check_updates", "0"), ("paste_directly", "1")];
    let (updates, paste) = ((tr().turns_off)(tr().daily_check), (tr().turns_on)(tr().paste_directly));
    let looks = Settings { look: Look { lines: 1, ..start.look }, ..start.clone() };

    let (asked, done, now) = import(&start, &both, rest);
    let text = asked.as_ref().map(|(text, _)| text.clone());
    check!("a file that turns off updates and turns on pasting asks", text == Some(format!("{updates}\n{paste}")));
    let keys = asked.map(|(_, keys)| keys);
    check!("return takes the rest and escape nothing", keys == Some(["\r", "", "\u{1b}"].map(String::from).to_vec()));
    check!("the rest is all but those two", done && now == looks);
    let (_, done, now) = import(&start, &both, all);
    check!("all is all", done && now == Settings { check_updates: false, paste_directly: true, ..looks.clone() });
    let (_, done, now) = import(&start, &both, cancel);
    check!("and cancel changes nothing", done && now == start);
    let asked = |start: &Settings, pairs: &[(&str, &str)]| import(start, pairs, rest).0.map(|(text, _)| text);
    check!("only what the file changes is named", {
        asked(&start, &both[..1]) == Some(updates) && asked(&start, &both[1..]) == Some(paste)
    });
    let shown = [("hide_secrets", "0")];
    check!("showing keys is named too", asked(&start, &shown) == Some((tr().turns_off)(tr().hide_secrets)));
    check!("and stays out of the rest", import(&start, &shown, rest).2 == looks);
    let open = Settings { check_updates: false, paste_directly: true, ..start.clone() };
    check!("there is no question where nothing gets worse", {
        asked(&open, &both).is_none() && asked(&open, &[("check_updates", "1"), ("paste_directly", "0")]).is_none()
    });
    check!("nor about a value that is wrong", asked(&start, &[("check_updates", "no")]).is_none());
    let (_, done, now) = import(&start, &[], all);
    check!("an empty list does not empty that of ignored apps", done && now == looks && !now.ignored_apps.is_empty());

    if let Some(w) = window {
        w.close();
    }
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    app().apply(Settings::default());
    spin(mtm, 0.6);
}

// MARK: Uninstalling

/// Whoever was writing in another app goes on there after a question.
pub(super) fn giving_back(mtm: MainThreadMarker) {
    if HIDDEN.with(Cell::get) {
        println!("skip: hidden, this process never takes the keyboard from the app in use");
        return;
    }
    let front = || NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier());
    let ours = std::process::id() as i32;
    let finder = NSRunningApplication::runningApplicationsWithBundleIdentifier(ns_string!("com.apple.finder"));
    let finder = finder.firstObject().expect("Finder is open");
    crate::share::give_back(mtm, Some(&finder));
    // macOS says who is in front a little before the app itself knows, and an app that
    // does not know has nothing to give back.
    let active = || NSApplication::sharedApplication(mtm).isActive();
    let behind = wait(mtm, &|| front().is_some_and(|f| f != ours) && !active());
    let before = front();
    let asked = crate::app::in_front_while(mtm, || wait(mtm, &|| front() == Some(ours) && active()));
    check!("a question comes to the front", behind && asked);
    check!("and then the app in use has the keyboard back", wait(mtm, &|| front() == before));
}

/// Removes a made-up app, with the temporary history of these tests.
pub(super) fn uninstalling(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let history = dir.join("history.sqlite");
    let place = dir.join("Applications");
    // Anyone who finds it in the Trash can tell what it is.
    let bundle = place.join("Copylatch self-test.app");
    std::fs::create_dir_all(bundle.join("Contents")).expect("bundle");

    let hidden = dir.join("AppTranslocation/Copylatch.app");
    std::fs::create_dir_all(&hidden).expect("bundle");
    check!("an app in its place can go to the Trash", update::movable(&bundle));
    check!("not a copy macOS runs from a hidden folder", !update::movable(&hidden));
    let lock = |mode| std::fs::set_permissions(&place, std::fs::Permissions::from_mode(mode)).expect("permissions");
    let left = |history, settings| uninstall::left("un motivo", Keep { history, settings });
    let whole = |s: String| s.contains(tr().left_detail) && s.contains("un motivo");
    check!("what could not go can be deleted by hand with its folder", whole(left(false, false)));
    check!("but never when something in there was to be kept", {
        [(true, false), (false, true)].iter().all(|(h, s)| left(*h, *s) == "un motivo")
    });
    lock(0o500);
    check!("nor one in a folder of someone else", !update::movable(&bundle));

    let question = Question::new(mtm);
    check!("uninstalling deletes everything", question.keep() == Keep::default());
    // SAFETY: a click with no sender is allowed.
    unsafe { question.settings.performClick(None) };
    let keep = question.keep();
    check!("unless the user keeps something", keep == Keep { settings: true, history: false });
    check!("and Return does not answer", keys_of(&question.alert) == ["", "\u{1b}"]);
    check!("nor does it clear the history", keys_of(&crate::app::clear_question(mtm)) == ["", "\u{1b}"]);

    app().apply(Settings { max_mb: 250, ..Settings::default() });
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"PRIVATISSIMO")]]);
    app().toggle_pin(&[app().store().rows(&Query::parse("privatissimo"), None).expect("rows")[0].id]);
    let failed = uninstall::remove(&bundle, Keep::default()).is_err();
    check!("an app that cannot move loses nothing", failed && bundle.exists() && titles("privatissimo").len() == 1);
    lock(0o700);
    let trashed = uninstall::remove(&bundle, keep);
    let there = trashed.as_ref().is_ok_and(|p| p.join("Contents").exists() && !p.starts_with(dir));
    check!("the app goes to the Trash", there && !bundle.exists());
    if let Some(p) = trashed.ok().filter(|p| p.to_string_lossy().contains("Copylatch self-test")) {
        std::fs::remove_dir_all(p).expect("out of the Trash");
    }
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"PRIVATISSIMO, troppo tardi")]]);
    app().apply(Settings::default());
    let left: Vec<_> = std::fs::read_dir(dir).expect("folder").flatten().map(|f| f.path()).collect();
    check!("only the settings are left", left == [history.as_path()]);
    let data = std::fs::read(&history).unwrap_or_default();
    check!("with no trace of the clips", !data.windows(12).any(|w| w == b"PRIVATISSIMO"));
    let again = Store::open(&history).expect("the history");
    check!("and a new installation finds them", again.settings().is_ok_and(|s| s.max_mb == 250));

    // Preferences and caches under a made-up name, and a process that has already ended.
    let id = format!("test.copylatch.{}", std::process::id());
    let defaults = |args: &[&str]| std::process::Command::new("/usr/bin/defaults").args(args).output();
    let written = defaults(&["write", &id, "AppleLanguages", "-array", "it"]).is_ok_and(|o| o.status.success());
    let mut ended = std::process::Command::new("/usr/bin/true").spawn().expect("a process");
    ended.wait().expect("ended");
    let library = PathBuf::from(std::env::var_os("HOME").expect("home")).join("Library");
    let (file, caches) = (library.join(format!("Preferences/{id}.plist")), library.join("Caches").join(&id));
    let known = || defaults(&["read", &id]).is_ok_and(|o| o.status.success());
    std::fs::create_dir_all(caches.join("model")).expect("made-up caches");
    uninstall::clean_up(&id, ended.id(), Keep { settings: true, ..Keep::default() });
    spin(mtm, 1.0);
    check!("the caches go, and the preferences stay if asked", !caches.exists() && known());
    std::fs::create_dir_all(&caches).expect("made-up caches");
    uninstall::clean_up(&id, ended.id(), Keep::default());
    spin(mtm, 2.5);
    check!("the preferences go too, with their file", written && !known() && !file.exists() && !caches.exists());
}

// MARK: Opening at login

/// One step of `scripts/test-login.sh`, which runs it from made-up apps, never from
/// the real one.
pub(super) fn login_item(step: &str) {
    let agent = login::agent().filter(|a| a.to_string_lossy().contains("/test.copylatch."));
    let agent = agent.expect("a made-up app");
    match step {
        "accepted" => {
            check!("macOS opens the app at login", login::set(true).is_ok() && login::is_on() && !agent.exists());
        }
        "again" => {
            check!("macOS does not know the app any more", !login::is_on() && !login::is_there());
            check!("it opens at login all the same", login::set(true).is_ok() && login::is_on());
            // macOS 27 refuses, 26 does not. Two at once would open it twice.
            let accepted = login::status() == SMAppServiceStatus::Enabled;
            println!("     macOS {}", if accepted { "accepted" } else { "refused" });
            check!("in one way only", accepted != agent.exists());
            if accepted {
                let changed = login::set(false).and_then(|()| login::add_agent("no agent".into()));
                check!("the other way works too", changed.is_ok() && login::is_on() && agent.exists());
            }
        }
        "moved" => {
            let before = std::fs::read_to_string(&agent).expect("the agent");
            login::keep_up();
            let now = std::fs::read_to_string(&agent).expect("the agent");
            check!("it follows an app that moves", now != before && login::is_on());
        }
        "off" => {
            check!("it can be turned off", login::set(false).is_ok() && !login::is_there() && !agent.exists());
        }
        _ => panic!("no such step"),
    }
    let failed = FAILED.with(Cell::get);
    std::process::exit(i32::from(failed > 0));
}
