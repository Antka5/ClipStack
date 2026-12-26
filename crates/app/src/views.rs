//! Small building blocks shared by the panel, the preview and the settings.

use crate::app::app;
use crate::icons;
use crate::images;
use crate::strings::{self, tr};
use crate::system;
use crate::voice;
use block2::{RcBlock, StackBlock};
use copylatch_core::{Clip, Hidden, Kind, Sort, Theme, Tint, text};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, MessageReceiver, ProtocolObject, Sel};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, available, class, define_class,
    msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityCustomAction, NSControl, NSDraggingInfo, NSEventMask,
    NSEventTrackingRunLoopMode, NSEventType,
};
use objc2_app_kit::{
    NSAnimationContext, NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSAutoresizingMaskOptions, NSBackgroundStyle, NSBezelStyle, NSBezierPath, NSBitmapImageRep, NSBox,
    NSBoxType, NSButton, NSButtonCell, NSButtonType, NSCellImagePosition, NSClipView, NSColor, NSColorSpace,
    NSControlStateValueOff, NSControlStateValueOn, NSDeviceRGBColorSpace, NSEvent, NSEventModifierFlags,
    NSFocusRingType, NSFont, NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSGraphicsContext, NSImage,
    NSImageInterpolation, NSImageScaling, NSImageSymbolConfiguration, NSImageView, NSLayoutManager, NSLineBreakMode,
    NSLineCapStyle, NSLineJoinStyle, NSMenu, NSMenuItem, NSScrollView, NSSearchField, NSSearchFieldCell,
    NSTableCellView, NSTableRowView, NSTableView, NSTextAlignment, NSTextContainer, NSTextField, NSTextStorage,
    NSTextView, NSTitlePosition, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindingRule, NSWindowOrderingMode,
    NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSCalendar, NSCalendarUnit, NSDate, NSDateFormatter, NSDateFormatterStyle, NSEdgeInsets, NSInsetRect,
    NSInteger, NSLocale, NSNotFound, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString, ns_string,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Range;
use std::ptr::NonNull;
use std::rc::Rc;

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

// MARK: Look

/// The room that things take in the list, as the user chose. With two lines for
/// each clip and the usual text, a row is 38 points high.
#[derive(Clone, Copy)]
pub struct Sizes {
    pub row: f64,
    header: f64,
    /// Compared with the usual text.
    pub scale: f64,
    lines: u32,
    /// The side of what comes before the text: an icon, a picture or a color. It is as
    /// large in every row, so the texts begin one under the other.
    pub tile: f64,
    /// The text of a clip, on one line and on all that it can have.
    title: f64,
    tallest: f64,
    /// Where it comes from, and the titles of the sections.
    pub detail: f64,
}

/// The lines that the parts of the panel share, whatever the size of the text. From the
/// left: the edge of what is selected, the pictures and, with `text`, the titles.
impl Sizes {
    /// From the sides of the panel to the list, the search and the first filter.
    pub const MARGIN: f64 = 8.0;
    /// From there to the tiles, the titles of the sections, the magnifying glass and the
    /// word in the first filter.
    pub const LEFT: f64 = 12.0;
    /// From the right side of the panel to the buttons at the end of the search and of the
    /// footer. So what is drawn in them ends where ⌘1 to ⌘9 do, 20 points from the side.
    pub const CALENDAR: f64 = 40.0;
    pub const GEAR: f64 = 41.0;
    /// Above the title of a section, but the first one: with it, the title is closer to its
    /// own clips than to those before. It is not part of the title.
    const ABOVE: f64 = 6.0;

    /// The search, the filters and the list, from the top of the panel.
    pub const SEARCH: f64 = 8.0;
    pub const FILTERS: f64 = 45.0;
    pub const LIST: f64 = 74.0;
    pub const SEARCH_HEIGHT: f64 = 28.0;
    pub const FILTER_HEIGHT: f64 = 22.0;

    pub fn chosen() -> Sizes {
        let look = app().look();
        let scale = f64::from(look.text_size) / 100.0;
        let of = |usual: f64| (usual * scale).ceil();
        // The least that macOS needs to draw them whole. The space around them is
        // the same at every size: larger text already comes with more of its own.
        let (title, detail) = (of(16.0), of(14.0));
        let tallest = if look.lines > 2 { 2.0 * title } else { title };
        let texts = if look.lines == 1 { tallest } else { tallest + detail };
        let row = texts + 8.0;
        // Three quarters of the row, with whole points above and below. In the tallest rows,
        // where an icon that large would be too much, two thirds.
        let tile = row - 2.0 * (row / if look.lines > 2 { 6.0 } else { 8.0 }).ceil();
        Sizes { row, header: detail + 8.0, scale, lines: look.lines, tile, title, tallest, detail }
    }

    /// An icon that takes as much room as a tile with `body` of its side. The rest of it
    /// is a shadow, or nothing.
    pub fn icon(&self, image: &NSImage, body: f64) -> Option<Retained<NSImage>> {
        let (all, side) = (self.tile + 2.0 * self.shadow(), self.tile / body);
        redraw(image, all, rect((all - side) / 2.0, (all - side) / 2.0, side, side))
    }

    /// From the side of a row to the labels of a clip, and of the search to what is written
    /// there. Both keep two points free before the first letter.
    pub fn text(&self) -> f64 {
        Self::LEFT + self.tile + if self.lines == 1 { 6.0 } else { 8.0 }
    }

    /// How high the title of a section is, with the space above it.
    pub fn section(&self, first: bool) -> f64 {
        self.header + if first { 0.0 } else { Self::ABOVE }
    }

    /// The room for what an icon has around its body, on each side.
    fn shadow(&self) -> f64 {
        (self.tile / 8.0).ceil()
    }
}

/// The round corners of an app icon, compared with its side. All tiles have them.
const CORNERS: f64 = 0.26;

/// How much of the side of an image the icon of an app takes, in Apple's own template.
pub const APP: f64 = 824.0 / 1024.0;
/// The same for a folder, the widest icon among those of files.
pub const FILE: f64 = 0.92;

/// Whether the Mac is set to **Increase Contrast**. It costs nothing to ask, and with every
/// opening the panel and the preview ask again.
pub fn more_contrast() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
}

/// How much light the selection gives off, from 0 to 1. White over it, and it over dark
/// glass, both stand out enough only around here: 4.57 and 3.06 to 1.
const SELECTION: f64 = 0.18;

fn srgb([r, g, b]: [f64; 3]) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

/// Red, green and blue as amounts of light, which can be added and scaled.
fn light(rgb: [f64; 3]) -> [f64; 3] {
    rgb.map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) })
}

fn luminance([r, g, b]: [f64; 3]) -> f64 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// The hue of an accent color, as light or as dark as texts over it need. A color
/// that is already darker stays as it is on light glass.
fn readable(accent: [f64; 3], dark: bool) -> [f64; 3] {
    let from = light(accent);
    let now = luminance(from);
    // Yellow. With white over it, it would be brown: it has black, and on light glass it is
    // gold, or it would not be seen.
    if now > 0.5 {
        return if dark { accent } else { [0xA6, 0x7C, 0x00].map(|c| f64::from(c) / 255.0) };
    }
    let light = if now > SELECTION {
        from.map(|c| c * SELECTION / now)
    } else if dark {
        let white = (SELECTION - now) / (1.0 - now);
        from.map(|c| c + (1.0 - c) * white)
    } else {
        return accent;
    };
    light.map(|c| if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 })
}

/// What is selected, on dark glass or on light glass.
fn selection(tint: Tint, dark: bool) -> [f64; 3] {
    let accent = match tint {
        Tint::Mac => mac_accent(dark),
        Tint::Blue => [0x00, 0x7A, 0xFF],
        Tint::Purple => [0x95, 0x3D, 0x96],
        Tint::Pink => [0xD9, 0x3B, 0x86],
        Tint::Red => [0xE0, 0x38, 0x3E],
        Tint::Orange => [0xD9, 0x6B, 0x0A],
        Tint::Yellow => [0xFF, 0xC7, 0x26],
        Tint::Green => [0x43, 0x93, 0x2A],
        Tint::Graphite => [0x70, 0x70, 0x75],
    };
    readable(accent.map(|c| f64::from(c) / 255.0), dark)
}

/// The accent color of the Mac, from 0 to 255. It is not the same in light and dark.
fn mac_accent(dark: bool) -> [u8; 3] {
    let accent = Cell::new([0x00, 0x7A, 0xFF]);
    let read = StackBlock::new(|| {
        let Some(c) = NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()) else {
            return;
        };
        let parts = [c.redComponent(), c.greenComponent(), c.blueComponent()];
        accent.set(parts.map(|c| (c * 255.0).round() as u8));
    });
    // SAFETY: constants of AppKit.
    let look = unsafe { if dark { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua } };
    if let Some(look) = NSAppearance::appearanceNamed(look) {
        look.performAsCurrentDrawingAppearance(&read);
    }
    accent.get()
}

/// The color of what is selected: the hue the user chose, made readable.
pub fn color(tint: Tint) -> Retained<NSColor> {
    dynamic((1, tint_key(tint)), move |dark| srgb(selection(tint, dark)))
}

/// The color of the text over it: white, unless black is needed to read it.
pub fn color_over(tint: Tint) -> Retained<NSColor> {
    dynamic(
        (2, tint_key(tint)),
        move |dark| {
            if has_black(tint, dark) { NSColor::blackColor() } else { NSColor::whiteColor() }
        },
    )
}

/// The accent color of the Mac may change while the app runs, and is another color then.
fn tint_key(tint: Tint) -> [u64; 2] {
    let pack = |[r, g, b]: [u8; 3]| u64::from_be_bytes([1, 0, 0, 0, 0, r, g, b]);
    if tint == Tint::Mac { [false, true].map(|dark| pack(mac_accent(dark))) } else { [tint as u64, 0] }
}

fn has_black(tint: Tint, dark: bool) -> bool {
    1.05 / (luminance(light(selection(tint, dark))) + 0.05) < 4.5
}

/// The color behind the words of a search. On the selected row it moves away from the
/// color of the text, which gets easier to read. On dark glass some colors are as
/// dark as the glass, so there all of them are lighter.
fn color_behind(tint: Tint, selected: bool) -> Retained<NSColor> {
    let dark = is_dark(&NSAppearance::currentDrawingAppearance());
    let color = || srgb(selection(tint, dark));
    match (selected, dark) {
        (true, _) if has_black(tint, dark) => NSColor::colorWithWhite_alpha(1.0, 0.5),
        (true, _) => NSColor::colorWithWhite_alpha(0.0, 0.25),
        // Yellow is the gold of light glass here too: titles are white on dark.
        _ if more_contrast() => srgb(selection(tint, dark && !has_black(tint, dark))).colorWithAlphaComponent(0.6),
        (false, true) => {
            let lighter = color().blendedColorWithFraction_ofColor(0.3, &NSColor::whiteColor());
            lighter.unwrap_or_else(color).colorWithAlphaComponent(0.3)
        }
        (false, false) => color().colorWithAlphaComponent(0.35),
    }
}

// MARK: Drawing

fn drawn(size: NSSize, draw: impl Fn(NSRect) + 'static) -> Retained<NSImage> {
    let block = RcBlock::new(move |r: NSRect| {
        draw(r);
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &block)
}

/// What the menu bar icon says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuIcon {
    Rest,
    /// For a moment after each copy.
    Copied,
    Paused,
    /// The last copy could not be saved.
    NotSaved,
}

impl MenuIcon {
    /// Several can be true at once. A pause comes first: meanwhile nothing is saved anyway.
    pub fn of(paused: bool, not_saved: bool, copied: bool) -> MenuIcon {
        match (paused, not_saved, copied) {
            (true, ..) => MenuIcon::Paused,
            (_, true, _) => MenuIcon::NotSaved,
            (.., true) => MenuIcon::Copied,
            _ => MenuIcon::Rest,
        }
    }
}

/// How many clips are still to be pasted, next to the icon. As wide as the number it
/// began with, or every icon on its left would move when a digit goes.
pub fn menu_number(left: usize, begun: usize) -> String {
    let digits = begun.to_string().len();
    // U+2007 is a space as wide as a digit.
    if left > 0 { format!("{left:\u{2007}>digits$}") } else { String::new() }
}

