//! Moving in the list with the mouse, the wheel and the keyboard.

use super::FAILED;
use super::helpers::{
    beside, copy, frame, hold, keyboard, keyboard_at, list, press, preview, spin, titles, wait, write_items,
};
use crate::app::app;
use crate::system;
use copylatch_core::settings::modifier;
use copylatch_core::{Arrangement, Hotkey, Query, Settings, uti};
use objc2::encode::{Encoding, RefEncode};
use objc2::rc::{Retained, autoreleasepool};
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent, NSEventMask, NSEventModifierFlags,
    NSEventType, NSPasteboard, NSScrollViewDidLiveScrollNotification, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSNotificationCenter, NSPoint, NSProcessInfo, NSRect, NSSize, NSString, ns_string};
use std::ffi::c_void;

// MARK: Mouse and keyboard

/// A wheel that turns by this many points, as macOS tells it to a view.
fn wheel(points: i32) -> Retained<NSEvent> {
    #[repr(C)]
    struct CgEvent([u8; 0]);
    // SAFETY: how CoreGraphics names what a CGEventRef points to.
    unsafe impl RefEncode for CgEvent {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateScrollWheelEvent2(
            source: *mut c_void,
            units: u32,
            wheels: u32,
            first: i32,
            second: i32,
            third: i32,
        ) -> *mut CgEvent;
        fn CFRelease(object: *mut c_void);
    }
    // SAFETY: the event is only made, never posted, and released once.
    unsafe {
        let event = CGEventCreateScrollWheelEvent2(std::ptr::null_mut(), 0, 1, points, 0, 0);
        let made: Option<Retained<NSEvent>> = msg_send![NSEvent::class(), eventWithCGEvent: event];
        CFRelease(event.cast());
        made.expect("an event")
    }
}

