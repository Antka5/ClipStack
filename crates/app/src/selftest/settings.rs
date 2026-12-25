//! First launch, notices, menus and the settings.

use super::helpers::{
    clips, copy, delete_all, drawing, edge_width, find, items, keyboard, painting, pause, press, press_in, says, spin,
    wait,
};
use super::{FAILED, SUMS};
use crate::app::app;
use crate::strings::tr;
use crate::trouble::Trouble;
use crate::views::{ClipCell, MenuIcon, rect};
use crate::voice::heard;
use crate::{settings_file, system, views};
use copylatch_core::settings::modifier;
use copylatch_core::{Hotkey, Kind, PanelPosition, Query, Settings, uti};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, available};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityMenuButtonRole, NSBitmapImageFileType, NSBitmapImageRep, NSButton,
    NSEventModifierFlags, NSEventTrackingRunLoopMode, NSEventType, NSFontAttributeName, NSGridView, NSImageView,
    NSMenu, NSMenuItem, NSPasteboard, NSPopUpButton, NSScrollView, NSStringDrawing, NSTableView, NSTextField, NSView,
    NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSData, NSDate, NSDictionary, NSIndexSet, NSPoint, NSRect, NSRunLoop, NSSize, NSString, NSURL,
};
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;

// MARK: First launch and notices

/// The first launch, and what an empty panel says.
pub(super) fn welcoming(mtm: MainThreadMarker, board: &NSPasteboard) {
    delete_all();
    let hotkey = Hotkey { key_code: 9, modifiers: modifier::CONTROL | modifier::OPTION };
    app().apply(Settings { hotkey, ..Settings::default() });
    let is_open = || app().with_panel(|_| ()).is_some();
    app().welcome();
    app().open_panel(false);
    app().close_panel();
    spin(mtm, 0.2);
    check!("who opens and closes the panel before the welcome does not see it again", !is_open());
    app().welcome();
    check!("the first launch opens the panel", wait(mtm, &is_open));
    check!("and not the settings", app().prefs().is_none());
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    app().open_panel(false);

    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    // What is in the middle of the list, from the top, and the room it takes.
    let lines = || {
        let on_page = |l: &NSTextField| l.convertRect_toView(l.bounds(), Some(&page));
        let mut lines: Vec<_> = find::<NSTextField>(&page)
            .into_iter()
            .filter(|l| !l.isHiddenOrHasHiddenAncestor() && !l.stringValue().is_empty() && !l.isEditable())
            .map(|l| (l.stringValue().to_string(), on_page(&l)))
            .filter(|(_, at)| (at.mid().x - page.bounds().mid().x).abs() < 0.6)
            .collect();
        lines.sort_by(|a, b| b.1.origin.y.total_cmp(&a.1.origin.y));
        lines
    };
    let said = || lines().into_iter().map(|l| l.0).collect::<Vec<_>>();
    // The search and the filters are over the list, the footer under it.
    let middle = || {
        let list = find::<NSScrollView>(&page)[0].frame();
        let all = lines().into_iter().map(|l| l.1).reduce(|a, b| {
            let bottom = a.origin.y.min(b.origin.y);
            NSRect::new(NSPoint::new(a.origin.x, bottom), NSSize::new(a.size.width, a.max().y.max(b.max().y) - bottom))
        });
        all.is_some_and(|all| (all.mid().y - list.mid().y).abs() < 1.1)
    };
    let t = tr();
    let start = [t.nothing_yet.to_string(), (t.then_press)(&system::describe(hotkey))];
    check!("an empty panel says what to do, with the real shortcut", said() == start && middle());
    let gap = lines().windows(2).map(|l| l[0].1.origin.y - l[1].1.max().y).next();
    check!(format!("one line under the other ({gap:?})"), gap == Some(6.0));
    let window = app().with_panel(|p| p.windows().0).expect("the panel");
    let usual = window.frame();
    window.setFrame_display(
        rect(usual.origin.x, usual.origin.y, usual.size.width + 60.0, usual.size.height + 90.0),
        true,
    );
    let gap = lines().windows(2).map(|l| l[0].1.origin.y - l[1].1.max().y).next();
    check!(format!("also in a larger panel ({gap:?})"), gap == Some(6.0) && said() == start);
    window.setFrame_display(usual, true);
    app().with_panel(|p| p.type_text("zzz"));
    check!("a search with no results says only that", said() == [t.no_results] && middle());
    app().with_panel(|p| p.type_text(""));
    check!("without a search it helps again", said() == start && middle());
    pause(true);
    check!("while paused it does not ask for a copy", said() == [t.paused] && middle());
    pause(false);
    check!("until the pause ends", said() == start && middle());
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"prima")]]);
    check!("with a clip there is nothing more to say", said().is_empty());
    app().close_panel();
    app().apply(Settings::default());
    spin(mtm, 0.05);
}

