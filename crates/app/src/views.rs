//! Small building blocks shared by the panel, the preview and the settings.

use crate::app::app;
use crate::strings::{self, tr};
use crate::system;
use block2::{RcBlock, StackBlock};
use copylatch_core::{Clip, Kind, Tint, text};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2::{AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAnimationContext, NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSBackgroundStyle, NSBezierPath, NSBitmapImageRep, NSButton, NSButtonCell, NSButtonType,
    NSCellImagePosition, NSColor, NSDeviceRGBColorSpace, NSEvent, NSFont, NSFontWeightMedium, NSGraphicsContext,
    NSImage, NSImageScaling, NSImageSymbolConfiguration, NSImageView, NSLayoutManager, NSLineBreakMode, NSLineCapStyle,
    NSLineJoinStyle, NSMenu, NSMenuItem, NSTableCellView, NSTableRowView, NSTableView, NSTextAlignment,
    NSTextContainer, NSTextField, NSTextStorage, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSDate, NSDateFormatter, NSDateFormatterStyle, NSEdgeInsets, NSInsetRect, NSInteger, NSLocale, NSNotFound,
    NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString, ns_string,
};
use std::cell::{Cell, RefCell};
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
    pub header: f64,
    /// Compared with the usual text.
    pub scale: f64,
    lines: u32,
    /// The text of a clip, on one line and on all that it can have.
    title: f64,
    tallest: f64,
    /// Where it comes from, and the titles of the sections.
    pub detail: f64,
}

impl Sizes {
    pub fn chosen() -> Sizes {
        let look = app().look();
        let scale = f64::from(look.text_size) / 100.0;
        let of = |usual: f64| (usual * scale).ceil();
        // The least that macOS needs to draw them whole. The space around them is
        // the same at every size: larger text already comes with more of its own.
        let (title, detail) = (of(16.0), of(14.0));
        let tallest = if look.lines > 2 { 2.0 * title } else { title };
        let texts = if look.lines == 1 { tallest } else { tallest + detail };
        Sizes { row: texts + 8.0, header: detail + 8.0, scale, lines: look.lines, title, tallest, detail }
    }
}

