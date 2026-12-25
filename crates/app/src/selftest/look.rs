//! Colors, contrast, alignment and the buttons in the footer.

use super::FAILED;
use super::helpers::{
    answer_setting, blend, clips, contrast, copy, edge, every_kind, fading, filters, find, hold, increase_contrast,
    inside, marks, painted, painting, parts, pause, point, press, preview, reduce_motion, says, spin, wait,
};
use crate::app::app;
use crate::strings::Language;
use crate::views::{ClipCell, IconButton, Tile};
use crate::{strings, views};
use block2::StackBlock;
use copylatch_core::{Arrangement, Look, PanelPosition, Settings, Theme, Tint, uti};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{ClassType, MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityMenuButtonRole, NSAppearance, NSAppearanceCustomization, NSApplication,
    NSBackgroundStyle, NSBitmapImageFileType, NSBitmapImageRep, NSButton, NSColor, NSColorType, NSEventModifierFlags,
    NSImageView, NSPasteboard, NSScrollView, NSSystemColorsDidChangeNotification, NSTabViewController, NSTableCellView,
    NSTextField, NSTextView, NSTrackingAreaOptions, NSView, NSWindow, NSWorkspace,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_foundation::{NSNotificationCenter, NSPoint, NSRect, NSSize, NSString};
use std::cell::{Cell, RefCell};

// MARK: Look

/// What `read` gives with the colors of the app as it looks now, light or dark.
fn as_drawn<T: Default>(mtm: MainThreadMarker, read: impl Fn() -> T) -> T {
    let out = RefCell::new(T::default());
    let block = StackBlock::new(|| *out.borrow_mut() = read());
    NSApplication::sharedApplication(mtm).effectiveAppearance().performAsCurrentDrawingAppearance(&block);
    out.into_inner()
}

/// The color of the selection, as the app looks now.
fn selection(mtm: MainThreadMarker, tint: Tint) -> Option<[i32; 3]> {
    as_drawn(mtm, || parts(&views::color(tint)))
}

/// The same color, but for what is lost from one color space to another.
fn alike(a: Option<[i32; 3]>, b: Option<[i32; 3]>) -> bool {
    a.zip(b).is_some_and(|(a, b)| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 6))
}

fn is_dark(window: &NSWindow) -> bool {
    window.effectiveAppearance().name().to_string().contains("Dark")
}

/// The texts of a clip, or of a section title, that do not have all the height they
/// need, or leave it.
fn squeezed(row: &NSTableCellView) -> Vec<String> {
    let labels: Vec<_> = row.subviews().iter().filter_map(|v| v.downcast::<NSTextField>().ok()).collect();
    let shown = labels.iter().filter(|l| !l.isHidden() && !l.stringValue().is_empty());
    let bad = shown.filter(|l| {
        let needed = l.sizeThatFits(NSSize::new(l.frame().size.width, 1000.0)).height;
        needed > l.frame().size.height || !inside(l.frame(), row.bounds())
    });
    bad.map(|l| l.stringValue().to_string()).collect()
}

