//! A small window to change a text before pasting it, or for good, and to write a new one.
//! It takes the place of the panel, and like the panel it leaves the app in use where it is.

use crate::app::app;
use crate::panel::fit;
use crate::strings::tr;
use crate::system;
use crate::views::{self, Sizes, rect};
use crate::voice;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSAccessibility;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSButton, NSColor, NSControlTextEditingDelegate, NSEvent,
    NSEventModifierFlags, NSEventType, NSFloatingWindowLevel, NSFont, NSPanel, NSScrollView, NSStackView,
    NSStackViewGravity, NSTextDelegate, NSTextField, NSTextFieldDelegate, NSTextView, NSTextViewDelegate, NSView,
    NSWindow, NSWindowCollectionBehavior, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{
    NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString, ns_string,
};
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
/// The field for the name of a new text, and what is between it and its label.
const NAME: f64 = 26.0;
const GAP: f64 = 10.0;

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
    /// The clip it comes from. Nothing for a new text.
    clip: Option<i64>,
    text: OnceCell<Retained<NSTextView>>,
    /// Only for a new text: the others get their name in the panel.
    name: OnceCell<Retained<NSTextField>>,
    /// To tell whether anything changed.
    before: Retained<NSString>,
    /// What can be done, or else the question before throwing the changes away.
    choices: Retained<NSStackView>,
    question: Retained<NSStackView>,
    scroll: OnceCell<Retained<NSScrollView>>,
    /// Over the buttons: what would be lost, or why the text is still here.
    note: Retained<NSTextField>,
    /// Without a text there is nothing to save or to use.
    needs_text: OnceCell<Vec<Retained<NSButton>>>,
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

        /// Back from System Settings: the permission to paste may have changed.
        #[unsafe(method(windowDidBecomeKey:))]
        fn became_key(&self, _: &NSNotification) {
            app().look_at_permission();
            self.name_buttons();
        }

        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _: &NSNotification) {
            self.ivars().window.setDelegate(None);
            if let Some(name) = self.ivars().name.get() {
                // SAFETY: nobody has to hear about a field that goes away.
                unsafe { name.setDelegate(None) };
            }
            self.ivars().closed.set(true);
            app().editor_closed();
        }
    }

    unsafe impl NSTextDelegate for Editor {
        #[unsafe(method(textDidChange:))]
        fn text_changed(&self, _: &NSNotification) { self.changed() }
    }
    unsafe impl NSTextViewDelegate for Editor {}

    unsafe impl NSControlTextEditingDelegate for Editor {
        #[unsafe(method(controlTextDidChange:))]
        fn name_changed(&self, _: &NSNotification) { self.changed() }
    }
    unsafe impl NSTextFieldDelegate for Editor {}

    impl Editor {
        #[unsafe(method(useText:))]
        fn use_action(&self, _: Option<&AnyObject>) { self.use_text(); }

        #[unsafe(method(saveText:))]
        fn save_action(&self, _: Option<&AnyObject>) { self.save(); }

        #[unsafe(method(cancelText:))]
        fn cancel_action(&self, _: Option<&AnyObject>) { self.cancel() }

        #[unsafe(method(keepEditing:))]
        fn keep_action(&self, _: Option<&AnyObject>) { self.ask(false) }

        #[unsafe(method(discardText:))]
        fn discard_action(&self, _: Option<&AnyObject>) { self.ivars().window.close() }
    }
);