/// The mouse and the arrows on the same list: neither takes the selection from the other.
pub(super) fn steering(mtm: MainThreadMarker, board: &NSPasteboard) {
    const DOWN: (u16, &str) = (125, "\u{F701}");
    const UP: (u16, &str) = (126, "\u{F700}");
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let selected = || {
        let id = app().with_panel(|p| p.selected()).flatten()?;
        Some(app().store().clip(id).expect("clip").expect("exists").title)
    };
    let is = |title: &str| selected().as_deref() == Some(title);
    let clock = || NSProcessInfo::processInfo().systemUptime();
    let press = |mtm, code, chars: &str, flags| {
        keyboard_at(mtm, clock(), NSEventType::KeyDown, code, chars, flags, false);
    };
    let key = |(code, chars): (u16, &str)| press(mtm, code, chars, none);
    let repeat = |(code, chars): (u16, &str), times: usize| {
        (0..times).for_each(|_| keyboard_at(mtm, clock(), NSEventType::KeyDown, code, chars, none, true));
    };
    // The time is that of the key, however late a slow Mac hears it.
    let delete_at = |when: f64| {
        for flags in [none, command] {
            keyboard_at(mtm, when, NSEventType::KeyDown, 51, "\u{7f}", flags, false);
        }
    };
    // The middle of a row, that far from the left of the list.
    let on_row = |row: isize, x: f64| {
        let (list, window) = (list(), app().with_panel(|p| p.windows().0).expect("the panel is open"));
        let at = NSPoint::new(x, list.rectOfRow(row).mid().y);
        window.convertPointToScreen(list.convertPoint_toView(at, None))
    };
    let mouse = |at: NSPoint| _ = app().with_panel(|p| p.move_mouse(at));
    let by = |at: NSPoint, x: f64, y: f64| NSPoint::new(at.x + x, at.y + y);
    let part = |a: NSPoint, b: NSPoint, way: f64| NSPoint::new(a.x + (b.x - a.x) * way, a.y + (b.y - a.y) * way);
    // Goes there a few points at a time, and says which clips were selected on the way.
    let glide = |from: NSPoint, to: NSPoint| {
        let steps = ((to.x - from.x).hypot(to.y - from.y) / 7.0).ceil() as usize;
        let mut seen: Vec<String> = Vec::new();
        for step in 0..=steps {
            mouse(part(from, to, step as f64 / steps as f64));
            seen.extend(selected());
        }
        seen.dedup();
        seen
    };
    let roll = |points: f64| {
        let (list, scroll) = (list(), list().enclosingScrollView().expect("a scroll view"));
        let clip = scroll.contentView();
        clip.scrollToPoint(NSPoint::new(0.0, list.visibleRect().origin.y + points));
        scroll.reflectScrolledClipView(&clip);
        // SAFETY: the constant is AppKit's own. This is how it says that the user did it.
        unsafe {
            NSNotificationCenter::defaultCenter()
                .postNotificationName_object(NSScrollViewDidLiveScrollNotification, Some(&scroll));
        }
    };
    let shown = || app().with_panel(|p| p.preview()).flatten().and_then(|p| p.clip());
    let id = || app().with_panel(|p| p.selected()).flatten();
    let top = || press(mtm, UP.0, UP.1, command);
    // Longer than anything here waits for.
    let pause = || spin(mtm, 0.4);
    let start = |spot: u32| {
        app().close_panel();
        let panel = Arrangement { spot: Some((spot, 100_000)), ..Arrangement::default() };
        app().apply(Settings { panel, ..Settings::default() });
        app().open_panel(false);
        spin(mtm, 0.05);
    };

    app().close_panel();
    app().store().clear().expect("cleared");
    // Row 0 is the title, and row n is clip n.
    (1..=30).rev().for_each(|i| copy(mtm, board, "Notes", &[&[(uti::TEXT, format!("nota {i}").as_bytes())]]));

    // A bump.
    start(50_000);
    let rest = on_row(5, 100.0);
    mouse(rest);
    check!("coming from afar, the mouse selects", is("nota 5"));
    top();
    key(DOWN);
    mouse(by(rest, 1.0, 0.0));
    mouse(by(rest, 3.0, 4.0));
    check!("after a key, a bump of the mouse selects nothing", is("nota 2"));
    mouse(by(rest, 4.0, 4.0));
    check!("after more than five points the mouse counts", is("nota 5"));
    let edge = by(on_row(5, 100.0), 0.0, -list().rectOfRow(5).size.height / 2.0);
    mouse(by(edge, 0.0, 1.0));
    mouse(by(edge, 0.0, -1.0));
    check!("and from there every point does", is("nota 6"));
    key(UP);
    mouse(by(edge, 0.0, 2.0));
    check!("until the next key", is("nota 5"));
    press(mtm, 35, "p", command);
    press(mtm, 35, "p", command);
    mouse(by(edge, 0.0, -2.0));
    check!("whatever it does", is("nota 5"));

    // The end of the list.
    start(50_000);
    repeat(DOWN, 1);
    check!("an arrow that repeats enters the list", is("nota 1"));
    repeat(DOWN, 33);
    check!("held down, it stops at the end", is("nota 30"));
    key(DOWN);
    check!("a new press starts again from the top", is("nota 1"));
    repeat(UP, 2);
    check!("held up, it stops at the top", is("nota 1"));
    key(UP);
    check!("a new press goes to the end", is("nota 30"));
    let control = NSEventModifierFlags::Control;
    keyboard(mtm, NSEventType::KeyDown, 45, "n", control, true);
    check!("control-N held down stops too", is("nota 30"));
    press(mtm, 45, "n", control);
    check!("and starts again when pressed", is("nota 1"));

    // When the preview follows.
    start(50_000);
    let since = std::time::Instant::now();
    key(DOWN);
    check!("the first preview waits", shown().is_none() || since.elapsed().as_secs_f64() > 0.12);
    preview(mtm);
    let quick = |go: &dyn Fn()| {
        go();
        let before = std::time::Instant::now();
        spin(mtm, 0.03);
        (id().is_some() && shown() == id(), before.elapsed().as_secs_f64() < 0.1)
    };
    check!("with one open, an arrow changes it at once", quick(&|| key(DOWN)).0);
    let waits = |(shown, soon): (bool, bool)| !shown || !soon;
    check!("not one that repeats", waits(quick(&|| repeat(DOWN, 1))));
    pause();
    check!("until it rests", shown() == id());
    check!(
        "nor the mouse",
        waits(quick(&|| {
            mouse(on_row(7, 100.0));
            mouse(on_row(8, 100.0));
        }))
    );
    pause();
    check!("until it rests too", is("nota 8") && shown() == id());

    // On the way to the preview.
    for (spot, side, x) in [(50_000, "right", 130.0), (950_000, "left", 270.0)] {
        start(spot);
        mouse(on_row(7, x));
        mouse(on_row(8, x));
        let window = preview(mtm).expect("the preview is open");
        let right = beside(window, frame()) && window.min().x > frame().min().x;
        check!(format!("the preview is on the {side}"), right == (side == "right"));
        // One of its buttons, near the bottom.
        let button =
            NSPoint::new(if right { window.min().x + 60.0 } else { window.max().x - 60.0 }, window.min().y + 22.0);
        let from = on_row(8, x);
        let far = NSPoint::new(if right { window.max().x - 30.0 } else { window.min().x + 30.0 }, button.y);
        check!("on the way to its farthest button the clip stays", glide(from, far) == ["nota 8"]);
        mouse(on_row(7, x));
        mouse(from);
        preview(mtm);
        check!("and to the nearest", glide(from, button) == ["nota 8"]);
        pause();
        check!("and also there", is("nota 8") && shown() == id());

        // Back, and stopping halfway.
        mouse(on_row(8, x));
        check!("coming back selects as always", is("nota 8"));
        // On the same way, but only as far as two rows above.
        let near = part(from, button, (on_row(6, x).y - from.y) / (button.y - from.y));
        check!("over two other clips", glide(from, near) == ["nota 8"]);
        // Before it is selected: on a slow Mac it would be told too late.
        let landing = clock();
        check!("whoever stops there means the clip under the mouse", wait(mtm, &|| is("nota 6")));
        delete_at(landing + 0.1);
        check!("but cannot delete it before seeing it", titles("").len() == 30 && is("nota 6"));
        pause();
        for (flags, late) in [(none, 0.1), (command, -0.3)] {
            keyboard_at(mtm, landing + late, NSEventType::KeyDown, 51, "\u{7f}", flags, false);
        }
        check!("not even with a key pressed then and heard later", titles("").len() == 30 && is("nota 6"));
        press(mtm, 51, "\u{7f}", none);
        check!("only after", titles("").len() == 29);
        press(mtm, 6, "z", command);

        mouse(on_row(7, x));
        mouse(from);
        preview(mtm);
        glide(from, near);
        app().with_panel(|p| p.click(6, command));
        check!("a click means the clip under the mouse, and only that", {
            is("nota 6") && app().with_panel(|p| p.chosen().len()) == Some(1)
        });
        press(mtm, 53, "\u{1b}", none);
        // The click is heard when the mouse is already somewhere else.
        mouse(on_row(7, x));
        mouse(from);
        preview(mtm);
        glide(from, near);
        app().with_panel(|p| p.mouse_is_at(part(from, button, (on_row(5, x).y - from.y) / (button.y - from.y))));
        app().with_panel(|p| p.click(6, command));
        check!("it is about where it was, not where the mouse is now", {
            is("nota 6") && app().with_panel(|p| p.chosen().len()) == Some(1)
        });
        press(mtm, 51, "\u{7f}", command);
        check!("and what was clicked can be deleted at once", titles("").len() == 29);
        press(mtm, 6, "z", command);

        // Any other direction.
        mouse(on_row(7, x));
        mouse(on_row(8, x));
        preview(mtm);
        check!("straight up, every clip is selected", glide(from, on_row(5, x)).len() == 4);
        mouse(on_row(8, x));
        let away = on_row(6, if right { 20.0 } else { 380.0 });
        check!("and away from the preview", glide(on_row(8, x), away).len() == 3);

        // The mouse stood still at the edge of the row, and then went to the preview.
        let edge = by(on_row(8, x), 0.0, list().rectOfRow(8).size.height / 2.0);
        mouse(on_row(7, x));
        mouse(by(edge, 0.0, -3.0));
        preview(mtm);
        pause();
        mouse(by(edge, if right { 6.0 } else { -6.0 }, 2.0));
        check!("after a pause, only the new direction counts", is("nota 8"));
        pause();

        // A key comes first.
        mouse(on_row(8, x));
        glide(from, near);
        key(DOWN);
        pause();
        check!("a key wins over a mouse that has stopped", is("nota 9"));
        mouse(on_row(7, x));
        mouse(from);
        preview(mtm);
        glide(from, near);
        roll(20.0);
        check!("and the wheel does not wait", selected().is_some() && !is("nota 8"));

        // A flick, an arrow while the list still goes, and then to the preview.
        start(spot);
        mouse(on_row(7, x));
        mouse(from);
        preview(mtm);
        let flick = std::time::Instant::now();
        roll(6.0);
        key(DOWN);
        let kept = selected();
        mouse(part(from, button, 0.05));
        roll(6.0);
        glide(part(from, button, 0.05), near);
        roll(6.0);
        let in_time = flick.elapsed().as_secs_f64() < 0.12;
        check!("a list that goes by itself does not stop who goes to the preview", !in_time || selected() == kept);
    }

    // The wheel.
    start(50_000);
    let under = || {
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let at = list().convertPoint_fromView(window.convertPointFromScreen(rest), None);
        format!("nota {}", list().rowAtPoint(at))
    };
    mouse(rest);
    top();
    roll(2.0);
    roll(-2.0);
    check!("a wheel that is only brushed selects nothing", is("nota 1"));
    roll(60.0);
    check!("the wheel selects what comes under the mouse", is(&under()) && !is("nota 1"));
    let (turning, coming) = (std::time::Instant::now(), clock());
    roll(120.0);
    check!("and goes on", is(&under()));
    delete_at(coming + 0.1);
    check!("a clip that has just come there is not deleted", titles("").len() == 30);
    roll(120.0);
    // On a slow Mac it can be another turn by now.
    let same = turning.elapsed().as_secs_f64() < 0.15;
    check!("the same turn does not take the selection back from a key", !same || !is(&under()));
    pause();
    roll(60.0);
    check!("a new one does", is(&under()));
    pause();
    press(mtm, 51, "\u{7f}", none);
    check!("after a while it is deleted", titles("").len() == 29);
    press(mtm, 6, "z", command);

    pause();
    app().with_panel(|p| p.select_first());
    repeat(DOWN, 20);
    check!("a list scrolled by the arrows means nothing", is("nota 21") && under() != "nota 5");
    pause();
    roll(2.0);
    check!("nor do the points it went by count for the wheel", is("nota 21"));
    press(mtm, 125, "\u{F701}", NSEventModifierFlags::Shift);
    pause();
    roll(-200.0);
    check!("the wheel leaves several clips alone", app().with_panel(|p| p.chosen().len()) == Some(2));
    press(mtm, 53, "\u{1b}", none);

    // As macOS tells it, and not as we do.
    start(50_000);
    mouse(rest);
    top();
    list().enclosingScrollView().expect("a scroll view").scrollWheel(&wheel(-150));
    check!("a real turn of the wheel does it too", { wait(mtm, &|| under() != "nota 5" && is(&under())) });
    app().close_panel();
    spin(mtm, 0.05);
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
}