/// Shortcuts on keyboards that type something else, and the preview after them.
pub(super) fn other_keyboards(mtm: MainThreadMarker, board: &NSPasteboard) {
    let command = NSEventModifierFlags::Command;
    app().store().clear().expect("cleared");
    for (name, text) in [("Notes", "uno"), ("Mail", "due"), ("Safari", "tre"), ("Terminal", "quattro")] {
        copy(mtm, board, name, &[&[(uti::TEXT, text.as_bytes())]]);
    }
    let pinned = || app().store().rows(&Query::default(), None).expect("rows")[0].pinned;
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    check!("the preview shows the first clip", previewed(mtm, "Terminal"));
    press(mtm, 35, "з", command);
    check!("command-P pins on a Russian keyboard", pinned());
    press(mtm, 35, "з", command);
    check!("and unpins", !pinned());
    press(mtm, 51, "\u{7f}", command);
    check!("deleting a clip shows the next one", previewed(mtm, "Safari"));
    app().with_panel(|p| p.type_text("uno"));
    check!("searching shows what is found", previewed(mtm, "Notes"));
    app().with_panel(|p| p.type_text(""));
    // French keyboards type digits only with Shift.
    press(mtm, 19, "é", command);
    let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    let closed = app().with_panel(|_| ()).is_none();
    check!("command-2 uses the second clip on a French keyboard", closed && text.as_deref() == Some("due"));
    app().close_panel();
    spin(mtm, 0.05);
}

/// Whether the preview says where a clip came from.
fn previewed(mtm: MainThreadMarker, app_name: &str) -> bool {
    (0..20).any(|_| {
        spin(mtm, 0.05);
        let page = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView());
        page.is_some_and(|p| says(&p, app_name))
    })
}

/// Copies are confirmed, new ones and those taken from the panel.
pub(super) fn confirming(mtm: MainThreadMarker, board: &NSPasteboard) {
    let set = |sound, name: &str| app().apply(Settings { sound, sound_name: name.into(), ..app().settings() });
    let choose = |flags| {
        app().open_panel(false);
        spin(mtm, 0.1);
        press(mtm, 36, "\r", flags);
    };
    let before = app().last_sound();
    set(false, "dot");
    choose(NSEventModifierFlags::empty());
    check!("with sounds off, choosing a clip is silent", before != Some("dot") && app().last_sound() == before);
    set(true, "dot");
    choose(NSEventModifierFlags::empty());
    check!("choosing a clip plays the sound", app().last_sound() == Some("dot"));
    set(true, "glass");
    choose(NSEventModifierFlags::Shift);
    check!("and so does its plain text", app().last_sound() == Some("glass"));
    set(true, "dot");
    (0..2).for_each(|_| app().press_shortcut());
    keyboard(mtm, NSEventType::FlagsChanged, 55, "", NSEventModifierFlags::empty(), false);
    check!("and letting go of the shortcut", app().last_sound() == Some("dot"));
    set(true, "latch");
    app().use_clip(-1, false, false);
    check!("a clip that is gone plays nothing", app().last_sound() == Some("dot"));
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"con un suono")]]);
    check!("a new copy plays the sound", app().last_sound() == Some("latch"));
    set(false, "pop");
}

