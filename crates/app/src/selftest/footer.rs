//! What the bottom of the panel says after something was done, and which keys it offers.

use super::helpers::{
    clips, copy, cut, delete_all, find, keyboard, list, meddle, name_field, painting, pause, press, says, see_preview,
    shoot, spin, unpin_all, write,
};
use super::{FAILED, LATER, TRAITS};
use crate::app::app;
use crate::strings::{self, Language, tr};
use crate::voice::heard;
use copylatch_core::{PanelPosition, Query, Settings, uti};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSApplication, NSBitmapImageFileType, NSButton, NSEventModifierFlags, NSEventType, NSPasteboard,
    NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSString, NSTimer};
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;

const MINUTE: i64 = 60_000;

fn footer() -> String {
    app().with_panel(|p| p.footer_text()).unwrap_or_default()
}

/// The button to undo is there.
fn undoes() -> bool {
    app().with_panel(|p| p.notice_button()).flatten().is_some()
}

fn shown() -> usize {
    app().with_panel(|p| p.count()).unwrap_or_default()
}

fn title(id: i64) -> String {
    app().store().clip(id).expect("clip").expect("exists").title
}

fn chosen() -> Vec<String> {
    app().with_panel(|p| p.chosen()).unwrap_or_default().into_iter().map(title).collect()
}

fn id(wanted: &str) -> i64 {
    app().store().rows(&Query::parse(wanted), None).expect("rows")[0].id
}

fn is_pinned(wanted: &str) -> bool {
    app().store().clip(id(wanted)).expect("clip").expect("exists").pinned
}

fn page() -> Retained<NSView> {
    app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents")
}

/// In two pieces, so that nobody takes this file for one with a key in it.
fn secret() -> String {
    format!("{}{}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P63f9a")
}

/// Nobody ever starts it.
pub(super) fn timer() -> Retained<NSTimer> {
    // SAFETY: the target has the action, which takes a timer.
    unsafe { NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(1.0, app(), sel!(tick:), None, false) }
}

/// What the app does all the time by itself. Here nothing does it.
pub(super) fn tick(timer: &NSTimer) {
    // SAFETY: the app has this method.
    let _: () = unsafe { msg_send![app(), tick: timer] };
}

/// The panel is open on these copies, the first at the top.
fn start(mtm: MainThreadMarker, board: &NSPasteboard, texts: &[&str]) {
    app().close_panel();
    spin(mtm, 0.05);
    LATER.store(0, Relaxed);
    unpin_all();
    delete_all();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    texts.iter().rev().for_each(|t| copy(mtm, board, "Notes", &[&[(uti::TEXT, t.as_bytes())]]));
    app().open_panel(false);
    spin(mtm, 0.05);
}

pub(super) fn answering(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path, shots: Option<&Path>) {
    let before = app().settings();
    pinning(mtm, board);
    undoing_more(mtm, board);
    refusing(mtm, board, dir);
    offering(mtm, board);
    counting_down(mtm, board);
    pausing_once(mtm, board);
    looking(mtm, board, dir, shots);
    start(mtm, board, &[]);
    app().close_panel();
    app().apply(before);
    spin(mtm, 0.05);
}

