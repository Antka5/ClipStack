//! The history file: importing from Maccy, errors, damage, and one app at a time.

use super::helpers::{
    Item, copy, delete_all, filters, find, in_maccy, items, keyboard, make_maccy, meddle, newest, origin, painting,
    pause, press, press_in, says, shoot, spin, titles, unpin_all, wait, wait_long, write_items,
};
use super::{ALERTS, FAILED, GIVEN, IMPORTED, IN_USE, MACCY, PASSING, REFUSES, STEPS, maccy_history};
use crate::app::app;
use crate::editor::Editor;
use crate::maccy::{self, End};
use crate::strings::tr;
use crate::trouble::Trouble;
use crate::views::MenuIcon;
use crate::voice::heard;
use crate::{alone, settings_file, system};
use copylatch_core::maccy::{Closed, Left};
use copylatch_core::{Capture, Hotkey, PanelPosition, Query, Representation, Settings, Store, uti};
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSAppearance, NSApplication, NSBitmapImageFileType, NSButton, NSEventModifierFlags, NSEventType, NSPasteboard,
    NSScrollView, NSTextField,
};
use objc2_foundation::{NSNotification, NSString, ns_string};
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;

// MARK: Import from Maccy

/// Those who come from Maccy begin with its history.
pub(super) fn importing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path, shots: Option<&Path>) {
    unpin_all();
    delete_all();
    app().finish_deleting();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    app().close_panel();
    ALERTS.take();
    let t = tr();
    let none = NSEventModifierFlags::empty();
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let button = || {
        let all = find::<NSButton>(&page()).into_iter();
        let mut named = all.filter(|b| b.title().to_string() == t.import_from_maccy);
        named.find(|b| !b.isHiddenOrHasHiddenAncestor())
    };
    let over = |titles: &[&str]| {
        let over = wait_long(mtm, &|| !app().imports().is_running() && ALERTS.with_borrow(|a| !a.is_empty()));
        let said = ALERTS.take();
        if said != titles {
            println!("     told {said:?}, not {titles:?}");
        }
        over && said == titles
    };
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();

    MACCY.set(None);
    app().open_panel(false);
    spin(mtm, 0.05);
    check!("without Maccy the empty panel has no button", button().is_none() && !footer().contains(t.key_import));
    press(mtm, 36, "\r", none);
    check!("and Return does nothing", !app().imports().is_running());
    app().close_panel();

    let png = painting(900, 600, 7, NSBitmapImageFileType::PNG);
    std::fs::write(dir.join("one.png"), &png).expect("written");
    let notes = "com.apple.Notes";
    let mut sql = in_maccy(1, 5, notes, "", "ultimo", uti::TEXT, "ultimo");
    sql += &in_maccy(2, 60, notes, "", "", uti::PNG, "readfile('one.png')");
    sql += &in_maccy(3, 90, notes, "b", "La mia firma", uti::TEXT, "Cordiali saluti");
    sql += &in_maccy(4, 100, "com.bitwarden.desktop", "", "segreto", uti::TEXT, "segreto");
    sql += &(5..=250)
        .map(|i| in_maccy(i, 100 + i, notes, "", &format!("riga {i}"), uti::TEXT, &format!("riga {i}")))
        .collect::<String>();
    make_maccy(dir, &sql);
    let whole = (t.imported)(249);
    let key = |n: usize| format!("ghp_{n:0>8}aB3dE5fG7hJ9kL1mN2pQ4rS6tU8v");

    heard::listen(true);
    app().open_panel(false);
    spin(mtm, 0.1);
    let b = button();
    check!("with Maccy there is a button", b.is_some() && footer().contains(t.key_import));
    let list = find::<NSScrollView>(&page())[0].frame();
    let inside = b.as_ref().is_some_and(|b| {
        let at = b.convertRect_toView(b.bounds(), Some(&page()));
        at.origin.y > list.origin.y && at.max().y < list.max().y && (at.mid().x - page().bounds().mid().x).abs() < 1.0
    });
    check!("in the middle, and it is not a filter", inside && filters(&page()).len() == 5);
    app().with_panel(|p| p.type_text("zzz"));
    check!("not during a search", button().is_none());
    app().with_panel(|p| p.type_text(""));
    pause(true);
    check!("nor while paused", button().is_none() && !footer().contains(t.key_import));
    pause(false);
    check!("then it is back", button().is_some());
    if let Some(dir) = shots {
        for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
            let look = NSAppearance::appearanceNamed(&NSString::from_str(look));
            NSApplication::sharedApplication(mtm).setAppearance(look.as_deref());
            spin(mtm, 0.4);
            let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
            check!(format!("screenshot: import, {name}"), shoot(&[window], &dir.join(format!("import-{name}.png"))));
        }
        NSApplication::sharedApplication(mtm).setAppearance(None);
    }
    heard::take();
    STEPS.store(0, Relaxed);
    press(mtm, 36, "\r", none);
    let busy = app().imports().is_running() && says(&page(), t.importing) && button().is_none();
    check!("Return begins, and the panel says so", busy && heard::take().contains(&t.importing.to_string()));
    app().imports().start(true);
    app().close_panel();
    STEPS.store(u32::MAX, Relaxed);
    check!("it is told once, when it is over", over(&[&whole]));
    heard::listen(false);
    check!("the panel is open again", app().with_panel(|p| p.count()) == Some(249));
    let rows = app().store().rows(&Query::default(), None).expect("rows");
    let clip = |i: usize| app().store().clip(rows[i].id).expect("read").expect("a clip");
    let signature = clip(0);
    check!(
        "the pinned one is first, with its name",
        signature.pinned && signature.name.as_deref() == Some("La mia firma")
    );
    let last = clip(1);
    let ago = (system::now() - last.last_at) / 60_000;
    check!(format!("dates and copies are those of Maccy ({ago} minutes)"), ago == 5 && last.copies == 3);
    check!("the app has its name", last.app_name.is_some_and(|n| !n.is_empty() && !n.contains('.')));
    let picture = clip(2);
    let drawn = app().store().thumbnail(picture.id).expect("read").is_some();
    check!("a picture has its size and its thumbnail", picture.size == Some((900, 600)) && drawn);
    check!("what an ignored app copied is not there", titles("segreto").is_empty());
    app().close_panel();

    // From the settings, a second time.
    app().open_settings();
    if let Some(p) = app().prefs() {
        p.select_tab(2);
        spin(mtm, 0.4);
        let page = p.window().contentView().expect("contents");
        let row = |title: &str| {
            find::<NSButton>(&page)
                .into_iter()
                .rfind(|b| b.title().to_string() == title && !b.isHiddenOrHasHiddenAncestor())
        };
        let button = row(t.import).expect("the button in the settings");
        STEPS.store(0, Relaxed);
        // SAFETY: a click with no sender is allowed.
        unsafe { button.performClick(None) };
        check!("the settings say that it goes on", row(t.importing).is_some_and(|b| !b.isEnabled()));
        STEPS.store(u32::MAX, Relaxed);
        check!("a second time brings nothing", over(&[t.nothing_new]) && titles("").len() == 249);
        check!("and the button can be used again", row(t.import).is_some_and(|b| b.isEnabled()));
        // Whoever opens them next finds the first page.
        p.select_tab(0);
        spin(mtm, 0.4);
        p.window().close();
    }
    check!("the panel stays closed", app().with_panel(|_| ()).is_none());

    // The first 100 are stored, and the next wait. What was deleted goes a little at a time: what
    // is left of it would look like a first step, and those clips would not be new.
    let first_step = || {
        let holds = |some: bool| wait(mtm, &|| app().store().usage().is_ok_and(|u| (u.0 > 0) == some));
        let empty = holds(false);
        STEPS.store(1, Relaxed);
        app().imports().start(false);
        empty && holds(true)
    };

    // What is copied meanwhile, and who clears the history.
    unpin_all();
    delete_all();
    app().finish_deleting();
    let some = first_step();
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"nel frattempo")]]);
    let some = some && app().imports().is_running();
    STEPS.store(u32::MAX, Relaxed);
    check!("one can copy during an import", some && over(&[&whole]) && titles("nel frattempo").len() == 1);
    check!("and that is the last copy", titles("").get(1).is_some_and(|t| t == "nel frattempo"));
    unpin_all();
    delete_all();
    app().finish_deleting();
    let some = first_step();
    let some = some && app().imports().is_running();
    app().clear();
    let stopped = !app().imports().is_running();
    STEPS.store(u32::MAX, Relaxed);
    spin(mtm, 0.5);
    unpin_all();
    app().clear();
    check!("clearing the history ends an import", some && stopped && titles("").is_empty());
    check!("without a word", ALERTS.take().is_empty());

    // Only the next step is ready while one waits to be stored.
    GIVEN.store(0, Relaxed);
    app().imports().start(false);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let ready = GIVEN.load(Relaxed);
    check!(format!("a step waits for the one before ({ready})"), ready == 1 && over(&[&whole]));
    unpin_all();
    delete_all();
    app().finish_deleting();

    // Settings that change halfway count from there on. The first 100 are stored, and the next
    // are ready already.
    let left = |change: &dyn Fn()| {
        let some = first_step();
        let ready = wait(mtm, &|| STEPS.load(Relaxed) == 0) && app().imports().is_running();
        change();
        STEPS.store(u32::MAX, Relaxed);
        let over = wait_long(mtm, &|| !app().imports().is_running() && ALERTS.with_borrow(|a| !a.is_empty()));
        ALERTS.take();
        IMPORTED.take().filter(|_| some && ready && over)
    };
    let ignored_apps = [app().settings().ignored_apps, vec![notes.into()]].concat();
    let outcome = left(&|| app().apply(Settings { ignored_apps: ignored_apps.clone(), ..app().settings() }));
    println!("     {outcome:?}");
    check!(
        "an app ignored during an import is left out from there on",
        outcome.is_some_and(|o| o.new == 100 && o.left == Left { private: 0, unwanted: 150 })
            && app().store().usage().is_ok_and(|u| u.0 == 100)
    );
    unpin_all();
    app().clear();
    let many = (1..=150).map(|i| in_maccy(i, i, notes, "", "", uti::TEXT, &key(i))).collect::<String>();
    make_maccy(dir, &many);
    app().apply(Settings { hide_secrets: false, ..Settings::default() });
    let outcome = left(&|| app().apply(Settings { hide_secrets: true, ..app().settings() }));
    println!("     {outcome:?}");
    check!(
        "and so are keys, if they are to be hidden",
        outcome.is_some_and(|o| o.new == 100 && o.left == Left { private: 50, unwanted: 0 })
    );
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    app().clear();

    // Keys, and one that was pinned.
    let mut keys = in_maccy(1, 5, notes, "", "", uti::TEXT, &key(1));
    keys += &in_maccy(2, 6, notes, "", "", uti::HTML, &format!("<b>{}</b>", key(2)));
    keys += &in_maccy(3, 7, notes, "b", "La mia chiave", uti::TEXT, &key(3));
    keys += &in_maccy(4, 8, notes, "", "", uti::TEXT, "uno");
    keys += &format!(
        "INSERT INTO ZHISTORYITEMCONTENT VALUES(9, 2, 1, 4, '{}', CAST('https://example.com/{}' AS BLOB));",
        uti::CHROMIUM_SOURCE,
        key(4)
    );
    make_maccy(dir, &keys);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, key(3).as_bytes())]]);
    let hidden = titles("").len() == 1;
    app().imports().start(false);
    let rows = |q: &str| app().store().rows(&Query::parse(q), None).expect("rows");
    check!(
        "keys stay in Maccy, but for a pinned one",
        over(&[&(t.imported)(2)]) && titles("") == [key(3), "uno".into()]
    );
    let bare = |id: i64| app().store().clip(id).ok().flatten().is_some_and(|c| c.source_url.is_none());
    check!("which takes the place of the hidden one, and no page has a key", hidden && bare(rows("uno")[0].id));
    app().apply(Settings { hide_secrets: false, ..app().settings() });
    app().imports().start(false);
    check!("those who do not hide them get them all", over(&[&(t.imported)(2)]) && titles("").len() == 4);
    app().apply(Settings { hide_secrets: true, ..app().settings() });
    unpin_all();
    app().clear();

    // What goes wrong.
    let file = maccy_history().expect("its place");
    let fails = |what: &str, title: &str| {
        app().imports().start(true);
        check!(format!("{what} is said"), over(&[title]) && titles("").is_empty());
        check!("and the panel stays closed", app().with_panel(|_| ()).is_none());
    };
    let allow = |mode: u32| {
        let mode = std::os::unix::fs::PermissionsExt::from_mode(mode);
        std::fs::set_permissions(&file, mode).expect("permissions");
    };
    allow(0o000);
    fails("a refusal", t.maccy_refused);
    allow(0o600);
    std::fs::write(&file, b"altro").expect("written");
    fails("a history made in another way", t.maccy_unknown);
    std::fs::remove_file(&file).expect("removed");
    fails("a history that is not there", t.maccy_empty);
    make_maccy(dir, &in_maccy(1, 5, notes, "", "uno", uti::TEXT, "uno"));
    meddle(dir, "CREATE TRIGGER refuse BEFORE INSERT ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END");
    fails("a history that cannot be written", t.import_stopped);
    meddle(dir, "DROP TRIGGER refuse");
    let says = |new, end| {
        let left = Left { private: 12, unwanted: 30 };
        maccy::alert(mtm, &maccy::Outcome { new, left, end }).informativeText().to_string()
    };
    check!("an unknown Maccy comes with what to do", says(0, End::Closed(Closed::Unknown)) == t.maccy_unknown_detail);
    let known = [(t.imported)(993), (t.left_private)(12), (t.left_unwanted)(30), t.import_again.into()].join("\n");
    check!("an import that stopped says how far it went, and that it can be done again", {
        says(993, End::Stopped) == known && says(993, End::NoRoom) == format!("{}\n{known}", t.disk_full)
    });

    MACCY.set(None);
    app().apply(Settings::default());
    // The steps after this one need a clip.
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"dopo Maccy")]]);
    spin(mtm, 0.05);
}

