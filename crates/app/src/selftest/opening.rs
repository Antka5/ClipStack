//! What a panel keeps from the one before, and what it leaves to a thread.

use super::helpers::{
    Item, answer_setting, clips, copy, delete_all, drawing, edge, filters, find, increase_contrast, list, marks,
    name_field, painted, press, says, spin, wait, write,
};
use super::{FAILED, HOLD_THUMBS, NO_THUMBS, THUMBS};
use crate::app::app;
use crate::panel::Panel;
use crate::strings::{self, Language};
use crate::thumbs::{MOST, Thumbs};
use crate::views::{ClipCell, Flipped, Front, Sizes, Tile, from_pixels};
use crate::{icons, system, views};
use copylatch_core::{Arrangement, Clip, Look, PanelPosition, Query, Settings, uti};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAppearance, NSApplication, NSBackgroundStyle, NSBezierPath, NSBitmapImageFileType, NSColor,
    NSEventModifierFlags, NSImage, NSImageView, NSPasteboard, NSSystemColorsDidChangeNotification, NSTextField, NSView,
    NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_foundation::{NSNotificationCenter, NSPoint, NSRange, NSRect, NSSize, NSString};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

pub(super) fn opening(mtm: MainThreadMarker, board: &NSPasteboard) {
    delete_all();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    widths();
    small_pictures(mtm, board);
    app_icons(mtm, board);
    parts_of_a_row(mtm, board);
    app().close_panel();
    app().apply(Settings::default());
}

/// The narrowest panel and its filters are measured once for the same texts.
fn widths() {
    let before = strings::language();
    let look = |(l, paste_directly): (Language, bool)| {
        app().set_language(Some(l));
        app().apply(Settings { paste_directly, ..app().settings() });
        app().open_panel(false);
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let filters = filters(&window.contentView().expect("contents"));
        let widths: Vec<f64> = filters.iter().map(|f| f.frame().size.width).collect();
        app().close_panel();
        (window.minSize().width, widths)
    };
    let mut all: Vec<_> = Language::ALL.into_iter().flat_map(|l| [(l, false), (l, true)]).collect();
    // There and back, and each one twice: the second time there is nothing to measure.
    all.extend(all.clone().into_iter().rev());
    let kept: Vec<_> = all.iter().flat_map(|one| [look(*one), look(*one)]).collect();
    let fresh = all.iter().flat_map(|one| {
        Panel::forget_measures();
        let widths = look(*one);
        [widths.clone(), widths]
    });
    let fresh: Vec<_> = fresh.collect();
    let least: Vec<f64> = fresh.iter().map(|w| w.0).collect();
    check!("the panel is as narrow in every language as if it was measured each time", {
        kept == fresh && least.iter().any(|w| *w != least[0]) && least.iter().all(|w| *w <= crate::panel::WIDTH)
    });
    app().set_language(Some(before));
}

/// A square of one color.
fn square(color: &NSColor) -> Vec<u8> {
    drawing(300, 300, NSBitmapImageFileType::PNG, || {
        color.set();
        NSBezierPath::fillRect(NSRect::new(NSPoint::ZERO, NSSize::new(300.0, 300.0)));
    })
}

/// The first pixel of what a row has before its text, when it is a picture.
fn first_pixel(cell: &ClipCell) -> Option<[u8; 3]> {
    let tile = find::<Tile>(cell).into_iter().find(|t| !t.isHidden())?;
    tile.displayIfNeeded();
    // SAFETY: a property of CALayer, whose contents are an image of AppKit.
    let image: Option<Retained<NSImage>> = unsafe { msg_send![&*tile.layer()?, contents] };
    let (pixels, side) = views::pixels_of(&*image?)?;
    let middle = (side * 2.0) as usize * (side as usize) * 4 + side as usize * 4;
    pixels.get(middle..middle + 3).map(|p| [p[0], p[1], p[2]])
}

