//! The history panel: search field, filters and list. Built when it opens and
//! thrown away when it closes, so it costs no memory while hidden.

use crate::app::app;
use crate::preview::{MAX_ROOM, Preview};
use crate::strings::tr;
use crate::system;
use crate::views::{self, ClipCell, ClipRow, HoverTable, IconButton, Sizes, rect};
use copylatch_core::{Arrangement, Kind, PanelPosition, Query, Row, Settings, Tint};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityMenuButtonRole, NSAutoresizingMaskOptions, NSBackingStoreType, NSBezelStyle,
    NSButton, NSButtonType, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSControlTextEditingDelegate,
    NSDragOperation, NSDraggingInfo, NSDraggingSession, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType,
    NSFocusRingType, NSFont, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSPanel, NSPasteboard, NSPasteboardItem,
    NSPasteboardTypeFileURL, NSPasteboardTypeString, NSPasteboardWriting, NSPopUpMenuWindowLevel, NSScreen,
    NSScrollView, NSSearchField, NSSearchFieldDelegate, NSTableCellView, NSTableColumn, NSTableRowView, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTableViewDropOperation, NSTableViewStyle, NSTextAlignment,
    NSTextField, NSTextFieldDelegate, NSTextView, NSUserInterfaceItemIdentification, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindowCollectionBehavior, NSWindowDelegate, NSWindowOrderingMode, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSData, NSIndexSet, NSInteger, NSIntersectionRect, NSNotification, NSObject, NSObjectNSDelayedPerforming,
    NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString, NSURL, ns_string,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

pub const WIDTH: f64 = 420.0;
pub const MARGIN: f64 = 8.0;
const MAX_LIST: f64 = 480.0;
const MIN_LIST: f64 = 180.0;
const TOP: f64 = 76.0;
const FOOTER: f64 = 32.0;
/// Between a filter and the next.
const GAP: f64 = 6.0;
/// At the right of the text in the footer.
const BUTTONS: f64 = 112.0;
pub const RADIUS: f64 = 14.0;

const FILTERS: [Option<Kind>; 5] = [None, Some(Kind::Text), Some(Kind::Image), Some(Kind::Link), Some(Kind::File)];

/// A line of the list: a section title or a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Header(Section),
    Clip { id: i64, nth: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Pinned,
    Today,
    Yesterday,
    Week,
    Older,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::Pinned => tr().pinned,
            Section::Today => tr().today,
            Section::Yesterday => tr().yesterday,
            Section::Week => tr().last_week,
            Section::Older => tr().older,
        }
    }
}

/// Groups rows, already sorted, under section titles.
fn sections(rows: &[Row], now: i64) -> Vec<Entry> {
    let (today, yesterday, week) = (system::day_start(now, 0), system::day_start(now, 1), system::day_start(now, 7));
    let mut out = Vec::with_capacity(rows.len() + 5);
    let mut last = None;
    for (n, r) in rows.iter().enumerate() {
        let s = match r.last_at {
            _ if r.pinned => Section::Pinned,
            t if t >= today => Section::Today,
            t if t >= yesterday => Section::Yesterday,
            t if t >= week => Section::Week,
            _ => Section::Older,
        };
        if last != Some(s) {
            out.push(Entry::Header(s));
            last = Some(s);
        }
        out.push(Entry::Clip { id: r.id, nth: n as u32 + 1 });
    }
    out
}

/// The rows of the pinned clips on show, which are always at the top.
fn pinned(entries: &[Entry]) -> Range<usize> {
    if entries.first() != Some(&Entry::Header(Section::Pinned)) {
        return 0..0;
    }
    1..1 + entries[1..].iter().take_while(|e| matches!(e, Entry::Clip { .. })).count()
}

/// Where a pinned clip goes when it is dropped above a row, or on it: the row that will
/// be under it, and the clip whose place it takes. On another clip, it takes its place.
/// Nothing unless it is pinned and so is what is around there.
fn place(entries: &[Entry], id: i64, row: usize, on: bool) -> Option<(usize, i64)> {
    let rows = pinned(entries);
    let from = rows.clone().find(|r| matches!(entries[*r], Entry::Clip { id: i, .. } if i == id))?;
    let gap = match row {
        // The title is part of the first place.
        0 => 1,
        r if on && r > from && r < rows.end => r + 1,
        r => r,
    };
    // The end of the section is a place too.
    let to = if gap > from { gap - 1 } else { gap };
    match entries.get(to).filter(|_| gap <= rows.end)? {
        Entry::Clip { id, .. } => Some((gap, *id)),
        Entry::Header(_) => None,
    }
}

/// Seconds that the selection rests on a clip before its preview comes.
const REST: f64 = 0.12;
/// Seconds that a picture stays large without the mouse, which may only be on its
/// way from the list to the preview.
const LINGER: f64 = 0.25;
/// More seconds than the preview needs to grow.
const GROWN_AFTER: f64 = 0.5;
/// Seconds without changes after which the panel has been moved or resized.
const SETTLE_AFTER: f64 = 0.15;
/// A click may slip by this many points without moving or resizing the panel for good,
/// or dragging a clip.
pub const SLIP: f64 = 5.0;

/// Brings a window inside an area. It gets smaller only if there is no other way.
fn fit(window: NSRect, area: NSRect) -> NSRect {
    let (width, height) = (window.size.width.min(area.size.width), window.size.height.min(area.size.height));
    let x = window.origin.x.min(area.max().x - width).max(area.origin.x);
    let top = window.max().y.min(area.max().y).max(area.origin.y + height);
    rect(x, top - height, width, height)
}

/// Where the user may leave the panel: anywhere but over the menu bar.
fn below_menu_bar(screen: &NSScreen) -> NSRect {
    let all = screen.frame();
    rect(all.origin.x, all.origin.y, all.size.width, screen.visibleFrame().max().y - all.origin.y)
}

/// The top left corner of the menu of a button: below it, or above when there is
/// no room. Left to itself, macOS would push the menu up under the pointer, with
/// Quit right there for whoever lets the button go.
fn menu_corner(button: NSRect, menu: NSSize, area: NSRect) -> NSPoint {
    const GAP: f64 = 4.0;
    let below = button.origin.y - GAP;
    let fits = below - menu.height >= area.origin.y;
    NSPoint::new(button.origin.x, if fits { below } else { button.max().y + GAP + menu.height })
}

/// What kind of file an address leads to, without looking at the file. Folders end
/// with a slash.
fn file_type(url: &str) -> &str {
    let name = url.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    match name.rsplit_once('.') {
        Some((before, extension)) if !before.is_empty() => extension,
        _ if url.ends_with('/') => "public.folder",
        _ => "public.data",
    }
}

const WHOLE: f64 = 1_000_000.0;

/// The top left corner of a window as `Arrangement` keeps it. That corner,
/// because a longer or shorter list moves the bottom.
fn spot(window: NSRect, screen: NSRect) -> (u32, u32) {
    let part = |length: f64, whole: f64| (length / whole * WHOLE).round().clamp(0.0, WHOLE) as u32;
    let from_top = screen.max().y - window.max().y;
    (part(window.origin.x - screen.origin.x, screen.size.width), part(from_top, screen.size.height))
}

fn corner(spot: (u32, u32), screen: NSRect) -> NSPoint {
    let length = |part: u32, whole: f64| f64::from(part) / WHOLE * whole;
    let (x, from_top) = (length(spot.0, screen.size.width), length(spot.1, screen.size.height));
    NSPoint::new((screen.origin.x + x).round(), (screen.max().y - from_top).round())
}

/// What is left to remember when the user takes the window from a frame to another.
fn rearrange(mine: Arrangement, before: NSRect, now: NSRect, screen: NSRect) -> Arrangement {
    // Something already changed on purpose follows the hand exactly.
    let counts = |by: f64, mine: bool| by.abs() > if mine { 0.0 } else { SLIP };
    // Pulling an edge leaves the opposite one where it was: the panel has not moved.
    let shift = |low: f64, high: f64| counts(low.abs().min(high.abs()), mine.spot.is_some());
    let moved = shift(now.min().x - before.min().x, now.max().x - before.max().x)
        || shift(now.min().y - before.min().y, now.max().y - before.max().y);
    let side = |mine: Option<u32>, before: f64, now: f64| {
        if counts(now - before, mine.is_some()) { Some(now.round() as u32) } else { mine }
    };
    Arrangement {
        spot: (moved || mine.spot.is_some()).then(|| spot(now, screen)),
        width: side(mine.width, before.size.width, now.size.width),
        height: side(mine.height, before.size.height, now.size.height),
    }
}

