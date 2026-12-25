//! What VoiceOver finds and says.

use super::helpers::{
    asked, clips, copy, find, menu_opened_by, name_field, painting, pause, press, preview, release, spin, titles,
    unpin_all, wait, write,
};
use super::{FAILED, HIDDEN};
use crate::app::app;
use crate::strings::tr;
use crate::views::ClipCell;
use crate::voice::heard;
use crate::{system, views, voice};
use copylatch_core::{Arrangement, Capture, Query, Representation, Settings, Store, uti};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, available, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityRadioButtonRole, NSAccessibilityRadioGroupRole, NSApplication,
    NSApplicationActivationOptions, NSBitmapImageFileType, NSButton, NSControlStateValueOn, NSEvent,
    NSEventModifierFlags, NSImageView, NSPasteboard, NSPopUpButton, NSProgressIndicator, NSRunningApplication,
    NSSearchField, NSTableView, NSTextField, NSView, NSWindow, NSWorkspace,
};
use objc2_foundation::{NSArray, NSString, ns_string};
use std::cell::{Cell, RefCell};
use std::path::Path;

/// What VoiceOver would be asked to say. It stays off, and nothing is sent to it.
pub(super) fn speaking(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let none = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let t = tr();
    let down = || press(mtm, 125, "\u{F701}", none);
    let write = |s: &str| app().with_panel(|p| p.type_text(s));
    // Everything said by now, or in the pause after typing.
    let said = |what: &[&str]| {
        let heard = heard::take();
        let same = heard == what;
        if !same {
            println!("     heard {heard:?}, not {what:?}");
        }
        same
    };
    let pause = || spin(mtm, voice::PAUSE + 0.3);
    let found = |n: u64| (t.found)(n);

    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    // Past the pasteboard, which only knows the present.
    let at = system::day_start(system::now(), 1) + 60_000;
    let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: "Nota di ieri".into() }];
    let old = Capture { reps, app_name: Some("Mail".into()), ..Capture::default() };
    let (old, kind) = old.normalize().expect("a clip");
    let mut store = Store::open(&dir.join("history.sqlite")).expect("the history");
    store.insert(&old, kind, None, at).expect("stored");
    drop(store);
    let png = painting(300, 200, 5, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), (uti::CHROMIUM_SOURCE, b"https://www.example.com/foto")]]);
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/uno.pdf")]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"https://example.com/pagina")]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Prima nota")]]);
    let note = format!("{}, Prima nota, Notes, {}", t.text, t.now);
    let link = format!("{}, example.com/pagina, Safari, {}", t.link, t.now);
    let file = format!("{}, uno.pdf, Finder, {}", t.file, t.now);

    app().open_panel(false);
    down();
    write("nota");
    press(mtm, 48, "\t", none);
    press(mtm, 35, "p", command);
    press(mtm, 35, "p", command);
    check!("with VoiceOver off there is nothing to say", !voice::on() && heard::take().is_empty());
    app().close_panel();
    spin(mtm, 0.05);

    // As in everyday use: the panel opens over another app, which stays in front and
    // keeps its menus. `isActive` cannot tell: it is true for whoever has the keyboard.
    let ns = NSApplication::sharedApplication(mtm);
    let shared = NSWorkspace::sharedWorkspace();
    let front = || [shared.frontmostApplication(), shared.menuBarOwningApplication()];
    let ours = |a: &Retained<NSRunningApplication>| a.processIdentifier() == std::process::id() as i32;
    let behind = || front().iter().all(|a| a.as_ref().is_some_and(|a| !ours(a)));
    let name = || {
        let name = |a: Option<Retained<NSRunningApplication>>| a.and_then(|a| a.localizedName());
        front().map(|a| name(a).map_or("nobody".into(), |n| n.to_string())).join(", menus of ")
    };
    if !HIDDEN.with(Cell::get) {
        println!("     in front after the other tests: {}", name());
        let finder = NSRunningApplication::runningApplicationsWithBundleIdentifier(ns_string!("com.apple.finder"));
        if let Some(finder) = finder.firstObject().filter(|_| !behind()) {
            ns.yieldActivationToApplication(&finder);
            finder.activateWithOptions(NSApplicationActivationOptions::empty());
        }
        let there = wait(mtm, &behind);
        check!(format!("another app is in front: {}", name()), there);
    }
    heard::listen(true);
    app().open_panel(false);
    pause();
    check!("opening the panel is left to VoiceOver", said(&[]));
    if HIDDEN.with(Cell::get) {
        println!("skip: hidden windows never take the keyboard, so they are not the ones that speak");
    } else {
        let panel = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let speaks = std::ptr::eq(Retained::as_ptr(&voice::speaker()).cast(), Retained::as_ptr(&panel));
        check!("the panel is the one that speaks", speaks);
        check!(format!("and the other app stays in front: {}", name()), behind());
    }
    down();
    check!("down reads the clip", said(&[&note]));
    down();
    check!("a link is read without its scheme", said(&[&link]));
    down();
    check!("a file has its name", said(&[&file]));
    down();
    check!("a picture has its size and the site", {
        said(&[&format!("{} 300 × 200, Safari, example.com, {}", t.image, t.now)])
    });
    down();
    let time = views::when(at, system::now());
    check!("yesterday is said", said(&[&format!("{}, Nota di ieri, Mail, {} {time}", t.text, t.yesterday)]));
    press(mtm, 126, "\u{F700}", command);
    check!("command-up reads the first one", said(&[&note]));
    app().with_panel(|p| p.point_at_row(2));
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Seconda nota")]]);
    pause();
    check!("the mouse and new copies say nothing", said(&[]));
    let long = "parola ".repeat(60);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, long.as_bytes())]]);
    app().with_panel(|p| p.select_first());
    down();
    press(mtm, 126, "\u{F700}", none);
    let heard = heard::take();
    let short = heard.last().is_some_and(|s| s.chars().count() < 130 && s.contains("…, Notes"));
    check!("a long text is cut, and the rest is still heard", short);
    press(mtm, 51, "\u{7f}", command);
    heard::take();

    // Searching.
    // A slow Mac may take longer than the pause from one letter to the next: then
    // again, and at last with no time in between.
    let typed = (0..4).any(|time| {
        write("");
        pause();
        heard::take();
        ["n", "no", "not", "nota"].iter().all(|s| {
            let start = std::time::Instant::now();
            write(s);
            if time < 3 {
                spin(mtm, 0.1);
            }
            start.elapsed().as_secs_f64() < voice::PAUSE
        })
    });
    check!("typing is not talked over", typed && said(&[]));
    pause();
    let second = format!("{}, Seconda nota, Notes, {}", t.text, t.now);
    check!("then one hears how many clips, and the first", said(&[&format!("{}. {second}", found(3))]));
    write("nota s");
    write("niente di simile");
    pause();
    check!("or that there are none", said(&[t.no_results]));
    write("prima");
    write("nota");
    down();
    pause();
    check!("moving comes before the results", said(&[&note]));
    write("nota");
    press(mtm, 53, "\u{1b}", none);
    pause();
    check!("clearing the search says how many there are", said(&[&found(6)]));

    press(mtm, 48, "\t", none);
    pause();
    check!("a filter says its name and what it has", said(&[&format!("{}, {}", t.text, found(3))]));
    app().with_panel(|p| p.set_filter(3));
    check!("also when it is empty or has one", said(&[&format!("{}, {}", t.links, found(1))]));
    app().with_panel(|p| p.set_filter(0));
    heard::take();

    // Doing something.
    down();
    heard::take();
    press(mtm, 35, "p", command);
    check!("pinning is said", said(&[t.did_pin]));
    press(mtm, 126, "\u{F700}", command);
    check!("and then the clip says it", said(&[&format!("{second}, {}", t.is_pinned)]));
    press(mtm, 35, "p", command);
    check!("so is unpinning", said(&[t.did_unpin]));
    press(mtm, 51, "\u{7f}", command);
    let deleted = format!("{}. {}. {note}", t.did_delete, t.undo_hint);
    check!("deleting is said, with how to undo it and the clip that comes next", said(&[&deleted]));
    press(mtm, 6, "z", command);
    check!("undoing it is said, with the clip", said(&[&format!("{}. {second}", t.did_restore)]));
    press(mtm, 51, "\u{7f}", command);
    heard::take();
    press(mtm, 8, "c", command);
    spin(mtm, 0.05);
    check!("copying is said", said(&[t.did_copy]) && app().with_panel(|_| ()).is_none());
    app().apply(Settings { paste_directly: true, ..app().settings() });
    app().open_panel(false);
    press(mtm, 36, "\r", none);
    check!("and so is pasting", wait(mtm, &|| !app().is_pasting()) && said(&[t.did_paste]));
    app().open_panel(false);
    press(mtm, 36, "\r", NSEventModifierFlags::Command);
    spin(mtm, 0.05);
    check!("which is not the same as copying", said(&[t.did_copy]));
    app().use_clip(i64::MAX, false, false);
    check!("a clip that is gone says nothing", said(&[]));

    app().store().clear().expect("cleared");
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"ultima")]]);
    app().open_panel(false);
    down();
    heard::take();
    press(mtm, 51, "\u{7f}", command);
    check!("after the last clip, the list is empty", {
        said(&[&format!("{}. {}. {}", t.did_delete, t.undo_hint, t.nothing_yet)])
    });
    app().close_panel();
    spin(mtm, 0.05);

    // Several clips, their order and a name.
    app().apply(Settings::default());
    for text in ["tre", "due", "uno"] {
        copy(mtm, board, "Notes", &[&[(uti::TEXT, text.as_bytes())]]);
    }
    let read = |s: &str| format!("{}, {s}, Notes, {}", t.text, t.now);
    app().open_panel(false);
    down();
    heard::take();
    press(mtm, 125, "\u{F701}", NSEventModifierFlags::Shift);
    check!("a clip that joins the others is read, with how many they are", {
        said(&[&format!("{}. {}", found(2), read("due"))])
    });
    press(mtm, 51, "\u{7f}", command);
    check!("deleting them says how many they are", {
        said(&[&format!("{}, {}. {}. {}", t.did_delete, found(2), t.undo_hint, found(1))])
    });
    press(mtm, 6, "z", command);
    check!("and so does having them back", said(&[&format!("{}, {}", t.did_restore, found(2))]));
    press(mtm, 35, "p", command);
    check!("pinning them is said once, with how many they are", said(&[&format!("{}, {}", t.did_pin, found(2))]));
    press(mtm, 53, "\u{1b}", none);
    app().with_panel(|p| p.select_first());
    press(mtm, 125, "\u{F701}", NSEventModifierFlags::Option | command);
    check!("moving a pinned clip says its new place", said(&[&format!("2. {}, {}", read("uno"), t.is_pinned)]));
    press(mtm, 15, "r", command);
    self::write("Primo");
    press(mtm, 36, "\r", none);
    check!("a new name is read", said(&[&format!("{}, {}", read("Primo"), t.is_pinned)]));
    app().close_panel();
    spin(mtm, 0.05);
    app().press_shortcut();
    app().press_shortcut();
    check!("so is the clip chosen by holding the shortcut", said(&[&read("tre")]));
    app().close_panel();
    spin(mtm, 0.05);
    heard::listen(false);
    // Emptying the history would leave the pinned ones to the next tests.
    let all = app().store().rows(&Query::default(), None).expect("rows");
    app().delete(&all.iter().map(|r| r.id).collect::<Vec<_>>());
    app().apply(Settings::default());
}