/// The color of what is selected. White is readable on all of them but yellow.
pub fn color(tint: Tint) -> Retained<NSColor> {
    let [r, g, b] = match tint {
        Tint::Mac => return NSColor::controlAccentColor(),
        Tint::Blue => [0x00, 0x7A, 0xFF],
        Tint::Purple => [0x95, 0x3D, 0x96],
        Tint::Pink => [0xD9, 0x3B, 0x86],
        Tint::Red => [0xE0, 0x38, 0x3E],
        Tint::Orange => [0xD9, 0x6B, 0x0A],
        Tint::Yellow => [0xFF, 0xC7, 0x26],
        Tint::Green => [0x43, 0x93, 0x2A],
        Tint::Graphite => [0x70, 0x70, 0x75],
    }
    .map(|c| f64::from(c) / 255.0);
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

/// The color of the text over it.
pub fn color_over(tint: Tint) -> Retained<NSColor> {
    if tint == Tint::Yellow { NSColor::blackColor() } else { NSColor::alternateSelectedControlTextColor() }
}

/// The color behind the words of a search. On the selected row it moves away from the
/// color of the text, which gets easier to read. On dark glass some colors are as
/// dark as the glass, so there all of them are lighter.
fn color_behind(tint: Tint, selected: bool) -> Retained<NSColor> {
    let color = color(tint);
    match (selected, tint) {
        (true, Tint::Yellow) => NSColor::colorWithWhite_alpha(1.0, 0.5),
        (true, _) => NSColor::colorWithWhite_alpha(0.0, 0.25),
        (false, _) if is_dark(&NSAppearance::currentDrawingAppearance()) => {
            let lighter = color.blendedColorWithFraction_ofColor(0.3, &NSColor::whiteColor());
            lighter.unwrap_or(color).colorWithAlphaComponent(0.3)
        }
        (false, _) => color.colorWithAlphaComponent(0.4),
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

/// A carabiner, like the app icon. Its gate swings open for a moment after each copy.
pub fn menu_icon(active: bool) -> Retained<NSImage> {
    /// Clockwise lean of the whole drawing, in degrees like every angle here.
    const TILT: f64 = 35.0;
    /// Lean of the straight sides, which touch a wide end and a narrow one.
    const SIDE: f64 = 9.6;
    let image = drawn(NSSize::new(18.0, 18.0), move |_| {
        let from = |p: NSPoint, length: f64, angle: f64| {
            let a = (angle - TILT).to_radians();
            NSPoint::new(p.x + length * a.cos(), p.y + length * a.sin())
        };
        let center = NSPoint::new(9.0, 9.0);
        let (wide, narrow) = (from(center, 2.75, 90.0), from(center, 3.85, 270.0));
        let (right, left) = (-SIDE - TILT, 180.0 + SIDE - TILT);
        let p = NSBezierPath::bezierPath();
        p.setLineWidth(1.6);
        p.setLineCapStyle(NSLineCapStyle::Round);
        p.setLineJoinStyle(NSLineJoinStyle::Round);
        p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle(wide, 4.1, right, left);
        p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle(narrow, 3.0, left, right + 360.0);
        let hinge = from(narrow, 3.0, -SIDE);
        let (length, swing) = if active { (3.7, 32.0) } else { (4.0, 0.0) };
        p.lineToPoint(from(hinge, length, 90.0 - SIDE + swing));
        NSColor::blackColor().set();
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

/// A sample of a color, for the menus.
pub fn dot(tint: Tint) -> Retained<NSImage> {
    // Wider than the dot, or it would touch the name.
    drawn(NSSize::new(17.0, 12.0), move |_| {
        color(tint).set();
        NSBezierPath::bezierPathWithOvalInRect(rect(0.0, 0.0, 12.0, 12.0)).fill();
    })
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
    let pixels = (side * 2.0) as NSInteger;
    // SAFETY: a null plane pointer makes the bitmap allocate its own memory.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), pixels, pixels, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
        )
    }?;
    bitmap.setSize(NSSize::new(side, side));
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    image.drawInRect(rect(0.0, 0.0, side, side));
    NSGraphicsContext::restoreGraphicsState_class();
    let small = NSImage::initWithSize(NSImage::alloc(), NSSize::new(side, side));
    small.addRepresentation(&bitmap);
    Some(small)
}

/// The icon of an app, if it is installed.
pub fn app_icon(id: &str, side: f64) -> Option<Retained<NSImage>> {
    let workspace = NSWorkspace::sharedWorkspace();
    let path = workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?.path()?;
    shrink(&workspace.iconForFile(&path), side)
}

pub fn symbol(name: &str, description: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        Some(&NSString::from_str(description)),
    )
}

// MARK: Text

/// Secondary text for use directly on glass. There the system color is blended
/// with the background and nearly disappears in dark mode.
pub fn soft_text() -> Retained<NSColor> {
    ink(0.65, 0.65)
}

fn is_dark(look: &NSAppearance) -> bool {
    // SAFETY: constants of AppKit.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    look.bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[light, dark])).is_some_and(|n| &*n == dark)
}

/// Black, as opaque as `light`, on light glass. White, as opaque as `dark`, on dark glass.
fn ink(light: f64, dark: f64) -> Retained<NSColor> {
    let pick = RcBlock::new(move |look: NonNull<NSAppearance>| -> NonNull<NSColor> {
        // SAFETY: AppKit passes a valid appearance.
        let is_dark = is_dark(unsafe { look.as_ref() });
        let color =
            if is_dark { NSColor::colorWithWhite_alpha(1.0, dark) } else { NSColor::colorWithWhite_alpha(0.0, light) };
        NonNull::new(Retained::autorelease_ptr(color)).expect("a color is never null")
    });
    // SAFETY: the block returns an autoreleased color, as documented.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &pick) }
}

pub fn label(mtm: MainThreadMarker, s: &str, size: f64, color: &NSColor) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::from_str(s), mtm);
    l.setFont(Some(&NSFont::systemFontOfSize(size)));
    l.setTextColor(Some(color));
    l.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    l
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

/// Short and relative, for the list.
pub fn when(at: i64, now: i64) -> String {
    let minutes = (now - at) / 60_000;
    if minutes < 1 {
        tr().now.into()
    } else if minutes < 60 {
        (tr().minutes_ago)(minutes)
    } else if at >= system::day_start(now, 1) {
        format_date(at, NSDateFormatterStyle::NoStyle, NSDateFormatterStyle::ShortStyle)
    } else {
        format_date(at, NSDateFormatterStyle::MediumStyle, NSDateFormatterStyle::NoStyle)
    }
}

/// Complete, for the preview.
pub fn full_date(at: i64) -> String {
    format_date(at, NSDateFormatterStyle::MediumStyle, NSDateFormatterStyle::ShortStyle)
}

/// Safe in file names, and the same year for every calendar of the Mac.
pub fn file_stamp(at: i64) -> String {
    let f = NSDateFormatter::new();
    f.setLocale(Some(&NSLocale::localeWithLocaleIdentifier(ns_string!("en_US_POSIX"))));
    f.setDateFormat(Some(ns_string!("yyyy-MM-dd HH.mm.ss")));
    f.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(at as f64 / 1000.0)).to_string()
}

pub fn clip_title(c: &Clip) -> String {
    match (c.kind, c.size) {
        (Kind::Image, Some((w, h))) => format!("{} {w} × {h}", tr().image),
        (Kind::Image, None) => tr().image.into(),
        _ if c.title.is_empty() => tr().formatted_text.into(),
        _ => c.title.clone(),
    }
}

pub fn clip_subtitle(c: &Clip, now: i64) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.extend(c.app_name.clone());
    // For a link the site is already in the title.
    if c.kind != Kind::Link {
        parts.extend(c.source_url.as_deref().and_then(text::host).map(String::from));
    }
    if c.copies > 1 {
        parts.push((tr().copied_times)(c.copies));
    }
    parts.push(when(c.last_at, now));
    parts.join(" · ")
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

    /// An open menu keeps the mouse for itself, so nobody tells that it has left.
    pub fn look_for_mouse(&self) {
        let at = self.window().map(|w| self.convertPoint_fromView(w.mouseLocationOutsideOfEventStream(), None));
        self.hover(at.is_some_and(|p| self.mouse_inRect(p, self.bounds())));
    }

    pub fn set_active(&self, on: bool) {
        self.ivars().active.set(on);
        // On glass, white has to be stronger than black to stand out as much.
        let color = if on { self::color(app().look().tint) } else { ink(0.9, 1.0) };
        self.setContentTintColor(Some(&color));
        self.restyle(0.0);
    }

    /// The background is the color of the layer, as in the list. The icon keeps
    /// its color: it is the whole button that is less opaque at rest, so both fade
    /// together.
    fn restyle(&self, seconds: f64) {
        let v = self.ivars();
        let (pressed, hovered) = (self.isHighlighted() && !self.isHidden(), v.hovered.get());
        let back = if pressed {
            0.2
        } else if hovered {
            0.1
        } else {
            0.0
        };
        let opacity = if pressed || hovered || v.active.get() { 1.0 } else { 0.85 };
        let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        let seconds = if still { 0.0 } else { seconds };
        if let Some(layer) = self.layer().filter(|_| seconds == 0.0) {
            // SAFETY: stops the fades under way, or they would go on over the new look.
            let _: () = unsafe { msg_send![&*layer, removeAllAnimations] };
        }
        NSAnimationContext::beginGrouping();
        let context = NSAnimationContext::currentContext();
        context.setDuration(seconds);
        context.setAllowsImplicitAnimation(seconds > 0.0);
        let paint = StackBlock::new(|| fill(self, Some(&ink(back, back)), 7.0));
        self.effectiveAppearance().performAsCurrentDrawingAppearance(&paint);
        self.setAlphaValue(opacity);
        NSAnimationContext::endGrouping();
    }
}