/// The panel looks as chosen in the settings.
pub(super) fn looks(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    app().apply(usual.clone());
    let long = "Un testo che non sta su una riga sola, e nemmeno su due. ".repeat(6);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(2400, 1500, 7, NSBitmapImageFileType::PNG))]]);
    for s in ["https://example.com/articles/clipboard", &long, "breve"] {
        copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    }
    let open = || {
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        let preview = preview(mtm).is_some();
        let (panel, side) = app().with_panel(|p| p.windows()).expect("the panel is open");
        let page = panel.contentView().expect("contents");
        wait(mtm, &|| clips(&page).len() >= 4);
        (panel, side.filter(|_| preview), page)
    };
    let height = |page: &NSView| clips(page).first().map_or(0.0, |c| c.frame().size.height);
    let selected = |page: &NSView| {
        let chosen = clips(page).into_iter().find(|c| c.backgroundStyle() == NSBackgroundStyle::Emphasized);
        chosen.and_then(|c| painted(&c))
    };
    // Colors get to the screen a moment later.
    let shows = |page: &NSView, color| wait(mtm, &|| alike(selected(page), color));
    let (_, _, page) = open();
    check!("the usual rows are compact", height(&page) == 38.0);
    app().close_panel();

    app().open_settings();
    let prefs = app().prefs().expect("the settings are open");
    let window = prefs.window();
    let tabs =
        window.contentViewController().and_then(|c| c.downcast::<NSTabViewController>().ok()).expect("the pages");
    let page = tabs.tabViewItems().objectAtIndex(1).viewController(mtm).expect("the page with the look");
    // Changing page, the window gets there with an animation.
    let fits = || window.contentRectForFrameRect(window.frame()).size.height == page.preferredContentSize().height;
    prefs.select_tab(1);
    wait(mtm, &fits);
    let before = window.frame().size.height;
    let mac = selection(mtm, Tint::Mac);
    check!("a sample shows the color of the Mac", shows(&prefs.sample(), mac));
    prefs.choose_look(2, 7, 2, 4);
    let look = Look { theme: Theme::Dark, tint: Tint::Green, lines: 3, text_size: 150 };
    check!("the look is chosen in the settings", app().look() == look);
    check!("which become dark at once", is_dark(&window));
    let green = selection(mtm, Tint::Green);
    check!("with a sample in the new color", shows(&prefs.sample(), green) && !alike(mac, green));
    check!("and room for it", wait(mtm, &fits) && window.frame().size.height > before);
    window.close();
    let (panel, side, page) = open();
    check!("the panel and its preview are dark too", is_dark(&panel) && side.is_some_and(|w| is_dark(&w)));
    check!("the selected clip has that color", shows(&page, green));
    let filters = filters(&page);
    let gray = painted(&filters[0]).is_some_and(|c| c[0] == c[1] && c[1] == c[2]);
    check!("the filter that hides nothing has no color", gray);
    app().with_panel(|p| p.set_filter(1));
    check!("the others have the one of the selection", alike(painted(&filters[1]), green));
    app().with_panel(|p| p.set_filter(2));
    check!("until another one is chosen", !alike(painted(&filters[1]), green));
    app().close_panel();

    let mut wrong = Vec::new();
    let mut heights = Vec::new();
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            app().apply(Settings { look: Look { lines, text_size, ..Look::default() }, ..usual.clone() });
            let (_, _, page) = open();
            heights.push(height(&page));
            let clips = clips(&page);
            let rows = find::<NSTableCellView>(&page);
            wrong.extend(rows.iter().flat_map(|r| squeezed(r)).map(|s| format!("{lines} at {text_size}%: {s}")));
            check!(format!("{lines} lines at {text_size}%: every kind of clip is there"), clips.len() >= 4);
            app().close_panel();
        }
    }
    check!(format!("no text is cut, in rows from {} to {} points", heights[0], heights[14]), wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));
    check!("larger text takes more room", heights.chunks(5).all(|h| h.is_sorted_by(|a, b| a < b)));
    // The last look is the largest: with two more clips the list has to scroll.
    ["uno", "due"].iter().for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    let (_, _, page) = open();
    let list = page.subviews().iter().find_map(|v| v.downcast::<NSScrollView>().ok()).expect("the list");
    let room = list.contentView().bounds().size;
    let scrolls = list.documentView().is_some_and(|rows| rows.frame().size.height > room.height);
    let clear = clips(&page).iter().all(|c| c.frame().size.width == room.width);
    check!("the bar of a long list does not cover its clips", scrolls && clear);
    app().close_panel();

    app().open_settings();
    if let Some(p) = app().prefs() {
        p.choose_look(0, 0, 1, 1);
        p.window().close();
    }
    let undone = app().look() == Look::default() && NSApplication::sharedApplication(mtm).appearance().is_none();
    check!("all of it can be undone", undone);
}

/// The accent colors one can choose in macOS, in light and in dark.
const ACCENTS: [(&str, [u32; 2]); 8] = [
    ("blue", [0x00_7A_FF; 2]),
    ("purple", [0x95_3D_96, 0xA5_50_A7]),
    ("pink", [0xF7_4F_9E; 2]),
    ("red", [0xE0_38_3E, 0xFF_52_57]),
    ("orange", [0xF7_82_1B; 2]),
    ("yellow", [0xFF_C7_26; 2]),
    ("green", [0x62_BA_46; 2]),
    ("graphite", [0x98_98_98, 0x8C_8C_8C]),
];

thread_local! {
    static ACCENT: Cell<[u32; 2]> = const { Cell::new([0; 2]) };
}

/// Answers for the accent color of the Mac, which is not ours to change. Gives back the
/// answer it replaces.
fn answer_accent(answer: Imp) -> Imp {
    let asked = NSColor::class().class_method(sel!(controlAccentColor)).expect("a method");
    // SAFETY: every answer passed here takes nothing and returns an autoreleased color.
    unsafe { asked.set_implementation(answer) }
}

fn accent(colors: [u32; 2]) -> Imp {
    extern "C-unwind" fn answer(_: &AnyObject, _: Sel) -> *mut NSColor {
        let now = NSAppearance::currentDrawingAppearance().name().to_string();
        let rgb = ACCENT.get()[usize::from(now.contains("Dark"))];
        let [r, g, b] = [rgb >> 16, rgb >> 8, rgb].map(|c| f64::from(c & 0xFF) / 255.0);
        Retained::autorelease_ptr(NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0))
    }
    ACCENT.set(colors);
    // SAFETY: `Imp` stands for a function of any type.
    answer_accent(unsafe { std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> *mut NSColor, Imp>(answer) })
}

/// The color a view is filled with, which may let through part of what is behind it.
fn behind(view: &NSView, over: [i32; 3]) -> Option<[i32; 3]> {
    view.displayIfNeeded();
    // SAFETY: a property of CALayer, with its type.
    let color: Option<&_> = unsafe { msg_send![&*view.layer()?, backgroundColor] };
    blend(&*NSColor::colorWithCGColor(color?)?, over)
}