define_class!(
    // SAFETY: NSPanel may be subclassed and KeyPanel has no Drop.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchPanel"]
    struct KeyPanel;

    unsafe impl NSObjectProtocol for KeyPanel {}

    impl KeyPanel {
        /// Borderless windows refuse the keyboard unless told otherwise.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool { true }

        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            if event.r#type() == NSEventType::KeyDown && app().with_panel(|p| p.key(event)) == Some(true) {
                return;
            }
            // SAFETY: same signature as the overridden method.
            unsafe { msg_send![super(self), sendEvent: event] }
        }
    }
);

/// What decides the usual place of the panel, as it was on opening.
struct Opening {
    mouse: NSPoint,
    /// Frame of the menu bar icon, when there is one.
    icon: Option<NSRect>,
    from_icon: bool,
}

/// What a pinned clip with nothing to give to other apps is dragged as, only to put it
/// in another place. No other app knows this type.
pub const PLACE_ONLY: &str = "io.github.antka5.clipstack.place";

/// Something that can be dragged into another app.
type Writer = Retained<ProtocolObject<dyn NSPasteboardWriting>>;

pub struct Ivars {
    sizes: Sizes,
    window: Retained<KeyPanel>,
    table: Retained<HoverTable>,
    search: Retained<NSSearchField>,
    empty: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    pause: OnceCell<Retained<IconButton>>,
    /// Only there when it has something to undo.
    reset: OnceCell<Retained<IconButton>>,
    chips: RefCell<Vec<Retained<NSButton>>>,
    entries: RefCell<Vec<Entry>>,
    filter: Cell<usize>,
    icons: RefCell<HashMap<String, Option<Retained<NSImage>>>>,
    preview: RefCell<Option<Rc<Preview>>>,
    preview_left: Cell<bool>,
    /// The clip under the mouse, in the list or in the preview. Its picture is large.
    pointed: Cell<Option<i64>>,
    /// Where the mouse was when it stopped counting, for example at the last key.
    resting: Cell<NSPoint>,
    /// What is being dragged besides the first file, until the drag begins.
    also_dragged: RefCell<Vec<Writer>>,
    /// The clip being dragged. By name and not by row: a new copy may move the rows.
    in_hand: Cell<Option<i64>>,
    opening: Opening,
    /// Without the changes of the user.
    usual_size: Cell<NSSize>,
    /// The last frame we know about. A different one comes from the user.
    known: Cell<NSRect>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Panel has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchPanelController"]
    #[ivars = Ivars]
    pub struct Panel;

    unsafe impl NSObjectProtocol for Panel {}

    unsafe impl NSTableViewDataSource for Panel {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _: &NSTableView) -> NSInteger { self.ivars().entries.borrow().len() as NSInteger }

        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn drag_item(&self, _: &NSTableView, row: NSInteger) -> Option<Writer> { self.drag_first(row) }

        /// A row can only give one thing. The other files of a clip join it here.
        #[unsafe(method(tableView:draggingSession:willBeginAtPoint:forRowIndexes:))]
        fn drag_begins(&self, _: &NSTableView, session: &NSDraggingSession, _: NSPoint, rows: &NSIndexSet) {
            self.drag_others(&session.draggingPasteboard());
            self.take(rows.firstIndex() as NSInteger);
            // The clip leaves with the mouse, maybe for a place behind a large preview.
            self.ignore_mouse();
            self.resize_preview();
        }

        #[unsafe(method(tableView:draggingSession:endedAtPoint:operation:))]
        fn drag_ended(&self, _: &NSTableView, _: &NSDraggingSession, _: NSPoint, _: NSDragOperation) {
            self.ivars().in_hand.set(None);
        }

        /// Only called when the row changes, or whether the mouse is on it or between it
        /// and the next.
        #[unsafe(method(tableView:validateDrop:proposedRow:proposedDropOperation:))]
        fn drag_moves(
            &self,
            table: &NSTableView,
            _: &ProtocolObject<dyn NSDraggingInfo>,
            row: NSInteger,
            how: NSTableViewDropOperation,
        ) -> NSDragOperation {
            match self.landing(row, how) {
                Some((_, gap, _)) => {
                    // The line that macOS draws is always between two clips.
                    table.setDropRow_dropOperation(gap as NSInteger, NSTableViewDropOperation::Above);
                    NSDragOperation::Move
                }
                None => NSDragOperation::None,
            }
        }

        #[unsafe(method(tableView:acceptDrop:row:dropOperation:))]
        fn dropped(
            &self,
            _: &NSTableView,
            _: &ProtocolObject<dyn NSDraggingInfo>,
            row: NSInteger,
            how: NSTableViewDropOperation,
        ) -> bool {
            let landing = self.landing(row, how);
            if let Some((id, _, to)) = landing {
                self.move_pinned(id, to);
            }
            landing.is_some()
        }
    }

    unsafe impl NSControlTextEditingDelegate for Panel {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _: &NSNotification) { self.search() }
    }
    unsafe impl NSTextFieldDelegate for Panel {}
    unsafe impl NSSearchFieldDelegate for Panel {}

    unsafe impl NSTableViewDelegate for Panel {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(&self, _: &NSTableView, _: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<NSView>> {
            self.cell(row)
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_view(&self, _: &NSTableView, _: NSInteger) -> Option<Retained<NSTableRowView>> {
            Some(Retained::into_super(ClipRow::new(self.mtm())))
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn height(&self, _: &NSTableView, row: NSInteger) -> f64 {
            match self.entry(row) {
                Some(Entry::Header(_)) => self.ivars().sizes.header,
                _ => self.ivars().sizes.row,
            }
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select(&self, _: &NSTableView, row: NSInteger) -> bool {
            self.is_clip(row)
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _: &NSNotification) { self.schedule_preview(REST) }
    }

    unsafe impl NSWindowDelegate for Panel {
        #[unsafe(method(windowDidResignKey:))]
        fn resigned_key(&self, _: &NSNotification) {
            // Tests run unattended, where any other window may take the keyboard.
            if app().live() {
                app().close_panel();
            }
        }

        #[unsafe(method(windowDidMove:))]
        fn moved(&self, _: &NSNotification) { self.soon(sel!(settle:), SETTLE_AFTER) }

        #[unsafe(method(windowDidResize:))]
        fn resized(&self, _: &NSNotification) {
            self.ivars().window.invalidateShadow();
            // It steps aside, instead of running after the edge.
            self.close_preview();
            self.soon(sel!(settle:), SETTLE_AFTER);
        }
    }

    unsafe impl NSMenuDelegate for Panel {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) { self.fill_menu(menu) }

        /// An open menu keeps the mouse for itself, so nobody tells that it has left.
        #[unsafe(method(menuDidClose:))]
        fn menu_closed(&self, _: &NSMenu) { self.ignore_mouse() }
    }

    impl Panel {
        #[unsafe(method(rowClicked:))]
        fn row_clicked(&self, _: Option<&AnyObject>) {
            if let Some(Entry::Clip { id, .. }) = self.entry(self.ivars().table.clickedRow()) {
                let plain = NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Shift);
                app().use_clip(id, plain, true);
            }
        }

        #[unsafe(method(chipClicked:))]
        fn chip_clicked(&self, sender: &NSButton) { self.set_filter(sender.tag() as usize) }

        #[unsafe(method(updatePreview:))]
        fn update_preview_action(&self, _: Option<&AnyObject>) { self.update_preview() }

        #[unsafe(method(resizePreview:))]
        fn resize_preview_action(&self, _: Option<&AnyObject>) { self.resize_preview() }

        /// Called by the screen at every refresh, and once by a timer: a screen that
        /// sleeps calls nobody.
        #[unsafe(method(growPreview:))]
        fn grow_preview(&self, screen: Option<&AnyObject>) {
            let preview = self.ivars().preview.borrow().clone();
            if let Some(p) = preview {
                p.grow(screen.is_none());
            }
        }

        // The mouse over the preview.
        #[unsafe(method(mouseEntered:))]
        fn entered_preview(&self, event: &NSEvent) { self.hover_preview(Some(event)) }

        #[unsafe(method(mouseMoved:))]
        fn moved_on_preview(&self, event: &NSEvent) { self.hover_preview(Some(event)) }

        #[unsafe(method(mouseExited:))]
        fn left_preview(&self, _: &NSEvent) { self.hover_preview(None) }

        #[unsafe(method(settle:))]
        fn settle_action(&self, _: Option<&AnyObject>) {
            let dragging = app().live() && NSEvent::pressedMouseButtons() & 1 == 1;
            if dragging { self.soon(sel!(settle:), SETTLE_AFTER) } else { self.settle() }
        }

        #[unsafe(method(resetPanel:))]
        fn reset_panel(&self, _: Option<&AnyObject>) { app().reset_panel() }

        #[unsafe(method(togglePause:))]
        fn toggle_pause(&self, _: Option<&AnyObject>) { app().set_paused(!app().paused()) }

        #[unsafe(method(openMenu:))]
        fn open_menu(&self, gear: &IconButton) { self.show_gear_menu(gear) }

        #[unsafe(method(pasteClip:))]
        fn paste_clip(&self, _: Option<&AnyObject>) { self.act(|id| app().use_clip(id, false, true)) }

        #[unsafe(method(pastePlain:))]
        fn paste_plain(&self, _: Option<&AnyObject>) { self.act(|id| app().use_clip(id, true, true)) }

        #[unsafe(method(copyClip:))]
        fn copy_clip(&self, _: Option<&AnyObject>) { self.act(|id| app().use_clip(id, false, false)) }

        #[unsafe(method(pinClip:))]
        fn pin_clip(&self, _: Option<&AnyObject>) { self.act(|id| app().toggle_pin(id)) }

        #[unsafe(method(deleteClip:))]
        fn delete_clip(&self, _: Option<&AnyObject>) { self.act(|id| app().delete(id)) }

        #[unsafe(method(saveClip:))]
        fn save_clip(&self, _: Option<&AnyObject>) { self.act(|id| app().save_image(id)) }

        #[unsafe(method(openSource:))]
        fn open_source(&self, _: Option<&AnyObject>) { self.act(|id| app().open_source(id)) }

        #[unsafe(method(ignoreApp:))]
        fn ignore_app(&self, _: Option<&AnyObject>) {
            self.act(|id| {
                let clip = app().store().clip(id).ok().flatten();
                if let Some(bundle) = clip.and_then(|c| c.app_id) {
                    app().ignore_app(&bundle);
                }
            });
        }
    }
);

/// The most useful keys and what they do.
fn keys() -> String {
    let t = tr();
    let choose = if app().settings().paste_directly { t.key_paste } else { t.key_copy };
    format!("↩ {choose}    ⇧↩ {}    ⌘P {}", t.key_plain, t.key_pin)
}

/// A translucent, rounded, floating window that never activates the app.
pub fn glass(mtm: MainThreadMarker, window: &NSPanel, size: NSSize) -> Retained<NSVisualEffectView> {
    // SAFETY: the window is owned by a Retained, which releases it.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setLevel(NSPopUpMenuWindowLevel);
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(true);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Transient,
    );
    let glass =
        NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), rect(0.0, 0.0, size.width, size.height));
    glass.setMaterial(NSVisualEffectMaterial::Popover);
    glass.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    glass.setState(NSVisualEffectState::Active);
    glass.setMaskImage(Some(&views::corner_mask(RADIUS)));
    window.setContentView(Some(&glass));
    glass
}