/// The one of the menu bar, with digits that are all as wide.
pub fn menu_number_font() -> Retained<NSFont> {
    // SAFETY: a constant of AppKit.
    NSFont::monospacedDigitSystemFontOfSize_weight(NSFont::menuBarFontOfSize(0.0).pointSize(), unsafe {
        NSFontWeightRegular
    })
}

/// A carabiner, like the app icon. After a copy its gate is open and there is something
/// inside. In a pause two bars take a corner of it. A warning is a triangle.
/// The edges of the bars fall on whole points, so they are sharp on any screen.
pub fn menu_icon(state: MenuIcon) -> Retained<NSImage> {
    /// Clockwise lean of the whole drawing, in degrees like every angle here.
    const TILT: f64 = 35.0;
    /// Lean of the straight sides, which touch a wide end and a narrow one.
    const SIDE: f64 = 9.6;
    let bar = |x, y, height| NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect(x, y, 2.0, height), 0.5, 0.5);
    let image = drawn(NSSize::new(18.0, 18.0), move |all| {
        NSColor::blackColor().set();
        let p = NSBezierPath::bezierPath();
        p.setLineWidth(1.6);
        p.setLineCapStyle(NSLineCapStyle::Round);
        p.setLineJoinStyle(NSLineJoinStyle::Round);
        if state == MenuIcon::NotSaved {
            p.moveToPoint(NSPoint::new(9.0, 16.0));
            p.lineToPoint(NSPoint::new(1.8, 2.0));
            p.lineToPoint(NSPoint::new(16.2, 2.0));
            p.closePath();
            p.stroke();
            bar(8.0, 7.0, 4.0).fill();
            bar(8.0, 4.0, 2.0).fill();
            return;
        }
        if state == MenuIcon::Paused {
            bar(11.0, 0.0, 7.0).fill();
            bar(14.0, 0.0, 7.0).fill();
            // The ring stays out of their corner.
            let outside = NSBezierPath::bezierPathWithRect(all);
            outside.appendBezierPathWithRect(rect(9.0, 0.0, 9.0, 8.0));
            outside.setWindingRule(NSWindingRule::EvenOdd);
            outside.addClip();
        }
        let from = |p: NSPoint, length: f64, angle: f64| {
            let a = (angle - TILT).to_radians();
            NSPoint::new(p.x + length * a.cos(), p.y + length * a.sin())
        };
        let center = NSPoint::new(9.0, 9.0);
        let (wide, narrow) = (from(center, 2.75, 90.0), from(center, 3.85, 270.0));
        let (right, left) = (-SIDE - TILT, 180.0 + SIDE - TILT);
        p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle(wide, 4.1, right, left);
        p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle(narrow, 3.0, left, right + 360.0);
        let copied = state == MenuIcon::Copied;
        if copied {
            NSColor::colorWithWhite_alpha(0.0, 0.4).set();
            p.fill();
            NSColor::blackColor().set();
        }
        let hinge = from(narrow, 3.0, -SIDE);
        let (length, swing) = if copied { (3.7, 32.0) } else { (4.0, 0.0) };
        p.lineToPoint(from(hinge, length, 90.0 - SIDE + swing));
        p.stroke();
    });
    image.setTemplate(true);
    image
}

/// Colors a view without drawing in it.
pub fn fill(view: &NSView, color: Option<&NSColor>, radius: f64) {
    view.setWantsLayer(true);
    let Some(layer) = view.layer() else { return };
    let color = color.map(NSColor::CGColor);
    // SAFETY: two properties of CALayer, with their types.
    unsafe {
        let _: () = msg_send![&*layer, setBackgroundColor: color.as_deref()];
        let _: () = msg_send![&*layer, setCornerRadius: radius];
    }
}

/// The edge of a view, inside it. No color, no edge.
pub fn outline(view: &NSView, color: Option<&NSColor>, width: f64) {
    let Some(layer) = view.layer() else { return };
    let color = color.map(NSColor::CGColor);
    // SAFETY: two properties of CALayer, with their types.
    unsafe {
        let _: () = msg_send![&*layer, setBorderColor: color.as_deref()];
        let _: () = msg_send![&*layer, setBorderWidth: if color.is_some() { width } else { 0.0 }];
    }
}

/// Colors what is selected, or takes its color away. With Increase Contrast it has an
/// edge too, as the buttons of macOS do.
pub fn fill_selected(view: &NSView, color: Option<&NSColor>, radius: f64) {
    let paint = StackBlock::new(|| {
        fill(view, color, radius);
        let edge = color.filter(|_| more_contrast()).map(|_| ink(0.85, 0.85));
        outline(view, edge.as_deref(), 1.0);
    });
    // Of the view, which knows first: right after a change the app still has the old one.
    view.effectiveAppearance().performAsCurrentDrawingAppearance(&paint);
}

/// A sample of a color, for the menus.
pub fn dot(tint: Tint) -> Retained<NSImage> {
    // Wider than the dot, or it would touch the name.
    drawn(NSSize::new(17.0, 12.0), move |_| {
        color(tint).set();
        NSBezierPath::bezierPathWithOvalInRect(rect(0.0, 0.0, 12.0, 12.0)).fill();
    })
}

/// A transparent color over the usual white and gray squares, this large. The
/// picture is a tile of four, whatever the view it fills.
fn checkered(color: Retained<NSColor>, side: f64) -> Retained<NSColor> {
    let tile = drawn(NSSize::new(2.0 * side, 2.0 * side), move |all| {
        NSColor::whiteColor().set();
        NSBezierPath::fillRect(all);
        NSColor::colorWithWhite_alpha(0.75, 1.0).set();
        NSBezierPath::fillRect(rect(0.0, 0.0, side, side));
        NSBezierPath::fillRect(rect(side, side, side, side));
        color.set();
        NSBezierPath::bezierPathWithRect(all).fill();
    });
    NSColor::colorWithPatternImage(&tile)
}

/// Stretchable mask giving a translucent window round corners.
pub fn corner_mask(radius: f64) -> Retained<NSImage> {
    let side = radius * 2.0 + 1.0;
    let image = drawn(NSSize::new(side, side), move |r| {
        NSColor::blackColor().set();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, radius, radius).fill();
    });
    image.setCapInsets(NSEdgeInsets { top: radius, left: radius, bottom: radius, right: radius });
    image
}

/// App icons carry versions up to 1024 pixels. Keep only the size on screen.
pub fn shrink(image: &NSImage, side: f64) -> Option<Retained<NSImage>> {
    redraw(image, side, rect(0.0, 0.0, side, side))
}

/// The pixels of the square that a tile shows, from the file of a picture. On any thread.
pub fn square_pixels(file: &[u8], side: f64) -> Option<Vec<u8>> {
    images::square(file, side, |size| fill_square(size, side))
}

/// A square image, from as many pixels as `redraw` would give it.
pub fn from_pixels(all: &[u8], side: f64) -> Option<Retained<NSImage>> {
    let bitmap = square_bitmap(side)?;
    let line = (side * 2.0) as usize * 4;
    if line == 0 || all.len() != line * (line / 4) {
        return None;
    }
    let row = bitmap.bytesPerRow() as usize;
    for (y, from) in all.chunks_exact(line).enumerate() {
        // SAFETY: the bitmap has this many rows of its own, each at least as long.
        unsafe { std::ptr::copy_nonoverlapping(from.as_ptr(), bitmap.bitmapData().add(y * row), line) };
    }
    Some(square_image(&bitmap, side))
}

/// The opposite: the pixels of an image made here, and its side.
pub fn pixels_of(image: &NSImage) -> Option<(Vec<u8>, f64)> {
    let bitmap = image.representations().firstObject()?.downcast::<NSBitmapImageRep>().ok()?;
    let (line, row) = (bitmap.pixelsWide() as usize * 4, bitmap.bytesPerRow() as usize);
    let line_at = |y: usize| {
        // SAFETY: the bitmap has this many rows, each at least as long.
        unsafe { std::slice::from_raw_parts(bitmap.bitmapData().add(y * row), line) }
    };
    Some(((0..bitmap.pixelsHigh() as usize).flat_map(line_at).copied().collect(), image.size().width))
}

/// Where a picture goes to fill a square, with its longer side out of it. Of a tall one,
/// such as a page, more is left out at the bottom than at the top. A tiny one, or a thin
/// strip, stays in the middle: with less than a pixel for each point, it would blur.
fn fill_square(picture: NSSize, side: f64) -> NSRect {
    let scale = (side / picture.width.min(picture.height).max(1.0)).min(1.0);
    let (width, height) = (picture.width * scale, picture.height * scale);
    let below = if height > side { 0.75 } else { 0.5 };
    rect((side - width) / 2.0, (side - height) * below, width, height)
}

/// A square image with only the pixels for the screen, and another one drawn on it.
fn redraw(image: &NSImage, side: f64, place: NSRect) -> Option<Retained<NSImage>> {
    let bitmap = square_bitmap(side)?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    context.setImageInterpolation(NSImageInterpolation::High);
    image.drawInRect(place);
    NSGraphicsContext::restoreGraphicsState_class();
    Some(square_image(&bitmap, side))
}

fn square_bitmap(side: f64) -> Option<Retained<NSBitmapImageRep>> {
    let pixels = (side * 2.0) as NSInteger;
    // SAFETY: a null plane pointer makes the bitmap allocate its own memory.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), pixels, pixels, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
        )
    }?;
    bitmap.setSize(NSSize::new(side, side));
    Some(bitmap)
}

fn square_image(bitmap: &NSBitmapImageRep, side: f64) -> Retained<NSImage> {
    let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(side, side));
    image.addRepresentation(bitmap);
    image
}

/// Where an app is, if it is installed.
pub fn app_path(id: &str) -> Option<String> {
    let url = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?;
    Some(url.path()?.to_string())
}

/// The icon of an app, if it is installed.
pub fn app_icon(id: &str, sizes: &Sizes) -> Option<Retained<NSImage>> {
    let path = NSString::from_str(&app_path(id)?);
    sizes.icon(&NSWorkspace::sharedWorkspace().iconForFile(&path), APP)
}

pub fn symbol(name: &str, description: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        Some(&NSString::from_str(description)),
    )
}

/// Menus have icons since macOS 26. Before, they would look out of place. Choices of the
/// same kind have none.
pub fn set_symbol(item: &NSMenuItem, name: &str) {
    if !name.is_empty() && available!(macos = 26.0) {
        item.setImage(symbol(name, &item.title().to_string()).as_deref());
    }
}

/// Shows at the right of an item the keys that do the same, written as in "⇧⌘C". They work
/// also while its menu is open.
pub fn set_keys(item: &NSMenuItem, keys: &str) {
    let key = keys.trim_start_matches(['⌃', '⌥', '⇧', '⌘']);
    let flags = [
        ('⌃', NSEventModifierFlags::Control),
        ('⌥', NSEventModifierFlags::Option),
        ('⇧', NSEventModifierFlags::Shift),
        ('⌘', NSEventModifierFlags::Command),
    ];
    let flags: NSEventModifierFlags = flags.iter().filter(|(c, _)| keys.contains(*c)).map(|(_, f)| *f).collect();
    let function = key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok());
    let key = match (key, function) {
        // Only the sign. In an open menu macOS looks for the item of a key before the one
        // that is highlighted, so with the real Return one could go to Delete, press it and
        // paste instead.
        ("↩", _) if flags.is_empty() => key.to_string(),
        ("↩", _) => "\r".into(),
        ("⇥", _) => "\t".into(),
        ("␣", _) => " ".into(),
        ("⌫", _) => "\u{8}".into(),
        ("⌦", _) => "\u{7f}".into(),
        ("⎋", _) => "\u{1b}".into(),
        ("↑", _) => "\u{F700}".into(),
        ("↓", _) => "\u{F701}".into(),
        ("←", _) => "\u{F702}".into(),
        ("→", _) => "\u{F703}".into(),
        (_, Some(n)) => char::from_u32(0xF703 + n).into_iter().collect(),
        _ => key.to_lowercase(),
    };
    // A key with no name is written with its number, which is no key.
    if key.chars().count() == 1 {
        // They already are the ones of this keyboard.
        item.setAllowsAutomaticKeyEquivalentLocalization(false);
        item.setKeyEquivalent(&NSString::from_str(&key));
        item.setKeyEquivalentModifierMask(flags);
    }
}