impl Editor {
    /// Opens where the panel is, given its frame, inside `area`. `formatted` texts
    /// stay so only as long as nobody changes them. Without a `clip` the text is new, and
    /// can get a name.
    pub fn new(
        mtm: MainThreadMarker,
        clip: Option<i64>,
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
            name: OnceCell::new(),
            before: NSString::from_str(text),
            choices: NSStackView::new(mtm),
            question: NSStackView::new(mtm),
            scroll: OnceCell::new(),
            note: views::label(mtm, "", 11.0, &NSColor::secondaryLabelColor()),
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
        let name = if app().pastes() { tr().paste } else { tr().copy };
        let choose = self.button(name, "⌘↩", sel!(useText:));
        let cancel = self.button(tr().cancel, "⎋", sel!(cancelText:));
        let discard = self.button(tr().discard, "⌘⌫", sel!(discardText:));
        let keep = self.button(tr().keep_editing, "↩", sel!(keepEditing:));
        discard.setHasDestructiveAction(true);
        let pin = self.button(tr().save_and_pin, "⌘↩", sel!(saveText:));
        // Only for their looks: Return goes to the text, and `key` sees it first.
        for b in [&choose, &pin, &keep] {
            b.setKeyEquivalent(ns_string!("\r"));
        }
        let ways = if self.is_new() { vec![pin] } else { vec![save, choose] };
        let question = views::label(mtm, tr().discard_question, 13.0, &NSColor::labelColor());
        for (bar, first, others) in
            [(&v.choices, &*cancel as &NSView, &ways), (&v.question, &question, &vec![discard, keep])]
        {
            bar.addView_inGravity(first, NSStackViewGravity::Leading);
            for b in others {
                bar.addView_inGravity(b, NSStackViewGravity::Trailing);
            }
        }
        let _ = v.needs_text.set(ways);

        let least = [&v.choices, &v.question].map(|b| b.fittingSize().width).into_iter().fold(0.0, f64::max);
        let least = (least + 2.0 * PAD).ceil();
        let width = panel.size.width.max(WIDTH).max(least);
        let below = if formatted { BAR + NOTE } else { BAR };
        let needed = views::text_height(mtm, text, &font, width - 2.0 * PAD) + 2.0 * PAD;
        let height = needed.clamp(HEIGHTS[0], HEIGHTS[1]);
        let w = &v.window;
        let title = if self.is_new() { tr().new_text_title } else { tr().edit_text };
        // Over the text, whose own margin is the space between the two.
        let line = self.is_new().then(|| self.name_line(&font, width));
        let above = line.as_ref().map_or(0.0, |l| l.frame().size.height);
        w.setContentSize(NSSize::new(width, height + below + above));
        w.setContentMinSize(NSSize::new(least, HEIGHTS[0] / 2.0 + below + above));
        let page = NSView::new(mtm);
        w.setContentView(Some(&page));
        if let Some(line) = line {
            line.setFrameOrigin(NSPoint::new(0.0, below + height));
            line.setAutoresizingMask(Follow::ViewWidthSizable | Follow::ViewMinYMargin);
            page.addSubview(&line);
        }

        let scroll = NSTextView::scrollableTextView(mtm);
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
        // Labels keep a margin of two points for themselves.
        v.note.setFrame(rect(PAD - 2.0, BAR - 2.0, width - 2.0 * PAD + 4.0, 16.0));
        v.note.setAutoresizingMask(Follow::ViewWidthSizable);
        if formatted {
            v.note.setStringValue(&NSString::from_str(tr().edit_note));
        }
        v.note.setHidden(!formatted);
        page.addSubview(&v.note);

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
            let name = if self.is_new() { tr().text } else { tr().edit_text };
            t.setAccessibilityLabel(Some(&NSString::from_str(name)));
            t.setInsertionPointColor(Some(&views::color(app().look().tint)));
            // At the end of a text that is all on show, to go on from there.
            let caret = if needed > height { 0 } else { v.before.length() };
            t.setSelectedRange(NSRange::new(caret, 0));
            t.setDelegate(Some(ProtocolObject::from_ref(self)));
            let _ = v.text.set(t);
        }

        let _ = v.scroll.set(scroll);
        self.update_buttons();

        w.setTitle(&NSString::from_str(title));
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

