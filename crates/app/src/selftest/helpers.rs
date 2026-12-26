//! What the tests of several files use: keys, copies, pictures, other apps, dragging and colors.

use super::{HAND, MACCY};
use crate::app::app;
use crate::images::CgImage;
use crate::pasteboard::Origin;
use crate::preview::Preview;
use crate::update::Release;
use crate::views::{ClipCell, Flipped, HoverTable, IconButton};
use crate::{system, update};
use block2::RcBlock;
use copylatch_core::{Query, Settings, uti};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, Imp, ProtocolObject, Sel};
use objc2::{
    AnyThread, ClassType, DefinedClass, DowncastTarget, MainThreadMarker, MainThreadOnly, Message, define_class,
    msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityRadioButtonRole, NSAlert, NSApplication, NSApplicationActivationPolicy,
    NSBezierPath, NSBitmapImageFileType, NSBitmapImageRep, NSButton, NSColor, NSColorSpace, NSDeviceRGBColorSpace,
    NSDragOperation, NSDraggingContext, NSDraggingDestination, NSDraggingFormation, NSDraggingInfo, NSDraggingItem,
    NSDraggingItemEnumerationOptions, NSDraggingSession, NSDraggingSource, NSEvent, NSEventMask, NSEventModifierFlags,
    NSEventTrackingRunLoopMode, NSEventType, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
    NSGraphicsContext, NSImage, NSMenu, NSMenuDidBeginTrackingNotification, NSMenuItem, NSPasteboard, NSPasteboardItem,
    NSPasteboardItemDataProvider, NSPasteboardWriting, NSScreen, NSScrollView, NSSearchField, NSSearchFieldCell,
    NSSpringLoadingHighlight, NSStringDrawing, NSSystemColorsDidChangeNotification, NSTableView, NSTextField, NSView,
    NSWindow, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSData, NSDate, NSDefaultRunLoopMode, NSDictionary, NSNotFound, NSNotification, NSNotificationCenter,
    NSObject, NSObjectNSDelayedPerforming, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString, NSURL,
    ns_string,
};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::Path;
use std::ptr::NonNull;
use std::rc::Rc;

// MARK: Time and copies

/// Lets the app live for a while, handling events as usual. On a busy Mac a single event can
/// take all that time, so what was to happen in the meantime gets its turns all the same.
pub fn spin(mtm: MainThreadMarker, seconds: f64) {
    const TURN: f64 = 0.01;
    let ns = NSApplication::sharedApplication(mtm);
    let start = std::time::Instant::now();
    let mut turns = (seconds / TURN).ceil().min(4.0) as i32;
    while start.elapsed().as_secs_f64() < seconds || turns > 0 && start.elapsed().as_secs_f64() < seconds + 0.4 {
        autoreleasepool(|_| match next_event(&ns, TURN) {
            Some(e) => ns.sendEvent(&e),
            None => turns -= 1,
        });
    }
}

/// What there is to handle, or nothing after so many seconds.
fn next_event(ns: &NSApplication, seconds: f64) -> Option<Retained<NSEvent>> {
    let until = NSDate::dateWithTimeIntervalSinceNow(seconds);
    // SAFETY: standard manual event loop.
    let mode = unsafe { NSDefaultRunLoopMode };
    let event = ns.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&until), mode, true)?;
    // Those of the tests go straight to their window, without waiting here.
    if super::is_hidden() && is_of_a_key(&event) {
        super::give_up("a real key came here");
    }
    Some(event)
}

/// Waits in line behind all that the app has to handle, and says whether its turn came. What
/// waits is not a key, which could be taken for one of whoever is using this Mac.
pub(super) fn take_a_turn(mtm: MainThreadMarker) -> bool {
    const MINE: isize = 0x0c09_71a7;
    let ns = NSApplication::sharedApplication(mtm);
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        MINE,
        0,
    );
    ns.postEvent_atStart(&event.expect("an event"), false);
    let start = std::time::Instant::now();
    while start.elapsed().as_secs() < 10 {
        let mine = autoreleasepool(|_| {
            let event = next_event(&ns, 0.01)?;
            let mine = event.r#type() == NSEventType::ApplicationDefined && event.data1() == MINE;
            // Nobody else has to see it.
            if !mine {
                ns.sendEvent(&event);
            }
            Some(mine)
        });
        if mine == Some(true) {
            return true;
        }
    }
    false
}

