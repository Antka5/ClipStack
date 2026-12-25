//! The settings window. Like the panel, it exists only while it is open.

use crate::app::app;
use crate::login;
use crate::maccy;
use crate::panel::{MARGIN, RADIUS, WIDTH};
use crate::settings_file;
use crate::sounds;
use crate::strings::{self, Language, tr};
use crate::system;
use crate::uninstall;
use crate::views::{self, ClipCell, Front, Sizes, rect};
use crate::voice;
use block2::StackBlock;
use copylatch_core::{Arrangement, Clip, Hotkey, Kind, Look, PanelPosition, Settings, Theme, Tint};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::NSAccessibility;
use objc2_app_kit::{
    NSAlert, NSAppearanceCustomization, NSApplication, NSBackgroundStyle, NSBackingStoreType, NSBezelStyle,
    NSBezierPath, NSButton, NSColor, NSControlSize, NSControlStateValueOff, NSControlStateValueOn,
    NSControlTextEditingDelegate, NSEvent, NSFocusRingType, NSFont, NSGridCellPlacement, NSGridRowAlignment,
    NSGridView, NSImageView, NSLayoutAttribute, NSLayoutConstraint, NSModalResponseOK,
    NSObjectNSKeyValueBindingCreation, NSOpenPanel, NSPopUpButton, NSScrollView, NSStackView, NSTabView,
    NSTabViewController, NSTabViewControllerTabStyle, NSTabViewItem, NSTableCellView, NSTableColumn, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTextField, NSTitleBinding, NSUserInterfaceLayoutOrientation, NSView,
    NSViewController, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSBundle, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
    ns_string,
};
use std::cell::{Cell, OnceCell, RefCell};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const PAGE_WIDTH: f64 = 500.0;
const PAGE_MARGIN: f64 = 22.0;
/// The same on every page, or the line between names and controls would move from one
/// to the other. The longest row is the one with the permission to paste, in Dutch.
const CONTROLS_WIDTH: f64 = 302.0;
/// Also of the list of apps.
const NOTE_WIDTH: f64 = 290.0;
/// Above the first row of a group, on top of what there is between two rows.
const GROUP_GAP: f64 = 12.0;

/// The apps in the first list of those to ignore that macOS does not come with. Without
/// them, whoever has not installed one would read its identifier.
const KNOWN_APPS: [(&str, &str); 4] = [
    ("com.1password.1password", "1Password"),
    ("com.agilebits.onepassword7", "1Password 7"),
    ("com.bitwarden.desktop", "Bitwarden"),
    ("org.keepassxc.keepassxc", "KeePassXC"),
];

/// A name and its control. One without a name goes with the one above.
type Row<'a> = (&'a str, &'a NSView);

/// A name and what follows it, as on the page: "Also save: Images".
fn named(name: &str, what: &str) -> String {
    format!("{name}{} {what}", tr().colon)
}

fn style_note(note: &NSTextField) {
    note.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    note.setTextColor(Some(&NSColor::secondaryLabelColor()));
    note.widthAnchor().constraintEqualToConstant(NOTE_WIDTH).setActive(true);
}

fn grid_in(page: &NSView) -> Option<Retained<NSGridView>> {
    page.subviews().iter().find_map(|v| v.downcast::<NSGridView>().ok())
}

/// All as wide as the widest one. They have to be on a page already.
fn same_width(controls: &[&NSView]) {
    for pair in controls.windows(2) {
        pair[0].widthAnchor().constraintEqualToAnchor(&pair[1].widthAnchor()).setActive(true);
    }
}

const DAYS: [u32; 7] = Settings::DAYS;
const SPACE: [u32; 6] = Settings::SPACES;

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
    Theme,
    Tint,
    Lines,
    TextSize,
    TextDays,
    ImageDays,
    FileDays,
    Space,
    Images,
    Files,
    ReadImages,
    Secrets,
    Updates,
}

impl Field {
    const ALL: [Field; 21] = [
        Field::Language,
        Field::Position,
        Field::Paste,
        Field::Flash,
        Field::Sound,
        Field::SoundName,
        Field::Notify,
        Field::Login,
        Field::Theme,
        Field::Tint,
        Field::Lines,
        Field::TextSize,
        Field::TextDays,
        Field::ImageDays,
        Field::FileDays,
        Field::Space,
        Field::Images,
        Field::Files,
        Field::ReadImages,
        Field::Secrets,
        Field::Updates,
    ];
}

/// The menu in a row of a page: the control itself, or among those it holds.
fn popup_in(control: &NSView) -> Option<Retained<NSPopUpButton>> {
    match control.downcast_ref::<NSPopUpButton>() {
        Some(p) => Some(p.retain()),
        None => control.subviews().iter().find_map(|v| v.downcast::<NSPopUpButton>().ok()),
    }
}

// MARK: Shortcut recorder

const FIELD_RADIUS: f64 = 6.0;
/// As high as a menu, with the text on the same line.
const FIELD_HEIGHT: f64 = 24.0;
const FIELD_BASELINE: f64 = 7.0;

