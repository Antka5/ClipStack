//! Texts that do not fit, in every language, and the pictures of every window.

use super::helpers::{
    answer_setting, by_hand, copy, cut, delete_all, down_row, every_kind, find, increase_contrast, keys_of, lined_up,
    painting, pause, point, press, press_in, preview, pull_row, release, resized, says, see_preview, shoot, spin,
    unpin_all, write,
};
use super::{FAILED, MACCY, REFUSES};
use crate::app::{app, damage_alert};
use crate::maccy::End;
use crate::strings::{Language, tr};
use crate::trouble::Trouble;
use crate::uninstall::Question;
use crate::update::Place;
use crate::{maccy, settings_file, strings, system, uninstall};
use copylatch_core::maccy::{Closed, Left};
use copylatch_core::settings::modifier;
use copylatch_core::{
    Arrangement, Capture, Hotkey, Keep, Kind, Look, PanelPosition, Query, Recovered, Representation, Settings, Store,
    Theme, Tint, uti,
};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAlert, NSAppearance, NSApplication, NSBackingStoreType, NSBitmapImageFileType, NSButton, NSEventModifierFlags,
    NSGridView, NSPasteboard, NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSString, ns_string};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

// MARK: Languages

/// The contents of an alert, in a window of the same size: macOS does not draw the
/// alert itself until it waits for an answer.
fn shown(mtm: MainThreadMarker, alert: &NSAlert) -> Retained<NSWindow> {
    alert.layout();
    let contents = alert.window().contentView().expect("an alert has contents");
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::FullSizeContentView;
    // SAFETY: the window is owned by a Retained, which releases it.
    let window = unsafe {
        let w = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            contents.frame(),
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        w.setReleasedWhenClosed(false);
        w
    };
    window.setTitlebarAppearsTransparent(true);
    window.setContentView(Some(&contents));
    crate::app::present(&window, false);
    window
}

/// How far to the right of the text of the question its check boxes begin.
fn off_text(window: &NSWindow, question: &Question) -> f64 {
    let left = |v: &NSView| v.convertRect_toView(v.alignmentRectForFrame(v.bounds()), None).origin.x;
    let detail = question.alert.informativeText();
    let texts = find::<NSTextField>(&window.contentView().expect("contents"));
    let text = texts.iter().find(|t| t.stringValue().isEqualToString(&detail)).expect("the text of the question");
    left(&question.history) - left(text)
}

/// The rows of the page on show: where the name ends, and where the control begins
/// and ends, from the left edge of the window. The page about the app has none.
fn columns(window: &NSWindow) -> Vec<[f64; 3]> {
    let page = window.contentView().expect("contents");
    page.layoutSubtreeIfNeeded();
    let Some(grid) = find::<NSGridView>(&page).pop() else { return Vec::new() };
    let sides = |column, row| {
        let v = grid.cellAtColumnIndex_rowIndex(column, row).contentView().expect("a control");
        // Without the margins macOS keeps around a control.
        let f = grid.convertRect_toView(v.alignmentRectForFrame(v.frame()), None);
        [f.origin.x, f.origin.x + f.size.width]
    };
    (0..grid.numberOfRows()).map(|row| [sides(0, row)[1], sides(1, row)[0], sides(1, row)[1]]).collect()
}