impl Panel {
    /// `icon` is the frame of the menu bar icon, when there is one.
    pub fn new(mtm: MainThreadMarker, icon: Option<NSRect>, from_icon: bool) -> Retained<Panel> {
        // SAFETY: NSWindow's designated initializer.
        let window: Retained<KeyPanel> = unsafe {
            msg_send![
                KeyPanel::alloc(mtm),
                initWithContentRect: rect(0.0, 0.0, WIDTH, 400.0),
                styleMask: NSWindowStyleMask::Borderless
                    | NSWindowStyleMask::NonactivatingPanel
                    | NSWindowStyleMask::Resizable,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        window.setMovableByWindowBackground(true);
        let soft = views::soft_text();
        let this = Self::alloc(mtm).set_ivars(Ivars {
            sizes: Sizes::chosen(),
            window,
            table: HoverTable::new(mtm),
            search: NSSearchField::new(mtm),
            empty: views::label(mtm, "", 13.0, &soft),
            hint: views::label(mtm, "", 11.0, &soft),
            pause: OnceCell::new(),
            reset: OnceCell::new(),
            chips: RefCell::default(),
            entries: RefCell::default(),
            filter: Cell::new(0),
            icons: RefCell::default(),
            preview: RefCell::new(None),
            preview_left: Cell::new(false),
            pointed: Cell::new(None),
            resting: Cell::default(),
            also_dragged: RefCell::default(),
            in_hand: Cell::new(None),
            // For the self-tests, a corner of the main screen.
            opening: Opening {
                mouse: if app().live() { NSEvent::mouseLocation() } else { NSPoint::ZERO },
                icon,
                from_icon,
            },
            usual_size: Cell::default(),
            known: Cell::default(),
        });
        // SAFETY: NSObject's designated initializer.
        let this: Retained<Panel> = unsafe { msg_send![super(this), init] };
        this.load();
        this.build();
        this
    }

    /// Lays everything out at the usual size. From there the contents follow the window.
    fn build(&self) {
        use NSAutoresizingMaskOptions as Follow;
        let mtm = self.mtm();
        let v = self.ivars();
        let content: f64 = v
            .entries
            .borrow()
            .iter()
            .map(|e| if matches!(e, Entry::Header(_)) { v.sizes.header } else { v.sizes.row })
            .sum();
        let list = content.clamp(MIN_LIST, MAX_LIST);
        let size = NSSize::new(WIDTH, TOP + list + FOOTER + MARGIN);
        v.usual_size.set(size);
        // Before its contents, or they would take the change for a resize.
        v.window.setContentSize(size);
        let page = glass(mtm, &v.window, size);

        v.search.setFrame(rect(MARGIN + 2.0, size.height - 38.0, WIDTH - 2.0 * MARGIN - 4.0, 28.0));
        v.search.setAutoresizingMask(Follow::ViewWidthSizable | Follow::ViewMinYMargin);
        v.search.setPlaceholderString(Some(&NSString::from_str(tr().search)));
        v.search.setFocusRingType(NSFocusRingType::None);
        v.search.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        // SAFETY: the delegate is this object, which outlives its views.
        unsafe { v.search.setDelegate(Some(ProtocolObject::from_ref(self))) };
        page.addSubview(&v.search);

        let names = [tr().all, tr().text, tr().images, tr().links, tr().files];
        // Together in a view of their own, which stays in the middle of the panel.
        let group = NSView::new(mtm);
        let mut wide = 0.0;
        for (i, name) in names.iter().enumerate() {
            // SAFETY: the action exists on this class.
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(name),
                    Some(self),
                    Some(sel!(chipClicked:)),
                    mtm,
                )
            };
            b.setButtonType(NSButtonType::PushOnPushOff);
            b.setBezelStyle(NSBezelStyle::AccessoryBar);
            b.setTag(i as NSInteger);
            b.setRefusesFirstResponder(true);
            b.sizeToFit();
            let w = b.frame().size.width;
            if i > 0 {
                wide += GAP;
            }
            b.setFrame(rect(wide, 0.0, w, 22.0));
            wide += w;
            group.addSubview(&b);
            v.chips.borrow_mut().push(b);
        }
        self.mark_filter();

        group.setFrame(rect((WIDTH - wide) / 2.0, size.height - 69.0, wide, 22.0));
        group.setAutoresizingMask(Follow::ViewMinXMargin | Follow::ViewMaxXMargin | Follow::ViewMinYMargin);
        page.addSubview(&group);

        let area = rect(MARGIN, FOOTER + MARGIN, WIDTH - 2.0 * MARGIN, list);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), area);
        scroll.setAutoresizingMask(Follow::ViewWidthSizable | Follow::ViewHeightSizable);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        let t = &v.table;
        t.setFrame(rect(0.0, 0.0, area.size.width, list));
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("clip"));
        column.setWidth(area.size.width);
        t.addTableColumn(&column);
        t.setHeaderView(None);
        t.setStyle(NSTableViewStyle::Plain);
        t.setIntercellSpacing(NSSize::new(0.0, 0.0));
        t.setBackgroundColor(&NSColor::clearColor());
        t.setAllowsEmptySelection(true);
        t.setFocusRingType(NSFocusRingType::None);
        t.setDraggingSourceOperationMask_forLocal(NSDragOperation::Copy, false);
        // What clips are dragged as. Those of other apps are refused later.
        // SAFETY: the constants are AppKit's own.
        let kinds = unsafe { [NSPasteboardTypeString, NSPasteboardTypeFileURL, ns_string!(PLACE_ONLY)] };
        t.registerForDraggedTypes(&NSArray::from_slice(&kinds));
        // SAFETY: all of these point to this object, which outlives its views,
        // and it implements the action.
        unsafe {
            t.setDataSource(Some(ProtocolObject::from_ref(self)));
            t.setDelegate(Some(ProtocolObject::from_ref(self)));
            t.setTarget(Some(self));
            t.setAction(Some(sel!(rowClicked:)));
        }
        let menu = NSMenu::new(mtm);
        menu.setDelegate(Some(ProtocolObject::from_ref(self)));
        // SAFETY: a menu built and used on the main thread.
        unsafe { t.setMenu(Some(&menu)) };
        scroll.setDocumentView(Some(t));
        page.addSubview(&scroll);
        // Scroll bars that always show, as with a mouse, take some of the width.
        t.sizeLastColumnToFit();

        v.empty.setAlignment(NSTextAlignment::Center);
        v.empty.setFrame(rect(20.0, FOOTER + MARGIN + list / 2.0 - 10.0, WIDTH - 40.0, 20.0));
        v.empty.setAutoresizingMask(Follow::ViewWidthSizable | Follow::ViewMinYMargin | Follow::ViewMaxYMargin);
        page.addSubview(&v.empty);

        v.hint.setFrame(rect(MARGIN + 10.0, 11.0, WIDTH - BUTTONS, 15.0));
        v.hint.setAutoresizingMask(Follow::ViewWidthSizable);
        page.addSubview(&v.hint);
        let gear = views::icon_button(mtm, "gearshape", tr().settings_and_more, self, sel!(openMenu:));
        // As every menu does, it opens when the button goes down. Then one can keep
        // it down, reach an item and let it go there.
        gear.sendActionOn(NSEventMask::LeftMouseDown);
        // SAFETY: the constant is AppKit's own.
        gear.setAccessibilityRole(Some(unsafe { NSAccessibilityMenuButtonRole }));
        let pause = views::icon_button(mtm, "pause.circle", "", self, sel!(togglePause:));
        let reset = views::icon_button(mtm, "arrow.counterclockwise", tr().reset_panel, self, sel!(resetPanel:));
        for (b, from_right) in [(&gear, 34.0), (&pause, 62.0), (&reset, 90.0)] {
            b.setFrame(rect(WIDTH - from_right, 6.0, 26.0, 26.0));
            b.setAutoresizingMask(Follow::ViewMinXMargin);
            page.addSubview(b);
        }
        let _ = v.pause.set(pause);
        let _ = v.reset.set(reset);

        // The narrowest that shows every filter, and the footer whatever it says.
        let footer = [keys(), tr().paused.to_string()].map(|s| {
            v.hint.setStringValue(&NSString::from_str(&s));
            // Margins included, which `intrinsicContentSize` leaves out.
            v.hint.cell().map_or(0.0, |c| c.cellSize().width) + BUTTONS
        });
        let least = footer.into_iter().fold(wide + 2.0 * (MARGIN + 2.0), f64::max).ceil();
        // The shortest one can make by hand has a title and two clips.
        let shortest = v.sizes.header + 2.0 * v.sizes.row;
        v.window.setMinSize(NSSize::new(least, TOP + shortest + FOOTER + MARGIN));
        self.update_footer();
        self.update_empty();
        self.arrange();
    }

    // MARK: Place and size

    /// As the user left the panel, or else as usual.
    pub fn arrange(&self) {
        let v = self.ivars();
        let settings = app().settings();
        let (mine, opening) = (settings.panel, &v.opening);
        let position = if opening.from_icon { PanelPosition::MenuBar } else { settings.position };
        let anchor = match (position, opening.icon) {
            (PanelPosition::MenuBar, Some(i)) if mine.spot.is_none() => NSPoint::new(i.origin.x, i.origin.y - 4.0),
            _ => opening.mouse,
        };
        let screens = NSScreen::screens(self.mtm());
        let holds = |s: &NSScreen, p: NSPoint| {
            let f = s.frame();
            (f.origin.x..=f.origin.x + f.size.width).contains(&p.x)
                && (f.origin.y..=f.origin.y + f.size.height).contains(&p.y)
        };
        let Some(screen) = screens.iter().find(|s| holds(s, anchor)).or_else(|| screens.firstObject()) else { return };
        let (usual, least) = (v.usual_size.get(), v.window.minSize());
        let width = mine.width.map_or(usual.width, f64::from).max(least.width);
        let height = mine.height.map_or(usual.height, f64::from).max(least.height);
        let area = screen.visibleFrame();
        // Our own choices keep away from the edges. The user may not want to.
        let inside = rect(
            area.origin.x + MARGIN,
            area.origin.y + MARGIN,
            area.size.width - 2.0 * MARGIN,
            area.size.height - MARGIN - 4.0,
        );
        let (corner, room) = match (mine.spot, position) {
            (Some(spot), _) => (corner(spot, screen.frame()), below_menu_bar(&screen)),
            (None, PanelPosition::Center) => {
                (NSPoint::new(area.mid().x - width / 2.0, area.mid().y + height / 2.0), inside)
            }
            (None, _) => (anchor, inside),
        };
        self.put(fit(rect(corner.x, corner.y - height, width, height), room), &screen);
    }

    fn put(&self, frame: NSRect, screen: &NSScreen) {
        let v = self.ivars();
        v.window.setFrame_display(frame, false);
        // Asked back, because macOS may align it to the pixels.
        v.known.set(v.window.frame());
        // One side for all previews, or they would jump around while browsing.
        let area = screen.visibleFrame();
        let (room_left, room_right) = (frame.origin.x - area.origin.x, area.max().x - frame.max().x);
        v.preview_left.set(room_right < MAX_ROOM && room_left > room_right);
        if let Some(b) = v.reset.get() {
            b.setHidden(app().settings().panel == Arrangement::default());
        }
        if v.window.isVisible() {
            self.schedule_preview(0.0);
        }
    }

    /// Remembers what the user did to the window, if anything, and brings it back
    /// when a part of it is outside the screen.
    fn settle(&self) {
        let v = self.ivars();
        let (now, before) = (v.window.frame(), v.known.get());
        let Some(screen) = v.window.screen().filter(|_| now != before) else {
            // An edge put back where it was closed the preview all the same.
            if v.preview.borrow().is_none() {
                self.schedule_preview(0.0);
            }
            return;
        };
        let room = below_menu_bar(&screen);
        // Moved outside, it comes back whole. Pulled outside, it ends at the edge.
        let frame = fit(if now.size == before.size { now } else { NSIntersectionRect(now, room) }, room);
        let s = app().settings();
        let panel = rearrange(s.panel, before, frame, screen.frame());
        if panel != s.panel {
            app().apply(Settings { panel, ..s });
        }
        self.put(frame, &screen);
    }

    pub fn show(&self) {
        let v = self.ivars();
        v.table.reloadData();
        self.start_over();
        crate::app::present(&v.window, true);
        v.window.makeFirstResponder(Some(&v.search));
        let tint = app().look().tint;
        let editor = v.search.currentEditor().and_then(|e| e.downcast::<NSTextView>().ok());
        if let Some(e) = editor.filter(|_| tint != Tint::Mac) {
            e.setInsertionPointColor(Some(&views::color(tint)));
        }
        v.known.set(v.window.frame());
        // Set last, or activation changes while opening would close it.
        v.window.setDelegate(Some(ProtocolObject::from_ref(self)));
    }

    pub fn close(&self) {
        let v = self.ivars();
        self.settle();
        // SAFETY: cancels only requests made by this object.
        unsafe { NSObject::cancelPreviousPerformRequestsWithTarget(self) };
        v.window.setDelegate(None);
        // SAFETY: clearing references to this object before it goes away.
        unsafe {
            v.search.setDelegate(None);
            v.table.setDataSource(None);
            v.table.setDelegate(None);
            v.table.setTarget(None);
        }
        self.close_preview();
        v.window.orderOut(None);
        v.window.setContentView(None);
        v.window.close();
        v.icons.borrow_mut().clear();
        *v.entries.borrow_mut() = Vec::new();
    }

    // MARK: Contents

    fn load(&self) {
        let v = self.ivars();
        let query = Query::parse(&v.search.stringValue().to_string());
        let rows = app().store().rows(&query, FILTERS[v.filter.get()]).unwrap_or_else(|e| {
            eprintln!("copylatch: cannot read the history: {e}");
            Vec::new()
        });
        *v.entries.borrow_mut() = sections(&rows, system::now());
    }

    fn refill(&self) {
        self.load();
        self.ivars().table.reloadData();
        self.update_empty();
    }

    /// Lists what is wanted now, from the top.
    fn search(&self) {
        self.refill();
        self.start_over();
    }

    /// Reads the history again, keeping the selection where it was, if any.
    pub fn reload(&self) {
        let v = self.ivars();
        let (row, id) = (v.table.selectedRow(), self.selected());
        self.refill();
        // The selected clip is gone: stay on the same line.
        let near = || {
            let len = v.entries.borrow().len() as NSInteger;
            (row.clamp(0, (len - 1).max(0))..len).chain((0..row.clamp(0, len)).rev()).find(|r| self.is_clip(*r))
        };
        match id.and_then(|id| self.row_of(id).or_else(near)) {
            Some(r) => self.select(r),
            None => self.schedule_preview(0.0),
        }
    }

    fn update_empty(&self) {
        let v = self.ivars();
        let none = v.entries.borrow().is_empty();
        let searching = v.filter.get() != 0 || !v.search.stringValue().is_empty();
        let text = match (none, searching) {
            (false, _) => "",
            (true, true) => tr().no_results,
            (true, false) => tr().nothing_yet,
        };
        v.empty.setStringValue(&NSString::from_str(text));
        v.empty.setHidden(!none);
    }

    pub fn update_footer(&self) {
        let v = self.ivars();
        let paused = app().paused();
        let hint = if paused { tr().paused.to_string() } else { keys() };
        v.hint.setStringValue(&NSString::from_str(&hint));
        if let Some(b) = v.pause.get() {
            let (name, tip) = if paused { ("play.circle.fill", tr().resume) } else { ("pause.circle", tr().pause) };
            b.setImage(views::symbol(name, tip).as_deref());
            b.setToolTip(Some(&NSString::from_str(tip)));
            b.set_active(paused);
        }
    }

    fn entry(&self, row: NSInteger) -> Option<Entry> {
        usize::try_from(row).ok().and_then(|r| self.ivars().entries.borrow().get(r).copied())
    }

    pub fn is_clip(&self, row: NSInteger) -> bool {
        matches!(self.entry(row), Some(Entry::Clip { .. }))
    }

    fn row_of(&self, id: i64) -> Option<NSInteger> {
        let entries = self.ivars().entries.borrow();
        entries.iter().position(|e| matches!(e, Entry::Clip { id: i, .. } if *i == id)).map(|r| r as NSInteger)
    }

    pub fn selected(&self) -> Option<i64> {
        match self.entry(self.ivars().table.selectedRow()) {
            Some(Entry::Clip { id, .. }) => Some(id),
            _ => None,
        }
    }

    fn cell(&self, row: NSInteger) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let v = self.ivars();
        let width = v.table.frame().size.width;
        match self.entry(row)? {
            Entry::Header(s) => {
                let (height, scale) = (v.sizes.header, v.sizes.scale);
                let cell = NSTableCellView::initWithFrame(NSTableCellView::alloc(mtm), rect(0.0, 0.0, width, height));
                let l = views::label(mtm, s.title(), 11.0 * scale, &NSColor::secondaryLabelColor());
                // Short enough to never need all the width.
                l.setFrame(rect(10.0, 3.0, width.min(WIDTH) - 20.0, v.sizes.detail));
                cell.addSubview(&l);
                Some(Retained::into_super(cell))
            }
            Entry::Clip { id, nth } => {
                let clip = app().store().clip(id).ok().flatten()?;
                // SAFETY: only ClipCells are created with this identifier.
                let reused = unsafe { v.table.makeViewWithIdentifier_owner(ns_string!("clip"), None) };
                let cell = reused.and_then(|c| c.downcast::<ClipCell>().ok()).unwrap_or_else(|| {
                    let c = ClipCell::new(mtm, v.sizes);
                    c.setIdentifier(Some(ns_string!("clip")));
                    c
                });
                let thumb = if clip.kind == Kind::Image {
                    app().store().thumbnail(id).ok().flatten().and_then(|png| picture(&png))
                } else {
                    None
                };
                let wide = thumb.is_some();
                let image = thumb.or_else(|| self.icon(&clip));
                let nth = (nth <= 9).then_some(nth as usize);
                cell.show(width, &clip, image.as_deref(), wide, nth, system::now());
                Some(Retained::into_super(Retained::into_super(cell)))
            }
        }
    }

    /// Icon of the source app, or of the file type for files.
    fn icon(&self, clip: &copylatch_core::Clip) -> Option<Retained<NSImage>> {
        let key = match clip.kind {
            Kind::File => file_type(&app().store().first_file(clip.id).ok().flatten().unwrap_or_default()).to_string(),
            _ => clip.app_id.clone().unwrap_or_default(),
        };
        let load = || -> Option<Retained<NSImage>> {
            if clip.kind != Kind::File {
                let missing = || views::shrink(&*views::symbol("doc.on.clipboard", "")?, 24.0);
                return views::app_icon(&key, 24.0).or_else(missing);
            }
            // By type, not by path: looking at the file could make macOS ask for
            // access to the user's folders.
            #[allow(deprecated)]
            let icon = NSWorkspace::sharedWorkspace().iconForFileType(&NSString::from_str(&key));
            views::shrink(&icon, 24.0)
        };
        self.ivars()
            .icons
            .borrow_mut()
            .entry(format!("{:?} {key}", clip.kind == Kind::File))
            .or_insert_with(load)
            .clone()
    }

    fn drag_first(&self, row: NSInteger) -> Option<Writer> {
        let mut all = self.dragged(row).into_iter();
        let first = all.next();
        self.ivars().also_dragged.replace(all.collect());
        first.or_else(|| self.place_only(row))
    }

    /// Formatted text may come with no plain one. It cannot leave the panel, but if it
    /// is pinned it still has a place.
    fn place_only(&self, row: NSInteger) -> Option<Writer> {
        let row = usize::try_from(row).ok()?;
        if !pinned(&self.ivars().entries.borrow()).contains(&row) {
            return None;
        }
        let item = NSPasteboardItem::new();
        item.setData_forType(&NSData::new(), ns_string!(PLACE_ONLY));
        Some(ProtocolObject::from_retained(item))
    }

    fn drag_others(&self, board: &NSPasteboard) {
        let others = self.ivars().also_dragged.take();
        if !others.is_empty() {
            board.writeObjects(&NSArray::from_retained_slice(&others));
        }
    }

    /// What another app receives: every file or picture of the clip, or its text.
    fn dragged(&self, row: NSInteger) -> Vec<Writer> {
        let Some(Entry::Clip { id, .. }) = self.entry(row) else { return Vec::new() };
        let kind = app().store().clip(id).ok().flatten().map(|c| c.kind);
        let url = |u: Retained<NSURL>| -> Writer { ProtocolObject::from_retained(u) };
        match kind {
            Some(Kind::Image) => {
                let files = app().image_files(id);
                files
                    .iter()
                    .filter_map(|f| Some(url(NSURL::fileURLWithPath(&NSString::from_str(f.to_str()?)))))
                    .collect()
            }
            Some(Kind::File) => {
                let reps = app().store().representations(id).unwrap_or_default();
                let files = reps.iter().filter(|r| r.uti == copylatch_core::uti::FILE_URL);
                let files = files.filter_map(|r| std::str::from_utf8(&r.data).ok());
                files.filter_map(|f| NSURL::URLWithString(&NSString::from_str(f))).map(url).collect()
            }
            Some(Kind::Text | Kind::Link) => {
                let text = app().store().text(id, 10_000_000).ok().flatten();
                text.map(|t| ProtocolObject::from_retained(NSString::from_str(&t))).into_iter().collect()
            }
            None => Vec::new(),
        }
    }

    // MARK: Order of the pinned clips

    /// A row leaves with the mouse.
    fn take(&self, row: NSInteger) {
        let clip = self.entry(row).and_then(|e| if let Entry::Clip { id, .. } = e { Some(id) } else { None });
        self.ivars().in_hand.set(clip);
    }

    /// The clip being dragged and where it goes if it is dropped there, as in `place`.
    fn landing(&self, row: NSInteger, how: NSTableViewDropOperation) -> Option<(i64, usize, i64)> {
        let id = self.ivars().in_hand.get()?;
        let on = how == NSTableViewDropOperation::On;
        let (gap, to) = place(&self.ivars().entries.borrow(), id, usize::try_from(row).ok()?, on)?;
        Some((id, gap, to))
    }

    /// Moves the selected clip to the place of the one above or below, if both are pinned.
    fn nudge(&self, by: isize) {
        let to = self.selected().and_then(|id| {
            let row = (self.row_of(id)? + by) as usize;
            Some((id, place(&self.ivars().entries.borrow(), id, row, true)?.1))
        });
        if let Some((id, to)) = to {
            self.move_pinned(id, to);
        }
    }

    fn move_pinned(&self, id: i64, to: i64) {
        self.ignore_mouse();
        app().move_pinned(id, to);
        if let Some(row) = self.row_of(id) {
            self.show_row(row);
        }
    }

    // MARK: Selection

    fn select(&self, row: NSInteger) {
        let t = &self.ivars().table;
        // SAFETY: selecting a row by index has no memory requirements.
        let set = NSIndexSet::indexSetWithIndex(row as usize);
        t.selectRowIndexes_byExtendingSelection(&set, false);
        t.scrollRowToVisible(row);
    }

    /// The same, with the title above it when it is the first clip.
    fn show_row(&self, row: NSInteger) {
        self.select(row);
        if row == 1 {
            self.ivars().table.scrollRowToVisible(0);
        }
    }

    /// Back to the top of the list. Nothing is selected until the user points at a
    /// clip or moves to it, except for the best result of a search.
    fn start_over(&self) {
        let v = self.ivars();
        if !v.search.stringValue().is_empty() {
            return self.select_first();
        }
        self.ignore_mouse();
        // SAFETY: a change of selection with no sender is allowed.
        unsafe { v.table.deselectAll(None) };
        v.table.scrollRowToVisible(0);
        self.schedule_preview(0.0);
    }

    /// The clip at the top of the list.
    fn first(&self) -> Option<i64> {
        self.ivars().entries.borrow().iter().find_map(|e| match e {
            Entry::Clip { id, .. } => Some(*id),
            Entry::Header(_) => None,
        })
    }

    pub fn select_first(&self) {
        self.ignore_mouse();
        self.ivars().table.scrollRowToVisible(0);
        match (0..self.ivars().entries.borrow().len() as NSInteger).find(|r| self.is_clip(*r)) {
            Some(r) => self.show_row(r),
            None => self.schedule_preview(0.0),
        }
    }

    /// Moves by `step` clips, skipping titles. Single steps wrap around, and with
    /// nothing selected they start from either end.
    pub fn step(&self, step: isize) {
        let clips: Vec<NSInteger> =
            (0..self.ivars().entries.borrow().len() as NSInteger).filter(|r| self.is_clip(*r)).collect();
        if clips.is_empty() {
            return;
        }
        self.ignore_mouse();
        let row = self.ivars().table.selectedRow();
        let len = clips.len() as isize;
        let outside = if step == -1 { len } else { -1 };
        let at = clips.iter().position(|r| *r == row).map_or(outside, |p| p as isize);
        let next = if step.abs() == 1 { (at + step).rem_euclid(len) } else { (at + step).clamp(0, len - 1) };
        if next == 0 { self.select_first() } else { self.select(clips[next as usize]) }
    }

    /// From here on the mouse counts once it moves: a list that opens or scrolls
    /// under it, or a preview that comes there, means nothing.
    fn ignore_mouse(&self) {
        self.ivars().resting.set(NSEvent::mouseLocation());
        self.point_at(None);
    }

    fn mouse_counts(&self) -> bool {
        // Whoever runs the tests may move it over the panel.
        app().live() && NSEvent::mouseLocation() != self.ivars().resting.get()
    }

    /// The mouse is on a row, or on none.
    pub fn hover(&self, row: NSInteger) {
        if self.mouse_counts() {
            self.point_at_row(row);
        }
    }

    fn hover_preview(&self, event: Option<&NSEvent>) {
        if self.mouse_counts() {
            self.point_at_preview(event.map(|e| e.locationInWindow()));
        }
    }

    pub fn point_at_row(&self, row: NSInteger) {
        let clip = match self.entry(row) {
            Some(Entry::Clip { id, .. }) => Some(id),
            _ => None,
        };
        self.point_at(clip);
        if clip.is_some() && row != self.ivars().table.selectedRow() {
            let set = NSIndexSet::indexSetWithIndex(row as usize);
            self.ivars().table.selectRowIndexes_byExtendingSelection(&set, false);
        }
    }

    /// The same, on a point of the preview or outside it.
    pub fn point_at_preview(&self, at: Option<NSPoint>) {
        let preview = self.ivars().preview.borrow().clone();
        match (at, preview) {
            (Some(at), Some(p)) if p.is_on_picture(at) => self.point_at(self.selected()),
            (Some(_), _) => {}
            (None, _) => self.point_at(None),
        }
    }

    /// The picture of a clip is large only while the mouse is on it.
    pub fn point_at(&self, clip: Option<i64>) {
        if self.ivars().pointed.replace(clip) != clip {
            self.soon(sel!(resizePreview:), if clip.is_some() { REST } else { LINGER });
        }
    }

    fn resize_preview(&self) {
        let (id, preview) = (self.selected(), self.ivars().preview.borrow().clone());
        if id.zip(preview).is_some_and(|(id, p)| p.differs(id, self.points_at(id))) {
            self.update_preview();
        }
    }

    fn points_at(&self, clip: i64) -> bool {
        self.ivars().pointed.get() == Some(clip)
    }

    pub fn set_filter(&self, index: usize) {
        let v = self.ivars();
        v.filter.set(index % FILTERS.len());
        self.mark_filter();
        self.search();
    }

    /// The filter in use has the same color as the selected clip. Only the one of
    /// the Mac comes by itself.
    fn mark_filter(&self) {
        let tint = app().look().tint;
        for (i, b) in self.ivars().chips.borrow().iter().enumerate() {
            let on = i == self.ivars().filter.get();
            b.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
            if tint != Tint::Mac {
                views::fill(b, on.then(|| views::color(tint)).as_deref(), 6.0);
                b.setBordered(!on);
                b.setContentTintColor(on.then(|| views::color_over(tint)).as_deref());
            }
        }
    }

    // MARK: Keyboard

    /// Handles a key before the search field sees it. True when consumed.
    pub fn key(&self, event: &NSEvent) -> bool {
        let v = self.ivars();
        let editor = v.search.currentEditor().and_then(|e| e.downcast::<NSTextView>().ok());
        // Never interfere with accents and Asian input methods while composing.
        if editor.as_ref().is_some_and(|e| {
            let marked: bool = unsafe { msg_send![&**e, hasMarkedText] };
            marked
        }) {
            return false;
        }
        let flags = event.modifierFlags();
        let command = flags.contains(NSEventModifierFlags::Command);
        let shift = flags.contains(NSEventModifierFlags::Shift);
        let control = flags.contains(NSEventModifierFlags::Control);
        let option = flags.contains(NSEventModifierFlags::Option);
        let page = 8;
        match event.keyCode() {
            126 if command && option => self.nudge(-1),
            125 if command && option => self.nudge(1),
            126 if command => self.select_first(),
            125 if command => self.step(isize::MAX / 2),
            126 => self.step(-1),
            125 => self.step(1),
            116 => self.step(-page),
            121 => self.step(page),
            36 | 76 => self.choose(|id| app().use_clip(id, shift, !command)),
            53 => {
                if v.search.stringValue().is_empty() {
                    app().close_panel();
                } else {
                    v.search.setStringValue(ns_string!(""));
                    self.search();
                }
            }
            48 => self.set_filter((v.filter.get() + if shift { FILTERS.len() - 1 } else { 1 }) % FILTERS.len()),
            51 if command => self.act(|id| app().delete(id)),
            code if command || control => {
                let typed = event.charactersIgnoringModifiers().map(|s| s.to_string().to_lowercase());
                let key = system::shortcut_key(code, typed.unwrap_or_default(), shift);
                return self.shortcut(&key, command, editor.as_deref());
            }
            _ => return false,
        }
        true
    }

    /// `key` was pressed with Command, or else with Control.
    fn shortcut(&self, key: &str, command: bool, editor: Option<&NSTextView>) -> bool {
        if !command {
            match key {
                "n" => self.step(1),
                "p" => self.step(-1),
                _ => return false,
            }
            return true;
        }
        match key {
            "p" => self.act(|id| app().toggle_pin(id)),
            "s" => self.act(|id| {
                if matches!(app().store().clip(id), Ok(Some(c)) if c.kind == Kind::Image) {
                    app().save_image(id);
                }
            }),
            "o" => self.act(|id| app().open_source(id)),
            "," => app().open_settings(),
            // Copies the clip, unless part of the search text is selected.
            "c" if editor.is_none_or(|e| e.selectedRange().length == 0) => {
                self.choose(|id| app().use_clip(id, false, false));
            }
            "a" | "c" | "v" | "x" => {
                let Some(e) = editor else { return false };
                // SAFETY: standard editing actions of NSText.
                unsafe {
                    match key {
                        "a" => e.setSelectedRange(NSRange::new(0, e.string().length())),
                        "c" => e.copy(None),
                        "v" => e.pasteAsPlainText(None),
                        _ => e.cut(None),
                    }
                }
            }
            k => match k.parse::<u32>() {
                Ok(n @ 1..=9) => {
                    let found = self.ivars().entries.borrow().iter().find_map(|e| match e {
                        Entry::Clip { id, nth } if *nth == n => Some(*id),
                        _ => None,
                    });
                    if let Some(id) = found {
                        app().use_clip(id, false, true);
                    }
                }
                _ => return false,
            },
        }
        true
    }

    /// Runs `f` on the clip under the menu, or on the selected one.
    fn act(&self, f: impl FnOnce(i64)) {
        if let Some(id) = self.selected() {
            f(id);
        }
    }

    /// The same, or on the clip at the top when none is selected. Only to copy or
    /// paste: whatever changes a clip waits for a choice.
    fn choose(&self, f: impl FnOnce(i64)) {
        if let Some(id) = self.selected().or_else(|| self.first()) {
            f(id);
        }
    }

    // MARK: Menus

    /// Waits until the menu is closed. Its items belong to the app, so they work
    /// also when they close the panel.
    fn show_gear_menu(&self, gear: &IconButton) {
        let window = &self.ivars().window;
        let (Some(page), Some(screen)) = (window.contentView(), window.screen()) else { return };
        let menu = app().gear_menu();
        let button = window.convertRectToScreen(gear.convertRect_toView(gear.bounds(), None));
        let corner = window.convertPointFromScreen(menu_corner(button, menu.size(), screen.visibleFrame()));
        menu.popUpMenuPositioningItem_atLocation_inView(None, corner, Some(&page));
        gear.look_for_mouse();
    }

    fn fill_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        let row = self.ivars().table.clickedRow();
        let Some(Entry::Clip { id, .. }) = self.entry(row) else { return };
        self.select(row);
        let Some(clip) = app().store().clip(id).ok().flatten() else { return };
        let add = |title: &str, action| {
            // SAFETY: every action below exists on this class.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(self.mtm()),
                    &NSString::from_str(title),
                    Some(action),
                    ns_string!(""),
                )
            };
            // SAFETY: the menu belongs to the table, which this object outlives.
            unsafe { item.setTarget(Some(self)) };
            menu.addItem(&item);
        };
        let formatted = matches!(clip.kind, Kind::Text | Kind::Link);
        if app().settings().paste_directly {
            add(tr().paste, sel!(pasteClip:));
            if formatted {
                add(tr().paste_plain, sel!(pastePlain:));
            }
            add(tr().copy, sel!(copyClip:));
        } else {
            add(tr().copy, sel!(copyClip:));
            if formatted {
                // Only copies while pasting is off.
                add(tr().copy_plain, sel!(pastePlain:));
            }
        }
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        add(if clip.pinned { tr().unpin } else { tr().pin }, sel!(pinClip:));
        if clip.kind == Kind::Image {
            add(tr().save_image, sel!(saveClip:));
        }
        if app().source_of(id).is_some() {
            add(tr().open_page, sel!(openSource:));
        }
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        if let (Some(_), Some(name)) = (&clip.app_id, &clip.app_name) {
            add(&(tr().never_save_from)(name), sel!(ignoreApp:));
        }
        add(tr().delete, sel!(deleteClip:));
    }

    // MARK: Preview

    fn schedule_preview(&self, delay: f64) {
        self.soon(sel!(updatePreview:), delay);
    }

    /// Runs an action of this class once, `delay` seconds after the last request.
    fn soon(&self, action: Sel, delay: f64) {
        // SAFETY: callers pass an action this class implements.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(self, action, None);
            self.performSelector_withObject_afterDelay(action, None, delay);
        }
    }

    fn close_preview(&self) {
        let v = self.ivars();
        // Taken out first: the mouse may leave it just then, which calls us again.
        let Some(p) = v.preview.take() else { return };
        v.window.removeChildWindow(p.window());
        p.close();
    }

    pub fn update_preview(&self) {
        let v = self.ivars();
        let clip = self.selected().and_then(|id| app().store().clip(id).ok().flatten());
        let Some(clip) = clip else { return self.close_preview() };
        // Not borrowed from here on: the mouse may be where its window comes.
        let open = v.preview.borrow().clone();
        let preview = open.unwrap_or_else(|| {
            let p = Rc::new(Preview::new(self));
            // SAFETY: a plain child window, detached before either one goes away.
            unsafe { v.window.addChildWindow_ordered(p.window(), NSWindowOrderingMode::Above) };
            v.preview.replace(Some(p.clone()));
            p
        });
        if preview.show(&clip, self, &v.window, v.preview_left.get(), self.points_at(clip.id)) {
            self.soon(sel!(growPreview:), GROWN_AFTER);
        }
    }

    #[cfg(feature = "self-test")]
    pub fn windows(&self) -> (Retained<objc2_app_kit::NSWindow>, Option<Retained<objc2_app_kit::NSWindow>>) {
        let v = self.ivars();
        use objc2::Message;
        let main: &objc2_app_kit::NSWindow = &v.window;
        (main.retain(), v.preview.borrow().as_ref().map(|p| p.window().retain()))
    }

    #[cfg(feature = "self-test")]
    pub fn preview(&self) -> Option<Rc<Preview>> {
        self.ivars().preview.borrow().clone()
    }

    /// Nothing when there is nothing to undo.
    #[cfg(feature = "self-test")]
    pub fn reset_button(&self) -> Option<Retained<IconButton>> {
        self.ivars().reset.get().filter(|b| !b.isHidden()).cloned()
    }

    /// Where the filters are in the window.
    #[cfg(feature = "self-test")]
    pub fn filters(&self) -> Vec<NSRect> {
        self.ivars().chips.borrow().iter().map(|b| b.convertRect_toView(b.bounds(), None)).collect()
    }

    #[cfg(feature = "self-test")]
    pub fn gear(&self) -> Option<Retained<NSButton>> {
        let page = self.ivars().window.contentView()?;
        let opens_menu = |b: &NSButton| b.action() == Some(sel!(openMenu:));
        page.subviews().iter().filter_map(|v| v.downcast::<NSButton>().ok()).find(|b| opens_menu(b))
    }

    /// The buttons in the footer, from the right.
    #[cfg(feature = "self-test")]
    pub fn footer_buttons(&self) -> Vec<Retained<IconButton>> {
        let page = self.ivars().window.contentView().expect("contents");
        page.subviews().iter().filter_map(|v| v.downcast::<IconButton>().ok()).collect()
    }

    /// What macOS does with a pasteboard when a row is dragged.
    #[cfg(feature = "self-test")]
    pub fn drag(&self, row: NSInteger, board: &NSPasteboard) {
        board.clearContents();
        if let Some(first) = self.drag_first(row) {
            board.writeObjects(&NSArray::from_retained_slice(&[first]));
        }
        self.drag_others(board);
    }

    /// Whether the last change to the window has been taken in.
    #[cfg(feature = "self-test")]
    pub fn settled(&self) -> bool {
        self.ivars().window.frame() == self.ivars().known.get()
    }

    #[cfg(feature = "self-test")]
    pub fn type_text(&self, s: &str) {
        self.ivars().search.setStringValue(&NSString::from_str(s));
        self.search();
    }

    #[cfg(feature = "self-test")]
    pub fn count(&self) -> usize {
        self.ivars().entries.borrow().iter().filter(|e| matches!(e, Entry::Clip { .. })).count()
    }
}

