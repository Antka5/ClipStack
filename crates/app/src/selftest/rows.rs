//! The rows of the list: their order, groups, folding and how they move.

use super::helpers::{
    Item, answer_setting, by_hand, clips, copy, delete_all, down_row, drawing, edge_width, fading, find, hold,
    increase_contrast, items, keyboard, list, marks, meddle, name_field, painting, parts, press, preview, pull_row,
    reduce_motion, says, see_preview, shoot, spin, titles, unpin_all, wait, write,
};
use super::{FAILED, MOTION};
use crate::app::app;
use crate::strings::{Language, tr};
use crate::views::{ClipCell, ClipRow, FoldTitle};
use crate::voice::heard;
use crate::{strings, system, views, voice};
use block2::RcBlock;
use copylatch_core::{Clip, Look, PanelPosition, Query, Settings, Store, Tint, uti};
use objc2::rc::{Retained, Weak, autoreleasepool};
use objc2::runtime::{AnyObject, Imp, ProtocolObject, Sel};
use objc2::{ClassType, MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAppearance, NSApplication, NSBezierPath, NSBitmapImageFileType,
    NSBitmapImageRep, NSButton, NSColor, NSColorSpace, NSDragOperation, NSDraggingContext, NSDraggingDestination,
    NSEvent, NSEventModifierFlags, NSEventType, NSFont, NSFontWeightSemibold, NSImage, NSPasteboard, NSScrollView,
    NSSearchField, NSTextField, NSTextView, NSView, NSWindow,
};
use objc2_foundation::{NSArray, NSData, NSPoint, NSRange, NSRect, NSSize, NSString, NSTimer};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

// MARK: Order of the pinned clips

/// Puts the pinned clips in another order, with the mouse and with the keyboard.
pub(super) fn ordering(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (option, command) = (NSEventModifierFlags::Option, NSEventModifierFlags::Command);
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let rows = |q: &str| -> Vec<i64> {
        app().store().rows(&Query::parse(q), None).expect("rows").iter().map(|r| r.id).collect()
    };
    let png = painting(300, 200, 3, NSBitmapImageFileType::PNG);
    let files = ["file:///tmp/uno.pdf", "file:///tmp/due.pdf"].map(|f| [(uti::FILE_URL, f.as_bytes())]);
    let clips: [&[Item]; 8] = [
        &[&[(uti::TEXT, b"nota zero")]],
        &[&[(uti::TEXT, b"https://example.com/uno")]],
        &[&[(uti::TEXT, b"nota due"), (uti::HTML, b"<b>nota</b> due")]],
        &[&[(uti::PNG, &png)]],
        &files.each_ref().map(|i| &i[..]),
        // Formatted, with no plain text: nothing that other apps could take.
        &[&[(uti::HTML, b"<i>cinque</i>")]],
        &[&[(uti::TEXT, b"nota sei")]],
        &[&[(uti::TEXT, b"nota sette")]],
    ];
    const PINNED: usize = 6;
    let v = clips.map(|items| {
        copy(mtm, board, "Notes", items);
        rows("").into_iter().max().expect("a clip")
    });
    v[..PINNED].iter().for_each(|id| app().toggle_pin(&[*id]));
    // By number, as they are above. The ones that are not pinned come last.
    let order = || -> Vec<usize> { rows("").iter().filter_map(|id| v.iter().position(|i| i == id)).collect() };
    let selected = || app().with_panel(|p| p.selected()).flatten().and_then(|id| v.iter().position(|i| *i == id));
    let is = |pinned: [usize; PINNED]| order() == [&pinned[..], &[7, 6]].concat();
    let is_open = || app().with_panel(|_| ()).is_some();
    check!("the pinned clips are in the order they were pinned", is([0, 1, 2, 3, 4, 5]));

    // A title, the pinned ones from row 1 to 6, another title and two more clips.
    const TODAY: isize = PINNED as isize + 1;
    app().open_panel(false);
    let before = (board.changeCount(), app().times_pasted());
    let hand = pull_row(mtm, 1, 12.0);
    check!("pulling a clip drags it", hand.is_some());
    let Some(hand) = hand else { return };
    let kept = || is_open() && (board.changeCount(), app().times_pasted()) == before;
    check!("without using it", kept());
    check!("this app lets it move", hand.mask(NSDraggingContext::WithinApplication).contains(NSDragOperation::Move));
    // On itself macOS sends it back, which is the same as leaving it there.
    let parts = [0.1, 0.4, 0.6, 0.9];
    let places = |rows: std::ops::Range<isize>| -> Vec<bool> {
        rows.flat_map(|r| parts.map(|part| hand.over(down_row(r, part)))).collect()
    };
    check!("it can be let go between the pinned clips, and on both titles", {
        places(0..1).iter().chain(&places(2..TODAY + 1)).all(|p| *p)
    });
    check!("and nowhere else", !places(TODAY + 1..TODAY + 3).iter().any(|p| *p));
    hand.over(down_row(3, 0.8));
    check!("letting it go puts it there", hand.release() && is([1, 2, 0, 3, 4, 5]));
    check!("selected, in a panel that stays open", selected() == Some(0) && kept());
    check!("nothing is in hand after that", !hand.over(down_row(1, 0.2)));

    let carry = |row: isize, to: NSPoint| {
        let hand = pull_row(mtm, row, 12.0).expect("a drag");
        hand.over(to);
        hand.release()
    };
    check!("up works too, on the title", carry(5, down_row(0, 0.2)) && is([4, 1, 2, 0, 3, 5]));
    check!("and down to the end, on the next one", carry(2, down_row(TODAY, 0.2)) && is([4, 2, 0, 3, 5, 1]));
    check!("what cannot leave the panel has a place too", carry(5, down_row(2, 0.2)) && is([4, 5, 2, 0, 3, 1]));
    let stays = [down_row(2, 0.8), down_row(3, 0.7), down_row(4, 0.2)].map(|to| {
        carry(3, to);
        is([4, 5, 2, 0, 3, 1])
    });
    check!("let go where it was, it stays there", stays == [true; 3]);
    check!("let go among the others, too", !carry(3, down_row(TODAY + 1, 0.5)) && is([4, 5, 2, 0, 3, 1]));
    check!("other clips find no place among the pinned ones", {
        let hand = pull_row(mtm, TODAY + 1, 12.0).expect("a drag");
        !(0..=TODAY + 2).any(|r| hand.over(down_row(r, 0.5))) && !hand.release() && is([4, 5, 2, 0, 3, 1])
    });

    // What the finger feels.
    let hand = pull_row(mtm, 2, 12.0).expect("a drag");
    let felt = |to: NSPoint| {
        let before = app().taps();
        hand.over(to);
        app().taps() - before
    };
    // Over its own row macOS does not even ask the list, but it does at the edge of the next.
    let own = down_row(3, 0.2);
    check!("nothing is felt where the clip already is", felt(down_row(2, 0.4)) == 0 && felt(own) == 0);
    check!("a new place is felt", felt(down_row(4, 0.4)) == 1);
    check!("once", felt(down_row(4, 0.4)) == 0);
    check!("and so is the next", felt(down_row(5, 0.4)) == 1);
    check!("not where it was", felt(own) == 0);
    check!("but from there any place is new", felt(down_row(5, 0.4)) == 1);
    check!("nor where it cannot go, or coming back from there", {
        felt(down_row(TODAY + 1, 0.5)) == 0 && felt(down_row(4, 0.4)) == 0 && felt(down_row(5, 0.4)) == 1
    });
    list().draggingExited(Some(ProtocolObject::from_ref(&*hand)));
    check!("nor coming back over the list", felt(down_row(3, 0.8)) == 0 && felt(down_row(2, 0.4)) == 0);
    let before = app().taps();
    hand.release();
    check!("letting it go is not felt", app().taps() == before && is([4, 5, 2, 0, 3, 1]));
    let hand = pull_row(mtm, TODAY + 1, 12.0).expect("a drag");
    check!("other clips are never felt", {
        (0..=TODAY + 2).for_each(|r| _ = hand.over(down_row(r, 0.5)));
        !hand.release() && app().taps() == before
    });
    let late = pull_row(mtm, 1, 12.0).expect("a drag");
    app().toggle_pin(&[v[5]]);
    late.over(down_row(3, 0.8));
    check!("the list may change under a drag", late.release() && order()[..5] == [2, 0, 4, 3, 1]);
    app().toggle_pin(&[v[5]]);
    check!("a new pin goes last", is([2, 0, 4, 3, 1, 5]));

    let reopen = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
    };
    reopen();
    [1, 2].iter().for_each(|row| _ = app().with_panel(|p| p.pick(*row, command)));
    check!("several clips together only leave the panel", {
        let hand = pull_row(mtm, 1, 12.0).expect("a drag");
        !(0..=TODAY).any(|r| hand.over(down_row(r, 0.5))) && !hand.release() && is([2, 0, 4, 3, 1, 5])
    });
    reopen();

    // The keyboard.
    let up = || press(mtm, 126, "\u{F700}", option | command);
    let down = || press(mtm, 125, "\u{F701}", option | command);
    let arrow = || press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
    reopen();
    down();
    check!("the keys wait for a choice", is([2, 0, 4, 3, 1, 5]) && selected().is_none());
    arrow();
    down();
    check!("option-command-down moves a pinned clip down", is([0, 2, 4, 3, 1, 5]) && selected() == Some(2));
    down();
    up();
    up();
    check!("option-command-up moves it up", is([2, 0, 4, 3, 1, 5]) && selected() == Some(2));
    up();
    check!("the first one stays first", is([2, 0, 4, 3, 1, 5]) && selected() == Some(2));
    (0..9).for_each(|_| down());
    check!("and the last one last", is([0, 4, 3, 1, 5, 2]) && selected() == Some(2));
    arrow();
    down();
    up();
    check!("the others do not move", is([0, 4, 3, 1, 5, 2]) && selected() == Some(7));

    // Command and a number, then the next launch.
    press(mtm, 19, "2", command);
    let used: Option<Vec<String>> = board.pasteboardItems().map(|i| {
        i.iter().filter_map(|i| i.stringForType(&NSString::from_str(uti::FILE_URL))).map(|s| s.to_string()).collect()
    });
    check!(
        "command-2 follows the new order",
        used.is_some_and(|u| u == ["file:///tmp/uno.pdf", "file:///tmp/due.pdf"])
    );
    check!("and using a clip does not move it", is([0, 4, 3, 1, 5, 2]));
    let again = Store::open(&dir.join("history.sqlite")).expect("the history");
    let again: Vec<i64> = again.rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    check!("the order is there after a restart", again == rows(""));

    // Only some of the pinned clips are on show.
    app().open_panel(false);
    app().with_panel(|p| p.type_text("nota"));
    check!(
        "a search shows two of the pinned clips",
        app().with_panel(|p| p.count()) == Some(4) && selected() == Some(0)
    );
    check!("one is put after the other", carry(1, down_row(2, 0.8)) && order()[..6] == [4, 3, 1, 5, 2, 0]);
    check!("still selected", selected() == Some(0));
    up();
    check!("or before, past the hidden ones that follow it", order()[..6] == [4, 3, 1, 5, 0, 2]);
    app().with_panel(|p| p.type_text(""));
    app().with_panel(|p| p.set_filter(1));
    let shown = app().with_panel(|p| p.count());
    check!(
        "the same with a filter",
        shown == Some(5) && {
            carry(1, down_row(3, 0.8));
            order()[..6] == [4, 3, 1, 0, 2, 5]
        }
    );

    // Out of the panel nothing changes: what a clip gives does not depend on the pin.
    reopen();
    let row = |clip: usize| 1 + order().iter().position(|i| *i == clip).expect("a row") as isize;
    for (clip, name) in ["a text", "a link", "a formatted text", "a picture", "two files"].iter().enumerate() {
        let hand = pull_row(mtm, row(clip), 12.0).expect("a drag");
        let copies = hand.mask(NSDraggingContext::OutsideApplication) == NSDragOperation::Copy;
        let pinned = hand.gives();
        hand.release();
        app().toggle_pin(&[v[clip]]);
        // One more title above it.
        let hand = pull_row(mtm, row(clip) + 1, 12.0).expect("a drag");
        let free = hand.gives();
        hand.release();
        app().toggle_pin(&[v[clip]]);
        let something = |d: &Vec<u8>| if clip == 3 { *d == png } else { !d.is_empty() };
        let whole = pinned.len() == if clip == 4 { 2 } else { 1 } && pinned.iter().flatten().any(|(_, d)| something(d));
        check!(format!("{name} is dragged into other apps as before"), copies && whole && pinned == free);
    }
    let hand = pull_row(mtm, row(5), 12.0).expect("a drag");
    let kinds: Vec<String> = hand.gives().into_iter().flatten().map(|(kind, _)| kind).collect();
    check!("a clip that other apps cannot take gives them nothing", kinds == [crate::panel::PLACE_ONLY]);
    hand.release();
    app().toggle_pin(&[v[5]]);
    check!("without a pin it does not even move", pull_row(mtm, row(5) + 1, 12.0).is_none());

    // A click whose hand shakes.
    let link = row(1);
    for by in [0.0, 2.0, -2.0] {
        reopen();
        board.clearContents();
        let click = pull_row(mtm, link, by).is_none() && wait(mtm, &|| !is_open());
        let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
        check!(format!("a click that slips by {by} points uses the clip"), {
            click && text.as_deref() == Some("https://example.com/uno")
        });
    }
    reopen();
    let drag = pull_row(mtm, link, 7.0);
    check!("a little further it is a drag", drag.is_some_and(|hand| !hand.gives().is_empty()) && is_open());
    app().close_panel();
    v.iter().for_each(|id| app().delete(&[*id]));
    spin(mtm, 0.05);
    app().apply(Settings::default());
}