/// A symbol in the middle of a square, about half as large.
fn small_symbol(name: &str, side: f64, color: &NSColor) -> Option<Retained<NSImage>> {
    // SAFETY: AppKit font weight constant.
    let size =
        NSImageSymbolConfiguration::configurationWithPointSize_weight(0.56 * side, unsafe { NSFontWeightMedium });
    let look = size
        .configurationByApplyingConfiguration(&NSImageSymbolConfiguration::configurationWithHierarchicalColor(color));
    let symbol = symbol(name, "")?.imageWithSymbolConfiguration(&look)?;
    // The wide ones have to fit too.
    let (width, height) = (symbol.size().width, symbol.size().height);
    let scale = (0.72 * side / width.max(height)).min(1.0);
    let (width, height) = (width * scale, height * scale);
    redraw(&symbol, side, rect((side - width) / 2.0, (side - height) / 2.0, width, height))
}

// MARK: Text

/// Secondary text for use directly on glass. There the system color is blended
/// with the background and nearly disappears in dark mode.
pub fn soft_text() -> Retained<NSColor> {
    ink_or(0.65, 0.65, 0.85)
}

/// The small texts of the panel and of the preview: the titles of the sections, the second
/// line of a clip and the keys. The least that can be read on the glass, so that the titles
/// come first.
pub fn small_text() -> Retained<NSColor> {
    ink_or(0.55, 0.55, 0.85)
}

/// The title of a clip.
pub fn title_text() -> Retained<NSColor> {
    if more_contrast() { ink(1.0, 1.0) } else { NSColor::labelColor() }
}

/// The filter that hides nothing, when it is on, and its name. It is on nearly always, so
/// it leaves the color to the selected clip.
fn neutral() -> (Retained<NSColor>, Retained<NSColor>) {
    let over = |dark| if dark { NSColor::blackColor() } else { NSColor::whiteColor() };
    // On dark glass macOS lightens the black of the name, so white has to be nearly full.
    if more_contrast() { (ink(0.55, 0.85), dynamic((3, [0, 0]), over)) } else { (ink(0.30, 0.35), ink(0.85, 1.0)) }
}

fn is_dark(look: &NSAppearance) -> bool {
    // SAFETY: constants of AppKit.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    look.bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[light, dark])).is_some_and(|n| &*n == dark)
}

/// Black, as opaque as `light`, on light glass. White, as opaque as `dark`, on dark glass.
fn ink(light: f64, dark: f64) -> Retained<NSColor> {
    dynamic((0, [light.to_bits(), dark.to_bits()]), move |is_dark| {
        if is_dark { NSColor::colorWithWhite_alpha(1.0, dark) } else { NSColor::colorWithWhite_alpha(0.0, light) }
    })
}

/// The same, but `more` on both with Increase Contrast.
fn ink_or(light: f64, dark: f64, more: f64) -> Retained<NSColor> {
    if more_contrast() { ink(more, more) } else { ink(light, dark) }
}

/// Which color it is: its kind, and what sets it apart from the others of that kind.
type Shade = (u8, [u64; 2]);

thread_local! {
    /// The few colors in use, each made once. AppKit keeps the size of every text it has
    /// measured, with its color. A new color for each opening, even an equal one, would be
    /// another text to keep: about 20 KB every time.
    static SHADES: RefCell<Vec<(Shade, Retained<NSColor>)>> = const { RefCell::new(Vec::new()) };
}

/// A color that is chosen when it is drawn, knowing if that is on dark.
fn dynamic(shade: Shade, color: impl Fn(bool) -> Retained<NSColor> + 'static) -> Retained<NSColor> {
    let made = SHADES.with_borrow(|all| all.iter().find(|(s, _)| *s == shade).map(|(_, c)| c.clone()));
    made.unwrap_or_else(|| {
        let pick = RcBlock::new(move |look: NonNull<NSAppearance>| -> NonNull<NSColor> {
            // SAFETY: AppKit passes a valid appearance.
            let color = color(is_dark(unsafe { look.as_ref() }));
            NonNull::new(Retained::autorelease_ptr(color)).expect("a color is never null")
        });
        // SAFETY: the block returns an autoreleased color, as documented.
        let new = unsafe { NSColor::colorWithName_dynamicProvider(None, &pick) };
        SHADES.with_borrow_mut(|all| all.push((shade, new.clone())));
        new
    })
}

pub fn label(mtm: MainThreadMarker, s: &str, size: f64, color: &NSColor) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::from_str(s), mtm);
    l.setFont(Some(&NSFont::systemFontOfSize(size)));
    l.setTextColor(Some(color));
    l.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    l
}

/// How high a text comes out in a given width. Of a long one, only the beginning.
pub fn text_height(mtm: MainThreadMarker, s: &str, font: &NSFont, width: f64) -> f64 {
    let sample = NSString::from_str(text::prefix(s, 1500));
    let measure = NSTextField::wrappingLabelWithString(&sample, mtm);
    measure.setFont(Some(font));
    measure.sizeThatFits(NSSize::new(width, 10_000.0)).height + 4.0
}

/// What the usual keys do to a text, with Command. There is no Edit menu to do it
/// while another app is active. False for all the others.
pub fn edit_key(text: &NSTextView, key: &str, shift: bool) -> bool {
    let undo = || text.undoManager();
    // SAFETY: standard editing actions of NSText.
    unsafe {
        match (key, shift) {
            ("a", false) => text.setSelectedRange(NSRange::new(0, text.string().length())),
            ("c", false) => text.copy(None),
            ("v", _) => text.pasteAsPlainText(None),
            ("x", false) => text.cut(None),
            ("z", false) => undo().filter(|u| u.canUndo()).map_or((), |u| u.undo()),
            ("z", true) => undo().filter(|u| u.canRedo()).map_or((), |u| u.redo()),
            _ => return false,
        }
    }
    true
}

fn format_date(at: i64, date: NSDateFormatterStyle, time: NSDateFormatterStyle) -> String {
    let d = NSDate::dateWithTimeIntervalSince1970(at as f64 / 1000.0);
    let Some(locale) = strings::other_locale() else {
        return NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(&d, date, time).to_string();
    };
    let f = NSDateFormatter::new();
    f.setLocale(Some(&locale));
    f.setDateStyle(date);
    f.setTimeStyle(time);
    f.stringFromDate(&d).to_string()
}

/// The day alone, without the year if it is the one of `now`. macOS puts day and month
/// in the order of the language and the region.
fn format_day(at: i64, now: i64) -> String {
    let [day, today] = [at, now].map(|t| NSDate::dateWithTimeIntervalSince1970(t as f64 / 1000.0));
    let same_year =
        NSCalendar::currentCalendar().isDate_equalToDate_toUnitGranularity(&day, &today, NSCalendarUnit::Year);
    if !same_year {
        return format_date(at, NSDateFormatterStyle::MediumStyle, NSDateFormatterStyle::NoStyle);
    }
    let f = NSDateFormatter::new();
    if let Some(locale) = strings::other_locale() {
        f.setLocale(Some(&locale));
    }
    f.setLocalizedDateFormatFromTemplate(ns_string!("dMMM"));
    f.stringFromDate(&day).to_string()
}

/// Short and relative, for the list.
pub fn when(at: i64, now: i64) -> String {
    let minutes = (now - at) / 60_000;
    if minutes < 1 {
        tr().now.into()
    } else if minutes < 60 {
        (tr().minutes_ago)(minutes)
    } else if at >= system::day_start(now, 1) {
        time(at)
    } else {
        format_day(at, now)
    }
}

/// The time of the day, the way the Mac writes it.
pub fn time(at: i64) -> String {
    format_date(at, NSDateFormatterStyle::NoStyle, NSDateFormatterStyle::ShortStyle)
}

/// Complete, for the preview.
pub fn full_date(at: i64) -> String {
    format_date(at, NSDateFormatterStyle::MediumStyle, NSDateFormatterStyle::ShortStyle)
}

/// The day alone, always with its year.
pub fn date(at: i64) -> String {
    format_date(at, NSDateFormatterStyle::LongStyle, NSDateFormatterStyle::NoStyle)
}

/// Safe in file names, and the same year for every calendar of the Mac.
pub fn file_stamp(at: i64) -> String {
    let f = NSDateFormatter::new();
    f.setLocale(Some(&NSLocale::localeWithLocaleIdentifier(ns_string!("en_US_POSIX"))));
    f.setDateFormat(Some(ns_string!("yyyy-MM-dd HH.mm.ss")));
    f.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(at as f64 / 1000.0)).to_string()
}

/// Whether the region of the Mac writes 12/24 and not 24/12.
pub fn month_first() -> bool {
    let region = NSLocale::currentLocale();
    let day = NSDateFormatter::dateFormatFromTemplate_options_locale(ns_string!("dM"), 0, Some(&region));
    day.map(|f| f.to_string()).is_some_and(|f| f.find('M') < f.find('d'))
}

/// The way the search reads it on this Mac, such as "24/12".
pub fn short_day(at: i64) -> String {
    let stamp = file_stamp(at);
    let (month, day) = (&stamp[5..7], &stamp[8..10]);
    if month_first() { format!("{month}/{day}") } else { format!("{day}/{month}") }
}

/// The name of a clip, or else its own title.
pub fn clip_title(c: &Clip) -> String {
    c.name.clone().unwrap_or_else(|| own_title(c))
}

/// What a clip is called without a name.
pub fn own_title(c: &Clip) -> String {
    if let Some(lines) = c.hidden.as_ref().and_then(|h| h.secret.lines) {
        return (tr().text_with_key)(lines);
    }
    match (c.kind, c.size) {
        (Kind::Image, Some((w, h))) => format!("{} {w} × {h}", tr().image),
        (Kind::Image, None) => tr().image.into(),
        _ if c.title.is_empty() => tr().formatted_text.into(),
        _ => c.title.clone(),
    }
}

/// What a hidden clip is, and nothing of what is in it.
pub fn hidden_name(hidden: &Hidden) -> &'static str {
    match hidden.secret.sort {
        Sort::Key => tr().hidden_key,
        Sort::Card => tr().hidden_card,
    }
}

/// How long a hidden clip still has. The last minute is one too.
pub fn minutes_left(hidden: &Hidden) -> i64 {
    ((hidden.until - system::steady()).max(1) as u64).div_ceil(60_000) as i64
}

/// The line under the title. A narrow row cuts its end, so what helps least to
/// recognize a copy comes last.
pub fn clip_subtitle(c: &Clip, now: i64) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.extend(c.app_name.clone());
    if let Some(hidden) = &c.hidden {
        parts.push((tr().minutes_left)(minutes_left(hidden)));
        return parts.join(" · ");
    }
    parts.push(when(c.last_at, now));
    // For a link the site is already in the title.
    if c.kind != Kind::Link {
        parts.extend(c.source_url.as_deref().and_then(text::host).map(String::from));
    }
    if c.copies > 1 {
        parts.push((tr().copied_times)(c.copies));
    }
    parts.join(" · ")
}

/// A picture or a text that says nothing: VoiceOver goes past it. For macOS what one
/// finds there is the cell, not the view.
pub fn decorative(part: &NSControl) {
    if let Some(cell) = part.cell() {
        cell.setAccessibilityElement(false);
    }
}

// MARK: Icon buttons

/// Seconds. Coming is quicker than going, and a press shows at once.
const FADE_IN: f64 = 0.12;
const FADE_OUT: f64 = 0.2;

define_class!(
    // SAFETY: NSButtonCell may be subclassed and IconCell has no Drop.
    #[unsafe(super(NSButtonCell))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchIconCell"]
    struct IconCell;

    impl IconCell {
        /// The only place that hears of a press, also when the mouse leaves the
        /// button while it is down, or comes back.
        #[unsafe(method(highlight:withFrame:inView:))]
        fn highlight(&self, on: bool, frame: NSRect, view: &NSView) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), highlight: on, withFrame: frame, inView: view] };
            if let Some(b) = view.downcast_ref::<IconButton>() {
                b.restyle(if on { 0.0 } else { FADE_OUT });
            }
        }
    }
);

