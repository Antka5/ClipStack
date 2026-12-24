//! Films the animation in the README: the real panel, on a made-up desktop.
//!
//! The pictures are taken from the screen, the only way to get the real glass
//! of the panel. The terminal needs the Screen Recording permission. Nothing of
//! the user's desktop is in the frame, because the stage covers it.

use crate::app::app;
use crate::panel::{Panel, picture};
use crate::selftest::{copy, painting, press, spin};
use crate::views::{self, rect};
use clipstack_core::{Arrangement, PanelPosition, Settings, uti};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSApplication, NSBackingStoreType, NSBitmapImageFileType, NSBox, NSBoxType, NSColor,
    NSEventModifierFlags, NSFont, NSImageScaling, NSImageView, NSPasteboard, NSPopUpMenuWindowLevel, NSScreen,
    NSStandardKeyBindingResponding, NSTextAlignment, NSTextField, NSTextView, NSTitlePosition, NSView, NSWindow,
    NSWindowButton, NSWindowOrderingMode, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString, ns_string};
use std::path::Path;
use std::process::Command;

const STAGE: NSSize = NSSize::new(960.0, 620.0);
const BAR: f64 = 28.0;
/// Leaves room for the preview, 424 points wide with the picture of the demo.
const PANEL: NSPoint = NSPoint::new(86.0, 556.0);

fn rgb(hex: u32, alpha: f64) -> Retained<NSColor> {
    let part = |shift: u32| f64::from(hex >> shift & 0xFF) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), alpha)
}

fn plate(mtm: MainThreadMarker, frame: NSRect, radius: f64, fill: &NSColor, border: &NSColor) -> Retained<NSBox> {
    let b = NSBox::initWithFrame(NSBox::alloc(mtm), frame);
    b.setBoxType(NSBoxType::Custom);
    b.setTitlePosition(NSTitlePosition::NoTitle);
    b.setContentViewMargins(NSSize::new(0.0, 0.0));
    b.setCornerRadius(radius);
    b.setFillColor(fill);
    b.setBorderColor(border);
    b.setBorderWidth(1.0);
    b
}

/// One line of text, centered on `y`. Returns where it ends.
fn write(mtm: MainThreadMarker, on: &NSView, s: &str, x: f64, y: f64, size: f64, weight: f64) -> f64 {
    let l = NSTextField::labelWithString(&NSString::from_str(s), mtm);
    l.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    l.setTextColor(Some(&NSColor::whiteColor()));
    l.sizeToFit();
    let s = l.frame().size;
    l.setFrame(rect(x, (y - s.height / 2.0).round(), s.width, s.height));
    on.addSubview(&l);
    x + s.width
}

/// The text view inside the search field.
fn editor(p: &Panel) -> Retained<NSTextView> {
    // SAFETY: no object is passed, so the editor in use is returned.
    let editor = unsafe { p.windows().0.fieldEditor_forObject(true, None) };
    editor.and_then(|e| e.downcast().ok()).expect("editor")
}

struct Set<'a> {
    mtm: MainThreadMarker,
    dir: &'a Path,
    stage: Retained<NSWindow>,
    note: Retained<NSWindow>,
    note_frame: NSRect,
    keys: Retained<NSBox>,
    /// The stage as `screencapture` wants it, from the top left of the first screen.
    area: String,
    count: u32,
    list: String,
}