/// Opens every window in every language. With `dir` it also saves them.
pub(super) fn languages(mtm: MainThreadMarker, data: &Path, dir: Option<&Path>) {
    /// Noon in Greenwich.
    const AUGUST_30: i64 = 1_788_091_200_000;
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    // The clip with the most facts and buttons: pinned, formatted, from a page. Its
    // date is the widest there is, or it would fit or not depending on the day.
    let at = system::day_start(AUGUST_30, 0) + (10 * 60 + 44) * 60_000;
    let page = "https://example.com/a";
    let reps = [(uti::TEXT, "Testo"), (uti::HTML, "<b>Testo</b>"), (uti::CHROMIUM_SOURCE, page)];
    let reps = reps.map(|(t, s)| Representation { item: 0, uti: t.into(), data: s.into() });
    let clip = Capture { reps: reps.into(), app_name: Some("Safari".into()), ..Capture::default() };
    let (clip, kind) = clip.normalize().expect("a clip");
    // Past the pasteboard, which only knows the present.
    let mut store = Store::open(&data.join("history.sqlite")).expect("the history");
    let [_, id] = [1, 2].map(|_| store.insert(&clip, kind, None, at).expect("stored").id);
    // And the image with the most buttons.
    let png = painting(400, 300, 1, NSBitmapImageFileType::PNG);
    let reps = [(uti::PNG, &png[..]), (uti::CHROMIUM_SOURCE, page.as_bytes())];
    let reps = reps.map(|(t, d)| Representation { item: 0, uti: t.into(), data: d.into() });
    let clip = Capture { reps: reps.into(), app_name: Some("Safari".into()), ..Capture::default() };
    let (clip, kind) = clip.normalize().expect("an image");
    let image = store.insert(&clip, kind, None, at - 1).expect("stored").id;
    store.set_image_text(image, Some("Testo")).expect("stored");
    // Enough of them not to be all listed when they are selected together.
    for i in 1..=12 {
        let (uti, kind) = if i == 1 { (uti::PNG, Kind::Image) } else { (uti::TEXT, Kind::Text) };
        let rep = Representation { item: 0, uti: uti.into(), data: format!("{i}").into() };
        store.insert(&Capture { reps: vec![rep], ..Capture::default() }, kind, None, at).expect("stored");
    }
    drop(store);
    app().toggle_pin(&[id]);
    app().toggle_pin(&[image]);
    let before = strings::language();
    for l in Language::ALL {
        let (mut wrong, mut astray) = (Vec::new(), false);
        let mut look = |windows: &[Retained<NSWindow>], name: &str| {
            wrong.extend(windows.iter().flat_map(|w| cut(w)));
            if let Some(dir) = dir {
                shoot(windows, &dir.join(format!("{}-{name}.png", l.code())));
            }
        };
        app().set_language(Some(l));
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        see_preview(mtm);
        for (paste_directly, paused) in [(false, true), (true, false), (false, false)] {
            app().apply(Settings { paste_directly, ..app().settings() });
            pause(paused);
            app().with_panel(|p| p.update_footer());
            // Drawn before the picture is taken.
            spin(mtm, 0.05);
            if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
                let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
                look(&windows, if paused { "paused" } else { "panel" });
                astray |= !lined_up();
            }
        }
        app().with_panel(|p| p.step(1));
        see_preview(mtm);
        if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
            look(&[Some(main), preview].into_iter().flatten().collect::<Vec<_>>(), "image");
        }
        // Some texts, which go together.
        app().with_panel(|p| {
            p.select_first();
            p.step(5);
            (0..2).for_each(|_| p.extend(true));
        });
        for (paste_directly, name) in [(true, "together-paste"), (false, "together")] {
            app().apply(Settings { paste_directly, ..app().settings() });
            app().with_panel(|p| p.update_preview());
            spin(mtm, 0.05);
            if let Some((main, Some(preview))) = app().with_panel(|p| p.windows()) {
                check!(
                    "three clips can be used together",
                    find::<NSButton>(&preview.contentView().expect("contents")).len() == 3
                );
                look(&[main, preview], name);
            }
        }
        app().with_panel(|p| {
            p.select_first();
            p.step(1);
        });
        // All of them, which do not go together.
        app().with_panel(|p| (1..13).for_each(|_| p.extend(true)));
        app().with_panel(|p| p.update_preview());
        spin(mtm, 0.05);
        if let Some((main, Some(preview))) = app().with_panel(|p| p.windows()) {
            look(&[main, preview], "several");
        }
        app().close_panel();
        // As narrow as it gets, with all of its buttons.
        let narrow = Arrangement { spot: Some((100_000, 100_000)), width: Some(1), height: Some(1) };
        let largest = Look { text_size: 150, ..Look::default() };
        app().apply(Settings { panel: narrow, look: largest, ..app().settings() });
        app().open_panel(false);
        // Every text there can be at the bottom.
        let all: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
        let [soon, tomorrow] = [1, 13].map(|hours| system::now() + hours * 3_600_000);
        let pauses = [Settings::UNTIL_RESUMED, Settings::UNTIL_NEXT_COPY, soon, tomorrow, 0];
        for (until, in_turn) in pauses.map(|p| (p, false)).into_iter().chain([(0, true)]) {
            app().pause_until(until);
            if in_turn {
                app().queue().start(&all, false);
            }
            spin(mtm, 0.05);
            if let Some((main, _)) = app().with_panel(|p| p.windows()) {
                look(&[main], if in_turn { "one-by-one" } else { "narrow" });
                astray |= !lined_up();
            }
        }
        // And the keys, whatever they are about.
        app().queue().stop();
        for (paste_directly, name) in [(true, "keys-paste"), (false, "keys")] {
            app().close_panel();
            app().apply(Settings { paste_directly, ..app().settings() });
            app().open_panel(false);
            let mut said = HashSet::new();
            for about in ["list", "title", "pinned", "pinned-apart", "clip", "together", "apart", "name"] {
                match about {
                    "title" => {
                        app().with_panel(|p| p.select_first());
                        press(mtm, 123, "\u{F702}", NSEventModifierFlags::empty());
                    }
                    "pinned" => {
                        press(mtm, 36, "\r", NSEventModifierFlags::empty());
                    }
                    "clip" => {
                        _ = app().with_panel(|p| {
                            p.select_first();
                            p.step(5);
                        })
                    }
                    "pinned-apart" | "together" => _ = app().with_panel(|p| p.extend(true)),
                    "apart" => _ = app().with_panel(|p| (0..12).for_each(|_| p.extend(true))),
                    "name" => {
                        app().with_panel(|p| p.select_first());
                        press(mtm, 15, "r", NSEventModifierFlags::Command);
                    }
                    _ => {}
                }
                spin(mtm, 0.03);
                said.insert(app().with_panel(|p| p.footer_text()).unwrap_or_default());
                let main = app().with_panel(|p| p.windows().0).expect("the panel is open");
                let least = main.minSize().width;
                look(&[main], &format!("{name}-{about}"));
                if least > 420.0 {
                    println!("     {}: {least} points for the keys", l.name());
                    astray = true;
                }
            }
            check!(format!("{} has keys for all that can be selected", l.name()), said.len() == 8);
            app().with_panel(|p| p.stop_naming(false));
        }
        app().with_panel(|p| p.select_first());
        press(mtm, 51, "\u{7f}", NSEventModifierFlags::Command);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            look(&[main], "deleted");
        }
        press(mtm, 6, "z", NSEventModifierFlags::Command);
        app().never_save_from("com.example.test", "Safari");
        spin(mtm, 0.05);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            look(&[main], "ignored");
        }
        press(mtm, 6, "z", NSEventModifierFlags::Command);
        for trouble in Trouble::ALL {
            app().troubles().set(trouble, true);
            app().with_panel(|p| p.show_passing(&trouble.text()));
            spin(mtm, 0.05);
            if let Some((main, _)) = app().with_panel(|p| p.windows()) {
                look(std::slice::from_ref(&main), &format!("trouble-{trouble:?}").to_lowercase());
                let (width, least) = (main.frame().size.width, main.minSize().width);
                check!(
                    format!("{}: {least} points are enough, {trouble:?}", l.name()),
                    least <= 420.0 && width >= least
                );
            }
            app().troubles().set(trouble, false);
        }
        app().with_panel(|p| p.show_passing(tr().copy_refused));
        spin(mtm, 0.05);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            look(&[main], "copy-refused");
        }
        app().queue().stop();
        // Nothing left, with the longest shortcut there can be.
        let every = modifier::CONTROL | modifier::OPTION | modifier::SHIFT | modifier::COMMAND;
        app().apply(Settings { hotkey: Hotkey { key_code: 111, modifiers: every }, ..app().settings() });
        app().delete(&all);
        spin(mtm, 0.05);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            let page = main.contentView().expect("contents");
            check!(format!("{} says how to begin", l.name()), says(&page, &(tr().then_press)("⌃⌥⇧⌘F12")));
            look(&[main], "empty");
        }
        MACCY.set(Some(data.join("no-maccy")));
        app().with_panel(|p| p.reload());
        spin(mtm, 0.05);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            check!(
                format!("{} offers the history of Maccy", l.name()),
                find::<NSButton>(&main.contentView().expect("contents"))
                    .iter()
                    .any(|b| b.title().to_string() == tr().import_from_maccy && !b.isHidden())
            );
            look(&[main], "empty-import");
        }
        app().undo();
        // The window of a text is never narrower than its buttons, and may be asking.
        app().apply(Settings { paste_directly: true, ..Settings::default() });
        app().with_panel(|p| p.select_first());
        press(mtm, 14, "e", NSEventModifierFlags::Command);
        for e in app().editors() {
            look(&[e.window()], "edit");
            e.text().setString(ns_string!("Altro"));
            e.window().performClose(None);
            spin(mtm, 0.05);
            check!(format!("{} asks before closing a text", l.name()), e.asks());
            look(&[e.window()], "discard");
            REFUSES.set(1);
            press_in(mtm, e.window(), 36, "\r", NSEventModifierFlags::Command);
            REFUSES.set(0);
            look(&[e.window()], "refused");
            e.window().close();
        }
        app().new_text();
        for e in app().editors().iter().filter(|e| !e.is_closed()) {
            spin(mtm, 0.05);
            look(&[e.window()], "new");
            e.text().setString(ns_string!("Altro"));
            e.window().performClose(None);
            spin(mtm, 0.05);
            look(&[e.window()], "new-discard");
            e.window().close();
        }

        app().open_settings();
        let mut rows = Vec::new();
        for (tab, name) in ["general", "appearance", "history", "privacy", "about"].iter().enumerate() {
            if let Some(p) = app().prefs() {
                p.select_tab(tab as isize);
                if tab == 0 {
                    app().apply(Settings { notify: true, ..app().settings() });
                    app().told_to_notify(false);
                    app().set_shortcut_refused(true);
                    p.show_refusal();
                    p.show_not_allowed();
                }
                spin(mtm, 0.3);
                look(&[p.window()], name);
                rows.extend(columns(&p.window()));
            }
        }
        // One line between names and controls, on all the pages.
        let [name, start, _] = rows[0];
        let still = rows.iter().all(|r| (r[0] - name).abs() < 0.5 && (r[1] - start).abs() < 0.5);
        let end = rows.iter().map(|r| r[2]).fold(0.0, f64::max);
        check!(format!("{}: names end at {name}, controls go from {start} to {end}", l.name()), still);
        check!("and stay in their column", end - start <= 302.5);
        if let Some(p) = app().prefs() {
            p.window().close();
        }
        MACCY.set(None);
        app().set_shortcut_refused(false);
        app().told_to_notify(true);
        app().apply(Settings::default());

        for place in [None, Some(Place::trusting(Path::new("/Applications/Copylatch.app"), ""))] {
            app().updates().offer(release("99.0.0"), place, true);
            if let Some(w) = app().updates().window() {
                spin(mtm, 0.1);
                look(&[w.window()], "update");
                w.set_busy(true);
                spin(mtm, 0.1);
                look(&[w.window()], "busy");
                w.set_waiting(true);
                spin(mtm, 0.1);
                look(&[w.window()], "waiting");
            }
            app().updates().close();
        }
        let by_hand = |title| uninstall::by_hand(mtm, title, tr().by_hand_detail);
        let damaged = |clips, kept: Option<PathBuf>| {
            let settings = kept.is_none();
            damage_alert(mtm, &Recovered { clips, kept, settings }, AUGUST_30)
        };
        let imported =
            |end| maccy::alert(mtm, &maccy::Outcome { new: 993, left: Left { private: 12, unwanted: 30 }, end });
        let question = Question::new(mtm);
        let alerts = [
            (question.alert.clone(), "uninstall"),
            (crate::app::clear_question(mtm), "clear"),
            (settings_file::question(mtm, true, true, true), "import"),
            (by_hand(tr().uninstall_by_hand), "uninstall-by-hand"),
            (
                uninstall::by_hand(mtm, tr().not_all_deleted, &uninstall::left("disk I/O error", Keep::default())),
                "uninstall-left",
            ),
            (damaged(961, Some("history".into())), "history-damaged"),
            (damaged(1000, None), "history-recovered"),
        ];
        // With one button there is nothing to choose, and any key will do.
        for (alert, name) in [
            (crate::app::cannot_open(mtm, "disk I/O error"), "cannot-open"),
            (crate::app::settings_alert(mtm), "settings-not-saved"),
            (crate::app::not_cleared(mtm, "disk I/O error"), "not-cleared"),
            (imported(End::Whole), "maccy"),
            (imported(End::NoRoom), "maccy-no-room"),
            (imported(End::Stopped), "maccy-stopped"),
            (imported(End::Closed(Closed::Refused)), "maccy-refused"),
            (imported(End::Closed(Closed::Unknown)), "maccy-unknown"),
            (imported(End::Closed(Closed::Missing)), "maccy-empty"),
        ] {
            let window = shown(mtm, &alert);
            spin(mtm, 0.1);
            look(std::slice::from_ref(&window), name);
            window.orderOut(None);
        }
        for (alert, name) in alerts {
            let window = shown(mtm, &alert);
            spin(mtm, 0.1);
            look(std::slice::from_ref(&window), name);
            let escape = keys_of(&alert).last().is_some_and(|k| k == "\u{1b}");
            check!(format!("{}: escape leaves the question, {name}", l.name()), escape);
            if name == "uninstall" {
                let off = off_text(&window, &question);
                check!(format!("{}: its boxes are in line with the text ({off:.1})", l.name()), off.abs() < 0.6);
            }
            let title = alert.messageText().to_string();
            assert!(window.contentView().is_some_and(|v| says(&v, &title)), "the texts of an alert are not looked at");
            window.orderOut(None);
        }
        spin(mtm, 0.05);
        check!(format!("{} fits {}", l.name(), wrong.join(", ")), wrong.is_empty());
        check!("with the filters in line with the list", !astray);
    }

    // The menu in the settings changes the texts right away.
    app().set_language(Some(Language::English));
    app().open_settings();
    let place = app().prefs().map(|p| p.window().frame().origin);
    if let Some(p) = app().prefs() {
        p.select_tab(0);
        p.choose_language(Language::Japanese as isize + 1);
    }
    spin(mtm, 0.1);
    check!("choosing a language changes the texts", tr().open_settings == "設定…");
    let window = app().prefs().map(|p| p.window());
    let page = window.as_ref().filter(|w| w.isVisible()).and_then(|w| w.contentView());
    check!("and the open window", page.is_some_and(|p| says(&p, "言語:")));
    check!("which stays where it was", window.map(|w| w.frame().origin.x) == place.map(|p| p.x));
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    spin(mtm, 0.6);
    // Kept under the name of this program, far from the settings of the real app.
    strings::remember(Some(Language::Polish));
    strings::speak(None);
    let kept = strings::choice() == Some(Language::Polish) && strings::language() == Language::Polish;
    strings::remember(None);
    check!("the choice is kept, and can be taken back", kept && strings::choice().is_none());
    app().set_language(Some(before));
}