/// A pin that takes a clip out of sight.
fn pinning(mtm: MainThreadMarker, board: &NSPasteboard) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let pin = || press(mtm, 35, "p", command);
    let delete = || press(mtm, 51, "\u{7f}", command);
    let undo = || press(mtm, 6, "z", command);
    let t = tr();
    let all = ["uno", "due", "tre", "quattro", "cinque"];

    start(mtm, board, &all);
    down(none);
    pin();
    check!("a pinned clip that stays in sight has no notice", shown() == 5 && !undoes() && footer() != t.did_pin);
    app().fold_pinned(true);
    app().with_panel(|p| p.reload());
    app().with_panel(|p| p.point_at_row(3));
    heard::listen(true);
    pin();
    check!("one that goes under the folded title has one, with a button", {
        shown() == 3 && is_pinned("tre") && footer() == t.did_pin && undoes()
    });
    check!("voiceover says how to undo it", {
        heard::take().first().is_some_and(|s| s.starts_with(&format!("{}. {}. ", t.did_pin, t.undo_hint)))
    });
    undo();
    check!("command-Z brings it back, selected and without its pin", {
        shown() == 4 && !is_pinned("tre") && chosen() == ["tre"] && !undoes() && app().folds_pinned()
    });
    check!("and is said", heard::take().first().is_some_and(|s| s.starts_with(&format!("{}. ", t.did_unpin))));
    heard::listen(false);

    // Among the deletions, from the last thing done to the first. The title is before the
    // first clip.
    let first = || {
        app().with_panel(|p| p.select_first());
        down(none);
    };
    first();
    delete();
    pin();
    delete();
    check!("a deletion, a pin and a deletion", shown() == 1 && footer() == t.did_delete);
    undo();
    check!("the last deletion is undone first, and the pin is next", {
        shown() == 2 && is_pinned("tre") && footer() == t.did_pin && undoes()
    });
    undo();
    check!("then the pin", shown() == 3 && !is_pinned("tre") && footer() == t.did_delete && undoes());
    undo();
    check!("then the first one", shown() == 4 && !app().can_undo() && !undoes());

    // Several, and a pin that was changed since.
    first();
    down(NSEventModifierFlags::Shift);
    let both = chosen();
    pin();
    check!("of several it says how many", shown() == 2 && footer() == format!("{}, {}", t.did_pin, (t.found)(2)));
    undo();
    check!("which come back together", both.len() == 2 && shown() == 4 && chosen() == both);
    pin();
    app().fold_pinned(false);
    app().with_panel(|p| p.reload());
    let ids: Vec<i64> = both.iter().map(|title| id(title)).collect();
    app().toggle_pin(&ids);
    app().toggle_pin(&ids);
    undo();
    check!("a later change of the same pins is not undone by mistake", both.iter().all(|title| is_pinned(title)));

    // A hidden one is written on the disk by its pin.
    start(mtm, board, &["uno", &secret(), "due"]);
    app().toggle_pin(&[id("due")]);
    app().fold_pinned(true);
    app().with_panel(|p| p.reload());
    app().with_panel(|p| p.point_at_row(3));
    pin();
    check!("a key that was hidden only says that it is pinned", {
        shown() == 1 && footer() == t.did_pin && !undoes() && !app().can_undo()
    });
    app().fold_pinned(false);
}

/// What is left to undo, and how many clips it was.
fn undoing_more(mtm: MainThreadMarker, board: &NSPasteboard) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let delete = || press(mtm, 51, "\u{7f}", command);
    let undo = || press(mtm, 6, "z", command);
    let t = tr();
    let two = format!("{}, {}", t.did_delete, (t.found)(2));

    start(mtm, board, &["uno", "due", "tre", "quattro", "cinque"]);
    down(none);
    down(NSEventModifierFlags::Shift);
    delete();
    check!("the footer says how many were deleted", shown() == 3 && footer() == two && undoes());
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"uno")]]);
    check!("and not one that was copied again", shown() == 4 && footer() == t.did_delete && undoes());
    undo();
    check!("undone, nothing is left to say", shown() == 5 && !undoes());

    app().with_panel(|p| p.select_first());
    down(NSEventModifierFlags::Shift);
    delete();
    app().with_panel(|p| p.select_first());
    delete();
    undo();
    check!("after command-Z the footer says what can still come back", shown() == 3 && footer() == two && undoes());
    down(none);
    check!("until the next key", !undoes() && app().can_undo());
    undo();
    check!("then it comes back all the same", shown() == 5 && !undoes() && !app().can_undo());
}