// MARK: History

/// What the user is told when something does not work.
pub(super) fn failing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let none = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let usual = || Settings { position: PanelPosition::Center, ..Settings::default() };
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let refuse = |what: &str| {
        meddle(dir, &format!("CREATE TRIGGER refuse BEFORE {what} BEGIN SELECT RAISE(ABORT, 'a test'); END"));
    };
    let allow = || meddle(dir, "DROP TRIGGER refuse");
    let open = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let is_open = || app().with_panel(|_| ()).is_some();
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    // The lines at the top of the menu of the icon that only say something.
    let menu = || -> Vec<String> {
        let all = app().icon_menu().itemArray();
        all.iter().take_while(|i| !i.isEnabled() && !i.isSeparatorItem()).map(|i| i.title().to_string()).collect()
    };
    let said = |what: &str| app().tip().lines().any(|l| l == what);
    let warns = || app().icon() == MenuIcon::NotSaved;
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    app().close_panel();
    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(usual());
    ["due", "uno"].into_iter().for_each(text);
    check!("while all is well nobody says anything", !warns() && menu().is_empty() && app().tip() == "Copylatch");

    // The history cannot be written.
    let beeps = app().beeps();
    heard::listen(true);
    refuse("INSERT ON clips");
    text("perso");
    check!("a copy that cannot be saved is a warning", warns() && titles("") == ["uno", "due"]);
    check!("in the menu and in the tip", menu() == [tr().copy_not_saved] && said(tr().copy_not_saved));
    check!("it is heard, also with VoiceOver", app().beeps() == beeps + 1 && heard::take() == [tr().copy_not_saved]);
    text("perso anche questo");
    check!("only once", app().beeps() == beeps + 1 && warns() && heard::take().is_empty());
    allow();
    refuse("INSERT ON settings");
    app().apply(Settings { max_mb: 250, ..usual() });
    app().apply(usual());
    check!("something else that breaks is said too, with no other sound", {
        app().beeps() == beeps + 1 && heard::take() == [tr().settings_not_saved]
    });
    allow();
    app().apply(usual());
    check!("what works again is not", warns() && heard::take().is_empty());
    heard::listen(false);
    refuse("INSERT ON clips");
    open();
    check!("the bottom of the panel says so", footer() == tr().copy_not_saved);
    pause(true);
    check!("a pause takes the icon, and nothing else", {
        app().icon() == MenuIcon::Paused && said(tr().copy_not_saved) && footer() == tr().copy_not_saved
    });
    pause(false);
    allow();
    text("tre");
    check!("until a copy is saved", !warns() && menu().is_empty() && footer() != tr().copy_not_saved);
    app().close_panel();

    // Over the limit.
    let large = "x".repeat(crate::pasteboard::MAX_BYTES + 1);
    let too_large = Trouble::TooLarge.text();
    copy(mtm, board, "Notes", &[&[(uti::TEXT, large.as_bytes()), ("org.nspasteboard.ConcealedType", b"")]]);
    check!("a large secret is left alone in silence", menu().is_empty());
    let beeps = app().beeps();
    text(&large);
    check!("a copy over the limit is a line in the menu", menu() == [too_large.as_str()] && said(&too_large));
    check!("not a warning", !warns() && app().beeps() == beeps && too_large.contains("100"));
    heard::listen(true);
    open();
    check!("the panel says it when it opens", footer() == too_large && heard::take() == [too_large.as_str()]);
    open();
    check!("once", footer() != too_large && !menu().is_empty() && heard::take().is_empty());
    heard::listen(false);
    text("quattro");
    check!("and the next copy is the end of it", menu().is_empty());
    text(&large);
    check!("with the panel open, it says it right away", footer() == too_large);
    let line = || menu() == [too_large.as_str()];
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"segreto"), ("org.nspasteboard.ConcealedType", b"")]]);
    check!("a private copy is the end of it too, everywhere", !line() && footer() != too_large);
    // A picture takes longer than the copy after it.
    let picture = painting(5000, 4000, 7, NSBitmapImageFileType::TIFF);
    write_items(board, &[&[(uti::TIFF, &picture)]]);
    app().check_pasteboard(origin("Preview"));
    let read = wait(mtm, &|| app().waiting() == 0);
    write_items(board, &[&[(uti::TEXT, large.as_bytes())]]);
    app().check_pasteboard(origin("Notes"));
    // On a busy Mac the picture may be ready first all the same.
    let both = read && wait_long(mtm, &|| app().pending() == 0);
    check!("one from before is not", both && line());

    // It is not there for good, and it leaves what can be undone where it was.
    PASSING.set(0.3);
    text("da eliminare");
    open();
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 51, "\u{7f}", command);
    let undo = || app().with_panel(|p| p.notice_button()).flatten().is_some();
    check!("a deleted clip can come back", footer() == tr().did_delete && undo());
    text(&large);
    check!("the notice of a large copy covers that", footer() == too_large && !undo());
    check!("for a moment", wait(mtm, &|| footer() == tr().did_delete && undo()));
    spin(mtm, 0.4);
    check!("the other one has no hurry", footer() == tr().did_delete && undo());
    press(mtm, 6, "z", command);
    check!("and still works", titles("")[0] == "da eliminare");
    open();
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 51, "\u{7f}", command);
    app().with_panel(|p| p.show_passing(tr().copy_refused));
    text("da eliminare");
    check!("what is no longer deleted leaves the other notice alone", footer() == tr().copy_refused);
    check!("and nothing to undo under it", wait(mtm, &|| footer() != tr().copy_refused) && !undo());
    drop(large);
    text("cinque");

    // macOS does not take the clip.
    app().apply(Settings { paste_directly: true, ..usual() });
    let before = titles("");
    let refused = |what: &str, keys: &dyn Fn()| {
        open();
        app().with_panel(|p| p.select_first());
        let (beeps, pasted) = (app().beeps(), app().times_pasted());
        heard::listen(true);
        REFUSES.set(1);
        keys();
        REFUSES.set(0);
        let told = heard::take().iter().filter(|s| *s == tr().copy_refused).count();
        heard::listen(false);
        check!("which is said once", told == 1);
        check!(format!("{what}, refused by macOS, leaves the panel open"), is_open() && footer() == tr().copy_refused);
        check!("with a beep and no paste", app().beeps() == beeps + 1 && app().times_pasted() == pasted);
        check!("and the clips stay where they were", titles("") == before && app().still_to_paste().is_none());
    };
    let down = || press(mtm, 125, "\u{F701}", none);
    refused("a clip", &|| {
        down();
        press(mtm, 36, "\r", none);
    });
    let extend = || press(mtm, 125, "\u{F701}", NSEventModifierFlags::Shift);
    refused("several clips", &|| {
        extend();
        press(mtm, 36, "\r", none);
    });
    refused("clips one by one", &|| {
        extend();
        press(mtm, 36, "\r", NSEventModifierFlags::Option);
    });
    refused("a clip with its number", &|| press(mtm, 18, "1", command));
    refused("a clip with a click", &|| {
        app().with_panel(|p| p.click(1, none));
        spin(mtm, 0.05);
    });
    let Hotkey { key_code, modifiers } = app().settings().hotkey;
    refused("a clip that was held", &|| {
        app().with_panel(|p| p.hold(key_code as u16, system::from_carbon(modifiers)));
        app().press_shortcut();
        keyboard(mtm, NSEventType::FlagsChanged, 55, "", none, false);
    });
    press(mtm, 125, "\u{F701}", none);
    check!("the next key brings back what was there", footer() != tr().copy_refused);
    refused("a clip again", &|| press(mtm, 36, "\r", none));
    check!("and so does a moment without one", wait(mtm, &|| footer() != tr().copy_refused) && is_open());
    PASSING.set(4.0);

    // A text that was changed, and could not go anywhere.
    let edit = || {
        open();
        app().with_panel(|p| p.select_first());
        press(mtm, 14, "e", command);
        let e = app().editors().into_iter().rfind(|e| !e.is_closed()).expect("a text to change");
        e.text().setString(ns_string!("una frase lunga"));
        e
    };
    let there = |e: &Editor, why: &str| {
        let page = e.window().contentView().expect("contents");
        e.window().isVisible() && e.text().string().to_string() == "una frase lunga" && says(&page, why)
    };
    let e = edit();
    let (beeps, pasted) = (app().beeps(), app().times_pasted());
    REFUSES.set(1);
    press_in(mtm, e.window(), 36, "\r", command);
    REFUSES.set(0);
    check!("a text that macOS refuses is still in its window, which says why", there(&e, tr().copy_refused));
    check!("and nothing is pasted", app().beeps() == beeps + 1 && app().times_pasted() == pasted);
    refuse("UPDATE ON clips");
    press_in(mtm, e.window(), 1, "s", command);
    check!("so is one that cannot be saved", there(&e, tr().text_not_saved) && app().beeps() == beeps + 2);
    allow();
    press_in(mtm, e.window(), 1, "s", command);
    check!("then it is saved", !e.window().isVisible() && titles("")[0] == "una frase lunga");
    drop(e);
    let count = titles("").len();
    check!("a text can also be new", app().rewrite(None, "mai copiata") && titles("").len() == count + 1);

    // Without the permission to paste.
    app().set_may_paste(false);
    open();
    let copies = |s: &str| s.starts_with(&format!("↩ {}", tr().key_copy));
    check!("without the permission the panel promises a copy", copies(&footer()));
    let offers = |what: &str| {
        let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
        items(&menu).iter().any(|i| i.0 == what)
    };
    check!("and so does the menu", offers(tr().copy) && !offers(tr().paste));
    app().with_panel(|p| p.select_first());
    press(mtm, 14, "e", command);
    let e = app().editors().into_iter().rfind(|e| !e.is_closed()).expect("a text to change");
    let button = |title: &str| {
        let page = e.window().contentView().expect("contents");
        find::<NSButton>(&page).iter().any(|b| b.title().to_string() == title)
    };
    check!("and the button of a text", button(tr().copy) && !button(tr().paste));
    e.window().close();
    drop(e);
    let html: Item = &[(uti::TEXT, b"ricca"), (uti::HTML, b"<b>ricca</b>")];
    copy(mtm, board, "Safari", &[html]);
    open();
    let actions = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
    let plain = items(&actions).iter().position(|i| i.0 == tr().copy_plain).expect("a plain copy");
    actions.performActionForItemAtIndex(plain as isize);
    spin(mtm, 0.1);
    let kinds = crate::pasteboard::types(board);
    check!("copying as plain text only copies, and explains nothing", {
        !is_open()
            && app().prefs().is_none()
            && kinds.iter().any(|t| t == uti::TEXT)
            && kinds.iter().all(|t| t != uti::HTML)
    });
    if let Some(p) = app().prefs() {
        p.window().close();
        spin(mtm, 0.1);
    }
    app().set_may_paste(false);
    let choose = || {
        open();
        press(mtm, 36, "\r", none);
        spin(mtm, 0.1);
    };
    let pasted = app().times_pasted();
    app().apply(Settings { sound: true, sound_name: "glass".into(), ..app().settings() });
    choose();
    check!("a clip is copied, and heard", app().times_pasted() == pasted && app().last_sound() == Some("glass"));
    check!("the first time the settings explain it", app().prefs().is_some());
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    spin(mtm, 0.1);
    choose();
    check!("only the first", !is_open() && app().prefs().is_none());
    app().set_may_paste(true);
    app().apply(Settings { sound: true, sound_name: "dot".into(), ..app().settings() });
    choose();
    check!("one that is pasted is only seen", {
        app().times_pasted() == pasted + 1 && app().last_sound() == Some("glass")
    });
    app().apply(usual());

    // The settings.
    let on_disk = || Store::open(&dir.join("history.sqlite")).expect("the history").settings().expect("settings");
    let beeps = app().beeps();
    refuse("INSERT ON settings");
    app().apply(Settings { max_mb: 250, ..usual() });
    check!("settings that cannot be saved are a warning too", warns() && menu() == [tr().settings_not_saved]);
    app().apply(Settings { max_mb: 500, ..usual() });
    check!("said once, and used all the same", app().beeps() == beeps + 1 && app().settings().max_mb == 500);
    allow();
    text("sei");
    check!("they are saved as soon as it works", !warns() && menu().is_empty() && on_disk().max_mb == 500);
    app().open_settings();
    let alerts = |in_use: bool, change: &dyn Fn()| {
        heard::listen(true);
        ALERTS.take();
        IN_USE.set(in_use);
        change();
        spin(mtm, 0.1);
        IN_USE.set(false);
        ALERTS.take()
    };
    let fail = || {
        refuse("INSERT ON settings");
        app().apply(usual());
    };
    check!("somebody who is changing them is told", alerts(true, &fail) == [tr().settings_not_saved]);
    check!("by the alert, which VoiceOver reads by itself", heard::take().is_empty());
    allow();
    text("sette");
    check!("not somebody who has gone elsewhere", alerts(false, &fail).is_empty() && warns());
    check!("who hears it", heard::take() == [tr().settings_not_saved]);
    allow();
    text("otto");
    let and_then_works = || {
        fail();
        allow();
        // As the next copy would do, but without waiting for a thread.
        app().purge();
    };
    check!("nor when it has worked in the meantime", alerts(true, &and_then_works).is_empty() && !warns());
    alerts(false, &fail);
    let change = || app().apply(Settings { max_mb: 250, ..usual() });
    check!("who changes another one later is told then", alerts(true, &change) == [tr().settings_not_saved]);
    check!("once", alerts(true, &change).is_empty() && warns());
    allow();
    text("nove");
    alerts(false, &fail);
    let back = || {
        // SAFETY: the method takes a notification, with no object, and returns nothing.
        unsafe {
            let news = NSNotification::notificationWithName_object(ns_string!("test"), None);
            let _: () = msg_send![&*app().prefs().expect("the settings"), windowDidBecomeKey: &*news];
        }
    };
    check!("and so is who comes back to them", alerts(true, &back) == [tr().settings_not_saved]);
    heard::listen(false);
    allow();
    text("nove");
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    spin(mtm, 0.1);
    app().apply(usual());

    // The history that somebody wants to clear.
    refuse("DELETE ON clips");
    let before = titles("");
    ALERTS.take();
    app().clear();
    check!("a history that cannot be cleared is an alert", ALERTS.take() == [tr().not_cleared] && titles("") == before);
    let advice = crate::app::not_cleared(mtm, "a test").informativeText().to_string();
    check!("with what to do, and only then the reason", advice == format!("{}\n(a test)", tr().not_cleared_detail));
    check!("and nothing that goes on", !warns() && menu().is_empty());
    allow();
    text("dieci");
    check!("nor is it tried again by itself", titles("").len() == before.len() + 1);

    // A deleted clip.
    refuse("DELETE ON clips");
    let secret = "parola d'ordine";
    text(secret);
    open();
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 51, "\u{7f}", command);
    check!("deleting says nothing until the panel closes", !warns());
    app().close_panel();
    spin(mtm, 0.05);
    check!("a deleted clip that is still on the disk is a warning", warns() && menu() == [tr().not_erased]);
    check!("that never says which one", !app().tip().contains(secret) && !menu()[0].contains(secret));
    allow();
    app().set_erase_due();
    app().erase_if_due(std::time::Instant::now());
    check!("until it is erased", !warns() && menu().is_empty());

    // A history that cannot be read is not an empty one.
    meddle(dir, "ALTER TABLE clips RENAME TO away");
    open();
    check!("the panel does not look empty when it cannot read", says(&page(), tr().cannot_open_history));
    app().close_panel();
    meddle(dir, "ALTER TABLE away RENAME TO clips");
    open();
    check!("and goes on once it can", app().with_panel(|p| p.count()) == Some(titles("").len()));
    app().close_panel();
    spin(mtm, 0.05);
    app().set_damaged();
    app().open_panel(false);
    let first = is_open();
    spin(mtm, 0.05);
    app().open_panel(false);
    check!("a damaged one is explained before the panel opens", !first && is_open());
    app().close_panel();

    // The shortcut belongs to another app.
    app().open_settings();
    let prefs = app().prefs().expect("the settings");
    prefs.select_tab(0);
    spin(mtm, 0.4);
    let page = prefs.window().contentView().expect("contents");
    let note = || {
        let all = find::<NSTextField>(&page);
        all.iter().any(|t| t.stringValue().to_string() == tr().shortcut_taken && !t.isHiddenOrHasHiddenAncestor())
    };
    let height = || prefs.window().frame().size.height;
    let before = (note(), height());
    app().set_shortcut_refused(true);
    app().shortcut_changed();
    spin(mtm, 0.4);
    check!("the settings say that the shortcut is taken", !before.0 && note() && height() > before.1);
    app().set_shortcut_refused(false);
    app().shortcut_changed();
    spin(mtm, 0.4);
    check!("for as long as it is", !note() && height() == before.1);
    prefs.window().close();
    drop((prefs, page));
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