define_class!(
    // SAFETY: NSButton may be subclassed and Recorder has no Drop.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchRecorder"]
    #[ivars = Cell<bool>]
    struct Recorder;

    unsafe impl NSObjectProtocol for Recorder {}

    impl Recorder {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool { true }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _: &NSEvent) { self.switch() }

        /// The space bar, or VoiceOver.
        #[unsafe(method(press:))]
        fn press(&self, _: Option<&AnyObject>) { self.switch() }

        /// The name on its left and the keys, which are its title.
        #[unsafe(method_id(accessibilityLabel))]
        fn spoken(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&named(tr().shortcut, &self.title().to_string())))
        }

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

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            // SAFETY: same signature as the overridden method.
            let _: () = unsafe { msg_send![super(self), viewDidChangeEffectiveAppearance] };
            self.paint();
        }

        /// AppKit answers as if the button were as high as its title, and the name on its
        /// left would stand higher than the keys.
        #[unsafe(method(firstBaselineOffsetFromTop))]
        fn first_baseline(&self) -> f64 { FIELD_HEIGHT - FIELD_BASELINE }

        #[unsafe(method(lastBaselineOffsetFromBottom))]
        fn last_baseline(&self) -> f64 { FIELD_BASELINE }

        /// Without a border of its own, a button would have the ring around its title.
        #[unsafe(method(drawFocusRingMask))]
        fn focus_ring(&self) {
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), FIELD_RADIUS, FIELD_RADIUS).fill();
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_bounds(&self) -> NSRect { self.bounds() }
    }
);

impl Recorder {
    fn new(mtm: MainThreadMarker) -> Retained<Recorder> {
        let this = Self::alloc(mtm).set_ivars(Cell::new(false));
        // SAFETY: NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 160.0, 24.0)] };
        this.setBordered(false);
        this.setToolTip(Some(&NSString::from_str(tr().shortcut_tip)));
        // SAFETY: the action exists on this class, and a button does not own its target.
        unsafe {
            this.setTarget(Some(&this));
            this.setAction(Some(sel!(press:)));
        }
        this.describe();
        this.paint();
        this.heightAnchor().constraintEqualToConstant(FIELD_HEIGHT).setActive(true);
        this
    }

    /// Like a text field, which says that one can click and type. It is still a button,
    /// for VoiceOver and the space bar.
    fn paint(&self) {
        let waiting = self.ivars().get();
        let ink = if waiting { NSColor::secondaryLabelColor() } else { NSColor::labelColor() };
        self.setContentTintColor(Some(&ink));
        // The border already says it.
        self.setFocusRingType(if waiting { NSFocusRingType::None } else { NSFocusRingType::Default });
        let paint = StackBlock::new(|| {
            views::fill(self, Some(&NSColor::textBackgroundColor()), FIELD_RADIUS);
            let (edge, width) =
                if waiting { (NSColor::controlAccentColor(), 2.0) } else { (NSColor::separatorColor(), 1.0) };
            views::outline(self, Some(&edge), width);
        });
        self.effectiveAppearance().performAsCurrentDrawingAppearance(&paint);
    }

    fn describe(&self) {
        self.setTitle(&NSString::from_str(&system::describe(app().settings().hotkey)));
    }

    fn switch(&self) {
        if self.ivars().get() { self.stop() } else { self.start() }
    }

    fn start(&self) {
        self.ivars().set(true);
        app().set_hotkey_enabled(false);
        self.setTitle(&NSString::from_str(tr().press_keys));
        self.paint();
        if let Some(w) = self.window() {
            w.makeFirstResponder(Some(self));
        }
        voice::say(|| tr().press_keys.into());
    }

    fn stop(&self) {
        self.ivars().set(false);
        app().set_hotkey_enabled(true);
        self.describe();
        self.paint();
        app().shortcut_changed();
    }

    fn record(&self, event: &NSEvent) -> bool {
        const ESCAPE: u16 = 53;
        if !self.ivars().get() {
            return false;
        }
        let modifiers = system::to_carbon(event.modifierFlags());
        let code = event.keyCode();
        if code == ESCAPE && modifiers == 0 {
            self.stop();
            return true;
        }
        let hotkey = Hotkey { key_code: u32::from(code), modifiers };
        if !hotkey.spares_typing() {
            if !event.isARepeat() {
                self.setTitle(&NSString::from_str(tr().needs_modifier));
                voice::say(|| tr().needs_modifier.into());
            }
            return true;
        }
        let old = app().settings();
        app().apply(Settings { hotkey, ..old.clone() });
        if !app().set_hotkey_enabled(true) {
            app().apply(old);
            let alert = NSAlert::new(self.mtm());
            alert.setMessageText(&NSString::from_str(tr().shortcut_taken));
            alert.runModal();
        }
        self.stop();
        voice::say(|| self.title().to_string());
        true
    }
}

// MARK: Window