/// An icon with no border, which lights up under the mouse.
pub fn icon_button(
    mtm: MainThreadMarker,
    name: &str,
    tip: &str,
    target: &AnyObject,
    action: Sel,
) -> Retained<IconButton> {
    let this = IconButton::alloc(mtm).set_ivars(IconIvars { hovered: Cell::new(false), active: Cell::new(false) });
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

// MARK: List

/// The most that one part of a row can draw, in square points. Beyond 384 × 384
/// pixels macOS turns to the GPU: 70 MB more while the panel is open.
const MAX_DRAWN: f64 = 36_000.0;

/// The longest side of a thumbnail. It has 128 pixels: any larger, it would blur.
const MAX_THUMBNAIL: f64 = 64.0;

pub struct CellIvars {
    sizes: Sizes,
    /// A picture takes more room than an icon.
    wide: Cell<bool>,
    icon: Retained<NSImageView>,
    title: Retained<NSTextField>,
    /// The words of the search in the title, in UTF-16 units.
    found: RefCell<Vec<Range<usize>>>,
    /// The colors behind them.
    marks: Retained<Flipped>,
    subtitle: Retained<NSTextField>,
    key: Retained<NSTextField>,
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
            let v = self.ivars();
            if style == NSBackgroundStyle::Emphasized {
                let on = color_over(app().look().tint);
                v.title.setTextColor(Some(&on));
                v.subtitle.setTextColor(Some(&on.colorWithAlphaComponent(0.8)));
                v.key.setTextColor(Some(&on.colorWithAlphaComponent(0.8)));
            } else {
                v.title.setTextColor(Some(&NSColor::labelColor()));
                v.subtitle.setTextColor(Some(&NSColor::secondaryLabelColor()));
                v.key.setTextColor(Some(&NSColor::tertiaryLabelColor()));
            }
            self.setNeedsDisplay(true);
        }

        /// The selection is the color of a layer. Drawing it would take a bitmap as
        /// large as the row, and in a wide panel that is more than `MAX_DRAWN`.
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool { true }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let paint = StackBlock::new(|| {
                let (selected, tint) = (self.backgroundStyle() == NSBackgroundStyle::Emphasized, app().look().tint);
                fill(self, selected.then(|| color(tint)).as_deref(), 7.0);
                let mark = color_behind(tint, selected);
                self.ivars().marks.subviews().iter().for_each(|m| fill(&m, Some(&mark), 3.0));
            });
            // As drawings do. On light glass the same color would be darker.
            NSApplication::sharedApplication(self.mtm()).effectiveAppearance().performAsCurrentDrawingAppearance(&paint);
        }

        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews(&self, _: NSSize) { self.arrange() }
    }
);