/// What a button is filled with, and what is drawn on it.
fn colors_of(mtm: MainThreadMarker, b: &NSButton, glass: [i32; 3]) -> (Option<[i32; 3]>, Option<[i32; 3]>) {
    let back = behind(b, glass);
    (back, b.contentTintColor().and_then(|c| as_drawn(mtm, || blend(&c, back.unwrap_or(glass)))))
}

/// The panel is open while the Mac goes from light to dark, or its settings change.
pub(super) fn recoloring(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    ["uno", "due"].iter().for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let ns = NSApplication::sharedApplication(mtm);
    let turn_to = |look: &str| {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        spin(mtm, 0.1);
    };
    let real = (accent(ACCENTS[5].1), increase_contrast(true));
    let (light, dark) = ([0xEA; 3], [0x2C; 3]);
    turn_to("NSAppearanceNameAqua");
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let page = window.contentView().expect("contents");
    wait(mtm, &|| clips(&page).len() == 2);
    let caret = window.firstResponder().and_then(|r| r.downcast::<NSTextView>().ok()).map(|t| t.insertionPointColor());
    let caret = caret.and_then(|c| as_drawn(mtm, || parts(&c)));
    check!("the caret is gold too, with the yellow of the Mac", alike(caret, selection(mtm, Tint::Mac)));

    let filters = filters(&page);
    let stand_out = |(back, text): (Option<_>, Option<_>), glass| {
        let enough = |a: Option<_>, b: Option<_>, least| a.zip(b).is_some_and(|(a, b)| contrast(a, b) >= least);
        enough(back, Some(glass), 3.0) && enough(text, back, 4.5)
    };
    let edge_of = |glass| edge(&filters[0], glass).is_some_and(|e| contrast(e, glass) > 7.0);
    let reads =
        |i: usize, glass| stand_out(colors_of(mtm, &filters[i], glass), glass) && edge_width(&filters[i]) == 1.0;
    check!("the filter that hides nothing can be read in light", reads(0, light) && edge_of(light));
    turn_to("NSAppearanceNameDarkAqua");
    check!("and once the panel is dark", reads(0, dark) && edge_of(dark));
    turn_to("NSAppearanceNameAqua");
    check!("and light again", reads(0, light) && edge_of(light));
    app().with_panel(|p| p.set_filter(1));
    app().with_panel(|p| p.select_first());
    turn_to("NSAppearanceNameDarkAqua");
    let row =
        || clips(&page).iter().find(|c| c.backgroundStyle() == NSBackgroundStyle::Emphasized).and_then(|c| painted(c));
    let yellow = selection(mtm, Tint::Mac);
    check!("another filter changes with the selected clip", {
        reads(1, dark) && wait(mtm, &|| alike(row(), yellow)) && alike(painted(&filters[1]), yellow)
    });

    accent(ACCENTS[3].1);
    // SAFETY: the constants are AppKit's own, and nothing goes with the notification.
    unsafe {
        NSNotificationCenter::defaultCenter().postNotificationName_object(NSSystemColorsDidChangeNotification, None)
    };
    let red = selection(mtm, Tint::Mac);
    check!("a new accent color shows at once", {
        !alike(red, yellow) && wait(mtm, &|| alike(row(), red)) && alike(painted(&filters[1]), red) && reads(1, dark)
    });

    let small = || {
        let clip = clips(&page).into_iter().find(|c| c.backgroundStyle() != NSBackgroundStyle::Emphasized);
        let text = clip.and_then(|c| find::<NSTextField>(&c)[1].textColor());
        text.and_then(|c| as_drawn(mtm, || blend(&c, dark))).map_or(0.0, |c| contrast(c, dark))
    };
    let rest = |i: usize| app().with_panel(|p| look(&p.footer_buttons()[i]).1);
    let strong = (small(), edge_width(&filters[1]), rest(0));
    increase_contrast(false);
    // SAFETY: as above.
    unsafe {
        NSWorkspace::sharedWorkspace()
            .notificationCenter()
            .postNotificationName_object(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, None);
    }
    spin(mtm, 0.1);
    let usual = (small(), edge_width(&filters[1]), rest(0));
    check!("and so does the end of Increase Contrast", {
        strong.0 > 7.0
            && usual.0 < 7.0
            && (strong.1, usual.1) == (1.0, 0.0)
            && (strong.2, usual.2) == (Some(100), Some(85))
    });
    app().close_panel();
    answer_accent(real.0);
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), real.1);
    ns.setAppearance(None);
    app().apply(Settings::default());
}

/// How wide the edge of a view is.
fn edge_width(view: &NSView) -> f64 {
    view.displayIfNeeded();
    // SAFETY: a property of CALayer, with its type.
    view.layer().map_or(0.0, |l| unsafe { msg_send![&*l, borderWidth] })
}