pub struct Ivars {
    window: Retained<NSWindow>,
    ignored: Retained<NSTableView>,
    usage: Retained<NSTextField>,
    /// Under the shortcut, for as long as another app has it.
    taken: Retained<NSTextField>,
    places: OnceCell<Retained<NSPopUpButton>>,
    /// Where the panel was left, to go back to it after trying the other places.
    spot: Cell<Option<(u32, u32)>>,
    reset: OnceCell<Retained<NSButton>>,
    permission: Retained<NSTextField>,
    allow: Retained<NSButton>,
    hint: Retained<NSTextField>,
    /// Permission and button, shown only to those who want Copylatch to paste.
    paste_status: Retained<NSStackView>,
    /// Which sound to play, enabled only when there is one to play.
    sounds: OnceCell<Retained<NSPopUpButton>>,
    notify: OnceCell<Retained<NSButton>>,
    /// Note and button, shown when macOS does not allow notifications.
    not_notified: OnceCell<Retained<NSStackView>>,
    /// A piece of the panel, to see how it will look.
    sample: Retained<NSVisualEffectView>,
    sample_height: Retained<NSLayoutConstraint>,
    apps: RefCell<Vec<String>>,
    /// Only for those who have Maccy.
    maccy: OnceCell<Retained<NSButton>>,
    /// Enabled only when an app is chosen.
    remove: OnceCell<Retained<NSButton>>,
    _tabs: OnceCell<Retained<Tabs>>,
}