    /// The field for the name, after its label, with the space above it.
    fn name_line(&self, font: &NSFont, width: f64) -> Retained<NSView> {
        let mtm = self.mtm();
        let label = views::label(mtm, tr().name, font.pointSize(), &NSColor::secondaryLabelColor());
        // The field says it, for VoiceOver.
        views::decorative(&label);
        let text = label.fittingSize();
        let height = NAME.max(text.height + 6.0).ceil();
        let line = NSView::new(mtm);
        line.setFrame(rect(0.0, 0.0, width, height + PAD));
        // Labels and fields keep a margin of two points for themselves.
        let (x, bottom) = (PAD - 2.0, ((height - text.height) / 2.0).floor());
        label.setFrame(rect(x, bottom, text.width.ceil(), text.height));
        let after = (x + text.width).ceil() - 2.0 + GAP;
        let (around, name) = views::boxed_field(mtm, rect(after, 0.0, width - after - PAD, height), font, bottom);
        name.setPlaceholderString(Some(&NSString::from_str(tr().optional)));
        name.setAccessibilityLabel(Some(&NSString::from_str(tr().name)));
        // SAFETY: this object takes itself away when the window closes.
        unsafe { name.setDelegate(Some(ProtocolObject::from_ref(self))) };
        line.addSubview(&label);
        line.addSubview(&around);
        let _ = self.ivars().name.set(name);
        line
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
        // Whoever comes back goes on from where they were.
        let first = !v.window.isVisible();
        crate::app::present(&v.window, true);
        match v.name.get() {
            Some(name) if first => self.write_in_name(name),
            Some(_) => {}
            None => self.write_in_text(),
        }
    }

    fn write_in_text(&self) {
        let v = self.ivars();
        v.window.makeFirstResponder(v.text.get().map(|t| t.as_super().as_super().as_super()));
    }

    fn write_in_name(&self, name: &NSTextField) {
        self.ivars().window.makeFirstResponder(Some(name));
        if let Some(e) = views::writer(name) {
            e.setInsertionPointColor(Some(&views::color(app().look().tint)));
        }
    }

    pub fn clip(&self) -> Option<i64> {
        self.ivars().clip
    }