/// The filters, and what is written small or on a color, can be read with every accent
/// color, in light and dark, with and without Increase Contrast.
pub(super) fn contrasts(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    ["nota uno", "nota due", "nota tre"]
        .iter()
        .for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    let real = (accent(ACCENTS[0].1), increase_contrast(false));
    let mac = ACCENTS.iter().map(|(name, colors)| (format!("{name} of the Mac"), Tint::Mac, *colors));
    let own = Tint::ALL.into_iter().filter(|t| *t != Tint::Mac).map(|t| (format!("{t:?}"), t, ACCENTS[0].1));
    let mut wrong = Vec::new();
    let mut looks = 0;
    for ((name, tint, colors), theme, more) in mac
        .chain(own)
        .flat_map(|c| [Theme::Light, Theme::Dark].map(|t| (c.clone(), t)))
        .flat_map(|(c, t)| [false, true].map(|more| (c.clone(), t, more)))
    {
        accent(colors);
        increase_contrast(more);
        app().apply(Settings { look: Look { theme, tint, ..Look::default() }, ..usual.clone() });
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        let is_selected = |c: &Retained<ClipCell>| c.backgroundStyle() == NSBackgroundStyle::Emphasized;
        wait(mtm, &|| clips(&page).iter().filter(|c| is_selected(c)).count() == 1);
        looks += 1;
        let mut need = |what: &str, a: Option<[i32; 3]>, b: Option<[i32; 3]>, least: f64| {
            let found = a.zip(b).map_or(0.0, |(a, b)| contrast(a, b));
            if found < least {
                wrong.push(format!("{what}, {name}, {theme:?}, more contrast: {more}: {found:.2}"));
            }
        };
        // The glass over the picture of the desktop that GitHub has.
        let glass = if theme == Theme::Light { [0xEA; 3] } else { [0x2C; 3] };
        let write = |l: &NSTextField, over: [i32; 3]| as_drawn(mtm, || blend(&*l.textColor()?, over));
        let (selected, others): (Vec<_>, Vec<_>) = clips(&page).into_iter().partition(is_selected);
        let row = painted(&selected[0]);
        need("the selected row", row, Some(glass), 3.0);
        for l in find::<NSTextField>(&selected[0]) {
            need("a text on the selected row", write(&l, row.unwrap_or(glass)), row, 4.5);
        }
        // The title of the section, and what is small in the other rows.
        let title = find::<NSTableCellView>(&page).into_iter().find(|c| c.downcast_ref::<ClipCell>().is_none());
        let titles = title.iter().flat_map(|c| find::<NSTextField>(c));
        for l in titles.chain(others.iter().flat_map(|c| find::<NSTextField>(c).split_off(1))) {
            need("a small text", write(&l, glass), Some(glass), if more { 7.0 } else { 4.5 });
        }
        let keys = app().with_panel(|p| p.footer_text()).expect("the panel is open");
        for l in find::<NSTextField>(&page).iter().filter(|l| l.stringValue().to_string() == keys) {
            need("the keys at the bottom", write(l, glass), Some(glass), if more { 7.0 } else { 4.5 });
        }
        let looks_on = |b: &NSButton| colors_of(mtm, b, glass);
        // The button of a pause that goes on, and one next to it.
        pause(true);
        let buttons = app().with_panel(|p| p.footer_buttons()).expect("the panel is open");
        for (b, what) in [(&buttons[1], "the pause"), (&buttons[0], "the gear")] {
            let (back, icon) = looks_on(b);
            need(&format!("{what} at rest"), icon, back, 3.0);
            point(b, true);
            let (back, icon) = looks_on(b);
            need(&format!("{what} under the mouse"), icon, back, 3.0);
            b.highlight(true);
            let (back, icon) = looks_on(b);
            need(&format!("{what} pressed"), icon, back, 3.0);
            b.highlight(false);
            point(b, false);
        }
        pause(false);
        let filters = filters(&page);
        let (back, text) = looks_on(&filters[0]);
        need("the filter that hides nothing", back, Some(glass), if more { 3.0 } else { 1.5 });
        need("its name", text, back, 4.5);
        let row_edge = |c: &ClipCell| c.subviews().firstObject().map_or(0.0, |e| edge_width(&e));
        let edges = [row_edge(&selected[0]), edge_width(&filters[0]), row_edge(&others[0]), edge_width(&filters[1])];
        app().with_panel(|p| p.set_filter(1));
        let (back, text) = looks_on(&filters[1]);
        need("another filter", back, Some(glass), 3.0);
        need("its name", text, back, 4.5);
        // How a title comes out over a word that was found, in the rows not selected.
        app().with_panel(|p| p.type_text("nota"));
        let found = || clips(&page).iter().find(|c| !is_selected(c)).and_then(|c| marks(c).pop());
        wait(mtm, &|| found().is_some_and(|m| behind(&m, glass).is_some()));
        let mark = found().and_then(|m| behind(&m, glass));
        let title = match (more, theme == Theme::Light) {
            (true, light) => [if light { 0 } else { 255 }; 3],
            (false, true) => [0x47; 3],
            (false, false) => [0xE9; 3],
        };
        need("a word that was found", Some(title), mark, 4.5);
        need("its mark", mark, Some(glass), if more { 1.8 } else { 1.35 });
        if !alike(back, row) || filters.iter().any(|b| b.frame().size.height != 22.0) {
            wrong.push(format!("a filter of another color or height, {name}, {theme:?}"));
        }
        let wanted = if more { [1.0, 1.0, 0.0, 0.0] } else { [0.0; 4] };
        if edges != wanted || edge_width(&filters[1]) != wanted[0] || edge_width(&filters[0]) != 0.0 {
            wrong.push(format!("edges, {name}, {theme:?}, more contrast: {more}: {edges:?}"));
        }
        app().close_panel();
    }
    check!(format!("everything can be read in {looks} looks"), looks == 64 && wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));

    let texts = |on: bool| {
        increase_contrast(on);
        app().open_panel(false);
        let buttons = app().with_panel(|p| p.footer_buttons()).expect("the panel is open");
        let rest = look(&buttons[0]);
        point(&buttons[0], true);
        let lit = look(&buttons[0]);
        point(&buttons[0], false);
        app().close_panel();
        (rest, lit)
    };
    let (usual_buttons, stronger) = (texts(false), texts(true));
    check!("with Increase Contrast the buttons are opaque", usual_buttons.0.1 < 100 && stronger.0.1 == 100);
    check!("and light up more", stronger.1.0 > usual_buttons.1.0);
    answer_accent(real.0);
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), real.1);
    app().apply(Settings::default());
}

