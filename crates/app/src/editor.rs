//! A small window to change a text before pasting it, or for good. It takes the
//! place of the panel, and like the panel it leaves the app in use where it is.

#![allow(unused, dead_code, clippy::all)]

use crate::app::app;
use crate::panel::fit;
use crate::strings::tr;
use crate::system;
use crate::views::{self, Sizes, rect};
use copylatch_core::Tint;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSButton, NSColor, NSEvent, NSEventModifierFlags, NSEventType,
    NSFloatingWindowLevel, NSFont, NSPanel, NSStackView, NSStackViewGravity, NSTextDelegate, NSTextView,
    NSTextViewDelegate, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSObject, NSObjectProtocol, NSRange, NSRect, NSSize, NSString, ns_string};
use std::cell::{Cell, OnceCell};

/// The longest text that opens here. What is longer is for a real editor.
pub const MAX_BYTES: u64 = 1_000_000;

const PAD: f64 = 12.0;
/// The line of the buttons, and the note that may be over it.
const BAR: f64 = 46.0;
const NOTE: f64 = 22.0;
/// The room for the text. It has the height it needs, between these two.
const WIDTH: f64 = 440.0;
const HEIGHTS: [f64; 2] = [110.0, 380.0];

define_class!(
    // SAFETY: NSPanel may be subclassed and EditorPanel has no Drop.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchEditorPanel"]
    struct EditorPanel;

    unsafe impl NSObjectProtocol for EditorPanel {}

    impl EditorPanel {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            if event.r#type() == NSEventType::KeyDown && app().with_editor(self, |e| e.key(event)) == Some(true) {
                return;
            }
            // SAFETY: same signature as the overridden method.
            unsafe { msg_send![super(self), sendEvent: event] }
        }
    }
);

pub struct Ivars {
    window: Retained<EditorPanel>,
    clip: i64,
    text: OnceCell<Retained<NSTextView>>,
    /// To tell whether anything changed.
    before: Retained<NSString>,
    /// What can be done, or else the question before throwing the changes away.
    choices: Retained<NSStackView>,
    question: Retained<NSStackView>,
    /// Without a text there is nothing to save or to use.
    needs_text: OnceCell<[Retained<NSButton>; 2]>,
    closed: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Editor has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchEditor"]
    #[ivars = Ivars]
    pub struct Editor;

    unsafe impl NSObjectProtocol for Editor {}

    unsafe impl NSWindowDelegate for Editor {
        #[unsafe(method(windowShouldClose:))]
        fn should_close(&self, _: &NSWindow) -> bool { self.may_close() }

        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _: &NSNotification) {
            self.ivars().window.setDelegate(None);
            self.ivars().closed.set(true);
            app().editor_closed();
        }
    }

    unsafe impl NSTextDelegate for Editor {
        #[unsafe(method(textDidChange:))]
        fn text_changed(&self, _: &NSNotification) {
            self.ask(false);
            self.update_buttons();
            // A dot in the red button.
            self.ivars().window.setDocumentEdited(self.is_changed());
        }
    }
    unsafe impl NSTextViewDelegate for Editor {}

    impl Editor {
        #[unsafe(method(useText:))]
        fn use_action(&self, _: Option<&AnyObject>) { self.use_text() }

        #[unsafe(method(saveText:))]
        fn save_action(&self, _: Option<&AnyObject>) { self.save() }

        #[unsafe(method(cancelText:))]
        fn cancel_action(&self, _: Option<&AnyObject>) { self.cancel() }

        #[unsafe(method(keepEditing:))]
        fn keep_action(&self, _: Option<&AnyObject>) { self.ask(false) }

        #[unsafe(method(discardText:))]
        fn discard_action(&self, _: Option<&AnyObject>) { self.ivars().window.close() }
    }
);