/// Two copies of the app never work on the same history.
pub(super) fn being_alone(mtm: MainThreadMarker, dir: &Path) {
    use std::time::Duration;
    let first = alone::alone(dir, Duration::ZERO);
    check!("the history belongs to the first one", first.is_some());
    check!("not to the second one", alone::alone(dir, Duration::from_millis(100)).is_none());
    check!("another history is free", {
        let other = dir.join("another");
        std::fs::create_dir_all(&other).expect("a folder");
        let free = alone::alone(&other, Duration::ZERO).is_some();
        std::fs::remove_dir_all(&other).expect("removed");
        free
    });
    // The programs it starts, such as the one that reads images, must not keep it.
    let mut child = std::process::Command::new("/bin/sleep").arg("20").spawn().expect("a process");
    let place = dir.to_path_buf();
    let second = std::thread::spawn(move || alone::alone(&place, Duration::from_secs(10)).is_some());
    std::thread::sleep(Duration::from_millis(200));
    drop(first);
    check!("the second one waits for the first to close", second.join().is_ok_and(|got| got));
    let _ = child.kill().and_then(|()| child.wait());

    alone::answer_the_others(app(), dir);
    let open = || app().with_panel(|_| ()).is_some();
    alone::call_the_other(&dir.join("another"));
    spin(mtm, 0.3);
    check!("a call about another history is not for us", !open());
    alone::call_the_other(dir);
    check!("the one that is running shows its panel", wait(mtm, &open));
    app().close_panel();
    spin(mtm, 0.1);
}