fn asked_all(of: &AnyObject, what: &str) -> Vec<Retained<AnyObject>> {
    let list = asked(of, what).and_then(|l| l.downcast::<NSArray>().ok());
    list.map(|l| l.iter().collect()).unwrap_or_default()
}

/// The list as VoiceOver goes through it, one row at a time.
pub(super) fn exploring(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(300, 200, 6, NSBitmapImageFileType::PNG))]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"https://example.com/pagina")]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Prima nota")]]);
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    app().toggle_pin(&[ids[2]]);
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    app().open_panel(false);
    wait(mtm, &|| clips(&page()).len() == 3);

    let table = find::<NSTableView>(&page()).remove(0);
    check!("the list has a name", table.accessibilityLabel().is_some_and(|l| l.to_string() == tr().history));
    let cells: Vec<_> = asked_all(&table, "AXRows").iter().flat_map(|r| asked_all(r, "AXChildren")).collect();
    let label =
        |c: &AnyObject| asked(c, "AXDescription").map(|l| l.downcast::<NSString>().expect("a text").to_string());
    let labels: Vec<_> = cells.iter().filter_map(|c| label(c)).collect();
    let wanted = [ids[2], ids[0], ids[1]].into_iter().filter_map(voice::describe);
    let wanted: Vec<_> = wanted.enumerate().map(|(n, clip)| format!("{clip}, ⌘{}", n + 1)).collect();
    let pinned = labels[1].contains(tr().is_pinned);
    check!("each clip is one stop, which says what it is and its keys", labels[1..] == wanted && pinned);
    let inside = cells.iter().filter(|c| label(c).is_some()).map(|c| asked_all(c, "AXChildren").len());
    check!("with nothing else inside", inside.sum::<usize>() == 0);
    // The title of the pinned clips is a button: it can hide them.
    check!(
        "so is the title that folds",
        labels[0] == format!("{}, {}, {}", tr().pinned, (tr().found)(1), tr().is_open)
    );
    let titles = cells.iter().filter(|c| label(c).is_none()).flat_map(|c| asked_all(c, "AXChildren"));
    let titles: Vec<_> = titles.filter_map(|t| asked(&t, "AXValue")?.downcast::<NSString>().ok()).collect();
    let titles: Vec<_> = titles.iter().map(|t| t.to_string()).collect();
    check!("and the other sections are there too", titles == [tr().today]);

    let actions = |id: i64| app().with_panel(|p| p.spoken_actions(id)).expect("the panel is open");
    let offered = |id: i64| actions(id).iter().map(|a| a.name().to_string()).collect::<Vec<_>>();
    let never = (tr().never_save_from)("Safari");
    check!("a picture offers what its menu has", {
        offered(ids[2]) == [tr().copy, tr().unpin, tr().rename, tr().save_image, tr().share, &never, tr().delete]
    });
    check!("and so does a link", {
        let all = [tr().copy, tr().edit, tr().pin, tr().rename, tr().open_page, tr().share];
        offered(ids[1]) == [&all[..], &[&never, tr().delete]].concat()
    });
    let run = |id: i64, name: &str| {
        let action = actions(id).iter().find(|a| a.name().to_string() == name).expect("the action");
        // SAFETY: the block is alive as long as its action.
        unsafe { &*action.handler() }.call(()).as_bool()
    };
    if HIDDEN.with(Cell::get) {
        println!("skip: the menu would show up on this screen");
    } else {
        // Both ways in: as a key, and as macOS asks for it since version 15.
        let enter = || press(mtm, 36, "\r", NSEventModifierFlags::Control);
        let asks = || {
            let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
            let field = window.firstResponder().expect("the search field");
            // SAFETY: a method of every responder where it exists, and the event is not used.
            unsafe { msg_send![&field, contextMenuKeyDown: &*NSEvent::new()] }
        };
        // The link is the last one.
        app().with_panel(|p| p.step(-1));
        let wanted = offered(ids[1]);
        check!("control-return opens the menu of the clip", menu_opened_by(&enter) == wanted);
        if available!(macos = 15.0) {
            check!("and so do the keys chosen for macOS", menu_opened_by(&asks) == wanted);
        }
    }
    heard::listen(true);
    let pinned = || app().store().clip(ids[1]).expect("clip").expect("exists").pinned;
    let pins = run(ids[1], tr().pin) && wait(mtm, &pinned) && heard::take() == [tr().did_pin];
    check!("an action works on its own row, whatever is selected", pins);
    check!("which becomes the selected one", app().with_panel(|p| p.selected()).flatten() == Some(ids[1]));
    let gone = actions(ids[0]).iter().next().expect("an action");
    check!("deleting works too", run(ids[0], tr().delete) && wait(mtm, &|| titles_of(&ids) == 2));
    // SAFETY: as above.
    check!("a row that is gone does nothing", !unsafe { &*gone.handler() }.call(()).as_bool());
    heard::take();

    // The same as a click.
    let row =
        clips(&page()).into_iter().find(|c| c.accessibilityLabel().is_some_and(|l| l.to_string().contains("pagina")));
    check!("a press is accepted", row.is_some_and(|r| r.accessibilityPerformPress()));
    let closed = wait(mtm, &|| app().with_panel(|_| ()).is_none());
    let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    let copied = text.as_deref() == Some("https://example.com/pagina") && heard::take() == [tr().did_copy];
    check!("and uses the clip", copied && closed);
    heard::listen(false);

    // The filters are one choice out of five.
    app().open_panel(false);
    app().with_panel(|p| p.set_filter(2));
    // SAFETY: the constants are AppKit's own.
    let (one, group) = unsafe { (NSAccessibilityRadioButtonRole, NSAccessibilityRadioGroupRole) };
    let all = page().subviews();
    let group = all.iter().find(|v| v.accessibilityRole().is_some_and(|r| *r == *group)).expect("the filters");
    check!("the filters have a name", group.accessibilityLabel().is_some_and(|l| l.to_string() == tr().filter));
    let filters = find::<NSButton>(&group);
    let role = filters.iter().all(|b| b.accessibilityRole().is_some_and(|r| *r == *one));
    let on: Vec<_> = filters.iter().map(|b| b.state() == NSControlStateValueOn).collect();
    check!("and one of them is on", role && on == [false, false, true, false, false]);
    app().close_panel();
    spin(mtm, 0.05);
    app().apply(Settings::default());
}

