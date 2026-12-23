//! The history panel: search field, filters and list. Built when it opens and
//! thrown away when it closes, so it costs no memory while hidden.

use crate::app::app;
use crate::preview::Preview;
use crate::strings::tr;
use crate::system;
use crate::views::{self, ClipCell, ClipRow, HEADER_HEIGHT, HoverTable, ROW_HEIGHT, rect};
use clipstack_core::{Kind, PanelPosition, Query, Row};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSBezelStyle, NSButton, NSButtonType, NSColor, NSControlStateValueOff, NSControlStateValueOn,
    NSControlTextEditingDelegate, NSDragOperation, NSEvent, NSEventModifierFlags, NSEventType, NSFocusRingType, NSFont,
    NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSPanel, NSPasteboardWriting, NSPopUpMenuWindowLevel, NSScreen,
    NSScrollView, NSSearchField, NSSearchFieldDelegate, NSTableCellView, NSTableColumn, NSTableRowView, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle, NSTextAlignment, NSTextField, NSTextFieldDelegate,
    NSTextView, NSUserInterfaceItemIdentification, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindowCollectionBehavior, NSWindowDelegate, NSWindowOrderingMode,
    NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSInteger, NSNotification, NSObject, NSObjectNSDelayedPerforming, NSObjectProtocol, NSPoint, NSRange, NSRect,
    NSSize, NSString, NSURL, ns_string,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;

pub const WIDTH: f64 = 420.0;
const MARGIN: f64 = 8.0;
const MAX_LIST: f64 = 480.0;
const MIN_LIST: f64 = 180.0;
const TOP: f64 = 76.0;
const FOOTER: f64 = 32.0;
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
            Section::Pinned => tr("Pinned", "Fissati"),
            Section::Today => tr("Today", "Oggi"),
            Section::Yesterday => tr("Yesterday", "Ieri"),
            Section::Week => tr("Last 7 days", "Ultimi 7 giorni"),
            Section::Older => tr("Older", "Meno recenti"),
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