fn probe_text(mtm: MainThreadMarker, width: f64, height: f64) -> Retained<objc2_app_kit::NSScrollView> {
    use objc2_app_kit::NSScrollView;
    let variant = std::env::var("PROBE_TEXT").unwrap_or_default();
    if !variant.contains("old") {
        return NSTextView::scrollableTextView(mtm);
    }
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    let text = NSTextView::initWithFrame(NSTextView::alloc(mtm), rect(0.0, 0.0, width, height));
    // Asking for the layout manager is enough to go back to the old engine.
    // SAFETY: a plain getter.
    let _ = unsafe { text.layoutManager() };
    text.setMinSize(NSSize::new(0.0, height));
    text.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    text.setVerticallyResizable(true);
    text.setHorizontallyResizable(false);
    text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    scroll.setDocumentView(Some(&text));
    scroll
}

impl Editor {
    /// Opens where the panel is, given its frame, inside `area`. `formatted` texts
    /// stay so only as long as nobody changes them.
    pub fn new(
        mtm: MainThreadMarker,
        clip: i64,
        text: &str,
        formatted: bool,
        panel: NSRect,
        area: NSRect,
    ) -> Retained<Editor> {
        // SAFETY: NSWindow's designated initializer.
        let window: Retained<EditorPanel> = unsafe {
            msg_send![
                EditorPanel::alloc(mtm),
                initWithContentRect: rect(0.0, 0.0, WIDTH, HEIGHTS[0]),
                styleMask: NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Resizable
                    | NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        // SAFETY: the window is owned by a Retained, which releases it.
        unsafe { window.setReleasedWhenClosed(false) };
        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            clip,
            text: OnceCell::new(),
            before: NSString::from_str(text),
            choices: NSStackView::new(mtm),
            question: NSStackView::new(mtm),
            needs_text: OnceCell::new(),
            closed: Cell::new(false),
        });
        // SAFETY: NSObject's designated initializer.
        let this: Retained<Editor> = unsafe { msg_send![super(this), init] };
        this.build(text, formatted, panel, area);
        this
    }