// MARK: Rows

/// How high the blocks of selected clips are, from the top, along a line this far from the
/// left side of the panel. In points, and as they come out on the screen.
fn selected_along(window: &Retained<NSWindow>, x: f64, dir: &Path) -> Vec<f64> {
    let path = dir.join("list.png");
    let data = shoot(std::slice::from_ref(window), &path).then(|| std::fs::read(&path).ok()).flatten();
    let picture = data.and_then(|d| NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(&d))).expect("a picture");
    let (scale, wide) = (window.backingScaleFactor(), picture.pixelsWide() as f64);
    // The shadow is as wide on the left as on the right.
    let column = ((wide - window.frame().size.width * scale) / 2.0 + x * scale) as isize;
    let blue = |y: isize| {
        let color = picture.colorAtX_y(column, y).and_then(|c| c.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()));
        color.is_some_and(|c| c.blueComponent() - c.redComponent() > 0.4)
    };
    let mut parts = Vec::new();
    for y in 0..picture.pixelsHigh() {
        match (blue(y), y > 0 && blue(y - 1)) {
            (true, false) => parts.push(1.0 / scale),
            (true, true) => *parts.last_mut().expect("it has begun") += 1.0 / scale,
            _ => {}
        }
    }
    // A filter can have the same color, but no row is as low.
    parts.retain(|height| *height > 24.0);
    parts
}

/// What is together in the list looks so: the clips of a section, those chosen one after
/// the other, and what goes on beyond the edges.
pub(super) fn grouping(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let window = || app().with_panel(|p| p.windows().0).expect("the panel is open");
    let page = || window().contentView().expect("contents");
    let scroll = || find::<NSScrollView>(&page()).remove(0);
    let look = Look { tint: Tint::Blue, ..Look::default() };
    let usual = Settings { position: PanelPosition::Center, look, ..Settings::default() };
    app().store().clear().expect("cleared");
    (1..=6).for_each(|i| text(&format!("nota {i}")));
    let pin = app().store().rows(&Query::default(), None).expect("rows")[0].id;
    app().toggle_pin(&[pin]);

    // The rows are a title, a pinned clip, another title and five clips.
    let mut wrong = Vec::new();
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            app().apply(Settings { look: Look { lines, text_size, ..Look::default() }, ..usual.clone() });
            app().open_panel(false);
            wait(mtm, &|| clips(&page()).len() >= 2);
            let title = |row: isize| {
                let view = list().viewAtColumn_row_makeIfNecessary(0, row, true).expect("a title");
                let label = find::<NSTextField>(&view).remove(0);
                let whole = label.cell().is_some_and(|c| c.cellSize().width <= label.frame().size.width);
                (list().rectOfRow(row).size.height, label.frame(), label.font().expect("a font"), whole)
            };
            let ((first, at, font, whole), (second, below, _, whole_too)) = (title(0), title(2));
            // SAFETY: AppKit font weight constant.
            let weight = unsafe { NSFontWeightSemibold };
            let bold = NSFont::systemFontOfSize_weight(11.0 * (f64::from(text_size) / 100.0), weight);
            // As far from the clips under it, and with more room above.
            let good = second == first + 6.0 && at.origin == below.origin && at.max().y <= first && *font == *bold;
            let good = good && whole && whole_too;
            if !good {
                wrong.push(format!("{lines} lines at {text_size}%: {first} and {second} points, {at:?}, {below:?}"));
            }
            app().close_panel();
        }
    }
    check!("titles stand out, and are further from the clips above than from their own", wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));

    app().apply(usual.clone());
    let click = |row: isize| app().with_panel(|p| p.click(row, command));
    // Just inside the edge of the rows, where round corners leave something out, and further
    // in, where nothing does.
    let blocks = || {
        spin(mtm, 0.2);
        [8.5, 17.0].map(|x| selected_along(&window(), x, dir))
    };
    let row = 38.0;
    // One part for each block, as high as it is, but for its two round ends.
    let are = |wanted: &[f64]| {
        let [edge, whole] = blocks();
        let round = |seen: f64, all: f64| (all - 14.0..all - 4.0).contains(&seen);
        let good = whole == wanted && edge.len() == wanted.len() && edge.iter().zip(wanted).all(|(s, w)| round(*s, *w));
        if !good {
            println!("     {edge:?} at the edge, {whole:?} inside, not {wanted:?}");
        }
        good
    };
    app().open_panel(false);
    app().with_panel(|p| p.point_at_row(3));
    check!("a selected clip has round corners", are(&[row]));
    [4, 6, 5].iter().for_each(|r| _ = click(*r));
    check!("chosen clips that touch are one block", are(&[4.0 * row]));
    click(1);
    check!("a title between them keeps them apart", are(&[row, 4.0 * row]));
    click(5);
    check!("without one in the middle there are two", are(&[row, 2.0 * row, row]));
    press(mtm, 35, "p", command);
    // Pinned, they are at the top: a title, the four of them, a title and the other two.
    check!("they are one again when the list changes", are(&[4.0 * row]));
    press(mtm, 53, "\u{1b}", none);
    app().with_panel(|p| p.point_at_row(2));
    check!("and one alone is round again", are(&[row]));
    app().close_panel();

    let real = increase_contrast(true);
    app().open_panel(false);
    app().with_panel(|p| p.point_at_row(2));
    [3, 4].iter().for_each(|r| _ = click(*r));
    spin(mtm, 0.2);
    // How far the edge of a row goes beyond it, above and below, where the row cuts it.
    let beyond = |row: isize| {
        let cell = list().viewAtColumn_row_makeIfNecessary(0, row, false)?;
        let (all, edge) = (cell.bounds(), cell.subviews().firstObject()?);
        let shown = !edge.isHidden() && edge_width(&edge) == 1.0 && cell.clipsToBounds();
        shown.then(|| (edge.frame().max().y - all.max().y, all.origin.y - edge.frame().origin.y))
    };
    let around = [1, 2, 3, 4].map(beyond);
    let one = around == [None, Some((0.0, 14.0)), Some((14.0, 14.0)), Some((14.0, 0.0))];
    check!("with Increase Contrast a block has one edge around it", one);
    if !one {
        println!("     {around:?}");
    }
    app().close_panel();
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), real);

    // One pixel, as wide as the panel, where the list ends. At the top and at the bottom.
    let edges = || {
        let (all, list) = (page().bounds(), scroll().frame());
        let pixel = 1.0 / window().backingScaleFactor();
        let lines = page().subviews().iter().map(|v| (v.frame(), v)).collect::<Vec<_>>();
        let there = |y: f64| {
            let line = NSRect::new(NSPoint::new(0.0, y), NSSize::new(all.size.width, pixel));
            lines.iter().find(|(f, _)| *f == line).map(|(_, v)| v.clone())
        };
        [there(list.max().y), there(list.origin.y - pixel)]
    };
    let shown = || edges().map(|e| e.is_some_and(|v| v.alphaValue() == 1.0 && !v.isHidden()));
    let moving = || edges().iter().flatten().any(|v| fading(v));
    let real = reduce_motion(false);
    app().open_panel(false);
    spin(mtm, 0.1);
    check!(
        "a list with nothing more to show has no lines",
        edges().iter().all(Option::is_some) && shown() == [false; 2]
    );
    check!("and the panel is as high as its clips", {
        list().frame().size.height == scroll().contentView().bounds().size.height
            && list().rectOfRow(list().numberOfRows() - 1).max().y == list().frame().size.height
    });
    app().close_panel();
    (7..=20).for_each(|i| text(&format!("nota {i}")));
    app().open_panel(false);
    check!("a long one has a line at the bottom, from the start", shown() == [false, true] && !moving());
    spin(mtm, 0.1);
    check!("which stays", shown() == [false, true] && !moving());
    app().with_panel(|p| p.step(10));
    app().with_panel(|p| p.step(3));
    check!("another one comes at the top as the list goes down", shown() == [true, true] && moving());
    app().with_panel(|p| p.step(10));
    check!("the one at the bottom goes at the end", shown() == [true, false]);
    app().with_panel(|p| p.select_first());
    check!("and the one at the top at the beginning", shown() == [false, true]);
    app().with_panel(|p| p.type_text("nota 12"));
    spin(mtm, 0.1);
    check!("a search with few results has none", shown() == [false; 2]);
    press(mtm, 53, "\u{1b}", none);
    spin(mtm, 0.1);
    check!("they are back with the whole list", shown() == [false, true]);
    let (usual_frame, more) = (window().frame(), 400.0);
    let high = NSSize::new(usual_frame.size.width + 60.0, usual_frame.size.height + more);
    window().setFrame_display(NSRect::new(usual_frame.origin, high), true);
    check!("a panel with room for all has none, wherever its edges are", {
        edges().iter().all(Option::is_some) && shown() == [false; 2]
    });
    window().setFrame_display(usual_frame, true);
    check!("until it is small again", shown() == [false, true]);
    // The fades above have to end first.
    wait(mtm, &|| !moving());
    reduce_motion(true);
    app().with_panel(|p| p.step(10));
    app().with_panel(|p| p.step(3));
    check!("with Reduce Motion they come at once", shown() == [true, true] && !moving());
    app().close_panel();
    unpin_all();
    answer_setting(sel!(accessibilityDisplayShouldReduceMotion), real);
    app().apply(Settings::default());
}

