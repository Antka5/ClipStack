//! Films the animation in the README: the real panel, on a made-up desktop. `listing`
//! takes the pictures for the directories of apps instead, with the real menu bar.
//!
//! The pictures are taken from the screen, the only way to get the real glass
//! of the panel. The terminal needs the Screen Recording permission. Nothing of
//! the user's desktop is in the frame, because the stage covers it.

use crate::app::app;
use crate::panel::{Panel, picture};
use crate::selftest::{copy, drawing, press, spin, wait};
use crate::views::{self, rect};
use copylatch_core::{Arrangement, PanelPosition, Query, Settings, uti};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSApplication, NSBackingStoreType, NSBezierPath, NSBitmapImageFileType, NSBitmapImageRep, NSBox,
    NSBoxType, NSColor, NSEventModifierFlags, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
    NSImageScaling, NSImageView, NSPasteboard, NSPasteboardTypeString, NSPopUpMenuWindowLevel, NSScreen,
    NSStringDrawing, NSTextAlignment, NSTextField, NSTextView, NSTitlePosition, NSView, NSWindow, NSWindowButton,
    NSWindowOrderingMode, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{
    NSData, NSDate, NSDateFormatter, NSDictionary, NSPoint, NSRange, NSRect, NSSize, NSString, ns_string,
};
use std::path::Path;
use std::process::Command;

const STAGE: NSSize = NSSize::new(960.0, 620.0);
const BAR: f64 = 28.0;
const PANEL: NSPoint = NSPoint::new(238.0, 556.0);
/// The note, and then the form.
const PAGE: NSSize = NSSize::new(452.0, 440.0);
/// What the form asks for, and what was copied for it.
const FORM: [(&str, &str, &str); 3] = [
    ("Name", "Contacts", "Anna Rossi"),
    ("Email", "Mail", "anna.rossi@example.com"),
    ("Booking code", "Notes", "K7Q-4RT-92"),
];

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

/// A made-up train ticket. The word to search is only here, in the picture.
fn ticket() -> Vec<u8> {
    // Twice as many pixels as points, or it would be blurred in the note.
    let png = drawing(760, 428, NSBitmapImageFileType::PNG, || {
        let fill = |x: f64, y: f64, w: f64, h: f64, color: u32| {
            rgb(color, 1.0).set();
            NSBezierPath::fillRect(rect(x, y, w, h));
        };
        let text = |s: &str, x: f64, y: f64, size: f64, weight: f64, color: u32| {
            let font: Retained<AnyObject> = NSFont::systemFontOfSize_weight(size, weight).into();
            let ink: Retained<AnyObject> = rgb(color, 1.0).into();
            // SAFETY: AppKit's own names, each with the type it wants.
            unsafe {
                let look =
                    NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&*font, &*ink]);
                NSString::from_str(s).drawAtPoint_withAttributes(NSPoint::new(x, y), Some(&look));
            }
        };
        fill(0.0, 0.0, 760.0, 428.0, 0xFFF8EC);
        fill(0.0, 328.0, 760.0, 100.0, 0xC2410C);
        text("Night train", 40.0, 352.0, 42.0, 0.4, 0xFFFFFF);
        text("Fri 8 Jan", 560.0, 354.0, 36.0, 0.23, 0xFFFFFF);
        text("Milan → Amsterdam", 40.0, 226.0, 56.0, 0.4, 0x1C1917);
        fill(40.0, 196.0, 680.0, 3.0, 0xE7D5BC);
        for (x, name, what) in [(40.0, "Departs", "19:20"), (300.0, "Platform", "7"), (540.0, "Seat", "31 A")] {
            text(name, x, 132.0, 32.0, 0.0, 0x78716C);
            text(what, x, 52.0, 56.0, 0.4, 0x1C1917);
        }
    });
    let rep = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &NSData::with_bytes(&png)).expect("a picture");
    rep.setSize(NSSize::new(380.0, 214.0));
    // SAFETY: an empty dictionary is always a valid set of properties.
    unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }
        .expect("encoded")
        .to_vec()
}