    fn build(&self, text: &str, formatted: bool, panel: NSRect, area: NSRect) {
        use NSAutoresizingMaskOptions as Follow;
        let mtm = self.mtm();
        let v = self.ivars();
        let font = NSFont::systemFontOfSize(13.0 * Sizes::chosen().scale);

        let save = self.button(tr().save_text, "⌘S", sel!(saveText:));
        let name = if app().settings().paste_directly { tr().paste } else { tr().copy };
        let choose = self.button(name, "⌘↩", sel!(useText:));
        let cancel = self.button(tr().cancel, "⎋", sel!(cancelText:));
        let discard = self.button(tr().discard, "↩", sel!(discardText:));
        let keep = self.button(tr().keep_editing, "⎋", sel!(keepEditing:));
        // Only for their looks: Return goes to the text, and `key` sees it first.
        for b in [&choose, &discard] {
            b.setKeyEquivalent(ns_string!("\r"));
        }
        let question = views::label(mtm, tr().discard_question, 13.0, &NSColor::labelColor());
        for (bar, first, others) in
            [(&v.choices, &*cancel as &NSView, [&save, &choose]), (&v.question, &question, [&keep, &discard])]
        {
            bar.addView_inGravity(first, NSStackViewGravity::Leading);
            for b in others {
                bar.addView_inGravity(b, NSStackViewGravity::Trailing);
            }
        }
        let _ = v.needs_text.set([save, choose]);

        let least = [&v.choices, &v.question].map(|b| b.fittingSize().width).into_iter().fold(0.0, f64::max);
        let least = (least + 2.0 * PAD).ceil();
        let width = panel.size.width.max(WIDTH).max(least);
        let below = if formatted { BAR + NOTE } else { BAR };
        let needed = views::text_height(mtm, text, &font, width - 2.0 * PAD) + 2.0 * PAD;
        let height = needed.clamp(HEIGHTS[0], HEIGHTS[1]);
        let w = &v.window;
        w.setContentSize(NSSize::new(width, height + below));
        w.setContentMinSize(NSSize::new(least, HEIGHTS[0] / 2.0 + below));
        let page = NSView::new(mtm);
        w.setContentView(Some(&page));

        let scroll = probe_text(mtm, width, height);
        scroll.setFrame(rect(0.0, below, width, height));
        scroll.setAutoresizingMask(Follow::ViewWidthSizable | Follow::ViewHeightSizable);
        scroll.setAutohidesScrollers(true);
        page.addSubview(&scroll);
        for bar in [&v.choices, &v.question] {
            bar.setFrame(rect(PAD, 0.0, width - 2.0 * PAD, BAR));
            bar.setAutoresizingMask(Follow::ViewWidthSizable);
            page.addSubview(bar);
        }
        v.question.setHidden(true);
        if formatted {
            let note = views::label(mtm, tr().edit_note, 11.0, &NSColor::secondaryLabelColor());
            // Labels keep a margin of two points for themselves.
            note.setFrame(rect(PAD - 2.0, BAR - 2.0, width - 2.0 * PAD + 4.0, 16.0));
            note.setAutoresizingMask(Follow::ViewWidthSizable);
            page.addSubview(&note);
        }

        if let Some(t) = scroll.documentView().and_then(|d| d.downcast::<NSTextView>().ok()) {
            t.setRichText(false);
            t.setAllowsUndo(true);
            // A clip may be code, or someone else's words: nothing changes by itself.
            t.setAutomaticQuoteSubstitutionEnabled(false);
            t.setAutomaticDashSubstitutionEnabled(false);
            t.setAutomaticTextReplacementEnabled(false);
            t.setAutomaticSpellingCorrectionEnabled(false);
            t.setSmartInsertDeleteEnabled(false);
            t.setTextContainerInset(NSSize::new(PAD - 5.0, PAD));
            t.setFont(Some(&font));
            t.setTextColor(Some(&NSColor::labelColor()));
            t.setString(&v.before);
            let tint = app().look().tint;
            if tint != Tint::Mac {
                t.setInsertionPointColor(Some(&views::color(tint)));
            }
            // At the end of a text that is all on show, to go on from there.
            let caret = if needed > height { 0 } else { v.before.length() };
            t.setSelectedRange(NSRange::new(caret, 0));
            t.setDelegate(Some(ProtocolObject::from_ref(self)));
            let _ = v.text.set(t);
        }

        w.setTitle(&NSString::from_str(tr().edit_text));
        // Above the window the user is working in, also when that is full screen.
        w.setLevel(NSFloatingWindowLevel);
        w.setHidesOnDeactivate(false);
        w.setCollectionBehavior(
            NSWindowCollectionBehavior::MoveToActiveSpace | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        w.setDelegate(Some(ProtocolObject::from_ref(self)));
        let size = w.frame().size;
        let corner = rect(panel.origin.x, panel.max().y - size.height, size.width, size.height);
        w.setFrame_display(fit(corner, area), false);
    }

    /// `keys` do the same as the button.
    fn button(&self, title: &str, keys: &str, action: Sel) -> Retained<NSButton> {
        // SAFETY: callers pass an action this class implements.
        let b = unsafe {
            NSButton::buttonWithTitle_target_action(&NSString::from_str(title), Some(self), Some(action), self.mtm())
        };
        b.setToolTip(Some(&NSString::from_str(keys)));
        b.setRefusesFirstResponder(true);
        b
    }

    pub fn show(&self) {
        let v = self.ivars();
        crate::app::present(&v.window, true);
        v.window.makeFirstResponder(v.text.get().map(|t| t.as_super().as_super().as_super()));
    }

    pub fn clip(&self) -> i64 {
        self.ivars().clip
    }

    pub fn is(&self, window: &NSWindow) -> bool {
        let own: &NSWindow = &self.ivars().window;
        std::ptr::eq(own, window)
    }

    pub fn is_closed(&self) -> bool {
        self.ivars().closed.get()
    }

    // MARK: Changes

    /// What the text is now.
    fn now(&self) -> Retained<NSString> {
        self.ivars().text.get().map(|t| t.string()).unwrap_or_default()
    }

    fn is_changed(&self) -> bool {
        !self.now().isEqualToString(&self.ivars().before)
    }

    /// The text to use in place of the clip. Nothing when the clip itself will do,
    /// which has its formatting too, unless it was deleted in the meantime.
    fn other_text(&self) -> Option<String> {
        let there = || matches!(app().store().clip(self.clip()), Ok(Some(_)));
        (self.is_changed() || !there()).then(|| self.now().to_string())
    }

    fn is_blank(&self) -> bool {
        // Blanks alone are not a clip. Nobody writes that many of them.
        let now = self.now();
        now.length() < 1000 && now.to_string().trim().is_empty()
    }

    fn update_buttons(&self) {
        let some = !self.is_blank();
        self.ivars().needs_text.get().into_iter().flatten().for_each(|b| b.setEnabled(some));
    }

    fn use_text(&self) {
        if self.is_blank() {
            return;
        }
        let text = self.other_text();
        // First, so that the app in use has the keyboard back by the time of the paste.
        self.ivars().window.close();
        match text {
            Some(text) => app().use_text(self.clip(), &text),
            None => app().use_clip(self.clip(), false, true),
        }
    }

    fn save(&self) {
        if self.is_blank() {
            return;
        }
        if let Some(text) = self.other_text() {
            app().rewrite(self.clip(), &text);
        }
        self.ivars().window.close();
    }

    fn cancel(&self) {
        if self.may_close() {
            self.ivars().window.close();
        }
    }

    /// Changes are thrown away only by those who say so.
    fn may_close(&self) -> bool {
        let may = self.is_asking() || !self.is_changed();
        if !may {
            self.ask(true);
        }
        may
    }

    fn is_asking(&self) -> bool {
        !self.ivars().question.isHidden()
    }

    fn ask(&self, asking: bool) {
        self.ivars().choices.setHidden(asking);
        self.ivars().question.setHidden(!asking);
    }

    // MARK: Keyboard

    /// Handles a key before the text sees it. True when consumed.
    fn key(&self, event: &NSEvent) -> bool {
        let Some(text) = self.ivars().text.get() else { return false };
        // Never interfere with accents and Asian input methods while composing.
        // SAFETY: a method of every text view.
        let composing: bool = unsafe { msg_send![&**text, hasMarkedText] };
        if composing {
            return false;
        }
        let flags = event.modifierFlags();
        let (command, shift) =
            (flags.contains(NSEventModifierFlags::Command), flags.contains(NSEventModifierFlags::Shift));
        match event.keyCode() {
            53 if self.is_asking() => self.ask(false),
            53 => self.cancel(),
            36 | 76 if command => self.use_text(),
            36 | 76 if self.is_asking() => self.ivars().window.close(),
            code if command => {
                let typed = event.charactersIgnoringModifiers().map(|s| s.to_string().to_lowercase());
                match system::shortcut_key(code, typed.unwrap_or_default(), shift).as_str() {
                    "s" => self.save(),
                    "w" => self.cancel(),
                    key => return views::edit_key(text, key, shift),
                }
            }
            _ => return false,
        }
        true
    }

    #[cfg(feature = "self-test")]
    pub fn window(&self) -> Retained<NSWindow> {
        use objc2::Message;
        let window: &NSWindow = &self.ivars().window;
        window.retain()
    }

    #[cfg(feature = "self-test")]
    pub fn text(&self) -> Retained<NSTextView> {
        self.ivars().text.get().expect("a text").clone()
    }

    #[cfg(feature = "self-test")]
    pub fn asks(&self) -> bool {
        self.is_asking()
    }
}