/// The title of the pinned clips hides them and shows them, with the keyboard, the mouse
/// and VoiceOver.
pub(super) fn folding(mtm: MainThreadMarker, board: &NSPasteboard, dir: Option<&Path>) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let (shift, option) = (NSEventModifierFlags::Shift, NSEventModifierFlags::Option);
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let t = tr();
    let window = || app().with_panel(|p| p.windows().0).expect("the panel is open");
    let page = || window().contentView().expect("contents");
    let title = |id: i64| app().store().clip(id).expect("clip").expect("exists").title;
    let selected = || app().with_panel(|p| p.selected()).flatten().map(title);
    let is = |wanted: &str| selected().as_deref() == Some(wanted);
    let count = || app().with_panel(|p| p.count()).unwrap_or_default();
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    let is_open = || app().with_panel(|_| ()).is_some();
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    let (left, right) = (|| press(mtm, 123, "\u{F702}", none), || press(mtm, 124, "\u{F703}", none));
    let (up, down) = (|flags| press(mtm, 126, "\u{F700}", flags), |flags| press(mtm, 125, "\u{F701}", flags));
    let enter = || press(mtm, 36, "\r", none);
    let escape = || press(mtm, 53, "\u{1b}", none);
    let id = |title: &str| app().store().rows(&Query::parse(title), None).expect("rows")[0].id;
    let fold_title = || find::<FoldTitle>(&page()).into_iter().next();
    // What is written after the name, if anything.
    let number = || {
        let labels = find::<NSTextField>(&*fold_title()?);
        labels.get(1).filter(|l| !l.isHidden()).map(|l| l.stringValue().to_string())
    };
    let folded = || app().folds_pinned();
    // The title is the first row, and no clip is selected with it.
    let on_title =
        || list().selectedRow() == 0 && selected().is_none() && footer().starts_with(&format!("↩ {}", t.key_open));
    let key_of = |wanted: &str| {
        let cell = clips(&page()).into_iter().find(|c| says(c, wanted))?;
        Some(find::<NSTextField>(&cell)[2].stringValue().to_string())
    };
    let reopen = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let said = |wanted: &[String]| {
        let heard = heard::take();
        let good = heard == wanted;
        if !good {
            println!("     heard {heard:?}, not {wanted:?}");
        }
        good
    };
    let words = |n: u64, state: &str| format!("{}, {}, {state}", t.pinned, (t.found)(n));
    let read = |name: &str| heard::fresh(voice::describe(id(name)).expect("a clip"));

    delete_all();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    (1..=6).for_each(|i| text(&format!("nota {i}")));
    ["nota 1", "nota 2", "nota 3"].iter().for_each(|n| app().toggle_pin(&[id(n)]));
    app().open_panel(false);
    spin(mtm, 0.05);
    check!("the pinned clips are listed, under a title that can hide them", {
        count() == 6 && !folded() && fold_title().is_some() && number().is_none()
    });

    // With the keyboard.
    down(none);
    check!("the first stop is a clip: an open title is not one", is("nota 1") && preview(mtm).is_some());
    left();
    check!("left hides them and selects the title", folded() && on_title() && count() == 3);
    check!("which says how many they are", number().as_deref() == Some("3"));
    check!("the first of the others is the first clip", key_of("nota 6").as_deref() == Some("⌘1"));
    let no_preview = || {
        spin(mtm, 0.3);
        app().with_panel(|p| p.windows().1.is_none()) == Some(true)
    };
    check!("a title has no preview, and the one of the clip is gone", no_preview());
    let (before, changes) = (titles(""), board.changeCount());
    for (code, key) in [(8, "c"), (35, "p"), (14, "e"), (15, "r"), (51, "\u{7f}"), (1, "s"), (31, "o")] {
        press(mtm, code, key, command);
    }
    press(mtm, 51, "\u{7f}", none);
    press(mtm, 36, "\r", NSEventModifierFlags::Control);
    up(command | option);
    check!("the keys for clips do nothing to it", {
        is_open()
            && on_title()
            && titles("") == before
            && board.changeCount() == changes
            && app().editors().is_empty()
            && app().with_panel(|p| p.name_field().is_none()) == Some(true)
            && app().store().clip(id("nota 1")).expect("clip").expect("exists").pinned
    });
    down(none);
    check!("down goes on to the first clip", is("nota 6"));
    left();
    check!("where left does nothing", is("nota 6") && folded());
    up(none);
    check!("and up comes back", on_title());
    up(none);
    check!("the last clip is before it", is("nota 4"));
    down(none);
    down(shift);
    check!("shift-down passes over it", is("nota 6"));
    down(shift);
    up(shift);
    up(shift);
    check!("shift-up does not choose it", app().with_panel(|p| p.chosen()) == Some(vec![id("nota 6")]));
    escape();
    down(none);
    enter();
    check!("return shows them, with the first one selected", !folded() && is("nota 1") && count() == 6);
    keyboard(mtm, NSEventType::KeyDown, 36, "\r", none, true);
    check!("still down, it does not use it", is_open() && board.changeCount() == changes);
    down(none);
    left();
    right();
    check!("right shows them too", !folded() && is("nota 1"));

    // It stays as it was left.
    left();
    let saved = app().store().settings().expect("settings").folded;
    check!("it is written with the settings", saved == [String::new()]);
    reopen();
    check!("closing the panel changes nothing", folded() && count() == 3 && number().as_deref() == Some("3"));
    check!("with nothing selected, return is for the first clip", key_of("nota 6").as_deref() == Some("↩"));
    if let Some(dir) = dir {
        fold_shots(mtm, dir);
        reopen();
    }
    enter();
    check!("and uses that one", !is_open() && pasted().as_deref() == Some("nota 6"));
    app().press_shortcut();
    app().press_shortcut();
    check!("the shortcut, held, passes over the title", is("nota 5"));
    (0..2).for_each(|_| app().press_shortcut());
    check!("also from the last clip", is("nota 6"));
    app().close_panel();
    spin(mtm, 0.05);

    // Searches and filters.
    app().open_panel(false);
    app().with_panel(|p| p.type_text("nota 2"));
    check!("a search finds a folded clip", is("nota 2") && fold_title().is_none());
    let field = find::<NSSearchField>(&page()).remove(0);
    let caret = || field.currentEditor().map(|e| e.selectedRange()).map(|r| (r.location, r.length));
    if let Some(e) = field.currentEditor() {
        e.setSelectedRange(NSRange::new(6, 0));
    }
    left();
    let before = caret();
    right();
    let moved = before == Some((5, 0)) && caret() == Some((6, 0));
    if !moved {
        println!("     the caret went to {before:?}, then to {:?}", caret());
    }
    check!("where left and right move the caret", moved && folded() && is("nota 2"));
    escape();
    check!("without it they are folded again", count() == 3 && selected().is_none() && fold_title().is_some());
    press(mtm, 48, "\t", none);
    check!("a filter shows them all", count() == 6 && fold_title().is_none());
    down(none);
    left();
    check!("and cannot fold them", is("nota 1") && count() == 6);
    press(mtm, 48, "\t", shift);
    check!("until it is off", count() == 3);

    // Pinning, deleting and undoing.
    down(none);
    down(none);
    down(none);
    press(mtm, 35, "p", command);
    check!("a clip that gets a pin goes under the title, which counts it", {
        folded() && count() == 2 && number().as_deref() == Some("4") && is("nota 4")
    });
    enter_first(mtm);
    down(none);
    press(mtm, 51, "\u{7f}", command);
    up(none);
    left();
    check!("one of three is deleted", folded() && number().as_deref() == Some("3"));
    press(mtm, 6, "z", command);
    check!("bringing it back shows them", !folded() && is("nota 2") && count() == 6);
    press(mtm, 51, "\u{7f}", command);
    app().with_panel(|p| p.select_first());
    left();
    app().with_panel(|p| p.type_text("nota 6"));
    press(mtm, 6, "z", command);
    check!("also from a search that hides it", !folded() && is("nota 2") && count() == 6);
    text("nota 7");
    app().with_panel(|p| p.select_first());
    left();
    text("nota 8");
    check!("a new copy leaves the title selected", on_title() && count() == 4);

    // The mouse.
    let click = |row: isize| {
        app().with_panel(|p| p.click(row, none));
        // The rows come when they are drawn.
        spin(mtm, 0.05);
    };
    click(0);
    check!("a click on the title shows them, and selects none", !folded() && count() == 8 && selected().is_none());
    check!("so return is for the first one", key_of("nota 1").as_deref() == Some("↩"));
    click(0);
    check!("another click hides them", folded() && count() == 4 && on_title());
    app().with_panel(|p| p.point_at_row(2));
    check!("the mouse selects the clips under it", is("nota 8"));
    app().with_panel(|p| p.point_at_row(0));
    check!("and the title", on_title());
    let at = list().convertPoint_toView(list().rectOfRow(0).mid(), None);
    let moves = panel_moves(|| hold(mtm, at, NSSize::new(40.0, 0.0)));
    spin(mtm, 0.05);
    check!("dragged by the title, the panel moves and nothing opens", folded() && moves == 1);
    let moves = panel_moves(|| hold(mtm, at, NSSize::new(3.0, 0.0)));
    check!("a click that slips is still a click", !folded() && moves == 0);
    click(0);

    // Clips chosen one by one, some of them out of sight.
    click(0);
    [1, 6].iter().for_each(|row| _ = app().with_panel(|p| p.pick(*row, command)));
    let both = app().with_panel(|p| p.chosen()).unwrap_or_default();
    click(0);
    let left_over = app().with_panel(|p| p.chosen()).unwrap_or_default();
    check!("a chosen clip that is hidden is not chosen any more", both.len() == 2 && left_over == both[1..]);

    // What VoiceOver says.
    reopen();
    heard::listen(true);
    down(none);
    check!("the title is read, with how many clips it hides", said(&[words(4, t.is_folded)]));
    enter();
    check!("then that it is open, and the clip", said(&[format!("{}. {}", t.did_open, read("nota 1"))]));
    left();
    check!("and that it is folded again", said(&[words(4, t.is_folded)]));
    let button = fold_title().expect("the title");
    // SAFETY: the constant is AppKit's own.
    let role = button.accessibilityRole().is_some_and(|r| *r == *unsafe { NSAccessibilityButtonRole });
    let label = button.accessibilityLabel().map(|l| l.to_string());
    check!("it is a button that says its state", role && label == Some(words(4, t.is_folded)));
    check!("which can be pressed", button.accessibilityPerformPress() && wait(mtm, &|| !folded()) && is("nota 1"));
    let label = fold_title().and_then(|b| b.accessibilityLabel()).map(|l| l.to_string());
    check!("and says the other one", label == Some(words(4, t.is_open)));
    heard::take();
    left();
    down(none);
    heard::take();
    press(mtm, 35, "p", command);
    let next = selected().expect("a clip");
    check!("after a pin, the clip that is selected now", {
        said(&[format!("{}. {}. {}", t.did_pin, t.undo_hint, read(&next))])
    });
    heard::listen(false);

    // Nothing but pinned clips.
    let all: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    app().close_panel();
    let others: Vec<i64> =
        all.into_iter().filter(|id| !app().store().clip(*id).expect("clip").expect("exists").pinned).collect();
    app().toggle_pin(&others);
    reopen();
    check!("a title alone is what return opens", {
        count() == 0 && selected().is_none() && footer().starts_with(&format!("↩ {}", t.key_open))
    });
    enter();
    check!("so nothing is out of reach", count() == 8 && is("nota 1"));
    app().close_panel();
    unpin_all();
    app().apply(Settings::default());
    app().open_panel(false);
    check!("without pinned clips there is nothing to fold", fold_title().is_none());
    app().close_panel();
    spin(mtm, 0.05);
}