    /// Whether it is for a text that is not in the history yet.
    pub fn is_new(&self) -> bool {
        self.clip().is_none()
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

    pub fn is_changed(&self) -> bool {
        !self.now().isEqualToString(&self.ivars().before) || !self.name().is_empty()
    }

    /// The one written for a new text. Empty when there is none.
    fn name(&self) -> String {
        self.ivars().name.get().map(|n| n.stringValue().to_string()).unwrap_or_default()
    }

    /// Somebody wrote something.
    fn changed(&self) {
        self.ask(false);
        // Also when it is another text that is asking.
        app().kept_editing();
        self.update_buttons();
        // A dot in the red button.
        self.ivars().window.setDocumentEdited(self.is_changed());
    }

    /// The text to use in place of the clip. Nothing when the clip itself will do,
    /// which has its formatting too, unless it was deleted in the meantime or never was.
    fn other_text(&self) -> Option<String> {
        let there = || self.clip().is_some_and(|id| matches!(app().store().clip(id), Ok(Some(_))));
        (self.is_changed() || !there()).then(|| self.now().to_string())
    }

    fn is_blank(&self) -> bool {
        // Blanks alone are not a clip. A long text is not read any further than its first letter.
        let now = self.now();
        let blank = |i| char::from_u32(now.characterAtIndex(i).into()).is_some_and(char::is_whitespace);
        (0..now.length()).all(blank)
    }

    fn update_buttons(&self) {
        let some = !self.is_blank();
        self.ivars().needs_text.get().into_iter().flatten().for_each(|b| b.setEnabled(some));
    }

    /// The button does what choosing a clip in the panel would.
    fn name_buttons(&self) {
        if let Some([_, choose]) = self.ivars().needs_text.get().map(Vec::as_slice) {
            choose.setTitle(&NSString::from_str(if app().pastes() { tr().paste } else { tr().copy }));
        }
    }

    /// The window closes only once the text is somewhere else. Returns whether it is.
    fn use_text(&self) -> bool {
        // It would take the place of another text that is about to be pasted.
        if self.is_blank() || app().is_pasting() {
            return false;
        }
        // Nothing is pasted before the next turn of the loop: by then the window is gone
        // and the app in use has the keyboard back.
        let used = match (self.other_text(), self.clip()) {
            (None, Some(id)) => app().use_clip(id, false, true),
            (text, id) => app().use_text(id, &text.unwrap_or_default()),
        };
        self.leave_if(used, tr().copy_refused)
    }

    /// The same. A new text is pinned too.
    fn save(&self) -> bool {
        if self.is_blank() {
            return false;
        }
        if self.is_new() {
            return self.leave_if(app().add_text(&self.name(), &self.now().to_string()), tr().text_not_saved);
        }
        let saved = self.other_text().is_none_or(|text| app().rewrite(self.clip(), &text));
        self.leave_if(saved, tr().text_not_saved)
    }

    /// Closes the window, or says why it is still here.
    fn leave_if(&self, done: bool, why: &str) -> bool {
        if done {
            self.ivars().window.close();
            return true;
        }
        app().beep();
        self.ask(false);
        let v = self.ivars();
        if let Some(scroll) = v.scroll.get().filter(|_| v.note.isHidden()) {
            let f = scroll.frame();
            scroll.setFrame(rect(f.origin.x, f.origin.y + NOTE, f.size.width, f.size.height - NOTE));
            v.note.setHidden(false);
        }
        v.note.setTextColor(Some(&NSColor::labelColor()));
        v.note.setStringValue(&NSString::from_str(why));
        voice::say(|| why.into());
        false
    }

    fn cancel(&self) {
        if self.may_close() {
            self.ivars().window.close();
        }
    }

    /// Changes are thrown away only by those who say so: closing once more is not an
    /// answer to the question.
    fn may_close(&self) -> bool {
        let changed = self.is_changed();
        if changed {
            self.ask(true);
        }
        !changed
    }

    fn is_asking(&self) -> bool {
        !self.ivars().question.isHidden()
    }

    /// Shows the question, or takes it away: then the text stays, and so does Copylatch
    /// if it was about to quit.
    pub fn ask(&self, asking: bool) {
        let before = self.is_asking();
        self.ivars().choices.setHidden(asking);
        self.ivars().question.setHidden(!asking);
        if before && !asking {
            app().kept_editing();
        }
    }

    // MARK: Keyboard

    /// Handles a key before the text sees it. True when consumed.
    fn key(&self, event: &NSEvent) -> bool {
        let Some(text) = self.ivars().text.get() else { return false };
        // The name, or else the text.
        let naming = self.ivars().name.get().and_then(|n| views::writer(n));
        let in_name = naming.is_some();
        let text = naming.as_ref().unwrap_or(text);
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
            // Kept down, a key neither answers the question nor asks it again.
            53 if event.isARepeat() => {}
            36 | 76 if event.isARepeat() && self.is_asking() => {}
            51 if event.isARepeat() && command && self.is_asking() => {}
            53 if self.is_asking() => self.ask(false),
            53 => self.cancel(),
            36 | 76 if command => _ = if self.is_new() { self.save() } else { self.use_text() },
            36 | 76 if self.is_asking() => self.ask(false),
            // From the name to the text. Tab is a character there, so only with Shift it goes back.
            36 | 48 | 76 if in_name => self.write_in_text(),
            48 if shift && self.is_new() => _ = self.ivars().name.get().map(|n| self.write_in_name(n)),
            // The keys that delete a clip in the panel. In the text they delete a line.
            51 if command && self.is_asking() => self.ivars().window.close(),
            code if command => {
                let typed = event.charactersIgnoringModifiers().map(|s| s.to_string().to_lowercase());
                match system::shortcut_key(code, typed.unwrap_or_default(), shift).as_str() {
                    "s" => _ = self.save(),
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
    pub fn name_field(&self) -> Option<Retained<NSTextField>> {
        self.ivars().name.get().cloned()
    }

    #[cfg(feature = "self-test")]
    pub fn asks(&self) -> bool {
        self.is_asking()
    }
}