// MARK: Screenshots

pub(super) fn screenshots(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    unpin_all();
    app().store().clear().expect("cleared");
    // Where the pointer happens to be must not decide where windows go.
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let t = |s: &'static str| -> &'static [u8] { s.as_bytes() };
    copy(mtm, board, "Notes", &[&[(uti::TEXT, t("Best regards,\nThe Copylatch team"))]]);
    let pin = app().store().rows(&Query::default(), None).expect("rows")[0].id;
    app().toggle_pin(&[pin]);
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, t("file:///tmp/Quarterly%20report.pdf"))]]);
    copy(mtm, board, "Mail", &[&[(uti::TEXT, t("Lunch on Thursday at 12:30, usual place?"))]]);
    for _ in 0..3 {
        copy(mtm, board, "Terminal", &[&[(uti::TEXT, t("git commit -m \"First release\""))]]);
    }
    copy(mtm, board, "Safari", &[&[(uti::TEXT, t("https://example.com/articles/clipboard"))]]);
    let png = painting(2560, 1440, 4, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), (uti::CHROMIUM_SOURCE, t("https://example.com/dashboard"))]]);

    let ns = NSApplication::sharedApplication(mtm);
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        app().open_panel(false);
        spin(mtm, 0.6);
        if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
            let path = dir.join(format!("panel-opened-{name}.png"));
            check!(format!("screenshot: panel just opened, {name}"), preview.is_none() && shoot(&[main], &path));
        }
        app().with_panel(|p| p.select_first());
        press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
        spin(mtm, 0.6);
        if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
            let windows: Vec<Retained<NSWindow>> = [Some(main), preview].into_iter().flatten().collect();
            let path = dir.join(format!("panel-{name}.png"));
            check!(format!("screenshot: panel, {name}"), shoot(&windows, &path));
        }
        app().close_panel();
        spin(mtm, 0.2);
    }
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        app().open_panel(false);
        spin(mtm, 0.3);
        let shot = |what: &str| {
            spin(mtm, 0.5);
            let windows = app().with_panel(|p| p.windows()).map(|(main, side)| [Some(main), side]);
            let windows: Vec<_> = windows.into_iter().flatten().flatten().collect();
            let path = dir.join(format!("panel-{what}-{name}.png"));
            check!(format!("screenshot: {what}, {name}"), windows.len() == 2 && shoot(&windows, &path));
        };
        // Out of order: the text at the bottom, the link, and one from the terminal.
        for row in [6, 4, 5] {
            app().with_panel(|p| p.click(row, NSEventModifierFlags::Command));
        }
        shot("several");
        // What was done, at the bottom. The name of the app may take more room than there is.
        let bottom = |what: &str| {
            spin(mtm, 0.5);
            let main = app().with_panel(|p| p.windows().0).expect("the panel is open");
            let path = dir.join(format!("panel-{what}-{name}.png"));
            check!(format!("screenshot: {what}, {name}"), shoot(&[main], &path));
        };
        press(mtm, 51, "\u{7f}", NSEventModifierFlags::Command);
        bottom("deleted");
        press(mtm, 6, "z", NSEventModifierFlags::Command);
        app().never_save_from("com.example.test", "Safari");
        bottom("ignored");
        press(mtm, 6, "z", NSEventModifierFlags::Command);
        app().with_panel(|p| p.click(3, NSEventModifierFlags::Command));
        shot("mixed");
        app().close_panel();
        spin(mtm, 0.2);
    }
    footers(mtm, dir);
    ns.setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameAqua")).as_deref());
    app().open_panel(false);
    preview(mtm);
    // After a title, the pinned text and another title.
    app().with_panel(|p| p.point_at_row(3));
    let large = resized(mtm, true).is_some();
    if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
        let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
        check!("screenshot: panel, large picture", large && shoot(&windows, &dir.join("panel-picture.png")));
    }
    app().close_panel();
    let before = app().settings();
    let panel = Arrangement { spot: Some((50_000, 100_000)), width: Some(620), height: Some(420) };
    app().apply(Settings { panel, ..before.clone() });
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    spin(mtm, 0.6);
    if let Some((main, _)) = app().with_panel(|p| p.windows()) {
        check!("screenshot: panel, another size", shoot(&[main], &dir.join("panel-resized.png")));
    }
    app().close_panel();
    let compact = Look { theme: Theme::Light, tint: Tint::Purple, lines: 1, text_size: 100 };
    let large = Look { theme: Theme::Dark, tint: Tint::Orange, lines: 3, text_size: 130 };
    for (name, look) in [("compact", compact), ("large", large)] {
        app().apply(Settings { look, ..before.clone() });
        app().open_panel(false);
        spin(mtm, 0.6);
        if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
            let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
            check!(format!("screenshot: panel, {name}"), shoot(&windows, &dir.join(format!("panel-{name}.png"))));
        }
        app().close_panel();
    }
    app().apply(before.clone());
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        app().open_panel(false);
        app().with_panel(|p| p.type_text("lunch"));
        press(mtm, 14, "e", NSEventModifierFlags::Command);
        spin(mtm, 0.6);
        for e in app().editors() {
            check!(format!("screenshot: text, {name}"), shoot(&[e.window()], &dir.join(format!("edit-{name}.png"))));
            e.text().setString(ns_string!("Lunch on Friday at 12:30, usual place?"));
            e.window().performClose(None);
            spin(mtm, 0.2);
            check!(
                format!("screenshot: question, {name}"),
                shoot(&[e.window()], &dir.join(format!("edit-{name}-question.png")))
            );
            REFUSES.set(1);
            press_in(mtm, e.window(), 36, "\r", NSEventModifierFlags::Command);
            REFUSES.set(0);
            spin(mtm, 0.1);
            check!(
                format!("screenshot: refused, {name}"),
                shoot(&[e.window()], &dir.join(format!("edit-{name}-refused.png")))
            );
            e.window().close();
        }
        app().new_text();
        for e in app().editors().iter().filter(|e| !e.is_closed()) {
            spin(mtm, 0.6);
            check!(format!("screenshot: new text, {name}"), shoot(&[e.window()], &dir.join(format!("new-{name}.png"))));
            e.name_field().expect("a field").setStringValue(ns_string!("Quote reply"));
            e.text().setString(ns_string!("Good morning,\nhere is the quote you asked for.\n\nKind regards"));
            e.text().didChangeText();
            spin(mtm, 0.2);
            let path = dir.join(format!("new-{name}-written.png"));
            check!(format!("screenshot: new text, written, {name}"), shoot(&[e.window()], &path));
            e.window().close();
        }
        spin(mtm, 0.2);
    }
    ns.setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameAqua")).as_deref());
    // Two names, and one being written.
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    app().rename(ids[0], "Email signature");
    app().rename(ids[1], "Dashboard, before the summer");
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        for (state, typed) in [("empty", ""), ("written", "Work address")] {
            app().open_panel(false);
            app().with_panel(|p| p.select_first());
            [0; 4].iter().for_each(|_| press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty()));
            press(mtm, 15, "r", NSEventModifierFlags::Command);
            write(typed);
            spin(mtm, 0.6);
            if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
                let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
                let path = dir.join(format!("name-{name}-{state}.png"));
                check!(format!("screenshot: name, {state}, {name}"), shoot(&windows, &path));
            }
            press(mtm, 53, "\u{1b}", NSEventModifierFlags::empty());
            app().close_panel();
            spin(mtm, 0.2);
        }
    }
    ns.setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameAqua")).as_deref());
    ids.iter().for_each(|id| _ = app().rename(*id, ""));
    by_hand(|| {
        let texts =
            ["https://example.com/calendar", "Via Garibaldi 12, second floor", "IT60 X054 2811 1010 0000 0123 456"];
        let pins = texts.map(|text| {
            copy(mtm, board, if text.starts_with("https") { "Safari" } else { "Notes" }, &[&[(uti::TEXT, t(text))]]);
            let rows = app().store().rows(&Query::default(), None).expect("rows");
            let id = rows.iter().find(|r| !r.pinned).expect("the new clip").id;
            app().toggle_pin(&[id]);
            id
        });
        app().open_panel(false);
        app().with_panel(|p| p.point_at_row(4));
        spin(mtm, 0.6);
        let hand = pull_row(mtm, 4, 12.0).expect("a drag");
        hand.over(down_row(2, 0.4));
        spin(mtm, 0.6);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            check!("screenshot: moving a pinned clip", shoot(&[main], &dir.join("panel-order.png")));
        }
        hand.release();
        app().close_panel();
        pins.iter().for_each(|id| app().delete(&[*id]));
    });
    // More clips than the panel can show at once.
    let more = [
        ("Notes", "Passport, charger, headphones, the book for Anna"),
        ("Safari", "https://example.com/recipes/lemon-cake"),
        ("Terminal", "cargo test --workspace"),
        (
            "Mail",
            "Thanks, the second draft reads much better. I would only shorten the ending, and then it is ready to go.",
        ),
        ("Notes", "Via Garibaldi 12, second floor"),
        ("Safari", "https://example.com/trains/timetable?from=Turin"),
        ("Mail", "See you on Monday"),
    ];
    for (app, text) in more {
        copy(mtm, board, app, &[&[(uti::TEXT, t(text))]]);
    }
    let png = painting(1200, 1200, 2, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), (uti::CHROMIUM_SOURCE, t("https://example.com/logo"))]]);
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, t("file:///tmp/Holiday%20photos.zip"))]]);
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        app().open_panel(false);
        spin(mtm, 0.6);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            check!(format!("screenshot: full, {name}"), shoot(&[main], &dir.join(format!("panel-full-{name}.png"))));
        }
        app().with_panel(|p| p.type_text("on"));
        spin(mtm, 0.6);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            check!(
                format!("screenshot: search, {name}"),
                shoot(&[main], &dir.join(format!("panel-search-{name}.png")))
            );
        }
        app().close_panel();
    }
    ns.setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameAqua")).as_deref());
    app().apply(Settings { panel, ..before.clone() });
    app().open_settings();
    if let Some(p) = app().prefs() {
        spin(mtm, 0.4);
        check!("screenshot: panel moved", shoot(&[p.window()], &dir.join("settings-moved.png")));
        app().apply(Settings { paste_directly: true, ..before });
        p.refresh();
        spin(mtm, 0.4);
        check!("screenshot: pasting on", shoot(&[p.window()], &dir.join("settings-pasting.png")));
        app().apply(Settings { paste_directly: false, ..app().settings() });
        p.refresh();
    }
    for (i, name) in ["general", "appearance", "history", "privacy", "about"].iter().enumerate() {
        if let Some(p) = app().prefs() {
            p.select_tab(i as isize);
            spin(mtm, 0.6);
            check!(format!("screenshot: {name}"), shoot(&[p.window()], &dir.join(format!("settings-{name}.png"))));
        }
    }
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        let bundle = Path::new("/Applications/Copylatch.app");
        app().updates().offer(release("99.0.0"), Some(Place::trusting(bundle, "")), true);
        if let Some(w) = app().updates().window() {
            spin(mtm, 0.6);
            check!(
                format!("screenshot: update, {name}"),
                shoot(&[w.window()], &dir.join(format!("update-{name}.png")))
            );
            w.set_busy(true);
            spin(mtm, 0.4);
            check!(format!("screenshot: busy, {name}"), shoot(&[w.window()], &dir.join(format!("busy-{name}.png"))));
            w.set_waiting(true);
            spin(mtm, 0.1);
            let path = dir.join(format!("waiting-{name}.png"));
            check!(format!("screenshot: waiting for a text, {name}"), shoot(&[w.window()], &path));
        }
        app().updates().close();
        let window = shown(mtm, &Question::new(mtm).alert);
        spin(mtm, 0.4);
        let path = dir.join(format!("uninstall-{name}.png"));
        check!(format!("screenshot: uninstall, {name}"), shoot(std::slice::from_ref(&window), &path));
        window.orderOut(None);
        spin(mtm, 0.2);
    }
    color_shots(mtm, board, dir);
    row_shots(mtm, board, dir);
    contrast_shots(mtm, board, dir);
    empty_shots(mtm, dir);
}