/// How many times macOS is asked to move the panel with the mouse. It follows the real one,
/// so here it would go nowhere.
fn panel_moves(f: impl FnOnce()) -> u32 {
    static MOVES: AtomicU32 = AtomicU32::new(0);
    extern "C-unwind" fn moves(_: &NSWindow, _: Sel, _: &NSEvent) {
        MOVES.fetch_add(1, Relaxed);
    }
    MOVES.store(0, Relaxed);
    let method = NSWindow::class().instance_method(sel!(performWindowDragWithEvent:)).expect("a method");
    // SAFETY: `Imp` stands for a function of any type, and this one has the right type.
    let real = unsafe {
        method.set_implementation(std::mem::transmute::<extern "C-unwind" fn(&NSWindow, Sel, &NSEvent), Imp>(moves))
    };
    f();
    // SAFETY: the implementation it had.
    unsafe { method.set_implementation(real) };
    MOVES.load(Relaxed)
}

/// Goes to the title from anywhere, and opens it.
fn enter_first(mtm: MainThreadMarker) {
    app().with_panel(|p| p.select_first());
    press(mtm, 36, "\r", NSEventModifierFlags::empty());
}

/// The title of the pinned clips, folded and not, selected and not.
fn fold_shots(mtm: MainThreadMarker, dir: &Path) {
    let before = app().settings();
    let ns = NSApplication::sharedApplication(mtm);
    let language = strings::language();
    let languages = [Language::English, Language::German, Language::Japanese];
    for language in languages {
        app().close_panel();
        app().set_language(Some(language));
        for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
            ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
            for (large, size) in [("", 100), ("-large", 150)] {
                app().apply(Settings { look: Look { text_size: size, ..before.look }, ..before.clone() });
                app().open_panel(false);
                for state in ["folded", "selected", "open"] {
                    match state {
                        "selected" => _ = app().with_panel(|p| p.select_first()),
                        "open" => press(mtm, 36, "\r", NSEventModifierFlags::empty()),
                        _ => {}
                    }
                    spin(mtm, 0.2);
                    let main = app().with_panel(|p| p.windows().0).expect("the panel is open");
                    let path = dir.join(format!("fold-{}-{name}-{state}{large}.png", language.code()));
                    check!(format!("screenshot: {}", path.display()), shoot(&[main], &path));
                }
                app().close_panel();
            }
        }
    }
    app().set_language(Some(language));
    ns.setAppearance(None);
    app().apply(before);
}

/// How a view is getting to its place: for how long, and the curve. Nothing when it is
/// there already.
pub(super) fn glide(view: &NSView) -> Option<(f64, [f32; 4])> {
    let layer = view.layer()?;
    // SAFETY: methods of CALayer, CAAnimation and CAMediaTimingFunction, with their types.
    unsafe {
        let keys: Option<Retained<NSArray<NSString>>> = msg_send![&*layer, animationKeys];
        let of_place = keys?.iter().find(|k| k.to_string().starts_with("position"))?;
        let animation: Option<Retained<AnyObject>> = msg_send![&*layer, animationForKey: &*of_place];
        let animation = animation?;
        let curve: Option<Retained<AnyObject>> = msg_send![&*animation, timingFunction];
        let mut points = [0.0; 4];
        for (i, two) in points.chunks_mut(2).enumerate() {
            let _: () = msg_send![&*curve.clone()?, getControlPointAtIndex: i + 1, values: two.as_mut_ptr()];
        }
        Some((msg_send![&*animation, duration], points))
    }
}