pub fn picture(data: &[u8]) -> Option<Retained<NSImage>> {
    NSImage::initWithData(NSImage::alloc(), &objc2_foundation::NSData::with_bytes(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_look_like_folders() {
        assert_eq!(file_type("file:///Users/me/Report.pdf"), "pdf");
        assert_eq!(file_type("file:///Users/me/Makefile"), "public.data");
        assert_eq!(file_type("file:///Users/me/.zshrc"), "public.data");
        assert_eq!(file_type("file:///Users/me.you/Pictures/"), "public.folder");
        assert_eq!(file_type("file:///Applications/Safari.app/"), "app");
        assert_eq!(file_type(""), "public.data");
    }

    #[test]
    fn clips_are_grouped_by_day() {
        let now = system::now();
        let day = |d| system::day_start(now, d);
        let row = |id, last_at, pinned| Row { id, last_at, pinned };
        let rows = [
            row(1, day(90), true),
            row(2, now, false),
            row(3, day(0), false),
            row(4, day(1), false),
            row(5, day(6), false),
            row(6, day(40), false),
        ];
        let c = |id, nth| Entry::Clip { id, nth };
        assert_eq!(
            sections(&rows, now),
            [
                Entry::Header(Section::Pinned),
                c(1, 1),
                Entry::Header(Section::Today),
                c(2, 2),
                c(3, 3),
                Entry::Header(Section::Yesterday),
                c(4, 4),
                Entry::Header(Section::Week),
                c(5, 5),
                Entry::Header(Section::Older),
                c(6, 6),
            ]
        );
        assert!(sections(&[], now).is_empty());
    }

    #[test]
    fn pinned_clips_land_among_themselves() {
        let clip = |id| Entry::Clip { id, nth: id as u32 };
        let list = [
            Entry::Header(Section::Pinned),
            clip(1),
            clip(2),
            clip(3),
            Entry::Header(Section::Today),
            clip(4),
            clip(5),
        ];
        assert_eq!(pinned(&list), 1..4);
        // From the first title to under the last clip.
        let all = |id, on| (0..=list.len()).map(|row| place(&list, id, row, on)).collect::<Vec<_>>();
        let [one, two, three] = [1, 2, 3].map(|id| move |gap| Some((gap, id)));
        // Between two rows.
        assert_eq!(all(1, false), [one(1), one(1), one(2), two(3), three(4), None, None, None]);
        assert_eq!(all(2, false), [one(1), one(1), two(2), two(3), three(4), None, None, None]);
        assert_eq!(all(3, false), [one(1), one(1), two(2), three(3), three(4), None, None, None]);
        // On a row.
        assert_eq!(all(1, true), [one(1), one(1), two(3), three(4), three(4), None, None, None]);
        assert_eq!(all(2, true), [one(1), one(1), two(2), three(4), three(4), None, None, None]);
        assert_eq!(all(3, true), [one(1), one(1), two(2), three(3), three(4), None, None, None]);
        for id in [4, 99] {
            assert_eq!([all(id, true), all(id, false)], [vec![None; 8], vec![None; 8]], "not pinned, or gone");
        }

        assert_eq!(place(&list[..4], 1, 4, false), three(4), "with nothing else in the list");
        assert_eq!(pinned(&list[4..]), 0..0);
        assert_eq!(place(&list[4..], 4, 2, false), None, "with nothing pinned");
        assert_eq!(place(&[], 1, 0, false), None);
    }

    #[test]
    fn windows_stay_in_their_area() {
        let area = rect(100.0, 50.0, 1000.0, 600.0);
        let fits = rect(300.0, 200.0, 400.0, 300.0);
        assert_eq!(fit(fits, area), fits);
        assert_eq!(fit(rect(-500.0, -500.0, 400.0, 300.0), area), rect(100.0, 50.0, 400.0, 300.0));
        assert_eq!(fit(rect(5000.0, 5000.0, 400.0, 300.0), area), rect(700.0, 350.0, 400.0, 300.0));
        assert_eq!(fit(rect(0.0, 0.0, 5000.0, 5000.0), area), area);
    }

    #[test]
    fn menus_never_cover_their_button() {
        let (area, menu) = (rect(0.0, 80.0, 1500.0, 900.0), NSSize::new(220.0, 130.0));
        let at = |y: f64| menu_corner(rect(700.0, y, 22.0, 22.0), menu, area);
        assert_eq!(at(400.0), NSPoint::new(700.0, 396.0), "below");
        assert_eq!(at(214.0), NSPoint::new(700.0, 210.0), "below, down to the Dock");
        assert_eq!(at(213.0), NSPoint::new(700.0, 369.0), "above");
        assert_eq!(at(10.0).y - menu.height, 36.0, "above, from a panel left over the Dock");
    }

    #[test]
    fn the_panel_goes_back_to_its_corner() {
        let screen = rect(-1920.0, 200.0, 1920.0, 1080.0);
        let window = rect(-1503.0, 411.0, 420.0, 596.0);
        let at = spot(window, screen);
        assert_eq!(corner(at, screen), NSPoint::new(-1503.0, 1007.0));
        // The list got shorter: the search field stays where it was.
        assert_eq!(spot(rect(-1503.0, 600.0, 420.0, 407.0), screen), at);
        // Twice as large, twice as far.
        assert_eq!(corner(at, rect(0.0, 0.0, 3840.0, 2160.0)), NSPoint::new(834.0, 1614.0));
        // Damaged settings are brought back by `fit`.
        assert!(corner((u32::MAX, u32::MAX), screen).x > screen.max().x);
    }

    #[test]
    fn only_what_the_user_changed_is_remembered() {
        let (screen, usual) = (rect(0.0, 0.0, 2000.0, 1000.0), rect(500.0, 200.0, 420.0, 600.0));
        let untouched = Arrangement::default();
        let after = |mine, now| rearrange(mine, usual, now, screen);
        assert_eq!(after(untouched, usual), untouched);
        assert_eq!(after(untouched, rect(503.0, 196.0, 420.0, 600.0)), untouched, "a click that slips");
        assert_eq!(after(untouched, rect(500.0, 198.0, 420.0, 602.0)), untouched, "the same, on an edge");

        let moved = after(untouched, rect(600.0, 100.0, 420.0, 600.0));
        assert_eq!(moved, Arrangement { spot: Some((300_000, 300_000)), ..untouched });
        let wider = Arrangement { width: Some(520), ..untouched };
        assert_eq!(after(untouched, rect(500.0, 200.0, 520.0, 600.0)), wider, "from the right edge");
        assert_eq!(after(untouched, rect(400.0, 200.0, 520.0, 600.0)), wider, "from the left edge");
        let taller = Arrangement { height: Some(700), ..untouched };
        assert_eq!(after(untouched, rect(500.0, 200.0, 420.0, 700.0)), taller, "from the top edge");
        // Another app put it on a half of the screen.
        let half = after(untouched, rect(0.0, 0.0, 1000.0, 1000.0));
        assert_eq!(half, Arrangement { spot: Some((0, 0)), width: Some(1000), height: Some(1000) });

        // Once changed on purpose, every point counts.
        let mine = Arrangement { spot: Some((250_000, 200_000)), width: Some(420), height: None };
        let nudged = after(mine, rect(501.0, 200.0, 421.0, 600.0));
        assert_eq!(nudged, Arrangement { spot: Some((250_500, 200_000)), width: Some(421), height: None });
    }
}