/// What can be seen and would not be heard: how often a clip was copied, its keys, the end
/// of a pause, a name, an empty panel, and what an action was about.
pub(super) fn telling(mtm: MainThreadMarker, board: &NSPasteboard) {
    let none = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let t = tr();
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let down = || press(mtm, 125, "\u{F701}", none);
    let open = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let said = |what: &[&str]| {
        let heard = heard::take();
        if heard != what {
            println!("     heard {heard:?}, not {what:?}");
        }
        heard == what
    };
    // What comes after a pause, on a slow Mac too, and nothing after it.
    let then_said = |what: &str| {
        let heard = RefCell::new(Vec::new());
        wait(mtm, &|| {
            heard.borrow_mut().extend(heard::take());
            !heard.borrow().is_empty()
        });
        spin(mtm, voice::PAUSE + 0.3);
        heard.borrow_mut().extend(heard::take());
        let heard = heard.into_inner();
        if heard != [what] {
            println!("     heard {heard:?}, not {what:?}");
        }
        heard == [what]
    };
    app().close_panel();
    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    heard::listen(true);

    // An empty panel.
    open();
    let begin = (t.then_press)(&system::describe(app().settings().hotkey));
    check!("an empty panel says how to begin", then_said(&format!("{}. {begin}", t.nothing_yet)));
    app().pause_menu().performActionForItemAtIndex(4);
    check!("a pause is said when it begins", said(&[t.paused]));
    open();
    check!("and by the empty panel", then_said(t.paused));

    // Something else in the moment before it is read. The time starts before the opening:
    // on a slow Mac that moment may be over, and then it is tried again.
    let before_it = |act: &dyn Fn()| {
        (0..5).any(|_| {
            app().close_panel();
            app().pause_until(0);
            app().store().clear().expect("cleared");
            spin(mtm, 0.05);
            heard::take();
            let start = std::time::Instant::now();
            app().open_panel(false);
            act();
            start.elapsed().as_secs_f64() < voice::PAUSE
        })
    };
    let quick = before_it(&|| app().pause_menu().performActionForItemAtIndex(4));
    check!("a pause that begins right after the panel opens is said once", quick && then_said(t.paused));
    let quick = before_it(&|| text("subito"));
    spin(mtm, voice::PAUSE + 0.3);
    check!("a first copy says nothing", quick && said(&[]));
    let quick = before_it(&|| _ = app().with_panel(|p| p.type_text("zzz")));
    check!("a search says only what it finds", quick && then_said(t.no_results));
    app().close_panel();
    app().store().clear().expect("cleared");
    spin(mtm, 0.05);
    app().open_panel(false);
    pause(true);
    heard::take();

    // The end of a pause.
    app().icon_menu().performActionForItemAtIndex(2);
    check!("and when somebody ends it", !app().paused() && said(&[t.did_resume]));
    app().close_panel();
    app().pause_until(0);
    app().resume_if_due();
    check!("with no pause nothing ends", said(&[]));
    app().pause_until(system::now() + 60_000);
    heard::take();
    app().resume_if_due();
    check!("nor before its time", app().paused() && said(&[]));
    app().apply(Settings { paused_until: system::now(), ..app().settings() });
    app().resume_if_due();
    app().resume_if_due();
    check!("its end is said once when the time is up", !app().paused() && said(&[t.did_resume]));
    app().pause_menu().performActionForItemAtIndex(0);
    check!("a pause for one copy is said", said(&[t.paused_for_next_copy]));
    text("segreto");
    check!("and its end, after that copy", !app().paused() && said(&[t.did_resume]));
    text("uno");
    check!("the copies after it say nothing", said(&[]) && titles("") == ["uno"]);

    // How many times, and the keys.
    ["due", "uno"].into_iter().for_each(text);
    let read = |s: &str| format!("{}, {s}, Notes, {}", t.text, t.now);
    let twice = format!("{}, {}", read("uno"), (t.copied_times)(2));
    open();
    down();
    check!("the arrows say how many times a clip was copied, and not its keys", said(&[&twice]));
    press(mtm, 35, "p", command);
    heard::take();
    (3..=10).for_each(|n| text(&format!("nota {n}")));
    wait(mtm, &|| clips(&page()).len() == 10);
    let table = find::<NSTableView>(&page()).remove(0);
    let label = |row: isize| {
        let cell = table.viewAtColumn_row_makeIfNecessary(0, row, true)?;
        Some(heard::fresh(cell.accessibilityLabel()?.to_string()))
    };
    let labels: Vec<_> = (0..table.numberOfRows()).filter_map(label).filter(|l| l.contains("Notes")).collect();
    let keys = |n: usize, l: &String| l.ends_with(&format!(", ⌘{}", n + 1));
    check!("the first nine rows say theirs", labels.len() == 10 && (0..9).all(|n| keys(n, &labels[n])));
    check!("the tenth has none", !labels[9].contains('⌘'));
    check!("after the rest", labels[0] == format!("{twice}, {}, ⌘1", t.is_pinned));

    // A name, however one leaves it.
    open();
    down();
    down();
    heard::take();
    press(mtm, 15, "r", command);
    write("Primo");
    press(mtm, 48, "\t", none);
    check!("a name is said once", said(&[&read("Primo")]));
    press(mtm, 15, "r", command);
    write("Secondo");
    let window = app().with_panel(|p| p.windows().0).expect("the panel");
    let search = find::<NSSearchField>(&page()).remove(0);
    window.makeFirstResponder(Some(&search));
    check!("also when the keyboard goes back to the search", then_said(&read("Secondo")));
    press(mtm, 15, "r", command);
    write("Terzo");
    press(mtm, 53, "\u{1b}", none);
    spin(mtm, 0.1);
    check!("not when it is not kept", said(&[]));
    press(mtm, 15, "r", command);
    write("Quarto");
    app().with_panel(|p| p.click(1, none));
    check!("a click on another clip says it too", then_said(&read("Quarto")) && name_field().is_none());

    // The actions of a row that is one of several.
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    let run = |id: i64, name: &str| {
        let actions = app().with_panel(|p| p.spoken_actions(id)).expect("the panel is open");
        let action = actions.iter().find(|a| a.name().to_string() == name).expect("the action");
        // SAFETY: the block is alive as long as its action.
        unsafe { &*action.handler() }.call(()).as_bool()
    };
    let pinned = |id: i64| app().store().clip(id).expect("clip").expect("exists").pinned;
    let choose_three = || {
        open();
        down();
        down();
        (0..2).for_each(|_| press(mtm, 125, "\u{F701}", NSEventModifierFlags::Shift));
        heard::take();
        app().with_panel(|p| p.chosen()).expect("the panel is open")
    };
    let three = choose_three();
    check!("three clips are chosen", three == ids[1..4]);
    check!("an action of one of them is about that one", {
        run(three[1], t.pin) && wait(mtm, &|| pinned(three[1])) && !pinned(three[0]) && !pinned(three[2])
    });
    check!("and says so", said(&[t.did_pin]) && app().with_panel(|p| p.chosen()) == Some(vec![three[1]]));
    app().toggle_pin(&[three[1]]);
    let three = choose_three();
    let gone = || app().deleted();
    check!("also to delete", run(three[1], t.delete) && wait(mtm, &|| !gone().is_empty()) && gone().len() == 1);
    check!("which is not what the keys do", heard::take()[0].starts_with(&format!("{}. ", t.did_delete)));
    press(mtm, 6, "z", command);
    for (target, which) in [(ids[1], "the clip"), (ids[2], "another clip")] {
        open();
        down();
        down();
        press(mtm, 15, "r", command);
        write("Quinto");
        heard::take();
        let done = run(target, t.delete) && wait(mtm, &|| gone().contains(&target));
        spin(mtm, 0.1);
        let (heard, title) = (heard::take(), voice::describe(target).expect("not erased yet"));
        let listed =
            clips(&page()).iter().any(|c| c.accessibilityLabel().is_some_and(|l| l.to_string().contains(&title)));
        check!(format!("while a name is written, deleting {which} ends that and takes it away"), {
            done && gone().len() == 1 && !listed && name_field().is_none()
        });
        let once = heard.len() == 1 && heard[0].starts_with(&format!("{}. ", t.did_delete));
        check!(format!("and says what comes next: {heard:?}"), once && !heard[0].contains(&title));
        press(mtm, 6, "z", command);
    }
    let three = choose_three();
    press(mtm, 8, "c", command);
    spin(mtm, 0.05);
    let all = format!("{}, {}", t.did_copy, (t.found)(three.len() as u64));
    check!("copying them all says how many they are", said(&[&all]));
    open();
    choose_three();
    press(mtm, 36, "\r", NSEventModifierFlags::Option);
    spin(mtm, 0.05);
    check!("one by one, only the first is copied", said(&[t.did_copy]));
    app().queue().stop();

    heard::listen(false);
    app().close_panel();
    spin(mtm, 0.05);
    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
}