/// The rows on show stay while one types, and say what is in their place now. What they have
/// to say is worked out here, not asked of the list.
pub(super) fn typing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    // The one that was copied last, wherever the pinned ones are.
    let last =
        || app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).max().expect("a clip");
    let text = |from: &str, s: &str| {
        copy(mtm, board, from, &[&[(uti::TEXT, s.as_bytes())]]);
        last()
    };
    delete_all();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    // The clips from the oldest: what is found, and the title.
    let mut all: Vec<(i64, String)> = Vec::new();
    for (name, color) in [("rossa", NSColor::redColor()), ("blu", NSColor::blueColor())] {
        let png = drawing(300, 300, NSBitmapImageFileType::PNG, || {
            color.set();
            NSBezierPath::fillRect(NSRect::new(NSPoint::ZERO, NSSize::new(300.0, 300.0)));
        });
        copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
        let name = format!("figura {name}");
        app().store().set_name(last(), &name).expect("a name");
        all.push((last(), name));
    }
    for i in 0..60 {
        let title = format!("riga {i:02} {} {}", ["verde", "giallo", "viola"][i % 3], ["pari", "dispari"][i % 2]);
        all.push((text("Notes", &title), title));
    }
    all.reverse();
    let pinned = [all[7].0, all[20].0];
    let all = RefCell::new(all);
    // What is used is the newest again.
    let used = |id: i64| {
        let mut all = all.borrow_mut();
        let at = all.iter().position(|c| c.0 == id).expect("a clip");
        all[..=at].rotate_right(1);
    };
    pinned.iter().for_each(|id| app().toggle_pin(&[*id]));
    // In the order they were pinned, and then from the newest.
    let found = |q: &str| -> Vec<(i64, String)> {
        let all = all.borrow();
        let has = |title: &str| q.split_whitespace().all(|w| title.contains(w));
        let first = pinned.iter().filter_map(|id| all.iter().find(|c| c.0 == *id));
        let rest = all.iter().filter(|c| !pinned.contains(&c.0));
        first.chain(rest).filter(|c| has(&c.1)).cloned().collect()
    };

    let type_in = |q: &str| app().with_panel(|p| p.type_text(q)).expect("the panel is open");
    let draw = || {
        list().layoutSubtreeIfNeeded();
        spin(mtm, 0.01);
    };
    let is_clip = |row: isize| app().with_panel(|p| p.is_clip(row)) == Some(true);
    let row_of = |nth: usize| (0..list().numberOfRows()).filter(|r| is_clip(*r)).nth(nth).expect("a row");
    let cell_at =
        |row: isize| list().viewAtColumn_row_makeIfNecessary(0, row, false).and_then(|c| c.downcast::<ClipCell>().ok());
    let on_show = || clips(&list()).into_iter().filter(|c| list().rowForView(c) >= 0).collect::<Vec<_>>();
    let chosen = || app().with_panel(|p| p.chosen()).unwrap_or_default();
    let texts = |c: &ClipCell| find::<NSTextField>(c).iter().map(|f| f.stringValue().to_string()).collect::<Vec<_>>();
    // Also before anything is drawn, and before the list is asked to read anything again. Then
    // some rows may have no view yet, but none may say something else.
    let right = |q: &str, drawn: bool| {
        let (wanted, t, mut wrong) = (found(q), list(), Vec::new());
        // A clip has its number, and a title has none. Midnight may have come meanwhile.
        let (mut lines, mut section) = (Vec::new(), "");
        let today = system::day_start(system::now(), 0);
        for (i, (id, title)) in wanted.iter().enumerate() {
            let at = || app().store().clip(*id).expect("the history").expect("a clip").last_at;
            let its = if pinned.contains(id) {
                tr().pinned
            } else if at() >= today {
                tr().today
            } else {
                tr().yesterday
            };
            if its != section {
                lines.push((0, its));
                section = its;
            }
            lines.push((i + 1, title.as_str()));
        }
        // The first line is always a title.
        let first = (!q.is_empty() && !wanted.is_empty()).then_some(1);
        let selected: Vec<isize> = (0..t.numberOfRows()).filter(|r| t.isRowSelected(*r)).collect();
        if selected != first.as_slice() {
            wrong.push(format!("rows {selected:?} are selected, not {first:?}"));
        }
        if chosen() != first.map(|_| wanted[0].0).as_slice() {
            wrong.push(format!("{:?} are chosen", chosen()));
        }
        if t.numberOfRows() != lines.len() as isize {
            wrong.push(format!("{} rows, not {}", t.numberOfRows(), lines.len()));
        }
        let seen = t.rowsInRect(t.visibleRect());
        for (row, (nth, title)) in lines.into_iter().enumerate() {
            let high = t.rectOfRow(row as isize).size.height;
            let clip = nth > 0;
            if high != if clip { 38.0 } else { [22.0, 28.0][row.min(1)] } {
                wrong.push(format!("row {row} is {high} high"));
            }
            let Some(view) = t.viewAtColumn_row_makeIfNecessary(0, row as isize, false) else {
                if drawn && (seen.location..seen.location + seen.length).contains(&row) {
                    wrong.push(format!("row {row} is not there"));
                }
                continue;
            };
            let says: Vec<String> = find::<NSTextField>(&view).iter().map(|f| f.stringValue().to_string()).collect();
            let good = if clip {
                let key = match nth {
                    1 if first.is_none() => "↩".into(),
                    1..=9 => format!("⌘{nth}"),
                    _ => String::new(),
                };
                let words: usize = q.split_whitespace().map(|w| title.matches(w).count()).sum();
                let marked = view.downcast_ref::<ClipCell>().map(|c| marks(c).len());
                says[0] == title && says.last() == Some(&key) && marked == Some(words)
            } else {
                // Only without a search the title of the pinned clips folds them.
                let folds = view.downcast_ref::<FoldTitle>().is_some();
                says.iter().any(|s| s == title) && folds == (row == 0 && q.is_empty())
            };
            if !good {
                wrong.push(format!("row {row} says {says:?}, not {title:?}"));
            }
        }
        wrong.iter().take(3).for_each(|w| println!("     {q:?}: {w}"));
        wrong.is_empty()
    };

    app().open_panel(false);
    draw();
    let (mut stayed, mut some) = (Vec::new(), 0);
    let all_right =
        ["r", "ri", "riga", "riga v", "riga ve", "viola", "viola 5", "zz", "", "gia", "riga p", "blu", "riga"].map(
            |q| {
                draw();
                let cells = || (0..list().numberOfRows()).map(&cell_at).collect::<Vec<_>>();
                let before = cells();
                type_in(q);
                let at_once = right(q, false);
                draw();
                let right = at_once && right(q, true);
                // A clip where a clip was: a title is another view.
                let mut both =
                    before.iter().zip(&cells()).filter_map(|(a, b)| a.clone().zip(b.clone())).collect::<Vec<_>>();
                some += both.len();
                both.retain(|(a, b)| Retained::as_ptr(a) != Retained::as_ptr(b));
                stayed.push(both.is_empty());
                right
            },
        );
    check!("each letter lists what it finds, and selects the first one", all_right == [true; 13]);
    check!("the rows on show stay", some > 80 && stayed.iter().all(|s| *s));

    // Two pictures, one after the other in the same row.
    let picture = |c: &ClipCell| {
        let tile = find::<views::Tile>(c).pop()?;
        tile.displayIfNeeded();
        // SAFETY: a property of CALayer, whose contents are an image of AppKit.
        let image: Option<Retained<NSImage>> = unsafe { msg_send![&*tile.layer()?, contents] };
        image
    };
    // Whether it is still somewhere.
    let watch = |c: &ClipCell| autoreleasepool(|_| Weak::from_retained(&picture(c).expect("a picture")));
    let color_of = |q: &str| {
        type_in(q);
        draw();
        let image = picture(&*cell_at(row_of(0))?)?;
        let rep =
            NSBitmapImageRep::imageRepWithData(&*image.TIFFRepresentation()?)?.downcast::<NSBitmapImageRep>().ok()?;
        parts(&*rep.colorAtX_y(rep.pixelsWide() / 2, rep.pixelsHigh() / 2)?)
    };
    let mostly = |c: Option<[i32; 3]>, n: usize| c.is_some_and(|c| c[n] > 200 && c.iter().sum::<i32>() - c[n] < 200);
    let (red, blue, again) = (color_of("figura ro"), color_of("figura bl"), color_of("figura ros"));
    check!("a picture takes the place of another one", mostly(red, 0) && mostly(blue, 2) && red == again);
    let cell = cell_at(row_of(0)).expect("a row");
    let image = watch(&cell);
    type_in("viola");
    draw();
    let same = known(&[cell_at(row_of(0)).expect("a row")], &cell);
    let icon = find::<views::Tile>(&cell).iter().all(|t| t.isHidden());
    check!("and is not kept behind an icon", same && icon && picture(&cell).is_none() && image.load().is_none());

    // What is done with a row is for the clip that is there now.
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    let reach = |a: &str, b: &str| {
        if app().with_panel(|_| ()).is_none() {
            app().open_panel(false);
        }
        type_in(a);
        draw();
        type_in(b);
        found(b)
    };
    let says = |nth: usize, clip: &(i64, String)| cell_at(row_of(nth)).is_some_and(|c| texts(&c)[0] == clip.1);
    let now = reach("verde", "giallo 1");
    let there = says(0, &now[0]);
    press(mtm, 36, "\r", none);
    check!("return uses the first one", there && pasted().as_ref() == Some(&now[0].1));
    used(now[0].0);
    let now = reach("verde", "viola 5");
    let there = says(2, &now[2]);
    app().with_panel(|p| p.click(row_of(2), none));
    spin(mtm, 0.1);
    check!("a click uses the one under the mouse", there && pasted().as_ref() == Some(&now[2].1));
    used(now[2].0);
    let now = reach("viola", "giallo 2");
    let there = says(1, &now[1]);
    press(mtm, 19, "2", command);
    check!("a number uses its own", there && pasted().as_ref() == Some(&now[1].1));
    used(now[1].0);
    let now = reach("giallo", "verde");
    let there = says(3, &now[3]);
    let hand = pull_row(mtm, row_of(3), 12.0);
    let given = hand.map(|h| h.gives()).unwrap_or_default();
    check!("a drag gives it", there && given.iter().flatten().any(|(_, data)| data == now[3].1.as_bytes()));
    let now = reach("viola", "verde pari");
    let there = says(1, &now[1]);
    let menu = app().with_panel(|p| p.clip_menu(row_of(1))).expect("the panel is open");
    let copies = items(&menu).iter().position(|i| i.0 == tr().copy || i.0 == tr().paste).expect("the item");
    menu.performActionForItemAtIndex(copies as isize);
    spin(mtm, 0.1);
    check!("so does the menu", there && pasted().as_ref() == Some(&now[1].1));
    used(now[1].0);
    let actions = |c: &ClipCell| c.accessibilityCustomActions().map_or(0, |a| a.len());
    let now = reach("viola", "verde");
    draw();
    let spoken = cell_at(row_of(2)).and_then(|c| c.accessibilityLabel()).map(|l| l.to_string()).unwrap_or_default();
    check!("and voiceover reads it", spoken.contains(&now[2].1));

    // The preview: never of a clip that is not selected.
    let side = || app().with_panel(|p| p.preview()).flatten();
    reach("viola", "verde");
    see_preview(mtm);
    let now = reach("verde", "giallo");
    let follows = wait(mtm, &|| side().is_some_and(|p| p.clip() == Some(now[0].0)));
    check!("the preview follows another clip in the same row", follows);
    // Asked of a timer, which comes after what is due at once and before what waits for a
    // rest, however slow the computer is.
    let closed_at_once = || {
        let closed = Rc::new(Cell::new(None));
        let answer = closed.clone();
        let look = RcBlock::new(move |_: NonNull<NSTimer>| {
            answer.set(Some(app().with_panel(|p| p.preview()).flatten().is_none()));
        });
        // SAFETY: the block runs on this thread, the only one of this run loop.
        let _timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.06, false, &look) };
        wait(mtm, &|| closed.get().is_some()) && closed.get() == Some(true)
    };
    let gone = ["zz", "zzz", "zzzz", "zzzzz", "zzzzzz"].map(|q| {
        type_in(q);
        closed_at_once()
    });
    check!("with nothing found it goes at once, and does not come back", gone == [true; 5]);
    reach("viola", "verde");
    see_preview(mtm);
    type_in("");
    check!("so it does when the search is cleared", closed_at_once());

    // In two pieces, so that nobody takes this file for one with a key in it.
    let key = format!("{}{}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P67d1c");
    let secret = text("Terminal", &key);
    let seen = || {
        let page = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView());
        page.is_some_and(|p| find::<NSTextView>(&p).iter().any(|t| t.string().to_string() == key))
    };
    let reveal = || {
        see_preview(mtm);
        let page = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("a preview");
        let show = find::<NSButton>(&page).into_iter().find(|b| b.title().to_string() == tr().show).expect("show");
        // SAFETY: nothing is passed on.
        unsafe { show.performClick(None) };
        seen() && app().with_panel(|p| p.reveals(secret)) == Some(true)
    };
    let revealed = || app().with_panel(|p| p.reveals(secret)) == Some(true);
    type_in("app:terminal");
    let shown = reveal();
    type_in("app:terminal ");
    spin(mtm, 0.2);
    check!(
        "what was revealed stays so while it is the first one",
        shown && chosen() == [secret] && revealed() && seen()
    );
    type_in("riga");
    // Also on the screen, where the next preview only comes once the typing stops.
    check!("another clip in its row hides it at once", !revealed() && !seen());
    // Further down, in a row that goes.
    let above = text("Termius", "sopra");
    type_in("app:term");
    app().with_panel(|p| p.step(1));
    let shown = reveal();
    type_in("app:termina");
    let at_once = seen();
    spin(mtm, 0.2);
    check!(
        "it stays so also when it becomes the first one",
        shown && at_once && chosen() == [secret] && revealed() && seen()
    );
    let gone = ["zz", "zzz", "zzzz", "zzzzz"].map(|q| {
        type_in(q);
        let at_once = !seen();
        spin(mtm, 0.03);
        at_once && !seen()
    });
    check!("and one that finds nothing takes it away at once", gone == [true; 4]);
    type_in("app:termina");
    let shown = reveal();
    type_in("zz");
    let hidden = !revealed() && !seen();
    type_in("app:termina");
    check!("it can be revealed again", shown);
    check!("with nothing selected it is hidden at once", hidden);
    check!("the next letter selects it", chosen() == [secret]);
    check!("and does not reveal it", !revealed() && !seen());
    spin(mtm, 0.2);
    check!("nor does its preview", !revealed() && !seen());
    let shown = reveal();
    app().delete(&[secret]);
    check!("deleted with nothing after it, it is off the screen at once", shown && !revealed() && !seen());
    app().delete(&[above]);

    // A title that was away for a name is written again.
    reach("viola", "verde");
    press(mtm, 15, "r", command);
    let naming = name_field().is_some();
    type_in("verde");
    check!("typing ends the writing of a name", naming && name_field().is_none() && right("verde", false));
    draw();
    cell_at(row_of(1)).expect("a row").make_room();
    type_in("verde ");
    check!("a title that is away comes back with the next letter", right("verde ", false));

    // Rows on their way somewhere, or a list that is not at its top, begin again.
    let real = reduce_motion(false);
    let begin = |wait: f64| {
        type_in("");
        draw();
        app().with_panel(|p| p.select_first());
        MOTION.set(true);
        let one = text("Notes", "riga 59 dispari viola");
        let moved = find::<ClipRow>(&list()).iter().any(|r| glide(r).is_some());
        let since = Instant::now();
        app().delete(&[one]);
        MOTION.set(false);
        spin(mtm, wait);
        let before = on_show();
        type_in("viola");
        // For as long as the app takes them to be moving.
        let in_time = since.elapsed().as_secs_f64() < 2.0 * views::MOVE;
        let good = right("viola", false);
        let new = on_show().iter().all(|c| !known(&before, c));
        draw();
        in_time.then(|| moved && good && new && wait_still(mtm) && right("viola", true))
    };
    // On a slow computer they may have arrived before the letter: then it says nothing.
    let rest = |wait: f64| (0..5).find_map(|_| begin(wait)) == Some(true);
    check!("rows that were moving are the right ones, and still", [0.0, 0.03, 0.08].map(rest) == [true; 3]);
    answer_setting(sel!(accessibilityDisplayShouldReduceMotion), real);
    // Nothing moves from here on, and nobody thinks so.
    spin(mtm, 0.4);
    let scrolled = ["viola", "", "zz"].map(|q| {
        type_in("");
        app().with_panel(|p| p.select_first());
        (0..4).for_each(|_| _ = app().with_panel(|p| p.step(9)));
        draw();
        let before = on_show();
        let far = list().visibleRect().origin.y > 100.0;
        type_in(q);
        let good = right(q, false);
        draw();
        let new = on_show().iter().all(|c| !known(&before, c));
        far && good && new && right(q, true) && list().visibleRect().origin.y == 0.0
    });
    check!("from further down, the list goes back to its top", scrolled == [true; 3]);

    // One that cannot be read any more leaves nothing of the clip that was in its row.
    type_in("figura");
    draw();
    let now = found("viola");
    let (old, row) = (cell_at(row_of(1)).expect("a row"), row_of(1));
    let image = watch(&old);
    meddle(dir, &format!("UPDATE clips SET copies = 'x' WHERE id = {}", now[1].0));
    let was = actions(&old) > 0;
    type_in("viola");
    let empty = texts(&old).iter().all(String::is_empty) && marks(&old).is_empty();
    check!("a clip that cannot be read leaves its row empty", was && empty && cell_at(row).is_none());
    check!("also for voiceover", actions(&old) == 0 && old.accessibilityLabel().is_none());
    draw();
    check!("and the picture that was there is not kept", picture(&old).is_none() && image.load().is_none());
    let others = [0, 2].map(|n| cell_at(row_of(n)).and_then(|c| texts(&c).first().cloned()) == Some(now[n].1.clone()));
    check!("while the others are there", others == [true; 2]);
    meddle(dir, "UPDATE clips SET copies = 1 WHERE copies = 'x'");
    app().close_panel();
    app().open_history_again();

    // The same clip in the same row, as the time goes on.
    let clip = app().store().clip(now[0].0).expect("a clip").expect("the same");
    let cell = ClipCell::new(mtm, views::Sizes::chosen());
    let goes_on = [0, 59_999, 60_000, 3_600_000, 200_000_000].map(|later| {
        let now = clip.last_at + later;
        cell.show(300.0, clip.clone(), None, &[], now);
        texts(&cell)[1] == views::clip_subtitle(&clip, now)
    });
    check!("a clip that stays says how long ago it was", goes_on == [true; 5]);
    // A clip of the day before, around midnight and in the same minute since it was copied.
    let midnight = system::day_start(clip.last_at, 0);
    let clip = Clip { last_at: midnight - 36 * 3_600_000 + 30_000, ..clip };
    let [before, after] = [midnight - 1, midnight].map(|now| {
        cell.show(300.0, clip.clone(), None, &[], now);
        (texts(&cell)[1].clone(), views::clip_subtitle(&clip, now))
    });
    check!("and its day from midnight on", before.0 == before.1 && after.0 == after.1 && before != after);
    delete_all();
    app().apply(Settings::default());
    check!("the history is a good one for the steps that follow", !app().store().is_damaged());
}