impl Set<'_> {
    /// Shows the keys being pressed and what they do.
    fn press(&self, keys: &[&str], what: &str) {
        const HEIGHT: f64 = 52.0;
        const KEY: f64 = 32.0;
        let mtm = self.mtm;
        let inside = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, STAGE.width, HEIGHT));
        let mut x = 10.0;
        for k in keys {
            let key =
                plate(mtm, rect(x, (HEIGHT - KEY) / 2.0, KEY, KEY), 7.0, &rgb(0xFFFFFF, 0.16), &rgb(0xFFFFFF, 0.22));
            let label = NSTextField::labelWithString(&NSString::from_str(k), mtm);
            label.setFont(Some(&NSFont::systemFontOfSize_weight(17.0, 0.23)));
            label.setTextColor(Some(&NSColor::whiteColor()));
            label.setAlignment(NSTextAlignment::Center);
            label.setFrame(rect(0.0, 4.0, KEY, 22.0));
            key.addSubview(&label);
            inside.addSubview(&key);
            x += KEY + 6.0;
        }
        x = write(mtm, &inside, what, x + 6.0, HEIGHT / 2.0, 17.0, 0.23) + 18.0;
        self.keys.setFrame(rect(((STAGE.width - x) / 2.0).round(), 22.0, x, HEIGHT));
        self.keys.setContentView(Some(&inside));
        self.keys.setHidden(false);
    }

    fn shoot(&mut self, seconds: f64) {
        // Someone may be using the Mac: put everything back just before.
        self.note.setFrame_display(self.note_frame, true);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            let ready = (0..40).any(|_| {
                main.makeKeyWindow();
                spin(self.mtm, 0.03);
                main.isKeyWindow()
            });
            assert!(ready, "the panel has the keyboard");
        }
        spin(self.mtm, 0.08);
        let name = format!("{:03}.png", self.count);
        self.count += 1;
        let done = Command::new("/usr/sbin/screencapture")
            .args(["-x", "-R", &self.area])
            .arg(self.dir.join(&name))
            .status()
            .is_ok_and(|s| s.success());
        assert!(done, "the screen can be recorded");
        self.list.push_str(&format!("file '{name}'\nduration {seconds}\n"));
    }

    /// Opens the panel, a little more visible at every picture.
    fn open(&mut self, seconds: f64) {
        // The last one was moved here too, and would offer to go back.
        app().apply(Settings { panel: Arrangement::default(), ..app().settings() });
        app().open_panel(false);
        app().with_panel(|p| {
            let origin = self.stage.frame().origin;
            // Or it would take this for the hand of the user right away.
            p.windows().0.setDelegate(None);
            p.windows().0.setFrameTopLeftPoint(NSPoint::new(origin.x + PANEL.x, origin.y + PANEL.y));
            // Drawn by the system, which ignores the accent colour chosen here.
            editor(p).setInsertionPointColor(Some(&NSColor::controlAccentColor()));
        });
        spin(self.mtm, 0.4);
        self.fade(&[0.3, 0.65, 0.9]);
        self.alpha(1.0);
        self.shoot(seconds);
    }

    fn choose(&mut self) {
        self.fade(&[0.6, 0.25]);
        press(self.mtm, 36, "\r", NSEventModifierFlags::empty());
        assert!(app().with_panel(|_| ()).is_none(), "the panel closes");
        self.shoot(0.35);
    }

    fn fade(&mut self, steps: &[f64]) {
        for a in steps {
            self.alpha(*a);
            self.shoot(0.04);
        }
    }

    fn alpha(&self, alpha: f64) {
        if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
            main.setAlphaValue(alpha);
            if let Some(p) = preview {
                p.setAlphaValue(alpha);
            }
        }
    }
}

fn window(mtm: MainThreadMarker, frame: NSRect, style: NSWindowStyleMask, below: isize) -> Retained<NSWindow> {
    // SAFETY: standard initializer. `Retained` is the only owner.
    unsafe {
        let w = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        w.setReleasedWhenClosed(false);
        w.setIgnoresMouseEvents(true);
        // Under the panel and over everything else.
        w.setLevel(NSPopUpMenuWindowLevel - below);
        w
    }
}

fn menu_bar(mtm: MainThreadMarker, on: &NSView) {
    let none = NSColor::clearColor();
    let bar =
        plate(mtm, rect(-1.0, STAGE.height - BAR, STAGE.width + 2.0, BAR + 1.0), 0.0, &rgb(0x000000, 0.28), &none);
    on.addSubview(&bar);
    let y = STAGE.height - BAR / 2.0;
    let mut x = write(mtm, on, "\u{F8FF}", 18.0, y, 16.0, 0.0) + 18.0;
    x = write(mtm, on, "Notes", x, y, 13.0, 0.4) + 18.0;
    for menu in ["File", "Edit", "Format", "View", "Window", "Help"] {
        x = write(mtm, on, menu, x, y, 13.0, 0.0) + 18.0;
    }
    write(mtm, on, "Thu 24 Dec  9:41", STAGE.width - 122.0, y, 13.0, 0.0);
    let icons = [
        views::symbol("battery.100percent", "").map(|i| (i, 24.0)),
        views::symbol("wifi", "").map(|i| (i, 18.0)),
        Some((views::menu_icon(false), 18.0)),
    ];
    let mut x = STAGE.width - 136.0;
    for (image, width) in icons.into_iter().flatten() {
        x -= width;
        let v = NSImageView::imageViewWithImage(&image, mtm);
        v.setContentTintColor(Some(&NSColor::whiteColor()));
        v.setFrame(rect(x, y - 9.0, width, 18.0));
        on.addSubview(&v);
        x -= 14.0;
    }
}