/// The shortcut held down, as with Command-Tab: pressed again it moves down the list,
/// and letting go chooses.
pub(super) fn holding(mtm: MainThreadMarker, board: &NSPasteboard) {
    const C: u16 = 8;
    let none = NSEventModifierFlags::empty();
    let (command, shift) = (NSEventModifierFlags::Command, NSEventModifierFlags::Shift);
    let both = command | shift;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let selected = || {
        let id = app().with_panel(|p| p.selected()).flatten()?;
        Some(app().store().clip(id).expect("clip").expect("exists").title)
    };
    let is = |title: &str| selected().as_deref() == Some(title);
    let is_open = || app().with_panel(|_| ()).is_some();
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    // What Carbon says of the shortcut, and then the panel of its modifiers.
    let shortcut = |times: usize| (0..times).for_each(|_| app().press_shortcut());
    let down = |flags| keyboard(mtm, NSEventType::FlagsChanged, 55, "", flags, false);
    let left_open = || {
        down(none);
        is_open()
    };
    let start_again = || {
        app().close_panel();
        spin(mtm, 0.02);
    };
    let fresh = |paste_directly: bool| {
        start_again();
        app().store().clear().expect("cleared");
        app().apply(Settings { paste_directly, ..Settings::default() });
        (1..=5).for_each(|i| text(&format!("nota {i}")));
    };

    // Once, as always.
    fresh(false);
    shortcut(1);
    check!("the shortcut opens the panel with nothing selected", is_open() && selected().is_none());
    let count = board.changeCount();
    check!("letting go leaves it there", left_open() && selected().is_none() && board.changeCount() == count);
    shortcut(1);
    check!("pressing it later closes it", !is_open());

    // Again, without letting go.
    shortcut(2);
    check!("held and pressed again, it selects the copy before the last", is("nota 4"));
    shortcut(1);
    check!("and then the one before", is("nota 3"));
    down(shift);
    check!("one modifier still down is not letting go", is_open() && is("nota 3"));
    let pastes = app().times_pasted();
    down(none);
    check!("letting go chooses", !is_open() && pasted().as_deref() == Some("nota 3") && app().times_pasted() == pastes);
    shortcut(2);
    check!("the clip in use is skipped", is("nota 5"));
    down(none);
    check!("so twice goes back and forth", pasted().as_deref() == Some("nota 5"));

    // The modifiers of the shortcut do not choose several clips.
    shortcut(1);
    check!("a click with them down uses one clip", app().with_panel(|p| p.pick(2, both)) == Some(false));
    press(mtm, 125, "\u{F701}", both);
    press(mtm, 125, "\u{F701}", both);
    check!("and an arrow moves to one", app().with_panel(|p| p.chosen().len()) == Some(1));
    down(none);
    start_again();

    // As Return, and not as Shift-Return.
    let html = b"<b>ricca</b>";
    fresh(true);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"ricca"), (uti::HTML, html)]]);
    text("dopo");
    let rich = || board.dataForType(&NSString::from_str(uti::HTML)).is_some_and(|d| d.to_vec() == html);
    let pastes = app().times_pasted();
    shortcut(2);
    down(shift);
    down(none);
    check!("it also pastes, if asked to, with the formatting", rich() && app().times_pasted() == pastes + 1);
    // Until then no other clip can be chosen.
    wait(mtm, &|| !app().is_pasting());
    text("ancora dopo");
    shortcut(2);
    press(mtm, 36, "\r", both);
    check!("return while held is a plain return", !is_open() && rich() && app().times_pasted() == pastes + 2);

    // Where it starts.
    fresh(false);
    let id = |title: &str| app().store().rows(&Query::parse(title), None).expect("rows")[0].id;
    app().toggle_pin(&[id("nota 1")]);
    app().toggle_pin(&[id("nota 2")]);
    shortcut(2);
    check!("pinned clips are not where it starts", is("nota 4"));
    shortcut(2);
    check!("they come after the last one", is("nota 1"));
    start_again();
    app().toggle_pin(&[id("nota 5")]);
    shortcut(2);
    check!("the last copy may be pinned", is("nota 4"));
    start_again();
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"hunter2"), ("org.nspasteboard.ConcealedType", b"")]]);
    app().toggle_pin(&[id("nota 5")]);
    shortcut(2);
    check!("after a copy that was not saved, it starts from the last clip", is("nota 5"));
    ["nota 1", "nota 2"].iter().for_each(|t| app().toggle_pin(&[id(t)]));

    // A change of mind.
    fresh(false);
    let count = board.changeCount();
    shortcut(3);
    press(mtm, 53, "\u{1b}", both);
    check!("escape closes it", !is_open());
    shortcut(1);
    app().with_panel(|p| p.type_text("nota"));
    shortcut(1);
    press(mtm, 53, "\u{1b}", both);
    check!("also during a search", !is_open());
    shortcut(2);
    press(mtm, 35, "p", both);
    check!(
        "another key too, and it still does its own",
        left_open() && app().store().clip(id("nota 4")).unwrap().unwrap().pinned
    );
    app().toggle_pin(&[id("nota 4")]);
    start_again();
    shortcut(2);
    press(mtm, 7, "x", none);
    check!("and so does typing", left_open());
    start_again();
    shortcut(2);
    hold(mtm, NSPoint::new(3.0, 3.0), NSSize::ZERO);
    check!("and a click", left_open());
    start_again();
    check!("none of these chooses anything", board.changeCount() == count);

    // Other ways to move.
    shortcut(1);
    press(mtm, 125, "\u{F701}", both);
    check!("while held an arrow moves by one", is("nota 5"));
    check!("but does not choose by itself", left_open() && board.changeCount() == count);
    press(mtm, 125, "\u{F701}", command);
    check!("later, with Command, it goes to the end", is("nota 1"));
    start_again();
    shortcut(2);
    let row = |title: &str| {
        let wanted = id(title);
        let found = (0..20).find(|r| {
            app().with_panel(|p| p.point_at_row(*r));
            app().with_panel(|p| p.selected()).flatten() == Some(wanted)
        });
        found.is_some()
    };
    check!("bumping the mouse does not change the clip", !row("nota 2") && is("nota 4"));
    press(mtm, 125, "\u{F701}", both);
    down(none);
    check!("the arrows do", !is_open() && pasted().as_deref() == Some("nota 3"));
    shortcut(1);
    check!("before that, the mouse selects as always", row("nota 2"));
    shortcut(1);
    check!("and the shortcut goes on from there", is("nota 1"));
    start_again();

    // The key itself stays down, and repeats.
    let repeat = |flags| (0..5).for_each(|_| keyboard(mtm, NSEventType::KeyDown, C, "c", flags, true));
    shortcut(1);
    repeat(both);
    repeat(command);
    check!("a key held down counts once", is_open() && selected().is_none());
    shortcut(1);
    let before = selected();
    repeat(both);
    repeat(command);
    check!("also after moving", is_open() && selected() == before && before.is_some());
    text("arrivata adesso");
    check!("a new copy does not move it", selected() == before);
    down(none);
    check!("and letting go still chooses", !is_open() && pasted() == before);

    // Let go before the panel had the keyboard.
    let count = board.changeCount();
    let look = |flags| app().with_panel(|p| p.look(flags));
    shortcut(1);
    look(both);
    look(none);
    look(command);
    look(none);
    shortcut(1);
    check!("a single look at the keyboard is not enough", is_open() && selected().is_some());
    start_again();
    shortcut(1);
    look(none);
    look(none);
    check!("two are, and the panel stays", is_open() && selected().is_none());
    shortcut(1);
    check!("so the next press closes it", !is_open());
    shortcut(2);
    press(mtm, 125, "\u{F701}", none);
    check!("a key without the modifiers says it too", left_open() && board.changeCount() == count);
    shortcut(1);
    check!("and then the next press closes it", !is_open());

    // Any shortcut.
    let control = NSEventModifierFlags::Control;
    let set = |key_code, modifiers| {
        app().apply(Settings { hotkey: Hotkey { key_code, modifiers }, ..app().settings() });
    };
    set(9, modifier::CONTROL);
    shortcut(2);
    let before = selected();
    down(control);
    press(mtm, 45, "n", control);
    check!("control-N moves too", is_open() && selected().is_some() && selected() != before);
    let before = selected();
    down(none);
    check!("one modifier is enough", !is_open() && pasted() == before);
    set(96, 0);
    shortcut(2);
    check!("with none, it opens and closes", !is_open());
    set(8, modifier::COMMAND | modifier::SHIFT);
    app().open_panel(true);
    shortcut(1);
    check!("a panel opened from the icon closes", !is_open());
    app().store().clear().expect("cleared");
    shortcut(3);
    check!("an empty list has nothing to choose", left_open());
    app().close_panel();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

