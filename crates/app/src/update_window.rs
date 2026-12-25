//! The window that offers a new version, in the middle of the screen.

use crate::app::app;
use crate::strings::tr;
use crate::update::{self, Release};
use crate::views::{self, rect};
use crate::voice;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSAccessibility;
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSBorderType, NSButton, NSColor, NSControlSize, NSFloatingWindowLevel, NSFont,
    NSImageView, NSLayoutAttribute, NSLayoutConstraint, NSNormalWindowLevel, NSProgressIndicator,
    NSProgressIndicatorStyle, NSStackView, NSStackViewGravity, NSTextField, NSTextView,
    NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowButton, NSWindowCollectionBehavior, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSNotification, NSObject, NSObjectProtocol, NSSize, NSString, ns_string};
use std::cell::OnceCell;

/// Grows when the buttons need more, as in some languages.
const COLUMN_WIDTH: f64 = 400.0;
const NOTES_HEIGHT: f64 = 130.0;

pub struct Ivars {
    window: Retained<NSWindow>,
    buttons: Retained<NSStackView>,
    progress: Retained<NSStackView>,
    spinner: Retained<NSProgressIndicator>,
    state: OnceCell<Retained<NSTextField>>,
    cancel: OnceCell<Retained<NSButton>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and UpdateWindow has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchUpdateWindow"]
    #[ivars = Ivars]
    pub struct UpdateWindow;

    unsafe impl NSObjectProtocol for UpdateWindow {}

    unsafe impl NSWindowDelegate for UpdateWindow {
        /// The close button cancels too.
        #[unsafe(method(windowShouldClose:))]
        fn should_close(&self, _: &NSWindow) -> bool { app().updates().cancel() }

        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _: &NSNotification) {
            self.ivars().window.setDelegate(None);
            app().update_window_closed();
        }
    }

    impl UpdateWindow {
        #[unsafe(method(skip:))]
        fn skip(&self, _: Option<&AnyObject>) { app().updates().skip() }

        #[unsafe(method(later:))]
        fn later(&self, _: Option<&AnyObject>) { app().updates().close() }

        #[unsafe(method(install:))]
        fn install(&self, _: Option<&AnyObject>) { app().updates().install() }

        #[unsafe(method(cancel:))]
        fn cancel(&self, _: Option<&AnyObject>) {
            if app().updates().cancel() {
                self.close();
            }
        }
    }
);