/// The panel with a clip of every kind, in rows of every height.
fn row_shots(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    app().store().clear().expect("cleared");
    every_kind(mtm, board);
    let before = app().settings();
    let panel = Arrangement { height: Some(900), ..Arrangement::default() };
    for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        for lines in Look::LINES {
            let look = Look { theme, tint: Tint::Blue, lines, ..Look::default() };
            app().apply(Settings { look, panel, ..before.clone() });
            app().open_panel(false);
            app().with_panel(|p| p.select_first());
            press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
            spin(mtm, 0.4);
            let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
            let path = dir.join(format!("panel-rows-{lines}-{name}.png"));
            check!(format!("screenshot: rows with {lines} lines, {name}"), shoot(&[window], &path));
            app().close_panel();
        }
    }
    app().apply(before);
}

/// The panel with a few colors, and those that are hard to see.
fn color_shots(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    app().store().clear().expect("cleared");
    let text = |from: &str, s: &str| copy(mtm, board, from, &[&[(uti::TEXT, s.as_bytes())]]);
    text("Mail", "Lunch on Thursday at 12:30, usual place?");
    ["#000000", "#FFFFFF", "#00000000", "#0A84FF80"].iter().for_each(|c| text("Safari", c));
    text("Notes", "The new orange is #FF8800");
    ["#34C759", "#F80", "#FF8800CC", "#FF8800"].iter().for_each(|c| text("Notes", c));
    let before = app().settings();
    for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        for (size, lines) in [("", 2), ("-compact", 1)] {
            let look = Look { theme, tint: Tint::Blue, lines, ..Look::default() };
            app().apply(Settings { look, ..before.clone() });
            app().open_panel(false);
            // After the pinned text and an opaque color.
            (0..3).for_each(|_| press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty()));
            let open = preview(mtm).is_some();
            spin(mtm, 0.3);
            if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
                let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
                let path = dir.join(format!("panel-colors{size}-{name}.png"));
                check!(format!("screenshot: colors{size}, {name}"), open && shoot(&windows, &path));
            }
            app().close_panel();
        }
    }
    app().apply(before);
}