/// Without looking at which one.
fn is_of_a_key(e: &NSEvent) -> bool {
    matches!(e.r#type(), NSEventType::KeyDown | NSEventType::KeyUp | NSEventType::FlagsChanged)
}

/// Waits for something to happen, and not for a fixed time that a busy computer may
/// not make.
pub fn wait(mtm: MainThreadMarker, what: &dyn Fn() -> bool) -> bool {
    (0..60).any(|_| {
        what() || {
            spin(mtm, 0.05);
            false
        }
    })
}

/// Waits for the reading process. The first one ever, or after an update of macOS,
/// prepares the model and takes long.
pub(super) fn wait_long(mtm: MainThreadMarker, what: &dyn Fn() -> bool) -> bool {
    let start = std::time::Instant::now();
    while !what() {
        if start.elapsed().as_secs() > 400 {
            return false;
        }
        spin(mtm, 0.05);
    }
    true
}

pub(super) fn origin(name: &str) -> Origin {
    let id = match name {
        "Safari" => "com.apple.Safari",
        "Terminal" => "com.apple.Terminal",
        "Finder" => "com.apple.finder",
        "Notes" => "com.apple.Notes",
        "Mail" => "com.apple.mail",
        _ => "com.example.test",
    };
    Origin { id: Some(id.into()), name: Some(name.into()) }
}

pub(super) type Item<'a> = &'a [(&'a str, &'a [u8])];

/// What another app does when the user copies.
pub fn copy(mtm: MainThreadMarker, board: &NSPasteboard, from: &str, items: &[Item]) {
    // Two copies in the same millisecond would have no order.
    std::thread::sleep(std::time::Duration::from_millis(2));
    // The run loop drains a pool after every event. Do the same here.
    autoreleasepool(|_| write_items(board, items));
    look_at_board(mtm, from);
}

/// Looks at the pasteboard, as the timer does, and waits for what is there to be stored.
pub(super) fn look_at_board(mtm: MainThreadMarker, from: &str) {
    autoreleasepool(|_| app().check_pasteboard(origin(from)));
    for _ in 0..500 {
        if app().pending() == 0 {
            break;
        }
        spin(mtm, 0.01);
    }
}

pub(super) fn write_items(board: &NSPasteboard, items: &[Item]) {
    let items: Vec<Retained<objc2::runtime::ProtocolObject<dyn NSPasteboardWriting>>> = items
        .iter()
        .map(|item| {
            let i = NSPasteboardItem::new();
            for (t, data) in *item {
                i.setData_forType(&NSData::with_bytes(data), &NSString::from_str(t));
            }
            objc2::runtime::ProtocolObject::from_retained(i)
        })
        .collect();
    board.clearContents();
    board.writeObjects(&NSArray::from_retained_slice(&items));
}

/// Of the clips that the user can see. Those just deleted are on the disk until the panel
/// closes.
pub(super) fn titles(q: &str) -> Vec<String> {
    let (store, deleted) = (app().store(), app().deleted());
    let rows = store.rows(&Query::parse(q), None).expect("rows");
    rows.iter()
        .filter(|r| !deleted.contains(&r.id))
        .map(|r| store.clip(r.id).expect("clip").expect("exists").title)
        .collect()
}

pub(super) fn newest() -> i64 {
    app().store().rows(&Query::default(), None).expect("rows")[0].id
}

/// An empty history. Clearing it would keep the pinned clips.
pub(super) fn delete_all() {
    let rows = app().store().rows(&Query::default(), None).expect("rows");
    app().delete(&rows.iter().map(|r| r.id).collect::<Vec<_>>());
}

/// What is pinned stays when the history is cleared, also for the checks that follow.
pub(super) fn unpin_all() {
    let rows = app().store().rows(&Query::default(), None).expect("rows");
    rows.iter().filter(|r| r.pinned).for_each(|r| app().toggle_pin(&[r.id]));
}

pub(super) fn pause(on: bool) {
    app().pause_until(if on { Settings::UNTIL_RESUMED } else { 0 });
}

/// Types in the field that has the keyboard, as an input method does.
pub(super) fn write(s: &str) {
    if let Some(e) = name_field().and_then(|f| f.currentEditor()) {
        // SAFETY: a method of every text view. No range means where the caret is.
        let _: () = unsafe {
            msg_send![&*e, insertText: &*NSString::from_str(s), replacementRange: NSRange::new(NSNotFound as usize, 0)]
        };
    }
}

/// Changes the history from outside, as only a test can. A trigger is a disk that is full.
pub(super) fn meddle(dir: &Path, sql: &str) {
    let done = std::process::Command::new("/usr/bin/sqlite3").arg(dir.join("history.sqlite")).arg(sql).status();
    assert!(done.is_ok_and(|s| s.success()), "the history can be changed from outside");
}

// MARK: Keys

/// Presses a key in the panel, through the same path as the real keyboard.
pub fn press(mtm: MainThreadMarker, code: u16, chars: &str, flags: NSEventModifierFlags) {
    keyboard(mtm, NSEventType::KeyDown, code, chars, flags, false);
}

pub(super) fn press_in(
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    code: u16,
    chars: &str,
    flags: NSEventModifierFlags,
) {
    let event = key_event(&window, code, chars, flags, false);
    send(mtm, window, event);
}

/// The same, for whatever else a keyboard says.
pub(super) fn keyboard(
    mtm: MainThreadMarker,
    kind: NSEventType,
    code: u16,
    chars: &str,
    flags: NSEventModifierFlags,
    repeated: bool,
) {
    keyboard_at(mtm, 0.0, kind, code, chars, flags, repeated);
}

/// The same, with the time when the key went down, in seconds since the Mac is on.
pub(super) fn keyboard_at(
    mtm: MainThreadMarker,
    time: f64,
    kind: NSEventType,
    code: u16,
    chars: &str,
    flags: NSEventModifierFlags,
    repeated: bool,
) {
    let Some((window, _)) = app().with_panel(|p| p.windows()) else { return };
    let s = NSString::from_str(chars);
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        kind, NSPoint::new(0.0, 0.0), flags, time, window.windowNumber(), None, &s, &s, repeated, code,
    );
    send(mtm, window, event);
}

pub(super) fn send(mtm: MainThreadMarker, window: Retained<NSWindow>, event: Option<Retained<NSEvent>>) {
    if let Some(e) = event {
        autoreleasepool(|_| window.sendEvent(&e));
    }
    drop(window);
    spin(mtm, 0.02);
}

pub(super) fn key_event(
    window: &NSWindow,
    code: u16,
    chars: &str,
    flags: NSEventModifierFlags,
    repeated: bool,
) -> Option<Retained<NSEvent>> {
    let s = NSString::from_str(chars);
    NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown, NSPoint::new(0.0, 0.0), flags, 0.0, window.windowNumber(), None, &s, &s, repeated, code,
    )
}

// MARK: Pictures

/// What `draw` draws, as `kind` data.
pub fn drawing(width: isize, height: isize, kind: NSBitmapImageFileType, draw: impl FnOnce()) -> Vec<u8> {
    autoreleasepool(|_| {
        // SAFETY: a null plane pointer makes the bitmap allocate its own memory.
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), std::ptr::null_mut(), width, height, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
            )
        }
        .expect("bitmap");
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep).expect("context");
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        draw();
        NSGraphicsContext::restoreGraphicsState_class();
        let none: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
        // SAFETY: an empty dictionary is always a valid set of properties.
        unsafe { rep.representationUsingType_properties(kind, &none) }.expect("encoded").to_vec()
    })
}