/// Notifications: when there is one, for how long, and what if macOS does not want them.
/// None is ever shown here.
pub(super) fn notifying(mtm: MainThreadMarker, board: &NSPasteboard) {
    use std::time::Instant;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let last = || app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).max();
    let set = |notify| app().apply(Settings { notify, ..Settings::default() });
    set(false);
    text("senza avviso");
    check!("nothing is shown to those who did not ask", app().notified().is_none());
    set(true);
    text("segreto uno");
    let first = Instant::now();
    check!("a copy has a notification", app().notified().is_some() && app().notified() == last());
    spin(mtm, 1.5);
    text("segreto due");
    let second = Instant::now();
    check!("the next one takes its place", app().notified() == last());
    while app().notified().is_some() && second.elapsed().as_secs_f64() < 8.0 {
        spin(mtm, 0.05);
    }
    let seconds = second.elapsed().as_secs_f64();
    let whole = first.elapsed().as_secs_f64() > 6.0;
    check!(format!("its text does not stay: {seconds:.1} s"), whole && (4.9..7.0).contains(&seconds));

    let clip = |s: &str| {
        text(s);
        last().expect("a clip")
    };
    let id = clip("segreto tre");
    app().open_panel(false);
    app().delete(&[id - 1]);
    let kept = app().notified() == Some(id);
    app().delete(&[id]);
    check!("it goes at once with its clip, and not with another", kept && app().notified().is_none());
    app().close_panel();
    spin(mtm, 0.05);
    clip("segreto quattro");
    app().clear();
    check!("and with the history", app().notified().is_none());

    // What macOS answers.
    set(false);
    app().open_settings();
    let prefs = app().prefs().expect("the settings are open");
    prefs.select_tab(0);
    let height = || prefs.window().frame().size.height;
    let usual = height();
    check!("the settings say nothing of it", prefs.notifying() == (false, false));
    prefs.click_notify();
    check!("one can ask for them", prefs.notifying() == (true, false) && app().settings().notify);
    heard::listen(true);
    app().told_to_notify(false);
    check!("if macOS refuses, the box goes off and says why", {
        prefs.notifying() == (false, true) && height() > usual
    });
    check!("what the user wants is not forgotten", app().settings().notify);
    check!("also to those who cannot see it", heard::take() == [tr().may_not_notify]);
    app().told_to_notify(false);
    check!("once", heard::take().is_empty() && prefs.notifying() == (false, true));
    app().told_to_notify(true);
    check!("allowed later, it comes back on by itself", { prefs.notifying() == (true, false) && height() == usual });
    app().told_to_notify(false);
    let off = settings_file::Pairs::from([("notify".into(), "0".into())]);
    let taken = settings_file::apply(&off).is_ok();
    // It is another window by now.
    let prefs = app().prefs().expect("the settings are open");
    check!("turned off by a file there is nothing to say", taken && prefs.notifying() == (false, false));
    app().told_to_notify(true);
    check!("and it stays off", prefs.notifying() == (false, false) && !app().settings().notify);
    prefs.click_notify();
    heard::listen(false);
    prefs.click_notify();
    app().told_to_notify(true);
    check!("a late answer does not turn it on again", prefs.notifying() == (false, false) && !app().settings().notify);
    prefs.window().close();
    drop(prefs);
    set(false);
    spin(mtm, 0.6);
}

// MARK: Menus

/// The menu bar icon as macOS shows it at this scale: how opaque each pixel is, from the
/// top left. Saved too, if there is a folder.
fn icon_pixels(state: MenuIcon, scale: usize, dir: Option<&Path>) -> Vec<u8> {
    let side = 18 * scale;
    let png = drawing(side as isize, side as isize, NSBitmapImageFileType::PNG, || {
        let all = NSRect::new(NSPoint::ZERO, NSSize::new(side as f64, side as f64));
        views::menu_icon(state).drawInRect(all);
    });
    if let Some(dir) = dir {
        std::fs::write(dir.join(format!("icon-{state:?}@{scale}x.png").to_lowercase()), &png).expect("saved");
    }
    let rep = NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(&png)).expect("pixels");
    let opacity = |x, y| rep.colorAtX_y(x as isize, y as isize).map_or(0.0, |c| c.alphaComponent());
    (0..side * side).map(|i| (opacity(i % side, i / side) * 255.0).round() as u8).collect()
}