pub struct IconIvars {
    hovered: Cell<bool>,
    /// What it stands for is on, like the pause.
    active: Cell<bool>,
    /// Next to a text one writes.
    quiet: Cell<bool>,
}

define_class!(
    // SAFETY: NSButton may be subclassed and IconButton has no Drop.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchIconButton"]
    #[ivars = IconIvars]
    pub struct IconButton;

    unsafe impl NSObjectProtocol for IconButton {}

    impl IconButton {
        #[unsafe(method(cellClass))]
        fn cell_class() -> Option<&'static AnyClass> { Some(IconCell::class()) }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _: &NSEvent) { self.hover(true) }

        /// A panel that opens under the pointer hears of no one entering.
        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, _: &NSEvent) { self.hover(true) }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _: &NSEvent) { self.hover(false) }

        /// Nor does a button that goes away under it hear of an exit, or of the end
        /// of the press that sent it away.
        #[unsafe(method(viewDidHide))]
        fn did_hide(&self) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), viewDidHide] };
            self.ivars().hovered.set(false);
            self.restyle(0.0);
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), viewDidChangeEffectiveAppearance] };
            self.restyle(0.0);
        }
    }
);

impl IconButton {
    fn hover(&self, on: bool) {
        if self.ivars().hovered.replace(on) != on {
            self.restyle(if on { FADE_IN } else { FADE_OUT });
        }
    }

    /// Smaller and softer, for a button next to a text one writes.
    pub fn set_quiet(&self) {
        // SAFETY: AppKit font weight constant.
        let weight = unsafe { NSFontWeightMedium };
        self.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(13.0, weight)));
        self.ivars().quiet.set(true);
        self.restyle(0.0);
    }

    /// An open menu keeps the mouse for itself, so nobody tells that it has left.
    pub fn look_for_mouse(&self) {
        let at = self.window().map(|w| self.convertPoint_fromView(w.mouseLocationOutsideOfEventStream(), None));
        self.hover(at.is_some_and(|p| self.mouse_inRect(p, self.bounds())));
    }

    pub fn set_active(&self, on: bool) {
        self.ivars().active.set(on);
        self.restyle(0.0);
    }

    /// After a change of the colors, or of how strong they have to be.
    pub fn recolor(&self) {
        self.restyle(0.0)
    }

    /// The background is the color of the layer, as in the list. The icon keeps
    /// its color: it is the whole button that is less opaque at rest, so both fade
    /// together. One that is on has a color of its own, which gray would hide: there it
    /// swaps colors with the background, and at once, or halfway they would be alike.
    fn restyle(&self, seconds: f64) {
        let v = self.ivars();
        let (pressed, hovered) = (self.isHighlighted() && !self.isHidden(), v.hovered.get());
        let (more, active, tint) = (more_contrast(), v.active.get(), app().look().tint);
        let (lit, down) = if more { (0.2, 0.35) } else { (0.1, 0.2) };
        let back = if pressed {
            down
        } else if hovered {
            lit
        } else {
            0.0
        };
        let (back, icon) = match (active, pressed || hovered) {
            (true, true) => (color(tint), color_over(tint)),
            (true, false) => (ink(0.0, 0.0), color(tint)),
            (false, _) if v.quiet.get() => (ink(back, back), soft_text()),
            // On glass, white has to be stronger than black to stand out as much.
            (false, _) => (ink(back, back), ink(0.9, 1.0)),
        };
        self.setContentTintColor(Some(&icon));
        let opacity = if pressed || hovered || more || active { 1.0 } else { 0.85 };
        fade(self, if active { 0.0 } else { seconds }, || {
            let paint = StackBlock::new(|| fill(self, Some(&back), 7.0));
            self.effectiveAppearance().performAsCurrentDrawingAppearance(&paint);
            self.setAlphaValue(opacity);
        });
    }
}

/// Seconds that a row takes to leave, to arrive or to move within sight, and that something
/// nobody asked for takes to appear. All that a key does besides is there at once.
pub const MOVE: f64 = 0.16;
pub const APPEAR: f64 = 0.10;

/// None with Reduce Motion.
pub fn allowed(seconds: f64) -> f64 {
    let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    if still { 0.0 } else { seconds }
}

/// Whatever AppKit animates in here takes this long, fast at first, like the picture that
/// grows in the preview.
pub fn animate(seconds: f64, change: impl FnOnce()) {
    NSAnimationContext::beginGrouping();
    let context = NSAnimationContext::currentContext();
    context.setDuration(seconds);
    // SAFETY: this method takes four floats and gives an object of its class, and the
    // context takes one.
    unsafe {
        let curve: Option<&AnyObject> = MessageReceiver::send_message(
            class!(CAMediaTimingFunction),
            sel!(functionWithControlPoints::::),
            (0.215_f32, 0.61_f32, 0.355_f32, 1.0_f32),
        );
        let _: () = msg_send![&*context, setTimingFunction: curve];
    }
    change();
    NSAnimationContext::endGrouping();
}

/// Changes how a view looks, a little at a time. At once with Reduce Motion.
fn fade(view: &NSView, seconds: f64, change: impl FnOnce()) {
    let seconds = allowed(seconds);
    if let Some(layer) = view.layer().filter(|_| seconds == 0.0) {
        // SAFETY: stops the fades under way, or they would go on over the new look.
        let _: () = unsafe { msg_send![&*layer, removeAllAnimations] };
    }
    NSAnimationContext::beginGrouping();
    let context = NSAnimationContext::currentContext();
    context.setDuration(seconds);
    context.setAllowsImplicitAnimation(seconds > 0.0);
    change();
    NSAnimationContext::endGrouping();
}

/// An icon with no border, which lights up under the mouse.
pub fn icon_button(
    mtm: MainThreadMarker,
    name: &str,
    tip: &str,
    target: &AnyObject,
    action: Sel,
) -> Retained<IconButton> {
    let this = IconButton::alloc(mtm).set_ivars(IconIvars {
        hovered: Cell::new(false),
        active: Cell::new(false),
        quiet: Cell::new(false),
    });
    // SAFETY: NSView's designated initializer.
    let b: Retained<IconButton> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 26.0, 26.0)] };
    b.setButtonType(NSButtonType::MomentaryPushIn);
    b.setBordered(false);
    b.setImagePosition(NSCellImagePosition::ImageOnly);
    // SAFETY: AppKit font weight constant.
    let weight = unsafe { NSFontWeightMedium };
    b.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(14.0, weight)));
    b.setImage(symbol(name, tip).as_deref());
    b.setToolTip(Some(&NSString::from_str(tip)));
    // SAFETY: callers pass an action their target implements.
    unsafe {
        b.setTarget(Some(target));
        b.setAction(Some(action));
    }
    track(&b, &b);
    b.set_active(false);
    b
}

// MARK: Filters

pub struct FilterIvars {
    /// It hides nothing.
    all: bool,
    on: Cell<bool>,
}

define_class!(
    // SAFETY: NSButton may be subclassed and FilterButton has no Drop.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchFilterButton"]
    #[ivars = FilterIvars]
    /// One of the filters. AppKit draws those that are off. The one that is on would come
    /// out two points taller than them, and only with the accent color of the Mac.
    pub struct FilterButton;

    unsafe impl NSObjectProtocol for FilterButton {}

    impl FilterButton {
        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), viewDidChangeEffectiveAppearance] };
            self.recolor();
        }
    }
);

impl FilterButton {
    pub fn new(mtm: MainThreadMarker, name: &str, all: bool, target: &AnyObject, action: Sel) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(FilterIvars { all, on: Cell::new(false) });
        // SAFETY: NSView's designated initializer.
        let b: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        b.setTitle(&NSString::from_str(name));
        // SAFETY: callers pass an action their target implements.
        unsafe {
            b.setTarget(Some(target));
            b.setAction(Some(action));
        }
        b.setButtonType(NSButtonType::PushOnPushOff);
        b.setBezelStyle(NSBezelStyle::AccessoryBar);
        b
    }

    pub fn turn(&self, on: bool) {
        self.ivars().on.set(on);
        self.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
        self.recolor();
    }

    /// It has the color of the selected clip, unless it hides nothing.
    pub fn recolor(&self) {
        let (tint, on) = (app().look().tint, self.ivars().on.get());
        let (back, name) = if self.ivars().all { neutral() } else { (color(tint), color_over(tint)) };
        fill_selected(self, on.then_some(&*back), 6.0);
        self.setBordered(!on);
        self.setContentTintColor(on.then_some(&*name));
    }
}

// MARK: Search field

/// How much the calendar takes at the end of the search, and the clear button before it.
const CALENDAR: f64 = 36.0;
const CLEAR: f64 = 22.0;

define_class!(
    // SAFETY: NSSearchFieldCell may be subclassed and SearchCell has no Drop.
    #[unsafe(super(NSSearchFieldCell))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchSearchCell"]
    /// Puts the parts of a search field on the lines of the list. It keeps nothing of its
    /// own: AppKit makes it, and copies it.
    struct SearchCell;

    impl SearchCell {
        #[unsafe(method(searchButtonRectForBounds:))]
        fn glass(&self, bounds: NSRect) -> NSRect {
            rect(bounds.origin.x + Sizes::LEFT, bounds.origin.y, 14.0, bounds.size.height)
        }

        /// As wide with a text as without: the clear button would push it while one types.
        /// Asking macOS for its height would not end: it asks the field, which asks here.
        #[unsafe(method(searchTextRectForBounds:))]
        fn text(&self, bounds: NSRect) -> NSRect {
            const HEIGHT: f64 = 16.0;
            // SAFETY: asked and used at once, while the field is there.
            let field = unsafe { self.controlView() }.and_then(|v| v.downcast::<SearchField>().ok());
            let x = field.map_or(Sizes::LEFT, |f| f.ivars().text);
            let room = (bounds.size.width - x - CLEAR - CALENDAR).max(0.0);
            rect(bounds.origin.x + x, bounds.mid().y - HEIGHT / 2.0, room, HEIGHT)
        }

        #[unsafe(method(cancelButtonRectForBounds:))]
        fn clear(&self, bounds: NSRect) -> NSRect {
            rect(bounds.max().x - CALENDAR - CLEAR, bounds.origin.y, CLEAR, bounds.size.height)
        }
    }
);

pub struct SearchIvars {
    /// Where the text goes, from the left side.
    text: f64,
}

define_class!(
    // SAFETY: NSSearchField may be subclassed and SearchField has no Drop.
    #[unsafe(super(NSSearchField))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchSearchField"]
    #[ivars = SearchIvars]
    /// The one of macOS, with its parts in line with the list and room for a button at the end.
    pub struct SearchField;

    impl SearchField {
        #[unsafe(method(cellClass))]
        fn cell_class() -> Option<&'static AnyClass> { Some(SearchCell::class()) }

        // macOS 15 asks these and not the cell, to draw the magnifying glass and whenever it
        // lays out the field again. The text would go back to its usual place, over the
        // clear button.
        #[unsafe(method(searchButtonBounds))]
        fn glass(&self) -> NSRect { self.part(|cell, all| cell.searchButtonRectForBounds(all)) }

        #[unsafe(method(searchTextBounds))]
        fn text(&self) -> NSRect { self.part(|cell, all| cell.searchTextRectForBounds(all)) }

        #[unsafe(method(cancelButtonBounds))]
        fn clear(&self) -> NSRect { self.part(|cell, all| cell.cancelButtonRectForBounds(all)) }
    }
);

impl SearchField {
    fn part(&self, place: impl Fn(&NSSearchFieldCell, NSRect) -> NSRect) -> NSRect {
        let cell = self.cell().and_then(|c| c.downcast::<NSSearchFieldCell>().ok());
        cell.map_or(NSRect::ZERO, |c| place(&c, self.bounds()))
    }