/// A pin, a name and a place that the disk does not take.
fn refusing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let option = NSEventModifierFlags::Option;
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let refuse = |what: &str| {
        let sql = "BEGIN SELECT RAISE(ABORT, 'a test'); END";
        meddle(dir, &format!("CREATE TRIGGER refuse BEFORE UPDATE OF {what} ON clips {sql}"));
    };
    let accept = || meddle(dir, "DROP TRIGGER refuse");
    let line = tr().change_not_saved;
    // Once, for the ears too.
    let told = |f: &dyn Fn()| {
        heard::take();
        let beeps = app().beeps();
        f();
        footer() == line && app().beeps() == beeps + 1 && heard::take() == [line]
    };

    start(mtm, board, &["uno", "due", "tre"]);
    heard::listen(true);
    down(none);
    refuse("pin");
    let pin = || press(mtm, 35, "p", command);
    check!("a pin that is not saved is told", told(&pin) && !is_pinned("uno") && chosen() == ["uno"]);
    down(none);
    check!("until the next key", footer() != line);
    accept();
    ["uno", "due"].iter().for_each(|s| app().toggle_pin(&[id(s)]));
    app().with_panel(|p| p.select_first());
    refuse("pin");
    let first = || app().store().rows(&Query::default(), None).expect("rows")[0].id;
    check!("so is a new place", told(&|| down(option | command)) && first() == id("uno"));
    accept();
    app().fold_pinned(true);
    app().with_panel(|p| p.reload());
    app().with_panel(|p| p.point_at_row(2));
    pin();
    refuse("pin");
    check!("and a pin that cannot be undone", told(&|| press(mtm, 6, "z", command)) && is_pinned("tre"));
    accept();
    press(mtm, 6, "z", command);
    check!("which can be tried again", !is_pinned("tre") && !app().can_undo());
    app().fold_pinned(false);
    app().with_panel(|p| p.reload());

    app().with_panel(|p| p.select_first());
    press(mtm, 15, "r", command);
    write("Indirizzo");
    refuse("name");
    check!("a name that is not saved is told", told(&|| press(mtm, 36, "\r", none)));
    let written = || name_field().map(|f| f.stringValue().to_string());
    check!("and stays in its field", written().as_deref() == Some("Indirizzo"));
    write(" di casa");
    check!("where one goes on writing", written().as_deref() == Some("Indirizzo di casa"));
    accept();
    press(mtm, 36, "\r", none);
    let name = app().store().clip(id("uno")).expect("clip").expect("exists").name;
    check!("until it is saved", name_field().is_none() && name.as_deref() == Some("Indirizzo di casa"));
    press(mtm, 15, "r", command);
    write("altro");
    refuse("name");
    press(mtm, 36, "\r", none);
    press(mtm, 53, "\u{1b}", none);
    check!("or given up", name_field().is_none() && app().with_panel(|_| ()).is_some());
    accept();
    heard::listen(false);
}

/// The keys at the bottom are those that do something to the selected clip.
fn offering(mtm: MainThreadMarker, board: &NSPasteboard) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let t = tr();
    let png = painting(300, 200, 3, NSBitmapImageFileType::PNG);
    let plain = format!("↩ {}    ⇧↩ {}    ⌘P {}", t.key_copy, t.key_plain, t.key_pin);
    let delete = format!("↩ {}    ⌘P {}    ⌘⌫ {}", t.key_copy, t.key_pin, t.key_delete);
    let hidden = format!("↩ {}    ⌘⌫ {}", t.key_copy, t.key_delete);
    start(mtm, board, &[&secret(), "uno"]);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), (uti::HTML, b"<img src=a>")]]);
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/uno.pdf")]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"due"), (uti::HTML, b"<b>due</b>")]]);
    let kinds = [("a text with a format", &plain), ("a file", &delete), ("a picture", &delete), ("a key", &hidden)];
    for (what, keys) in kinds.into_iter().chain([("a plain text", &delete)]) {
        let before = TRAITS.load(Relaxed);
        press(mtm, 125, "\u{F701}", none);
        spin(mtm, 0.3);
        check!(format!("the keys for {what}"), footer() == **keys);
        check!("the history is asked once", TRAITS.load(Relaxed) == before + 1);
    }
    let before = TRAITS.load(Relaxed);
    (0..4).for_each(|_| keyboard(mtm, NSEventType::KeyDown, 126, "\u{F700}", none, true));
    check!("also once for each with the arrow held", TRAITS.load(Relaxed) == before + 4 && footer() == plain);

    app().with_panel(|p| p.point_at_row(4));
    for (code, key) in [(15, "r"), (14, "e"), (1, "s"), (31, "o")] {
        let beeps = app().beeps();
        press(mtm, code, key, command);
        let nothing = name_field().is_none() && app().editors().is_empty() && app().with_panel(|_| ()).is_some();
        check!(format!("⌘{} on a hidden clip beeps", key.to_uppercase()), nothing && app().beeps() == beeps + 1);
    }
    let kept = app().with_panel(|p| p.selected()).flatten().expect("a clip");
    app().keep_hidden(kept);
    check!("once it is kept it can be pinned", footer() == delete);
}