/// What the menu bar icon says, and for how long.
pub(super) fn menu_bar(mtm: MainThreadMarker, board: &NSPasteboard, dir: Option<&Path>) {
    use std::time::Instant;
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let rests = || wait(mtm, &|| app().icon() == MenuIcon::Rest);
    check!("the icon rests", rests());
    text("uno");
    check!("after a copy the icon says so", app().icon() == MenuIcon::Copied);
    app().queue_changed();
    check!("also when the number next to it changes", app().icon() == MenuIcon::Copied);
    spin(mtm, 0.25);
    text("due");
    let second = Instant::now();
    let ended = rests();
    let seconds = second.elapsed().as_secs_f64();
    check!(format!("a second copy is shown as long as the first: {seconds:.2} s"), ended && seconds > 0.4);
    // As while a menu is open.
    text("con un menu");
    let start = Instant::now();
    while app().icon() == MenuIcon::Copied && start.elapsed().as_secs_f64() < 2.0 {
        let soon = NSDate::dateWithTimeIntervalSinceNow(0.05);
        // SAFETY: a constant of AppKit.
        NSRunLoop::currentRunLoop().runMode_beforeDate(unsafe { NSEventTrackingRunLoopMode }, &soon);
    }
    let seconds = start.elapsed().as_secs_f64();
    check!(format!("an open menu does not hold it: {seconds:.2} s"), (0.4..1.5).contains(&seconds));
    pause(true);
    check!("a pause has an icon of its own", app().icon() == MenuIcon::Paused);
    let clip = app().store().rows(&Query::default(), None).expect("rows")[0].id;
    app().use_clip(clip, false, false);
    check!("which stays when a clip is chosen", app().icon() == MenuIcon::Paused);
    pause(false);
    check!("and goes with the pause", app().icon() != MenuIcon::Paused && rests());
    app().apply(Settings { flash_icon: false, ..Settings::default() });
    text("tre");
    check!("without the blink the icon rests", app().icon() == MenuIcon::Rest);
    app().apply(Settings::default());

    let states = [MenuIcon::Rest, MenuIcon::Copied, MenuIcon::Paused, MenuIcon::NotSaved];
    for scale in [1, 2] {
        let all = states.map(|s| icon_pixels(s, scale, dir));
        let differ = |a: usize, b: usize| all[a].iter().zip(&all[b]).filter(|(a, b)| a.abs_diff(**b) > 64).count();
        let least = (0..4).flat_map(|a| (0..a).map(move |b| (a, b))).map(|(a, b)| differ(a, b)).min();
        check!(
            format!("at {scale}x the icons differ in {least:?} pixels or more"),
            least.is_some_and(|n| n > 30 * scale * scale)
        );
        // Two bars, 2 points wide and 1 apart, with nothing around them.
        let line = |y: usize| (9 * scale..18 * scale).map(move |x| y * 18 * scale + x);
        let column = |i: usize| matches!(i / scale, 2 | 3 | 5 | 6);
        let sharp = (12 * scale..17 * scale)
            .all(|y| line(y).enumerate().all(|(i, at)| all[2][at] == if column(i) { 255 } else { 0 }));
        check!(format!("at {scale}x the bars of the pause are sharp"), sharp);
    }
    check!("they follow the color of the menu bar", states.iter().all(|s| views::menu_icon(*s).isTemplate()));

    let font: Retained<AnyObject> = views::menu_number_font().into();
    // SAFETY: AppKit's own name, with the type it wants.
    let look = unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font]) };
    // SAFETY: the same.
    let width = |s: &str| unsafe { NSString::from_str(s).sizeWithAttributes(Some(&look)) }.width;
    let widths: Vec<f64> = (1..=12).map(|left| width(&views::menu_number(left, 12))).collect();
    let still = widths.iter().all(|w| (w - widths[0]).abs() < 0.01);
    check!(format!("the number is always {:.2} points wide", widths[0]), still && widths[0] > 10.0);
    check!("one that began short stays short", views::menu_number(9, 9) == "9");
    check!("and at the end there is none", views::menu_number(0, 12).is_empty());
}

/// The items of a menu that do something, with their keys as they are given to macOS.
fn keys_in(menu: &NSMenu) -> Vec<(String, String)> {
    let written = |i: &NSMenuItem| {
        let (key, flags) = (i.keyEquivalent().to_string(), i.keyEquivalentModifierMask());
        let down = [
            (NSEventModifierFlags::Control, "⌃"),
            (NSEventModifierFlags::Option, "⌥"),
            (NSEventModifierFlags::Shift, "⇧"),
            (NSEventModifierFlags::Command, "⌘"),
        ];
        let down: String = down.iter().filter(|(f, _)| flags.contains(*f)).map(|(_, s)| *s).collect();
        if key.is_empty() { key } else { down + &key }
    };
    let real = menu.itemArray().iter().filter(|i| i.action().is_some()).collect::<Vec<_>>();
    real.iter().map(|i| (i.title().to_string(), written(i))).collect()
}