    pub fn new(mtm: MainThreadMarker, sizes: &Sizes) -> Retained<SearchField> {
        let this = Self::alloc(mtm).set_ivars(SearchIvars { text: sizes.text() });
        // SAFETY: NSView's designated initializer.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

// MARK: Tiles

/// The color that a clip is the code of.
pub fn clip_color(c: &Clip) -> Option<[u8; 4]> {
    text::color(&c.title).filter(|_| c.kind == Kind::Text)
}

/// The identifier of an app, or a type of file.
#[derive(Clone, Debug)]
pub enum IconOf {
    App(String),
    File(String),
}

/// What comes before the text of a clip.
pub enum Front {
    /// Of an app or of a file. It has a shape of its own.
    Icon(Retained<NSImage>),
    /// The name of a symbol, for a clip without an icon.
    Symbol(&'static str),
    Picture(Retained<NSImage>),
    /// A whole picture, with nothing behind it. The size of the view decides how round its
    /// corners are.
    Preview(Retained<NSImage>),
    /// Red, green, blue and how opaque it is.
    Color([u8; 4]),
}

impl Front {
    /// The icon of a clip, or a symbol where there is none: another device does not say
    /// which app it was, and an app may be gone.
    pub fn of(clip: &Clip, icon: Option<Retained<NSImage>>) -> Front {
        if let Some(hidden) = &clip.hidden {
            return Front::Symbol(if hidden.secret.sort == Sort::Card { "creditcard" } else { "key" });
        }
        icon.map_or_else(|| Front::Symbol(Front::missing(clip)), Front::Icon)
    }

    /// The symbol of a clip whose icon is not there.
    pub fn missing(clip: &Clip) -> &'static str {
        let elsewhere = clip.app_name.as_deref().is_some_and(strings::is_another_device);
        if elsewhere { "laptopcomputer.and.iphone" } else { "app.dashed" }
    }
}

pub struct TileIvars {
    front: RefCell<Front>,
    /// Of its corners.
    radius: f64,
    /// On a selected row.
    selected: Cell<bool>,
}

define_class!(
    // SAFETY: NSView may be subclassed and Tile has no Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchTile"]
    #[ivars = TileIvars]
    /// Shows a color, a picture or a symbol.
    pub struct Tile;

    unsafe impl NSObjectProtocol for Tile {}

    impl Tile {
        /// It is part of a clip, and only the empty spots of the panel move it.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves_window(&self) -> bool { false }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool { true }

        /// A picture that grows gets rounder, and the layer is not updated for that.
        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: the same method of the superclass, and a property of CALayer.
            unsafe {
                let _: () = msg_send![super(self), setFrameSize: size];
                if let Some(layer) = self.layer() {
                    let _: () = msg_send![&*layer, setCornerRadius: self.radius()];
                }
            }
        }

        /// All of it belongs to the layer: the color behind, the picture and a thin edge.
        /// Without that, white would be lost on a light panel, black on a dark one, and any
        /// color on a selection like it.
        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let v = self.ivars();
            let Some(layer) = self.layer() else { return };
            let paint = StackBlock::new(|| {
                let over = v.selected.get().then(|| color_over(app().look().tint));
                // This much of the color of the text on a selected row, and of black or
                // white on the others.
                let shade = |selected: f64, light: f64, dark: f64| match &over {
                    Some(over) => over.colorWithAlphaComponent(selected),
                    None => ink(light, dark),
                };
                let side = self.frame().size.height;
                let thin = |selected, light, dark| {
                    if more_contrast() { shade(1.0, 0.6, 0.7) } else { shade(selected, light, dark) }
                };
                let symbol = if more_contrast() { shade(1.0, 0.85, 0.85) } else { shade(1.0, 0.6, 0.75) };
                // Around a symbol, or a small picture, and through a transparent one.
                let quiet = shade(0.2, 0.08, 0.14);
                let (picture, back, edge) = match &*v.front.borrow() {
                    Front::Color(color) => {
                        let [r, g, b, a] = color.map(|c| f64::from(c) / 255.0);
                        let color = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, a);
                        let color = if a < 1.0 { checkered(color, side / 4.0) } else { color };
                        (None, color, thin(1.0, 0.3, 0.45))
                    }
                    Front::Picture(picture) => (Some(picture.clone()), quiet, thin(0.35, 0.12, 0.2)),
                    Front::Preview(picture) => (Some(picture.clone()), NSColor::clearColor(), thin(0.35, 0.12, 0.2)),
                    Front::Symbol(name) => (small_symbol(name, side, &symbol), quiet, NSColor::clearColor()),
                    // It is somewhere else, and the tile is hidden.
                    Front::Icon(_) => return,
                };
                fill(self, Some(&back), self.radius());
                let pixel = self.convertSizeFromBacking(NSSize::new(1.0, 1.0)).width;
                outline(self, Some(&edge), pixel);
                // SAFETY: a property of CALayer, whose contents can be an image of AppKit.
                let _: () = unsafe { msg_send![&*layer, setContents: picture.as_deref()] };
            });
            self.effectiveAppearance().performAsCurrentDrawingAppearance(&paint);
        }
    }
);

impl Tile {
    pub fn new(mtm: MainThreadMarker, radius: f64) -> Retained<Tile> {
        let ivars = TileIvars { front: RefCell::new(Front::Color([0; 4])), radius, selected: Cell::new(false) };
        // SAFETY: NSView's designated initializer.
        let this: Retained<Tile> =
            unsafe { msg_send![super(Self::alloc(mtm).set_ivars(ivars)), initWithFrame: NSRect::ZERO] };
        this.setWantsLayer(true);
        if let Some(layer) = this.layer() {
            // SAFETY: two properties of CALayer, with their types.
            unsafe {
                let _: () = msg_send![&*layer, setMasksToBounds: true];
                let _: () = msg_send![&*layer, setCornerCurve: ns_string!("continuous")];
            }
        }
        this
    }

    /// Less round for a small picture: an icon would become a circle, and a strip a pill.
    fn radius(&self) -> f64 {
        let (size, most) = (self.frame().size, self.ivars().radius);
        let whole = matches!(&*self.ivars().front.borrow(), Front::Preview(_));
        if whole { (size.width.min(size.height) / 8.0).min(most) } else { most }
    }

    pub fn show(&self, front: Front) {
        self.ivars().front.replace(front);
        self.setNeedsDisplay(true);
    }

    /// Lets go of the picture, also of what was drawn: nothing draws a hidden view again.
    fn empty(&self) {
        self.show(Front::Color([0; 4]));
        let Some(layer) = self.layer() else { return };
        // SAFETY: a property of CALayer, which is an object or nothing.
        unsafe {
            let drawn: Option<Retained<AnyObject>> = msg_send![&*layer, contents];
            if drawn.is_some() {
                let _: () = msg_send![&*layer, setContents: None::<&AnyObject>];
            }
        }
    }

    fn select(&self, on: bool) {
        self.ivars().selected.set(on);
        self.setNeedsDisplay(true);
    }

    /// Of the preview it shows.
    #[cfg(feature = "self-test")]
    pub fn pixels(&self) -> Option<(isize, isize)> {
        let Front::Preview(image) = &*self.ivars().front.borrow() else { return None };
        image.representations().iter().map(|r| (r.pixelsWide(), r.pixelsHigh())).max()
    }

    #[cfg(feature = "self-test")]
    pub fn picture(&self) -> Option<Retained<NSImage>> {
        if let Front::Preview(picture) = &*self.ivars().front.borrow() { Some(picture.clone()) } else { None }
    }

    #[cfg(feature = "self-test")]
    pub fn symbol(&self) -> Option<&'static str> {
        if let Front::Symbol(name) = &*self.ivars().front.borrow() { Some(name) } else { None }
    }
}

// MARK: List

/// The most that one part of a row can draw, in square points. Beyond 384 × 384
/// pixels macOS turns to the GPU: 70 MB more while the panel is open.
const MAX_DRAWN: f64 = 36_000.0;

pub struct CellIvars {
    sizes: Sizes,
    /// The clip on show, all that was known of it, and the minutes its second line depends on.
    id: Cell<i64>,
    shown: RefCell<Option<(Clip, [i64; 2])>>,
    /// It has a time to live, which its second line says.
    expires: Cell<bool>,
    /// Its place in the list, for the first nine.
    nth: Cell<Option<usize>>,
    /// Return would use it, and says so in place of the number.
    next: Cell<bool>,
    /// Its place among the chosen clips, which takes the room of the other one.
    order: Cell<Option<usize>>,
    /// Of an app or of a file. Without one there is the tile. No row needs all of its parts:
    /// these, the marks and the badge are made for the first clip that has them.
    icon: OnceCell<Retained<NSImageView>>,
    /// When its icon was drawn: `icons::look`.
    look: Cell<u32>,
    /// As the row says it. By now the clip may have another one, if it was copied again while
    /// a name is being written.
    icon_of: RefCell<Option<(IconOf, &'static str)>>,
    tile: OnceCell<Retained<Tile>>,
    title: Retained<NSTextField>,
    /// The words of the search in the title, in UTF-16 units.
    found: RefCell<Vec<Range<usize>>>,
    /// The colors behind them.
    marks: OnceCell<Retained<Flipped>>,
    subtitle: Retained<NSTextField>,
    /// Behind the number of a chosen clip.
    badge: OnceCell<Retained<NSView>>,
    key: Retained<NSTextField>,
    /// Around what is selected, with Increase Contrast.
    edge: Retained<NSView>,
}

define_class!(
    // SAFETY: NSTableCellView may be subclassed and ClipCell has no Drop.
    #[unsafe(super(NSTableCellView))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchCell"]
    #[ivars = CellIvars]
    pub struct ClipCell;

    unsafe impl NSObjectProtocol for ClipCell {}

    impl ClipCell {
        #[unsafe(method(setBackgroundStyle:))]
        fn set_background_style(&self, style: NSBackgroundStyle) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), setBackgroundStyle: style] };
            self.recolor();
        }

        /// The selection is the color of a layer. Drawing it would take a bitmap as
        /// large as the row, and in a wide panel that is more than `MAX_DRAWN`.
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool { true }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let (selected, tint) = (self.backgroundStyle() == NSBackgroundStyle::Emphasized, app().look().tint);
            let paint = StackBlock::new(|| {
                fill(self, selected.then(|| color(tint)).as_deref(), 7.0);
                self.round_ends(selected);
                if self.ivars().order.get().is_some() {
                    let badge = self.badge();
                    fill(badge, Some(&color_over(tint)), badge.frame().size.height / 2.0);
                }
                if let Some(marks) = self.ivars().marks.get().map(|m| m.subviews()).filter(|m| !m.is_empty()) {
                    let mark = color_behind(tint, selected);
                    marks.iter().for_each(|m| fill(&m, Some(&mark), 3.0));
                }
            });
            NSApplication::sharedApplication(self.mtm()).effectiveAppearance().performAsCurrentDrawingAppearance(&paint);
        }

        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews(&self, _: NSSize) { self.arrange() }

        // For those who explore the list with VoiceOver, one row at a time. macOS
        // asks only then, so nothing is prepared for the others.
        #[unsafe(method_id(accessibilityLabel))]
        fn spoken(&self) -> Option<Retained<NSString>> {
            self.words().map(|s| NSString::from_str(&s))
        }

        /// The label has it all: no stop at the icon and at each text.
        #[unsafe(method_id(accessibilityChildren))]
        fn spoken_parts(&self) -> Option<Retained<NSArray>> { Some(NSArray::new()) }

        #[unsafe(method_id(accessibilityCustomActions))]
        fn spoken_actions(&self) -> Option<Retained<NSArray<NSAccessibilityCustomAction>>> {
            app().with_panel(|p| p.spoken_actions(self.ivars().id.get()))
        }

        /// The same as a click.
        #[unsafe(method(accessibilityPerformPress))]
        fn pressed(&self) -> bool { app().with_panel(|p| p.press(self.ivars().id.get())) == Some(true) }
    }
);

fn title_font(sizes: &Sizes) -> Retained<NSFont> {
    // SAFETY: AppKit font weight constant.
    NSFont::systemFontOfSize_weight(13.0 * sizes.scale, unsafe { NSFontWeightMedium })
}