/// How many of these clips are still in the history.
fn titles_of(ids: &[i64]) -> usize {
    let (store, deleted) = (app().store(), app().deleted());
    ids.iter().filter(|id| !deleted.contains(id) && matches!(store.clip(**id), Ok(Some(_)))).count()
}

/// The controls on show that VoiceOver could not name.
fn nameless(view: &NSView) -> Vec<String> {
    if view.isHidden() || view.downcast_ref::<ClipCell>().is_some() {
        return Vec::new();
    }
    let named = |l: Option<Retained<NSString>>| l.is_some_and(|l| !l.is_empty());
    let ok = if let Some(b) = view.downcast_ref::<NSPopUpButton>() {
        named(b.accessibilityLabel())
    } else if let Some(b) = view.downcast_ref::<NSButton>() {
        named(b.accessibilityLabel()) || !b.title().is_empty()
    } else if let Some(i) = view.downcast_ref::<NSImageView>() {
        named(i.accessibilityLabel()) || i.cell().is_some_and(|c| !c.isAccessibilityElement())
    } else if let Some(t) = view.downcast_ref::<NSTableView>() {
        named(t.accessibilityLabel())
    } else if let Some(p) = view.downcast_ref::<NSProgressIndicator>() {
        named(p.accessibilityLabel()) || !p.isAccessibilityElement()
    } else if let Some(l) = view.downcast_ref::<NSTextField>().filter(|l| !l.isEditable()) {
        !l.stringValue().is_empty() || l.cell().is_some_and(|c| !c.isAccessibilityElement())
    } else {
        true
    };
    let bad = (!ok).then(|| view.class().name().to_string_lossy().into_owned());
    bad.into_iter().chain(view.subviews().iter().flat_map(|v| nameless(&v))).collect()
}