/// The text view inside the search field.
fn editor(p: &Panel) -> Retained<NSTextView> {
    // SAFETY: no object is passed, so the editor in use is returned.
    let editor = unsafe { p.windows().0.fieldEditor_forObject(true, None) };
    editor.and_then(|e| e.downcast().ok()).expect("editor")
}

/// Takes a picture of a part of the screen, with the keyboard in the panel if it is open.
fn photograph(mtm: MainThreadMarker, area: &str, path: &Path) {
    if let Some((main, _)) = app().with_panel(|p| p.windows()) {
        let ready = (0..40).any(|_| {
            main.makeKeyWindow();
            spin(mtm, 0.03);
            main.isKeyWindow()
        });
        assert!(ready, "the panel has the keyboard");
    }
    spin(mtm, 0.08);
    let done =
        Command::new("/usr/sbin/screencapture").args(["-x", "-R", area]).arg(path).status().is_ok_and(|s| s.success());
    assert!(done, "the screen can be recorded");
}

/// Copies the ticket, and waits until its text has been read.
fn copy_ticket(mtm: MainThreadMarker, board: &NSPasteboard) {
    // The app reads the ticket by itself, as it does with any picture.
    app().reader().hold(false);
    copy(mtm, board, "Mail", &[&[(uti::PNG, &ticket())]]);
    // The first time ever, macOS takes half a minute to get ready.
    let found = || app().store().rows(&Query::parse("platform"), None).is_ok_and(|r| r.len() == 1);
    assert!((0..40).any(|_| wait(mtm, &found)), "the ticket is found by its text");
}

struct Set<'a> {
    mtm: MainThreadMarker,
    dir: &'a Path,
    stage: Retained<NSWindow>,
    page: Retained<NSWindow>,
    page_frame: NSRect,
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
        self.page.setFrame_display(self.page_frame, true);
        let name = format!("{:03}.png", self.count);
        self.count += 1;
        photograph(self.mtm, &self.area, &self.dir.join(&name));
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

    fn choose(&mut self, flags: NSEventModifierFlags) {
        self.fade(&[0.6, 0.25]);
        press(self.mtm, 36, "\r", flags);
        assert!(app().with_panel(|_| ()).is_none(), "the panel closes");
        self.shoot(0.2);
    }

    /// Another window in place of the one before.
    fn show(&mut self, page: Retained<NSWindow>) {
        self.stage.removeChildWindow(&self.page);
        self.page.orderOut(None);
        // SAFETY: both windows live until the end. A child always stays in front.
        unsafe { self.stage.addChildWindow_ordered(&page, NSWindowOrderingMode::Above) };
        self.page = page;
        self.keys.setHidden(true);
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
    // The preview shows when a clip was copied, so the clock has to be right.
    let clock = NSDateFormatter::new();
    clock.setDateFormat(Some(ns_string!("EEE d MMM  H:mm")));
    let now = clock.stringFromDate(&NSDate::now()).to_string();
    write(mtm, on, &now, STAGE.width - 122.0, y, 13.0, 0.0);
    let icons = [
        views::symbol("battery.100percent", "").map(|i| (i, 24.0)),
        views::symbol("wifi", "").map(|i| (i, 18.0)),
        Some((views::menu_icon(views::MenuIcon::Rest), 18.0)),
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

/// A window with a title, as if its app were the one in use.
fn document(mtm: MainThreadMarker, inside: NSRect, title: &str) -> Retained<NSWindow> {
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    let w = window(mtm, inside, style, 1);
    w.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    // Our app is never active, so the system draws the title and these buttons in gray.
    let buttons = [
        (NSWindowButton::CloseButton, 0xFF5F57),
        (NSWindowButton::MiniaturizeButton, 0xFEBC2E),
        (NSWindowButton::ZoomButton, 0x28C840),
    ];
    for (kind, color) in buttons {
        let button = w.standardWindowButton(kind).expect("button");
        // SAFETY: the window keeps the view alive.
        let bar = unsafe { button.superview() }.expect("title bar");
        let (f, c) = (button.frame(), rgb(color, 1.0));
        let (x, y) = (f.origin.x + f.size.width / 2.0, f.origin.y + f.size.height / 2.0);
        button.setHidden(true);
        bar.addSubview(&plate(mtm, rect(x - 6.0, y - 6.0, 12.0, 12.0), 6.0, &c, &c));
        if kind == NSWindowButton::ZoomButton {
            write(mtm, &bar, title, x + 20.0, y, 13.0, 0.4);
        }
    }
    w
}

/// Fills the first fields of the form, and puts the keyboard in the one after.
fn form(mtm: MainThreadMarker, filled: &[String], at: usize) -> Retained<NSView> {
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, PAGE));
    write(mtm, &view, "Your booking", 32.0, PAGE.height - 44.0, 24.0, 0.4);
    for (i, (name, ..)) in FORM.iter().enumerate() {
        let y = PAGE.height - 108.0 - i as f64 * 84.0;
        write(mtm, &view, name, 32.0, y, 13.0, 0.0);
        let edge = if i == at { NSColor::controlAccentColor() } else { rgb(0xFFFFFF, 0.2) };
        let field = plate(mtm, rect(32.0, y - 50.0, PAGE.width - 64.0, 36.0), 7.0, &rgb(0xFFFFFF, 0.07), &edge);
        field.setBorderWidth(if i == at { 2.0 } else { 1.0 });
        view.addSubview(&field);
        write(mtm, &view, filled.get(i).map_or("", String::as_str), 44.0, y - 32.0, 16.0, 0.0);
    }
    view
}