pub(super) fn known(before: &[Retained<ClipCell>], cell: &Retained<ClipCell>) -> bool {
    before.iter().any(|c| Retained::as_ptr(c) == Retained::as_ptr(cell))
}

/// The rows get where they were going.
fn wait_still(mtm: MainThreadMarker) -> bool {
    wait(mtm, &|| find::<ClipRow>(&list()).iter().all(|r| glide(r).is_none()))
}

/// What moves in the list, and what does not. For the keys and the mouse, all of it is
/// already where it goes.
pub(super) fn gliding(mtm: MainThreadMarker, board: &NSPasteboard) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let nudge = command | NSEventModifierFlags::Option;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let real = reduce_motion(false);
    MOTION.set(true);

    // The clips as the history has them, from the top, and the table that shows them.
    let is_clip = |row: isize| app().with_panel(|p| p.is_clip(row)) == Some(true);
    let row_views = || find::<ClipRow>(&list());
    let scroll = || find::<NSScrollView>(&app().with_panel(|p| p.windows().0.contentView()).flatten().expect("page"));
    let top = || scroll()[0].contentView().bounds().origin.y;
    let scroll_to = |y: f64| {
        let clip = scroll()[0].contentView();
        // Never past the end, where nobody can scroll.
        let most = list().frame().size.height - clip.bounds().size.height;
        clip.scrollToPoint(NSPoint::new(0.0, y.min(most)));
        scroll()[0].reflectScrolledClipView(&clip);
    };
    let moving = || row_views().iter().filter_map(|r| glide(r)).collect::<Vec<_>>();
    let drawn = |row: &ClipRow| row.convertRect_toView(row.bounds(), Some(&list()));
    // macOS may also move the views themselves, a little at a time.
    let on_its_way = |r: &Retained<ClipRow>| {
        let row = list().rowForView(r);
        glide(r).is_some() || row >= 0 && (drawn(r).origin.y - list().rectOfRow(row).origin.y).abs() > 0.01
    };
    let glides = || row_views().iter().any(on_its_way);
    // Whether every row on show is the right one and where it should be, whatever is still
    // moving: for the mouse, for the keys and for what is drawn at the end.
    let right = |titles_now: &[String], settled: bool| {
        let (t, mut nth, mut wrong) = (list(), 0, Vec::new());
        for row in 0..t.numberOfRows() {
            let place = t.rectOfRow(row);
            let high = if is_clip(row) {
                38.0
            } else if row == 0 {
                22.0
            } else {
                28.0
            };
            if (place.size.height - high).abs() > 0.01 || t.rowAtPoint(place.mid()) != row {
                wrong.push(format!("row {row} is at {place:?}"));
            }
            nth += usize::from(is_clip(row));
            let Some(view) = t.rowViewAtRow_makeIfNecessary(row, false) else { continue };
            let drawn = view.convertRect_toView(view.bounds(), Some(&t));
            if settled && ((drawn.origin.y - place.origin.y).abs() > 0.01 || (drawn.size.height - high).abs() > 0.01) {
                wrong.push(format!("row {row} is drawn at {drawn:?}, not {place:?}"));
            }
            let selected = |row: isize| row >= 0 && t.isRowSelected(row);
            let knows = [view.isPreviousRowSelected(), view.isSelected(), view.isNextRowSelected()];
            let is = [selected(row - 1), selected(row), selected(row + 1)];
            if knows != is {
                wrong.push(format!("around row {row} the selected ones are {is:?}, and it knows {knows:?}"));
            }
            if !is_clip(row) {
                continue;
            }
            let says: Vec<String> = find::<NSTextField>(&view).iter().map(|f| f.stringValue().to_string()).collect();
            let key = match nth {
                1 if t.selectedRow() < 0 => "↩".into(),
                1..=9 => format!("⌘{nth}"),
                _ => String::new(),
            };
            if titles_now.get(nth - 1) != says.first() || says.last() != Some(&key) {
                wrong.push(format!("row {row} says {says:?}, not {:?} and {key}", titles_now.get(nth - 1)));
            }
        }
        if nth != titles_now.len() {
            wrong.push(format!("{nth} clips, not {}", titles_now.len()));
        }
        wrong.iter().for_each(|w| println!("     {w}"));
        wrong.is_empty()
    };
    let all_right = || right(&titles(""), false);
    // At the end nothing else is left over the list.
    let ends = || {
        let shown = |r: &Retained<ClipRow>| list().rowForView(r) >= 0 && r.alphaValue() == 1.0 && !r.isHidden();
        wait(mtm, &|| !glides() && row_views().iter().all(shown)) && right(&titles(""), true)
    };
    let selected = || {
        let id = app().with_panel(|p| p.selected()).flatten();
        id.map(|id| views::clip_title(&app().store().clip(id).expect("clip").expect("exists")))
    };
    let is_selected = |title: &str| selected().as_deref() == Some(title);
    let down = || press(mtm, 125, "\u{F701}", none);
    // Without giving the app time to do anything in between.
    let now = |code: u16, chars: &str, flags, repeated| {
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let s = NSString::from_str(chars);
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, NSPoint::ZERO, flags, 0.0, window.windowNumber(), None, &s, &s, repeated, code,
        );
        autoreleasepool(|_| window.sendEvent(&event.expect("an event")));
    };
    let delete = || now(51, "\u{7f}", command, false);
    let undo = |repeated| now(6, "z", command, repeated);
    let pin = || now(35, "p", command, false);
    let start = |clips: usize| {
        app().close_panel();
        app().finish_deleting();
        let all: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
        app().delete(&all);
        (1..=clips).rev().for_each(|i| text(&format!("nota {i}")));
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });

    // Deleting. The second one comes while the rows still move.
    start(8);
    down();
    delete();
    let ways = moving();
    check!("the clips below a deleted one move up", glides() && all_right() && is_selected("nota 2"));
    check!("in 0.16 seconds, fast at first", ways.iter().all(|w| *w == (0.16, [0.215, 0.61, 0.355, 1.0])));
    delete();
    check!("a second key in the meantime deletes the next one", {
        all_right() && is_selected("nota 3") && titles("").len() == 6
    });
    spin(mtm, 0.05);
    delete();
    now(125, "\u{F701}", none, false);
    check!("and a third, and an arrow", all_right() && is_selected("nota 5") && titles("").len() == 5);
    check!("in the end all is in its place", ends() && is_selected("nota 5"));
    undo(false);
    check!(
        "command-Z brings the last one back, and makes room for it",
        glides() && all_right() && is_selected("nota 3")
    );
    undo(false);
    undo(false);
    check!("the others too, while it does", all_right() && is_selected("nota 1") && titles("").len() == 8);
    check!("and they stay", ends() && is_selected("nota 1"));
    delete();
    undo(false);
    check!("undone at once, it is as before", all_right() && is_selected("nota 1") && ends());
    delete();
    undo(true);
    check!("a key that repeats moves nothing slowly", all_right() && is_selected("nota 1") && ends());
    delete();
    ends();
    undo(true);
    check!("not even for a moment", !glides() && all_right());

    delete();
    app().with_panel(|p| p.click(3, none));
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    check!("a click in the middle uses the clip that will be there", {
        wait(mtm, &|| app().with_panel(|_| ()).is_none()) && pasted().as_deref() == Some("nota 4")
    });
    start(8);
    down();

    // Several, one under the other and apart.
    [1, 2, 5].iter().for_each(|r| _ = app().with_panel(|p| p.click(*r, command)));
    delete();
    check!("several clips go together", glides() && all_right() && titles("").len() == 5 && selected().is_none());
    undo(false);
    check!("and come back together, still chosen", {
        titles("").len() == 8 && app().with_panel(|p| p.chosen().len()) == Some(3)
    });
    press(mtm, 53, "\u{1b}", none);
    check!("in their places", ends());

    // What is done to the list as a whole does not wait either.
    down();
    delete();
    app().with_panel(|p| p.type_text("nota 5"));
    check!(
        "a search in the middle shows its results",
        !glides() && right(&titles("nota 5"), true) && is_selected("nota 5")
    );
    app().with_panel(|p| p.type_text(""));
    check!("and the whole list comes back at once", !glides() && ends());
    down();
    delete();
    app().close_panel();
    spin(mtm, 0.3);
    check!("closing in the middle is as good as at the end", titles("").len() == 6);

    // Pinning, with a title that comes and goes. In a list that scrolls already: with scroll
    // bars that always show, one that comes makes it narrower, and the rows are there at once.
    start(20);
    (0..4).for_each(|_| down());
    spin(mtm, 0.3);
    pin();
    check!(
        "a pinned clip moves to its place",
        glides() && all_right() && is_selected("nota 4") && titles("")[0] == "nota 4"
    );
    pin();
    check!(
        "and turns back if it is unpinned on the way",
        all_right() && is_selected("nota 4") && titles("")[3] == "nota 4"
    );
    pin();
    check!("the first title takes less room than the others, also when it changes", ends());
    let says = || {
        let window = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView());
        window.map_or(Vec::new(), |v| find::<NSButton>(&v)).iter().map(|b| b.title().to_string()).collect::<Vec<_>>()
    };
    check!("the preview says how to unpin it", wait(mtm, &|| says().contains(&tr().unpin.to_string())));
    down();
    pin();
    press(mtm, 126, "\u{F700}", none);
    ends();

    // Changing their order.
    now(125, "\u{F701}", nudge, false);
    check!(
        "two pinned clips that change places cross",
        row_views().iter().filter(|r| on_its_way(r)).count() == 2 && all_right() && is_selected("nota 4")
    );
    now(126, "\u{F700}", nudge, false);
    check!("also halfway back", all_right() && titles("")[0] == "nota 4" && ends());
    now(125, "\u{F701}", nudge, true);
    check!("with a key that repeats they are there at once", !glides() && all_right() && titles("")[1] == "nota 4");
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    by_hand(|| {
        let hand = pull_row(mtm, 1, 12.0).expect("a drag");
        hand.over(down_row(2, 0.8));
        check!("and so they are when the mouse has carried one", hand.release() && !glides() && all_right());
    });
    let after: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    check!("in the other order", after[..2] == [ids[1], ids[0]]);

    // Far away.
    start(30);
    (0..25).for_each(|_| now(125, "\u{F701}", none, false));
    pin();
    check!(
        "a clip that goes out of sight does not fly there",
        !glides() && all_right() && is_selected("nota 25") && top() == 0.0
    );
    pin();
    check!("nor does it come back flying", !glides() && all_right() && is_selected("nota 25") && top() > 0.0);
    delete();
    app().with_panel(|p| p.select_first());
    undo(false);
    check!(
        "one that was deleted out there is only shown",
        !glides() && all_right() && is_selected("nota 25") && top() > 0.0
    );
    now(125, "\u{F701}", command, false);
    let bottom = top();
    delete();
    check!("at the end the list scrolls instead, at once", {
        !glides() && all_right() && is_selected("nota 29") && top() < bottom && {
            let there = top();
            spin(mtm, 0.2);
            top() == there
        }
    });

    // A clip that arrives.
    start(30);
    text("arriva");
    check!("with the list at the top, a new clip comes in from there", glides() && top() == 0.0 && all_right());
    check!("and nothing is selected", ends() && selected().is_none());
    let place = |title: &str| {
        let row =
            (0..list().numberOfRows()).filter(|r| is_clip(*r)).nth(titles("").iter().position(|t| t == title)?)?;
        Some(list().rectOfRow(row).origin.y - top())
    };
    scroll_to(200.0);
    let before = ["nota 7", "nota 10", "nota 13"].map(place);
    text("arriva ancora");
    check!(
        "further down, nothing moves",
        !glides() && ["nota 7", "nota 10", "nota 13"].map(place) == before && all_right()
    );
    check!("the new one is above", top() == 238.0 && titles("")[0] == "arriva ancora");
    text("nota 25");
    check!("copied again, one from below goes there too", {
        ["nota 7", "nota 10", "nota 13"].map(place) == before && titles("")[0] == "nota 25" && all_right()
    });
    text("nota 2");
    check!("and one from above moves nothing", ["nota 7", "nota 10", "nota 13"].map(place) == before && all_right());
    app().with_panel(|p| p.select_first());
    scroll_to(0.0);
    app().with_panel(|p| p.point_at_row(4));
    let (aimed, before) = (selected().expect("a clip"), top());
    let was = place(&aimed);
    text("sotto il mouse");
    check!("the clip under the mouse stays under it", {
        !glides() && place(&aimed) == was && is_selected(&aimed) && top() == before + 38.0 && all_right()
    });
    scroll_to(400.0);
    let there = top();
    text("lontano");
    check!("the list never goes back to a selected clip out of sight", top() == there + 38.0 && is_selected(&aimed));
    app().with_panel(|p| p.select_first());
    let count = |from: f64| (0..30).take_while(|r| list().rectOfRow(*r).max().y <= from).count();
    let last = count(scroll()[0].contentView().bounds().size.height);
    (2..last).for_each(|_| now(125, "\u{F701}", none, false));
    let (edge, was) = (selected().expect("a clip"), top());
    let where_it_was = place(&edge);
    text("in cima");
    check!("the last clip on show is not pushed out while it is selected", {
        was == 0.0 && place(&edge) == where_it_was && top() == 38.0 && is_selected(&edge)
    });
    app().with_panel(|p| p.select_first());
    text("nota 20");
    check!("one from out of sight comes like a new one", glides() && all_right() && top() == 0.0);
    check!("with its row up to date", ends());

    // A pinned clip on show stays at the top whatever arrives, and the pointer is on one that
    // is cut by the bottom of the list.
    start(30);
    down();
    pin();
    ends();
    let high = scroll()[0].contentView().bounds().size.height;
    let cut = (0..30).find(|r| list().rectOfRow(*r).max().y > high + 0.5).expect("a row that is cut");
    app().with_panel(|p| p.point_at_row(cut));
    let aimed = selected().expect("a clip");
    let was = place(&aimed);
    text("in mezzo");
    let under = list().rowAtPoint(NSPoint::new(60.0, was.unwrap_or_default() + 4.0 + top()));
    check!("a clip under the mouse that is only partly on show stays there", {
        was.is_some_and(|y| y < high) && place(&aimed) == was && list().selectedRow() == under && all_right()
    });

    // Something arrives while the last clip on show gets a name.
    start(30);
    let last = (0..30).take_while(|r| list().rectOfRow(*r).max().y <= high + 0.5).count() as isize - 1;
    (0..last).for_each(|_| now(125, "\u{F701}", none, false));
    let named = app().with_panel(|p| p.selected()).flatten().expect("a clip");
    let in_sight = || {
        let place = list().rectOfRow(list().selectedRow());
        place.origin.y >= top() - 0.5 && place.max().y <= top() + high + 0.5
    };
    now(15, "r", command, false);
    text("intanto");
    text("e ancora");
    write("Mio");
    press(mtm, 36, "\r", none);
    check!("a clip that has just got a name is on show", {
        app().with_panel(|p| p.selected()).flatten() == Some(named) && in_sight() && is_selected("Mio")
    });

    // Chosen with a click, one alone or with one that is pinned already.
    start(30);
    (0..25).for_each(|_| now(125, "\u{F701}", none, false));
    let row = list().selectedRow();
    press(mtm, 53, "\u{1b}", none);
    app().open_panel(false);
    scroll_to(list().rectOfRow(row).origin.y - 200.0);
    app().with_panel(|p| p.click(row, command));
    pin();
    check!("one clip chosen with a click does not fly out of sight", {
        !glides() && titles("")[0] == "nota 25" && in_sight() && app().with_panel(|p| p.chosen().len()) == Some(1)
    });
    let badges = || {
        let texts: Vec<_> = find::<NSTextField>(&list()).iter().map(|f| f.stringValue().to_string()).collect();
        texts.iter().filter(|t| *t == "1").count()
    };
    check!("and keeps its number", wait(mtm, &|| badges() == 1));
    press(mtm, 53, "\u{1b}", none);
    app().with_panel(|p| p.click(1, command));
    scroll_to(list().rectOfRow(row).origin.y - 200.0);
    app().with_panel(|p| p.click(row, command));
    pin();
    check!("nor does one of two, when the other is pinned already", !glides() && titles("")[1] == "nota 23");

    // With Increase Contrast, a block that loses the clip in the middle and gets it back.
    let less = increase_contrast(true);
    start(8);
    [2, 3, 4].iter().for_each(|r| _ = app().with_panel(|p| p.click(*r, command)));
    let middle = app().with_panel(|p| p.chosen()[1]).expect("three clips");
    // The rows that have an edge, and how far it goes on above and below them.
    let edges = || {
        let edge = |row: isize| {
            let cell = list().viewAtColumn_row_makeIfNecessary(0, row, false)?;
            let (all, edge) = (cell.bounds(), cell.subviews().firstObject()?);
            let beyond = (edge.frame().max().y - all.max().y, all.origin.y - edge.frame().origin.y);
            (is_clip(row) && !edge.isHidden()).then_some((row, beyond))
        };
        (0..list().numberOfRows()).filter_map(edge).collect::<Vec<_>>()
    };
    let block = [(2, (0.0, 14.0)), (3, (14.0, 14.0)), (4, (14.0, 0.0))];
    check!("three chosen clips have one edge", wait(mtm, &|| edges() == block));
    // The rows show in which order they were chosen, so `all_right` is not for them.
    let moves_to = |wanted: &[(isize, (f64, f64))]| {
        app().toggle_pin(&[middle]);
        // With scroll bars that always show, they may be there at once.
        wait(mtm, &|| !glides() && edges() == wanted)
    };
    let apart = [(1, (0.0, 0.0)), (4, (0.0, 14.0)), (5, (14.0, 0.0))];
    check!("without the one in the middle the edge closes around the others", moves_to(&apart));
    check!("and it opens again when that one comes back", moves_to(&block));
    app().close_panel();
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), less);

    // Few clips: the list has nowhere to scroll.
    start(3);
    app().with_panel(|p| p.point_at_row(2));
    text("quarto");
    check!(
        "with few clips all of them move, also under the mouse",
        glides() && all_right() && is_selected("nota 2") && ends()
    );
    text("nota 3");
    check!(
        "a clip that is copied again goes to the top",
        glides() && all_right() && titles("")[0] == "nota 3" && ends()
    );

    // The first preview.
    let window = || app().with_panel(|p| p.windows().1).flatten();
    let opacity = || window().map(|w| w.alphaValue());
    let until_there = || {
        (0..200).any(|_| {
            window().is_some() || {
                spin(mtm, 0.005);
                false
            }
        })
    };
    app().with_panel(|p| p.select_first());
    press(mtm, 53, "\u{1b}", none);
    start(3);
    now(125, "\u{F701}", none, false);
    until_there();
    let first = opacity();
    check!("the first preview fades in", first.is_some_and(|o| o < 1.0) && wait(mtm, &|| opacity() == Some(1.0)));
    now(125, "\u{F701}", none, false);
    let changed = wait(mtm, &|| {
        app().with_panel(|p| p.preview()).flatten().and_then(|p| p.clip())
            == app().with_panel(|p| p.selected()).flatten()
    });
    check!("the next ones are there at once", changed && opacity() == Some(1.0));
    app().close_panel();
    // Whatever these calls leave to be freed later has to go too, before looking.
    let (halfway, left) = autoreleasepool(|_| {
        app().open_panel(false);
        now(125, "\u{F701}", none, false);
        until_there();
        let w = window().expect("the preview");
        let halfway = w.alphaValue() < 1.0;
        app().close_panel();
        (halfway, Weak::from_retained(&w))
    });
    check!("closing in the middle of the fade leaves nothing", {
        halfway && wait(mtm, &|| autoreleasepool(|_| left.load().is_none()))
    });

    // Reduce Motion.
    reduce_motion(true);
    start(5);
    now(125, "\u{F701}", none, false);
    until_there();
    check!("with Reduce Motion the preview is there at once", opacity() == Some(1.0));
    delete();
    let still = !glides() && all_right();
    undo(false);
    let still = still && !glides() && all_right();
    pin();
    let still = still && !glides() && all_right();
    text("sesto");
    check!("and so are the rows", still && !glides() && all_right() && ends());
    // Clearing the history would leave the pinned ones to the next tests.
    start(0);
    app().close_panel();
    answer_setting(sel!(accessibilityDisplayShouldReduceMotion), real);
    MOTION.set(false);
    app().apply(Settings::default());
}