fn small_pictures(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().close_panel();
    THUMBS.lock().expect("the list").replace(Vec::new());
    let (red, blue) = (square(&NSColor::redColor()), square(&NSColor::blueColor()));
    copy(mtm, board, "Safari", &[&[(uti::PNG, &red)]]);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &blue)]]);
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    let (blue, red) = (ids[0], ids[1]);
    // What a hidden clip has must not go around. This one is a card.
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"4111 1111 1111 1111")]]);
    let colors = || {
        app().open_panel(false);
        list().layoutSubtreeIfNeeded();
        // From the newest: the card, the blue one and the red one.
        let mut cells = clips(&list());
        cells.sort_by_key(|c| list().rowForView(c));
        let colors = (cells.get(2).and_then(|c| first_pixel(c)), cells.get(1).and_then(|c| first_pixel(c)));
        app().close_panel();
        colors
    };
    let given = || THUMBS.lock().expect("the list").clone().unwrap_or_default();
    let main = |c: Option<[u8; 3]>| c.map(|c| (0..3).max_by_key(|i| c[*i]).expect("three"));
    let with = colors();
    check!("each picture is in its row", (main(with.0), main(with.1)) == (Some(0), Some(2)));
    check!("the thread had the pictures, and nothing else", given() == [vec![blue, red]]);
    NO_THUMBS.store(true, Relaxed);
    let without = colors();
    NO_THUMBS.store(false, Relaxed);
    check!("without the thread the rows make the same ones", without == with && given().len() == 1);

    // Closed and opened again while the thread is still at work.
    let png = |id| app().store().thumbnail(id).expect("read").expect("a small picture");
    let start = || Thumbs::start(vec![(red, png(red)), (blue, png(blue))], 28.0);
    HOLD_THUMBS.store(true, Relaxed);
    drop(start());
    wait(mtm, &|| given().len() == 2);
    let mut others = [start(), start(), start()];
    HOLD_THUMBS.store(false, Relaxed);
    // It waits for a thread, if there is one.
    let none = others.each_mut().map(|t| t.take(red).is_none()) == [true; 3];
    check!("there is one thread, however many times the panel opens", none && given().len() == 2);
    let again = wait(mtm, &|| {
        let mut thumbs = start();
        // By clip, in any order, and once.
        let (b, r) = (thumbs.take(blue), thumbs.take(red));
        b.zip(r).is_some_and(|(b, r)| b[..3] == [0, 0, 255] || b[2] > b[0] && r[0] > r[2]) && thumbs.take(red).is_none()
    });
    check!("and when it ends another one can start", again && colors() == with);

    // More than a panel ever shows, with a saved height that cannot be true.
    for i in 0..30u8 {
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(f64::from(i) / 30.0, 0.5, 0.0, 1.0);
        copy(mtm, board, "Safari", &[&[(uti::PNG, &square(&color))]]);
    }
    // How many it made, how many are on show, and how low the panel can be.
    let with = |height: Option<u32>| {
        app().apply(Settings { panel: Arrangement { height, ..Arrangement::default() }, ..app().settings() });
        app().open_panel(false);
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        window.contentView().expect("contents").layoutSubtreeIfNeeded();
        // The first row is a title.
        let on_show = list().rowsInRect(list().visibleRect()).length - 1;
        app().close_panel();
        (given().last().map_or(0, Vec::len), on_show, window.minSize().height)
    };
    let usual = with(None);
    let (low, taller, most) = (with(Some(usual.2 as u32)), with(Some(480)), with(Some(u32::MAX)).0);
    let made = [usual, low, taller].map(|w| (w.0, w.1));
    check!(format!("the thread makes the ones on show, {made:?}, and {most} at most"), {
        made.iter().all(|(made, on_show)| made == on_show) && low.0 < taller.0 && taller.0 < usual.0 && most == MOST - 1
    });
    app().apply(Settings { panel: Arrangement::default(), ..app().settings() });
    THUMBS.lock().expect("the list").take();
    delete_all();
}

/// How many times macOS was asked for the icon of an app.
static ASKED: AtomicU32 = AtomicU32::new(0);

/// Something else that changes how macOS draws an icon, and that no name says.
static STYLE: AtomicBool = AtomicBool::new(false);

/// The color of every icon while `app_icons` runs: it says how the Mac looks.
fn shade(dark: bool, strong: bool) -> [u8; 3] {
    [dark, strong, STYLE.load(Relaxed)].map(|on| if on { 240 } else { 10 })
}

