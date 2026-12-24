//! The settings window. Like the panel, it exists only while it is open.

use crate::app::{app, ask_for_notifications};
use crate::sounds;
use crate::strings::{self, Language, tr};
use crate::system;
use crate::views::{self, rect};
use clipstack_core::{Arrangement, Hotkey, PanelPosition, Settings, settings::modifier};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSBackingStoreType, NSBezelStyle, NSButton, NSColor, NSControlSize, NSControlStateValueOff,
    NSControlStateValueOn, NSControlTextEditingDelegate, NSEvent, NSEventModifierFlags, NSFont, NSGridCellPlacement,
    NSGridRowAlignment, NSGridView, NSImageView, NSLayoutAttribute, NSLayoutConstraint, NSMenuItem, NSModalResponseOK,
    NSOpenPanel, NSPopUpButton, NSScrollView, NSStackView, NSTabViewController, NSTabViewControllerTabStyle,
    NSTabViewItem, NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSViewController, NSWindow, NSWindowDelegate, NSWindowStyleMask,
    NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSBundle, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSSize, NSString, NSURL,
    ns_string,
};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use std::cell::{Cell, OnceCell, RefCell};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const PAGE_WIDTH: f64 = 480.0;
const PAGE_MARGIN: f64 = 22.0;

fn style_note(note: &NSTextField, width: f64) {
    note.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    note.setTextColor(Some(&NSColor::secondaryLabelColor()));
    note.widthAnchor().constraintEqualToConstant(width).setActive(true);
}

const DAYS: [u32; 7] = [1, 7, 30, 90, 180, 365, 0];
const SPACE: [u32; 6] = [100, 250, 500, 1000, 5000, 0];

fn days_name(days: u32) -> &'static str {
    match days {
        1 => tr().one_day,
        7 => tr().one_week,
        30 => tr().one_month,
        90 => tr().three_months,
        180 => tr().six_months,
        365 => tr().one_year,
        _ => tr().forever,
    }
}

fn space_name(mb: u32) -> String {
    if mb == 0 { tr().no_limit.into() } else { strings::bytes(u64::from(mb) * 1_000_000) }
}

/// In the order of the menu. Where the panel was left comes after these.
const PLACES: [PanelPosition; 3] = [PanelPosition::Cursor, PanelPosition::MenuBar, PanelPosition::Center];

/// One control per setting. The tag of each control is its position here.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(isize)]
enum Field {
    Language,
    Position,
    Paste,
    Flash,
    Sound,
    SoundName,
    Notify,
    Login,
    TextDays,
    ImageDays,
    FileDays,
    Space,
    Images,
    Files,
    Updates,
}

impl Field {
    const ALL: [Field; 15] = [
        Field::Language,
        Field::Position,
        Field::Paste,
        Field::Flash,
        Field::Sound,
        Field::SoundName,
        Field::Notify,
        Field::Login,
        Field::TextDays,
        Field::ImageDays,
        Field::FileDays,
        Field::Space,
        Field::Images,
        Field::Files,
        Field::Updates,
    ];
}

// MARK: Shortcut recorder

define_class!(
    // SAFETY: NSButton may be subclassed and Recorder has no Drop.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[name = "ClipStackRecorder"]
    #[ivars = Cell<bool>]
    struct Recorder;

    unsafe impl NSObjectProtocol for Recorder {}

    impl Recorder {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool { true }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _: &NSEvent) { if self.ivars().get() { self.stop() } else { self.start() } }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if !self.record(event) {
                // SAFETY: same signature as the overridden method.
                unsafe { msg_send![super(self), keyDown: event] }
            }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, event: &NSEvent) -> bool { self.record(event) }

        #[unsafe(method(resignFirstResponder))]
        fn resign(&self) -> bool {
            if self.ivars().get() { self.stop() }
            true
        }
    }
);

impl Recorder {
    fn new(mtm: MainThreadMarker) -> Retained<Recorder> {
        let this = Self::alloc(mtm).set_ivars(Cell::new(false));
        // SAFETY: NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 160.0, 24.0)] };
        this.setBezelStyle(NSBezelStyle::Push);
        this.setToolTip(Some(&NSString::from_str(tr().shortcut_tip)));
        this.describe();
        this.widthAnchor().constraintGreaterThanOrEqualToConstant(150.0).setActive(true);
        this
    }