/// A drawing that looks like a screenshot, without any text.
pub(super) fn painting(width: isize, height: isize, seed: u32, kind: NSBitmapImageFileType) -> Vec<u8> {
    drawing(width, height, kind, || {
        let (w, h) = (width as f64, height as f64);
        let fill = |x: f64, y: f64, fw: f64, fh: f64, r: f64, c: (f64, f64, f64)| {
            NSColor::colorWithSRGBRed_green_blue_alpha(c.0, c.1, c.2, 1.0).set();
            let frame = NSRect::new(NSPoint::new(x * w, y * h), NSSize::new(fw * w, fh * h));
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(frame, r * w, r * w).fill();
        };
        let hue = f64::from(seed % 7) / 7.0;
        fill(0.0, 0.0, 1.0, 1.0, 0.0, (0.90 - hue * 0.2, 0.94, 0.98));
        fill(0.0, 0.88, 1.0, 0.12, 0.0, (0.16, 0.45 + hue * 0.3, 0.55));
        for i in 0..5 {
            let y = 0.72 - f64::from(i) * 0.12;
            fill(0.06, y, 0.34 - f64::from((seed + i) % 3) * 0.06, 0.05, 0.008, (0.45, 0.6, 0.72));
        }
        fill(0.5, 0.12, 0.44, 0.66, 0.02, (1.0, 1.0, 1.0));
        for i in 0..5 {
            let tall = 0.14 + f64::from((seed * 7 + i * 5) % 9) * 0.045;
            fill(0.54 + f64::from(i) * 0.075, 0.17, 0.05, tall, 0.006, (0.12, 0.62, 0.58));
        }
    })
}

/// A made-up page: lines of text from the top left, `size` pixels tall. Without a
/// `paper` it is transparent.
pub(super) fn written(
    width: isize,
    height: isize,
    size: f64,
    paper: Option<&NSColor>,
    ink: &NSColor,
    lines: &[&str],
) -> Vec<u8> {
    drawing(width, height, NSBitmapImageFileType::PNG, || {
        if let Some(paper) = paper {
            paper.set();
            NSBezierPath::fillRect(NSRect::new(NSPoint::ZERO, NSSize::new(width as f64, height as f64)));
        }
        let font: Retained<AnyObject> = NSFont::systemFontOfSize(size).into();
        let ink: Retained<AnyObject> = ink.retain().into();
        // SAFETY: AppKit's own names, each with the type it wants. A line of its own for
        // each text, from the bottom left corner.
        unsafe {
            let look =
                NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName], &[&*font, &*ink]);
            for (i, line) in lines.iter().enumerate() {
                let y = height as f64 - size * 1.6 * (i as f64 + 2.0);
                NSString::from_str(line).drawAtPoint_withAttributes(NSPoint::new(size * 2.0, y), Some(&look));
            }
        }
    })
}

// MARK: Other apps

/// The window of an extension that keeps passwords, 1Password.
pub(super) const PASSWORD_PAGE: &[u8] = b"chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa/popup/index.html";

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Giver has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchGiver"]
    #[ivars = (f64, String, bool)]
    /// Hands over what it promised after so many seconds. It may say only then that it is
    /// there for a moment.
    struct Giver;

    unsafe impl NSObjectProtocol for Giver {}

    unsafe impl NSPasteboardItemDataProvider for Giver {
        #[unsafe(method(pasteboard:item:provideDataForType:))]
        fn provide(&self, board: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSString) {
            let (seconds, text, passing) = self.ivars();
            if let Some(b) = board.filter(|_| *passing) {
                b.setData_forType(Some(&NSData::new()), ns_string!("org.nspasteboard.TransientType"));
            }
            std::thread::sleep(std::time::Duration::from_secs_f64(*seconds));
            item.setData_forType(&NSData::with_bytes(text.as_bytes()), kind);
        }
    }
);

/// Another app that copies something, in a process of its own. It ends with this value.
pub(super) struct OtherApp(std::process::Child);

pub(super) const GIVER: &str = "--giver";

impl OtherApp {
    /// `promised` comes after so many seconds. What it is made of depends on `kind`.
    pub(super) fn copies(board: &NSPasteboard, kind: &str, seconds: f64, text: &str) -> OtherApp {
        use std::io::Read;
        let count = board.changeCount();
        let mut child = std::process::Command::new(std::env::current_exe().expect("this program"))
            .args(["--self-test", GIVER, &board.name().to_string(), kind, &seconds.to_string(), text])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("another app");
        child.stdout.as_mut().expect("a pipe").read_exact(&mut [0]).expect("it has copied");
        // With a busy Mac it takes a moment before anybody else can see it.
        for _ in 0..1000 {
            if board.changeCount() != count {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        OtherApp(child)
    }
}

impl Drop for OtherApp {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The other app. It stays until whoever started it ends it, or ends.
pub(super) fn give(mtm: MainThreadMarker, args: &[String]) {
    use std::io::{Read, Write};
    let [name, kind, seconds, text] = args else { panic!("four arguments") };
    NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    let board = NSPasteboard::pasteboardWithName(&NSString::from_str(name));
    let item = NSPasteboardItem::new();
    let giver = Giver::alloc(mtm).set_ivars((seconds.parse().expect("a number"), text.clone(), kind == "passing"));
    // SAFETY: NSObject's designated initializer.
    let giver: Retained<Giver> = unsafe { msg_send![super(giver), init] };
    let promise = |kinds: &[&str]| {
        let kinds: Vec<_> = kinds.iter().map(|k| NSString::from_str(k)).collect();
        item.setDataProvider_forTypes(
            objc2::runtime::ProtocolObject::from_ref(&*giver),
            &NSArray::from_retained_slice(&kinds),
        );
    };
    let set = |kind: &str, data: &[u8]| {
        item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind));
    };
    match kind.as_str() {
        "text" | "passing" => promise(&[uti::TEXT]),
        // The page comes late, and the text is there.
        "page" => {
            promise(&[uti::CHROMIUM_SOURCE]);
            set(uti::TEXT, b"hunter6");
        }
        "large text" => set(uti::TEXT, "Testo di prova. ".repeat(90_000_000 / 16).as_bytes()),
        "large picture" => set(uti::TIFF, &painting(5120, 2880, 3, NSBitmapImageFileType::TIFF)),
        "late" => set(uti::TEXT, b"hunter8"),
        "late, two" => set(uti::TEXT, b"hunter9"),
        _ => panic!("nothing to copy"),
    };
    let mut items = vec![item.clone()];
    if kind == "late, two" {
        let second = NSPasteboardItem::new();
        second.setData_forType(&NSData::with_bytes(b"altro"), &NSString::from_str(uti::TEXT));
        let page = NSData::with_bytes(b"https://example.com/altro");
        second.setData_forType(&page, &NSString::from_str(uti::CHROMIUM_SOURCE));
        items.push(second);
    }
    board.clearContents();
    let items: Vec<_> = items.into_iter().map(objc2::runtime::ProtocolObject::from_retained).collect();
    board.writeObjects(&NSArray::from_retained_slice(&items));
    print!(".");
    std::io::stdout().flush().expect("a pipe");
    std::thread::spawn(|| {
        let _ = std::io::stdin().read(&mut [0]);
        std::process::exit(0);
    });
    if kind.starts_with("late") {
        spin(mtm, giver.ivars().0);
        // What a browser writes on the pasteboard goes to the first item.
        let data = if text == uti::CHROMIUM_SOURCE { PASSWORD_PAGE } else { b"" };
        board.setData_forType(Some(&NSData::with_bytes(data)), &NSString::from_str(text));
    }
    loop {
        spin(mtm, 1.0);
    }
}

// MARK: A made-up Maccy

/// Makes up a history of Maccy, with these commands after those that make its tables.
pub(super) fn make_maccy(dir: &Path, sql: &str) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let folder = dir.join("maccy");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    let file = folder.join("Storage.sqlite");
    let mut tool = Command::new("/usr/bin/sqlite3")
        .arg("-bail")
        .arg(&file)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("sqlite3");
    let all = format!("{}BEGIN;\n{sql}\nCOMMIT;\n", include_str!("../../../core/tests/maccy.sql"));
    tool.stdin.take().expect("its input").write_all(all.as_bytes()).expect("written");
    assert!(tool.wait().is_ok_and(|s| s.success()), "a history of Maccy is made");
    MACCY.set(Some(file));
}