/// Finds a ticket by a word in its picture and pastes it in a note, then fills in a form
/// with three clips. One picture per step.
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
    ] {
        copy(mtm, board, from, &[&[(uti::TEXT, text.as_bytes())]]);
    }
    copy_ticket(mtm, board);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Visits are up 18% on last week.")]]);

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

    let inside = NSRect::new(NSPoint::new(x + 44.0, y + 98.0), PAGE);
    let note = document(mtm, inside, "Trip to Amsterdam");
    // Not `note.frame()`: new windows with a title start on the first screen.
    let page_frame = note.frameRectForContentRect(inside);
    let page = NSTextView::initWithFrame(NSTextView::alloc(mtm), NSRect::new(NSPoint::ZERO, PAGE));
    page.setImportsGraphics(true);
    page.setFont(Some(&NSFont::systemFontOfSize(16.0)));
    page.setTextColor(Some(&NSColor::labelColor()));
    page.setTextContainerInset(NSSize::new(20.0, 16.0));
    page.setString(ns_string!("Hi Anna, this is our train:\n\n"));
    note.setContentView(Some(&page));
    stage.orderFront(None);
    // SAFETY: both windows live until the end. A child always stays in front.
    unsafe { stage.addChildWindow_ordered(&note, NSWindowOrderingMode::Above) };

    let first = screens.firstObject().expect("a screen").frame().size.height;
    let area = format!("{x},{},{},{}", first - y - STAGE.height, STAGE.width, STAGE.height);
    let mut set = Set { mtm, dir, stage, page: note, page_frame, keys, area, count: 0, list: String::new() };
    let none = NSEventModifierFlags::empty();

    spin(mtm, 0.5);
    set.press(&["⇧", "⌘", "C"], "Open Copylatch");
    set.shoot(0.5);
    set.open(0.4);
    set.press(&[], "Search for a word in the picture");
    let word = "platform";
    for n in 1..=word.len() {
        app().with_panel(|p| {
            p.type_text(&word[..n]);
            // The caret goes after the text, as when typing.
            editor(p).setSelectedRange(NSRange::new(n, 0));
            p.update_preview();
        });
        set.shoot(if n < word.len() { 0.09 } else { 1.2 });
    }
    set.press(&["↩"], "Copy");
    set.shoot(0.3);
    set.choose(none);
    assert!(page.readSelectionFromPasteboard(board), "the note takes the ticket");
    set.press(&["⌘", "V"], "Paste");
    set.shoot(1.1);

    // Meanwhile, three more things were copied.
    for (_, from, text) in FORM.iter().rev() {
        copy(mtm, board, from, &[&[(uti::TEXT, text.as_bytes())]]);
    }
    let sheet = document(mtm, inside, "Check in");
    sheet.setContentView(Some(&form(mtm, &[], 0)));
    set.show(sheet);
    set.shoot(0.5);
    set.press(&["⇧", "⌘", "C"], "Open Copylatch");
    set.open(0.3);
    set.press(&["⇧", "↓"], "Choose three clips");
    for flags in [none, NSEventModifierFlags::Shift, NSEventModifierFlags::Shift] {
        press(mtm, 125, "\u{F701}", flags);
        app().with_panel(Panel::update_preview);
        set.shoot(0.25);
    }
    set.press(&["⌥", "↩"], "Paste one by one");
    set.shoot(0.6);
    set.choose(NSEventModifierFlags::Option);
    let mut filled = Vec::new();
    for (i, (.., text)) in FORM.iter().enumerate() {
        // As the app in use does after ⌘V.
        let left = app().queue().left();
        assert_eq!(left, FORM.len() - i, "clips to paste");
        app().set_pressing(1);
        // SAFETY: a constant of AppKit.
        let got = board.stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string()).unwrap_or_default();
        assert_eq!(got, *text, "each paste gives the next clip");
        assert!(wait(mtm, &|| app().queue().left() < left), "the next clip takes its place");
        filled.push(got);
        set.page.setContentView(Some(&form(mtm, &filled, i)));
        set.press(&["⌘", "V"], "Paste");
        set.shoot(0.45);
        if i + 1 < FORM.len() {
            set.page.setContentView(Some(&form(mtm, &filled, i + 1)));
            set.press(&["⇥"], "Next field");
            set.shoot(0.25);
        }
    }
    set.shoot(1.4);
    // ffmpeg ignores the duration of the last entry.
    set.list.push_str(&format!("file '{:03}.png'\n", set.count - 1));
    std::fs::write(dir.join("frames.txt"), &set.list).expect("list");
}