/// The same of Notes, a little less.
fn of_notes(shade: [u8; 3]) -> [u8; 3] {
    shade.map(|c| if c > 128 { c - 40 } else { c + 40 })
}

/// An icon stays only for the look it was drawn for, also in the rows that are there.
fn app_icons(mtm: MainThreadMarker, board: &NSPasteboard) {
    extern "C-unwind" fn icon(_: &AnyObject, asked: Sel, of: &NSString) -> *mut NSImage {
        ASKED.fetch_add(u32::from(asked == sel!(iconForFile:)), Relaxed);
        let dark = NSAppearance::currentDrawingAppearance().name().to_string().contains("Dark");
        let strong = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
        let shade = shade(dark, strong);
        let [r, g, b] = if of.to_string().ends_with("/Notes.app") { of_notes(shade) } else { shade };
        Retained::autorelease_ptr(from_pixels(&[r, g, b, 255].repeat(64 * 64), 32.0).expect("an icon"))
    }
    let answer: extern "C-unwind" fn(&AnyObject, Sel, &NSString) -> *mut NSImage = icon;
    // SAFETY: `Imp` stands for a function of any type, and both methods have this one.
    let answer =
        unsafe { std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, &NSString) -> *mut NSImage, Imp>(answer) };
    let asks = [sel!(iconForFile:), sel!(iconForFileType:)];
    let real = (asks.map(|a| answer_setting(a, answer)), increase_contrast(false));
    app().close_panel();
    icons::forget();
    for i in 0..30 {
        copy(mtm, board, "Safari", &[&[(uti::TEXT, format!("nota {i}").as_bytes())]]);
        if i % 10 == 9 {
            copy(mtm, board, "Notes", &[&[(uti::FILE_URL, format!("file:///tmp/{i}.pdf").as_bytes())]]);
        }
    }
    let ns = NSApplication::sharedApplication(mtm);
    let turn_to = |dark: bool| {
        let name = if dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" };
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(name)).as_deref());
        spin(mtm, 0.1);
    };
    let contrast = |strong: bool| {
        increase_contrast(strong);
        // SAFETY: the constant is AppKit's own, and nothing goes with the notification.
        unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .postNotificationName_object(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, None);
        }
    };
    // Whether every icon in sight is of this color, and there are enough.
    let are = |least: usize, shade: [u8; 3]| {
        list().layoutSubtreeIfNeeded();
        let icons = find::<NSImageView>(&list()).into_iter().filter(|i| !i.isHidden()).filter_map(|i| i.image());
        let colors: Vec<_> = icons
            .map(|i| {
                let (pixels, side) = views::pixels_of(&i).expect("pixels");
                let middle = (side * 2.0) as usize * (side as usize) * 4 + side as usize * 4;
                [0, 1, 2].map(|n| pixels[middle + n].abs_diff(shade[n]) < 4)
            })
            .collect();
        colors.len() >= least && colors.iter().all(|c| *c == [true; 3])
    };
    let all_are = |shade: [u8; 3]| are(6, shade);
    let mut right = Vec::new();
    for dark in [true, false] {
        turn_to(dark);
        ASKED.store(0, Relaxed);
        for _ in 0..2 {
            app().open_panel(false);
            right.push(all_are(shade(dark, false)));
            app().close_panel();
        }
        // The second opening finds it.
        right.push(ASKED.load(Relaxed) == 1);
    }
    check!(format!("the icon of an app is drawn once, as the window looks: {right:?}"), right == [true; 6]);

    app().open_panel(false);
    let mut wrong = Vec::new();
    for (dark, strong) in [(true, false), (true, true), (false, true), (false, false)] {
        for (first, then) in [(0, 33), (33, 0)] {
            // Some rows are out of sight when it changes, and come back after.
            list().scrollRowToVisible(first);
            spin(mtm, 0.05);
            turn_to(!dark);
            list().scrollRowToVisible(then);
            spin(mtm, 0.05);
            contrast(strong);
            let told = all_are(shade(!dark, strong));
            turn_to(dark);
            let there = all_are(shade(dark, strong));
            list().scrollRowToVisible(first);
            spin(mtm, 0.05);
            let back = all_are(shade(dark, strong));
            if !(told && there && back) {
                wrong.push((dark, strong, first, told, there, back));
            }
        }
    }
    check!(format!("the icons on show change with the look, and those that come back too {wrong:?}"), wrong.is_empty());
    // Rows go because of a search, and come back with the same clips when it ends.
    let mut wrong = Vec::new();
    list().scrollRowToVisible(0);
    for words in ["nota 29", "niente di simile", "nota 2"] {
        app().with_panel(|p| p.type_text(words));
        spin(mtm, 0.1);
        STYLE.fetch_xor(true, Relaxed);
        // SAFETY: as above.
        unsafe {
            NSNotificationCenter::defaultCenter()
                .postNotificationName_object(NSSystemColorsDidChangeNotification, None);
        }
        let there = words.starts_with("niente") || are(1, shade(false, false));
        app().with_panel(|p| p.type_text(""));
        spin(mtm, 0.1);
        let back = all_are(shade(false, false));
        if !(there && back) {
            wrong.push((words, there, back));
        }
    }
    check!(format!("also when only the colors of the Mac say it {wrong:?}"), wrong.is_empty());
    app().close_panel();

    // It changes while no panel is there to be told.
    let mut closed = Vec::new();
    for strong in [true, false] {
        increase_contrast(strong);
        app().open_panel(false);
        closed.push(all_are(shade(false, strong)));
        app().close_panel();
    }
    check!(format!("also when it changed with the panel closed {closed:?}"), closed == [true; 2]);

    // While a name is being written, over a title that took two lines.
    let long = "una nota con un titolo tanto lungo che non sta in una riga sola del pannello, e va a capo";
    copy(mtm, board, "Safari", &[&[(uti::TEXT, long.as_bytes())]]);
    app().apply(Settings { look: Look { lines: 3, ..Look::default() }, ..app().settings() });
    app().open_panel(false);
    app().with_panel(|p| p.type_text("nota con"));
    spin(mtm, 0.1);
    app().with_panel(|p| p.select_first());
    let cell = clips(&list()).into_iter().find(|c| says(c, long)).expect("its row");
    let two_lines = find::<NSTextField>(&cell)[0].frame().size.height;
    press(mtm, 15, "r", NSEventModifierFlags::Command);
    write("un nome");
    let field = name_field().expect("a field");
    let editor = || field.currentEditor().expect("someone writes in it");
    editor().setSelectedRange(NSRange::new(3, 4));
    let texts = || -> Vec<_> {
        let parts = find::<NSTextField>(&cell).into_iter().map(|t| (t.stringValue().to_string(), t.frame()));
        parts.collect()
    };
    let there = || {
        let same = name_field().is_some_and(|f| std::ptr::eq(&*f, &*field));
        let actions = cell.accessibilityCustomActions().map_or(0, |a| a.len());
        (same, field.stringValue().to_string(), editor().selectedRange(), actions, texts(), marks(&cell).len())
    };
    let before = there();
    let mut wrong = Vec::new();
    for (dark, strong, arrives) in
        [(true, false, false), (true, true, false), (false, true, true), (false, false, true)]
    {
        if arrives {
            copy(mtm, board, "Notes", &[&[(uti::TEXT, if strong { b"arriva" } else { long.as_bytes() })]]);
        }
        turn_to(dark);
        contrast(strong);
        let now = there();
        if now != before || !are(1, shade(dark, strong)) {
            wrong.push(format!("{:?}, {now:?}", (dark, strong, arrives)));
        }
    }
    check!("a name being written stays as it is, with a new icon beside it", {
        two_lines > before.4[0].1.size.height * 1.5
            && before.0
            && before.4[0].0.is_empty()
            && before.1 == "un nome"
            && before.3 > 0
            && wrong.is_empty()
    });
    wrong.iter().take(1).for_each(|w| println!("     {w}\n     {before:?}"));
    press(mtm, 53, "\u{1b}", NSEventModifierFlags::empty());
    spin(mtm, 0.1);
    let from = find::<NSTextField>(&clips(&list())[0])[1].stringValue().to_string();
    check!(format!("and then the row says who copied it again, with its icon: {from}"), {
        before.4[1].0.starts_with("Safari") && from.starts_with("Notes") && are(1, of_notes(shade(false, false)))
    });
    app().close_panel();

    // An app may be gone, or be there again, by the time its icon is drawn again.
    extern "C-unwind" fn nowhere(_: &AnyObject, _: Sel, _: &NSString) -> *mut AnyObject {
        std::ptr::null_mut()
    }
    let nowhere: extern "C-unwind" fn(&AnyObject, Sel, &NSString) -> *mut AnyObject = nowhere;
    // SAFETY: as above, and no address is an answer that this method gives.
    let nowhere = unsafe {
        std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, &NSString) -> *mut AnyObject, Imp>(nowhere)
    };
    let place = sel!(URLForApplicationWithBundleIdentifier:);
    delete_all();
    let key = format!("{}{} nota", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P67d1c");
    for text in ["nota una", "altro", "nota due", "#3366cc", &key] {
        copy(mtm, board, "Safari", &[&[(uti::TEXT, text.as_bytes())]]);
    }
    let fronts = || -> Vec<_> {
        let front = |c: &Retained<ClipCell>| {
            let icon = find::<NSImageView>(c).iter().any(|i| !i.isHidden());
            let tile = find::<Tile>(c).into_iter().find(|t| !t.isHidden());
            let front = match (icon, tile) {
                (true, None) => "icon",
                (false, Some(tile)) => tile.symbol().unwrap_or("color"),
                _ => "both or none",
            };
            (list().rowForView(c), front)
        };
        let mut all: Vec<_> = clips(&list()).iter().map(front).collect();
        all.sort();
        all.into_iter().map(|(_, front)| front).collect()
    };
    let search = |words: &str| {
        app().with_panel(|p| p.type_text(words));
        spin(mtm, 0.1);
    };
    let there = answer_setting(place, nowhere);
    app().open_panel(false);
    spin(mtm, 0.1);
    let mut wrong = Vec::new();
    let mut see = |when: &str, all: bool, gone: bool, dark: bool| {
        let front = if gone { "app.dashed" } else { "icon" };
        let right = if all { vec!["key", "color", front, front, front] } else { vec![front; 2] };
        let there = fronts();
        if there != right || !gone && !are(1, shade(dark, false)) {
            wrong.push(format!("{when}, gone {gone}: {there:?}"));
        }
    };
    see("opened", true, true, false);
    // The rows stay, or some go because of a search and come back after.
    for searching in [false, true] {
        for (gone, dark) in [(false, true), (true, false)] {
            search(if searching { "nota" } else { "" });
            answer_setting(place, if gone { nowhere } else { there });
            turn_to(dark);
            see("told", !searching, gone, dark);
            search(if searching { "" } else { "nota" });
            see("searched", searching, gone, dark);
            search("");
            see("all of them", true, gone, dark);
        }
    }
    check!(format!("an app that is gone or back changes its icon and nothing else {wrong:?}"), wrong.is_empty());
    app().close_panel();
    answer_setting(place, there);
    asks.into_iter().zip(real.0).for_each(|(a, real)| _ = answer_setting(a, real));
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), real.1);
    icons::forget();
    ns.setAppearance(None);
    spin(mtm, 0.1);
    delete_all();
}