/// One of its clips, so many minutes ago. The value is a text, or what SQLite reads from a file.
pub(super) fn in_maccy(id: usize, minutes: usize, app: &str, pin: &str, title: &str, uti: &str, value: &str) -> String {
    let at = system::now() / 1000 - 978_307_200 - minutes as i64 * 60;
    let value = if ["readfile(", "hex("].iter().any(|f| value.starts_with(f)) {
        value.into()
    } else {
        format!("CAST('{value}' AS BLOB)")
    };
    format!(
        "INSERT INTO ZHISTORYITEM VALUES({id}, 1, 1, 3, {at} - 60, {at}, '{app}', NULLIF('{pin}', ''), '{title}');
        INSERT INTO ZHISTORYITEMCONTENT VALUES({id}, 2, 1, {id}, '{uti}', {value});\n"
    )
}

// MARK: Dragging

pub(super) struct HandIvars {
    table: Retained<HoverTable>,
    board: Retained<NSPasteboard>,
    /// In the window.
    at: Cell<NSPoint>,
}

define_class!(
    // SAFETY: only what is overridden here is used, and Hand has no Drop.
    #[unsafe(super(NSDraggingSession))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchHand"]
    #[ivars = HandIvars]
    /// Stands for macOS from when a row begins to be dragged until it is let go. The
    /// real thing would follow the pointer of whoever is using the Mac.
    pub(super) struct Hand;

    unsafe impl NSObjectProtocol for Hand {}

    #[allow(deprecated)]
    unsafe impl NSDraggingInfo for Hand {
        #[unsafe(method_id(draggingDestinationWindow))]
        fn window(&self) -> Option<Retained<NSWindow>> {
            self.ivars().table.window()
        }

        #[unsafe(method(draggingSourceOperationMask))]
        fn allowed(&self) -> NSDragOperation {
            self.mask(NSDraggingContext::WithinApplication)
        }

        #[unsafe(method(draggingLocation))]
        fn location(&self) -> NSPoint {
            self.ivars().at.get()
        }

        #[unsafe(method(draggedImageLocation))]
        fn image_location(&self) -> NSPoint {
            self.ivars().at.get()
        }

        #[unsafe(method_id(draggedImage))]
        fn image(&self) -> Option<Retained<NSImage>> {
            None
        }

        #[unsafe(method_id(draggingPasteboard))]
        fn board(&self) -> Retained<NSPasteboard> {
            self.ivars().board.clone()
        }

        #[unsafe(method_id(draggingSource))]
        fn source(&self) -> Option<Retained<AnyObject>> {
            Some(self.ivars().table.clone().into())
        }

        #[unsafe(method(draggingSequenceNumber))]
        fn number(&self) -> isize {
            1
        }

        #[unsafe(method(slideDraggedImageTo:))]
        fn slide(&self, _: NSPoint) {}

        #[unsafe(method_id(namesOfPromisedFilesDroppedAtDestination:))]
        fn promised(&self, _: &NSURL) -> Option<Retained<NSArray<NSString>>> {
            None
        }

        #[unsafe(method(draggingFormation))]
        fn formation(&self) -> NSDraggingFormation {
            NSDraggingFormation::Default
        }

        #[unsafe(method(setDraggingFormation:))]
        fn set_formation(&self, _: NSDraggingFormation) {}

        #[unsafe(method(animatesToDestination))]
        fn animates(&self) -> bool {
            false
        }

        #[unsafe(method(setAnimatesToDestination:))]
        fn set_animates(&self, _: bool) {}

        #[unsafe(method(numberOfValidItemsForDrop))]
        fn valid_items(&self) -> isize {
            1
        }

        #[unsafe(method(setNumberOfValidItemsForDrop:))]
        fn set_valid_items(&self, _: isize) {}

        #[unsafe(method(enumerateDraggingItemsWithOptions:forView:classes:searchOptions:usingBlock:))]
        fn enumerate(
            &self,
            _: NSDraggingItemEnumerationOptions,
            _: Option<&NSView>,
            _: &AnyObject,
            _: &AnyObject,
            _: &AnyObject,
        ) {
        }

        #[unsafe(method(springLoadingHighlight))]
        fn highlight(&self) -> NSSpringLoadingHighlight {
            NSSpringLoadingHighlight::None
        }

        #[unsafe(method(resetSpringLoading))]
        fn reset_spring(&self) {}
    }
);

impl Hand {
    /// What macOS asks the list when the drag is over another app, or over this one.
    pub(super) fn mask(&self, context: NSDraggingContext) -> NSDragOperation {
        self.ivars().table.draggingSession_sourceOperationMaskForDraggingContext(self, context)
    }

    /// Whether it could be let go there, a point of the list.
    pub(super) fn over(&self, at: NSPoint) -> bool {
        let v = self.ivars();
        v.at.set(v.table.convertPoint_toView(at, None));
        v.table.draggingUpdated(ProtocolObject::from_ref(self)) == NSDragOperation::Move
    }