    fn describe(&self) {
        self.setTitle(&NSString::from_str(&system::describe(app().settings().hotkey)));
    }

    fn start(&self) {
        self.ivars().set(true);
        app().set_hotkey_enabled(false);
        self.setTitle(&NSString::from_str(tr().press_keys));
        if let Some(w) = self.window() {
            w.makeFirstResponder(Some(self));
        }
    }

    fn stop(&self) {
        self.ivars().set(false);
        app().set_hotkey_enabled(true);
        self.describe();
    }

    fn record(&self, event: &NSEvent) -> bool {
        const ESCAPE: u16 = 53;
        if !self.ivars().get() {
            return false;
        }
        let flags = event.modifierFlags();
        let mut modifiers = 0;
        for (flag, carbon) in [
            (NSEventModifierFlags::Command, modifier::COMMAND),
            (NSEventModifierFlags::Shift, modifier::SHIFT),
            (NSEventModifierFlags::Option, modifier::OPTION),
            (NSEventModifierFlags::Control, modifier::CONTROL),
        ] {
            if flags.contains(flag) {
                modifiers |= carbon;
            }
        }
        let code = event.keyCode();
        if code == ESCAPE && modifiers == 0 {
            self.stop();
            return true;
        }
        // Without a real modifier the shortcut would swallow normal typing.
        let function_key = matches!(code, 96..=101 | 103 | 109 | 111 | 118 | 120 | 122);
        if modifiers & !modifier::SHIFT == 0 && !function_key {
            return true;
        }
        let old = app().settings();
        let hotkey = Hotkey { key_code: u32::from(code), modifiers };
        app().apply(Settings { hotkey, ..old.clone() });
        if !app().set_hotkey_enabled(true) {
            app().apply(old);
            let alert = NSAlert::new(self.mtm());
            alert.setMessageText(&NSString::from_str(tr().shortcut_taken));
            alert.runModal();
        }
        self.stop();
        true
    }
}

// MARK: Window

pub struct Ivars {
    window: Retained<NSWindow>,
    ignored: Retained<NSTableView>,
    usage: Retained<NSTextField>,
    places: OnceCell<Retained<NSPopUpButton>>,
    /// Where the panel was left, to go back to it after trying the other places.
    spot: Cell<Option<(u32, u32)>>,
    reset: OnceCell<Retained<NSButton>>,
    permission: Retained<NSTextField>,
    allow: Retained<NSButton>,
    hint: Retained<NSTextField>,
    /// Permission and button, shown only to those who want ClipStack to paste.
    paste_status: Retained<NSStackView>,
    /// Which sound to play, enabled only when there is one to play.
    sounds: OnceCell<Retained<NSPopUpButton>>,
    apps: RefCell<Vec<String>>,
    _tabs: OnceCell<Retained<NSTabViewController>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Prefs has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ClipStackPrefs"]
    #[ivars = Ivars]
    pub struct Prefs;

    unsafe impl NSObjectProtocol for Prefs {}

    unsafe impl NSWindowDelegate for Prefs {
        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _: &NSNotification) {
            self.ivars().window.setDelegate(None);
            app().settings_closed();
        }