fn says_something(part: &NSView) -> bool {
    part.downcast_ref::<NSTextField>().is_some_and(|t| !t.stringValue().is_empty())
}

/// What can be seen of a view: each part in its order, where it is, and its colors.
fn seen(view: &NSView, all: &mut Vec<String>) {
    for part in view.subviews().iter().filter(|p| !p.isHidden()) {
        part.displayIfNeeded();
        let (class, frame) = (part.class().name().to_string_lossy().to_string(), part.frame());
        let color = (painted(&part), edge(&part, [0; 3]));
        let text = part.downcast_ref::<NSTextField>().map(|t| (t.stringValue(), t.textColor(), t.alignment()));
        let image = part.downcast_ref::<NSImageView>().map(|i| i.image());
        // No words, and no marks of a search.
        let empty = text.as_ref().is_some_and(|t| t.0.is_empty())
            || part.downcast_ref::<Flipped>().is_some_and(|f| f.subviews().is_empty());
        if !empty {
            all.push(format!("{class} {frame:?} {color:?} {text:?} {image:?}"));
        }
        seen(&part, all);
    }
}

/// Its parts are made when a clip needs them, in whatever order the clips come.
fn parts_of_a_row(mtm: MainThreadMarker, board: &NSPasteboard) {
    let picture = square(&NSColor::redColor());
    let items: [&[Item]; 4] = [
        &[&[(uti::TEXT, b"una nota lunga")]],
        &[&[(uti::TEXT, b"#3366cc")]],
        &[&[(uti::FILE_URL, b"file:///tmp/uno.pdf")]],
        &[&[(uti::PNG, &picture)]],
    ];
    items.into_iter().for_each(|i| copy(mtm, board, "Notes", i));
    let rows = app().store().rows(&Query::default(), None).expect("rows");
    let clips: Vec<Clip> = rows.iter().map(|r| app().store().clip(r.id).expect("read").expect("a clip")).collect();
    app().open_panel(false);
    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let sizes = Sizes::chosen();
    let icon = views::app_icon("com.apple.finder", &sizes).expect("an icon");
    let image = from_pixels(&vec![200; (sizes.tile * 2.0).powi(2) as usize * 4], sizes.tile).expect("an image");
    let front = |nth: usize| match nth {
        0 => Front::Picture(image.clone()),
        3 => Front::Symbol("doc.text"),
        _ => Front::Icon(icon.clone()),
    };
    let now = system::now();
    // Chosen or not, selected or not, with the words of a search or without.
    let show = |cell: &ClipCell, nth: usize, how: usize| {
        let style = [NSBackgroundStyle::Normal, NSBackgroundStyle::Emphasized][how % 2];
        let words = if how / 4 == 1 { vec!["nota".to_string(), "uno".to_string()] } else { Vec::new() };
        // As in the list, where a row that is selected may get another clip.
        cell.setBackgroundStyle(style);
        cell.show(400.0, clips[nth].clone(), Some(front(nth)), &words, now);
        cell.set_nth(Some(nth + 1));
        cell.set_order((how / 2 % 2 == 1).then_some(nth + 1));
        cell.setNeedsDisplay(true);
        cell.displayIfNeeded();
    };
    let new = || {
        let cell = ClipCell::new(mtm, sizes);
        page.addSubview(&cell);
        cell
    };
    let parts = |cell: &ClipCell| {
        let mut all = Vec::new();
        seen(cell, &mut all);
        all
    };
    // A step that has no divisor in common with 32 goes from everything to everything else.
    let old = new();
    let mut wrong = Vec::new();
    for turn in 0..96 {
        let at = turn * [5, 11, 27][turn / 32] % 32;
        let (nth, how) = (at % 4, at / 4);
        if turn % 7 == 6 {
            old.empty();
        }
        show(&old, nth, how);
        let fresh = new();
        show(&fresh, nth, how);
        let (a, b) = (parts(&old), parts(&fresh));
        fresh.removeFromSuperview();
        if a != b || a.len() < 3 {
            wrong.push(format!("clip {nth}, {how}:\n     {a:#?}\n     {b:#?}"));
        }
    }
    wrong.iter().take(1).for_each(|w| println!("     {w}"));
    check!("a row that had other clips is as a new one", wrong.is_empty());
    // What is behind the words, with a search and a place among the chosen ones.
    show(&old, 3, 6);
    let kinds: Vec<bool> = old.subviews().iter().filter(|p| !p.isHidden()).map(|p| says_something(&p)).collect();
    check!("marks and numbers are behind the words", kinds.ends_with(&[false, false, true, true, false, true]));
    old.empty();
    let left = find::<NSImageView>(&old).iter().any(|i| !i.isHidden() || i.image().is_some())
        || find::<Tile>(&old).iter().any(|t| !t.isHidden())
        || find::<NSTextField>(&old).iter().any(|t| !t.stringValue().is_empty());
    check!("and with no clip nothing of them stays", !left);
    old.removeFromSuperview();
    delete_all();
}