    /// Lets it go where it is. True when the list takes it.
    pub(super) fn release(&self) -> bool {
        let (table, info) = (&self.ivars().table, ProtocolObject::from_ref(self));
        let taken = table.draggingUpdated(info) != NSDragOperation::None
            && table.prepareForDragOperation(info)
            && table.performDragOperation(info);
        if taken {
            table.concludeDragOperation(Some(info))
        } else {
            table.draggingExited(Some(info))
        }
        let done = if taken { NSDragOperation::Move } else { NSDragOperation::None };
        table.draggingSession_endedAtPoint_operation(self, NSPoint::ZERO, done);
        taken
    }

    /// Everything another app would receive. A picture becomes a file named after the
    /// time, so what counts is what is in it.
    pub(super) fn gives(&self) -> Vec<Vec<(String, Vec<u8>)>> {
        let file = |data: &[u8]| {
            let url = std::str::from_utf8(data).ok().filter(|s| s.starts_with("file://"))?;
            std::fs::read(NSURL::URLWithString(&NSString::from_str(url))?.path()?.to_string()).ok()
        };
        let data = |i: &NSPasteboardItem| {
            let data = |t: &NSString| i.dataForType(t).map_or(Vec::new(), |d| d.to_vec());
            let all = i.types();
            all.iter().map(|t| (t.to_string(), data(&t))).map(|(t, d)| (t, file(&d).unwrap_or(d))).collect()
        };
        self.ivars().board.pasteboardItems().map_or(Vec::new(), |all| all.iter().map(|i| data(&i)).collect())
    }
}

/// The list of the open panel.
pub(super) fn list() -> Retained<HoverTable> {
    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("the panel is open");
    find::<HoverTable>(&page).remove(0)
}

/// Runs `f` while every drag ends up in a `Hand`, also those that begin with the mouse.
pub(super) fn by_hand(f: impl FnOnce()) {
    extern "C-unwind" fn begin(
        _: &NSView,
        _: Sel,
        items: &NSArray<NSDraggingItem>,
        _: &NSEvent,
        source: &NSTableView,
    ) -> *mut NSDraggingSession {
        let name = format!("copylatch-self-test-drag-{}", std::process::id());
        let board = NSPasteboard::pasteboardWithName(&NSString::from_str(&name));
        board.clearContents();
        let writers: Vec<Retained<AnyObject>> = items.iter().map(|i| i.item()).collect();
        // SAFETY: the list only drags what can be written on a pasteboard.
        let _: bool = unsafe { msg_send![&*board, writeObjects: &*NSArray::from_retained_slice(&writers)] };
        let ivars = HandIvars { table: list(), board, at: Cell::default() };
        let hand = Hand::alloc(source.mtm()).set_ivars(ivars);
        // SAFETY: NSObject's initializer.
        let hand: Retained<Hand> = unsafe { msg_send![super(hand), init] };
        source.draggingSession_willBeginAtPoint(&hand, NSPoint::ZERO);
        HAND.set(Some(hand.clone()));
        Retained::autorelease_ptr(Retained::into_super(hand))
    }
    type Begin =
        extern "C-unwind" fn(&NSView, Sel, &NSArray<NSDraggingItem>, &NSEvent, &NSTableView) -> *mut NSDraggingSession;
    let method = HoverTable::class().instance_method(sel!(beginDraggingSessionWithItems:event:source:));
    let method = method.expect("a method");
    // SAFETY: `Imp` stands for a function of any type, and this one has the right type.
    let real = unsafe { method.set_implementation(std::mem::transmute::<Begin, Imp>(begin)) };
    f();
    // SAFETY: the implementation it had.
    unsafe { method.set_implementation(real) };
    HAND.take();
}

/// Presses the mouse on a row, moves it down by some points and lets it go. The drag
/// that begins, if one does, is still going on.
pub(super) fn pull_row(mtm: MainThreadMarker, row: isize, by: f64) -> Option<Retained<Hand>> {
    let table = list();
    hold(mtm, table.convertRect_toView(table.rectOfRow(row), None).mid(), NSSize::new(0.0, -by));
    let hand = HAND.take();
    if hand.is_some() {
        // The rest goes to the drag, and the list never sees it.
        let rest = NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp;
        NSApplication::sharedApplication(mtm).discardEventsMatchingMask_beforeEvent(rest, None);
    } else {
        // It was a click, and the panel may be closing.
        spin(mtm, 0.1);
    }
    hand
}

/// A point of the list that is `part` of the way down a row.
pub(super) fn down_row(row: isize, part: f64) -> NSPoint {
    let r = list().rectOfRow(row);
    NSPoint::new(r.origin.x + 60.0, r.origin.y + r.size.height * part)
}

/// Presses the mouse at a point of the panel, moves it and lets it go. Only the
/// panel sees these events: the real pointer stays where it is.
pub(super) fn hold(mtm: MainThreadMarker, from: NSPoint, by: NSSize) {
    let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let event = |kind, part: f64| {
        let at = NSPoint::new(from.x + by.width * part, from.y + by.height * part);
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, at, NSEventModifierFlags::empty(), 0.0, window.windowNumber(), None, 0, 1, 1.0,
        )
        .expect("an event")
    };
    let ns = NSApplication::sharedApplication(mtm);
    // On macOS 26 a window that has just opened has no place yet, and what goes through
    // the queue comes out somewhere else: the mouse would seem to jump.
    let in_place = wait(mtm, &|| {
        ns.postEvent_atStart(&event(NSEventType::LeftMouseDragged, 0.0), true);
        // SAFETY: a constant.
        let mode = unsafe { NSDefaultRunLoopMode };
        let back = ns.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::LeftMouseDragged, None, mode, true);
        back.map(|e| e.locationInWindow()).is_some_and(|at| (at.x - from.x).hypot(at.y - from.y) < 1.0)
    });
    assert!(in_place, "the panel has a place on the screen");
    // Queued first: from the press on, macOS follows the mouse until it is let go.
    for step in 1..=5 {
        ns.postEvent_atStart(&event(NSEventType::LeftMouseDragged, f64::from(step) / 5.0), false);
    }
    ns.postEvent_atStart(&event(NSEventType::LeftMouseUp, 1.0), false);
    window.sendEvent(&event(NSEventType::LeftMouseDown, 0.0));
}

// MARK: Alerts and menus