define_class!(
    // SAFETY: the method of NSTabViewController is called first, and Tabs has no Drop.
    #[unsafe(super(NSTabViewController))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchPrefsTabs"]
    pub struct Tabs;

    impl Tabs {
        /// The settings open again on the last page chosen.
        #[unsafe(method(tabView:didSelectTabViewItem:))]
        fn did_select(&self, view: &NSTabView, item: Option<&NSTabViewItem>) {
            // SAFETY: the same method, with the same arguments.
            let _: () = unsafe { msg_send![super(self), tabView: view, didSelectTabViewItem: item] };
            app().settings_page().set(self.selectedTabViewItemIndex());
        }
    }
);

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Prefs has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchPrefs"]
    #[ivars = Ivars]
    pub struct Prefs;

    unsafe impl NSObjectProtocol for Prefs {}

    unsafe impl NSWindowDelegate for Prefs {
        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _: &NSNotification) {
            self.leave();
            app().settings_closed();
        }

        /// Back from System Settings: the permissions may have changed.
        #[unsafe(method(windowDidBecomeKey:))]
        fn became_key(&self, _: &NSNotification) {
            app().ask_to_notify();
            self.refresh();
            app().say_settings_soon();
        }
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

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _: &NSNotification) { self.update_remove() }
    }

    impl Prefs {
        #[unsafe(method(changed:))]
        fn changed(&self, sender: &AnyObject) { self.change(sender) }

        #[unsafe(method(allowPaste:))]
        fn allow_paste(&self, _: Option<&AnyObject>) {
            app().request_paste();
            self.refresh();
        }

        #[unsafe(method(allowNotifications:))]
        fn allow_notifications(&self, _: Option<&AnyObject>) {
            if app().live() {
                system::open_notification_settings();
            }
        }

        #[unsafe(method(resetPanel:))]
        fn reset_panel(&self, _: Option<&AnyObject>) {
            app().reset_panel();
            self.refresh();
        }

        #[unsafe(method(exportSettings:))]
        fn export_settings(&self, _: Option<&AnyObject>) { settings_file::export() }

        #[unsafe(method(importSettings:))]
        fn import_settings(&self, _: Option<&AnyObject>) { settings_file::import() }

        #[unsafe(method(importFromMaccy:))]
        fn import_from_maccy(&self, _: Option<&AnyObject>) { app().imports().start(false) }

        #[unsafe(method(clear:))]
        fn clear(&self, _: Option<&AnyObject>) { app().confirm_clear() }

        #[unsafe(method(addApp:))]
        fn add_app(&self, _: Option<&AnyObject>) { self.choose_apps() }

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

        #[unsafe(method(uninstall:))]
        fn uninstall(&self, _: Option<&AnyObject>) { uninstall::start() }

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
        let sample = NSVisualEffectView::new(mtm);
        let sample_height = sample.heightAnchor().constraintEqualToConstant(0.0);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            sample,
            sample_height,
            ignored: NSTableView::new(mtm),
            usage: NSTextField::labelWithString(ns_string!(""), mtm),
            taken: NSTextField::wrappingLabelWithString(ns_string!(""), mtm),
            places: OnceCell::new(),
            spot: Cell::default(),
            reset: OnceCell::new(),
            permission: views::label(mtm, "", 11.0, &NSColor::secondaryLabelColor()),
            allow: NSButton::new(mtm),
            hint: NSTextField::wrappingLabelWithString(ns_string!(""), mtm),
            paste_status: NSStackView::new(mtm),
            sounds: OnceCell::new(),
            notify: OnceCell::new(),
            not_notified: OnceCell::new(),
            apps: RefCell::default(),
            maccy: OnceCell::new(),
            remove: OnceCell::new(),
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

    /// Chooses a page by its name, wherever it is among the others. The settings do not
    /// open there the next time: whoever asked for it was not looking for them.
    pub fn turn_to(&self, page: &str) {
        let Some(tabs) = self.ivars()._tabs.get() else { return };
        let name = NSString::from_str(page);
        let Some(index) = tabs.tabViewItems().iter().position(|t| t.label() == name) else { return };
        let last = app().settings_page().get();
        tabs.setSelectedTabViewItemIndex(index as NSInteger);
        app().settings_page().set(last);
    }

    /// Before the window closes. The title follows the pages, and would keep them.
    pub fn leave(&self) {
        let w = &self.ivars().window;
        w.setDelegate(None);
        // SAFETY: a constant of AppKit.
        w.unbind(unsafe { NSTitleBinding });
    }

    /// Opens where `old` was, which has to leave first. The texts of a window
    /// are set when it is built, so a new language takes a new window.
    pub fn replace(&self, old: &Prefs) {
        let (new, old) = (&self.ivars().window, &old.ivars().window);
        let frame = old.frame();
        new.setFrameTopLeftPoint(NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height));
        self.show();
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
        if let (Some(notify), Some(note)) = (v.notify.get(), v.not_notified.get()) {
            // On, it would promise what macOS does not let through.
            let refused = app().refuses_to_notify();
            notify.setState(if s.notify && !refused { NSControlStateValueOn } else { NSControlStateValueOff });
            note.setHidden(!(s.notify && refused));
        }
        if let Some(b) = v.maccy.get() {
            let busy = app().imports().is_running();
            b.setEnabled(!busy);
            b.setTitle(&NSString::from_str(if busy { tr().importing } else { tr().import }));
        }
        self.show_sample();
        self.show_refusal();
        self.fit(1);
        *v.apps.borrow_mut() = s.ignored_apps;
        v.ignored.reloadData();
        self.update_remove();
    }

    fn update_remove(&self) {
        let v = self.ivars();
        if let Some(remove) = v.remove.get() {
            remove.setEnabled(v.ignored.selectedRow() >= 0);
        }
    }

    /// Whether somebody is changing something here.
    pub fn is_in_use(&self) -> bool {
        #[cfg(feature = "self-test")]
        if crate::selftest::settings_in_use() {
            return true;
        }
        self.ivars().window.isKeyWindow()
    }

    /// Whether another app has the shortcut.
    pub fn show_refusal(&self) {
        self.ivars().taken.setHidden(!app().shortcut_refused());
        self.fit(0);
    }

    /// Some pages change height: the first one when it has something to
    /// explain, the second one with the lines of its sample.
    fn fit(&self, page: usize) {
        let Some(tabs) = self.ivars()._tabs.get() else { return };
        let item = tabs.tabViewItems().iter().nth(page);
        let Some(controller) = item.and_then(|i| i.viewController(self.mtm())) else { return };
        // The page itself would answer with the height the window has now.
        let contents = controller.view().subviews();
        let heights = contents.iter().map(|c| {
            c.layoutSubtreeIfNeeded();
            c.fittingSize().height + PAGE_MARGIN
        });
        let size = NSSize::new(PAGE_WIDTH, heights.sum::<f64>() + PAGE_MARGIN);
        if size.height == controller.preferredContentSize().height {
            return;
        }
        controller.setPreferredContentSize(size);
        // The tabs follow this size only when switching page.
        if tabs.selectedTabViewItemIndex() == page as NSInteger {
            self.ivars().window.setContentSize(size);
        }
    }

    /// Two made-up clips, as the panel would show them now.
    fn show_sample(&self) {
        let mtm = self.mtm();
        let v = self.ivars();
        let (sizes, now) = (Sizes::chosen(), system::now());
        let clip = |kind, title: &str, app: &str| Clip {
            id: 0,
            kind,
            title: title.into(),
            name: None,
            app_id: None,
            app_name: Some(app.into()),
            source_url: None,
            first_at: now,
            last_at: now,
            copies: 1,
            pinned: false,
            bytes: 0,
            size: None,
            hidden: None,
        };
        let ours = NSApplication::sharedApplication(mtm).applicationIconImage();
        for old in v.sample.subviews().iter() {
            old.removeFromSuperview();
        }
        // From the bottom, where the coordinates begin.
        let clips = [
            (clip(Kind::Link, REPOSITORY, "Safari"), views::app_icon("com.apple.Safari", &sizes)),
            (clip(Kind::Text, tr().move_note, "Copylatch"), ours.and_then(|i| sizes.icon(&i, views::APP))),
        ];
        let count = clips.len();
        for (i, (clip, icon)) in clips.into_iter().enumerate() {
            let cell = ClipCell::new(mtm, sizes);
            cell.show(WIDTH - 2.0 * MARGIN, &clip, Front::of(&clip, icon), Some(count - i), now);
            cell.setFrameOrigin(NSPoint::new(MARGIN, MARGIN + i as f64 * sizes.row));
            let selected = i + 1 == count;
            cell.setBackgroundStyle(if selected { NSBackgroundStyle::Emphasized } else { NSBackgroundStyle::Normal });
            v.sample.addSubview(&cell);
        }
        // Made-up clips to look at, not to read.
        // SAFETY: an empty list.
        unsafe { v.sample.setAccessibilityChildren(Some(&NSArray::new())) };
        v.sample_height.setConstant(count as f64 * sizes.row + 2.0 * MARGIN);
    }

    fn build(&self) {
        let mtm = self.mtm();
        // Adding the pages already selects one.
        let page = app().settings_page().get();
        // SAFETY: the designated initializer, through the one of NSViewController.
        let tabs: Retained<Tabs> = unsafe { msg_send![Tabs::alloc(mtm), init] };
        tabs.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
        let pages = [
            (tr().general, "gearshape", self.general()),
            (tr().appearance, "paintpalette", self.appearance()),
            (tr().history, "clock.arrow.circlepath", self.history()),
            (tr().privacy, "hand.raised", self.privacy()),
            (tr().about, "info.circle", self.about()),
        ];
        // The names take the same room on all the pages, the one of the longest. An even
        // number, or in the middle of the page they would begin at half a point.
        let grids: Vec<_> = pages.iter().filter_map(|(_, _, page)| grid_in(page)).collect();
        let names = grids
            .iter()
            .flat_map(|g| (0..g.numberOfRows()).filter_map(|row| g.cellAtColumnIndex_rowIndex(0, row).contentView()));
        let widest = names.map(|n| n.intrinsicContentSize().width).fold(0.0, f64::max);
        for g in &grids {
            g.columnAtIndex(0).setWidth(2.0 * (widest / 2.0).ceil());
        }
        for (name, icon, page) in pages {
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
        tabs.setSelectedTabViewItemIndex(page);
        w.setContentViewController(Some(&tabs));
        // The controller has the title of the page on show.
        // SAFETY: both objects have a title, and it is a string.
        unsafe { w.bind_toObject_withKeyPath_options(NSTitleBinding, &tabs, ns_string!("title"), None) };
        w.setDelegate(Some(ProtocolObject::from_ref(self)));
        w.center();
        app().settings_page().set(page);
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
        v.taken.setStringValue(&NSString::from_str(tr().shortcut_taken));
        style_note(&v.taken);
        v.taken.setHidden(true);
        let shortcut = self.column(&[&recorder, &v.taken]);
        let places = self.popup(
            Field::Position,
            &[tr().at_pointer.into(), tr().under_icon.into(), tr().in_the_middle.into()],
            0,
        );
        let reset = self.button(tr().reset_panel, sel!(resetPanel:));
        let position = self.column(&[&places, &self.note(tr().move_note), &reset]);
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
        style_note(&v.hint);
        let pasting = self.column(&[&paste, &v.paste_status, &v.hint]);

        let flash = self.checkbox(Field::Flash, tr().blink, s.flash_icon);
        let sound = self.checkbox(Field::Sound, tr().play_sound, s.sound);
        let names: Vec<String> = sounds::ALL.iter().map(|s| s.name().to_string()).collect();
        let which = self.popup(Field::SoundName, &names, sounds::position(&s.sound_name));
        which.setAccessibilityLabel(Some(&NSString::from_str(tr().play_sound)));
        let sounding = NSStackView::new(mtm);
        sounding.setAlignment(NSLayoutAttribute::FirstBaseline);
        sounding.addArrangedSubview(&sound);
        sounding.addArrangedSubview(&which);
        let _ = v.sounds.set(which);
        let notify = self.checkbox(Field::Notify, tr().notify, s.notify);
        let allow = self.button(tr().allow, sel!(allowNotifications:));
        allow.setControlSize(NSControlSize::Small);
        allow.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        let refused = self.column(&[&self.note(tr().may_not_notify), &allow]);
        let notifying = self.column(&[&notify, &refused]);
        let _ = v.notify.set(notify);
        let _ = v.not_notified.set(refused);
        let login = self.checkbox(Field::Login, tr().open_at_login, login::is_on());
        let file = NSStackView::new(mtm);
        file.addArrangedSubview(&self.button(tr().export, sel!(exportSettings:)));
        file.addArrangedSubview(&self.button(tr().import, sel!(importSettings:)));
        let page = self.page(&[
            &[(tr().shortcut, &shortcut), (tr().open, &position)],
            &[(tr().on_selection, &pasting), (tr().on_copy, &flash), ("", &sounding), ("", &notifying)],
            &[(tr().startup, &login), (tr().language, &language), (tr().settings_file, &file)],
        ]);
        same_width(&[&recorder, &places, &language]);
        let _ = v.places.set(places);
        page
    }

    fn appearance(&self) -> Retained<NSView> {
        let (t, v, look) = (tr(), self.ivars(), app().look());
        let theme = self.popup(Field::Theme, &[t.as_mac, t.light, t.dark].map(String::from), look.theme as usize);
        let c = &t.tints;
        let names = [t.as_mac, c.blue, c.purple, c.pink, c.red, c.orange, c.yellow, c.green, c.graphite];
        let color = self.popup(Field::Tint, &names.map(String::from), look.tint as usize);
        for (i, tint) in Tint::ALL.into_iter().enumerate() {
            if let Some(item) = color.itemAtIndex(i as NSInteger) {
                item.setImage(Some(&views::dot(tint)));
            }
        }
        let numbers = |field, all: &[u32], unit: &str, current: u32| {
            let names: Vec<String> = all.iter().map(|n| format!("{n}{unit}")).collect();
            self.popup(field, &names, all.iter().position(|n| *n == current).unwrap_or(0))
        };
        let lines = numbers(Field::Lines, &Look::LINES, "", look.lines);
        let size = numbers(Field::TextSize, &Look::TEXT_SIZES, "%", look.text_size);
        let form = self.form(&[&[(t.theme, &theme), (t.color, &color)], &[(t.lines, &lines), (t.text_size, &size)]]);

        v.sample.setMaterial(NSVisualEffectMaterial::Popover);
        v.sample.setState(NSVisualEffectState::Active);
        v.sample.setMaskImage(Some(&views::corner_mask(RADIUS)));
        v.sample.widthAnchor().constraintEqualToConstant(WIDTH).setActive(true);
        v.sample_height.setActive(true);
        same_width(&[&theme, &color, &lines, &size]);
        self.wrap(&[&form, &v.sample])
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
        let read = self.checkbox(Field::ReadImages, tr().read_images, s.read_images);
        let read = self.column(&[&read, &self.note(tr().read_images_note)]);
        for (b, name) in [(&images, tr().images), (&files, tr().files)] {
            b.setAccessibilityLabel(Some(&NSString::from_str(&named(tr().also_save, name))));
        }
        let clear = self.button(tr().clear_history, sel!(clear:));
        let note = self.note(tr().limits_note);
        let text = days(Field::TextDays, s.text_days);
        let (pictures, others) = (days(Field::ImageDays, s.image_days), days(Field::FileDays, s.file_days));
        let import = self.button(tr().import, sel!(importFromMaccy:));
        import.setAccessibilityLabel(Some(&NSString::from_str(tr().import_from_maccy)));
        let maccy: [Row; 1] = [("Maccy", &import)];
        let groups: [&[Row]; 4] = [
            &[(tr().also_save, &images), ("", &files), (tr().text_in_images, &read)],
            &[
                (tr().keep_text, &text),
                (tr().keep_images, &pictures),
                (tr().keep_files, &others),
                (tr().use_at_most, &space),
                ("", &note),
            ],
            &[(tr().in_use, &self.ivars().usage), ("", &clear)],
            &maccy,
        ];
        let page = self.page(&groups[..if maccy::is_there() { 4 } else { 3 }]);
        let _ = self.ivars().maccy.set(import.clone());
        same_width(&[&text, &pictures, &others, &space]);
        page
    }

    fn privacy(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let t = &self.ivars().ignored;
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("app"));
        column.setWidth(260.0);
        t.addTableColumn(&column);
        t.setHeaderView(None);
        t.setRowHeight(24.0);
        t.setAccessibilityLabel(Some(&NSString::from_str(tr().ignored_apps)));
        // SAFETY: this object outlives its window.
        unsafe {
            t.setDataSource(Some(ProtocolObject::from_ref(self)));
            t.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(t));
        scroll.setHasVerticalScroller(true);
        scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        scroll.widthAnchor().constraintEqualToConstant(NOTE_WIDTH).setActive(true);
        scroll.heightAnchor().constraintEqualToConstant(150.0).setActive(true);

        let buttons = NSStackView::new(mtm);
        buttons.addArrangedSubview(&self.button(tr().add, sel!(addApp:)));
        let remove = self.button(tr().remove, sel!(removeApp:));
        buttons.addArrangedSubview(&remove);
        let _ = self.ivars().remove.set(remove);
        let note = self.note(tr().confidential_note);
        let hide = self.checkbox(Field::Secrets, tr().hide_secrets, app().settings().hide_secrets);
        let hide = self.column(&[&hide, &self.note(tr().hide_secrets_note)]);
        self.page(&[&[(tr().ignored_apps, &scroll), ("", &buttons), ("", &note)], &[("", &hide)]])
    }

    fn about(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let stack = NSStackView::new(mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        let image = objc2_app_kit::NSApplication::sharedApplication(mtm).applicationIconImage().unwrap_or_default();
        let icon = NSImageView::imageViewWithImage(&image, mtm);
        views::decorative(&icon);
        icon.widthAnchor().constraintEqualToConstant(96.0).setActive(true);
        icon.heightAnchor().constraintEqualToConstant(96.0).setActive(true);
        let name = views::label(mtm, "Copylatch", 20.0, &NSColor::labelColor());
        name.setFont(Some(&NSFont::boldSystemFontOfSize(20.0)));
        let version = format!("{} {}", tr().version, env!("CARGO_PKG_VERSION"));
        let version = views::label(mtm, &version, 12.0, &NSColor::secondaryLabelColor());
        let link = self.button(tr().code, sel!(openRepository:));
        let check = self.button(tr().look_for_updates, sel!(checkUpdates:));
        let daily = tr().daily_check;
        let daily = self.checkbox(Field::Updates, daily, app().settings().check_updates);
        let uninstall = self.button(tr().uninstall, sel!(uninstall:));
        for v in [&**icon as &NSView, &name, &version, &check, &daily, &link, &uninstall] {
            stack.addArrangedSubview(v);
        }
        for v in [&*version as &NSView, &daily, &link] {
            stack.setCustomSpacing_afterView(16.0, v);
        }
        self.wrap(&[&stack])
    }

    // MARK: Controls

    fn page(&self, groups: &[&[Row]]) -> Retained<NSView> {
        self.wrap(&[&self.form(groups)])
    }

    /// Two columns: names on the left, controls on the right. More room divides the
    /// groups. The first column gets its width when all the pages are there.
    fn form(&self, groups: &[&[Row]]) -> Retained<NSGridView> {
        let mtm = self.mtm();
        let rows = groups.concat();
        let cells: Vec<Retained<NSArray<NSView>>> = rows
            .iter()
            .map(|(name, control)| {
                // Alone, a menu would only say what is chosen.
                if let Some(menu) = popup_in(control).filter(|_| !name.is_empty()) {
                    menu.setAccessibilityLabel(Some(&NSString::from_str(name)));
                }
                let name = if name.is_empty() { String::new() } else { format!("{name}{}", tr().colon) };
                let l = NSTextField::labelWithString(&NSString::from_str(&name), mtm);
                if name.is_empty() {
                    views::decorative(&l);
                }
                NSArray::from_slice(&[&*l as &NSView, control])
            })
            .collect();
        let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&cells), mtm);
        grid.setRowSpacing(8.0);
        grid.setColumnSpacing(10.0);
        grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
        grid.columnAtIndex(0).setXPlacement(NSGridCellPlacement::Trailing);
        grid.columnAtIndex(1).setWidth(CONTROLS_WIDTH);
        let mut first = 0;
        for group in &groups[..groups.len() - 1] {
            first += group.len();
            grid.rowAtIndex(first as NSInteger).setTopPadding(GROUP_GAP);
        }
        // A list has no useful baseline, so its name goes by hand on the line of its first row.
        for (i, (_, control)) in rows.iter().enumerate() {
            if control.downcast_ref::<NSScrollView>().is_some() {
                grid.rowAtIndex(i as NSInteger).setRowAlignment(NSGridRowAlignment::None);
                let cell = grid.cellAtColumnIndex_rowIndex(0, i as NSInteger);
                if let Some(name) = cell.contentView() {
                    let line = name.topAnchor().constraintEqualToAnchor_constant(&control.topAnchor(), 4.0);
                    cell.setYPlacement(NSGridCellPlacement::None);
                    cell.setCustomPlacementConstraints(&NSArray::from_retained_slice(&[line]));
                }
            }
        }
        grid
    }

    /// Centers the contents, one under the other, on a page of fixed width.
    fn wrap(&self, contents: &[&NSView]) -> Retained<NSView> {
        let page = NSView::new(self.mtm());
        let mut constraints = vec![page.widthAnchor().constraintEqualToConstant(PAGE_WIDTH)];
        let mut above = page.topAnchor();
        for c in contents {
            page.addSubview(c);
            c.setTranslatesAutoresizingMaskIntoConstraints(false);
            constraints.push(c.centerXAnchor().constraintEqualToAnchor(&page.centerXAnchor()));
            constraints.push(c.topAnchor().constraintEqualToAnchor_constant(&above, PAGE_MARGIN));
            above = c.bottomAnchor();
        }
        constraints.push(page.bottomAnchor().constraintEqualToAnchor_constant(&above, PAGE_MARGIN));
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

    fn note(&self, s: &str) -> Retained<NSTextField> {
        let note = NSTextField::wrappingLabelWithString(&NSString::from_str(s), self.mtm());
        style_note(&note);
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
                let Some(sound) = sounds::ALL.get(index) else { return };
                s.sound_name = sound.id.into();
            }
            Field::Notify => s.notify = on,
            Field::Login => return self.set_login(on, control),
            Field::Theme => s.look.theme = Theme::ALL[index.min(Theme::ALL.len() - 1)],
            Field::Tint => s.look.tint = Tint::ALL[index.min(Tint::ALL.len() - 1)],
            Field::Lines => s.look.lines = Look::LINES[index.min(Look::LINES.len() - 1)],
            Field::TextSize => s.look.text_size = Look::TEXT_SIZES[index.min(Look::TEXT_SIZES.len() - 1)],
            Field::TextDays => s.text_days = DAYS[index.min(DAYS.len() - 1)],
            Field::ImageDays => s.image_days = DAYS[index.min(DAYS.len() - 1)],
            Field::FileDays => s.file_days = DAYS[index.min(DAYS.len() - 1)],
            Field::Space => s.max_mb = SPACE[index.min(SPACE.len() - 1)],
            Field::Images => s.save_images = on,
            Field::Files => s.save_files = on,
            Field::ReadImages => s.read_images = on,
            Field::Secrets => s.hide_secrets = on,
            Field::Updates => s.check_updates = on,
        }
        let heard = matches!(field, Field::Sound | Field::SoundName) && s.sound;
        app().apply(s);
        if heard {
            app().play_sound();
        }
        if matches!(field, Field::Notify) {
            app().ask_to_notify();
        }
        self.refresh();
    }

    fn set_login(&self, on: bool, control: &NSButton) {
        if let Err(why) = login::set(on) {
            control.setState(if on { NSControlStateValueOff } else { NSControlStateValueOn });
            let alert = NSAlert::new(self.mtm());
            alert.setMessageText(&NSString::from_str(tr().change_refused));
            alert.setInformativeText(&NSString::from_str(&why));
            alert.runModal();
            login::show_if_blocked();
        }
    }

    // MARK: Ignored apps

    fn ignored_row(&self, row: usize) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let id = self.ivars().apps.borrow().get(row)?.clone();
        let workspace = NSWorkspace::sharedWorkspace();
        let path = workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(&id)).and_then(|u| u.path());
        // It turns its texts white when the row is selected.
        let cell = NSTableCellView::initWithFrame(NSTableCellView::alloc(mtm), rect(0.0, 0.0, 260.0, 24.0));
        cell.setToolTip(Some(&NSString::from_str(&id)));
        let (name, icon, color) = match path {
            Some(path) => {
                let p = path.to_string();
                let name = p.rsplit('/').next().unwrap_or(&p).trim_end_matches(".app").to_string();
                (name, views::shrink(&workspace.iconForFile(&path), 16.0), NSColor::labelColor())
            }
            // Not installed. One that was removed has only its identifier left.
            None => {
                let name = KNOWN_APPS.iter().find(|(known, _)| *known == id).map_or(id, |(_, name)| name.to_string());
                (name, views::symbol("app.dashed", ""), NSColor::secondaryLabelColor())
            }
        };
        if let Some(icon) = icon {
            let image = NSImageView::imageViewWithImage(&icon, mtm);
            image.setContentTintColor(Some(&color));
            views::decorative(&image);
            image.setFrame(rect(4.0, 4.0, 16.0, 16.0));
            cell.addSubview(&image);
        }
        let l = views::label(mtm, &name, 12.0, &color);
        l.setFrame(rect(26.0, 4.0, 230.0, 16.0));
        cell.addSubview(&l);
        Some(Retained::into_super(cell))
    }

    fn choose_apps(&self) {
        let open = NSOpenPanel::openPanel(self.mtm());
        open.setDirectoryURL(Some(&NSURL::fileURLWithPath(ns_string!("/Applications"))));
        open.setAllowsMultipleSelection(true);
        // The newer way takes one more framework, for the same result.
        #[allow(deprecated)]
        open.setAllowedFileTypes(Some(&NSArray::from_slice(&[ns_string!("app")])));
        if open.runModal() == NSModalResponseOK {
            self.add_apps(&open.URLs());
        }
    }

    pub fn add_apps(&self, chosen: &NSArray<NSURL>) {
        let mut s = app().settings();
        for id in chosen.iter().filter_map(|u| NSBundle::bundleWithURL(&u)?.bundleIdentifier()) {
            let id = id.to_string();
            if !s.ignored_apps.contains(&id) {
                s.ignored_apps.push(id);
            }
        }
        app().apply(s);
        self.refresh();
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

    /// As a click on its box, which macOS then answers.
    #[cfg(feature = "self-test")]
    pub fn click_notify(&self) {
        if let Some(notify) = self.ivars().notify.get() {
            // SAFETY: a click with no sender is allowed.
            unsafe { notify.performClick(None) };
        }
    }

    /// Whether the box is on, and what macOS has to say about it.
    #[cfg(feature = "self-test")]
    pub fn notifying(&self) -> (bool, bool) {
        let v = self.ivars();
        let on = v.notify.get().is_some_and(|b| b.state() == NSControlStateValueOn);
        (on, v.not_notified.get().is_some_and(|n| !n.isHidden()))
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
            menu.selectItemAtIndex(index as NSInteger);
            self.change(menu);
        }
    }

    /// What the menu says.
    #[cfg(feature = "self-test")]
    pub fn chosen_sound(&self) -> Option<String> {
        self.ivars().sounds.get()?.titleOfSelectedItem().map(|t| t.to_string())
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
        self.fit(0);
    }

    /// Chooses from the menus of the page with the look.
    #[cfg(feature = "self-test")]
    pub fn choose_look(&self, theme: usize, tint: usize, lines: usize, text_size: usize) {
        for (field, index) in
            [(Field::Theme, theme), (Field::Tint, tint), (Field::Lines, lines), (Field::TextSize, text_size)]
        {
            self.change(&self.popup(field, &vec![String::new(); index + 1], index));
        }
    }

    #[cfg(feature = "self-test")]
    pub fn sample(&self) -> Retained<NSView> {
        Retained::into_super(self.ivars().sample.clone())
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