/// The panel with Increase Contrast, also while it filters and marks what it found.
fn contrast_shots(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    app().store().clear().expect("cleared");
    for s in ["#FF8800", "Lunch on Thursday at 12:30", "Notes for Friday", "The notes of the meeting"] {
        copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    }
    let before = app().settings();
    let real = increase_contrast(true);
    for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        app().apply(Settings { look: Look { theme, ..Look::default() }, ..before.clone() });
        app().open_panel(false);
        for state in ["", "-several", "-search"] {
            if state == "-search" {
                app().with_panel(|p| p.set_filter(1));
                app().with_panel(|p| p.type_text("notes"));
            }
            app().with_panel(|p| p.select_first());
            if state == "-several" {
                (0..2).for_each(|_| press(mtm, 125, "\u{F701}", NSEventModifierFlags::Shift));
            }
            spin(mtm, 0.4);
            if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
                let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
                let path = dir.join(format!("panel-contrast{state}-{name}.png"));
                check!(format!("screenshot: more contrast{state}, {name}"), shoot(&windows, &path));
            }
        }
        app().close_panel();
    }
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), real);
    app().apply(before);
}

/// The panel of the first launch, and the same one while Copylatch is paused.
fn empty_shots(mtm: MainThreadMarker, dir: &Path) {
    delete_all();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        let look = NSAppearance::appearanceNamed(&NSString::from_str(look));
        NSApplication::sharedApplication(mtm).setAppearance(look.as_deref());
        app().open_panel(false);
        for (paused, state) in [(false, "empty"), (true, "empty-paused")] {
            pause(paused);
            spin(mtm, 0.4);
            let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
            let path = dir.join(format!("panel-{state}-{name}.png"));
            check!(format!("screenshot: {state}, {name}"), shoot(&[window], &path));
        }
        pause(false);
        app().close_panel();
        spin(mtm, 0.2);
    }
}