define_class!(
    // SAFETY: NSPanel may be subclassed and KeyPanel has no Drop.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "ClipStackPanel"]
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

pub struct Ivars {
    window: Retained<KeyPanel>,
    table: Retained<HoverTable>,
    search: Retained<NSSearchField>,
    empty: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    pause: OnceCell<Retained<NSButton>>,
    chips: RefCell<Vec<Retained<NSButton>>>,
    entries: RefCell<Vec<Entry>>,
    filter: Cell<usize>,
    icons: RefCell<HashMap<String, Option<Retained<NSImage>>>>,
    preview: RefCell<Option<Preview>>,
    preview_left: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Panel has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ClipStackPanelController"]
    #[ivars = Ivars]
    pub struct Panel;

    unsafe impl NSObjectProtocol for Panel {}

    unsafe impl NSTableViewDataSource for Panel {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _: &NSTableView) -> NSInteger { self.ivars().entries.borrow().len() as NSInteger }

        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn drag_item(&self, _: &NSTableView, row: NSInteger) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
            self.dragged(row)
        }
    }

    unsafe impl NSControlTextEditingDelegate for Panel {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _: &NSNotification) {
            self.reload();
            self.select_first();
        }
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
                Some(Entry::Header(_)) => HEADER_HEIGHT,
                _ => ROW_HEIGHT,
            }
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select(&self, _: &NSTableView, row: NSInteger) -> bool {
            matches!(self.entry(row), Some(Entry::Clip { .. }))
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _: &NSNotification) { self.schedule_preview(0.12) }
    }

    unsafe impl NSWindowDelegate for Panel {
        #[unsafe(method(windowDidResignKey:))]
        fn resigned_key(&self, _: &NSNotification) { app().close_panel() }
    }

    unsafe impl NSMenuDelegate for Panel {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) { self.fill_menu(menu) }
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

        #[unsafe(method(togglePause:))]
        fn toggle_pause(&self, _: Option<&AnyObject>) { app().set_paused(!app().paused()) }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _: Option<&AnyObject>) { app().open_settings() }

        #[unsafe(method(pasteClip:))]
        fn paste_clip(&self, _: Option<&AnyObject>) { self.act(|id| app().use_clip(id, false, true)) }

        #[unsafe(method(pastePlain:))]
        fn paste_plain(&self, _: Option<&AnyObject>) { self.act(|id| app().use_clip(id, true, true)) }

        #[unsafe(method(copyClip:))]
        fn copy_clip(&self, _: Option<&AnyObject>) { self.act(|id| app().use_clip(id, false, false)) }

        #[unsafe(method(pinClip:))]
        fn pin_clip(&self, _: Option<&AnyObject>) { self.act(|id| app().toggle_pin(id)) }

        #[unsafe(method(deleteClip:))]
        fn delete_clip(&self, _: Option<&AnyObject>) { self.act(|id| self.delete(id)) }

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
                styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        let soft = views::soft_text();
        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            table: HoverTable::new(mtm),
            search: NSSearchField::new(mtm),
            empty: views::label(mtm, "", 13.0, &soft),
            hint: views::label(mtm, "", 11.0, &soft),
            pause: OnceCell::new(),
            chips: RefCell::default(),
            entries: RefCell::default(),
            filter: Cell::new(0),
            icons: RefCell::default(),
            preview: RefCell::new(None),
            preview_left: Cell::new(false),
        });
        // SAFETY: NSObject's designated initializer.
        let this: Retained<Panel> = unsafe { msg_send![super(this), init] };
        this.load();
        this.build(icon, from_icon);
        this
    }

    fn build(&self, icon: Option<NSRect>, from_icon: bool) {
        let mtm = self.mtm();
        let v = self.ivars();
        let content: f64 = v
            .entries
            .borrow()
            .iter()
            .map(|e| if matches!(e, Entry::Header(_)) { HEADER_HEIGHT } else { ROW_HEIGHT })
            .sum();
        let list = content.clamp(MIN_LIST, MAX_LIST);
        let size = NSSize::new(WIDTH, TOP + list + FOOTER + MARGIN);
        let page = glass(mtm, &v.window, size);

        v.search.setFrame(rect(MARGIN + 2.0, size.height - 38.0, WIDTH - 2.0 * MARGIN - 4.0, 28.0));
        v.search
            .setPlaceholderString(Some(&NSString::from_str(tr("Search, or app:safari", "Cerca, oppure app:safari"))));
        v.search.setFocusRingType(NSFocusRingType::None);
        v.search.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        // SAFETY: the delegate is this object, which outlives its views.
        unsafe { v.search.setDelegate(Some(ProtocolObject::from_ref(self))) };
        page.addSubview(&v.search);

        let names = [
            tr("All", "Tutto"),
            tr("Text", "Testo"),
            tr("Images", "Immagini"),
            tr("Links", "Link"),
            tr("Files", "File"),
        ];
        let mut x = MARGIN + 2.0;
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
            b.setState(if i == 0 { NSControlStateValueOn } else { NSControlStateValueOff });
            b.setRefusesFirstResponder(true);
            b.sizeToFit();
            let w = b.frame().size.width;
            b.setFrame(rect(x, size.height - 69.0, w, 22.0));
            x += w + 4.0;
            page.addSubview(&b);
            v.chips.borrow_mut().push(b);
        }

        let area = rect(MARGIN, FOOTER + MARGIN, WIDTH - 2.0 * MARGIN, list);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), area);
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

        v.empty.setAlignment(NSTextAlignment::Center);
        v.empty.setFrame(rect(20.0, FOOTER + MARGIN + list / 2.0 - 10.0, WIDTH - 40.0, 20.0));
        page.addSubview(&v.empty);

        v.hint.setFrame(rect(MARGIN + 10.0, 11.0, WIDTH - 100.0, 15.0));
        page.addSubview(&v.hint);
        let gear = views::icon_button(mtm, "gearshape", tr("Settings", "Impostazioni"), self, sel!(openSettings:));
        gear.setFrame(rect(WIDTH - 36.0, 8.0, 22.0, 22.0));
        page.addSubview(&gear);
        let pause = views::icon_button(mtm, "pause.circle", "", self, sel!(togglePause:));
        pause.setFrame(rect(WIDTH - 62.0, 8.0, 22.0, 22.0));
        page.addSubview(&pause);
        let _ = v.pause.set(pause);

        self.place(size, icon, from_icon);
        self.update_footer();
        self.update_empty();
    }

    fn place(&self, size: NSSize, icon: Option<NSRect>, from_icon: bool) {
        let v = self.ivars();
        let mouse = NSEvent::mouseLocation();
        let position = if from_icon { PanelPosition::MenuBar } else { app().settings().position };
        let anchor = match (position, icon) {
            (PanelPosition::MenuBar, Some(i)) => NSPoint::new(i.origin.x, i.origin.y - 4.0),
            _ => mouse,
        };
        let screens = NSScreen::screens(self.mtm());
        let holds = |s: &NSScreen, p: NSPoint| {
            let f = s.frame();
            (f.origin.x..=f.origin.x + f.size.width).contains(&p.x)
                && (f.origin.y..=f.origin.y + f.size.height).contains(&p.y)
        };
        let Some(area) =
            screens.iter().find(|s| holds(s, anchor)).or_else(|| screens.firstObject()).map(|s| s.visibleFrame())
        else {
            return;
        };
        let (right, top) = (area.origin.x + area.size.width, area.origin.y + area.size.height);
        let wanted = match position {
            PanelPosition::Center => NSPoint::new(
                area.origin.x + (area.size.width - size.width) / 2.0,
                area.origin.y + (area.size.height + size.height) / 2.0,
            ),
            _ => anchor,
        };
        // Clamped to the screen. `max` last: on a tiny screen the top left wins.
        let x = wanted.x.min(right - size.width - MARGIN).max(area.origin.x + MARGIN);
        let y = wanted.y.min(top - 4.0).max(area.origin.y + size.height + MARGIN);
        v.window.setFrame_display(rect(x, y - size.height, size.width, size.height), false);
        v.preview_left.set(x + size.width + crate::preview::WIDTH + 2.0 * MARGIN > right);
    }

    pub fn show(&self) {
        let v = self.ivars();
        v.table.reloadData();
        self.select_first();
        crate::app::present(&v.window, true);
        v.window.makeFirstResponder(Some(&v.search));
        // Set last, or activation changes while opening would close it. Tests run
        // unattended, where any other window may take the keyboard.
        if app().live() {
            v.window.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
    }

    pub fn close(&self) {
        let v = self.ivars();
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
        if let Some(p) = v.preview.borrow_mut().take() {
            v.window.removeChildWindow(p.window());
            p.close();
        }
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
            eprintln!("clipstack: cannot read the history: {e}");
            Vec::new()
        });
        *v.entries.borrow_mut() = sections(&rows, system::now());
    }

    /// Reads the history again, keeping the selection where it was.
    pub fn reload(&self) {
        let v = self.ivars();
        let (row, id) = (v.table.selectedRow(), self.selected());
        self.load();
        v.table.reloadData();
        self.update_empty();
        let same = id.and_then(|id| self.row_of(id));
        // The selected clip is gone: stay on the same line.
        let near = || {
            let len = v.entries.borrow().len() as NSInteger;
            (row.clamp(0, (len - 1).max(0))..len)
                .chain((0..row.clamp(0, len)).rev())
                .find(|r| matches!(self.entry(*r), Some(Entry::Clip { .. })))
        };
        match same.or_else(near) {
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
            (true, true) => tr("No results", "Nessun risultato"),
            (true, false) => tr("Copy something to get started", "Copia qualcosa per iniziare"),
        };
        v.empty.setStringValue(&NSString::from_str(text));
        v.empty.setHidden(!none);
    }

    pub fn update_footer(&self) {
        let v = self.ivars();
        let paused = app().paused();
        let direct = app().settings().paste_directly;
        let hint = match (paused, direct) {
            (true, _) => tr("Paused: copies are not saved", "In pausa: le copie non vengono salvate"),
            (_, true) => tr("↩ paste    ⇧↩ plain text    ⌘P pin", "↩ incolla    ⇧↩ senza formato    ⌘P fissa"),
            (_, false) => tr("↩ copy    ⇧↩ plain text    ⌘P pin", "↩ copia    ⇧↩ senza formato    ⌘P fissa"),
        };
        v.hint.setStringValue(&NSString::from_str(hint));
        if let Some(b) = v.pause.get() {
            let (name, tip) = if paused {
                ("play.circle.fill", tr("Resume", "Riprendi"))
            } else {
                ("pause.circle", tr("Pause", "Pausa"))
            };
            b.setImage(views::symbol(name, tip).as_deref());
            b.setToolTip(Some(&NSString::from_str(tip)));
        }
    }

    fn entry(&self, row: NSInteger) -> Option<Entry> {
        usize::try_from(row).ok().and_then(|r| self.ivars().entries.borrow().get(r).copied())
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
        let width = WIDTH - 2.0 * MARGIN;
        match self.entry(row)? {
            Entry::Header(s) => {
                let cell =
                    NSTableCellView::initWithFrame(NSTableCellView::alloc(mtm), rect(0.0, 0.0, width, HEADER_HEIGHT));
                let l = views::label(mtm, s.title(), 11.0, &NSColor::secondaryLabelColor());
                l.setFrame(rect(10.0, 4.0, width - 20.0, 15.0));
                cell.addSubview(&l);
                Some(Retained::into_super(cell))
            }
            Entry::Clip { id, nth } => {
                let clip = app().store().clip(id).ok().flatten()?;
                // SAFETY: only ClipCells are created with this identifier.
                let reused = unsafe { v.table.makeViewWithIdentifier_owner(ns_string!("clip"), None) };
                let cell = reused.and_then(|c| c.downcast::<ClipCell>().ok()).unwrap_or_else(|| {
                    let c = ClipCell::new(mtm);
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
    fn icon(&self, clip: &clipstack_core::Clip) -> Option<Retained<NSImage>> {
        let workspace = NSWorkspace::sharedWorkspace();
        let key = match clip.kind {
            Kind::File => clip.title.rsplit_once('.').map_or("public.folder", |(_, ext)| ext).to_string(),
            _ => clip.app_id.clone().unwrap_or_default(),
        };
        let load = || -> Option<Retained<NSImage>> {
            let full = if clip.kind == Kind::File {
                // By type, not by path: looking at the file could make macOS ask
                // for access to the user's folders.
                #[allow(deprecated)]
                workspace.iconForFileType(&NSString::from_str(&key))
            } else {
                match workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(&key)).and_then(|u| u.path())
                {
                    Some(path) => workspace.iconForFile(&path),
                    None => views::symbol("doc.on.clipboard", "")?,
                }
            };
            views::shrink(&full, 24.0)
        };
        self.ivars()
            .icons
            .borrow_mut()
            .entry(format!("{:?} {key}", clip.kind == Kind::File))
            .or_insert_with(load)
            .clone()
    }

    fn dragged(&self, row: NSInteger) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
        let Entry::Clip { id, .. } = self.entry(row)? else { return None };
        let clip = app().store().clip(id).ok().flatten()?;
        match clip.kind {
            Kind::Image => {
                let path = app().image_file(id)?;
                let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
                Some(ProtocolObject::from_retained(url))
            }
            Kind::File => {
                let reps = app().store().representations(id).ok()?;
                let url = reps.into_iter().find(|r| r.uti == clipstack_core::uti::FILE_URL)?;
                let url = NSURL::URLWithString(&NSString::from_str(std::str::from_utf8(&url.data).ok()?))?;
                Some(ProtocolObject::from_retained(url))
            }
            Kind::Text | Kind::Link => {
                let text = app().store().text(id, 10_000_000).ok().flatten()?;
                Some(ProtocolObject::from_retained(NSString::from_str(&text)))
            }
        }
    }

    // MARK: Selection

    fn select(&self, row: NSInteger) {
        let t = &self.ivars().table;
        // SAFETY: selecting a row by index has no memory requirements.
        let set = objc2_foundation::NSIndexSet::indexSetWithIndex(row as usize);
        t.selectRowIndexes_byExtendingSelection(&set, false);
        t.scrollRowToVisible(row);
    }

    pub fn select_first(&self) {
        self.ivars().table.scrollRowToVisible(0);
        match (0..self.ivars().entries.borrow().len() as NSInteger)
            .find(|r| matches!(self.entry(*r), Some(Entry::Clip { .. })))
        {
            // Row 0 is a title: keep it visible above the first clip.
            Some(r) => {
                self.select(r);
                self.ivars().table.scrollRowToVisible(0);
            }
            None => self.schedule_preview(0.0),
        }
    }

    /// Moves by `step` clips, skipping titles. Single steps wrap around.
    pub fn step(&self, step: isize) {
        let clips: Vec<NSInteger> = (0..self.ivars().entries.borrow().len() as NSInteger)
            .filter(|r| matches!(self.entry(*r), Some(Entry::Clip { .. })))
            .collect();
        if clips.is_empty() {
            return;
        }
        let row = self.ivars().table.selectedRow();
        let len = clips.len() as isize;
        let at = clips.iter().position(|r| *r == row).map_or(-1, |p| p as isize);
        let next = if step.abs() == 1 { (at + step).rem_euclid(len) } else { (at + step).clamp(0, len - 1) };
        if next == 0 { self.select_first() } else { self.select(clips[next as usize]) }
    }

    pub fn hover(&self, row: NSInteger) {
        if !app().live() {
            return;
        }
        if matches!(self.entry(row), Some(Entry::Clip { .. })) && row != self.ivars().table.selectedRow() {
            let set = objc2_foundation::NSIndexSet::indexSetWithIndex(row as usize);
            self.ivars().table.selectRowIndexes_byExtendingSelection(&set, false);
        }
    }

    pub fn set_filter(&self, index: usize) {
        let v = self.ivars();
        v.filter.set(index % FILTERS.len());
        for (i, b) in v.chips.borrow().iter().enumerate() {
            b.setState(if i == v.filter.get() { NSControlStateValueOn } else { NSControlStateValueOff });
        }
        self.reload();
        self.select_first();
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
        let page = 8;
        match event.keyCode() {
            126 if command => self.select_first(),
            125 if command => self.step(isize::MAX / 2),
            126 => self.step(-1),
            125 => self.step(1),
            116 => self.step(-page),
            121 => self.step(page),
            36 | 76 => self.act(|id| app().use_clip(id, shift, !command)),
            53 => {
                if v.search.stringValue().is_empty() {
                    app().close_panel();
                } else {
                    v.search.setStringValue(ns_string!(""));
                    self.reload();
                    self.select_first();
                }
            }
            48 => self.set_filter((v.filter.get() + if shift { FILTERS.len() - 1 } else { 1 }) % FILTERS.len()),
            51 if command => self.act(|id| self.delete(id)),
            _ => return self.shortcut(event, command, control, editor.as_deref()),
        }
        true
    }

    fn shortcut(&self, event: &NSEvent, command: bool, control: bool, editor: Option<&NSTextView>) -> bool {
        let key = event.charactersIgnoringModifiers().map(|s| s.to_string().to_lowercase()).unwrap_or_default();
        if control && !command {
            match key.as_str() {
                "n" => self.step(1),
                "p" => self.step(-1),
                _ => return false,
            }
            return true;
        }
        if !command {
            return false;
        }
        match key.as_str() {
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
                self.act(|id| app().use_clip(id, false, false));
            }
            "a" | "c" | "v" | "x" => {
                let Some(e) = editor else { return false };
                // SAFETY: standard editing actions of NSText.
                unsafe {
                    match key.as_str() {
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

    fn delete(&self, id: i64) {
        app().delete(id);
    }

    // MARK: Menu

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
            add(tr("Paste", "Incolla"), sel!(pasteClip:));
            if formatted {
                add(tr("Paste as plain text", "Incolla senza formato"), sel!(pastePlain:));
            }
            add(tr("Copy", "Copia"), sel!(copyClip:));
        } else {
            add(tr("Copy", "Copia"), sel!(copyClip:));
            if formatted {
                // Only copies while pasting is off.
                add(tr("Copy as plain text", "Copia senza formato"), sel!(pastePlain:));
            }
        }
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        add(if clip.pinned { tr("Unpin", "Non fissare più") } else { tr("Pin", "Fissa") }, sel!(pinClip:));
        if clip.kind == Kind::Image {
            add(tr("Save image…", "Salva immagine…"), sel!(saveClip:));
        }
        if app().source_of(id).is_some() {
            add(tr("Open page", "Apri pagina"), sel!(openSource:));
        }
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        if let (Some(_), Some(name)) = (&clip.app_id, &clip.app_name) {
            add(&format!("{} {name}", tr("Never save from", "Non salvare più da")), sel!(ignoreApp:));
        }
        add(tr("Delete", "Elimina"), sel!(deleteClip:));
    }

    // MARK: Preview

    fn schedule_preview(&self, delay: f64) {
        // SAFETY: cancels and schedules a selector that exists on this class.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget(self);
            self.performSelector_withObject_afterDelay(sel!(updatePreview:), None, delay);
        }
    }

    pub fn update_preview(&self) {
        let v = self.ivars();
        let clip = self.selected().and_then(|id| app().store().clip(id).ok().flatten());
        let mut slot = v.preview.borrow_mut();
        let Some(clip) = clip else {
            if let Some(p) = slot.take() {
                v.window.removeChildWindow(p.window());
                p.close();
            }
            return;
        };
        let preview = slot.get_or_insert_with(|| {
            let p = Preview::new(self.mtm());
            // SAFETY: a plain child window, detached before either one goes away.
            unsafe { v.window.addChildWindow_ordered(p.window(), NSWindowOrderingMode::Above) };
            p
        });
        preview.show(&clip, self, v.window.frame(), v.preview_left.get());
    }

    #[cfg(feature = "self-test")]
    pub fn windows(&self) -> (Retained<objc2_app_kit::NSWindow>, Option<Retained<objc2_app_kit::NSWindow>>) {
        let v = self.ivars();
        use objc2::Message;
        let main: &objc2_app_kit::NSWindow = &v.window;
        (main.retain(), v.preview.borrow().as_ref().map(|p| p.window().retain()))
    }

    #[cfg(feature = "self-test")]
    pub fn type_text(&self, s: &str) {
        self.ivars().search.setStringValue(&NSString::from_str(s));
        self.reload();
        self.select_first();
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
}