/// Copies and pastes in a note, one picture per step.
pub fn record(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    std::fs::create_dir_all(dir).expect("folder");
    NSApplication::sharedApplication(mtm)
        .setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameDarkAqua")).as_deref());
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    for (from, text) in [
        ("Notes", "Milk, bread, two lemons"),
        ("Mail", "Lunch on Thursday at 12:30, usual place?"),
        ("Safari", "https://example.com/articles/clipboard"),
        ("Terminal", "git commit -m \"First release\""),
        ("Notes", "Visits are up 18% on last week."),
    ] {
        copy(mtm, board, from, &[&[(uti::TEXT, text.as_bytes())]]);
    }
    let png = painting(400, 225, 4, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), (uti::CHROMIUM_SOURCE, b"https://example.com/dashboard")]]);

    // The sharpest screen, so the pictures look good on any other.
    let screens = NSScreen::screens(mtm);
    let screen = screens.iter().max_by(|a, b| a.backingScaleFactor().total_cmp(&b.backingScaleFactor()));
    let on = screen.expect("a screen").visibleFrame();
    let x = (on.origin.x + (on.size.width - STAGE.width) / 2.0).round();
    let y = (on.origin.y + (on.size.height - STAGE.height) / 2.0).round();

    let stage = window(mtm, rect(x, y, STAGE.width, STAGE.height), NSWindowStyleMask::Borderless, 2);
    let view = stage.contentView().expect("view");
    let wallpaper = picture(include_bytes!("../../../assets/demo-wallpaper.svg")).expect("wallpaper");
    let back = NSImageView::imageViewWithImage(&wallpaper, mtm);
    back.setImageScaling(NSImageScaling::ScaleAxesIndependently);
    back.setFrame(rect(0.0, 0.0, STAGE.width, STAGE.height));
    view.addSubview(&back);
    menu_bar(mtm, &view);
    let keys = plate(mtm, rect(0.0, 0.0, 10.0, 10.0), 14.0, &rgb(0x0B0C1C, 0.82), &rgb(0xFFFFFF, 0.14));
    keys.setHidden(true);
    view.addSubview(&keys);

    let inside = rect(x + 44.0, y + 98.0, 452.0, 440.0);
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    let note = window(mtm, inside, style, 1);
    // Not `note.frame()`: new windows with a title start on the first screen.
    let note_frame = note.frameRectForContentRect(inside);
    note.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    let page = NSTextView::initWithFrame(NSTextView::alloc(mtm), rect(0.0, 0.0, 452.0, 440.0));
    page.setImportsGraphics(true);
    page.setFont(Some(&NSFont::systemFontOfSize(16.0)));
    page.setTextColor(Some(&NSColor::labelColor()));
    page.setTextContainerInset(NSSize::new(20.0, 16.0));
    page.setString(ns_string!("Hi Anna, here is how this week went.\n\n"));
    note.setContentView(Some(&page));
    stage.orderFront(None);
    // SAFETY: both windows live until the end. A child always stays in front.
    unsafe { stage.addChildWindow_ordered(&note, NSWindowOrderingMode::Above) };

    // Our app is never active, so the system draws the title and these buttons in gray.
    let buttons = [
        (NSWindowButton::CloseButton, 0xFF5F57),
        (NSWindowButton::MiniaturizeButton, 0xFEBC2E),
        (NSWindowButton::ZoomButton, 0x28C840),
    ];
    for (kind, color) in buttons {
        let button = note.standardWindowButton(kind).expect("button");
        // SAFETY: the window keeps the view alive.
        let bar = unsafe { button.superview() }.expect("title bar");
        let (f, c) = (button.frame(), rgb(color, 1.0));
        let (x, y) = (f.origin.x + f.size.width / 2.0, f.origin.y + f.size.height / 2.0);
        button.setHidden(true);
        bar.addSubview(&plate(mtm, rect(x - 6.0, y - 6.0, 12.0, 12.0), 6.0, &c, &c));
        if kind == NSWindowButton::ZoomButton {
            write(mtm, &bar, "Weekly update", x + 20.0, y, 13.0, 0.4);
        }
    }

    let first = screens.firstObject().expect("a screen").frame().size.height;
    let area = format!("{x},{},{},{}", first - y - STAGE.height, STAGE.width, STAGE.height);
    let mut set = Set { mtm, dir, stage, note, note_frame, keys, area, count: 0, list: String::new() };
    let paste = || assert!(page.readSelectionFromPasteboard(board), "the note takes the clip");

    spin(mtm, 0.5);
    set.shoot(0.9);
    set.press(&["⇧", "⌘", "C"], "Open ClipStack");
    set.open(0.9);
    set.press(&["↓"], "Choose a clip");
    press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
    app().with_panel(Panel::update_preview);
    set.shoot(1.2);
    set.press(&["↩"], "Copy");
    set.shoot(0.7);
    set.choose();
    paste();
    set.press(&["⌘", "V"], "Paste");
    set.shoot(1.3);

    // SAFETY: standard text actions, which ignore the sender.
    unsafe {
        page.moveToEndOfDocument(None);
        page.insertNewline(None);
        page.insertNewline(None);
    }
    set.press(&["⇧", "⌘", "C"], "Open ClipStack");
    set.open(0.7);
    set.press(&[], "Type to search");
    for (typed, seconds) in [("v", 0.14), ("vi", 0.14), ("vis", 0.14), ("visi", 0.14), ("visit", 1.0)] {
        app().with_panel(|p| {
            p.type_text(typed);
            // The caret goes after the text, as when typing.
            editor(p).setSelectedRange(NSRange::new(typed.len(), 0));
        });
        set.shoot(seconds);
    }
    set.press(&["↩"], "Copy");
    set.shoot(0.7);
    set.choose();
    paste();
    set.press(&["⌘", "V"], "Paste");
    set.shoot(2.4);
    // ffmpeg ignores the duration of the last entry.
    set.list.push_str(&format!("file '{:03}.png'\n", set.count - 1));
    std::fs::write(dir.join("frames.txt"), &set.list).expect("list");
}