// MARK: Rows

/// Where one sees what comes before the text of a clip. An icon has room around it.
fn front(c: &ClipCell) -> NSRect {
    if let Some(tile) = find::<Tile>(c).into_iter().find(|t| !t.isHidden()) {
        return tile.frame();
    }
    let icon = &find::<NSImageView>(c)[0];
    let image = icon.image().expect("an icon");
    let pixels = image.representations().objectAtIndex(0).downcast::<NSBitmapImageRep>().expect("pixels");
    let (wide, high, row) = (pixels.pixelsWide() as usize, pixels.pixelsHigh() as usize, pixels.bytesPerRow() as usize);
    // SAFETY: rows of pixels, four bytes for each. The last one says how opaque it is.
    let data = unsafe { std::slice::from_raw_parts(pixels.bitmapData(), row * high) };
    // Its shadow does not count.
    let solid = |x: usize, y: usize| data[y * row + x * 4 + 3] >= 128;
    let columns: Vec<usize> = (0..wide).filter(|x| (0..high).any(|y| solid(*x, y))).collect();
    let rows: Vec<usize> = (0..high).filter(|y| (0..wide).any(|x| solid(x, *y))).collect();
    let (left, right, top, bottom) = (columns[0], columns[columns.len() - 1] + 1, rows[0], rows[rows.len() - 1] + 1);
    let (at, point) = (icon.frame(), |pixels: usize| pixels as f64 * icon.frame().size.width / wide as f64);
    NSRect::new(
        NSPoint::new(at.origin.x + point(left), at.origin.y + point(high - bottom)),
        NSSize::new(point(right - left), point(bottom - top)),
    )
}

/// The rows are like those of a table, whatever is in them.
pub(super) fn aligning(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    every_kind(mtm, board);
    let count = app().store().usage().expect("usage").0 as usize;
    let panel = Arrangement { height: Some(500), ..Arrangement::default() };
    let usual = Settings { position: PanelPosition::Center, panel, ..Settings::default() };
    let on_tile = |c: &ClipCell| find::<Tile>(c).iter().any(|t| !t.isHidden());
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let (mut wrong, mut widest) = (Vec::new(), 0.0f64);
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            app().apply(Settings { look: Look { lines, text_size, ..Look::default() }, ..usual.clone() });
            app().open_panel(false);
            let mut rows = std::collections::BTreeMap::new();
            // Tall rows do not all fit: from the last one, which is before the first, up a
            // few at a time.
            for _ in 0..count {
                spin(mtm, 0.05);
                for c in clips(&page()) {
                    let title = find::<NSTextField>(&c)[0].clone();
                    rows.insert(title.stringValue().to_string(), (front(&c), title.frame().origin.x, on_tile(&c)));
                }
                if rows.len() == count {
                    break;
                }
                [0; 3].iter().for_each(|_| press(mtm, 126, "\u{F700}", NSEventModifierFlags::empty()));
            }
            app().close_panel();
            let (tile, text, _) = *rows.values().find(|r| r.2).expect("a tile");
            widest = widest.max(tile.size.width);
            let mut bad = Vec::new();
            for (name, (front, title, on_tile)) in &rows {
                let (right, top) = (front.origin.x + front.size.width, front.origin.y + front.size.height);
                let out = [
                    tile.origin.x - front.origin.x,
                    right - tile.origin.x - tile.size.width,
                    tile.origin.y - front.origin.y,
                    top - tile.origin.y - tile.size.height,
                ];
                let file = ["Holiday photos", "Quarterly report.pdf"].contains(&name.as_str());
                // Too little to see.
                let near = (tile.size.width / 20.0).max(1.0);
                let fits = match (on_tile, file) {
                    (true, _) => *front == tile,
                    (_, false) => out.iter().all(|d| d.abs() <= near),
                    // They have many shapes: in the middle, and never out of the column.
                    (_, true) => out.iter().all(|d| *d <= near) && (out[0] - out[1]).abs() <= 2.0 * near,
                };
                if !fits || *title != text {
                    bad.push(format!("{name}: {front:?}, text at {title}"));
                }
            }
            if !bad.is_empty() || rows.len() != count {
                wrong.push(format!("{lines} lines at {text_size}%, {} clips, {tile:?}: {bad:?}", rows.len()));
            }
        }
    }
    check!("icons, pictures and colors are one under the other, and so are the texts", wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));
    // Two pixels for each point, and thumbnails have 128.
    check!(format!("a square picture stays sharp, at most {widest} points wide"), widest <= 64.0);

    app().apply(usual);
    let symbol = |clip: &str| {
        let c = clips(&page()).into_iter().find(|c| on_tile(c) && says(c, clip))?;
        find::<Tile>(&c)[0].symbol()
    };
    // The history keeps the words of the language of that day.
    for language in [Language::English, Language::Japanese] {
        strings::speak(Some(language));
        app().open_panel(false);
        spin(mtm, 0.1);
        let elsewhere = symbol("https://example.com/recipes/lemon-cake") == Some("laptopcomputer.and.iphone");
        let gone = symbol("It came from an old app") == Some("app.dashed");
        check!(format!("a clip without an icon has a symbol, in {}", language.name()), elsewhere && gone);
        app().close_panel();
    }
    strings::speak(None);

    // A click there is for the clip, not for the panel behind it.
    app().open_panel(false);
    spin(mtm, 0.1);
    let clips = clips(&page());
    let taken = clips.iter().all(|c| {
        let hit = page().hitTest(c.convertPoint_toView(front(c).mid(), None)).expect("something there");
        hit.isDescendantOf(c) && !hit.mouseDownCanMoveWindow()
    });
    check!(format!("each of {} clips can be taken by what comes before its text", clips.len()), taken);
    app().close_panel();
    app().apply(Settings::default());
}