/// Chooses from the menus without opening them: an open menu would show up on the
/// screen and wait there for a real click.
pub(super) fn menus(mtm: MainThreadMarker) {
    let (gear, icon) = (app().gear_menu(), app().icon_menu());
    let item = |title: &str, action: &str, key: &str| (title.to_string(), action.to_string(), key.to_string());
    let expected = [
        item(tr().new_text, "newText:", "n"),
        item("", "", ""),
        item(tr().about_copylatch, "openAbout:", ""),
        item(tr().look_for_updates, "checkUpdates:", ""),
        item(tr().open_settings, "openSettings:", ","),
        item("", "", ""),
        item(tr().quit, "quit:", ""),
    ];
    check!("the menu of the gear has the usual items of an app", items(&gear) == expected);
    let command = |index| gear.itemAtIndex(index).map(|i| i.keyEquivalentModifierMask());
    let given = [0, 4].iter().all(|i| command(*i) == Some(NSEventModifierFlags::Command));
    check!("with ⌘N next to a new text and ⌘, to the settings", given);
    let mut same = expected.to_vec();
    same[0].2.clear();
    same[4].2.clear();
    check!("the menu of the icon ends with the same ones", items(&icon).ends_with(&same[2..]));
    check!("and begins with a new text too", items(&icon)[0] == same[0]);
    let shortcuts = |menu: &NSMenu| -> Vec<_> { keys_in(menu).into_iter().filter(|i| !i.1.is_empty()).collect() };
    let opens = |keys: &str| vec![(tr().open_history.to_string(), keys.to_string())];
    check!("and says how else to open the panel, but no keys that only work there", shortcuts(&icon) == opens("⇧⌘c"));
    let every = modifier::CONTROL | modifier::OPTION | modifier::SHIFT | modifier::COMMAND;
    app().apply(Settings { hotkey: Hotkey { key_code: 111, modifiers: every }, ..app().settings() });
    check!("also with a key that has a name", shortcuts(&app().icon_menu()) == opens("⌃⌥⇧⌘\u{F70F}"));
    app().apply(Settings { hotkey: Settings::default().hotkey, ..app().settings() });
    app().set_shortcut_refused(true);
    check!("not one that macOS refused", shortcuts(&app().icon_menu()).is_empty());
    app().set_shortcut_refused(false);
    for menu in [&gear, &icon] {
        menu.update();
        let real = || menu.itemArray().iter().filter(|i| !i.isSeparatorItem()).collect::<Vec<_>>();
        check!("every item can be chosen", real().iter().all(|i| i.isEnabled()));
        let icons = real().iter().filter(|i| i.image().is_some()).count();
        check!(
            "and has an icon where menus have them",
            icons == if available!(macos = 26.0) { real().len() } else { 0 }
        );
    }

    // Quit is the one left out: it would end the tests too.
    let is_open = || app().with_panel(|_| ()).is_some();
    let choose = |index: isize| {
        app().open_panel(false);
        spin(mtm, 0.05);
        let button = app().with_panel(|p| p.gear()).flatten().expect("the gear");
        let opens = button.action().is_some_and(|a| a.name() == c"openMenu:") && button.target().is_some();
        let label = button.accessibilityLabel().map(|l| l.to_string());
        // SAFETY: the constant is AppKit's own.
        let role = button.accessibilityRole().is_some_and(|r| *r == *unsafe { NSAccessibilityMenuButtonRole });
        check!("the gear opens a menu, and says so", opens && role && label.as_deref() == Some(tr().settings_and_more));
        app().gear_menu().performActionForItemAtIndex(index);
        spin(mtm, 0.3);
    };
    let page = || app().prefs().map(|p| (p.page_name(), p.window().frame().size));
    let close = || {
        if let Some(p) = app().prefs() {
            p.window().close();
        }
        spin(mtm, 0.1);
    };
    choose(2);
    let about = page();
    check!("About opens its page", about.as_ref().is_some_and(|p| p.0 == tr().about) && !is_open());
    close();
    choose(4);
    let first = page();
    check!("Settings opens the first page", first.as_ref().is_some_and(|p| p.0 == tr().general) && !is_open());
    app().open_about();
    spin(mtm, 0.6);
    check!("About turns the page of an open window", about.is_some() && page() == about && about != first);
    app().open_settings();
    spin(mtm, 0.1);
    check!("Settings leaves it where it is", page() == about);
    close();

    // Still the feed that does not exist, from the tests of the updates.
    let told = &app().updates().told;
    told.take();
    choose(3);
    check!("Check for Updates closes the panel", !is_open());
    let answered = (0..100).any(|_| {
        spin(mtm, 0.05);
        !told.borrow().is_empty()
    });
    check!("and gives an answer", answered);
    told.take();

    app().open_panel(false);
    spin(mtm, 0.05);
    press(mtm, 43, ",", NSEventModifierFlags::Command);
    check!("⌘, still opens the settings right away", app().prefs().is_some() && !is_open());
    close();
}