/// The time that a hidden clip still has, with the panel open.
fn counting_down(mtm: MainThreadMarker, board: &NSPasteboard) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let key = secret();
    let notes: Vec<String> = (1..=20).map(|i| format!("nota {i}")).collect();
    let mut texts: Vec<&str> = notes.iter().map(String::as_str).collect();
    texts.insert(3, &key);
    start(mtm, board, &texts);
    // The third from the top is chosen, and gets a name. The list is a little further down.
    app().with_panel(|p| p.point_at_row(3));
    press(mtm, 15, "r", command);
    write("Un nome");
    let clip = list().enclosingScrollView().expect("the list scrolls").contentView();
    clip.scrollToPoint(NSPoint::new(0.0, 30.0));
    spin(mtm, 0.05);
    let left = |n| format!("Notes · {}", (tr().minutes_left)(n));
    let row = |words: &str| clips(&page()).into_iter().find(|c| says(c, words));
    let before = row(&left(10));
    let selected = chosen();
    LATER.store(4 * MINUTE + 1000, Relaxed);
    check!("the row of a hidden clip follows the time", {
        tick(&timer());
        row(&left(6)).is_some()
    });
    check!(
        "and is the same as before",
        before.is_some_and(|b| row(&left(6)).is_some_and(|r| Retained::as_ptr(&b) == Retained::as_ptr(&r)))
    );
    check!("nothing else moves: the name, the selection and the list", {
        name_field().is_some_and(|f| f.stringValue().to_string() == "Un nome" && f.currentEditor().is_some())
            && chosen() == selected
            && clip.bounds().origin.y == 30.0
    });
    press(mtm, 53, "\u{1b}", none);
    LATER.store(0, Relaxed);
    app().with_panel(|p| p.point_at_row(4));
    see_preview(mtm);
    let side = || app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("a preview");
    let show = find::<NSButton>(&side()).into_iter().find(|b| b.title().to_string() == tr().show).expect("a button");
    // SAFETY: nothing is passed on.
    unsafe { show.performClick(None) };
    let fact = || find::<NSTextField>(&side()).into_iter().find(|l| l.stringValue().to_string() == (tr().minutes)(3));
    let parts = find::<NSButton>(&side());
    LATER.store(7 * MINUTE + 1000, Relaxed);
    check!("so does the preview", {
        tick(&timer());
        fact().is_some()
    });
    check!("which still shows the text, with the same buttons", {
        app().with_panel(|p| p.selected().is_some_and(|id| p.reveals(id))) == Some(true)
            && find::<NSButton>(&side()) == parts
    });
    LATER.store(0, Relaxed);
}