// MARK: Colors

/// The colors on show in a view, and the views that show them.
fn swatches(view: &NSView) -> Vec<Retained<Tile>> {
    find::<Tile>(view).into_iter().filter(|s| !s.isHiddenOrHasHiddenAncestor()).collect()
}

/// A clip that is the code of a color shows it.
pub(super) fn colors(mtm: MainThreadMarker, board: &NSPasteboard) {
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    let open = || {
        app().close_panel();
        app().open_panel(false);
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        wait(mtm, &|| !clips(&page).is_empty());
        page
    };
    // What a row says, and the color next to it.
    let says = |c: &ClipCell| find::<NSTextField>(c)[0].stringValue().to_string();
    let color = |c: &ClipCell| swatches(c).first().map(|s| painted(s));
    let icon = |c: &ClipCell| find::<NSImageView>(c).iter().any(|i| !i.isHidden() && i.image().is_some());

    app().store().clear().expect("cleared");
    app().apply(usual.clone());
    ["123456", "facade", "Il colore #FF8800", "#1234"].iter().for_each(|s| text(s));
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/%23FF8800")]]);
    let page = open();
    check!("numbers, words and files are not colors", {
        let all = clips(&page);
        all.len() == 5 && all.iter().all(|c| color(c).is_none() && icon(c))
    });

    app().store().clear().expect("cleared");
    ["  #0af\n", "#FF8800"].iter().for_each(|s| text(s));
    let page = open();
    let all = clips(&page);
    check!("the code of a color shows it, in place of the icon", {
        let is = |c: &ClipCell, rgb| alike(color(c).flatten(), Some(rgb)) && !icon(c);
        all.len() == 2 && is(&all[0], [0xFF, 0x88, 0x00]) && is(&all[1], [0x00, 0xAA, 0xFF])
    });
    app().with_panel(|p| p.select_first());
    let shown = preview(mtm).and_then(|_| app().with_panel(|p| p.windows().1).flatten()?.contentView());
    check!("the preview shows it larger, with its code", {
        let large = shown.as_ref().and_then(|page| swatches(page).pop());
        large.is_some_and(|s| {
            let (large, small) = (s.frame().size, swatches(&all[0])[0].frame().size);
            alike(painted(&s), Some([0xFF, 0x88, 0x00])) && large.height > 2.0 * small.height
        }) && shown.is_some_and(|page| self::says(&page, "#FF8800"))
    });

    // Rows are used again for other clips.
    app().store().clear().expect("cleared");
    for i in 0..60 {
        text(&if i % 2 == 0 { format!("#{:06X}", i * 0x04_03_02) } else { format!("nota {i}") });
    }
    let page = open();
    let mut seen = std::collections::HashSet::new();
    let mut right = true;
    let mut look = || {
        spin(mtm, 0.05);
        for c in clips(&page) {
            let title = says(&c);
            let own = u32::from_str_radix(title.trim_start_matches('#'), 16).ok().filter(|_| title.starts_with('#'));
            let own = own.map(|n| [n >> 16, n >> 8, n].map(|b| (b & 0xFF) as i32));
            right &= icon(&c) == own.is_none() && color(&c).is_some() == own.is_some();
            right &= own.is_none() || alike(color(&c).flatten(), own);
            seen.insert(title);
        }
    };
    look();
    for (code, key) in [(121, "\u{F72D}"), (116, "\u{F72C}")] {
        for _ in 0..8 {
            press(mtm, code, key, NSEventModifierFlags::empty());
            look();
        }
    }
    for q in ["nota", "#", ""] {
        app().with_panel(|p| p.type_text(q));
        look();
    }
    check!(format!("each of {} rows has its own color, or none", seen.len()), right && seen.len() == 60);

    // Over a selection of the same color, and where the usual suspects disappear.
    let suspects = ["#FFFFFF", "#000000", "#FFFFFF00"];
    let (mut lost, mut opaque) = (Vec::new(), true);
    for theme in [Theme::Light, Theme::Dark] {
        for tint in Tint::ALL {
            app().store().clear().expect("cleared");
            app().apply(Settings { look: Look { theme, tint, ..Look::default() }, ..usual.clone() });
            let same = selection(mtm, tint).expect("a color");
            text(&format!("#{:02X}{:02X}{:02X}", same[0], same[1], same[2]));
            suspects.iter().for_each(|s| text(s));
            let page = open();
            for _ in 0..4 {
                press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
                for c in clips(&page) {
                    let selected = c.backgroundStyle() == NSBackgroundStyle::Emphasized;
                    // About as light and as dark as the glass of the panel gets.
                    let glass = if theme == Theme::Light { [225; 3] } else { [60; 3] };
                    let back = if selected { painted(&c).unwrap_or(same) } else { glass };
                    let swatch = &swatches(&c)[0];
                    let enough = edge(swatch, back).is_some_and(|e| contrast(e, back) >= 1.5);
                    if !enough {
                        lost.push(format!("{} on {tint:?}, {theme:?}, selected: {selected}", says(&c)));
                    }
                    // What is behind a transparent one is not the panel.
                    opaque &= (says(&c) == "#FFFFFF00") == is_pattern(swatch);
                }
            }
        }
    }
    check!("every color stands out, on every selection, in light and dark", lost.is_empty());
    lost.iter().for_each(|l| println!("     {l}"));
    check!("squares show through the transparent ones only", opaque);
    app().close_panel();
    app().apply(Settings::default());
}