/// Where the keys are written: at the bottom of the panel, in its first row, in the menus
/// and on the buttons of the preview.
pub(super) fn commands(mtm: MainThreadMarker, board: &NSPasteboard) {
    let (none, shift) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Shift);
    let command = NSEventModifierFlags::Command;
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    // What is written at the right of the rows, from the top.
    let rows = || {
        spin(mtm, 0.05);
        let mut all = clips(&page());
        all.sort_by(|a, b| {
            let top = |c: &ClipCell| c.convertRect_toView(c.bounds(), None).origin.y;
            top(b).total_cmp(&top(a))
        });
        all.iter().map(|c| find::<NSTextField>(c)[2].stringValue().to_string()).collect::<Vec<_>>()
    };
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let escape = || press(mtm, 53, "\u{1b}", none);
    let t = tr();
    let first = format!("↩ {}    ↑↓ {}", t.key_copy, t.key_choose);
    let one = format!("↩ {}    ⌘P {}    ⌘⌫ {}", t.key_copy, t.key_pin, t.key_delete);
    let together = format!("↩ {}    ⌥↩ {}    ⌘⌫ {}", t.key_copy, t.key_one_by_one, t.key_delete);
    let apart = format!("⌥↩ {}    ⌘P {}    ⌘⌫ {}", t.key_one_by_one, t.key_pin, t.key_delete);
    let name = format!("↩ {}    ⎋ {}", t.key_save, t.key_cancel);

    delete_all();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    app().open_panel(false);
    check!("an empty panel teaches no key", footer().is_empty());
    let png = painting(300, 200, 3, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), (uti::CHROMIUM_SOURCE, b"https://example.com/foto")]]);
    check!("a first copy brings them", footer() == first && rows() == ["↩"]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"due"), (uti::HTML, b"<b>due</b>")]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"uno")]]);
    check!("with nothing selected, the first row is the one of return", {
        footer() == first && rows() == ["↩", "⌘2", "⌘3"]
    });
    down(none);
    check!("once one is, the bottom says what can be done with it", footer() == one);
    check!("and the first row has its number back", rows() == ["⌘1", "⌘2", "⌘3"]);
    press(mtm, 15, "r", command);
    check!("while a clip gets a name, the bottom says how to end", footer() == name);
    app().troubles().set(Trouble::Copy, true);
    app().with_panel(|p| p.update_footer());
    check!("before anything that is broken", footer() == name);
    escape();
    check!("which comes before the keys", footer() == t.copy_not_saved);
    app().troubles().set(Trouble::Copy, false);
    app().with_panel(|p| p.update_footer());
    check!("then they are the ones of a clip again", footer() == one);
    down(shift);
    check!("several texts have their own", footer() == together);
    check!("and their numbers", rows() == ["1", "2", "⌘3"]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"zero")]]);
    check!("also after a new copy", footer() == together && rows() == ["⌘1", "1", "2", "⌘4"]);
    down(shift);
    check!("with a picture they only go one by one", footer() == apart);
    let several = app().with_panel(|p| p.clip_menu(2)).expect("the panel is open");
    let item = |title: &str, keys: &str| (title.to_string(), keys.to_string());
    check!("as in their menu", {
        let delete = (t.delete_clips)(3);
        keys_in(&several) == [item(t.one_by_one, "⌥\r"), item(t.pin, "⌘p"), item(&delete, "⌘\u{8}")]
    });
    escape();
    check!("with none of them again, it is as on opening", footer() == first && rows()[0] == "↩");
    app().with_panel(|p| p.type_text("niente di simile"));
    check!("a search that finds nothing teaches no key", footer().is_empty());
    escape();
    check!("and leaves them as they were", footer() == first && rows()[0] == "↩");

    // Pinned ones. The first clip stays in the first row when it is.
    let one_pinned = one.replace(t.key_pin, t.key_unpin);
    let apart_pinned = apart.replace(t.key_pin, t.key_unpin);
    down(none);
    press(mtm, 35, "p", command);
    check!("with a pinned clip the same key takes the pin away, and says so", footer() == one_pinned);
    press(mtm, 35, "p", command);
    check!("then it pins again", footer() == one);
    let id = |kind| app().store().rows(&Query::default(), Some(kind)).expect("rows")[0].id;
    let two = [id(Kind::Text), id(Kind::Image)];
    app().toggle_pin(&two);
    app().with_panel(|p| p.select_first());
    down(shift);
    check!("so with several, when all are pinned", footer() == apart_pinned);
    down(shift);
    check!("and not with one that is not", footer() == apart);
    let sums = |f: &dyn Fn()| {
        let before = SUMS.load(Relaxed);
        f();
        SUMS.load(Relaxed) - before
    };
    let step = |down| move || _ = app().with_panel(|p| p.extend(down));
    check!("each change looks at the clips once", sums(&step(true)) == 1 && sums(&step(false)) == 1);
    check!("also when it changes what the keys do", {
        sums(&step(false)) == 1 && footer() == apart_pinned && sums(&step(true)) == 1 && footer() == apart
    });
    app().with_panel(|p| p.extend(false));
    press(mtm, 35, "p", command);
    check!("without their pins, the key is to pin again", footer() == apart);
    escape();

    // The row of the text with a format, and the one of the picture.
    let menu = |row: isize| keys_in(&app().with_panel(|p| p.clip_menu(row)).expect("the panel is open"));
    let tips = || {
        app().with_panel(|p| p.update_preview());
        let side = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("the preview");
        let tip = |b: &NSButton| b.toolTip().map(|t| t.to_string()).unwrap_or_default();
        find::<NSButton>(&side).iter().map(|b| (b.title().to_string(), tip(b))).collect::<Vec<_>>()
    };
    let never = item(&(t.never_save_from)("Safari"), "");
    let rest = |keys: &[(String, String)]| [keys, &[never.clone(), item(t.delete, "⌘\u{8}")]].concat();
    let (edit, pin, rename) = (item(t.edit, "⌘e"), item(t.pin, "⌘p"), item(t.rename, "⌘r"));
    let share = item(t.share, "");
    check!("the menu of a clip says its keys, and copying is always the same one", {
        let copies = [item(t.copy, "⌘c"), item(t.copy_plain, "⇧\r")];
        menu(3) == rest(&[&copies[..], &[edit.clone(), pin.clone(), rename.clone(), share.clone()]].concat())
    });
    check!("so do the buttons of the preview", {
        tips() == [item(t.pin, "⌘P"), item(t.edit, "⌘E"), item(t.copy_plain, "⇧↩")]
    });
    let real = [item(t.copy, "⌘c"), pin.clone(), rename.clone(), item(t.save_image, "⌘s"), item(t.open_page, "⌘o")];
    check!("a picture has others", menu(4) == rest(&[&real[..], std::slice::from_ref(&share)].concat()));
    check!("in the preview too", { tips() == [item(t.pin, "⌘P"), item(t.save, "⌘S"), item(t.open_page, "⌘O")] });
    app().apply(Settings { paste_directly: true, ..app().settings() });
    // Not the real key: with the menu open it would paste, whatever item one had gone to.
    let pastes = [item(t.paste, "↩"), item(t.paste_plain, "⇧\r"), item(t.copy, "⌘c")];
    check!("return is only next to Paste", menu(3) == rest(&[&pastes[..], &[edit, pin, rename, share]].concat()));
    let icons = |menu: &NSMenu| {
        let real: Vec<_> = menu.itemArray().iter().filter(|i| i.action().is_some()).collect();
        (real.iter().filter(|i| i.image().is_some()).count(), real.len())
    };
    let all = [icons(&app().with_panel(|p| p.clip_menu(3)).expect("the panel is open")), icons(&several)];
    let wanted = |n: usize| if available!(macos = 26.0) { n } else { 0 };
    check!("each item has a symbol where menus have them", all.iter().all(|(some, n)| *some == wanted(*n)));
    app().close_panel();
    app().apply(Settings::default());
}

