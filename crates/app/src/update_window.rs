//! The window that offers a new version, in the middle of the screen.

use crate::app::app;
use crate::strings::{italian, tr};
use crate::update::{self, Release};
use crate::views::{self, rect};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSBorderType, NSButton, NSColor, NSControlSize, NSFloatingWindowLevel, NSFont,
    NSImageView, NSLayoutAttribute, NSLayoutConstraint, NSProgressIndicator, NSProgressIndicatorStyle, NSStackView,
    NSStackViewGravity, NSTextField, NSTextView, NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowButton,
    NSWindowCollectionBehavior, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSNotification, NSObject, NSObjectProtocol, NSSize, NSString, ns_string};

const COLUMN_WIDTH: f64 = 400.0;
const NOTES_HEIGHT: f64 = 130.0;

pub struct Ivars {
    window: Retained<NSWindow>,
    buttons: Retained<NSStackView>,
    progress: Retained<NSStackView>,
    spinner: Retained<NSProgressIndicator>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and UpdateWindow has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ClipStackUpdateWindow"]
    #[ivars = Ivars]
    pub struct UpdateWindow;

    unsafe impl NSObjectProtocol for UpdateWindow {}

    unsafe impl NSWindowDelegate for UpdateWindow {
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
        if take_keyboard {
            if app().live() {
                crate::app::come_forward(self.mtm());
            }
            w.makeKeyAndOrderFront(None);
        } else {
            w.orderFrontRegardless();
        }
    }

    pub fn close(&self) {
        self.ivars().window.close();
    }

    /// While the update is on its way there is nothing to choose.
    pub fn set_busy(&self, busy: bool) {
        let v = self.ivars();
        v.buttons.setHidden(busy);
        v.progress.setHidden(!busy);
        if let Some(b) = v.window.standardWindowButton(NSWindowButton::CloseButton) {
            b.setEnabled(!busy);
        }
        // SAFETY: plain start and stop of the animation.
        unsafe { if busy { v.spinner.startAnimation(None) } else { v.spinner.stopAnimation(None) } }
    }

    fn build(&self, release: &Release, can_install: bool) {
        let mtm = self.mtm();
        let v = self.ivars();

        let image = NSApplication::sharedApplication(mtm).applicationIconImage().unwrap_or_default();
        let icon = NSImageView::imageViewWithImage(&image, mtm);
        icon.widthAnchor().constraintEqualToConstant(64.0).setActive(true);
        icon.heightAnchor().constraintEqualToConstant(64.0).setActive(true);

        let title = tr("A new version of ClipStack is available", "È disponibile una nuova versione di ClipStack");
        let title = views::label(mtm, title, 14.0, &NSColor::labelColor());
        title.setFont(Some(&NSFont::boldSystemFontOfSize(14.0)));
        let (new, now) = (release.version, update::current());
        let detail = if italian() {
            format!("La versione {new} è pronta da installare. Ora hai la {now}.")
        } else {
            format!("Version {new} is ready to install. You have {now}.")
        };
        let detail = NSTextField::wrappingLabelWithString(&NSString::from_str(&detail), mtm);

        let notes = NSTextView::scrollableTextView(mtm);
        notes.setBorderType(NSBorderType::BezelBorder);
        notes.widthAnchor().constraintEqualToConstant(COLUMN_WIDTH).setActive(true);
        notes.heightAnchor().constraintEqualToConstant(NOTES_HEIGHT).setActive(true);
        if let Some(t) = notes.documentView().and_then(|d| d.downcast::<NSTextView>().ok()) {
            t.setString(&NSString::from_str(&release.notes));
            t.setFont(Some(&NSFont::systemFontOfSize(12.0)));
            t.setTextColor(Some(&NSColor::labelColor()));
            t.setEditable(false);
            t.setTextContainerInset(NSSize::new(4.0, 6.0));
        }

        let install = if can_install {
            tr("Install Update", "Installa")
        } else {
            tr("Open Download Page", "Apri la pagina di download")
        };
        let install = self.button(install, sel!(install:));
        install.setKeyEquivalent(ns_string!("\r"));
        let later = self.button(tr("Remind Me Later", "Più tardi"), sel!(later:));
        let skip = self.button(tr("Skip This Version", "Salta questa versione"), sel!(skip:));
        v.buttons.addView_inGravity(&skip, NSStackViewGravity::Leading);
        v.buttons.addView_inGravity(&later, NSStackViewGravity::Trailing);
        v.buttons.addView_inGravity(&install, NSStackViewGravity::Trailing);
        v.buttons.widthAnchor().constraintEqualToConstant(COLUMN_WIDTH).setActive(true);

        v.spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        v.spinner.setControlSize(NSControlSize::Small);
        let busy = tr(
            "Downloading and installing. ClipStack will restart by itself.",
            "Scarico e installo. ClipStack si riavvierà da sola.",
        );
        v.progress.addArrangedSubview(&v.spinner);
        v.progress.addArrangedSubview(&views::label(mtm, busy, 12.0, &NSColor::secondaryLabelColor()));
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
        w.setTitle(&NSString::from_str(tr("Software Update", "Aggiornamento")));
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