impl ClipCell {
    pub fn new(mtm: MainThreadMarker, sizes: Sizes) -> Retained<ClipCell> {
        #[cfg(feature = "self-test")]
        crate::selftest::CELLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let title = label(mtm, "", 0.0, &title_text());
        title.setFont(Some(&title_font(&sizes)));
        if sizes.lines > 2 {
            title.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
            title.setMaximumNumberOfLines(2);
            if let Some(cell) = title.cell() {
                cell.setTruncatesLastVisibleLine(true);
            }
        }
        let subtitle = label(mtm, "", 11.0 * sizes.scale, &small_text());
        subtitle.setHidden(sizes.lines == 1);
        let key = label(mtm, "", 11.0 * sizes.scale, &small_text());
        let this = Self::alloc(mtm).set_ivars(CellIvars {
            sizes,
            id: Cell::new(0),
            shown: RefCell::default(),
            expires: Cell::new(false),
            nth: Cell::new(None),
            next: Cell::new(false),
            order: Cell::new(None),
            icon: OnceCell::new(),
            look: Cell::default(),
            icon_of: RefCell::default(),
            tile: OnceCell::new(),
            title,
            found: RefCell::default(),
            marks: OnceCell::new(),
            subtitle,
            badge: OnceCell::new(),
            key,
            edge: NSView::new(mtm),
        });
        // SAFETY: NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 100.0, sizes.row)] };
        let v = this.ivars();
        for part in [&*v.edge, &v.title, &v.subtitle, &v.key] {
            this.addSubview(part);
        }
        this
    }

    fn icon(&self) -> &NSImageView {
        self.ivars().icon.get_or_init(|| {
            let (icon, around) = (NSImageView::new(self.mtm()), -self.ivars().sizes.shadow());
            icon.setImageScaling(NSImageScaling::ScaleNone);
            icon.setFrame(NSInsetRect(self.front(), around, around));
            self.put_behind(&icon, &self.ivars().title);
            icon
        })
    }

    fn tile(&self) -> &Tile {
        self.ivars().tile.get_or_init(|| {
            let tile = Tile::new(self.mtm(), CORNERS * self.ivars().sizes.tile);
            tile.setFrame(self.front());
            tile.select(self.backgroundStyle() == NSBackgroundStyle::Emphasized);
            self.put_behind(&tile, &self.ivars().title);
            tile
        })
    }

    fn marks(&self) -> &Flipped {
        self.ivars().marks.get_or_init(|| {
            let marks = Flipped::new(self.mtm(), NSRect::ZERO);
            self.put_behind(&marks, &self.ivars().title);
            marks
        })
    }

    fn badge(&self) -> &NSView {
        self.ivars().badge.get_or_init(|| {
            let badge = NSView::new(self.mtm());
            self.put_behind(&badge, &self.ivars().key);
            badge
        })
    }

    fn put_behind(&self, part: &NSView, other: &NSView) {
        self.addSubview_positioned_relativeTo(part, NSWindowOrderingMode::Below, Some(other));
    }

    /// Where what comes before the text is, whatever the width.
    fn front(&self) -> NSRect {
        let s = &self.ivars().sizes;
        rect(Sizes::LEFT, ((s.row - s.tile) / 2.0).floor(), s.tile, s.tile)
    }

    /// What the arrows read, and the keys that use the clip.
    fn words(&self) -> Option<String> {
        let clip = voice::describe(self.ivars().id.get())?;
        Some(match self.ivars().nth.get() {
            Some(nth) => format!("{clip}, ⌘{nth}"),
            None => clip,
        })
    }

    /// After a change of the colors, or of how strong they have to be.
    pub fn recolor(&self) {
        let v = self.ivars();
        let selected = self.backgroundStyle() == NSBackgroundStyle::Emphasized;
        if selected {
            let on = color_over(app().look().tint);
            v.title.setTextColor(Some(&on));
            v.subtitle.setTextColor(Some(&on));
        } else {
            v.title.setTextColor(Some(&title_text()));
            v.subtitle.setTextColor(Some(&small_text()));
        }
        self.color_key();
        if let Some(tile) = v.tile.get() {
            tile.select(selected);
        }
    }

    /// Whether this very clip is on show already, and nothing about it has changed. An icon
    /// changes with the look, also in a row that was out of sight by then.
    pub fn shows(&self, clip: &Clip) -> bool {
        let v = self.ivars();
        let old = v.icon_of.borrow().is_some() && v.look.get() != icons::look();
        !old && v.shown.borrow().as_ref().is_some_and(|(shown, _)| shown == clip)
    }

    /// Writes only what is not there yet, because the row may already be about this clip.
    /// `front` is for another one, and a color takes its place.
    pub fn show(&self, width: f64, clip: Clip, front: Option<Front>, words: &[String], now: i64) {
        let v = self.ivars();
        v.id.set(clip.id);
        v.expires.set(clip.hidden.is_some());
        if let Some(front) = front {
            self.set_front(clip_color(&clip).map_or(front, Front::Color));
        }
        // The time of the day, for the days, and how long ago it was.
        let minutes = [now / 60_000, (now - clip.last_at) / 60_000];
        let same = clip.hidden.is_none() && v.shown.borrow().as_ref().is_some_and(|(c, m)| *c == clip && *m == minutes);
        let title = clip_title(&clip);
        let marked = v.found.replace(text::find(&title, words));
        let mut other = false;
        if !same {
            let title = NSString::from_str(&title);
            other = v.title.stringValue() != title;
            if other {
                v.title.setStringValue(&title);
            }
            let subtitle = NSString::from_str(&clip_subtitle(&clip, now));
            if v.subtitle.stringValue() != subtitle {
                v.subtitle.setStringValue(&subtitle);
            }
            v.shown.replace(Some((clip, minutes)));
        }
        if self.frame().size.width != width {
            // Which puts every part in its place.
            self.setFrameSize(NSSize::new(width, v.sizes.row));
        } else if other {
            self.arrange();
        } else if marked != *v.found.borrow() {
            self.place_marks();
        }
    }

    fn set_front(&self, front: Front) {
        if let Front::Icon(icon) = &front {
            self.icon().setImage(Some(icon));
            self.icon().setHidden(false);
            self.leave_tile();
        } else {
            self.tile().show(front);
            self.tile().setHidden(false);
            self.leave_icon();
        }
    }

    /// The icon as the Mac looks now, or the symbol in its place.
    pub fn renew_icon(&self, front: Front) {
        self.set_front(front);
        self.ivars().look.set(icons::look());
    }

    /// What the icon here is of, and the symbol for when there is none.
    pub fn icon_of(&self) -> Option<(IconOf, &'static str)> {
        self.ivars().icon_of.borrow().clone()
    }