/// A large history is cleared a little at a time, and nobody notices.
pub(super) fn clearing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let history = dir.join("history.sqlite");
    // From outside, or it would take a thousand looks at the pasteboard.
    let fill = |many: usize, size: usize| {
        let mut store = Store::open(&history).expect("the history");
        for i in 0..many {
            let data = format!("riga {i} {}", "parola ".repeat(size / 7)).into_bytes();
            let c =
                Capture { reps: vec![Representation { item: 0, uti: uti::TEXT.into(), data }], ..Capture::default() };
            let (c, kind) = c.normalize().expect("a text");
            store.insert(&c, kind, None, system::now()).expect("stored");
        }
    };
    let on_disk = || {
        let count = std::process::Command::new("/usr/bin/sqlite3")
            .arg(&history)
            .arg("PRAGMA busy_timeout = 5000; SELECT COUNT(*) FROM clips")
            .output()
            .expect("a number");
        String::from_utf8_lossy(&count.stdout).lines().last().and_then(|l| l.parse::<usize>().ok()).expect("a number")
    };
    fill(3000, 5000);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"fissato")]]);
    app().toggle_pin(&[newest()]);
    let start = std::time::Instant::now();
    app().clear();
    let took = start.elapsed().as_millis();
    let left = on_disk();
    check!("a cleared history is empty at once", titles("") == ["fissato"]);
    check!(format!("without erasing all of it before going on ({took} ms, {left} left)"), left > 1);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"nuovo")]]);
    app().open_panel(false);
    spin(mtm, 0.2);
    let before = on_disk();
    spin(mtm, 0.3);
    check!("it waits for who is at the panel", on_disk() == before && before > 2);
    check!("who sees only what is there", app().with_panel(|p| p.count()) == Some(2));
    app().close_panel();
    let done = (0..20).any(|_| wait(mtm, &|| !app().store().is_clearing()));
    check!("then it goes on to the end by itself", done && on_disk() == 2);
    check!("and what was copied meanwhile stays", titles("") == ["fissato", "nuovo"]);

    // Something stops it halfway.
    let warns = || app().troubles().fault().is_some();
    fill(300, 100);
    app().store().start_clearing().expect("started");
    meddle(dir, "CREATE TRIGGER refuse BEFORE DELETE ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END");
    app().set_erase_due();
    app().erase_if_due(std::time::Instant::now());
    check!("what cannot be erased is said, and does not come back", warns() && titles("") == ["fissato"]);
    meddle(dir, "DROP TRIGGER refuse");
    app().set_erase_due();
    app().erase_if_due(std::time::Instant::now());
    let done = wait(mtm, &|| !app().store().is_clearing());
    check!("then it is tried again", done && !warns() && on_disk() == 1);

    // Quitting waits for clips that were deleted. A small one before a large one is where
    // it once waited for ever.
    fill(1, 9_000_000);
    fill(1, 10);
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
    (0..2).for_each(|_| press(mtm, 51, "\u{7f}", NSEventModifierFlags::Command));
    let two = app().deleted().len() == 2;
    let start = std::time::Instant::now();
    app().finish_deleting();
    app().finish_erasing();
    let took = start.elapsed().as_secs_f64();
    let done = two && on_disk() == 1 && titles("") == ["fissato"];
    check!(format!("quitting erases a small clip and a large one ({took:.1} s)"), done && took < 5.0);
    app().close_panel();

    // A lower limit.
    fill(1500, 5000);
    app().apply(Settings { max_mb: 1, ..app().settings() });
    app().purge();
    let done = (0..20).any(|_| wait(mtm, &|| app().store().usage().is_ok_and(|u| u.1 <= 1_005_000)));
    check!("a lower limit is applied in the same way", done && titles("").len() > 150);
    app().apply(Settings::default());
    unpin_all();
    app().clear();
}