impl UpdateWindow {
    /// Without `can_install` the main button leads to the download page.
    pub fn new(mtm: MainThreadMarker, release: &Release, can_install: bool) -> Retained<UpdateWindow> {
        // SAFETY: the window is owned by a Retained, which releases it.
        let window = unsafe {
            let w = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0.0, 0.0, 100.0, 100.0),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            );
            w.setReleasedWhenClosed(false);
            w
        };
        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            buttons: NSStackView::new(mtm),
            progress: NSStackView::new(mtm),
            spinner: NSProgressIndicator::new(mtm),
            state: OnceCell::new(),
            cancel: OnceCell::new(),
        });
        // SAFETY: NSObject's designated initializer.
        let this: Retained<UpdateWindow> = unsafe { msg_send![super(this), init] };
        this.build(release, can_install);
        this
    }

    /// Takes the keyboard only when the user asked for it. Otherwise they may be
    /// typing, and Return would install the update.
    pub fn show(&self, take_keyboard: bool) {
        let w = &self.ivars().window;
        if take_keyboard && app().live() {
            crate::app::come_forward(self.mtm());
        }
        crate::app::present(w, take_keyboard);
    }

    pub fn close(&self) {
        self.ivars().window.close();
    }

    /// While the update is on its way there is nothing to choose, only to cancel, and no
    /// reason to stay above the window the user goes back to.
    pub fn set_busy(&self, busy: bool) {
        let v = self.ivars();
        v.buttons.setHidden(busy);
        v.progress.setHidden(!busy);
        self.can_leave(true);
        self.float(!busy);
        // SAFETY: plain start and stop of the animation.
        unsafe { if busy { v.spinner.startAnimation(None) } else { v.spinner.stopAnimation(None) } }
        if busy {
            // The button that had the keyboard is gone.
            voice::say(|| tr().installing.into());
        }
    }

    /// From here on the update cannot be cancelled.
    pub fn set_replacing(&self) {
        self.can_leave(false);
    }

    /// The new version is in place, and only a text somebody is writing is in the way. There
    /// is nothing to cancel any more.
    pub fn set_waiting(&self, waiting: bool) {
        let v = self.ivars();
        v.spinner.setHidden(waiting);
        if let (Some(state), Some(cancel)) = (v.state.get(), v.cancel.get()) {
            state.setStringValue(&NSString::from_str(if waiting { tr().restart_waits } else { tr().installing }));
            cancel.setHidden(waiting);
        }
    }

    fn can_leave(&self, can: bool) {
        let v = self.ivars();
        if let Some(b) = v.window.standardWindowButton(NSWindowButton::CloseButton) {
            b.setEnabled(can);
        }
        if let Some(b) = v.cancel.get() {
            b.setEnabled(can);
        }
    }

    fn float(&self, above: bool) {
        let w = &self.ivars().window;
        #[cfg(feature = "self-test")]
        if crate::selftest::hide(w) {
            return;
        }
        w.setLevel(if above { NSFloatingWindowLevel } else { NSNormalWindowLevel });
    }

    fn build(&self, release: &Release, can_install: bool) {
        let mtm = self.mtm();
        let v = self.ivars();

        let image = NSApplication::sharedApplication(mtm).applicationIconImage().unwrap_or_default();
        let icon = NSImageView::imageViewWithImage(&image, mtm);
        views::decorative(&icon);
        icon.widthAnchor().constraintEqualToConstant(64.0).setActive(true);
        icon.heightAnchor().constraintEqualToConstant(64.0).setActive(true);

        let title = tr().new_version;
        let title = views::label(mtm, title, 14.0, &NSColor::labelColor());
        title.setFont(Some(&NSFont::boldSystemFontOfSize(14.0)));
        let detail = (tr().version_ready)(release.version, update::current());
        let detail = NSTextField::wrappingLabelWithString(&NSString::from_str(&detail), mtm);

        let notes = NSTextView::scrollableTextView(mtm);
        notes.setBorderType(NSBorderType::BezelBorder);
        notes.heightAnchor().constraintEqualToConstant(NOTES_HEIGHT).setActive(true);
        if let Some(t) = notes.documentView().and_then(|d| d.downcast::<NSTextView>().ok()) {
            t.setString(&NSString::from_str(&release.notes));
            t.setFont(Some(&NSFont::systemFontOfSize(12.0)));
            t.setTextColor(Some(&NSColor::labelColor()));
            t.setEditable(false);
            let version = format!("{} {}", tr().version, release.version);
            t.setAccessibilityLabel(Some(&NSString::from_str(&version)));
            t.setTextContainerInset(NSSize::new(4.0, 6.0));
        }

        let install = if can_install { tr().install } else { tr().download_page };
        let install = self.button(install, sel!(install:));
        install.setKeyEquivalent(ns_string!("\r"));
        let later = self.button(tr().later, sel!(later:));
        let skip = self.button(tr().skip, sel!(skip:));
        v.buttons.addView_inGravity(&skip, NSStackViewGravity::Leading);
        v.buttons.addView_inGravity(&later, NSStackViewGravity::Trailing);
        v.buttons.addView_inGravity(&install, NSStackViewGravity::Trailing);

        v.spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        v.spinner.setControlSize(NSControlSize::Small);
        // The text next to it says the same.
        v.spinner.setAccessibilityElement(false);
        let state = views::label(mtm, tr().restart_waits, 12.0, &NSColor::secondaryLabelColor());
        let cancel = self.button(tr().cancel, sel!(cancel:));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        v.progress.addView_inGravity(&v.spinner, NSStackViewGravity::Leading);
        v.progress.addView_inGravity(&state, NSStackViewGravity::Leading);
        v.progress.addView_inGravity(&cancel, NSStackViewGravity::Trailing);
        let _ = (v.cancel.set(cancel), v.state.set(state));
        // Hidden, it would not count, and the window would grow on the way.
        let row = |waiting| {
            self.set_waiting(waiting);
            v.progress.fittingSize().width
        };
        let width = COLUMN_WIDTH.max(row(true)).max(row(false));
        v.progress.setHidden(true);
        // The same height as the buttons, so nothing moves when they swap.
        let height = v.buttons.fittingSize().height;
        v.progress.heightAnchor().constraintEqualToConstant(height).setActive(true);

        let column = NSStackView::new(mtm);
        column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        column.setAlignment(NSLayoutAttribute::Leading);
        column.setSpacing(8.0);
        for view in [&*title as &NSView, &detail, &notes, &v.buttons, &v.progress] {
            column.addArrangedSubview(view);
        }
        column.setCustomSpacing_afterView(14.0, &notes);
        column.widthAnchor().constraintGreaterThanOrEqualToConstant(width).setActive(true);
        for view in [&*notes as &NSView, &v.buttons, &v.progress] {
            view.widthAnchor().constraintEqualToAnchor(&column.widthAnchor()).setActive(true);
        }
        self.place(&icon, &column);
    }

    fn place(&self, icon: &NSView, column: &NSView) {
        let page = NSView::new(self.mtm());
        for view in [icon, column] {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            page.addSubview(view);
        }
        let constraints = [
            icon.leadingAnchor().constraintEqualToAnchor_constant(&page.leadingAnchor(), 20.0),
            icon.topAnchor().constraintEqualToAnchor_constant(&page.topAnchor(), 18.0),
            column.leadingAnchor().constraintEqualToAnchor_constant(&icon.trailingAnchor(), 16.0),
            column.topAnchor().constraintEqualToAnchor_constant(&page.topAnchor(), 20.0),
            page.trailingAnchor().constraintEqualToAnchor_constant(&column.trailingAnchor(), 20.0),
            page.bottomAnchor().constraintEqualToAnchor_constant(&column.bottomAnchor(), 20.0),
        ];
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&constraints));

        let w = &self.ivars().window;
        w.setTitle(&NSString::from_str(tr().software_update));
        w.setContentView(Some(&page));
        w.setContentSize(page.fittingSize());
        // Above the window the user is working in, also when that is full screen.
        w.setLevel(NSFloatingWindowLevel);
        w.setCollectionBehavior(
            NSWindowCollectionBehavior::MoveToActiveSpace | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        w.setDelegate(Some(ProtocolObject::from_ref(self)));
        w.center();
    }

    fn button(&self, title: &str, action: Sel) -> Retained<NSButton> {
        // SAFETY: callers pass an action this class implements.
        unsafe {
            NSButton::buttonWithTitle_target_action(&NSString::from_str(title), Some(self), Some(action), self.mtm())
        }
    }

    #[cfg(feature = "self-test")]
    pub fn window(&self) -> Retained<NSWindow> {
        self.ivars().window.clone()
    }

    /// The button that is there while the update is on its way.
    #[cfg(feature = "self-test")]
    pub fn cancel_button(&self) -> Retained<NSButton> {
        self.ivars().cancel.get().expect("built").clone()
    }

    /// Clicks "skip" (0), "later" (1) or "install" (2).
    #[cfg(feature = "self-test")]
    pub fn click(&self, index: usize) {
        let views = self.ivars().buttons.views();
        if let Ok(b) = views.objectAtIndex(index).downcast::<NSButton>() {
            // SAFETY: a click with no sender is allowed.
            unsafe { b.performClick(None) };
        }
    }
}