/// The items of a menu: title, action and shortcut. A separator has no title.
pub(super) fn items(menu: &NSMenu) -> Vec<(String, String, String)> {
    let name = |i: &NSMenuItem| i.action().map_or(String::new(), |a| a.name().to_string_lossy().into_owned());
    menu.itemArray().iter().map(|i| (i.title().to_string(), name(&i), i.keyEquivalent().to_string())).collect()
}

/// The keys that press its buttons, starting from the first.
pub(super) fn keys_of(alert: &NSAlert) -> Vec<String> {
    alert.buttons().iter().map(|b| b.keyEquivalent().to_string()).collect()
}

/// GitHub's description of a release, reduced to what we read.
pub(super) fn release_json(version: &str, asset: &str, url: &str) -> String {
    format!(
        r#"{{"tag_name":"v{version}","body":"- **Faster** search.\n- See [#12](https://x.y).","assets":[
        {{"name":"other.txt","browser_download_url":"https://x.y/other.txt"}},
        {{"name":"{asset}","browser_download_url":"{url}"}}]}}"#
    )
}

pub(super) fn release(version: &str) -> Release {
    let asset = format!("Copylatch-{version}.zip");
    let url = format!("https://github.com/Antka5/Copylatch/releases/download/v{version}/{asset}");
    update::parse(release_json(version, &asset, &url).as_bytes()).expect("a valid release")
}

// MARK: Preview and place

/// The preview, once it shows the selected clip and stands still, with a picture as
/// large as asked. It follows the selection and the mouse with a small delay.
fn settled_preview(mtm: MainThreadMarker, large: Option<bool>) -> Option<NSRect> {
    let ready = || {
        let (selected, preview) = app().with_panel(|p| (p.selected(), p.preview()))?;
        let size = preview.as_ref()?.is_large()?;
        preview.filter(|p| p.clip() == selected && p.is_ready() && large.is_none_or(|l| l == size))
    };
    wait(mtm, &|| ready().is_some());
    Some(ready()?.window().frame())
}

/// The same, whatever is in it. After a move, the one from before may still be there.
pub(super) fn preview(mtm: MainThreadMarker) -> Option<NSRect> {
    spin(mtm, 0.05);
    settled_preview(mtm, None)
}

/// The same, once the mouse has made its picture large, or its absence small.
pub(super) fn resized(mtm: MainThreadMarker, large: bool) -> Option<NSRect> {
    settled_preview(mtm, Some(large))
}

/// macOS says that its colors have changed.
pub(super) fn new_colors() {
    // SAFETY: the constant is AppKit's own, and nothing goes with the notification.
    unsafe {
        NSNotificationCenter::defaultCenter().postNotificationName_object(NSSystemColorsDidChangeNotification, None)
    }
}

/// Whether another preview takes the place of this one.
pub(super) fn made_anew(mtm: MainThreadMarker, old: &Rc<Preview>) -> bool {
    wait(mtm, &|| app().with_panel(|p| p.preview()).flatten().is_some_and(|p| !Rc::ptr_eq(&p, old)))
}

/// Where the panel is.
pub(super) fn frame() -> NSRect {
    app().with_panel(|p| p.windows().0.frame()).expect("the panel is open")
}

/// Whether the search, the filters and the list begin on the same line. The filters are
/// all there, one after the other.
pub(super) fn lined_up() -> bool {
    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let filters = app().with_panel(|p| p.filters()).expect("the panel is open");
    let field = find::<NSSearchField>(&page)[0].frame();
    let list = page.subviews().iter().find_map(|v| v.downcast::<NSScrollView>().ok()).expect("the list").frame();
    [field, filters[0]].iter().all(|r| r.origin.x == list.origin.x)
        && field.max().x == list.max().x
        && filters[filters.len() - 1].max().x <= list.max().x
        && filters.windows(2).all(|f| f[0].max().x < f[1].origin.x)
}

/// Not over each other.
pub(super) fn beside(a: NSRect, b: NSRect) -> bool {
    a.origin.x >= b.max().x || a.max().x <= b.origin.x
}

pub(super) fn on_screen(mtm: MainThreadMarker, a: NSRect) -> bool {
    NSScreen::screens(mtm).iter().any(|s| inside(a, s.frame()))
}

pub(super) fn inside(a: NSRect, b: NSRect) -> bool {
    a.origin.x >= b.origin.x
        && a.origin.y >= b.origin.y
        && a.origin.x + a.size.width <= b.origin.x + b.size.width
        && a.origin.y + a.size.height <= b.origin.y + b.size.height
}

/// Where the panel is once it has taken in what was done to its window. Waits for
/// that and not for a fixed time, which a busy computer may not make.
pub(super) fn arranged(mtm: MainThreadMarker) -> NSRect {
    for _ in 0..40 {
        spin(mtm, 0.1);
        if app().with_panel(|p| p.settled()) == Some(true) {
            break;
        }
    }
    frame()
}

/// Waits for the preview of the selected clip. Without it, says what there is.
pub(super) fn see_preview(mtm: MainThreadMarker) {
    if preview(mtm).is_none() {
        let seen = app().with_panel(|p| (p.selected(), p.preview().map(|x| (x.clip(), x.is_large()))));
        panic!("no preview: {seen:?}");
    }
}

// MARK: What is in a window

pub(super) fn name_field() -> Option<Retained<NSTextField>> {
    app().with_panel(|p| p.name_field()).flatten()
}

/// The views of a kind that are on show, wherever they are.
pub(super) fn find<T: DowncastTarget>(view: &NSView) -> Vec<Retained<T>> {
    match view.downcast_ref::<T>() {
        Some(c) => vec![c.retain()],
        None => view.subviews().iter().flat_map(|v| find(&v)).collect(),
    }
}

pub(super) fn clips(view: &NSView) -> Vec<Retained<ClipCell>> {
    find(view)
}

/// The filters of the panel, from the left.
pub(super) fn filters(page: &NSView) -> Vec<Retained<NSButton>> {
    let radio = |b: &NSButton| {
        // SAFETY: the constant is AppKit's own.
        b.accessibilityRole().is_some_and(|r| *r == *unsafe { NSAccessibilityRadioButtonRole })
    };
    find::<NSButton>(page).into_iter().filter(|b| radio(b)).collect()
}

/// The colors behind the words found in a clip, from left to right and from the top.
pub(super) fn marks(clip: &ClipCell) -> Vec<Retained<NSView>> {
    clip.subviews().iter().filter_map(|v| v.downcast::<Flipped>().ok()).flat_map(|v| v.subviews()).collect()
}