pub(super) fn names(mtm: MainThreadMarker, board: &NSPasteboard) {
    let check = |window: &NSWindow, what: &str| {
        let bad = nameless(&window.contentView().expect("contents"));
        check!(format!("{what}: every control has a name {}", bad.join(", ")), bad.is_empty());
    };
    // What the test is worth.
    let (menu, image) = (NSPopUpButton::new(mtm), NSImageView::new(mtm));
    let found = [nameless(&menu).len(), nameless(&image).len()] == [1, 1];
    views::decorative(&image);
    check!("a menu and a picture with no name are found", found && nameless(&image).is_empty());

    // Moved, so that every button is there.
    let panel = Arrangement { spot: Some((50_000, 100_000)), ..Arrangement::default() };
    app().apply(Settings { panel, paste_directly: true, ..Settings::default() });
    app().open_panel(false);
    // The picture is the last one.
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(640, 400, 8, NSBitmapImageFileType::PNG))]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"nota")]]);
    press(mtm, 126, "\u{F700}", NSEventModifierFlags::empty());
    check!("the preview is open", preview(mtm).is_some());
    let (main, side) = app().with_panel(|p| p.windows()).expect("the panel is open");
    let side = side.expect("the preview");
    check(&main, "the panel");
    check(&side, "the preview");
    check!("the windows too", main.title().to_string() == "Copylatch" && side.title().to_string() == tr().preview);
    drop((main, side));
    app().close_panel();

    app().open_settings();
    let prefs = app().prefs().expect("the settings are open");
    for (tab, page) in ["general", "appearance", "history", "privacy", "about"].iter().enumerate() {
        prefs.select_tab(tab as isize);
        if tab == 0 {
            prefs.show_not_allowed();
        }
        spin(mtm, 0.1);
        check(&prefs.window(), page);
    }
    // Chosen without the mouse, which the button did not take.
    prefs.select_tab(0);
    spin(mtm, 0.1);
    heard::listen(true);
    let keys = system::describe(app().settings().hotkey);
    let page = prefs.window().contentView().expect("contents");
    let button = find::<NSButton>(&page).into_iter().find(|b| b.title().to_string() == keys).expect("the shortcut");
    let says = |s: &str| button.accessibilityLabel().is_some_and(|l| l.to_string().ends_with(s));
    let before = says(&keys);
    // SAFETY: a click with no sender is allowed.
    unsafe { button.performClick(None) };
    check!("the shortcut can be changed from the keyboard", before && says(tr().press_keys));
    check!("and says to press the keys", heard::take() == [tr().press_keys]);
    // SAFETY: as above.
    unsafe { button.performClick(None) };
    check!("or left as it was", says(&keys));
    prefs.window().close();
    drop((prefs, page, button));
    spin(mtm, 0.1);

    app().updates().offer(release("99.0.0"), None, true);
    let update = app().updates().window().expect("the update");
    check(&update.window(), "the update");
    update.set_busy(true);
    check(&update.window(), "the update on its way");
    check!("which is said", heard::take() == [tr().installing]);
    heard::listen(false);
    app().updates().close();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}