// MARK: Real keys

/// A plain window that writes down the keys it receives.
pub(super) fn target(mtm: MainThreadMarker) {
    let ns = NSApplication::sharedApplication(mtm);
    ns.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    // SAFETY: standard initializer. The window lives until the process ends.
    let window = unsafe {
        let w = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(80.0, 80.0), NSSize::new(320.0, 120.0)),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        );
        w.setReleasedWhenClosed(false);
        w
    };
    window.setTitle(ns_string!("Copylatch test target"));
    window.makeKeyAndOrderFront(None);
    let log = block2::RcBlock::new(|e: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid event.
        let e = unsafe { e.as_ref() };
        println!("key {} command {}", e.keyCode(), e.modifierFlags().contains(NSEventModifierFlags::Command));
        std::ptr::null_mut()
    });
    // SAFETY: the monitor swallows every key, so nothing is ever pasted here.
    let _monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &log) };
    #[allow(deprecated)]
    ns.activateIgnoringOtherApps(true);
    println!("ready");
    spin(mtm, 20.0);
}

pub(super) fn real_keys(mtm: MainThreadMarker, board: &NSPasteboard) {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    const K: u16 = 40;
    const RETURN: u16 = 36;
    const CONTROL_OPTION_COMMAND: u64 = 0x0004_0000 | 0x0008_0000 | 0x0010_0000;

    if !system::can_paste(false) {
        return println!("skip: no Accessibility permission");
    }
    for text in ["incollami", "tenendo premuto"] {
        copy(mtm, board, "Notes", &[&[(uti::TEXT, text.as_bytes())]]);
    }
    let all = modifier::CONTROL | modifier::OPTION | modifier::COMMAND;
    app().apply(Settings {
        hotkey: Hotkey { key_code: u32::from(K), modifiers: all },
        paste_directly: true,
        ..Settings::default()
    });
    app().go_live();
    autoreleasepool(|_| write_items(board, &[&[(uti::TEXT, b"dal timer")]]));
    let kept = (0..60).any(|_| {
        spin(mtm, 0.05);
        titles("").first().map(String::as_str) == Some("dal timer")
    });
    check!("a new copy is noticed by itself", kept);

    let me = std::env::current_exe().expect("path");
    let mut child =
        Command::new(me).args(["--self-test", "--target"]).stdout(Stdio::piped()).spawn().expect("target window");
    let pid = child.id() as i32;
    let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let (sink, out) = (lines.clone(), child.stdout.take().expect("output"));
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            sink.lock().expect("lock").push(l);
        }
    });
    let in_front = || {
        objc2_app_kit::NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .is_some_and(|a| a.processIdentifier() == pid)
    };
    let wait = |what: &dyn Fn() -> bool| wait(mtm, what);
    let is_open = || app().with_panel(|p| p.windows().0.isKeyWindow()) == Some(true);

    // No key is ever sent unless the test window has the keyboard.
    if wait(&in_front) {
        system::press_key(K, CONTROL_OPTION_COMMAND);
        check!("the global shortcut opens the panel", wait(&is_open));
        check!("the other app stays in front", in_front());
        if is_open() && in_front() {
            system::press_key(RETURN, 0);
            let pasted = || lines.lock().expect("lock").iter().any(|l| l == "key 9 command true");
            check!("return pastes into the other app", wait(&pasted));
            check!("and nothing else reaches it", lines.lock().expect("lock").len() == 2);
            let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
            check!("the clip is on the pasteboard", text.as_deref() == Some("dal timer"));
        }
        if in_front() {
            system::press_key(K, CONTROL_OPTION_COMMAND);
            let opened = wait(&is_open);
            system::press_key(K, CONTROL_OPTION_COMMAND);
            check!("the shortcut also closes the panel", opened && wait(&|| app().with_panel(|_| ()).is_none()));
        }
        // The same three modifiers, one after the other, and then back up.
        let modifiers = |down: bool| {
            let keys = [(59, 0x0004_0001), (58, 0x0008_0020), (55, 0x0010_0008)];
            let flags = |n: usize| keys[..n].iter().map(|(_, flag)| flag).sum();
            match down {
                true => (0..3).for_each(|n| system::send_key(keys[n].0, flags(n + 1), true, true)),
                false => (0..3).rev().for_each(|n| system::send_key(keys[n].0, flags(n), false, true)),
            }
        };
        let is_closed = || app().with_panel(|_| ()).is_none();
        let selected = || app().with_panel(|p| p.selected()).flatten();
        if in_front() {
            let before = lines.lock().expect("lock").len();
            modifiers(true);
            system::press_key(K, CONTROL_OPTION_COMMAND);
            let opened = wait(&is_open) && selected().is_none();
            system::press_key(K, CONTROL_OPTION_COMMAND);
            let moved = wait(&|| selected().is_some());
            // Always, whatever happens: nobody else would let them go.
            modifiers(false);
            check!("held and pressed again, it moves down the list", opened && moved);
            check!("letting go pastes", wait(&|| is_closed() && lines.lock().expect("lock").len() > before));
            spin(mtm, 0.3);
            let last = lines.lock().expect("lock").split_off(before);
            check!("once, and nothing else", last == ["key 9 command true"]);
            let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
            check!("the copy before the last", text.as_deref() == Some("tenendo premuto"));
        }
        if in_front() {
            // Faster than any hand: the panel is not there yet.
            modifiers(true);
            system::press_key(K, CONTROL_OPTION_COMMAND);
            modifiers(false);
            let opened = wait(&is_open);
            spin(mtm, 0.3);
            check!("let go before the panel opens, it stays there", opened && is_open() && selected().is_none());
            modifiers(true);
            system::press_key(K, CONTROL_OPTION_COMMAND);
            modifiers(false);
            check!("and closes the next time", wait(&is_closed));
        }
        if in_front() {
            app().open_panel(false);
            wait(&is_open);
            press(mtm, 43, ",", NSEventModifierFlags::Command);
            let on_top = || app().prefs().is_some_and(|p| p.window().isKeyWindow());
            check!("settings come to the front", wait(&on_top));
        }
    } else {
        println!("skip: the test window could not come to the front");
    }
    let _ = child.kill();
    let _ = child.wait();
}