fn is_pattern(view: &NSView) -> bool {
    // SAFETY: a property of CALayer, with its type.
    let color: Option<&_> = view.layer().and_then(|l| unsafe { msg_send![&*l, backgroundColor] });
    color.and_then(NSColor::colorWithCGColor).is_some_and(|c| c.r#type() == NSColorType::Pattern)
}

// MARK: Words of a search

pub(super) fn marking(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    let hidden = format!("{} infine una nota", "Un testo molto lungo. ".repeat(6));
    for s in [hidden.as_str(), "👋 Perché, NOTA e perche\u{301} nota!", "nota"] {
        copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    }
    let shown = || {
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        spin(mtm, 0.05);
        clips(&page)
    };
    let title = |c: &ClipCell| c.subviews().iter().find_map(|v| v.downcast::<NSTextField>().ok()).expect("a title");
    // From the last copy to the first.
    let count = |search: &str| {
        app().with_panel(|p| p.type_text(search));
        shown().iter().map(|c| marks(c).len()).collect::<Vec<_>>()
    };

    app().apply(usual.clone());
    app().open_panel(false);
    check!("nothing is marked before a search", count("") == [0, 0, 0]);
    check!("a word is marked every time, unless it is cut", count("nota") == [1, 2, 0]);
    check!("without looking at case and accents", count("PERCHE") == [2]);
    check!("so are several words", count("perche nota") == [4]);
    check!("but not the filters", count("app:notes type:text") == [0, 0, 0]);
    check!("an emptied search leaves no marks", count("nota").len() == 3 && count("") == [0, 0, 0]);
    app().close_panel();

    let mut wrong = Vec::new();
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            app().apply(Settings { look: Look { lines, text_size, ..Look::default() }, ..usual.clone() });
            app().open_panel(false);
            app().with_panel(|p| p.type_text("nota perche"));
            let clip = shown().remove(0);
            let title = title(&clip);
            let width = |s: &str| {
                let l = views::label(mtm, s, 0.0, &NSColor::labelColor());
                l.setFont(title.font().as_deref());
                // Without the margins of a label.
                l.sizeThatFits(NSSize::new(10_000.0, 100.0)).width - 4.0
            };
            let text = title.stringValue().to_string();
            for (mark, word) in marks(&clip).iter().zip(["Perché", "NOTA", "perche\u{301}", "nota"]) {
                let (at, before) = (mark.frame(), text.split_once(word).expect("in the title").0);
                // On the second line there is no telling what is before it.
                let far = at.origin.y < 5.0 && (at.origin.x - 1.0 - width(before)).abs() > 2.0;
                if far || (at.size.width - 2.0 - width(word)).abs() > 2.0 || !inside(at, title.bounds()) {
                    wrong.push(format!("{word}, {lines} lines at {text_size}%: {at:?}"));
                }
            }
            app().close_panel();
        }
    }
    check!("marks are behind their words, with every size", wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));

    for tint in [Tint::Green, Tint::Yellow] {
        app().apply(Settings { look: Look { theme: Theme::Light, tint, ..Look::default() }, ..usual.clone() });
        app().open_panel(false);
        app().with_panel(|p| p.type_text("nota"));
        let selected = Some(if tint == Tint::Yellow { [255; 3] } else { [0; 3] });
        let others = selection(mtm, tint);
        let are = |colors: [_; 2]| {
            let same = |(c, color): (&Retained<ClipCell>, _)| marks(c).iter().all(|m| alike(painted(m), color));
            wait(mtm, &|| shown().iter().zip(colors).all(same))
        };
        let before = are([selected, others]);
        press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
        check!(format!("marks change color with the selection, {tint:?}"), before && are([others, selected]));
        app().close_panel();
    }
    app().apply(Settings::default());
}