/// An empty panel while copies are not saved.
fn pausing_once(mtm: MainThreadMarker, board: &NSPasteboard) {
    let t = tr();
    let places = || {
        let seen =
            |l: &&Retained<NSTextField>| l.stringValue().to_string() == t.paused && !l.isHiddenOrHasHiddenAncestor();
        find::<NSTextField>(&page()).iter().filter(seen).count()
    };
    start(mtm, board, &[]);
    pause(true);
    check!("paused and empty, the panel says so once, in the middle", places() == 1 && footer().is_empty());
    app().with_panel(|p| p.type_text("niente"));
    check!("with a search, which has its own words there, at the bottom", places() == 1 && footer() == t.paused);
    app().with_panel(|p| p.type_text(""));
    check!("and back", places() == 1 && footer().is_empty());
    app().close_panel();
    app().open_panel(false);
    check!("also when it opens", places() == 1 && footer().is_empty());
    pause(false);
    check!("until copies are saved again", places() == 0 && says(&page(), t.nothing_yet));
    start(mtm, board, &["uno"]);
    pause(true);
    check!("with some clips it is at the bottom", places() == 1 && footer() == t.paused);
    press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
    press(mtm, 51, "\u{7f}", NSEventModifierFlags::Command);
    press(mtm, 56, "", NSEventModifierFlags::empty());
    check!("with the last one deleted, in the middle", places() == 1 && footer().is_empty());
    press(mtm, 6, "z", NSEventModifierFlags::Command);
    check!("and with it back, at the bottom", places() == 1 && footer() == t.paused);
    pause(false);
}

/// Each of these in every language, with its picture in four of them.
fn looking(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path, shots: Option<&Path>) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let shift = NSEventModifierFlags::Shift;
    let before = strings::language();
    let ns = NSApplication::sharedApplication(mtm);
    let key = |code, s: &str, flags| press(mtm, code, s, flags);
    let down = |flags| key(125, "\u{F701}", flags);
    let delete = || key(51, "\u{7f}", command);
    let texts = ["Lunch on Friday at 12:30?", "Via Garibaldi 12", &secret(), "Call the dentist", "Milk, eggs, bread"];
    let states: [(&str, &dyn Fn()); 7] = [
        ("pinned", &|| {
            app().toggle_pin(&[id("Milk")]);
            app().fold_pinned(true);
            app().with_panel(|p| p.reload());
            app().with_panel(|p| p.point_at_row(2));
            key(35, "p", command);
        }),
        ("refused", &|| {
            down(none);
            meddle(dir, "CREATE TRIGGER refuse BEFORE UPDATE OF pin ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END");
            key(35, "p", command);
            meddle(dir, "DROP TRIGGER refuse");
        }),
        ("text", &|| down(none)),
        ("hidden", &|| _ = app().with_panel(|p| p.point_at_row(3))),
        ("deleted", &|| {
            down(none);
            down(shift);
            delete();
        }),
        ("undone", &|| {
            down(none);
            delete();
            delete();
            key(6, "z", command);
        }),
        ("paused", &|| {
            app().close_panel();
            delete_all();
            pause(true);
            app().open_panel(false);
        }),
    ];
    for l in Language::ALL {
        app().close_panel();
        app().set_language(Some(l));
        let four = [Language::English, Language::Italian, Language::German, Language::Japanese];
        let shots = shots.filter(|_| four.contains(&l));
        for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
            if name == "dark" && shots.is_none() {
                continue;
            }
            ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
            let mut wrong = Vec::new();
            for (state, reach) in &states {
                start(mtm, board, &texts);
                reach();
                spin(mtm, 0.05);
                let windows = || app().with_panel(|p| p.windows()).expect("the panel is open");
                wrong.extend(cut(&windows().0));
                if let Some(dir) = shots {
                    spin(mtm, 0.35);
                    let (main, side) = windows();
                    let windows: Vec<_> = [Some(main), side].into_iter().flatten().collect();
                    let path = dir.join(format!("footer-{}-{}-{name}.png", l.code(), state));
                    check!(format!("screenshot: {}", path.display()), shoot(&windows, &path));
                }
                app().fold_pinned(false);
                pause(false);
            }
            check!(format!("{} has room for what the footer says, {name} {wrong:?}", l.name()), wrong.is_empty());
        }
    }
    app().close_panel();
    app().set_language(before.into());
    ns.setAppearance(None);
}