    /// Nothing for a picture, a color or a hidden clip, which have no icon to renew.
    pub fn set_icon_of(&self, of: Option<(IconOf, &'static str)>) {
        self.ivars().icon_of.replace(of);
        self.ivars().look.set(icons::look());
    }

    fn leave_icon(&self) {
        if let Some(icon) = self.ivars().icon.get() {
            icon.setImage(None);
            icon.setHidden(true);
        }
    }

    /// Hides it, and keeps nothing of what it had.
    fn leave_tile(&self) {
        if let Some(tile) = self.ivars().tile.get().filter(|t| !t.isHidden()) {
            tile.setHidden(true);
            tile.empty();
        }
    }

    /// Nothing of the clip that was here stays, also for VoiceOver.
    pub fn empty(&self) {
        let v = self.ivars();
        v.id.set(0);
        v.expires.set(false);
        self.leave_icon();
        self.set_icon_of(None);
        self.leave_tile();
        v.subtitle.setStringValue(ns_string!(""));
        self.set_nth(None);
        self.set_order(None);
        self.set_next(false);
        self.make_room();
    }

    /// Writes how long a hidden clip still has. The rest of the row stays as it is.
    pub fn count_down(&self) {
        let v = self.ivars();
        if !v.expires.get() {
            return;
        }
        let Some(clip) = app().store().clip(v.id.get()).ok().flatten() else { return };
        let now = NSString::from_str(&clip_subtitle(&clip, system::now()));
        if v.subtitle.stringValue() != now {
            v.subtitle.setStringValue(&now);
        }
    }

    /// Selected rows that touch are one block: only its ends have round corners. With
    /// Increase Contrast it has an edge too, which goes on beyond a row that has another
    /// one next to it, and is cut there.
    fn round_ends(&self, selected: bool) {
        // SAFETY: asked and used at once, while the row is there.
        let row = unsafe { self.superview() }.and_then(|v| v.downcast::<ClipRow>().ok());
        let (above, below) = row.map_or((false, false), |r| (r.isPreviousRowSelected(), r.isNextRowSelected()));
        // As CALayer numbers them: two at the bottom, then two at the top.
        let corners: usize = if below { 0 } else { 0b0011 } | if above { 0 } else { 0b1100 };
        if let Some(layer) = self.layer() {
            // SAFETY: a property of CALayer, with its type.
            let _: () = unsafe { msg_send![&*layer, setMaskedCorners: corners] };
        }
        let (edge, more, mut all) = (&self.ivars().edge, selected && more_contrast(), self.bounds());
        self.setClipsToBounds(more);
        edge.setHidden(!more);
        if more {
            let (over, under) = (if above { 14.0 } else { 0.0 }, if below { 14.0 } else { 0.0 });
            all.origin.y -= under;
            all.size.height += over + under;
            edge.setFrame(all);
            fill(edge, None, 7.0);
            outline(edge, Some(&ink(0.85, 0.85)), 1.0);
        }
    }

    /// Takes the title away until the clip is shown again, and says where its first
    /// line was.
    pub fn make_room(&self) -> NSRect {
        // The marks of a search are places in the title, and go with it.
        self.ivars().found.take();
        self.ivars().shown.take();
        self.ivars().title.setStringValue(ns_string!(""));
        self.arrange();
        self.ivars().title.frame()
    }

    /// The clip has another place in the list, now that something else has changed there.
    pub fn set_nth(&self, nth: Option<usize>) {
        if self.ivars().nth.replace(nth) != nth {
            self.write_key();
        }
    }

    /// Shows the place of the clip among the chosen ones, if it is one of them.
    pub fn set_order(&self, order: Option<usize>) {
        if self.ivars().order.replace(order) != order {
            self.write_key();
            self.arrange();
        }
    }

    /// Whether this is the clip that Return would use without being selected.
    pub fn set_next(&self, next: bool) {
        if self.ivars().next.replace(next) != next {
            self.write_key();
        }
    }

    fn write_key(&self) {
        let v = self.ivars();
        let text = match (v.order.get(), v.nth.get()) {
            (Some(order), _) => order.to_string(),
            (None, _) if v.next.get() => "↩".into(),
            (None, Some(nth)) => format!("⌘{nth}"),
            (None, None) => String::new(),
        };
        v.key.setStringValue(&NSString::from_str(&text));
        let chosen = v.order.get().is_some();
        v.key.setAlignment(if chosen { NSTextAlignment::Center } else { NSTextAlignment::Right });
        if chosen || v.badge.get().is_some() {
            self.badge().setHidden(!chosen);
        }
        self.color_key();
    }

    /// The number of a chosen clip has the colors of its row, swapped.
    fn color_key(&self) {
        let v = self.ivars();
        let tint = app().look().tint;
        let color = if v.order.get().is_some() {
            color(tint)
        } else if self.backgroundStyle() == NSBackgroundStyle::Emphasized {
            color_over(tint)
        } else {
            small_text()
        };
        v.key.setTextColor(Some(&color));
        self.setNeedsDisplay(true);
    }

    /// Colored layers behind the title, which is drawn as always. With a background
    /// in the text itself, macOS gives all of it another shade and four times the
    /// memory.
    fn place_marks(&self) {
        let v = self.ivars();
        let found = v.found.borrow();
        if found.is_empty() {
            return v.marks.get().map_or((), |m| m.setSubviews(&NSArray::new()));
        }
        let marks = self.marks();
        marks.setFrame(v.title.frame());
        let there = marks.subviews();
        let mut there = there.iter();
        for r in places(&v.title, &found) {
            // A little wider than the word, and apart from the one on the next line.
            let r = NSInsetRect(r, -1.0, 0.5);
            match there.next() {
                Some(mark) => mark.setFrame(r),
                None => marks.addSubview(&Flipped::new(self.mtm(), r)),
            }
        }
        there.for_each(|mark| mark.removeFromSuperview());
        // They take their color together with the row.
        self.setNeedsDisplay(true);
    }

    /// Puts every part in its place, whatever the width.
    fn arrange(&self) {
        let v = self.ivars();
        let (s, width) = (&v.sizes, self.frame().size.width);
        let centered = |height: f64| ((s.row - height) / 2.0).floor();
        // Round with one figure, and longer with more.
        let badge = NSSize::new((v.key.intrinsicContentSize().width + 6.0).max(s.detail + 4.0).ceil(), s.detail + 4.0);
        let key = if v.order.get().is_some() { badge.width } else { 32.0 };
        v.key.setFrame(rect(width - 10.0 - key, centered(s.detail), key, s.detail));
        if let Some(b) = v.badge.get() {
            b.setFrame(rect(width - 10.0 - badge.width, centered(s.detail) - 2.0, badge.width, badge.height));
        }

        let x = s.text();
        // In a very wide panel a text stops before the end of the row. macOS draws it
        // with some room around: 10 points in height, three times the font in width.
        let widest = MAX_DRAWN / (s.tallest + 10.0) - 3.0 * 13.0 * s.scale;
        let room = (width - x - key.max(32.0) - 12.0).clamp(0.0, widest);
        // A text that fits on one line stays close to what is under it.
        let title = v.title.sizeThatFits(NSSize::new(room, 1000.0)).height.ceil().clamp(s.title, s.tallest);
        let below = if s.lines == 1 { 0.0 } else { s.detail };
        let bottom = centered(title + below);
        v.subtitle.setFrame(rect(x, bottom, room, s.detail));
        v.title.setFrame(rect(x, bottom + below, room, title));
        self.place_marks();
    }
}

/// A field to write a name where a title is, and the box around it. The text stays
/// where the title had it.
pub fn name_field(mtm: MainThreadMarker, title: NSRect, sizes: &Sizes) -> (Retained<NSView>, Retained<NSTextField>) {
    const AROUND: NSSize = NSSize::new(4.0, 1.5);
    let (width, height) = (title.size.width, title.size.height);
    let frame = rect(
        title.origin.x - AROUND.width,
        title.origin.y - AROUND.height,
        width + 2.0 * AROUND.width,
        height + 2.0 * AROUND.height,
    );
    // SAFETY: NSView's designated initializer.
    let around: Retained<NSView> = unsafe { msg_send![NSView::alloc(mtm), initWithFrame: frame] };
    around.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    let paint = StackBlock::new(|| fill(&around, Some(&NSColor::textBackgroundColor()), 5.0));
    NSApplication::sharedApplication(mtm).effectiveAppearance().performAsCurrentDrawingAppearance(&paint);

    let field = one_line(mtm, rect(AROUND.width, AROUND.height, width, height), &title_font(sizes));
    around.addSubview(&field);
    (around, field)
}

/// A field to write a name in a window, and the box around it, which follows the theme.
/// `bottom` is what is left under the text.
pub fn boxed_field(
    mtm: MainThreadMarker,
    frame: NSRect,
    font: &NSFont,
    bottom: f64,
) -> (Retained<NSView>, Retained<NSTextField>) {
    let around = NSBox::initWithFrame(NSBox::alloc(mtm), frame);
    around.setBoxType(NSBoxType::Custom);
    around.setTitlePosition(NSTitlePosition::NoTitle);
    around.setContentViewMargins(NSSize::ZERO);
    around.setCornerRadius(6.0);
    around.setFillColor(&NSColor::tertiarySystemFillColor());
    around.setBorderColor(&NSColor::secondaryLabelColor());
    around.setBorderWidth(if more_contrast() { 1.0 } else { 0.0 });
    around.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    let field = one_line(mtm, rect(6.0, bottom, frame.size.width - 12.0, frame.size.height - 2.0 * bottom), font);
    around.addSubview(&field);
    (around.into_super(), field)
}

/// A field with nothing around it, on one line that scrolls however long the text is.
fn one_line(mtm: MainThreadMarker, frame: NSRect, font: &NSFont) -> Retained<NSTextField> {
    let field = NSTextField::new(mtm);
    field.setFrame(frame);
    field.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    field.setBezeled(false);
    field.setDrawsBackground(false);
    field.setFocusRingType(NSFocusRingType::None);
    field.setFont(Some(font));
    field.setUsesSingleLineMode(true);
    field.setLineBreakMode(NSLineBreakMode::ByClipping);
    if let Some(cell) = field.cell() {
        cell.setScrollable(true);
    }
    field
}

/// What writes in a field, while it has the keyboard.
pub fn writer(field: &NSTextField) -> Option<Retained<NSTextView>> {
    field.currentEditor().and_then(|e| e.downcast::<NSTextView>().ok())
}

/// Where some parts of a label are, from its top left corner. What is cut at the end
/// is nowhere.
fn places(label: &NSTextField, parts: &[Range<usize>]) -> Vec<NSRect> {
    #[cfg(feature = "self-test")]
    crate::selftest::TITLES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let text = NSTextStorage::new();
    text.setAttributedString(&label.attributedStringValue());
    let layout = NSLayoutManager::new();
    let room = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(label.frame().size.width, 1000.0));
    // As in a label.
    room.setLineFragmentPadding(2.0);
    room.setMaximumNumberOfLines(label.maximumNumberOfLines().max(1) as usize);
    room.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    layout.addTextContainer(&room);
    text.addLayoutManager(&layout);
    layout.ensureLayoutForTextContainer(&room);
    let all = layout.numberOfGlyphs();
    // When nothing is cut, this is far beyond the end.
    let seen = layout.truncatedGlyphRangeInLineFragmentForGlyphAtIndex(all.saturating_sub(1)).location.min(all);
    let places = Rc::new(RefCell::new(Vec::new()));
    let add = RcBlock::new({
        let places = places.clone();
        move |r: NSRect, _| places.borrow_mut().push(r)
    });
    for part in parts {
        // SAFETY: a null pointer means that nobody wants the second result.
        let glyphs = unsafe {
            let part = NSRange::new(part.start, part.len());
            layout.glyphRangeForCharacterRange_actualCharacterRange(part, std::ptr::null_mut())
        };
        let end = glyphs.end().min(seen);
        if end > glyphs.location {
            layout.enumerateEnclosingRectsForGlyphRange_withinSelectedGlyphRange_inTextContainer_usingBlock(
                NSRange::new(glyphs.location, end - glyphs.location),
                NSRange::new(NSNotFound as usize, 0),
                &room,
                &add,
            );
        }
    }
    places.take()
}

define_class!(
    // SAFETY: NSTableRowView may be subclassed and ClipRow has no Drop.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchRow"]
    pub struct ClipRow;

    unsafe impl NSObjectProtocol for ClipRow {}

    impl ClipRow {
        /// The search field has the keyboard, but the selection is still live.
        #[unsafe(method(isEmphasized))]
        fn is_emphasized(&self) -> bool { true }

        /// The clip shows it. Without this, macOS would add a selection of its own.
        #[unsafe(method(drawSelectionInRect:))]
        fn draw_selection(&self, _: NSRect) {}

        // The table says so at every change. The corners of the clip depend on it.
        #[unsafe(method(setPreviousRowSelected:))]
        fn set_previous(&self, on: bool) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), setPreviousRowSelected: on] };
            self.subviews().iter().for_each(|v| v.setNeedsDisplay(true));
        }

        #[unsafe(method(setNextRowSelected:))]
        fn set_next(&self, on: bool) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), setNextRowSelected: on] };
            self.subviews().iter().for_each(|v| v.setNeedsDisplay(true));
        }
    }
);

impl ClipRow {
    pub fn new(mtm: MainThreadMarker) -> Retained<ClipRow> {
        // SAFETY: plain initializer.
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

/// The title of a section, over its clips. All that is in it stays in the lowest
/// `Sizes::header` points: what is above them is only space.
pub fn section_title(mtm: MainThreadMarker, name: &str, sizes: &Sizes, width: f64, first: bool) -> Retained<NSView> {
    let frame = rect(0.0, 0.0, width, sizes.section(first));
    let cell = NSTableCellView::initWithFrame(NSTableCellView::alloc(mtm), frame);
    cell.addSubview(&section_name(mtm, name, sizes, width));
    Retained::into_super(cell)
}

fn section_name(mtm: MainThreadMarker, name: &str, sizes: &Sizes, width: f64) -> Retained<NSTextField> {
    let l = label(mtm, name, 0.0, &small_text());
    // SAFETY: AppKit font weight constant.
    let weight = unsafe { NSFontWeightSemibold };
    l.setFont(Some(&NSFont::systemFontOfSize_weight(11.0 * sizes.scale, weight)));
    // As wide as the name, so something else can come after it. Labels keep two points free
    // on each side, which `intrinsicContentSize` leaves out.
    let wide = l.cell().map_or(0.0, |c| c.cellSize().width).ceil().min(width - Sizes::LEFT);
    l.setFrame(rect(Sizes::LEFT - 2.0, 3.0, wide, sizes.detail));
    l
}

pub struct FoldIvars {
    sizes: Sizes,
    /// What the selection colors: all but the space above the title.
    back: Retained<NSView>,
    name: Retained<NSTextField>,
    count: Retained<NSTextField>,
    arrow: Retained<NSImageView>,
}

define_class!(
    // SAFETY: NSTableCellView may be subclassed and FoldTitle has no Drop.
    #[unsafe(super(NSTableCellView))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchFoldTitle"]
    #[ivars = FoldIvars]
    /// The title of a section that can be folded. Then it can be selected like a clip, and
    /// says how many clips it hides.
    pub struct FoldTitle;

    unsafe impl NSObjectProtocol for FoldTitle {}

    impl FoldTitle {
        #[unsafe(method(setBackgroundStyle:))]
        fn set_background_style(&self, style: NSBackgroundStyle) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), setBackgroundStyle: style] };
            self.recolor();
        }

        // As in the clips, the selection is the color of a layer.
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool { true }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let color = self.is_selected().then(|| color(app().look().tint));
            fill_selected(&self.ivars().back, color.as_deref(), 7.0);
        }

        #[unsafe(method_id(accessibilityRole))]
        fn spoken_role(&self) -> Option<Retained<NSString>> {
            // SAFETY: the constant is AppKit's own.
            Some(unsafe { NSAccessibilityButtonRole }.retain())
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn spoken(&self) -> Option<Retained<NSString>> {
            app().with_panel(|p| NSString::from_str(&p.title_words()))
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn spoken_parts(&self) -> Option<Retained<NSArray>> { Some(NSArray::new()) }

        #[unsafe(method(accessibilityPerformPress))]
        fn pressed(&self) -> bool { app().with_panel(|p| p.press_title()).is_some() }
    }
);

impl FoldTitle {
    /// `hidden` is how many clips it has, when it is folded.
    pub fn new(
        mtm: MainThreadMarker,
        name: &str,
        sizes: &Sizes,
        width: f64,
        first: bool,
        hidden: Option<u32>,
    ) -> Retained<FoldTitle> {
        let arrow = NSImageView::new(mtm);
        arrow.setImageScaling(NSImageScaling::ScaleNone);
        // SAFETY: AppKit font weight constant.
        let weight = unsafe { NSFontWeightSemibold };
        let look = NSImageSymbolConfiguration::configurationWithPointSize_weight(9.0 * sizes.scale, weight);
        let symbol = symbol(if hidden.is_some() { "chevron.right" } else { "chevron.down" }, "");
        arrow.setImage(symbol.and_then(|s| s.imageWithSymbolConfiguration(&look)).as_deref());
        let this = Self::alloc(mtm).set_ivars(FoldIvars {
            sizes: *sizes,
            back: NSView::new(mtm),
            name: section_name(mtm, name, sizes, width),
            count: label(mtm, "", 11.0 * sizes.scale, &small_text()),
            arrow,
        });
        let frame = rect(0.0, 0.0, width, sizes.section(first));
        // SAFETY: NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let v = this.ivars();
        v.back.setFrame(rect(0.0, 0.0, width, sizes.header));
        v.back.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        for part in [&*v.back, &v.name, &v.count, &v.arrow] {
            this.addSubview(part);
        }
        this.setToolTip(Some(&NSString::from_str(if hidden.is_some() { tr().show_clips } else { tr().hide_clips })));
        this.set_hidden_clips(hidden);
        this.recolor();
        this
    }