        /// Back from System Settings: the permission may have changed.
        #[unsafe(method(windowDidBecomeKey:))]
        fn became_key(&self, _: &NSNotification) { self.refresh() }
    }

    unsafe impl NSTableViewDataSource for Prefs {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _: &NSTableView) -> NSInteger { self.ivars().apps.borrow().len() as NSInteger }
    }

    unsafe impl NSControlTextEditingDelegate for Prefs {}

    unsafe impl NSTableViewDelegate for Prefs {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(&self, _: &NSTableView, _: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<NSView>> {
            self.ignored_row(row as usize)
        }
    }

    impl Prefs {
        #[unsafe(method(changed:))]
        fn changed(&self, sender: &AnyObject) { self.change(sender) }

        #[unsafe(method(allowPaste:))]
        fn allow_paste(&self, _: Option<&AnyObject>) {
            app().request_paste();
            self.refresh();
        }

        #[unsafe(method(resetPanel:))]
        fn reset_panel(&self, _: Option<&AnyObject>) {
            app().reset_panel();
            self.refresh();
        }

        #[unsafe(method(clear:))]
        fn clear(&self, _: Option<&AnyObject>) { app().confirm_clear() }

        #[unsafe(method(addApp:))]
        fn add_app(&self, _: Option<&AnyObject>) { self.choose_app() }

        #[unsafe(method(removeApp:))]
        fn remove_app(&self, _: Option<&AnyObject>) {
            let row = self.ivars().ignored.selectedRow();
            let mut s = app().settings();
            if row >= 0 && (row as usize) < s.ignored_apps.len() {
                s.ignored_apps.remove(row as usize);
                app().apply(s);
                self.refresh();
            }
        }

        #[unsafe(method(checkUpdates:))]
        fn check_updates(&self, _: Option<&AnyObject>) { app().updates().check(true) }

        #[unsafe(method(openRepository:))]
        fn open_repository(&self, _: Option<&AnyObject>) {
            if let Some(url) = NSURL::URLWithString(&NSString::from_str(REPOSITORY)) {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }
    }
);

impl Prefs {
    pub fn new(mtm: MainThreadMarker) -> Retained<Prefs> {
        // SAFETY: the window is owned by a Retained, which releases it.
        let window = unsafe {
            let w = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0.0, 0.0, PAGE_WIDTH, 300.0),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            );
            w.setReleasedWhenClosed(false);
            w
        };
        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            ignored: NSTableView::new(mtm),
            usage: NSTextField::labelWithString(ns_string!(""), mtm),
            places: OnceCell::new(),
            spot: Cell::default(),
            reset: OnceCell::new(),
            permission: views::label(mtm, "", 11.0, &NSColor::secondaryLabelColor()),
            allow: NSButton::new(mtm),
            hint: NSTextField::wrappingLabelWithString(ns_string!(""), mtm),
            paste_status: NSStackView::new(mtm),
            sounds: OnceCell::new(),
            apps: RefCell::default(),
            _tabs: OnceCell::new(),
        });
        // SAFETY: NSObject's designated initializer.
        let this: Retained<Prefs> = unsafe { msg_send![super(this), init] };
        this.build();
        this
    }

    pub fn show(&self) {
        self.refresh();
        crate::app::present(&self.ivars().window, true);
    }

    /// Chooses the page about the app, wherever it is among the others.
    pub fn turn_to_about(&self) {
        let Some(tabs) = self.ivars()._tabs.get() else { return };
        let about = NSString::from_str(tr().about);
        if let Some(page) = tabs.tabViewItems().iter().position(|t| t.label() == about) {
            tabs.setSelectedTabViewItemIndex(page as NSInteger);
        }
    }

    /// Opens where `old` was and frees it from its window. The texts of a window
    /// are set when it is built, so a new language takes a new window.
    pub fn replace(&self, old: &Prefs) {
        let (new, old) = (&self.ivars().window, &old.ivars().window);
        let frame = old.frame();
        new.setFrameTopLeftPoint(NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height));
        self.show();
        old.setDelegate(None);
        old.close();
    }

    pub fn refresh(&self) {
        let v = self.ivars();
        if let Ok((count, bytes)) = app().store().usage() {
            let s = (tr().clips)(count, &strings::bytes(bytes));
            v.usage.setStringValue(&NSString::from_str(&s));
        }
        let s = app().settings();
        if let Some(places) = v.places.get() {
            if s.panel.spot.is_some() {
                v.spot.set(s.panel.spot);
                if places.numberOfItems() == PLACES.len() as NSInteger {
                    places.addItemWithTitle(&NSString::from_str(tr().where_left));
                }
            }
            let usual = PLACES.iter().position(|p| *p == s.position).unwrap_or(0);
            places.selectItemAtIndex(if s.panel.spot.is_some() { PLACES.len() } else { usual } as NSInteger);
        }
        if let Some(reset) = v.reset.get() {
            reset.setHidden(s.panel == Arrangement::default());
        }
        let allowed = system::can_paste(false);
        v.permission.setStringValue(&NSString::from_str(if allowed { tr().may_paste } else { tr().may_not_paste }));
        v.allow.setHidden(allowed);
        v.paste_status.setHidden(!s.paste_directly);
        v.hint.setHidden(!s.paste_directly || allowed);
        if let Some(sounds) = v.sounds.get() {
            sounds.setEnabled(s.sound);
        }
        self.fit_general();
        *v.apps.borrow_mut() = s.ignored_apps;
        v.ignored.reloadData();
    }

    /// The first page grows when it has a permission to explain.
    fn fit_general(&self) {
        let Some(tabs) = self.ivars()._tabs.get() else { return };
        let general = tabs.tabViewItems().firstObject().and_then(|i| i.viewController(self.mtm()));
        let Some(controller) = general else { return };
        // The page itself would answer with the height the window has now.
        let Some(content) = controller.view().subviews().firstObject() else { return };
        content.layoutSubtreeIfNeeded();
        let size = NSSize::new(PAGE_WIDTH, content.fittingSize().height + 2.0 * PAGE_MARGIN);
        if size.height == controller.preferredContentSize().height {
            return;
        }
        controller.setPreferredContentSize(size);
        // The tabs follow this size only when switching page.
        if tabs.selectedTabViewItemIndex() == 0 {
            self.ivars().window.setContentSize(size);
        }
    }

    fn build(&self) {
        let mtm = self.mtm();
        let tabs = NSTabViewController::new(mtm);
        tabs.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
        for (name, icon, page) in [
            (tr().general, "gearshape", self.general()),
            (tr().history, "clock.arrow.circlepath", self.history()),
            (tr().privacy, "hand.raised", self.privacy()),
            (tr().about, "info.circle", self.about()),
        ] {
            let controller = NSViewController::new(mtm);
            controller.setView(&page);
            controller.setTitle(Some(&NSString::from_str(name)));
            // Lets the window shrink and grow to fit each page.
            controller.setPreferredContentSize(page.fittingSize());
            let item = NSTabViewItem::tabViewItemWithViewController(&controller);
            item.setLabel(&NSString::from_str(name));
            item.setImage(views::symbol(icon, name).as_deref());
            tabs.addTabViewItem(&item);
        }
        let w = &self.ivars().window;
        w.setContentViewController(Some(&tabs));
        w.setDelegate(Some(ProtocolObject::from_ref(self)));
        w.center();
        let _ = self.ivars()._tabs.set(tabs);
    }

    // MARK: Pages

    fn general(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let s = app().settings();
        let names: Vec<String> =
            [tr().automatic].into_iter().chain(Language::ALL.map(Language::name)).map(String::from).collect();
        let language = self.popup(Field::Language, &names, strings::choice().map_or(0, |l| l as usize + 1));
        let recorder = Recorder::new(mtm);
        let v = self.ivars();
        let places = self.popup(
            Field::Position,
            &[tr().at_pointer.into(), tr().under_icon.into(), tr().in_the_middle.into()],
            0,
        );
        let reset = self.button(tr().reset_panel, sel!(resetPanel:));
        let position = self.column(&[&places, &self.note(tr().move_note, 250.0), &reset]);
        let _ = v.places.set(places);
        let _ = v.reset.set(reset);
        let paste = self.checkbox(Field::Paste, tr().paste_directly, s.paste_directly);

        v.allow.setTitle(&NSString::from_str(tr().allow));
        v.allow.setBezelStyle(NSBezelStyle::Push);
        v.allow.setControlSize(NSControlSize::Small);
        v.allow.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        // SAFETY: the action exists on this class, which outlives the button.
        unsafe {
            v.allow.setTarget(Some(self));
            v.allow.setAction(Some(sel!(allowPaste:)));
        }
        v.paste_status.addArrangedSubview(&v.permission);
        v.paste_status.addArrangedSubview(&v.allow);
        v.hint.setStringValue(&NSString::from_str(tr().allow_note));
        style_note(&v.hint, 250.0);
        let pasting = self.column(&[&paste, &v.paste_status, &v.hint]);

        let flash = self.checkbox(Field::Flash, tr().blink, s.flash_icon);
        let sound = self.checkbox(Field::Sound, tr().play_sound, s.sound);
        let which = self.sound_menu(sounds::position(&s.sound_name));
        let sounding = NSStackView::new(mtm);
        sounding.setAlignment(NSLayoutAttribute::FirstBaseline);
        sounding.addArrangedSubview(&sound);
        sounding.addArrangedSubview(&which);
        let _ = v.sounds.set(which);
        let notify = self.checkbox(Field::Notify, tr().notify, s.notify);
        // SAFETY: reading the status of our own login item.
        let at_login = unsafe { SMAppService::mainAppService().status() } == SMAppServiceStatus::Enabled;
        let login = self.checkbox(Field::Login, tr().open_at_login, at_login);
        self.page(&[
            (tr().language, &language),
            (tr().shortcut, &recorder),
            (tr().open, &position),
            (tr().on_selection, &pasting),
            (tr().on_copy, &flash),
            ("", &sounding),
            ("", &notify),
            (tr().startup, &login),
        ])
    }

    fn history(&self) -> Retained<NSView> {
        let s = app().settings();
        let days = |field, current: u32| {
            let names: Vec<String> = DAYS.iter().map(|d| days_name(*d).to_string()).collect();
            self.popup(field, &names, DAYS.iter().position(|d| *d == current).unwrap_or(DAYS.len() - 1))
        };
        let spaces: Vec<String> = SPACE.iter().map(|m| space_name(*m)).collect();
        let space =
            self.popup(Field::Space, &spaces, SPACE.iter().position(|m| *m == s.max_mb).unwrap_or(SPACE.len() - 1));
        let images = self.checkbox(Field::Images, tr().images, s.save_images);
        let files = self.checkbox(Field::Files, tr().files, s.save_files);
        let clear = self.button(tr().clear_button, sel!(clear:));
        let note = tr().limits_note;
        let note = self.note(note, 250.0);
        self.page(&[
            (tr().also_save, &images),
            ("", &files),
            (tr().keep_text, &days(Field::TextDays, s.text_days)),
            (tr().keep_images, &days(Field::ImageDays, s.image_days)),
            (tr().keep_files, &days(Field::FileDays, s.file_days)),
            (tr().use_at_most, &space),
            ("", &note),
            (tr().in_use, &self.ivars().usage),
            ("", &clear),
        ])
    }

    fn privacy(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let t = &self.ivars().ignored;
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("app"));
        column.setWidth(260.0);
        t.addTableColumn(&column);
        t.setHeaderView(None);
        t.setRowHeight(24.0);
        // SAFETY: this object outlives its window.
        unsafe {
            t.setDataSource(Some(ProtocolObject::from_ref(self)));
            t.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(t));
        scroll.setHasVerticalScroller(true);
        scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        scroll.widthAnchor().constraintEqualToConstant(290.0).setActive(true);
        scroll.heightAnchor().constraintEqualToConstant(150.0).setActive(true);

        let buttons = NSStackView::new(mtm);
        buttons.addArrangedSubview(&self.button(tr().add, sel!(addApp:)));
        buttons.addArrangedSubview(&self.button(tr().remove, sel!(removeApp:)));
        let note = tr().confidential_note;
        let note = self.note(note, 290.0);
        self.page(&[(tr().ignored_apps, &scroll), ("", &buttons), ("", &note)])
    }

    fn about(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let stack = NSStackView::new(mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        let image = objc2_app_kit::NSApplication::sharedApplication(mtm).applicationIconImage().unwrap_or_default();
        let icon = NSImageView::imageViewWithImage(&image, mtm);
        icon.widthAnchor().constraintEqualToConstant(96.0).setActive(true);
        icon.heightAnchor().constraintEqualToConstant(96.0).setActive(true);
        let name = views::label(mtm, "ClipStack", 20.0, &NSColor::labelColor());
        name.setFont(Some(&NSFont::boldSystemFontOfSize(20.0)));
        let version = format!("{} {}", tr().version, env!("CARGO_PKG_VERSION"));
        let version = views::label(mtm, &version, 12.0, &NSColor::secondaryLabelColor());
        let link = self.button(tr().code, sel!(openRepository:));
        let check = self.button(tr().look_for_updates, sel!(checkUpdates:));
        let daily = tr().daily_check;
        let daily = self.checkbox(Field::Updates, daily, app().settings().check_updates);
        for v in [&**icon as &NSView, &name, &version, &check, &daily, &link] {
            stack.addArrangedSubview(v);
        }
        for v in [&*version as &NSView, &daily] {
            stack.setCustomSpacing_afterView(16.0, v);
        }
        self.wrap(&stack)
    }

    // MARK: Controls

    /// A two-column form: names on the left, controls on the right.
    fn page(&self, rows: &[(&str, &NSView)]) -> Retained<NSView> {
        let mtm = self.mtm();
        let cells: Vec<Retained<NSArray<NSView>>> = rows
            .iter()
            .map(|(name, control)| {
                let name = if name.is_empty() { String::new() } else { format!("{name}{}", tr().colon) };
                let l = NSTextField::labelWithString(&NSString::from_str(&name), mtm);
                NSArray::from_slice(&[&*l as &NSView, control])
            })
            .collect();
        let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&cells), mtm);
        grid.setRowSpacing(8.0);
        grid.setColumnSpacing(10.0);
        grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
        grid.columnAtIndex(0).setXPlacement(NSGridCellPlacement::Trailing);
        // Lists and long notes have no useful baseline.
        for (i, (_, control)) in rows.iter().enumerate() {
            if control.downcast_ref::<NSScrollView>().is_some() {
                grid.rowAtIndex(i as NSInteger).setRowAlignment(NSGridRowAlignment::None);
            }
        }
        self.wrap(&grid)
    }

    /// Centers the content on a page of fixed width.
    fn wrap(&self, content: &NSView) -> Retained<NSView> {
        let page = NSView::new(self.mtm());
        page.addSubview(content);
        content.setTranslatesAutoresizingMaskIntoConstraints(false);
        let constraints = [
            page.widthAnchor().constraintEqualToConstant(PAGE_WIDTH),
            content.centerXAnchor().constraintEqualToAnchor(&page.centerXAnchor()),
            content.topAnchor().constraintEqualToAnchor_constant(&page.topAnchor(), PAGE_MARGIN),
            page.bottomAnchor().constraintEqualToAnchor_constant(&content.bottomAnchor(), PAGE_MARGIN),
        ];
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&constraints));
        page
    }

    /// Controls that belong together, one under the other. Hidden ones take no room.
    fn column(&self, controls: &[&NSView]) -> Retained<NSStackView> {
        let stack = NSStackView::new(self.mtm());
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(6.0);
        for c in controls {
            stack.addArrangedSubview(c);
        }
        stack
    }

    fn note(&self, s: &str, width: f64) -> Retained<NSTextField> {
        let note = NSTextField::wrappingLabelWithString(&NSString::from_str(s), self.mtm());
        style_note(&note, width);
        note
    }

    fn button(&self, title: &str, action: Sel) -> Retained<NSButton> {
        // SAFETY: callers pass an action this class implements.
        unsafe {
            NSButton::buttonWithTitle_target_action(&NSString::from_str(title), Some(self), Some(action), self.mtm())
        }
    }

    fn checkbox(&self, field: Field, title: &str, on: bool) -> Retained<NSButton> {
        // SAFETY: the action exists on this class.
        let b = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(title),
                Some(self),
                Some(sel!(changed:)),
                self.mtm(),
            )
        };
        b.setTag(field as NSInteger);
        b.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
        b
    }

    fn popup(&self, field: Field, names: &[String], selected: usize) -> Retained<NSPopUpButton> {
        let p = NSPopUpButton::new(self.mtm());
        for n in names {
            p.addItemWithTitle(&NSString::from_str(n));
        }
        p.selectItemAtIndex(selected as NSInteger);
        p.setTag(field as NSInteger);
        // SAFETY: the action exists on this class, which outlives the control.
        unsafe {
            p.setTarget(Some(self));
            p.setAction(Some(sel!(changed:)));
        }
        p
    }

    /// Titles take a place in the menu too, so each sound carries its own position as a tag.
    fn sound_menu(&self, selected: usize) -> Retained<NSPopUpButton> {
        let names: Vec<String> = sounds::ALL.iter().map(|s| s.name().to_string()).collect();
        let p = self.popup(Field::SoundName, &names, selected);
        for i in 0..p.numberOfItems() {
            if let Some(item) = p.itemAtIndex(i) {
                item.setTag(i);
            }
        }
        if let Some(menu) = p.menu() {
            // From the last, or each title would move the places of the next ones.
            for (at, title) in sounds::titles().rev() {
                let title = NSMenuItem::sectionHeaderWithTitle(&NSString::from_str(title), self.mtm());
                menu.insertItem_atIndex(&title, at as NSInteger);
            }
        }
        p
    }

    // MARK: Changes

    fn change(&self, sender: &AnyObject) {
        // NSPopUpButton is an NSButton too, so this covers both.
        let Some(control) = sender.downcast_ref::<NSButton>() else { return };
        let Some(field) = usize::try_from(control.tag()).ok().and_then(|t| Field::ALL.get(t).copied()) else { return };
        let on = control.state() == NSControlStateValueOn;
        let index = sender.downcast_ref::<NSPopUpButton>().map_or(0, |p| p.indexOfSelectedItem().max(0) as usize);
        let mut s = app().settings();
        match field {
            Field::Language => {
                let choice = index.checked_sub(1).and_then(|i| Language::ALL.get(i).copied());
                return app().set_language(choice);
            }
            Field::Position => {
                let usual = PLACES.get(index);
                s.position = usual.copied().unwrap_or(s.position);
                s.panel.spot = if usual.is_some() { None } else { self.ivars().spot.get() };
            }
            Field::Paste => s.paste_directly = on,
            Field::Flash => s.flash_icon = on,
            Field::Sound => s.sound = on,
            Field::SoundName => {
                let tag = sender.downcast_ref::<NSPopUpButton>().map_or(0, |p| p.selectedTag());
                let Some(sound) = sounds::ALL.get(tag as usize) else { return };
                s.sound_name = sound.id.into();
            }
            Field::Notify => {
                s.notify = on;
                if on {
                    ask_for_notifications();
                }
            }
            Field::Login => return self.set_login(on, control),
            Field::TextDays => s.text_days = DAYS[index.min(DAYS.len() - 1)],
            Field::ImageDays => s.image_days = DAYS[index.min(DAYS.len() - 1)],
            Field::FileDays => s.file_days = DAYS[index.min(DAYS.len() - 1)],
            Field::Space => s.max_mb = SPACE[index.min(SPACE.len() - 1)],
            Field::Images => s.save_images = on,
            Field::Files => s.save_files = on,
            Field::Updates => s.check_updates = on,
        }
        let heard = matches!(field, Field::Sound | Field::SoundName) && s.sound;
        app().apply(s);
        if heard {
            app().play_sound();
        }
        self.refresh();
    }

    fn set_login(&self, on: bool, control: &NSButton) {
        // SAFETY: registers or removes this very app as a login item.
        let result = unsafe {
            let service = SMAppService::mainAppService();
            if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() }
        };
        if let Err(e) = result {
            control.setState(if on { NSControlStateValueOff } else { NSControlStateValueOn });
            let alert = NSAlert::new(self.mtm());
            alert.setMessageText(&NSString::from_str(tr().change_refused));
            alert.setInformativeText(&e.localizedDescription());
            alert.runModal();
        }
    }

    // MARK: Ignored apps

    fn ignored_row(&self, row: usize) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let id = self.ivars().apps.borrow().get(row)?.clone();
        let workspace = NSWorkspace::sharedWorkspace();
        let path = workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(&id)).and_then(|u| u.path());
        // An app that is not installed keeps its identifier as the name.
        let name = path.as_ref().map_or(id, |p| {
            let p = p.to_string();
            p.rsplit('/').next().unwrap_or(&p).trim_end_matches(".app").to_string()
        });
        let cell = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, 260.0, 24.0));
        if let Some(icon) = path.and_then(|p| views::shrink(&workspace.iconForFile(&p), 16.0)) {
            let image = NSImageView::imageViewWithImage(&icon, mtm);
            image.setFrame(rect(4.0, 4.0, 16.0, 16.0));
            cell.addSubview(&image);
        }
        let l = views::label(mtm, &name, 12.0, &NSColor::labelColor());
        l.setFrame(rect(26.0, 4.0, 230.0, 16.0));
        cell.addSubview(&l);
        Some(cell)
    }

    fn choose_app(&self) {
        let open = NSOpenPanel::openPanel(self.mtm());
        open.setDirectoryURL(Some(&NSURL::fileURLWithPath(ns_string!("/Applications"))));
        open.setAllowsMultipleSelection(false);
        if open.runModal() != NSModalResponseOK {
            return;
        }
        let id = open.URL().and_then(|u| NSBundle::bundleWithURL(&u)).and_then(|b| b.bundleIdentifier());
        if let Some(id) = id {
            app().ignore_app(&id.to_string());
            self.refresh();
        }
    }

    #[cfg(feature = "self-test")]
    pub fn window(&self) -> Retained<NSWindow> {
        self.ivars().window.clone()
    }

    #[cfg(feature = "self-test")]
    pub fn click_allow(&self) {
        let allow = &self.ivars().allow;
        // The button is hidden where the permission is already there.
        allow.setHidden(false);
        // SAFETY: a click with no sender is allowed.
        unsafe { allow.performClick(None) };
    }

    /// How many places the panel can open at, and which one is chosen.
    #[cfg(feature = "self-test")]
    pub fn places(&self) -> (isize, isize) {
        self.ivars().places.get().map_or((0, -1), |p| (p.numberOfItems(), p.indexOfSelectedItem()))
    }

    #[cfg(feature = "self-test")]
    pub fn choose_place(&self, index: isize) {
        if let Some(places) = self.ivars().places.get() {
            places.selectItemAtIndex(index);
            self.change(places);
        }
    }

    /// Nothing when there is nothing to undo.
    #[cfg(feature = "self-test")]
    pub fn reset_button(&self) -> Option<Retained<NSButton>> {
        self.ivars().reset.get().filter(|b| !b.isHidden()).cloned()
    }

    #[cfg(feature = "self-test")]
    pub fn click_sound(&self, on: bool) {
        let sound = self.checkbox(Field::Sound, "", !on);
        // SAFETY: a click with no sender is allowed.
        unsafe { sound.performClick(None) };
    }

    /// Chooses from the menu without opening it, which would wait for a real click.
    #[cfg(feature = "self-test")]
    pub fn choose_sound(&self, index: usize) {
        if let Some(menu) = self.ivars().sounds.get() {
            menu.selectItemWithTag(index as NSInteger);
            self.change(menu);
        }
    }

    #[cfg(feature = "self-test")]
    pub fn can_choose_sound(&self) -> bool {
        self.ivars().sounds.get().is_some_and(|m| m.isEnabled())
    }

    #[cfg(feature = "self-test")]
    pub fn click_daily_check(&self) {
        let daily = self.checkbox(Field::Updates, "", true);
        // SAFETY: a click with no sender is allowed.
        unsafe { daily.performClick(None) };
    }

    /// Looks as if macOS had not given the permission to paste yet.
    #[cfg(feature = "self-test")]
    pub fn show_not_allowed(&self) {
        let v = self.ivars();
        v.permission.setStringValue(&NSString::from_str(tr().may_not_paste));
        v.allow.setHidden(false);
        v.hint.setHidden(false);
        self.fit_general();
    }

    /// 0 is "automatic".
    #[cfg(feature = "self-test")]
    pub fn choose_language(&self, index: isize) {
        let names = vec![String::new(); Language::ALL.len() + 1];
        let menu = self.popup(Field::Language, &names, index as usize);
        self.change(&menu);
    }

    /// The name of the page on show.
    #[cfg(feature = "self-test")]
    pub fn page_name(&self) -> String {
        let tabs = self.ivars()._tabs.get().expect("built");
        tabs.tabViewItems().objectAtIndex(tabs.selectedTabViewItemIndex() as usize).label().to_string()
    }

    #[cfg(feature = "self-test")]
    pub fn select_tab(&self, index: isize) {
        if let Some(t) = self.ivars()._tabs.get() {
            t.setSelectedTabViewItemIndex(index);
        }
    }
}