/// Clips of every kind, with pictures of every shape.
pub(super) fn every_kind(mtm: MainThreadMarker, board: &NSPasteboard) {
    let text = |from: &str, s: &str| copy(mtm, board, from, &[&[(uti::TEXT, s.as_bytes())]]);
    let picture = |png: Vec<u8>| copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
    let painted = |width, height| picture(painting(width, height, 4, NSBitmapImageFileType::PNG));
    let (white, black) = (NSColor::whiteColor(), NSColor::blackColor());
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/Holiday%20photos/")]]);
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/Quarterly%20report.pdf")]]);
    let line = "One line of a page, cut out of it, and long enough to go from one side to the other of the page";
    picture(written(1200, 60, 15.0, Some(&white), &black, &[line]));
    picture(drawing(400, 400, NSBitmapImageFileType::PNG, || {
        black.set();
        let ring = NSRect::new(NSPoint::new(70.0, 70.0), NSSize::new(260.0, 260.0));
        let ring = NSBezierPath::bezierPathWithOvalInRect(ring);
        ring.setLineWidth(50.0);
        ring.stroke();
    }));
    painted(16, 16);
    painted(800, 800);
    text("Notes", "#FF8800");
    text("Old app", "It came from an old app");
    let link = b"https://example.com/recipes/lemon-cake";
    copy(mtm, board, "Safari", &[&[(uti::TEXT, link), ("com.apple.is-remote-clipboard", b"1")]]);
    text("Safari", "https://example.com/trains/timetable?from=Turin&to=Venice&day=tomorrow&seats=2&class=second");
    painted(1206, 2334);
    let long = "Thanks, the second draft reads much better. I would only shorten the ending, and then it is ready.";
    text("Mail", long);
    painted(2560, 1440);
    text("Terminal", "git switch -c first-release");
}

/// The mouse enters or leaves a button. The real pointer stays where it is.
pub(super) fn point(b: &IconButton, inside: bool) {
    let kind = if inside { NSEventType::MouseEntered } else { NSEventType::MouseExited };
    let number = b.window().map_or(0, |w| w.windowNumber());
    // SAFETY: no data goes with the event.
    let event = unsafe {
        NSEvent::enterExitEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_trackingNumber_userData(
            kind, NSPoint::new(0.0, 0.0), NSEventModifierFlags::empty(), 0.0, number, None, 0, 0, std::ptr::null_mut(),
        )
    }
    .expect("an event");
    if inside { b.mouseEntered(&event) } else { b.mouseExited(&event) }
}

/// Whether a button is on its way to that look. How the fade goes on is up to
/// macOS, which is in no hurry with windows that no one sees.
pub(super) fn fading(b: &NSView) -> bool {
    let layer = b.layer().expect("a layer");
    // SAFETY: a method of CALayer, with its type.
    let fades: Option<Retained<NSArray<NSString>>> = unsafe { msg_send![&*layer, animationKeys] };
    fades.is_some_and(|f| !f.is_empty())
}

/// How wide the edge of a view is.
pub(super) fn edge_width(view: &NSView) -> f64 {
    view.displayIfNeeded();
    // SAFETY: a property of CALayer, with its type.
    view.layer().map_or(0.0, |l| unsafe { msg_send![&*l, borderWidth] })
}

/// The texts of a window that are cut short or stick out of it.
pub(super) fn cut(window: &NSWindow) -> Vec<String> {
    fn visit(view: &NSView, width: f64, out: &mut Vec<String>) {
        // The contents of a clip may be long: they are cut on purpose.
        if view.isHidden() || view.downcast_ref::<ClipCell>().is_some() {
            return;
        }
        if let Some(field) = view.downcast_ref::<NSSearchField>() {
            let text = field.placeholderString().unwrap_or_default();
            let sample = NSTextField::labelWithString(&text, field.mtm());
            sample.setFont(field.font().as_deref());
            let (wanted, room) = (sample.intrinsicContentSize().width, {
                let cell = field.cell().and_then(|c| c.downcast::<NSSearchFieldCell>().ok()).expect("its cell");
                cell.searchTextRectForBounds(field.bounds()).size.width
            });
            if wanted > room {
                out.push(format!("\"{text}\" ({room:.0} of {wanted:.0})"));
            }
        }
        let (size, wanted) = (view.frame().size, view.intrinsicContentSize());
        // Without the margins macOS keeps around the contents, as in `wanted`.
        let room = view.alignmentRectForFrame(view.frame()).size.width;
        let label = view.downcast_ref::<NSTextField>();
        let text = label
            .map(|l| l.stringValue())
            .or_else(|| view.downcast_ref::<NSButton>().map(|b| b.title()))
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
        if let Some(text) = text {
            let on_window = view.convertRect_toView(view.bounds(), None);
            let (left, right) = (on_window.origin.x, on_window.origin.x + on_window.size.width);
            let short = match label.filter(|l| l.cell().is_some_and(|c| c.wraps())) {
                Some(l) => l.sizeThatFits(NSSize::new(size.width, 10_000.0)).height > size.height + 1.0,
                None => wanted.width > room + 1.0,
            };
            if short || left < 0.0 || right > width {
                out.push(format!("\"{text}\" ({room:.0} of {:.0}, {left:.0} to {right:.0})", wanted.width));
            }
        }
        view.subviews().iter().for_each(|v| visit(&v, width, out));
    }
    let mut out = Vec::new();
    if let Some(page) = window.contentView() {
        page.layoutSubtreeIfNeeded();
        visit(&page, page.frame().size.width, &mut out);
    }
    out
}

pub(super) fn says(view: &NSView, text: &str) -> bool {
    view.downcast_ref::<NSTextField>().is_some_and(|l| l.stringValue().to_string() == text)
        || view.subviews().iter().any(|v| says(&v, text))
}

/// Asks what VoiceOver asks when it goes through a window: first the parts of the
/// list as macOS makes them, then ours.
pub(super) fn asked(of: &AnyObject, what: &str) -> Option<Retained<AnyObject>> {
    // SAFETY: every accessible object of AppKit answers to it.
    unsafe { msg_send![of, accessibilityAttributeValue: &*NSString::from_str(what)] }
}