impl ClipCell {
    pub fn new(mtm: MainThreadMarker, sizes: Sizes) -> Retained<ClipCell> {
        let icon = NSImageView::new(mtm);
        icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        let title = label(mtm, "", 0.0, &NSColor::labelColor());
        // SAFETY: AppKit font weight constant.
        let medium = unsafe { NSFontWeightMedium };
        title.setFont(Some(&NSFont::systemFontOfSize_weight(13.0 * sizes.scale, medium)));
        if sizes.lines > 2 {
            title.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
            title.setMaximumNumberOfLines(2);
            if let Some(cell) = title.cell() {
                cell.setTruncatesLastVisibleLine(true);
            }
        }
        let subtitle = label(mtm, "", 11.0 * sizes.scale, &NSColor::secondaryLabelColor());
        subtitle.setHidden(sizes.lines == 1);
        let key = label(mtm, "", 11.0 * sizes.scale, &NSColor::tertiaryLabelColor());
        key.setAlignment(NSTextAlignment::Right);
        let this = Self::alloc(mtm).set_ivars(CellIvars {
            sizes,
            wide: Cell::new(false),
            icon,
            title,
            found: RefCell::default(),
            marks: Flipped::new(mtm, NSRect::ZERO),
            subtitle,
            key,
        });
        // SAFETY: NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 100.0, sizes.row)] };
        let v = this.ivars();
        for part in [&*v.icon as &NSView, &v.marks, &v.title, &v.subtitle, &v.key] {
            this.addSubview(part);
        }
        this
    }