    fn is_selected(&self) -> bool {
        self.backgroundStyle() == NSBackgroundStyle::Emphasized
    }

    /// Writes how many clips it hides, and puts the arrow after that.
    pub fn set_hidden_clips(&self, hidden: Option<u32>) {
        let v = self.ivars();
        let text = hidden.map(|n| n.to_string()).unwrap_or_default();
        v.count.setHidden(hidden.is_none());
        v.count.setStringValue(&NSString::from_str(&text));
        // Labels keep two points free on each side.
        let mut end = v.name.frame().max().x - 2.0;
        if hidden.is_some() {
            let wide = v.count.cell().map_or(0.0, |c| c.cellSize().width).ceil();
            v.count.setFrame(rect(end + 5.0, 3.0, wide, v.sizes.detail));
            end += 5.0 + wide - 2.0;
        }
        let arrow = v.arrow.image().map_or(NSSize::ZERO, |i| i.size());
        v.arrow.setFrame(rect(end + 8.0, 3.0, arrow.width.ceil(), v.sizes.detail));
    }

    pub fn recolor(&self) {
        let v = self.ivars();
        let color = if self.is_selected() { color_over(app().look().tint) } else { small_text() };
        v.name.setTextColor(Some(&color));
        v.count.setTextColor(Some(&color));
        v.arrow.setContentTintColor(Some(&color));
        self.setNeedsDisplay(true);
    }
}

define_class!(
    // SAFETY: NSView may be subclassed and Edge has no Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchEdge"]
    #[ivars = Cell<bool>]
    /// A line of one pixel where a list is cut, there only while it goes on beyond. The
    /// value says whether it is over the list or under it.
    struct Edge;

    unsafe impl NSObjectProtocol for Edge {}

    impl Edge {
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool { true }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let paint = StackBlock::new(|| fill(self, Some(&NSColor::separatorColor()), 0.0));
            self.effectiveAppearance().performAsCurrentDrawingAppearance(&paint);
        }

        /// On another screen a pixel can be larger or smaller. The side towards the list
        /// stays where it is.
        #[unsafe(method(viewDidChangeBackingProperties))]
        fn screen_changed(&self) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), viewDidChangeBackingProperties] };
            let (f, pixel) = (self.frame(), self.convertSizeFromBacking(NSSize::new(1.0, 1.0)).height);
            let y = if self.ivars().get() { f.origin.y } else { f.max().y - pixel };
            self.setFrame(rect(f.origin.x, y, f.size.width, pixel));
        }
    }
);

impl Edge {
    fn new(mtm: MainThreadMarker, over: bool) -> Retained<Edge> {
        // SAFETY: NSView's designated initializer.
        let this: Retained<Edge> =
            unsafe { msg_send![super(Self::alloc(mtm).set_ivars(Cell::new(over))), initWithFrame: NSRect::ZERO] };
        this.setWantsLayer(true);
        this.setAlphaValue(0.0);
        this
    }

    fn show(&self, on: bool) {
        let opacity = if on { 1.0 } else { 0.0 };
        if self.alphaValue() == opacity {
            return;
        }
        // The panel opens with everything in its place.
        let seen = self.window().is_some_and(|w| w.isVisible());
        let seconds = if on { FADE_IN } else { FADE_OUT };
        fade(self, if seen { seconds } else { 0.0 }, || self.setAlphaValue(opacity));
    }
}

pub struct EdgesIvars {
    over: Retained<Edge>,
    under: Retained<Edge>,
}

define_class!(
    // SAFETY: NSScrollView may be subclassed and ListScroll has no Drop.
    #[unsafe(super(NSScrollView))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchListScroll"]
    #[ivars = EdgesIvars]
    /// Shows where its list goes on, above and below.
    pub struct ListScroll;

    unsafe impl NSObjectProtocol for ListScroll {}

    impl ListScroll {
        /// Called whenever the list scrolls, or it or the room for it changes size.
        #[unsafe(method(reflectScrolledClipView:))]
        fn scrolled(&self, clip: &NSClipView) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), reflectScrolledClipView: clip] };
            let Some(list) = self.documentView() else { return };
            let (all, seen) = (list.bounds(), self.documentVisibleRect());
            // Less than half a point is only rounding. Pulled beyond its ends, it has no more.
            self.ivars().over.show(seen.origin.y - all.origin.y > 0.5);
            self.ivars().under.show(all.max().y - seen.max().y > 0.5);
        }

        /// It may come after macOS has told that the colors are others.
        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), viewDidChangeEffectiveAppearance] };
            app().with_panel(|p| p.renew_icons(|_| ()));
        }
    }
);

impl ListScroll {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<ListScroll> {
        let ivars = EdgesIvars { over: Edge::new(mtm, true), under: Edge::new(mtm, false) };
        // SAFETY: NSScrollView's designated initializer.
        unsafe { msg_send![super(Self::alloc(mtm).set_ivars(ivars)), initWithFrame: frame] }
    }

    /// Puts the lines right outside the list, as wide as the view that holds both.
    pub fn add_edges(&self, page: &NSView) {
        use NSAutoresizingMaskOptions as Follow;
        let (list, width) = (self.frame(), page.bounds().size.width);
        let v = self.ivars();
        v.over.setFrame(rect(0.0, list.max().y, width, 1.0));
        v.over.setAutoresizingMask(Follow::ViewWidthSizable | Follow::ViewMinYMargin);
        v.under.setFrame(rect(0.0, list.origin.y - 1.0, width, 1.0));
        v.under.setAutoresizingMask(Follow::ViewWidthSizable | Follow::ViewMaxYMargin);
        page.addSubview(&v.over);
        page.addSubview(&v.under);
    }
}

define_class!(
    // SAFETY: NSTableView may be subclassed and HoverTable has no Drop.
    #[unsafe(super(NSTableView))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchTable"]
    pub struct HoverTable;

    unsafe impl NSObjectProtocol for HoverTable {}

    impl HoverTable {
        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
            if self.trackingAreas().is_empty() {
                track(self, self);
            }
        }

        /// The row under the mouse is selected, as in a menu.
        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let row = self.rowAtPoint(self.convertPoint_fromView(event.locationInWindow(), None));
            app().with_panel(|p| p.hover(row));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _: &NSEvent) { app().with_panel(|p| p.hover(-1)); }

        /// Clips are there to be clicked and dragged. The titles and the space
        /// under the last clip move the panel, like its other empty spots. A click on the
        /// title of the pinned clips folds them or shows them.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let row = self.rowAtPoint(self.convertPoint_fromView(event.locationInWindow(), None));
            let clip = app().with_panel(|p| p.is_clip(row)) == Some(true);
            // The click that ends the writing of a name does nothing else.
            if clip && app().with_panel(|p| p.finish_naming()) == Some(true) {
                return;
            }
            if clip && app().with_panel(|p| p.pick(row, event.modifierFlags())) == Some(true) {
                return;
            }
            if app().with_panel(|p| p.can_fold(row)) == Some(true) && self.is_click(event) {
                app().with_panel(|p| if !p.finish_naming() { p.turn_title() });
                return;
            }
            match self.window().filter(|_| !clip) {
                Some(w) => w.performWindowDragWithEvent(event),
                // SAFETY: same signature as the overridden method.
                None => unsafe { msg_send![super(self), mouseDown: event] },
            }
        }

        /// What is dragged goes away.
        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), draggingExited: info] };
            app().with_panel(|p| p.drag_left());
        }

        /// Never take the keyboard from the search field.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool { false }
    }
);

impl HoverTable {
    /// Waits to know whether the mouse that was pressed is let go where it is, or takes
    /// the panel somewhere else.
    fn is_click(&self, press: &NSEvent) -> bool {
        /// The same that any click may slip by.
        const SLIP: f64 = 5.0;
        let (Some(window), from) = (self.window(), press.locationInWindow()) else { return false };
        let (mask, end) = (NSEventMask::LeftMouseUp | NSEventMask::LeftMouseDragged, NSDate::distantFuture());
        // SAFETY: a constant.
        let mode = unsafe { NSEventTrackingRunLoopMode };
        let next = |take| window.nextEventMatchingMask_untilDate_inMode_dequeue(mask, Some(&end), mode, take);
        while let Some(e) = next(false) {
            let to = e.locationInWindow();
            // Left in the queue: moving the panel begins with it.
            if (to.x - from.x).hypot(to.y - from.y) > SLIP {
                return false;
            }
            next(true);
            if e.r#type() == NSEventType::LeftMouseUp {
                return true;
            }
        }
        false
    }

    pub fn new(mtm: MainThreadMarker) -> Retained<HoverTable> {
        // SAFETY: plain initializer.
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

define_class!(
    // SAFETY: NSView may be subclassed and Flipped has no Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchFlipped"]
    pub struct Flipped;

    unsafe impl NSObjectProtocol for Flipped {}

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool { true }
    }
);

impl Flipped {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Flipped> {
        // SAFETY: NSView's designated initializer.
        unsafe { msg_send![Self::alloc(mtm), initWithFrame: frame] }
    }
}

/// Tells `owner` when the mouse enters a view, moves over it and leaves it, also
/// while another app is active. The owner lives at least as long as the view.
pub fn track(view: &NSView, owner: &AnyObject) {
    let options = NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::MouseMoved
        | NSTrackingAreaOptions::ActiveAlways
        | NSTrackingAreaOptions::InVisibleRect;
    // SAFETY: the owner is still there when the area goes away with its view.
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            NSRect::ZERO,
            options,
            Some(owner),
            None,
        )
    };
    view.addTrackingArea(&area);
}

// MARK: Menus

/// Light or dark for every window of this process.
pub fn dress(mtm: MainThreadMarker, theme: Theme) {
    // SAFETY: the constants are AppKit's own.
    let name = unsafe {
        match theme {
            Theme::Mac => None,
            Theme::Light => Some(NSAppearanceNameAqua),
            Theme::Dark => Some(NSAppearanceNameDarkAqua),
        }
    };
    let appearance = name.and_then(NSAppearance::appearanceNamed);
    NSApplication::sharedApplication(mtm).setAppearance(appearance.as_deref());
}

/// Menu bar apps show no menus, but text fields still need the Edit shortcuts.
pub fn install_main_menu(mtm: MainThreadMarker) {
    let main = NSMenu::new(mtm);
    let edit = NSMenu::new(mtm);
    for (title, action, key) in [
        ("Undo", sel!(undo:), "z"),
        ("Cut", sel!(cut:), "x"),
        ("Copy", sel!(copy:), "c"),
        ("Paste", sel!(paste:), "v"),
        ("Select All", sel!(selectAll:), "a"),
        ("Close", sel!(performClose:), "w"),
    ] {
        // SAFETY: standard actions, handled by whatever has the keyboard.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        edit.addItem(&item);
    }
    let holder = NSMenuItem::new(mtm);
    holder.setSubmenu(Some(&edit));
    main.addItem(&holder);
    NSApplication::sharedApplication(mtm).setMainMenu(Some(&main));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_says_one_thing() {
        assert_eq!(MenuIcon::of(true, true, true), MenuIcon::Paused);
        assert_eq!(MenuIcon::of(false, true, true), MenuIcon::NotSaved);
        assert_eq!(MenuIcon::of(false, false, true), MenuIcon::Copied);
        assert_eq!(MenuIcon::of(false, false, false), MenuIcon::Rest);
    }

    #[test]
    fn a_picture_fills_its_tile() {
        let place = |width, height| {
            let r = fill_square(NSSize::new(width, height), 28.0);
            [r.origin.x, r.origin.y, r.size.width, r.size.height]
        };
        assert_eq!(place(112.0, 112.0), [0.0, 0.0, 28.0, 28.0]);
        // As much is out on the left as on the right.
        assert_eq!(place(128.0, 64.0), [-14.0, 0.0, 56.0, 28.0]);
        // Out of a tall one, seven points at the top and 21 at the bottom.
        assert_eq!(place(64.0, 128.0), [0.0, -21.0, 28.0, 56.0]);
        // Never more than a point for each pixel.
        assert_eq!(place(16.0, 16.0), [6.0, 6.0, 16.0, 16.0]);
        assert_eq!(place(128.0, 6.0), [-50.0, 11.0, 128.0, 6.0]);
    }
}