/// The buttons in the footer, all three of them, in every state.
fn footers(mtm: MainThreadMarker, dir: &Path) {
    let before = app().settings();
    let panel = Arrangement { spot: Some((50_000, 100_000)), ..Arrangement::default() };
    app().apply(Settings { panel, ..before.clone() });
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        let look = NSAppearance::appearanceNamed(&NSString::from_str(look));
        NSApplication::sharedApplication(mtm).setAppearance(look.as_deref());
        app().open_panel(false);
        let all = app().with_panel(|p| p.footer_buttons()).expect("the panel is open");
        for state in ["rest", "hover", "pressed", "paused", "next-copy", "not-saved"] {
            app().troubles().set(Trouble::Copy, state == "not-saved");
            point(&all[0], state == "hover" || state == "pressed");
            all[0].highlight(state == "pressed");
            app().pause_until(match state {
                "paused" => Settings::UNTIL_RESUMED,
                "next-copy" => Settings::UNTIL_NEXT_COPY,
                _ => 0,
            });
            spin(mtm, 0.5);
            let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
            let path = dir.join(format!("buttons-{name}-{state}.png"));
            check!(format!("screenshot: buttons, {state}, {name}"), shoot(&[window], &path));
        }
        app().troubles().set(Trouble::Copy, false);
        pause(false);
        app().close_panel();
        spin(mtm, 0.2);
    }
    app().apply(before);
}