/// The menu that `open` shows, closed as soon as it is there.
pub(super) fn menu_opened_by(open: &dyn Fn()) -> Vec<String> {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let kept = seen.clone();
    let block = RcBlock::new(move |n: NonNull<NSNotification>| {
        // SAFETY: AppKit passes a notification about the menu that opens.
        let Some(menu) = unsafe { n.as_ref() }.object().and_then(|o| o.downcast::<NSMenu>().ok()) else { return };
        let actions = menu.itemArray().iter().filter(|i| i.action().is_some()).map(|i| i.title().to_string()).collect();
        kept.replace(actions);
        // SAFETY: the menu has this method, and closes once it follows the mouse.
        unsafe {
            let modes = NSArray::from_slice(&[NSEventTrackingRunLoopMode]);
            menu.performSelector_withObject_afterDelay_inModes(sel!(cancelTracking), None, 0.1, &modes);
        }
    });
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: the block runs on this thread, where menus open.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(Some(NSMenuDidBeginTrackingNotification), None, None, &block)
    };
    open();
    // SAFETY: what was just added.
    unsafe { center.removeObserver((*token).as_ref()) };
    seen.take()
}

// MARK: Colors

/// The color a view is filled with, from 0 to 255. Its layer knows: how a view
/// comes out in a picture changes from one macOS to another.
pub(super) fn painted(view: &NSView) -> Option<[i32; 3]> {
    view.displayIfNeeded();
    // SAFETY: a property of CALayer, with its type.
    let color: Option<&_> = unsafe { msg_send![&*view.layer()?, backgroundColor] };
    parts(&*NSColor::colorWithCGColor(color?)?)
}

pub(super) fn parts(color: &NSColor) -> Option<[i32; 3]> {
    let c = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some([c.redComponent(), c.greenComponent(), c.blueComponent()].map(|n| (n * 255.0).round() as i32))
}

/// A color that may let through part of the one behind it.
pub(super) fn blend(color: &NSColor, over: [i32; 3]) -> Option<[i32; 3]> {
    let (own, part) = (parts(color)?, color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?.alphaComponent());
    Some([0, 1, 2].map(|i| (f64::from(own[i]) * part + f64::from(over[i]) * (1.0 - part)).round() as i32))
}

/// The edge of a view, as opaque as it is over a color.
pub(super) fn edge(view: &NSView, over: [i32; 3]) -> Option<[i32; 3]> {
    view.displayIfNeeded();
    // SAFETY: a property of CALayer, with its type.
    let color: Option<&_> = unsafe { msg_send![&*view.layer()?, borderColor] };
    blend(&*NSColor::colorWithCGColor(color?)?, over)
}

/// How much two colors stand out from each other, from 1 to 21, as WCAG counts it.
pub(super) fn contrast(a: [i32; 3], b: [i32; 3]) -> f64 {
    let light = |c: [i32; 3]| {
        let [r, g, b] = c.map(|n| {
            let n = f64::from(n) / 255.0;
            if n <= 0.04045 { n / 12.92 } else { ((n + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    light(a).max(light(b)) / light(a).min(light(b))
}

// MARK: Movement

/// Answers for the setting of macOS, which is the same for the whole Mac and not
/// ours to change. Gives back the answer it replaces.
pub(super) fn answer_setting(setting: Sel, answer: Imp) -> Imp {
    let asked = NSWorkspace::class().instance_method(setting).expect("a method");
    // SAFETY: every answer passed here takes nothing and returns a boolean.
    unsafe { asked.set_implementation(answer) }
}

fn turn(setting: Sel, on: bool) -> Imp {
    extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
        Bool::YES
    }
    extern "C-unwind" fn no(_: &AnyObject, _: Sel) -> Bool {
        Bool::NO
    }
    let answer: extern "C-unwind" fn(&AnyObject, Sel) -> Bool = if on { yes } else { no };
    // SAFETY: `Imp` stands for a function of any type.
    answer_setting(setting, unsafe {
        std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> Bool, Imp>(answer)
    })
}

pub(super) fn reduce_motion(on: bool) -> Imp {
    turn(sel!(accessibilityDisplayShouldReduceMotion), on)
}

pub(super) fn increase_contrast(on: bool) -> Imp {
    turn(sel!(accessibilityDisplayShouldIncreaseContrast), on)
}

// MARK: Screenshots

/// Saves our own windows, shadows and translucency included.
pub(super) fn shoot(windows: &[Retained<NSWindow>], path: &Path) -> bool {
    type Create = unsafe extern "C" fn(NSRect, *const c_void, u32) -> *mut c_void;
    const BEST_RESOLUTION: u32 = 1 << 3;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFArrayCreate(
            allocator: *const c_void,
            values: *const *const c_void,
            count: isize,
            callbacks: *const c_void,
        ) -> *const c_void;
        fn CFRelease(object: *mut c_void);
    }
    // Front to back, as raw window numbers.
    let ids: Vec<*const c_void> = windows.iter().rev().map(|w| w.windowNumber() as usize as *const c_void).collect();
    // SAFETY: the function is looked up because recent SDKs hide it. Its
    // signature has not changed, and it needs no permission for our own windows.
    unsafe {
        let f = libc::dlsym(libc::RTLD_DEFAULT, c"CGWindowListCreateImageFromArray".as_ptr());
        if f.is_null() {
            return false;
        }
        let create: Create = std::mem::transmute(f);
        let array = CFArrayCreate(std::ptr::null(), ids.as_ptr(), ids.len() as isize, std::ptr::null());
        let infinite = f64::INFINITY;
        let null_rect = NSRect::new(NSPoint::new(infinite, infinite), NSSize::new(0.0, 0.0));
        // Now and then macOS has no picture to give, and a moment later it has.
        let mut image = create(null_rect, array, BEST_RESOLUTION);
        for _ in 0..3 {
            if image.is_null() {
                std::thread::sleep(std::time::Duration::from_millis(200));
                image = create(null_rect, array, BEST_RESOLUTION);
            }
        }
        CFRelease(array.cast_mut());
        if image.is_null() {
            return false;
        }
        let rep: Option<Retained<NSBitmapImageRep>> =
            msg_send![NSBitmapImageRep::alloc(), initWithCGImage: image.cast::<CgImage>()];
        CFRelease(image);
        let options: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
        rep.and_then(|r| r.representationUsingType_properties(NSBitmapImageFileType::PNG, &options))
            .is_some_and(|d| std::fs::write(path, d.to_vec()).is_ok())
    }
}