/// Three pictures for the directories of apps: the panel under its icon in the real menu
/// bar. They show what else is in the bar, so take them on a Mac nobody uses.
pub fn listing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    const AREA: NSSize = NSSize::new(860.0, 500.0);
    app().apply(Settings { position: PanelPosition::MenuBar, ..Settings::default() });
    app().go_live();
    let text = |from: &str, s: &str| copy(mtm, board, from, &[&[(uti::TEXT, s.as_bytes())]]);
    text("Notes", "Best regards,\nAnna Rossi");
    let pin = app().store().rows(&Query::default(), None).expect("rows")[0].id;
    app().toggle_pin(&[pin]);
    text("Notes", "Milk, bread, two lemons");
    text("Mail", "Lunch on Thursday at 12:30, usual place?");
    copy_ticket(mtm, board);
    // Made up, and in two parts, or GitHub would take it for a real one.
    text("Terminal", &format!("{}{}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8"));
    text("Notes", "#0F766E");
    text("Safari", "https://example.com/articles/clipboard");
    // The icon takes its place in the bar, and stops saying that something was copied.
    spin(mtm, 2.0);

    let screen = NSScreen::screens(mtm).firstObject().expect("a screen").frame().size;
    let area = format!("{},0,{},{}", screen.width - AREA.width, AREA.width, AREA.height);
    let ns = NSApplication::sharedApplication(mtm);
    let shoot = |name: &str, look: &NSString, prepare: &dyn Fn(&Panel)| {
        ns.setAppearance(NSAppearance::appearanceNamed(look).as_deref());
        app().open_panel(true);
        spin(mtm, 0.4);
        app().with_panel(prepare);
        spin(mtm, 0.6);
        photograph(mtm, &area, &dir.join(name));
        app().close_panel();
        // For a few seconds macOS shows a dot in the bar, because the screen was recorded.
        spin(mtm, 8.0);
    };
    let (light, dark) = (ns_string!("NSAppearanceNameAqua"), ns_string!("NSAppearanceNameDarkAqua"));
    shoot("listing-a-list.png", light, &|_| ());
    shoot("listing-b-search.png", light, &|p| {
        p.type_text("platform");
        editor(p).setSelectedRange(NSRange::new("platform".len(), 0));
        p.update_preview();
    });
    // The link, the color and the text under the ticket.
    shoot("listing-c-several.png", dark, &|p| {
        for row in [3, 4, 7] {
            p.click(row, NSEventModifierFlags::Command);
        }
        p.update_preview();
    });
}
