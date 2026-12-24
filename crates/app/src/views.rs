//! Small building blocks shared by the panel, the preview and the settings.

use crate::app::app;
use crate::strings::{self, tr};
use crate::system;
use block2::{RcBlock, StackBlock};
use clipstack_core::{Clip, Kind, text};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2::{AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAnimationContext, NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSAutoresizingMaskOptions, NSBackgroundStyle, NSBezierPath, NSBitmapImageRep, NSButton,
    NSButtonCell, NSButtonType, NSCellImagePosition, NSColor, NSDeviceRGBColorSpace, NSEvent, NSFont,
    NSFontWeightMedium, NSGraphicsContext, NSImage, NSImageScaling, NSImageSymbolConfiguration, NSImageView,
    NSLineBreakMode, NSLineCapStyle, NSLineJoinStyle, NSMenu, NSMenuItem, NSTableCellView, NSTableRowView, NSTableView,
    NSTextAlignment, NSTextField, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSDate, NSDateFormatter, NSDateFormatterStyle, NSEdgeInsets, NSInteger, NSLocale, NSObjectProtocol,
    NSPoint, NSRect, NSSize, NSString, ns_string,
};
use std::cell::Cell;
use std::ptr::NonNull;

pub const ROW_HEIGHT: f64 = 44.0;
pub const HEADER_HEIGHT: f64 = 26.0;

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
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

/// Black, as opaque as `light`, on light glass. White, as opaque as `dark`, on dark glass.
fn ink(light: f64, dark: f64) -> Retained<NSColor> {
    let pick = RcBlock::new(move |look: NonNull<NSAppearance>| -> NonNull<NSColor> {
        // SAFETY: AppKit passes a valid appearance, and the constants are its own.
        let is_dark = unsafe {
            let names = NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]);
            let best = look.as_ref().bestMatchFromAppearancesWithNames(&names);
            best.is_some_and(|n| &*n == NSAppearanceNameDarkAqua)
        };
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
    #[name = "ClipStackIconCell"]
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
    #[name = "ClipStackIconButton"]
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

    pub fn set_active(&self, on: bool) {
        self.ivars().active.set(on);
        // On glass, white has to be stronger than black to stand out as much.
        let color = if on { NSColor::controlAccentColor() } else { ink(0.9, 1.0) };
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
    // Always, because the panel never makes the app active.
    let options = NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::MouseMoved
        | NSTrackingAreaOptions::ActiveAlways
        | NSTrackingAreaOptions::InVisibleRect;
    // SAFETY: the owner is this button, which owns the area.
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            rect(0.0, 0.0, 0.0, 0.0),
            options,
            Some(&b),
            None,
        )
    };
    b.addTrackingArea(&area);
    b.set_active(false);
    b
}

// MARK: List

pub struct CellIvars {
    icon: Retained<NSImageView>,
    title: Retained<NSTextField>,
    subtitle: Retained<NSTextField>,
    key: Retained<NSTextField>,
}

define_class!(
    // SAFETY: NSTableCellView may be subclassed and ClipCell has no Drop.
    #[unsafe(super(NSTableCellView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ClipStackCell"]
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
                let on = NSColor::alternateSelectedControlTextColor();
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
        /// large as the row, and macOS makes the wide ones with the GPU: 70 MB more
        /// while the panel is open.
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool { true }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let Some(layer) = self.layer() else { return };
            let paint = StackBlock::new(|| {
                let selected = self.backgroundStyle() == NSBackgroundStyle::Emphasized;
                let color = selected.then(|| NSColor::controlAccentColor().CGColor());
                // SAFETY: two properties of CALayer, with their types.
                unsafe {
                    let _: () = msg_send![&*layer, setBackgroundColor: color.as_deref()];
                    let _: () = msg_send![&*layer, setCornerRadius: 8.0f64];
                }
            });
            // As drawings do. On light glass the same color would be darker.
            NSApplication::sharedApplication(self.mtm()).effectiveAppearance().performAsCurrentDrawingAppearance(&paint);
        }
    }
);

impl ClipCell {
    pub fn new(mtm: MainThreadMarker) -> Retained<ClipCell> {
        let icon = NSImageView::new(mtm);
        icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        let title = label(mtm, "", 13.0, &NSColor::labelColor());
        // SAFETY: AppKit font weight constant.
        title.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, unsafe { NSFontWeightMedium })));
        let subtitle = label(mtm, "", 11.0, &NSColor::secondaryLabelColor());
        let key = label(mtm, "", 11.0, &NSColor::tertiaryLabelColor());
        key.setAlignment(NSTextAlignment::Right);
        let this = Self::alloc(mtm).set_ivars(CellIvars { icon, title, subtitle, key });
        // SAFETY: NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 100.0, ROW_HEIGHT)] };
        let v = this.ivars();
        this.addSubview(&v.icon);
        for l in [&v.title, &v.subtitle, &v.key] {
            l.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            this.addSubview(l);
        }
        v.key.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        this
    }

    pub fn show(&self, width: f64, clip: &Clip, picture: Option<&NSImage>, wide: bool, nth: Option<usize>, now: i64) {
        let v = self.ivars();
        // Before its contents, which follow the width from here on.
        self.setFrameSize(NSSize::new(width, ROW_HEIGHT));
        v.icon.setImage(picture);
        let icon = if wide { rect(10.0, 4.0, 64.0, 36.0) } else { rect(10.0, 7.0, 24.0, 30.0) };
        v.icon.setFrame(icon);
        let x = 10.0 + icon.size.width + 10.0;
        let title = clip_title(clip);
        v.title.setStringValue(&NSString::from_str(&title));
        v.subtitle.setStringValue(&NSString::from_str(&clip_subtitle(clip, now)));
        v.title.setFrame(rect(x, 22.0, width - x - 44.0, 17.0));
        v.subtitle.setFrame(rect(x, 6.0, width - x - 44.0, 15.0));
        v.key.setStringValue(&NSString::from_str(&nth.map(|n| format!("⌘{n}")).unwrap_or_default()));
        v.key.setFrame(rect(width - 42.0, 14.0, 32.0, 15.0));
    }
}

define_class!(
    // SAFETY: NSTableRowView may be subclassed and ClipRow has no Drop.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ClipStackRow"]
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
    #[name = "ClipStackTable"]
    pub struct HoverTable;

    unsafe impl NSObjectProtocol for HoverTable {}

    impl HoverTable {
        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
            if self.trackingAreas().is_empty() {
                let options = NSTrackingAreaOptions::MouseMoved
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect;
                // SAFETY: the owner is this view, which owns the area.
                let area = unsafe {
                    NSTrackingArea::initWithRect_options_owner_userInfo(
                        NSTrackingArea::alloc(), rect(0.0, 0.0, 0.0, 0.0), options, Some(self), None,
                    )
                };
                self.addTrackingArea(&area);
            }
        }

        /// The row under the mouse is selected, as in a menu.
        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let row = self.rowAtPoint(self.convertPoint_fromView(event.locationInWindow(), None));
            app().with_panel(|p| p.hover(row));
        }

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
    #[name = "ClipStackFlipped"]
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