    pub fn show(&self, width: f64, clip: &Clip, picture: Option<&NSImage>, wide: bool, nth: Option<usize>, now: i64) {
        let v = self.ivars();
        v.wide.set(wide);
        v.icon.setImage(picture);
        v.found.take();
        v.title.setStringValue(&NSString::from_str(&clip_title(clip)));
        v.subtitle.setStringValue(&NSString::from_str(&clip_subtitle(clip, now)));
        v.key.setStringValue(&NSString::from_str(&nth.map(|n| format!("⌘{n}")).unwrap_or_default()));
        self.setFrameSize(NSSize::new(width, v.sizes.row));
        self.arrange();
    }

    /// Makes the words of a search stand out in the title, until the cell shows
    /// something else.
    pub fn mark(&self, words: &[String]) {
        *self.ivars().found.borrow_mut() = text::find(&self.ivars().title.stringValue().to_string(), words);
        self.place_marks();
    }

    /// Colored layers behind the title, which is drawn as always. With a background
    /// in the text itself, macOS gives all of it another shade and four times the
    /// memory.
    fn place_marks(&self) {
        let v = self.ivars();
        v.marks.setSubviews(&NSArray::new());
        let found = v.found.borrow();
        if found.is_empty() {
            return;
        }
        v.marks.setFrame(v.title.frame());
        for r in places(&v.title, &found) {
            // A little wider than the word, and apart from the one on the next line.
            v.marks.addSubview(&Flipped::new(self.mtm(), NSInsetRect(r, -1.0, 0.5)));
        }
        // They take their color together with the row.
        self.setNeedsDisplay(true);
    }

    /// Puts every part in its place, whatever the width.
    fn arrange(&self) {
        let v = self.ivars();
        let (s, width) = (&v.sizes, self.frame().size.width);
        let centered = |height: f64| ((s.row - height) / 2.0).floor();
        let tall = (s.row - 6.0).min(MAX_THUMBNAIL);
        let icon = match (v.wide.get(), s.lines) {
            (true, _) => NSSize::new((tall * 16.0 / 9.0).min(MAX_THUMBNAIL), tall),
            (false, 1) => NSSize::new(18.0, 18.0),
            (false, _) => NSSize::new(24.0, 30.0),
        };
        v.icon.setFrame(rect(10.0, centered(icon.height), icon.width, icon.height));

        let x = 10.0 + icon.width + 8.0;
        // In a very wide panel a text stops before the end of the row. macOS draws it
        // with some room around: 10 points in height, three times the font in width.
        let widest = MAX_DRAWN / (s.tallest + 10.0) - 3.0 * 13.0 * s.scale;
        let room = (width - x - 44.0).clamp(0.0, widest);
        // A text that fits on one line stays close to what is under it.
        let title = v.title.sizeThatFits(NSSize::new(room, 1000.0)).height.ceil().clamp(s.title, s.tallest);
        let below = if s.lines == 1 { 0.0 } else { s.detail };
        let bottom = centered(title + below);
        v.subtitle.setFrame(rect(x, bottom, room, s.detail));
        v.title.setFrame(rect(x, bottom + below, room, title));
        v.key.setFrame(rect(width - 42.0, centered(s.detail), 32.0, s.detail));
        self.place_marks();
    }
}

/// Where some parts of a label are, from its top left corner. What is cut at the end
/// is nowhere.
fn places(label: &NSTextField, parts: &[Range<usize>]) -> Vec<NSRect> {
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
    }
);

impl ClipRow {
    pub fn new(mtm: MainThreadMarker) -> Retained<ClipRow> {
        // SAFETY: plain initializer.
        unsafe { msg_send![Self::alloc(mtm), init] }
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
        /// under the last clip move the panel, like its other empty spots.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let row = self.rowAtPoint(self.convertPoint_fromView(event.locationInWindow(), None));
            let clip = app().with_panel(|p| p.is_clip(row)) == Some(true);
            match self.window().filter(|_| !clip) {
                Some(w) => w.performWindowDragWithEvent(event),
                // SAFETY: same signature as the overridden method.
                None => unsafe { msg_send![super(self), mouseDown: event] },
            }
        }

        /// Never take the keyboard from the search field.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool { false }
    }
);

impl HoverTable {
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