/// Puts noise where a table or an index of the history begins, as a bad disk would.
fn damage(dir: &Path, name: &str) {
    use std::os::unix::fs::FileExt;
    let history = dir.join("history.sqlite");
    // Everything has to be in the file, and nothing in the log or in memory.
    let sql = format!("PRAGMA wal_checkpoint(TRUNCATE); SELECT rootpage FROM sqlite_master WHERE name = '{name}'");
    let found = std::process::Command::new("/usr/bin/sqlite3").arg(&history).arg(sql).output().expect("a page");
    app().store().release_memory();
    let page: u64 = String::from_utf8_lossy(&found.stdout).lines().last().and_then(|l| l.parse().ok()).expect("a page");
    let file = std::fs::OpenOptions::new().write(true).open(&history).expect("the history");
    file.write_all_at(&[0xA5; 4096], (page - 1) * 4096).expect("damaged");
}

/// A history that turns out to be damaged while the app is in use.
pub(super) fn recovering(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    unpin_all();
    app().store().clear().expect("cleared");
    let usual = Settings { position: PanelPosition::Center, max_mb: 250, ..Settings::default() };
    app().apply(usual.clone());
    let clips = ["tre", "due", "uno"];
    clips.iter().rev().for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    let ids = || -> HashSet<i64> {
        app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect()
    };
    let aside = || {
        let files = std::fs::read_dir(dir).expect("folder").flatten();
        files.filter(|f| f.file_name().to_string_lossy().starts_with("history.damaged-")).count()
    };
    let before = ids();
    app().recover_if_damaged();
    check!("a good history is left alone", titles("") == clips && aside() == 0);
    damage(dir, "clips");
    ALERTS.take();
    app().open_panel(false);
    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    check!("a list that cannot be read does not look empty", says(&page, tr().cannot_open_history));
    drop(page);
    app().recover_if_damaged();
    check!("then the panel gives way to what happened", app().with_panel(|_| ()).is_none());
    check!("which is said", wait(mtm, &|| ALERTS.take() == [tr().history_damaged]));
    let mut back = titles("");
    back.sort();
    check!("the clips are there again, the same ones", back == ["due", "tre", "uno"] && ids() == before);
    check!("the damaged file is kept, because their dates are lost", aside() == 1);
    check!("the settings are those in use", app().store().settings().is_ok_and(|s| s == usual));
    let mode = std::fs::metadata(dir.join("settings.json")).expect("a file").permissions().mode() & 0o777;
    let kept = settings_file::kept(dir);
    check!("which are also in a file of their own, only for the user", kept == Some(usual.clone()) && mode == 0o600);
    app().pause_until(Settings::UNTIL_RESUMED);
    let paused = settings_file::kept(dir).is_some_and(|s| s.paused_until == Settings::UNTIL_RESUMED);
    app().pause_until(0);
    check!("a pause too", paused && settings_file::kept(dir) == Some(usual.clone()));
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"quattro")]]);
    check!("and copies are saved again", titles("quattro").len() == 1);
    app().open_panel(false);
    check!("it is said once", app().with_panel(|_| ()).is_some());
    app().close_panel();
    spin(mtm, 0.1);
    app().clear();
    check!("clearing the history deletes the damaged file", aside() == 0);
}

/// Up to 0.3.0 the app was called ClipStack, and kept the history in a folder with that name.
pub(super) fn old_name(dir: &Path) {
    let support = dir.join("support");
    let (old, new) = (support.join("ClipStack"), support.join("Copylatch"));
    let read = |folder: &Path| std::fs::read_to_string(folder.join("history.sqlite")).unwrap_or_default();
    std::fs::create_dir_all(&support).expect("folder");
    check!("a new copy starts with the new name", crate::app::history_folder(&support) == new && !new.exists());
    std::fs::create_dir(&old).expect("folder");
    std::fs::write(old.join("history.sqlite"), "from ClipStack").expect("history");
    check!("the history of ClipStack is kept", crate::app::history_folder(&support) == new && !old.exists());
    check!("with what was in it", read(&new) == "from ClipStack");
    // As when someone opens ClipStack again.
    std::fs::create_dir(&old).expect("folder");
    std::fs::write(old.join("history.sqlite"), "newer").expect("history");
    check!("and never replaced", crate::app::history_folder(&support) == new && read(&new) == "from ClipStack");
    check!("nor is the other one touched", read(&old) == "newer");
}