// MARK: Buttons in the footer

/// How opaque the background of a button and the whole of it are, in hundredths.
fn look(b: &IconButton) -> (i64, i64) {
    let layer = b.layer().expect("a layer");
    // SAFETY: a property of CALayer, with its type. These buttons always have a color.
    let back = unsafe { msg_send![&*layer, backgroundColor] };
    let back = NSColor::colorWithCGColor(back).map_or(0.0, |c| c.alphaComponent());
    let hundredths = |part: f64| (part * 100.0).round() as i64;
    (hundredths(back), hundredths(b.alphaValue()))
}

pub(super) fn buttons(mtm: MainThreadMarker) {
    let real = reduce_motion(false);
    // Somewhere else than usual, so that all three are there.
    let panel = Arrangement { spot: Some((50_000, 100_000)), ..Arrangement::default() };
    app().apply(Settings { panel, ..Settings::default() });
    app().open_panel(false);
    spin(mtm, 0.1);
    let all = app().with_panel(|p| p.footer_buttons()).expect("the panel is open");
    let [gear, pause_button, reset] = &all[..] else { panic!("three buttons") };
    let rest = look(gear);
    let frames: Vec<NSRect> = all.iter().map(|b| b.frame()).collect();
    check!("three buttons in the footer, in a row", {
        let alike = |f: &NSRect| f.size == frames[0].size && f.origin.y == frames[0].origin.y;
        frames.iter().all(alike) && frames[0].origin.x - frames[1].origin.x == frames[1].origin.x - frames[2].origin.x
    });
    check!("all quiet at rest", rest.0 == 0 && all.iter().all(|b| look(b) == rest));
    let listens = |b: &IconButton| {
        let wanted = NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::MouseEnteredAndExited;
        b.trackingAreas().iter().any(|a| {
            let mine = a.owner().is_some_and(|o| std::ptr::eq(&raw const *o, (&raw const *b).cast()));
            mine && a.options().contains(wanted)
        })
    };
    check!("they hear the mouse while another app is active", all.iter().all(|b| listens(b)));

    for (b, name) in [(gear, "settings"), (pause_button, "pause"), (reset, "reset")] {
        point(b, true);
        let lit = look(b);
        check!(format!("{name} fades in under the mouse"), lit.0 > rest.0 && lit.1 > rest.1 && fading(b));
        check!("and only that one", all.iter().filter(|o| look(o) != rest).count() == 1);
        b.highlight(true);
        check!("more when pressed, and at once", look(b).0 > lit.0 && !fading(b));
        b.highlight(false);
        check!("then as before", look(b) == lit && fading(b));
        point(b, false);
        check!("and it fades out with the mouse", look(b) == rest && fading(b));
    }

    // Real clicks, and one that changes its mind.
    let click = |b: &IconButton, slip: f64| {
        hold(mtm, b.frame().mid(), NSSize::new(slip, 0.0));
        spin(mtm, 0.2);
    };
    click(reset, -200.0);
    check!("letting go elsewhere does nothing", !reset.isHidden() && look(reset) == rest);
    // Its menu would show up on the screen: the tests of the pause choose from it.
    // SAFETY: the constant is AppKit's own.
    let menu = |b: &IconButton| b.accessibilityRole().is_some_and(|r| *r == *unsafe { NSAccessibilityMenuButtonRole });
    check!("the pause says it opens a menu", menu(pause_button));
    pause(true);
    let on = look(pause_button);
    let colored = pause_button.contentTintColor() != gear.contentTintColor();
    check!("a pause shows without the mouse", on.1 > rest.1 && colored);
    point(pause_button, true);
    check!("and still lights up under it", look(pause_button).0 > on.0);
    point(pause_button, false);
    check!("then it has no menu", !menu(pause_button));
    click(pause_button, 0.0);
    check!("and a click resumes", !app().paused() && look(pause_button) == rest);

    reduce_motion(true);
    point(gear, true);
    let still = look(gear);
    check!("with Reduce Motion it lights up at once", still.0 > rest.0 && still.1 > rest.1 && !fading(gear));
    point(gear, false);
    check!("and goes out at once", look(gear) == rest && !fading(gear));

    // It goes away under the mouse, which will not be there when it comes back.
    point(reset, true);
    // SAFETY: a click with no sender is allowed.
    unsafe { reset.performClick(None) };
    spin(mtm, 0.1);
    check!("the reset button goes away unlit", reset.isHidden() && look(reset) == rest);
    app().close_panel();
    app().apply(Settings::default());
    answer_setting(sel!(accessibilityDisplayShouldReduceMotion), real);
}