// MARK: Settings

pub(super) fn settings_pages(mtm: MainThreadMarker) {
    let gone = "com.example.gone";
    let mut ignored = Settings::default().ignored_apps;
    ignored.push(gone.into());
    app().apply(Settings { ignored_apps: ignored.clone(), ..Settings::default() });
    app().open_settings();
    let prefs = app().prefs().expect("the settings are open");
    let window = prefs.window();
    let page = || prefs.window().contentView().expect("contents");

    let groups: [(&str, &[f64]); 5] = [
        (tr().general, &[0.0, 0.0, 12.0, 0.0, 0.0, 0.0, 12.0, 0.0, 0.0]),
        (tr().appearance, &[0.0, 0.0, 12.0, 0.0]),
        (tr().history, &[0.0, 0.0, 0.0, 12.0, 0.0, 0.0, 0.0, 0.0, 12.0, 0.0]),
        (tr().privacy, &[0.0, 0.0, 0.0, 12.0]),
        (tr().about, &[]),
    ];
    let (mut titled, mut level, mut grouped) = (true, true, true);
    for (tab, (name, group)) in groups.into_iter().enumerate() {
        prefs.select_tab(tab as isize);
        spin(mtm, 0.4);
        titled &= window.title().to_string() == name;
        let widths: Vec<f64> = find::<NSPopUpButton>(&page())
            .iter()
            .filter(|m| m.accessibilityLabel().is_none_or(|l| l.to_string() != tr().play_sound))
            .map(|m| m.alignmentRectForFrame(m.frame()).size.width)
            .collect();
        level &= widths.windows(2).all(|w| (w[0] - w[1]).abs() < 0.5);
        let above: Vec<f64> = find::<NSGridView>(&page())
            .iter()
            .flat_map(|g| (0..g.numberOfRows()).map(|r| g.rowAtIndex(r).topPadding()).collect::<Vec<_>>())
            .collect();
        grouped &= above == group;
    }
    check!("the window has the name of its page", titled);
    check!("the menus of a page are all as wide", level);
    check!("the settings are in groups", grouped);

    prefs.select_tab(0);
    spin(mtm, 0.4);
    heard::listen(true);
    let keys = system::describe(app().settings().hotkey);
    let button = find::<NSButton>(&page()).into_iter().find(|b| b.title().to_string() == keys).expect("the shortcut");
    let wide = button.frame().size.width;
    let shows = |s: &str| button.title().to_string() == s;
    check!("the shortcut looks like a field", edge_width(&button) == 1.0);
    // SAFETY: a click with no sender is allowed.
    unsafe { button.performClick(None) };
    check!("which shows that it is waiting", edge_width(&button) == 2.0 && heard::take() == [tr().press_keys]);
    for (what, flags) in [("a letter", NSEventModifierFlags::empty()), ("⇧ alone", NSEventModifierFlags::Shift)] {
        press_in(mtm, window.clone(), 3, "f", flags);
        let told = shows(tr().needs_modifier) && heard::take() == [tr().needs_modifier];
        check!(format!("{what} is refused, and it says why"), told);
        check!("while it still waits", edge_width(&button) == 2.0 && button.frame().size.width == wide);
    }
    press_in(mtm, window.clone(), 53, "\u{1b}", NSEventModifierFlags::empty());
    check!("Escape leaves the shortcut as it was", shows(&keys) && edge_width(&button) == 1.0);
    heard::listen(false);

    prefs.select_tab(3);
    spin(mtm, 0.4);
    let table = find::<NSTableView>(&page()).pop().expect("the ignored apps");
    let remove = find::<NSButton>(&page()).into_iter().find(|b| b.title().to_string() == tr().remove).expect("Remove");
    let mut named = true;
    for (row, id) in ignored.iter().enumerate() {
        let cell = table.viewAtColumn_row_makeIfNecessary(0, row as isize, true).expect("a row");
        let installed = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id));
        let expected = match id.as_str() {
            _ if installed.is_some() => None,
            "com.1password.1password" => Some("1Password"),
            "com.agilebits.onepassword7" => Some("1Password 7"),
            "com.bitwarden.desktop" => Some("Bitwarden"),
            "org.keepassxc.keepassxc" => Some("KeePassXC"),
            other => Some(other),
        };
        named &= expected.is_none_or(|name| says(&cell, name));
        named &= !find::<NSImageView>(&cell).is_empty() && cell.toolTip().is_some_and(|t| t.to_string() == *id);
    }
    check!("the ignored apps have a name and an icon", named);
    // The name shares its line with the first app, and does not stand above it.
    let line = |v: &NSView, s: &str| {
        let label = find::<NSTextField>(v).into_iter().find(|l| s.is_empty() || l.stringValue().to_string() == s);
        let label = label.expect("a text");
        let f = label.convertRect_toView(label.bounds(), None);
        f.origin.y + f.size.height - label.firstBaselineOffsetFromTop()
    };
    let first = table.viewAtColumn_row_makeIfNecessary(0, 0, true).expect("a row");
    let (name, app_name) = (line(&page(), &format!("{}{}", tr().ignored_apps, tr().colon)), line(&first, ""));
    check!(format!("their title is on the line of the first ({name}, {app_name})"), (name - app_name).abs() <= 1.0);
    check!("nothing to remove until an app is chosen", !remove.isEnabled());
    table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(ignored.len() - 1), false);
    check!("then there is", remove.isEnabled());
    // SAFETY: a click with no sender is allowed.
    unsafe { remove.performClick(None) };
    check!("and it goes", !app().settings().ignored_apps.iter().any(|a| a == gone));
    let app_url = |path: &str| NSURL::fileURLWithPath(&NSString::from_str(path));
    prefs.add_apps(&NSArray::from_retained_slice(&[
        app_url("/System/Applications/Calculator.app"),
        app_url("/System/Applications/Chess.app"),
        app_url("/System/Applications/Calculator.app"),
    ]));
    let added = &app().settings().ignored_apps;
    check!(
        "several apps are added together, each one once",
        added.ends_with(&["com.apple.calculator", "com.apple.Chess"].map(String::from))
    );
    check!("the button follows the choice", remove.isEnabled() == (table.selectedRow() >= 0));

    // Whatever was on show comes back, but the page about the app, which is in the menus.
    let on_show = || app().prefs().map(|p| (p.page_name(), p.window().frame().size));
    let close = || {
        if let Some(p) = app().prefs() {
            p.window().close();
        }
        spin(mtm, 0.1);
    };
    let left = on_show();
    drop((prefs, window, button, table, remove, first));
    close();
    app().open_settings();
    check!("the settings open where they were left", left.is_some() && on_show() == left);
    app().open_about();
    close();
    app().open_settings();
    check!("which a look at About does not change", on_show() == left);
    app().open_about();
    for tab in [2, 4] {
        if let Some(p) = app().prefs() {
            p.select_tab(tab);
        }
        spin(mtm, 0.4);
    }
    close();
    app().open_settings();
    let about = on_show().is_some_and(|(name, _)| name == tr().about);
    check!("unless About is then chosen in the window", about);
    if let Some(p) = app().prefs() {
        p.select_tab(0);
    }
    close();
    app().apply(Settings::default());
}
