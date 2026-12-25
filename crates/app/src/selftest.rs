//! Drives the real app without touching the user's desktop: a private
//! pasteboard, a temporary history, no hotkey and no synthetic keys.
//!
//! `--self-test DIR` checks behaviour and saves screenshots in DIR.
//! `--self-test --languages DIR` looks for texts that do not fit, in every
//! language, and saves every window in DIR.
//! `--self-test --memory` measures memory with a thousand clips. `--import` measures only an
//! import.
//! `--self-test --demo DIR` saves the frames of the animation in the README.
//! `scripts/make-demo.sh` turns them into a GIF.
//! `--self-test --listing DIR` takes the pictures for the directories of apps, with the
//! real menu bar: only on a Mac nobody uses.
//! `--self-test --keys` presses real keys: the global shortcut, also held down,
//! Return and the resulting Command-V. They go to a window of its own, and only while that
//! window is in front. Needs the Accessibility permission.
//! `--self-test --share-menu` opens the real share menu a few times, chooses
//! nothing, and measures what it leaves in memory.
//!
//! Windows stay behind the desktop picture, except with `--keys`, `--share-menu`,
//! `--demo` and `--listing`.
//! Add `--visible` to see them.

use crate::alone;
use crate::app::{App, Leaving, app, damage_alert};
use crate::editor::Editor;
use crate::images::CgImage;
use crate::login;
use crate::maccy::{self, End};
use crate::pasteboard::Origin;
use crate::prefs::Prefs;
use crate::settings_file;
use crate::share::Contents;
use crate::sounds;
use crate::strings::{self, Language, tr};
use crate::system;
use crate::trouble::Trouble;
use crate::uninstall::{self, Question};
use crate::update::{self, Place, Release};
use crate::views::{self, ClipCell, ClipRow, Flipped, FoldTitle, HoverTable, IconButton, MenuIcon, Tile, rect};
use crate::voice::{self, heard};
use block2::{RcBlock, StackBlock};
use copylatch_core::maccy::{Closed, Left};
use copylatch_core::{
    Arrangement, Capture, Hotkey, Keep, Kind, Look, PanelPosition, Query, Recovered, Representation, Settings, Store,
    Theme, Tint, Version, settings::modifier, text, uti,
};
use objc2::encode::{Encoding, RefEncode};
use objc2::rc::{Retained, Weak, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, Imp, ProtocolObject, Sel};
use objc2::{
    AnyThread, ClassType, DefinedClass, DowncastTarget, MainThreadMarker, MainThreadOnly, Message, available,
    define_class, msg_send, sel,
};
use objc2_app_kit::NSSearchFieldCell;
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityMenuButtonRole, NSAlert, NSAlertFirstButtonReturn,
    NSAlertSecondButtonReturn, NSAlertThirdButtonReturn, NSAppearance, NSAppearanceCustomization, NSApplication,
    NSApplicationActivationPolicy, NSApplicationTerminateReply, NSBackgroundStyle, NSBackingStoreType, NSBezierPath,
    NSBitmapImageFileType, NSBitmapImageRep, NSButton, NSColor, NSColorSpace, NSColorType, NSDeviceRGBColorSpace,
    NSDragOperation, NSDraggingContext, NSDraggingDestination, NSDraggingFormation, NSDraggingInfo, NSDraggingItem,
    NSDraggingItemEnumerationOptions, NSDraggingSession, NSDraggingSource, NSEvent, NSEventMask, NSEventModifierFlags,
    NSEventType, NSFont, NSFontAttributeName, NSFontWeightSemibold, NSForegroundColorAttributeName, NSGraphicsContext,
    NSImage, NSImageView, NSMenu, NSMenuDelegate, NSMenuItem, NSNormalWindowLevel, NSPasteboard, NSPasteboardItem,
    NSPasteboardItemDataProvider, NSPasteboardWriting, NSScreen, NSScrollView, NSSearchField, NSSpringLoadingHighlight,
    NSStringDrawing, NSTabViewController, NSTableCellView, NSTableView, NSTextField, NSTextSelectionDataSource,
    NSTextView, NSTrackingAreaOptions, NSView, NSWindow, NSWindowButton, NSWindowStyleMask, NSWorkspace,
};
use objc2_app_kit::{
    NSAccessibilityImageRole, NSAccessibilityRadioButtonRole, NSAccessibilityRadioGroupRole,
    NSApplicationActivationOptions, NSControlStateValueOn, NSEventTrackingRunLoopMode, NSGridView,
    NSMenuDidBeginTrackingNotification, NSPopUpButton, NSProgressIndicator, NSRunningApplication,
    NSScrollViewDidLiveScrollNotification, NSSystemColorsDidChangeNotification,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_foundation::{
    NSArray, NSData, NSDate, NSDefaultRunLoopMode, NSDictionary, NSIndexSet, NSNotFound, NSObject, NSObjectProtocol,
    NSPoint, NSProcessInfo, NSRange, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString, NSURL, ns_string,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectNSDelayedPerforming};
use objc2_service_management::SMAppServiceStatus;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ffi::{OsStr, c_void};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// Memory promised in the README. Tests fail above these.
const MAX_IDLE_MB: f64 = 30.0;
const MAX_USED_MB: f64 = 40.0;
/// What the window to change a text may leave behind, closed for the fifteenth time.
const MAX_LEFT_MB: f64 = 3.0;
const MAX_GROWTH_MB: f64 = 0.5;
/// In 20 openings: 10 KB for each one. People open the panel all day.
const MAX_OPENING_GROWTH_MB: f64 = 0.2;
/// On top of what the usual panel takes while it is open.
const MAX_LARGE_MB: f64 = 25.0;
/// Of 56 and 86 MB. What `NSPasteboard` has read stays for as long as it can be pasted.
const MAX_LARGE_COPY_MB: f64 = 10.0;
/// Reading in the app itself would take more than 100.
const MAX_READING_MB: f64 = 10.0;

/// Two steps of 2 MB, and a picture being drawn small.
const MAX_IMPORT_MB: f64 = 50.0;
/// Two clips of 30 MB, with the copies that SQLite makes to read one and to write the other.
const MAX_LARGE_IMPORT_MB: f64 = 200.0;
/// The main thread. Longer than this one notices.
const MAX_STOP_MS: f64 = 100.0;
/// With nothing more in use: what malloc has not given back yet.
const MAX_IMPORT_LEFT_MB: f64 = 5.0;

/// The last process started to share something.
pub static HELPER: AtomicU32 = AtomicU32::new(0);

/// How many times several clips were looked up in the history to know what they are.
pub static SUMS: AtomicU32 = AtomicU32::new(0);

/// Milliseconds that the clock of the hidden clips is ahead.
pub static LATER: AtomicI64 = AtomicI64::new(0);

/// The last folder an update was downloaded to. macOS does not let anyone list them.
pub static WORK: Mutex<Option<PathBuf>> = Mutex::new(None);

type OnFlush = Box<dyn Fn(&Path) -> Option<i32>>;

thread_local! {
    /// What happens right before the installed app is replaced, once.
    static MEANWHILE: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    /// Told about all that an update writes to the disk for good. It may answer with an error.
    static ON_FLUSH: RefCell<Option<OnFlush>> = const { RefCell::new(None) };
}

pub fn meanwhile() {
    if let Some(what) = MEANWHILE.take() {
        what();
    }
}

pub fn flushing(path: &Path) -> Option<i32> {
    ON_FLUSH.with_borrow(|f| f.as_ref().and_then(|f| f(path)))
}

/// Milliseconds an update stops for, before, halfway through and after taking the place of
/// the installed app. Otherwise nobody could be quick enough to quit just then.
static PAUSE: AtomicU32 = AtomicU32::new(0);

/// As on a disk that cannot swap two folders in one step.
pub static NO_SWAP: AtomicBool = AtomicBool::new(false);

pub fn pause_update() {
    std::thread::sleep(std::time::Duration::from_millis(PAUSE.load(Relaxed).into()));
}

thread_local! {
    /// What the next processes that share something have to do.
    static REHEARSAL: Cell<(&'static str, f64)> = const { Cell::new(("--hidden", 0.0)) };
    static FAILED: Cell<u32> = const { Cell::new(0) };
    /// Rows take a while to move, as in real life. Only for those who look at how they do.
    static MOTION: Cell<bool> = const { Cell::new(false) };
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
    /// Seconds before an app is late to give what was copied.
    static PATIENCE: Cell<f64> = const { Cell::new(3.0) };
    /// Seconds that a passing notice stays in the footer.
    static PASSING: Cell<f64> = const { Cell::new(4.0) };
    /// The titles of the alerts there would have been.
    static ALERTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// As if the settings had the keyboard, which hidden windows never have.
    static IN_USE: Cell<bool> = const { Cell::new(false) };
    /// How many of the next things put on the pasteboard are refused.
    static REFUSES: Cell<u32> = const { Cell::new(0) };
    static QUIT: Cell<bool> = const { Cell::new(false) };
    /// The process in front, as far as pasting is concerned. The real one is up to whoever
    /// is using this Mac.
    static FRONT: Cell<Option<i32>> = const { Cell::new(Some(1)) };
    /// How many times ⌘V would have been pressed.
    static PRESSED: Cell<u32> = const { Cell::new(0) };
    /// It quit with ⌘V still to be pressed.
    static TOO_SOON: Cell<bool> = const { Cell::new(false) };
    /// What another app does while a copy is being stored.
    static STORING: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    /// Where the history of a made-up Maccy is. Without it, this Mac has no Maccy.
    /// How the last import went.
    static IMPORTED: Cell<Option<maccy::Outcome>> = const { Cell::new(None) };
    static MACCY: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// The drag that began last, if nobody has looked at it yet.
    static HAND: RefCell<Option<Retained<Hand>>> = const { RefCell::new(None) };
}

macro_rules! check {
    ($what:expr, $ok:expr) => {{
        let ok = $ok;
        println!("{} {}", if ok { "ok  " } else { "FAIL" }, $what);
        if !ok {
            FAILED.with(|f| f.set(f.get() + 1));
        }
    }};
}

/// Shows a window behind the desktop picture and without the keyboard, so that
/// people can keep working while the tests run. It is drawn all the same, which
/// memory figures and screenshots need. False when windows are to be seen.
pub fn hide(window: &NSWindow) -> bool {
    const DESKTOP: i32 = 2;
    /// The picture itself is a couple of levels below the one named after it.
    const BELOW_PICTURE: isize = 10;
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGWindowLevelForKey(key: i32) -> i32;
    }
    let hidden = HIDDEN.with(Cell::get);
    if hidden {
        // SAFETY: looks up a constant.
        window.setLevel(unsafe { CGWindowLevelForKey(DESKTOP) } as isize - BELOW_PICTURE);
        window.setIgnoresMouseEvents(true);
        window.orderFrontRegardless();
    }
    hidden
}

/// Makes macOS refuse what is put on the pasteboard, as it may do.
pub fn refuses() -> bool {
    let times = REFUSES.get();
    REFUSES.set(times.saturating_sub(1));
    times > 0
}

/// What macOS fails to say of the copies: one of the questions, and about which item.
static UNSEEN: Mutex<Option<(&str, isize)>> = Mutex::new(None);

pub fn fails_to_look(what: &str, nth: isize) -> bool {
    UNSEEN.lock().is_ok_and(|u| *u == Some((what, nth)))
}

/// The copy with this change count is not ready until the test says so.
static HELD: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub fn hold_back(count: isize) {
    while HELD.load(Relaxed) == count {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// How many steps of an import may go on, or it would be over before anyone looks.
static STEPS: AtomicU32 = AtomicU32::new(u32::MAX);

/// How many were ready.
static GIVEN: AtomicU32 = AtomicU32::new(0);

pub fn imported(outcome: maccy::Outcome) {
    IMPORTED.set(Some(outcome));
}

pub fn hold_import() {
    GIVEN.fetch_add(1, Relaxed);
    while STEPS.load(Relaxed) == 0 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if STEPS.load(Relaxed) != u32::MAX {
        STEPS.fetch_sub(1, Relaxed);
    }
}

pub fn storing() {
    if let Some(happens) = STORING.take() {
        happens();
    }
}

pub fn maccy_history() -> Option<PathBuf> {
    MACCY.with_borrow(Clone::clone)
}

pub fn patience() -> f64 {
    PATIENCE.get()
}

pub fn passing() -> f64 {
    PASSING.get()
}

pub fn alerted(title: &str) {
    ALERTS.with_borrow_mut(|a| a.push(title.into()));
}

pub fn settings_in_use() -> bool {
    IN_USE.get()
}

pub fn in_front() -> Option<i32> {
    FRONT.get()
}

/// In place of pressing ⌘V.
pub fn pressed_paste() {
    PRESSED.set(PRESSED.get() + 1);
}

/// In place of quitting for good.
pub fn has_quit() {
    QUIT.set(true);
    TOO_SOON.set(app().is_pasting());
    app().start_afresh();
}

pub fn wants_motion() -> bool {
    MOTION.get()
}

/// More arguments for a process that shares something. Without them it would show the
/// menu and wait for someone to choose.
pub fn rehearsal() -> [String; 2] {
    let (flag, seconds) = REHEARSAL.get();
    [flag.into(), seconds.to_string()]
}

pub fn run(mtm: MainThreadMarker) {
    let args: Vec<String> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let (memory, keys, share) = (has("--memory"), has("--keys"), has("--share-menu"));
    HIDDEN.with(|h| h.set(!keys && !share && !has("--demo") && !has("--listing") && !has("--visible")));
    let ns = NSApplication::sharedApplication(mtm);
    if has("--target") {
        return target(mtm);
    }
    if let Some(at) = args.iter().position(|a| a == GIVER) {
        return give(mtm, &args[at + 1..]);
    }
    if has("--login") {
        return login_item(args.last().expect("what to do"));
    }
    // An app with windows can end up in front without asking. Hidden, it would
    // take the keyboard from whoever is typing, so macOS is told never to allow it.
    ns.setActivationPolicy(if HIDDEN.with(Cell::get) {
        NSApplicationActivationPolicy::Prohibited
    } else {
        NSApplicationActivationPolicy::Accessory
    });
    ns.finishLaunching();

    let dir = std::env::temp_dir().join(format!("copylatch-self-test-{}", std::process::id()));
    // Named after the process: "unique" names collide when tests run in parallel.
    let board =
        NSPasteboard::pasteboardWithName(&NSString::from_str(&format!("copylatch-self-test-{}", std::process::id())));
    App::start(mtm, dir.clone(), board.clone(), keys).expect("the app starts");
    let shots = args.last().filter(|a| !a.starts_with("--")).map(PathBuf::from);
    if let Some(shots) = &shots {
        std::fs::create_dir_all(shots).expect("screenshot folder");
    }
    if memory {
        if has("--import") {
            measure_import(mtm, &board, &dir);
        } else if !has("--large") {
            measure(mtm, &board);
            measure_reading(mtm, &board);
            measure_import(mtm, &board, &dir);
        }
        if !has("--import") {
            measure_large(mtm, &board);
        }
    } else if has("--demo") {
        crate::demo::record(mtm, &board, Path::new(args.last().expect("folder")));
    } else if has("--listing") {
        crate::demo::listing(mtm, &board, Path::new(args.last().expect("folder")));
    } else if keys {
        real_keys(mtm, &board);
    } else if share {
        share_menu(mtm, &board);
    } else if has("--languages") {
        languages(mtm, &dir, shots.as_deref());
    } else {
        let steps: &[(&str, &dyn Fn())] = &[
            ("behaviour", &|| behaviour(mtm, &board, &dir)),
            ("welcoming", &|| welcoming(mtm, &board)),
            ("importing", &|| importing(mtm, &board, &dir, shots.as_deref())),
            ("confirming", &|| confirming(mtm, &board)),
            ("notifying", &|| notifying(mtm, &board)),
            ("menu_bar", &|| menu_bar(mtm, &board, shots.as_deref())),
            ("odd_copies", &|| odd_copies(mtm, &board)),
            ("slow_apps", &|| slow_apps(mtm, &board)),
            ("pausing", &|| pausing(mtm, &board)),
            ("skipping", &|| skipping(mtm, &board)),
            ("ordering", &|| by_hand(|| ordering(mtm, &board, &dir))),
            ("other_keyboards", &|| other_keyboards(mtm, &board)),
            ("updates", &|| updates(mtm, &dir)),
            ("menus", &|| menus(mtm)),
            ("sharing", &|| sharing(mtm, &board, &dir)),
            ("replacing", &|| replacing(&dir)),
            ("downloading", &|| downloading(mtm, &dir)),
            ("old_name", &|| old_name(&dir)),
            ("pictures", &|| pictures(mtm, &board, &dir)),
            ("pointing", &|| pointing(mtm, &board)),
            ("previewing", &|| previewing(mtm, &board)),
            ("reading", &|| reading(mtm, &board)),
            ("arranging", &|| arranging(mtm, &board)),
            ("selecting", &|| selecting(mtm, &board)),
            ("editing", &|| editing(mtm, &board)),
            ("writing", &|| writing(mtm, &board, &dir)),
            ("dates", &|| dates(mtm, &dir)),
            ("in_the_search", &|| in_the_search(mtm, &board)),
            ("naming", &|| naming(mtm, &board)),
            ("choosing", &|| choosing(mtm, &board, &dir)),
            ("undoing", &|| undoing(mtm, &board, &dir)),
            ("failing", &|| failing(mtm, &board, &dir)),
            ("leaving", &|| leaving(mtm, &board)),
            ("aiming", &|| aiming(mtm, &board)),
            ("deleting", &|| deleting(mtm, &board)),
            ("steering", &|| steering(mtm, &board)),
            ("in_turn", &|| in_turn(mtm, &board, &dir)),
            ("commands", &|| commands(mtm, &board)),
            ("holding", &|| holding(mtm, &board)),
            ("buttons", &|| buttons(mtm)),
            ("looks", &|| looks(mtm, &board)),
            ("contrasts", &|| contrasts(mtm, &board)),
            ("recoloring", &|| recoloring(mtm, &board)),
            ("aligning", &|| aligning(mtm, &board)),
            ("grouping", &|| grouping(mtm, &board, &dir)),
            ("folding", &|| folding(mtm, &board, shots.as_deref())),
            ("gliding", &|| gliding(mtm, &board)),
            ("moving", &|| moving(mtm, &dir)),
            ("colors", &|| colors(mtm, &board)),
            ("marking", &|| marking(mtm, &board)),
            ("speaking", &|| speaking(mtm, &board, &dir)),
            ("exploring", &|| exploring(mtm, &board)),
            ("telling", &|| telling(mtm, &board)),
            ("names", &|| names(mtm, &board)),
            ("settings_pages", &|| settings_pages(mtm)),
            ("screenshots", &|| shots.iter().for_each(|dir| screenshots(mtm, &board, dir))),
            ("giving_back", &|| giving_back(mtm)),
            ("being_alone", &|| being_alone(mtm, &dir)),
            ("hiding", &|| hiding(mtm, &board, &dir, shots.as_deref())),
            ("clearing", &|| clearing(mtm, &board, &dir)),
            ("recovering", &|| recovering(mtm, &board, &dir)),
            // The last one: it takes the history away.
            ("uninstalling", &|| uninstalling(mtm, &board, &dir)),
        ];
        // `--only editing,naming` runs those and nothing else. `--from` begins at a step and
        // `--until` ends before one, so that two Macs can share all of them.
        let given = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
        let place = |name: &str| {
            steps.iter().position(|(n, _)| *n == name).unwrap_or_else(|| {
                println!("there is no step called {name}");
                std::process::exit(2);
            })
        };
        let only: Option<Vec<usize>> = given("--only").map(|names| names.split(',').map(place).collect());
        let (from, until) =
            (given("--from").map_or(0, |n| place(n)), given("--until").map_or(steps.len(), |n| place(n)));
        for (i, (_, step)) in steps.iter().enumerate().take(until).skip(from) {
            if only.as_ref().is_none_or(|o| o.contains(&i)) {
                step();
            }
        }
    }
    // SAFETY: gives the private pasteboard back to the system.
    let _: () = unsafe { msg_send![&*board, releaseGlobally] };
    let _ = std::fs::remove_dir_all(&dir);
    let failed = FAILED.with(Cell::get);
    println!("{}", if failed == 0 { "all good".to_string() } else { format!("{failed} failed") });
    std::process::exit(i32::from(failed > 0));
}

// MARK: Helpers

/// Lets the app live for a while, handling events as usual. On a busy Mac a single event can
/// take all that time, so what was to happen in the meantime gets its turns all the same.
pub fn spin(mtm: MainThreadMarker, seconds: f64) {
    const TURN: f64 = 0.01;
    let ns = NSApplication::sharedApplication(mtm);
    let start = std::time::Instant::now();
    let mut turns = (seconds / TURN).ceil().min(4.0) as i32;
    while start.elapsed().as_secs_f64() < seconds || turns > 0 && start.elapsed().as_secs_f64() < seconds + 0.4 {
        autoreleasepool(|_| {
            let until = NSDate::dateWithTimeIntervalSinceNow(TURN);
            // SAFETY: standard manual event loop.
            let mode = unsafe { NSDefaultRunLoopMode };
            match ns.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&until), mode, true) {
                Some(e) => ns.sendEvent(&e),
                None => turns -= 1,
            }
        });
    }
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

fn origin(name: &str) -> Origin {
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

type Item<'a> = &'a [(&'a str, &'a [u8])];

/// What another app does when the user copies.
pub fn copy(mtm: MainThreadMarker, board: &NSPasteboard, from: &str, items: &[Item]) {
    // Two copies in the same millisecond would have no order.
    std::thread::sleep(std::time::Duration::from_millis(2));
    // The run loop drains a pool after every event. Do the same here.
    autoreleasepool(|_| write_items(board, items));
    look_at_board(mtm, from);
}

/// Looks at the pasteboard, as the timer does, and waits for what is there to be stored.
fn look_at_board(mtm: MainThreadMarker, from: &str) {
    autoreleasepool(|_| app().check_pasteboard(origin(from)));
    for _ in 0..500 {
        if app().pending() == 0 {
            break;
        }
        spin(mtm, 0.01);
    }
}

fn write_items(board: &NSPasteboard, items: &[Item]) {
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
fn titles(q: &str) -> Vec<String> {
    let (store, deleted) = (app().store(), app().deleted());
    let rows = store.rows(&Query::parse(q), None).expect("rows");
    rows.iter()
        .filter(|r| !deleted.contains(&r.id))
        .map(|r| store.clip(r.id).expect("clip").expect("exists").title)
        .collect()
}

/// Presses a key in the panel, through the same path as the real keyboard.
pub fn press(mtm: MainThreadMarker, code: u16, chars: &str, flags: NSEventModifierFlags) {
    keyboard(mtm, NSEventType::KeyDown, code, chars, flags, false);
}

fn press_in(mtm: MainThreadMarker, window: Retained<NSWindow>, code: u16, chars: &str, flags: NSEventModifierFlags) {
    let event = key_event(&window, code, chars, flags, false);
    send(mtm, window, event);
}

/// The same key, still down.
fn repeat_in(mtm: MainThreadMarker, window: Retained<NSWindow>, code: u16, chars: &str, flags: NSEventModifierFlags) {
    let event = key_event(&window, code, chars, flags, true);
    send(mtm, window, event);
}

/// The same, for whatever else a keyboard says.
fn keyboard(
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
fn keyboard_at(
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

fn send(mtm: MainThreadMarker, window: Retained<NSWindow>, event: Option<Retained<NSEvent>>) {
    if let Some(e) = event {
        autoreleasepool(|_| window.sendEvent(&e));
    }
    drop(window);
    spin(mtm, 0.02);
}

fn key_event(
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
pub fn painting(width: isize, height: isize, seed: u32, kind: NSBitmapImageFileType) -> Vec<u8> {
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
fn written(width: isize, height: isize, size: f64, paper: Option<&NSColor>, ink: &NSColor, lines: &[&str]) -> Vec<u8> {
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

// MARK: Behaviour

fn behaviour(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let none = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let shift = NSEventModifierFlags::Shift;
    let mode = std::fs::metadata(dir).expect("folder").permissions().mode() & 0o777;
    check!("history folder is private", mode == 0o700);

    copy(mtm, board, "Notes", &[&[(uti::TEXT, "Prima nota".as_bytes())]]);
    check!("text is stored", titles("") == ["Prima nota"]);
    check!("source app is searchable", titles("app:notes").len() == 1 && titles("app:mail").is_empty());

    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"hunter2"), ("org.nspasteboard.ConcealedType", b"")]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"temp"), ("org.nspasteboard.TransientType", b"")]]);
    check!("private content is not stored", titles("").len() == 1);

    app().apply(Settings { ignored_apps: vec!["com.apple.mail".into()], ..app().settings() });
    copy(mtm, board, "Mail", &[&[(uti::TEXT, b"dalla posta")]]);
    check!("ignored app is not stored", titles("").len() == 1);

    pause(true);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"in pausa")]]);
    pause(false);
    look_at_board(mtm, "Notes");
    check!("nothing is stored while paused, nor right after", titles("").len() == 1);

    let tiff = painting(1600, 1000, 1, NSBitmapImageFileType::TIFF);
    copy(mtm, board, "Safari", &[&[(uti::TIFF, &tiff), (uti::CHROMIUM_SOURCE, b"https://example.com/foto")]]);
    let image = app().store().rows(&Query::default(), Some(Kind::Image)).expect("rows");
    check!("image is stored", image.len() == 1);
    if let Some(r) = image.first() {
        let clip = app().store().clip(r.id).expect("clip").expect("exists");
        let data = app().store().image(r.id).expect("image").expect("exists");
        check!("image size is right", clip.size == Some((1600, 1000)));
        check!("TIFF is compressed to PNG", data.uti == uti::PNG && data.data.len() * 10 < tiff.len());
        check!("source page is kept", clip.source_url.as_deref() == Some("https://example.com/foto"));
        check!("thumbnail is made", app().store().thumbnail(r.id).expect("thumb").is_some_and(|t| t.len() < 40_000));
        let files = app().image_files(r.id, 0);
        let same = |f: &PathBuf| std::fs::read(f).is_ok_and(|d| d == data.data);
        check!("dragged image becomes a file", files.len() == 1 && files.iter().all(same));
    }

    let urls: Vec<String> = ["uno.pdf", "due file.txt"]
        .iter()
        .map(|n| {
            let path = dir.join(n);
            std::fs::write(&path, n).expect("sample file");
            format!("file://{}", path.display()).replace(' ', "%20")
        })
        .collect();
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, urls[0].as_bytes())], &[(uti::FILE_URL, urls[1].as_bytes())]]);
    check!("files are stored together", titles("tipo:file") == ["uno.pdf, due file.txt"]);

    let html = b"<b>Testo</b> ricco";
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"Testo ricco"), (uti::HTML, html)]]);

    // Panel and keyboard.
    app().open_panel(false);
    spin(mtm, 0.3);
    check!("panel shows every clip", app().with_panel(|p| p.count()) == Some(4));
    app().with_panel(|p| p.select_first());
    check!("preview is shown", preview(mtm).is_some());
    let first = app().with_panel(|p| p.selected()).flatten();
    press(mtm, 125, "\u{F701}", none);
    let second = app().with_panel(|p| p.selected()).flatten();
    check!("arrow moves the selection", first.is_some() && second.is_some() && first != second);
    press(mtm, 126, "\u{F700}", none);
    press(mtm, 126, "\u{F700}", none);
    let last = app().with_panel(|p| p.selected()).flatten();
    press(mtm, 125, "\u{F701}", none);
    check!("selection wraps around", last != first && app().with_panel(|p| p.selected()).flatten() == first);

    app().with_panel(|p| p.type_text("prima"));
    check!("search filters the list", app().with_panel(|p| p.count()) == Some(1));
    press(mtm, 53, "\u{1b}", none);
    check!("escape clears the search first", app().with_panel(|p| p.count()) == Some(4));
    press(mtm, 48, "\t", none);
    check!("tab moves to the text filter", app().with_panel(|p| p.count()) == Some(2));
    press(mtm, 48, "\t", shift);
    // Whoever runs the tests may move the mouse over the panel.
    let before = app().with_panel(|p| p.selected());
    app().with_panel(|p| (0..8).for_each(|row| p.hover(row)));
    check!("the real pointer does not disturb the tests", app().with_panel(|p| p.selected()) == before);

    press(mtm, 36, "\r", none);
    spin(mtm, 0.1);
    check!("by default choosing only copies", app().with_panel(|_| ()).is_none() && app().times_pasted() == 0);
    app().apply(Settings { paste_directly: true, ..app().settings() });
    app().open_panel(false);
    spin(mtm, 0.1);

    press(mtm, 36, "\r", shift);
    spin(mtm, 0.1);
    let types: Vec<String> = board.types().map(|t| t.iter().map(|t| t.to_string()).collect()).unwrap_or_default();
    check!(
        "shift-return copies plain text only",
        types.iter().any(|t| t == uti::TEXT) && !types.iter().any(|t| t == uti::HTML)
    );
    check!("choosing closes the panel and pastes", app().with_panel(|_| ()).is_none() && app().times_pasted() == 1);
    look_at_board(mtm, "Notes");
    check!("our own copy is not stored again", titles("").len() == 4);

    app().open_panel(false);
    spin(mtm, 0.1);
    press(mtm, 36, "\r", none);
    let rich = board.dataForType(&NSString::from_str(uti::HTML)).map(|d| d.to_vec());
    check!("return keeps the formatting", rich.as_deref() == Some(&html[..]));

    app().open_panel(false);
    spin(mtm, 0.1);
    press(mtm, 21, "4", command);
    let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    check!("command-4 uses the fourth clip", text.as_deref() == Some("Prima nota"));
    check!("a used clip moves to the top", titles("").first().map(String::as_str) == Some("Prima nota"));

    app().open_panel(false);
    spin(mtm, 0.1);
    app().with_panel(|p| p.select_first());
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 35, "p", command);
    let pinned =
        |q: &str| app().store().rows(&Query::parse(q), None).expect("rows").iter().filter(|r| r.pinned).count();
    check!("command-P pins", pinned("") == 1 && titles("")[0] == "Testo ricco");
    press(mtm, 35, "p", command);
    check!("and unpins", pinned("") == 0);
    let before = titles("").len();
    press(mtm, 51, "\u{7f}", command);
    check!("command-delete removes the clip", titles("").len() == before - 1 && titles("ricco").is_empty());
    check!("another clip is selected", app().with_panel(|p| p.selected()).flatten().is_some());
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"arrivata adesso")]]);
    check!("an open panel updates itself", app().with_panel(|p| p.count()) == Some(before));
    press(mtm, 53, "\u{1b}", none);
    check!("escape closes", app().with_panel(|_| ()).is_none());

    let files = app().store().rows(&Query::default(), Some(Kind::File)).expect("rows")[0].id;
    app().use_clip(files, false, true);
    let back: Vec<String> = board
        .pasteboardItems()
        .map(|i| {
            i.iter()
                .filter_map(|i| i.stringForType(&NSString::from_str(uti::FILE_URL)))
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    check!("all the files are pasted back", back == urls);

    let before = titles("").len();
    app().apply(Settings { max_mb: 1, text_days: 1, ..app().settings() });
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(300, 200, 9, NSBitmapImageFileType::PNG))]]);
    check!("changing a limit deletes nothing right away", titles("").len() == before + 1);

    app().open_settings();
    for tab in 0..4 {
        if let Some(p) = app().prefs() {
            p.select_tab(tab);
        }
        spin(mtm, 0.1);
    }
    check!("settings open", app().prefs().is_some_and(|p| p.window().isVisible()));
    if let Some(p) = app().prefs() {
        p.click_allow();
    }
    check!("the button asks for the permission to paste", app().permission_requests() == 1);
    if let Some(p) = app().prefs() {
        p.select_tab(0);
        let height = |on: bool| {
            app().apply(Settings { paste_directly: on, ..app().settings() });
            p.refresh();
            spin(mtm, 0.5);
            p.window().frame().size.height
        };
        let (on, off) = (height(true), height(false));
        check!(format!("the permission appears only when pasting is on ({on}, {off})"), on > off + 15.0);
    }
    if let Some(p) = app().prefs() {
        sounds(&p);
        p.window().close();
    }
    spin(mtm, 0.1);
    check!("settings are freed when closed", app().prefs().is_none());
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and SlowApp has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchSlowApp"]
    /// Hands over a password when asked, and only then says that it is one: with the
    /// marker for a text, with the address of the page for HTML. Asked for an address, it
    /// gives nothing. For RTF, another copy takes the place of its own.
    struct SlowApp;

    unsafe impl NSObjectProtocol for SlowApp {}

    unsafe impl NSPasteboardItemDataProvider for SlowApp {
        #[unsafe(method(pasteboard:item:provideDataForType:))]
        fn provide(&self, board: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSString) {
            let (marker, data) = match kind.to_string().as_str() {
                uti::CHROMIUM_SOURCE => return,
                uti::HTML => (uti::CHROMIUM_SOURCE, PASSWORD_PAGE),
                _ => ("org.nspasteboard.ConcealedType", &b""[..]),
            };
            item.setData_forType(&NSData::with_bytes(b"hunter3"), kind);
            if kind.to_string() == uti::RTF {
                return write_items(board.expect("a pasteboard"), &[&[(uti::TEXT, b"arrivata dopo")]]);
            }
            if let Some(b) = board {
                b.setData_forType(Some(&NSData::with_bytes(data)), &NSString::from_str(marker));
            }
        }
    }
);

/// The window of an extension that keeps passwords, 1Password.
const PASSWORD_PAGE: &[u8] = b"chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa/popup/index.html";

/// Copies made of several steps or several things.
fn odd_copies(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    let kinds = |id: i64| -> Vec<(u32, String)> {
        app().store().representations(id).expect("contents").into_iter().map(|r| (r.item, r.uti)).collect()
    };
    let newest = || app().store().rows(&Query::default(), None).expect("rows").first().map(|r| r.id);

    // Only the first step changes the count of the pasteboard.
    board.clearContents();
    look_at_board(mtm, "Notes");
    board.setString_forType(ns_string!("in due tempi"), &NSString::from_str(uti::TEXT));
    look_at_board(mtm, "Notes");
    check!("a copy still being written is not missed", titles("") == ["in due tempi"]);
    board.clearContents();
    pause(true);
    board.setString_forType(ns_string!("in pausa"), &NSString::from_str(uti::TEXT));
    look_at_board(mtm, "Notes");
    pause(false);
    look_at_board(mtm, "Notes");
    check!("unless Copylatch is paused", titles("pausa").is_empty());

    // SAFETY: plain initializer.
    let slow: Retained<SlowApp> = unsafe { msg_send![SlowApp::alloc(mtm), init] };
    let promise = |kinds: &[&str], given: Item| {
        let item = NSPasteboardItem::new();
        let kinds: Vec<_> = kinds.iter().map(|k| NSString::from_str(k)).collect();
        item.setDataProvider_forTypes(
            objc2::runtime::ProtocolObject::from_ref(&*slow),
            &NSArray::from_retained_slice(&kinds),
        );
        for (kind, data) in given {
            item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind));
        }
        board.clearContents();
        board.writeObjects(&NSArray::from_retained_slice(&[objc2::runtime::ProtocolObject::from_retained(item)]));
        look_at_board(mtm, "Safari");
    };
    promise(&[uti::TEXT], &[]);
    let read = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    check!("the slow app was asked", read.as_deref() == Some("hunter3"));
    check!("content found to be private while reading is not stored", titles("hunter3").is_empty());
    promise(&[uti::HTML], &[]);
    check!("nor is one whose page is found then to keep passwords", titles("hunter3").is_empty());
    promise(&[uti::TEXT, uti::CHROMIUM_SOURCE], &[]);
    let asked = crate::pasteboard::types(board).iter().any(|t| t == "org.nspasteboard.ConcealedType");
    check!("with an address that never comes, the contents are not even asked for", !asked);

    let before = titles("").len();
    promise(&[uti::RTF], &[(uti::TEXT, b"arrivata prima")]);
    check!("a copy replaced while it is read is thrown away", titles("").len() == before);
    look_at_board(mtm, "Notes");
    check!("and the one that took its place is stored", titles("")[0] == "arrivata dopo");

    let page = |url: &'static [u8]| (uti::CHROMIUM_SOURCE, url);
    copy(mtm, board, "Chrome", &[&[(uti::TEXT, b"hunter4"), page(PASSWORD_PAGE)]]);
    copy(mtm, board, "Chrome", &[&[(uti::TEXT, b"hunter4")], &[(uti::TEXT, b"hunter5"), page(PASSWORD_PAGE)]]);
    check!("a password copied from an extension is not stored", titles("hunter").is_empty());
    let other = page(b"chrome-extension://abcdefghijklmnopabcdefghijklmnop/index.html");
    copy(mtm, board, "Chrome", &[&[(uti::TEXT, b"da un'altra estensione"), other]]);
    check!("what other extensions copy is", titles("estensione").len() == 1);

    // Two pixels that macOS can read, but not in a format that is copied.
    let mut bmp = b"BM\x3e\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x02\0\0\0\x01\0\0\0\x01\0\x18\0".to_vec();
    bmp.resize(62, 0);
    let before = titles("").len();
    copy(mtm, board, "Preview", &[&[(uti::PNG, &bmp)]]);
    check!("an image that is not what it says is not stored", titles("").len() == before);
    copy(mtm, board, "Preview", &[&[(uti::PNG, &bmp), (uti::TEXT, b"https://example.com/finta")]]);
    let id = newest().expect("a clip");
    check!("and what comes with it is", titles("finta").len() == 1 && kinds(id) == [(0, uti::TEXT.to_string())]);
    let good = painting(64, 64, 5, NSBitmapImageFileType::TIFF);
    copy(mtm, board, "Preview", &[&[(uti::PNG, &bmp), (uti::TIFF, &good)]]);
    let image = app().store().image(newest().expect("a clip")).expect("image");
    check!("a good format next to a false one is used", image.is_some_and(|i| i.data.starts_with(b"\x89PNG")));
    let huge = crate::images::huge_tiff();
    copy(mtm, board, "Preview", &[&[(uti::TIFF, &huge)]]);
    let id = newest().expect("a clip");
    let same = app().store().image(id).expect("image").is_some_and(|r| r.uti == uti::TIFF && r.data == huge);
    check!("a huge TIFF is kept as it is", same && app().store().thumbnail(id).expect("thumb").is_none());
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    check!("and has a preview without the picture", preview(mtm).is_some());
    app().close_panel();
    spin(mtm, 0.05);

    let [one, two] = [1, 2].map(|seed| painting(300, 200, seed, NSBitmapImageFileType::TIFF));
    copy(mtm, board, "Preview", &[&[(uti::TIFF, &one)], &[(uti::TIFF, &two)]]);
    let both = newest().expect("a clip");
    let png = |item| (item, uti::PNG.to_string());
    check!("two pictures are kept, both compressed", kinds(both) == [png(0), png(1)]);
    app().use_clip(both, false, false);
    check!("and pasted back", board.pasteboardItems().is_some_and(|i| i.len() == 2));
    copy(mtm, board, "Preview", &[&[(uti::TIFF, &one)]]);
    check!("the first one alone is another clip", newest() != Some(both));

    let id = newest().expect("a clip");
    let files: Vec<PathBuf> = [both, id].iter().flat_map(|id| app().image_files(*id, 0)).collect();
    let names: Vec<_> = files.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy()).collect();
    let dated = |n: &str| n.starts_with(&format!("{} 20", tr().image));
    check!("dragged pictures are named after the date", names.len() == 3 && names.iter().all(|n| dated(n)));
    check!("and the second of a clip has a number", names[1].ends_with(" 2.png") && !names[2].ends_with(" 2.png"));
    let here = || files.iter().map(|f| f.exists()).collect::<Vec<_>>();
    app().delete(&[id]);
    check!("deleting a clip deletes its file too", here() == [true, true, false]);
    app().clear();
    check!("and so does clearing the history", titles("").is_empty() && here() == [false; 3]);

    // A row of the list can only give one thing: the others join it when the drag begins.
    let files = ["file:///tmp/uno.pdf", "file:///tmp/Cartella/", "file:///tmp/Makefile"];
    let items = files.map(|f| [(uti::FILE_URL, f.as_bytes())]);
    copy(mtm, board, "Finder", &items.each_ref().map(|i| &i[..]));
    copy(mtm, board, "Preview", &[&[(uti::TIFF, &one)], &[(uti::TIFF, &two)]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"una")], &[(uti::TEXT, b"due")]]);
    app().open_panel(false);
    let dragged =
        |row| app().with_panel(|p| p.drag(row, board)).map(|()| board.pasteboardItems().map_or(0, |i| i.len()));
    check!(
        "dragging a text gives its text",
        dragged(1) == Some(1) && {
            board.stringForType(&NSString::from_str(uti::TEXT)).is_some_and(|s| s.to_string() == "una\ndue")
        }
    );
    check!("dragging two pictures gives two files", dragged(2) == Some(2));
    check!(
        "dragging three files gives them all",
        dragged(3) == Some(3) && {
            let items = board.pasteboardItems().expect("items");
            let urls = items.iter().filter_map(|i| i.stringForType(&NSString::from_str(uti::FILE_URL)));
            urls.map(|u| u.to_string()).eq(files)
        }
    );
    check!("and a title gives nothing", dragged(0) == Some(0));
    app().close_panel();
    spin(mtm, 0.05);
}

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
struct OtherApp(std::process::Child);

const GIVER: &str = "--giver";

impl OtherApp {
    /// `promised` comes after so many seconds. What it is made of depends on `kind`.
    fn copies(board: &NSPasteboard, kind: &str, seconds: f64, text: &str) -> OtherApp {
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
fn give(mtm: MainThreadMarker, args: &[String]) {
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

/// Apps that take their time to hand over what they have copied, or never do.
fn slow_apps(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let text = |s: &str| copy_only(board, &[&[(uti::TEXT, s.as_bytes())]]);
    let look = || autoreleasepool(|_| app().check_pasteboard(origin("Excel")));
    // Time for the thread to do all it can: to answer, or to ask an app that is slow.
    let answered = || {
        look();
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    // As the timer does, until something happens.
    let soon = |what: &dyn Fn() -> bool| {
        (0..200).any(|_| {
            look();
            what() || {
                spin(mtm, 0.05);
                false
            }
        })
    };
    let late = || app().troubles().has(Trouble::Late);
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    let quiet = || soon(&|| app().pending() == 0);
    text("prima");
    check!("a copy is stored by itself", soon(&|| titles("") == ["prima"]));

    PATIENCE.set(0.5);
    let beeps = app().beeps();
    let slow = OtherApp::copies(board, "text", 3.0, "lenta");
    let start = std::time::Instant::now();
    look();
    app().open_panel(false);
    let took = start.elapsed().as_secs_f64();
    let open = app().with_panel(|_| ()).is_some() && app().pending() == 1;
    check!(format!("an app that takes 3 s does not stop the panel, which opened in {:.0} ms", took * 1000.0), {
        open && took < 2.0 && titles("") == ["prima"]
    });
    check!("nothing is said at once", !late() && footer() != tr().copy_not_saved);
    check!("then that the copy was not saved", soon(&late) && footer() == tr().copy_not_saved);
    check!("in the tip too, without a warning or a sound", {
        app().tip().contains(tr().copy_not_saved) && app().icon() != MenuIcon::NotSaved && app().beeps() == beeps
    });
    check!("when it comes it is stored", soon(&|| titles("") == ["lenta", "prima"]));
    check!("and nothing is said any more", !late() && footer() != tr().copy_not_saved && quiet());
    app().close_panel();
    spin(mtm, 0.05);
    drop(slow);

    let mut stuck = vec![OtherApp::copies(board, "text", 1000.0, "mai")];
    answered();
    text("dopo");
    check!(
        "another copy does not wait for an app that hangs",
        soon(&|| titles("")[0] == "dopo") && app().pending() == 1
    );
    for _ in 0..3 {
        stuck.push(OtherApp::copies(board, "text", 1000.0, "mai"));
        answered();
    }
    check!("up to four of them are waited for", app().waiting() == 4 && !late());
    text("quinta");
    look();
    check!("with those, the next copy is not saved, and one can tell", late() && app().waiting() == 4);
    stuck.clear();
    check!("once they have quit nobody waits for them", wait_long(mtm, &|| app().pending() == 0));
    text("sesta");
    check!("and copies are saved again", soon(&|| titles("")[0] == "sesta") && !late());

    let page = OtherApp::copies(board, "page", 1.5, std::str::from_utf8(PASSWORD_PAGE).expect("an address"));
    let said = Cell::new(false);
    let read = soon(&|| {
        said.set(said.get() || late());
        app().pending() == 0
    });
    check!("of what may be a password nothing is said, nor stored", read && !said.get() && titles("hunter").is_empty());
    drop(page);

    let slow = OtherApp::copies(board, "text", 1.0, "cancellata");
    look();
    app().clear();
    check!("what was being read when the history was cleared is not stored", quiet() && titles("").is_empty());
    drop(slow);

    // "Skip the next copy", with a text that one has to read to know whether it is empty.
    let skip = || app().pause_until(Settings::UNTIL_NEXT_COPY);
    PATIENCE.set(3.0);
    text("da saltare");
    skip();
    text("da saltare davvero");
    look();
    text("da salvare");
    look();
    check!(
        "the copy after the one left out is not lost",
        soon(&|| !app().paused() && app().pending() == 0) && {
            // Whether the first one was read before the second took its place is a matter of luck.
            titles("").is_empty() || titles("") == ["da salvare"]
        }
    );
    PATIENCE.set(0.5);
    skip();
    let slow = OtherApp::copies(board, "text", 1.0, "da saltare piano");
    look();
    app().clear();
    check!("also a slow one, and after the history was cleared", soon(&|| !app().paused()) && titles("").is_empty());
    drop(slow);
    skip();
    let slow = OtherApp::copies(board, "text", 1000.0, "mai");
    look();
    check!("without an answer the pause goes on", app().paused() && app().pending() == 1);
    text("segreto");
    look();
    check!("and the next copy waits", app().paused() && titles("segreto").is_empty());
    check!("then it is the one left out", soon(&|| !app().paused()) && titles("segreto").is_empty());
    text("ultima");
    check!("and the one after it is stored", soon(&|| titles("") == ["ultima"]) && titles("segreto").is_empty());
    drop(slow);
    check!("nobody waits any more", wait_long(mtm, &|| app().pending() == 0));
    PATIENCE.set(3.0);

    skip();
    let program = OtherApp::copies(board, "passing", 0.0, "di passaggio");
    look();
    check!("a text that turns out to be there for a moment does not end the pause", quiet() && app().paused());
    drop(program);
    text("segreto");
    check!("the next one is still left out", soon(&|| !app().paused()) && titles("segreto").is_empty());
    check!("nobody is left", quiet());

    let add = |kind: &str, data: &[u8]| {
        board.setData_forType(Some(&NSData::with_bytes(data)), &NSString::from_str(kind));
    };
    skip();
    text("di passaggio");
    answered();
    add("org.nspasteboard.TransientType", b"");
    check!("not even when it says so after the last look", quiet() && app().paused());
    pause(false);

    text("hunter7");
    answered();
    add(uti::CHROMIUM_SOURCE, PASSWORD_PAGE);
    check!("nor is a password stored if its page comes after the last look", quiet() && titles("hunter").is_empty());
    text("da una pagina");
    answered();
    add(uti::CHROMIUM_SOURCE, b"https://example.com/tardi");
    let newest = || app().store().rows(&Query::default(), None).expect("rows").first().map(|r| r.id);
    let page = |id: i64| app().store().clip(id).expect("clip").and_then(|c| c.source_url);
    check!(
        "an ordinary page is, with its address",
        quiet() && titles("pagina") == ["da una pagina"] && {
            newest().and_then(page).as_deref() == Some("https://example.com/tardi")
        }
    );

    for unseen in [("count", 0), ("item", 2), ("formats", 2), ("flags", 2)] {
        *UNSEEN.lock().expect("a lock") = Some(unseen);
        copy_only(board, &[&[(uti::TEXT, b"meta visibile")], &[(uti::TEXT, b"meta nascosta")]]);
        look();
        let read = quiet();
        *UNSEEN.lock().expect("a lock") = None;
        check!(format!("a copy that cannot be looked at whole is not stored: {}", unseen.0), {
            read && titles("meta").is_empty()
        });
    }

    // While one is being stored, somebody copies in an app to be ignored, now in front.
    app().apply(Settings { ignored_apps: vec!["com.apple.mail".into()], ..app().settings() });
    text("lunga da scrivere");
    answered();
    let other = app().board().retain();
    STORING.set(Some(Box::new(move || write_items(&other, &[&[(uti::TEXT, b"riservata")]]))));
    look();
    check!("a copy is stored while another one comes", titles("")[0] == "lunga da scrivere");
    autoreleasepool(|_| app().check_pasteboard(origin("Mail")));
    check!("which belongs to the app that is there then", quiet() && titles("riservata").is_empty());

    text("da riusare");
    let id = soon(&|| titles("")[0] == "da riusare").then(newest).flatten().expect("a clip");
    let copies = || app().store().clip(id).expect("clip").expect("exists").copies;
    skip();
    text("saltata");
    answered();
    app().use_clip(id, false, false);
    check!("a clip chosen before the answer is not taken for a copy", {
        soon(&|| !app().paused()) && quiet() && copies() == 1 && titles("saltata").is_empty()
    });

    // The same from another app, which says it when the thread has already answered.
    for (kind, late) in [
        ("late", uti::CHROMIUM_SOURCE),
        ("late", "org.nspasteboard.ConcealedType"),
        ("late, two", uti::CHROMIUM_SOURCE),
    ] {
        let program = OtherApp::copies(board, kind, 1.0, late);
        look();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        check!(format!("a password is not stored if another app says it late: {kind}, {late}"), {
            quiet() && titles("hunter").is_empty()
        });
        drop(program);
    }

    app().apply(Settings { save_images: false, ..app().settings() });
    let picture = painting(8, 8, 3, NSBitmapImageFileType::PNG);
    copy_only(board, &[&[(uti::TEXT, b"https://example.com/foto"), (uti::PNG, &picture)]]);
    answered();
    app().apply(Settings { save_images: true, ..app().settings() });
    add(uti::CHROMIUM_SOURCE, b"https://example.com/pagina");
    check!(
        "what is read again is saved as it was to be saved then",
        quiet() && {
            let clip = newest().and_then(|id| app().store().clip(id).expect("clip")).expect("exists");
            clip.kind == Kind::Link && clip.source_url.as_deref() == Some("https://example.com/pagina")
        }
    );

    // The first of two copies of the same text is ready after the second.
    let clip = |id: i64| app().store().clip(id).expect("clip").expect("exists");
    // This one has been read, and takes its time to be ready.
    let held = || {
        HELD.store(board.changeCount(), Relaxed);
        answered();
    };
    text("uguale");
    held();
    copy_only(board, &[&[(uti::TEXT, b"uguale"), (uti::HTML, b"<b>uguale</b>")]]);
    let id = soon(&|| titles("")[0] == "uguale").then(newest).flatten().expect("a clip");
    // As if minutes had gone by.
    let later = system::now() + 120_000;
    app().store().touch(id, later).expect("moved");
    HELD.store(0, Relaxed);
    check!("an older copy that took minutes does not take back a newer one", {
        quiet() && clip(id).copies == 2 && clip(id).last_at == later && app().store().is_formatted(id).expect("read")
    });
    text("uguale");
    held();
    app().use_clip(id, false, false);
    let used = clip(id).last_at;
    HELD.store(0, Relaxed);
    check!("nor a clip that was chosen meanwhile", {
        quiet() && clip(id).copies == 3 && clip(id).last_at == used && app().store().is_formatted(id).expect("read")
    });
    copy_only(board, &[&[(uti::TEXT, b"uguale")]]);
    check!(
        "a copy made after it does",
        soon(&|| clip(id).copies == 4) && !app().store().is_formatted(id).expect("read")
    );

    let old: Vec<u8> =
        [0xff, 0xfe].into_iter().chain("in UTF-16, però".encode_utf16().flat_map(u16::to_le_bytes)).collect();
    copy(mtm, board, "Notes", &[&[("public.utf16-external-plain-text", &old)]]);
    check!("a text that only comes in UTF-16 is stored", titles("")[0] == "in UTF-16, però");
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
}

/// Puts something on the pasteboard and does not look at it.
fn copy_only(board: &NSPasteboard, items: &[Item]) {
    std::thread::sleep(std::time::Duration::from_millis(2));
    autoreleasepool(|_| write_items(board, items));
}

/// Large copies from another app. Nothing of them may stay, although they are still on the
/// pasteboard.
fn measure_large(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"piccola")]]);
    let mut before = settled(mtm);
    for kind in ["large picture", "large text"] {
        let other = OtherApp::copies(board, kind, 0.0, "");
        let count = app().store().usage().expect("usage").0;
        let mut most = 0.0f64;
        let start = std::time::Instant::now();
        app().check_pasteboard(origin("Preview"));
        let asked = start.elapsed().as_secs_f64() * 1000.0;
        while app().pending() > 0 && start.elapsed().as_secs() < 60 {
            most = most.max(footprint());
            spin(mtm, 0.01);
        }
        let took = start.elapsed().as_secs_f64();
        let after = settled(mtm);
        println!("     {kind}: {before:.1} MB before, {most:.1} MB at most, then {after:.1} MB, in {took:.1} s");
        println!("     the main thread took {asked:.1} ms to look at it");
        check!(format!("a {kind} is stored"), app().store().usage().expect("usage").0 == count + 1);
        check!(format!("and leaves no more than {MAX_LARGE_COPY_MB} MB behind"), after - before < MAX_LARGE_COPY_MB);
        drop(other);
        before = after.min(before);
    }
}

/// An empty history. Clearing it would keep the pinned clips.
fn delete_all() {
    let rows = app().store().rows(&Query::default(), None).expect("rows");
    app().delete(&rows.iter().map(|r| r.id).collect::<Vec<_>>());
}

/// The first launch, and what an empty panel says.
fn welcoming(mtm: MainThreadMarker, board: &NSPasteboard) {
    delete_all();
    let hotkey = Hotkey { key_code: 9, modifiers: modifier::CONTROL | modifier::OPTION };
    app().apply(Settings { hotkey, ..Settings::default() });
    let is_open = || app().with_panel(|_| ()).is_some();
    app().welcome();
    app().open_panel(false);
    app().close_panel();
    spin(mtm, 0.2);
    check!("who opens and closes the panel before the welcome does not see it again", !is_open());
    app().welcome();
    check!("the first launch opens the panel", wait(mtm, &is_open));
    check!("and not the settings", app().prefs().is_none());
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    app().open_panel(false);

    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    // What is in the middle of the list, from the top, and the room it takes.
    let lines = || {
        let on_page = |l: &NSTextField| l.convertRect_toView(l.bounds(), Some(&page));
        let mut lines: Vec<_> = find::<NSTextField>(&page)
            .into_iter()
            .filter(|l| !l.isHiddenOrHasHiddenAncestor() && !l.stringValue().is_empty() && !l.isEditable())
            .map(|l| (l.stringValue().to_string(), on_page(&l)))
            .filter(|(_, at)| (at.mid().x - page.bounds().mid().x).abs() < 0.6)
            .collect();
        lines.sort_by(|a, b| b.1.origin.y.total_cmp(&a.1.origin.y));
        lines
    };
    let said = || lines().into_iter().map(|l| l.0).collect::<Vec<_>>();
    // The search and the filters are over the list, the footer under it.
    let middle = || {
        let list = find::<NSScrollView>(&page)[0].frame();
        let all = lines().into_iter().map(|l| l.1).reduce(|a, b| {
            let bottom = a.origin.y.min(b.origin.y);
            NSRect::new(NSPoint::new(a.origin.x, bottom), NSSize::new(a.size.width, a.max().y.max(b.max().y) - bottom))
        });
        all.is_some_and(|all| (all.mid().y - list.mid().y).abs() < 1.1)
    };
    let t = tr();
    let start = [t.nothing_yet.to_string(), (t.then_press)(&system::describe(hotkey))];
    check!("an empty panel says what to do, with the real shortcut", said() == start && middle());
    let gap = lines().windows(2).map(|l| l[0].1.origin.y - l[1].1.max().y).next();
    check!(format!("one line under the other ({gap:?})"), gap == Some(6.0));
    let window = app().with_panel(|p| p.windows().0).expect("the panel");
    let usual = window.frame();
    window.setFrame_display(
        rect(usual.origin.x, usual.origin.y, usual.size.width + 60.0, usual.size.height + 90.0),
        true,
    );
    let gap = lines().windows(2).map(|l| l[0].1.origin.y - l[1].1.max().y).next();
    check!(format!("also in a larger panel ({gap:?})"), gap == Some(6.0) && said() == start);
    window.setFrame_display(usual, true);
    app().with_panel(|p| p.type_text("zzz"));
    check!("a search with no results says only that", said() == [t.no_results] && middle());
    app().with_panel(|p| p.type_text(""));
    check!("without a search it helps again", said() == start && middle());
    pause(true);
    check!("while paused it does not ask for a copy", said() == [t.paused] && middle());
    pause(false);
    check!("until the pause ends", said() == start && middle());
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"prima")]]);
    check!("with a clip there is nothing more to say", said().is_empty());
    app().close_panel();
    app().apply(Settings::default());
    spin(mtm, 0.05);
}

/// Makes up a history of Maccy, with these commands after those that make its tables.
fn make_maccy(dir: &Path, sql: &str) {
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
    let all = format!("{}BEGIN;\n{sql}\nCOMMIT;\n", include_str!("../../core/tests/maccy.sql"));
    tool.stdin.take().expect("its input").write_all(all.as_bytes()).expect("written");
    assert!(tool.wait().is_ok_and(|s| s.success()), "a history of Maccy is made");
    MACCY.set(Some(file));
}

/// One of its clips, so many minutes ago. The value is a text, or what SQLite reads from a file.
fn in_maccy(id: usize, minutes: usize, app: &str, pin: &str, title: &str, uti: &str, value: &str) -> String {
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

/// Those who come from Maccy begin with its history.
fn importing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path, shots: Option<&Path>) {
    unpin_all();
    delete_all();
    app().finish_deleting();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    app().close_panel();
    ALERTS.take();
    let t = tr();
    let none = NSEventModifierFlags::empty();
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let button = || {
        let all = find::<NSButton>(&page()).into_iter();
        let mut named = all.filter(|b| b.title().to_string() == t.import_from_maccy);
        named.find(|b| !b.isHiddenOrHasHiddenAncestor())
    };
    let over = |titles: &[&str]| {
        let over = wait_long(mtm, &|| !app().imports().is_running() && ALERTS.with_borrow(|a| !a.is_empty()));
        let said = ALERTS.take();
        if said != titles {
            println!("     told {said:?}, not {titles:?}");
        }
        over && said == titles
    };
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();

    MACCY.set(None);
    app().open_panel(false);
    spin(mtm, 0.05);
    check!("without Maccy the empty panel has no button", button().is_none() && !footer().contains(t.key_import));
    press(mtm, 36, "\r", none);
    check!("and Return does nothing", !app().imports().is_running());
    app().close_panel();

    let png = painting(900, 600, 7, NSBitmapImageFileType::PNG);
    std::fs::write(dir.join("one.png"), &png).expect("written");
    let notes = "com.apple.Notes";
    let mut sql = in_maccy(1, 5, notes, "", "ultimo", uti::TEXT, "ultimo");
    sql += &in_maccy(2, 60, notes, "", "", uti::PNG, "readfile('one.png')");
    sql += &in_maccy(3, 90, notes, "b", "La mia firma", uti::TEXT, "Cordiali saluti");
    sql += &in_maccy(4, 100, "com.bitwarden.desktop", "", "segreto", uti::TEXT, "segreto");
    sql += &(5..=250)
        .map(|i| in_maccy(i, 100 + i, notes, "", &format!("riga {i}"), uti::TEXT, &format!("riga {i}")))
        .collect::<String>();
    make_maccy(dir, &sql);
    let whole = (t.imported)(249);
    let key = |n: usize| format!("ghp_{n:0>8}aB3dE5fG7hJ9kL1mN2pQ4rS6tU8v");

    heard::listen(true);
    app().open_panel(false);
    spin(mtm, 0.1);
    let b = button();
    check!("with Maccy there is a button", b.is_some() && footer().contains(t.key_import));
    let list = find::<NSScrollView>(&page())[0].frame();
    let inside = b.as_ref().is_some_and(|b| {
        let at = b.convertRect_toView(b.bounds(), Some(&page()));
        at.origin.y > list.origin.y && at.max().y < list.max().y && (at.mid().x - page().bounds().mid().x).abs() < 1.0
    });
    check!("in the middle, and it is not a filter", inside && filters(&page()).len() == 5);
    app().with_panel(|p| p.type_text("zzz"));
    check!("not during a search", button().is_none());
    app().with_panel(|p| p.type_text(""));
    pause(true);
    check!("nor while paused", button().is_none() && !footer().contains(t.key_import));
    pause(false);
    check!("then it is back", button().is_some());
    if let Some(dir) = shots {
        for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
            let look = NSAppearance::appearanceNamed(&NSString::from_str(look));
            NSApplication::sharedApplication(mtm).setAppearance(look.as_deref());
            spin(mtm, 0.4);
            let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
            check!(format!("screenshot: import, {name}"), shoot(&[window], &dir.join(format!("import-{name}.png"))));
        }
        NSApplication::sharedApplication(mtm).setAppearance(None);
    }
    heard::take();
    STEPS.store(0, Relaxed);
    press(mtm, 36, "\r", none);
    let busy = app().imports().is_running() && says(&page(), t.importing) && button().is_none();
    check!("Return begins, and the panel says so", busy && heard::take().contains(&t.importing.to_string()));
    app().imports().start(true);
    app().close_panel();
    STEPS.store(u32::MAX, Relaxed);
    check!("it is told once, when it is over", over(&[&whole]));
    heard::listen(false);
    check!("the panel is open again", app().with_panel(|p| p.count()) == Some(249));
    let rows = app().store().rows(&Query::default(), None).expect("rows");
    let clip = |i: usize| app().store().clip(rows[i].id).expect("read").expect("a clip");
    let signature = clip(0);
    check!(
        "the pinned one is first, with its name",
        signature.pinned && signature.name.as_deref() == Some("La mia firma")
    );
    let last = clip(1);
    let ago = (system::now() - last.last_at) / 60_000;
    check!(format!("dates and copies are those of Maccy ({ago} minutes)"), ago == 5 && last.copies == 3);
    check!("the app has its name", last.app_name.is_some_and(|n| !n.is_empty() && !n.contains('.')));
    let picture = clip(2);
    let drawn = app().store().thumbnail(picture.id).expect("read").is_some();
    check!("a picture has its size and its thumbnail", picture.size == Some((900, 600)) && drawn);
    check!("what an ignored app copied is not there", titles("segreto").is_empty());
    app().close_panel();

    // From the settings, a second time.
    app().open_settings();
    if let Some(p) = app().prefs() {
        p.select_tab(2);
        spin(mtm, 0.4);
        let page = p.window().contentView().expect("contents");
        let row = |title: &str| {
            find::<NSButton>(&page)
                .into_iter()
                .rfind(|b| b.title().to_string() == title && !b.isHiddenOrHasHiddenAncestor())
        };
        let button = row(t.import).expect("the button in the settings");
        STEPS.store(0, Relaxed);
        // SAFETY: a click with no sender is allowed.
        unsafe { button.performClick(None) };
        check!("the settings say that it goes on", row(t.importing).is_some_and(|b| !b.isEnabled()));
        STEPS.store(u32::MAX, Relaxed);
        check!("a second time brings nothing", over(&[t.nothing_new]) && titles("").len() == 249);
        check!("and the button can be used again", row(t.import).is_some_and(|b| b.isEnabled()));
        // Whoever opens them next finds the first page.
        p.select_tab(0);
        spin(mtm, 0.4);
        p.window().close();
    }
    check!("the panel stays closed", app().with_panel(|_| ()).is_none());

    // What is copied meanwhile, and who clears the history.
    unpin_all();
    delete_all();
    app().finish_deleting();
    STEPS.store(1, Relaxed);
    app().imports().start(false);
    let some = wait(mtm, &|| app().store().usage().is_ok_and(|u| u.0 > 0));
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"nel frattempo")]]);
    let some = some && app().imports().is_running();
    STEPS.store(u32::MAX, Relaxed);
    check!("one can copy during an import", some && over(&[&whole]) && titles("nel frattempo").len() == 1);
    check!("and that is the last copy", titles("").get(1).is_some_and(|t| t == "nel frattempo"));
    unpin_all();
    delete_all();
    app().finish_deleting();
    STEPS.store(1, Relaxed);
    app().imports().start(false);
    let some = wait(mtm, &|| app().store().usage().is_ok_and(|u| u.0 > 0));
    let some = some && app().imports().is_running();
    app().clear();
    let stopped = !app().imports().is_running();
    STEPS.store(u32::MAX, Relaxed);
    spin(mtm, 0.5);
    unpin_all();
    app().clear();
    check!("clearing the history ends an import", some && stopped && titles("").is_empty());
    check!("without a word", ALERTS.take().is_empty());

    // Only the next step is ready while one waits to be stored.
    GIVEN.store(0, Relaxed);
    app().imports().start(false);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let ready = GIVEN.load(Relaxed);
    check!(format!("a step waits for the one before ({ready})"), ready == 1 && over(&[&whole]));
    unpin_all();
    delete_all();
    app().finish_deleting();

    // Settings that change halfway count from there on. The first 100 are stored, and the next
    // are ready already.
    let left = |change: &dyn Fn()| {
        STEPS.store(1, Relaxed);
        app().imports().start(false);
        let some = wait(mtm, &|| app().store().usage().is_ok_and(|u| u.0 > 0));
        let ready = wait(mtm, &|| STEPS.load(Relaxed) == 0) && app().imports().is_running();
        change();
        STEPS.store(u32::MAX, Relaxed);
        let over = wait_long(mtm, &|| !app().imports().is_running() && ALERTS.with_borrow(|a| !a.is_empty()));
        ALERTS.take();
        IMPORTED.take().filter(|_| some && ready && over)
    };
    let ignored_apps = [app().settings().ignored_apps, vec![notes.into()]].concat();
    let outcome = left(&|| app().apply(Settings { ignored_apps: ignored_apps.clone(), ..app().settings() }));
    println!("     {outcome:?}");
    check!(
        "an app ignored during an import is left out from there on",
        outcome.is_some_and(|o| o.new == 100 && o.left == Left { private: 0, unwanted: 150 })
            && app().store().usage().is_ok_and(|u| u.0 == 100)
    );
    unpin_all();
    app().clear();
    let many = (1..=150).map(|i| in_maccy(i, i, notes, "", "", uti::TEXT, &key(i))).collect::<String>();
    make_maccy(dir, &many);
    app().apply(Settings { hide_secrets: false, ..Settings::default() });
    let outcome = left(&|| app().apply(Settings { hide_secrets: true, ..app().settings() }));
    println!("     {outcome:?}");
    check!(
        "and so are keys, if they are to be hidden",
        outcome.is_some_and(|o| o.new == 100 && o.left == Left { private: 50, unwanted: 0 })
    );
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    app().clear();

    // Keys, and one that was pinned.
    let mut keys = in_maccy(1, 5, notes, "", "", uti::TEXT, &key(1));
    keys += &in_maccy(2, 6, notes, "", "", uti::HTML, &format!("<b>{}</b>", key(2)));
    keys += &in_maccy(3, 7, notes, "b", "La mia chiave", uti::TEXT, &key(3));
    keys += &in_maccy(4, 8, notes, "", "", uti::TEXT, "uno");
    keys += &format!(
        "INSERT INTO ZHISTORYITEMCONTENT VALUES(9, 2, 1, 4, '{}', CAST('https://example.com/{}' AS BLOB));",
        uti::CHROMIUM_SOURCE,
        key(4)
    );
    make_maccy(dir, &keys);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, key(3).as_bytes())]]);
    let hidden = titles("").len() == 1;
    app().imports().start(false);
    let rows = |q: &str| app().store().rows(&Query::parse(q), None).expect("rows");
    check!(
        "keys stay in Maccy, but for a pinned one",
        over(&[&(t.imported)(2)]) && titles("") == [key(3), "uno".into()]
    );
    let bare = |id: i64| app().store().clip(id).ok().flatten().is_some_and(|c| c.source_url.is_none());
    check!("which takes the place of the hidden one, and no page has a key", hidden && bare(rows("uno")[0].id));
    app().apply(Settings { hide_secrets: false, ..app().settings() });
    app().imports().start(false);
    check!("those who do not hide them get them all", over(&[&(t.imported)(2)]) && titles("").len() == 4);
    app().apply(Settings { hide_secrets: true, ..app().settings() });
    unpin_all();
    app().clear();

    // What goes wrong.
    let file = maccy_history().expect("its place");
    let fails = |what: &str, title: &str| {
        app().imports().start(true);
        check!(format!("{what} is said"), over(&[title]) && titles("").is_empty());
        check!("and the panel stays closed", app().with_panel(|_| ()).is_none());
    };
    let allow = |mode: u32| {
        let mode = std::os::unix::fs::PermissionsExt::from_mode(mode);
        std::fs::set_permissions(&file, mode).expect("permissions");
    };
    allow(0o000);
    fails("a refusal", t.maccy_refused);
    allow(0o600);
    std::fs::write(&file, b"altro").expect("written");
    fails("a history made in another way", t.maccy_unknown);
    std::fs::remove_file(&file).expect("removed");
    fails("a history that is not there", t.maccy_empty);
    make_maccy(dir, &in_maccy(1, 5, notes, "", "uno", uti::TEXT, "uno"));
    meddle(dir, "CREATE TRIGGER refuse BEFORE INSERT ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END");
    fails("a history that cannot be written", t.import_stopped);
    meddle(dir, "DROP TRIGGER refuse");

    MACCY.set(None);
    app().apply(Settings::default());
    // The steps after this one need a clip.
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"dopo Maccy")]]);
    spin(mtm, 0.05);
}

fn pause(on: bool) {
    app().pause_until(if on { Settings::UNTIL_RESUMED } else { 0 });
}

/// Pauses chosen from the menus, and how they end.
fn pausing(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    let t = tr();
    let (menu, title) = (app().pause_menu(), |i: &(String, String, String)| i.0.clone());
    let choices = [t.for_next_copy, t.for_15_minutes, t.for_1_hour, t.until_tomorrow, t.until_resumed];
    check!("a pause can last as one likes", items(&menu).iter().map(title).eq(choices));
    let pause = app().icon_menu().itemAtIndex(2).expect("an item");
    let same = pause.submenu().is_some_and(|m| items(&m) == items(&menu));
    check!("also from the menu of the icon", same && pause.title().to_string() == t.pause);

    app().open_panel(false);
    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let (minute, until) = (60_000, || app().settings().paused_until);
    for (index, minutes) in [(1, 15), (2, 60)] {
        let now = system::now();
        menu.performActionForItemAtIndex(index as isize);
        let text = (t.paused_until)(&views::time(until()));
        check!(
            format!("{}: {text}", choices[index]),
            says(&page, &text) && { app().paused() && (0..minute).contains(&(until() - now - minutes * minute)) }
        );
    }
    menu.performActionForItemAtIndex(3);
    let night = (until() - system::now()) / minute;
    check!(format!("until tomorrow is {night} minutes away"), (2 * 60 - 1..=27 * 60).contains(&night));
    app().pause_until(system::now() + 13 * 60 * minute);
    check!("far away, it says tomorrow", says(&page, t.paused_until_tomorrow));
    menu.performActionForItemAtIndex(4);
    app().resume_if_due();
    check!("the last one does not end by itself", app().paused() && says(&page, t.paused));
    let icon = app().icon_menu();
    check!("the menu of the icon says how to end it", title(&items(&icon)[2]) == t.resume);
    icon.performActionForItemAtIndex(2);
    check!("and does", !app().paused() && !says(&page, t.paused));

    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"prima")]]);
    app().pause_until(system::now() + minute);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"durante")]]);
    app().resume_if_due();
    check!("a pause lasts until its end", app().paused());
    // The time passes, and the panel opens just before the timer notices.
    app().apply(Settings { paused_until: system::now(), ..app().settings() });
    look_at_board(mtm, "Notes");
    check!("then nothing copied meanwhile gets in", titles("") == ["prima"]);
    app().resume_if_due();
    look_at_board(mtm, "Notes");
    check!("not even once it is over", !app().paused() && titles("") == ["prima"]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"dopo")]]);
    check!("and what comes next does", titles("") == ["dopo", "prima"]);
    app().close_panel();
    spin(mtm, 0.05);
}

/// The pause that ends with the next copy, and what counts as one.
fn skipping(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    app().apply(Settings { ignored_apps: vec!["com.apple.mail".into()], ..Settings::default() });
    let text = |from: &str, text: &str| copy(mtm, board, from, &[&[(uti::TEXT, text.as_bytes())]]);
    let marked = |marker: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, b"segnata"), (marker, b"")]]);
    let skip = || app().pause_menu().performActionForItemAtIndex(0);
    let waiting = || {
        app().open_panel(false);
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        let (says, waits) = (says(&page, tr().paused_for_next_copy), app().paused());
        app().close_panel();
        check!("the panel agrees", says == waits);
        waits
    };
    text("Notes", "prima");
    let first = app().store().rows(&Query::default(), None).expect("rows")[0].id;

    skip();
    app().resume_if_due();
    check!("the next copy can be left out", waiting());
    let kept = app().store().settings().expect("settings").paused_until;
    check!("also after a restart", kept == Settings::UNTIL_NEXT_COPY);
    app().use_clip(first, false, false);
    look_at_board(mtm, "Notes");
    check!("choosing a clip is not a copy", waiting());
    board.clearContents();
    look_at_board(mtm, "Notes");
    check!("nor is emptying the pasteboard", waiting());
    board.setString_forType(ns_string!("segreto"), &NSString::from_str(uti::TEXT));
    look_at_board(mtm, "Notes");
    check!("filling it is, and ends the pause", !app().paused() && titles("") == ["prima"]);
    check!("opening the panel does not bring the copy back", !waiting() && titles("") == ["prima"]);
    text("Notes", "dopo");
    check!("the one after it is stored", titles("") == ["dopo", "prima"]);

    skip();
    for marker in ["org.nspasteboard.TransientType", "org.nspasteboard.AutoGeneratedType"] {
        marked(marker);
    }
    text("Notes", "");
    check!("what programs do by themselves is not a copy", waiting());
    marked("org.nspasteboard.ConcealedType");
    check!("a password is", !waiting());
    skip();
    copy(mtm, board, "Chrome", &[&[(uti::TEXT, b""), (uti::CHROMIUM_SOURCE, PASSWORD_PAGE)]]);
    check!("also one from an extension", !waiting());
    skip();
    text("Mail", "dalla posta");
    check!("and so is what an ignored app copies", !waiting() && titles("").len() == 2);

    skip();
    app().icon_menu().performActionForItemAtIndex(2);
    text("Notes", "ripensamento");
    check!("one can change their mind", !waiting() && titles("")[0] == "ripensamento");
    app().apply(Settings::default());
    spin(mtm, 0.05);
}

// MARK: Order of the pinned clips

pub struct HandIvars {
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
    struct Hand;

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
    fn mask(&self, context: NSDraggingContext) -> NSDragOperation {
        self.ivars().table.draggingSession_sourceOperationMaskForDraggingContext(self, context)
    }

    /// Whether it could be let go there, a point of the list.
    fn over(&self, at: NSPoint) -> bool {
        let v = self.ivars();
        v.at.set(v.table.convertPoint_toView(at, None));
        v.table.draggingUpdated(ProtocolObject::from_ref(self)) == NSDragOperation::Move
    }

    /// Lets it go where it is. True when the list takes it.
    fn release(&self) -> bool {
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
    fn gives(&self) -> Vec<Vec<(String, Vec<u8>)>> {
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
fn list() -> Retained<HoverTable> {
    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("the panel is open");
    find::<HoverTable>(&page).remove(0)
}

/// Runs `f` while every drag ends up in a `Hand`, also those that begin with the mouse.
fn by_hand(f: impl FnOnce()) {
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
fn pull_row(mtm: MainThreadMarker, row: isize, by: f64) -> Option<Retained<Hand>> {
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
fn down_row(row: isize, part: f64) -> NSPoint {
    let r = list().rectOfRow(row);
    NSPoint::new(r.origin.x + 60.0, r.origin.y + r.size.height * part)
}

/// Puts the pinned clips in another order, with the mouse and with the keyboard.
fn ordering(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (option, command) = (NSEventModifierFlags::Option, NSEventModifierFlags::Command);
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let rows = |q: &str| -> Vec<i64> {
        app().store().rows(&Query::parse(q), None).expect("rows").iter().map(|r| r.id).collect()
    };
    let png = painting(300, 200, 3, NSBitmapImageFileType::PNG);
    let files = ["file:///tmp/uno.pdf", "file:///tmp/due.pdf"].map(|f| [(uti::FILE_URL, f.as_bytes())]);
    let clips: [&[Item]; 8] = [
        &[&[(uti::TEXT, b"nota zero")]],
        &[&[(uti::TEXT, b"https://example.com/uno")]],
        &[&[(uti::TEXT, b"nota due"), (uti::HTML, b"<b>nota</b> due")]],
        &[&[(uti::PNG, &png)]],
        &files.each_ref().map(|i| &i[..]),
        // Formatted, with no plain text: nothing that other apps could take.
        &[&[(uti::HTML, b"<i>cinque</i>")]],
        &[&[(uti::TEXT, b"nota sei")]],
        &[&[(uti::TEXT, b"nota sette")]],
    ];
    const PINNED: usize = 6;
    let v = clips.map(|items| {
        copy(mtm, board, "Notes", items);
        rows("").into_iter().max().expect("a clip")
    });
    v[..PINNED].iter().for_each(|id| app().toggle_pin(&[*id]));
    // By number, as they are above. The ones that are not pinned come last.
    let order = || -> Vec<usize> { rows("").iter().filter_map(|id| v.iter().position(|i| i == id)).collect() };
    let selected = || app().with_panel(|p| p.selected()).flatten().and_then(|id| v.iter().position(|i| *i == id));
    let is = |pinned: [usize; PINNED]| order() == [&pinned[..], &[7, 6]].concat();
    let is_open = || app().with_panel(|_| ()).is_some();
    check!("the pinned clips are in the order they were pinned", is([0, 1, 2, 3, 4, 5]));

    // A title, the pinned ones from row 1 to 6, another title and two more clips.
    const TODAY: isize = PINNED as isize + 1;
    app().open_panel(false);
    let before = (board.changeCount(), app().times_pasted());
    let hand = pull_row(mtm, 1, 12.0);
    check!("pulling a clip drags it", hand.is_some());
    let Some(hand) = hand else { return };
    let kept = || is_open() && (board.changeCount(), app().times_pasted()) == before;
    check!("without using it", kept());
    check!("this app lets it move", hand.mask(NSDraggingContext::WithinApplication).contains(NSDragOperation::Move));
    // On itself macOS sends it back, which is the same as leaving it there.
    let parts = [0.1, 0.4, 0.6, 0.9];
    let places = |rows: std::ops::Range<isize>| -> Vec<bool> {
        rows.flat_map(|r| parts.map(|part| hand.over(down_row(r, part)))).collect()
    };
    check!("it can be let go between the pinned clips, and on both titles", {
        places(0..1).iter().chain(&places(2..TODAY + 1)).all(|p| *p)
    });
    check!("and nowhere else", !places(TODAY + 1..TODAY + 3).iter().any(|p| *p));
    hand.over(down_row(3, 0.8));
    check!("letting it go puts it there", hand.release() && is([1, 2, 0, 3, 4, 5]));
    check!("selected, in a panel that stays open", selected() == Some(0) && kept());
    check!("nothing is in hand after that", !hand.over(down_row(1, 0.2)));

    let carry = |row: isize, to: NSPoint| {
        let hand = pull_row(mtm, row, 12.0).expect("a drag");
        hand.over(to);
        hand.release()
    };
    check!("up works too, on the title", carry(5, down_row(0, 0.2)) && is([4, 1, 2, 0, 3, 5]));
    check!("and down to the end, on the next one", carry(2, down_row(TODAY, 0.2)) && is([4, 2, 0, 3, 5, 1]));
    check!("what cannot leave the panel has a place too", carry(5, down_row(2, 0.2)) && is([4, 5, 2, 0, 3, 1]));
    let stays = [down_row(2, 0.8), down_row(3, 0.7), down_row(4, 0.2)].map(|to| {
        carry(3, to);
        is([4, 5, 2, 0, 3, 1])
    });
    check!("let go where it was, it stays there", stays == [true; 3]);
    check!("let go among the others, too", !carry(3, down_row(TODAY + 1, 0.5)) && is([4, 5, 2, 0, 3, 1]));
    check!("other clips find no place among the pinned ones", {
        let hand = pull_row(mtm, TODAY + 1, 12.0).expect("a drag");
        !(0..=TODAY + 2).any(|r| hand.over(down_row(r, 0.5))) && !hand.release() && is([4, 5, 2, 0, 3, 1])
    });

    // What the finger feels.
    let hand = pull_row(mtm, 2, 12.0).expect("a drag");
    let felt = |to: NSPoint| {
        let before = app().taps();
        hand.over(to);
        app().taps() - before
    };
    // Over its own row macOS does not even ask the list, but it does at the edge of the next.
    let own = down_row(3, 0.2);
    check!("nothing is felt where the clip already is", felt(down_row(2, 0.4)) == 0 && felt(own) == 0);
    check!("a new place is felt", felt(down_row(4, 0.4)) == 1);
    check!("once", felt(down_row(4, 0.4)) == 0);
    check!("and so is the next", felt(down_row(5, 0.4)) == 1);
    check!("not where it was", felt(own) == 0);
    check!("but from there any place is new", felt(down_row(5, 0.4)) == 1);
    check!("nor where it cannot go, or coming back from there", {
        felt(down_row(TODAY + 1, 0.5)) == 0 && felt(down_row(4, 0.4)) == 0 && felt(down_row(5, 0.4)) == 1
    });
    list().draggingExited(Some(ProtocolObject::from_ref(&*hand)));
    check!("nor coming back over the list", felt(down_row(3, 0.8)) == 0 && felt(down_row(2, 0.4)) == 0);
    let before = app().taps();
    hand.release();
    check!("letting it go is not felt", app().taps() == before && is([4, 5, 2, 0, 3, 1]));
    let hand = pull_row(mtm, TODAY + 1, 12.0).expect("a drag");
    check!("other clips are never felt", {
        (0..=TODAY + 2).for_each(|r| _ = hand.over(down_row(r, 0.5)));
        !hand.release() && app().taps() == before
    });
    let late = pull_row(mtm, 1, 12.0).expect("a drag");
    app().toggle_pin(&[v[5]]);
    late.over(down_row(3, 0.8));
    check!("the list may change under a drag", late.release() && order()[..5] == [2, 0, 4, 3, 1]);
    app().toggle_pin(&[v[5]]);
    check!("a new pin goes last", is([2, 0, 4, 3, 1, 5]));

    let reopen = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
    };
    reopen();
    [1, 2].iter().for_each(|row| _ = app().with_panel(|p| p.pick(*row, command)));
    check!("several clips together only leave the panel", {
        let hand = pull_row(mtm, 1, 12.0).expect("a drag");
        !(0..=TODAY).any(|r| hand.over(down_row(r, 0.5))) && !hand.release() && is([2, 0, 4, 3, 1, 5])
    });
    reopen();

    // The keyboard.
    let up = || press(mtm, 126, "\u{F700}", option | command);
    let down = || press(mtm, 125, "\u{F701}", option | command);
    let arrow = || press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
    reopen();
    down();
    check!("the keys wait for a choice", is([2, 0, 4, 3, 1, 5]) && selected().is_none());
    arrow();
    down();
    check!("option-command-down moves a pinned clip down", is([0, 2, 4, 3, 1, 5]) && selected() == Some(2));
    down();
    up();
    up();
    check!("option-command-up moves it up", is([2, 0, 4, 3, 1, 5]) && selected() == Some(2));
    up();
    check!("the first one stays first", is([2, 0, 4, 3, 1, 5]) && selected() == Some(2));
    (0..9).for_each(|_| down());
    check!("and the last one last", is([0, 4, 3, 1, 5, 2]) && selected() == Some(2));
    arrow();
    down();
    up();
    check!("the others do not move", is([0, 4, 3, 1, 5, 2]) && selected() == Some(7));

    // Command and a number, then the next launch.
    press(mtm, 19, "2", command);
    let used: Option<Vec<String>> = board.pasteboardItems().map(|i| {
        i.iter().filter_map(|i| i.stringForType(&NSString::from_str(uti::FILE_URL))).map(|s| s.to_string()).collect()
    });
    check!(
        "command-2 follows the new order",
        used.is_some_and(|u| u == ["file:///tmp/uno.pdf", "file:///tmp/due.pdf"])
    );
    check!("and using a clip does not move it", is([0, 4, 3, 1, 5, 2]));
    let again = Store::open(&dir.join("history.sqlite")).expect("the history");
    let again: Vec<i64> = again.rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    check!("the order is there after a restart", again == rows(""));

    // Only some of the pinned clips are on show.
    app().open_panel(false);
    app().with_panel(|p| p.type_text("nota"));
    check!(
        "a search shows two of the pinned clips",
        app().with_panel(|p| p.count()) == Some(4) && selected() == Some(0)
    );
    check!("one is put after the other", carry(1, down_row(2, 0.8)) && order()[..6] == [4, 3, 1, 5, 2, 0]);
    check!("still selected", selected() == Some(0));
    up();
    check!("or before, past the hidden ones that follow it", order()[..6] == [4, 3, 1, 5, 0, 2]);
    app().with_panel(|p| p.type_text(""));
    app().with_panel(|p| p.set_filter(1));
    let shown = app().with_panel(|p| p.count());
    check!(
        "the same with a filter",
        shown == Some(5) && {
            carry(1, down_row(3, 0.8));
            order()[..6] == [4, 3, 1, 0, 2, 5]
        }
    );

    // Out of the panel nothing changes: what a clip gives does not depend on the pin.
    reopen();
    let row = |clip: usize| 1 + order().iter().position(|i| *i == clip).expect("a row") as isize;
    for (clip, name) in ["a text", "a link", "a formatted text", "a picture", "two files"].iter().enumerate() {
        let hand = pull_row(mtm, row(clip), 12.0).expect("a drag");
        let copies = hand.mask(NSDraggingContext::OutsideApplication) == NSDragOperation::Copy;
        let pinned = hand.gives();
        hand.release();
        app().toggle_pin(&[v[clip]]);
        // One more title above it.
        let hand = pull_row(mtm, row(clip) + 1, 12.0).expect("a drag");
        let free = hand.gives();
        hand.release();
        app().toggle_pin(&[v[clip]]);
        let something = |d: &Vec<u8>| if clip == 3 { *d == png } else { !d.is_empty() };
        let whole = pinned.len() == if clip == 4 { 2 } else { 1 } && pinned.iter().flatten().any(|(_, d)| something(d));
        check!(format!("{name} is dragged into other apps as before"), copies && whole && pinned == free);
    }
    let hand = pull_row(mtm, row(5), 12.0).expect("a drag");
    let kinds: Vec<String> = hand.gives().into_iter().flatten().map(|(kind, _)| kind).collect();
    check!("a clip that other apps cannot take gives them nothing", kinds == [crate::panel::PLACE_ONLY]);
    hand.release();
    app().toggle_pin(&[v[5]]);
    check!("without a pin it does not even move", pull_row(mtm, row(5) + 1, 12.0).is_none());

    // A click whose hand shakes.
    let link = row(1);
    for by in [0.0, 2.0, -2.0] {
        reopen();
        board.clearContents();
        let click = pull_row(mtm, link, by).is_none() && wait(mtm, &|| !is_open());
        let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
        check!(format!("a click that slips by {by} points uses the clip"), {
            click && text.as_deref() == Some("https://example.com/uno")
        });
    }
    reopen();
    let drag = pull_row(mtm, link, 7.0);
    check!("a little further it is a drag", drag.is_some_and(|hand| !hand.gives().is_empty()) && is_open());
    app().close_panel();
    v.iter().for_each(|id| app().delete(&[*id]));
    spin(mtm, 0.05);
    app().apply(Settings::default());
}

/// Whether the preview says where a clip came from.
fn previewed(mtm: MainThreadMarker, app_name: &str) -> bool {
    (0..20).any(|_| {
        spin(mtm, 0.05);
        let page = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView());
        page.is_some_and(|p| says(&p, app_name))
    })
}

/// Shortcuts on keyboards that type something else, and the preview after them.
fn other_keyboards(mtm: MainThreadMarker, board: &NSPasteboard) {
    let command = NSEventModifierFlags::Command;
    app().store().clear().expect("cleared");
    for (name, text) in [("Notes", "uno"), ("Mail", "due"), ("Safari", "tre"), ("Terminal", "quattro")] {
        copy(mtm, board, name, &[&[(uti::TEXT, text.as_bytes())]]);
    }
    let pinned = || app().store().rows(&Query::default(), None).expect("rows")[0].pinned;
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    check!("the preview shows the first clip", previewed(mtm, "Terminal"));
    press(mtm, 35, "з", command);
    check!("command-P pins on a Russian keyboard", pinned());
    press(mtm, 35, "з", command);
    check!("and unpins", !pinned());
    press(mtm, 51, "\u{7f}", command);
    check!("deleting a clip shows the next one", previewed(mtm, "Safari"));
    app().with_panel(|p| p.type_text("uno"));
    check!("searching shows what is found", previewed(mtm, "Notes"));
    app().with_panel(|p| p.type_text(""));
    // French keyboards type digits only with Shift.
    press(mtm, 19, "é", command);
    let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    let closed = app().with_panel(|_| ()).is_none();
    check!("command-2 uses the second clip on a French keyboard", closed && text.as_deref() == Some("due"));
    app().close_panel();
    spin(mtm, 0.05);
}

/// Nothing is heard: the self-tests stop just before playing.
fn sounds(prefs: &Prefs) {
    for s in sounds::ALL.iter().chain([sounds::DONE]) {
        let seconds = s.load().map_or(0.0, |s| s.duration());
        check!(format!("sound {}: {seconds:.2} s", s.id), seconds > 0.02 && seconds < 2.0);
    }
    check!("their names are their own", sounds::ALL.iter().enumerate().all(|(i, s)| sounds::position(s.id) == i));
    let nearest = |id| sounds::ALL[sounds::position(id)].id;
    check!("those that are gone become the nearest", {
        ["maple", "drop", "paper", "glide", "bass", "felt", "bloom", "link"].map(nearest)
            == ["bubble", "dot", "latch", "latch", "pulse", "pulse", "pop", "pop"]
    });
    check!("an unknown sound becomes the first", sounds::position("from the future") == 0);

    check!("no sound to choose while they are off", !prefs.can_choose_sound() && app().last_sound().is_none());
    prefs.click_sound(true);
    check!("turning sounds on plays the current one", app().settings().sound && app().last_sound() == Some("pop"));
    let device = sounds::effects_device().map(|d| d.to_string());
    check!("on the device of the sound effects", app().last_device() == device);
    println!("     which this Mac {}", if device.is_some() { "has" } else { "does not have" });
    let mut id = "";
    let chosen = sounds::ALL.iter().enumerate().all(|(i, s)| {
        prefs.choose_sound(i);
        id = s.id;
        app().settings().sound_name == id && app().last_sound() == Some(id)
    });
    check!("choosing a sound saves and plays it", chosen);
    check!("the menu is on only with the sounds", prefs.can_choose_sound());
    prefs.click_sound(false);
    check!("turning them off keeps the choice", !prefs.can_choose_sound() && app().settings().sound_name == id);
}

/// Copies are confirmed, new ones and those taken from the panel.
fn confirming(mtm: MainThreadMarker, board: &NSPasteboard) {
    let set = |sound, name: &str| app().apply(Settings { sound, sound_name: name.into(), ..app().settings() });
    let choose = |flags| {
        app().open_panel(false);
        spin(mtm, 0.1);
        press(mtm, 36, "\r", flags);
    };
    let before = app().last_sound();
    set(false, "dot");
    choose(NSEventModifierFlags::empty());
    check!("with sounds off, choosing a clip is silent", before != Some("dot") && app().last_sound() == before);
    set(true, "dot");
    choose(NSEventModifierFlags::empty());
    check!("choosing a clip plays the sound", app().last_sound() == Some("dot"));
    set(true, "glass");
    choose(NSEventModifierFlags::Shift);
    check!("and so does its plain text", app().last_sound() == Some("glass"));
    set(true, "dot");
    (0..2).for_each(|_| app().press_shortcut());
    keyboard(mtm, NSEventType::FlagsChanged, 55, "", NSEventModifierFlags::empty(), false);
    check!("and letting go of the shortcut", app().last_sound() == Some("dot"));
    set(true, "latch");
    app().use_clip(-1, false, false);
    check!("a clip that is gone plays nothing", app().last_sound() == Some("dot"));
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"con un suono")]]);
    check!("a new copy plays the sound", app().last_sound() == Some("latch"));
    set(false, "pop");
}

/// Notifications: when there is one, for how long, and what if macOS does not want them.
/// None is ever shown here.
fn notifying(mtm: MainThreadMarker, board: &NSPasteboard) {
    use std::time::Instant;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let last = || app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).max();
    let set = |notify| app().apply(Settings { notify, ..Settings::default() });
    set(false);
    text("senza avviso");
    check!("nothing is shown to those who did not ask", app().notified().is_none());
    set(true);
    text("segreto uno");
    let first = Instant::now();
    check!("a copy has a notification", app().notified().is_some() && app().notified() == last());
    spin(mtm, 1.5);
    text("segreto due");
    let second = Instant::now();
    check!("the next one takes its place", app().notified() == last());
    while app().notified().is_some() && second.elapsed().as_secs_f64() < 8.0 {
        spin(mtm, 0.05);
    }
    let seconds = second.elapsed().as_secs_f64();
    let whole = first.elapsed().as_secs_f64() > 6.0;
    check!(format!("its text does not stay: {seconds:.1} s"), whole && (4.9..7.0).contains(&seconds));

    let clip = |s: &str| {
        text(s);
        last().expect("a clip")
    };
    let id = clip("segreto tre");
    app().open_panel(false);
    app().delete(&[id - 1]);
    let kept = app().notified() == Some(id);
    app().delete(&[id]);
    check!("it goes at once with its clip, and not with another", kept && app().notified().is_none());
    app().close_panel();
    spin(mtm, 0.05);
    clip("segreto quattro");
    app().clear();
    check!("and with the history", app().notified().is_none());

    // What macOS answers.
    set(false);
    app().open_settings();
    let prefs = app().prefs().expect("the settings are open");
    prefs.select_tab(0);
    let height = || prefs.window().frame().size.height;
    let usual = height();
    check!("the settings say nothing of it", prefs.notifying() == (false, false));
    prefs.click_notify();
    check!("one can ask for them", prefs.notifying() == (true, false) && app().settings().notify);
    heard::listen(true);
    app().told_to_notify(false);
    check!("if macOS refuses, the box goes off and says why", {
        prefs.notifying() == (false, true) && height() > usual
    });
    check!("what the user wants is not forgotten", app().settings().notify);
    check!("also to those who cannot see it", heard::take() == [tr().may_not_notify]);
    app().told_to_notify(false);
    check!("once", heard::take().is_empty() && prefs.notifying() == (false, true));
    app().told_to_notify(true);
    check!("allowed later, it comes back on by itself", { prefs.notifying() == (true, false) && height() == usual });
    app().told_to_notify(false);
    let off = settings_file::Pairs::from([("notify".into(), "0".into())]);
    let taken = settings_file::apply(&off).is_ok();
    // It is another window by now.
    let prefs = app().prefs().expect("the settings are open");
    check!("turned off by a file there is nothing to say", taken && prefs.notifying() == (false, false));
    app().told_to_notify(true);
    check!("and it stays off", prefs.notifying() == (false, false) && !app().settings().notify);
    prefs.click_notify();
    heard::listen(false);
    prefs.click_notify();
    app().told_to_notify(true);
    check!("a late answer does not turn it on again", prefs.notifying() == (false, false) && !app().settings().notify);
    prefs.window().close();
    drop(prefs);
    set(false);
    spin(mtm, 0.6);
}

/// The menu bar icon as macOS shows it at this scale: how opaque each pixel is, from the
/// top left. Saved too, if there is a folder.
fn icon_pixels(state: MenuIcon, scale: usize, dir: Option<&Path>) -> Vec<u8> {
    let side = 18 * scale;
    let png = drawing(side as isize, side as isize, NSBitmapImageFileType::PNG, || {
        let all = NSRect::new(NSPoint::ZERO, NSSize::new(side as f64, side as f64));
        views::menu_icon(state).drawInRect(all);
    });
    if let Some(dir) = dir {
        std::fs::write(dir.join(format!("icon-{state:?}@{scale}x.png").to_lowercase()), &png).expect("saved");
    }
    let rep = NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(&png)).expect("pixels");
    let opacity = |x, y| rep.colorAtX_y(x as isize, y as isize).map_or(0.0, |c| c.alphaComponent());
    (0..side * side).map(|i| (opacity(i % side, i / side) * 255.0).round() as u8).collect()
}

/// What the menu bar icon says, and for how long.
fn menu_bar(mtm: MainThreadMarker, board: &NSPasteboard, dir: Option<&Path>) {
    use std::time::Instant;
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let rests = || wait(mtm, &|| app().icon() == MenuIcon::Rest);
    check!("the icon rests", rests());
    text("uno");
    check!("after a copy the icon says so", app().icon() == MenuIcon::Copied);
    app().queue_changed();
    check!("also when the number next to it changes", app().icon() == MenuIcon::Copied);
    spin(mtm, 0.25);
    text("due");
    let second = Instant::now();
    let ended = rests();
    let seconds = second.elapsed().as_secs_f64();
    check!(format!("a second copy is shown as long as the first: {seconds:.2} s"), ended && seconds > 0.4);
    // As while a menu is open.
    text("con un menu");
    let start = Instant::now();
    while app().icon() == MenuIcon::Copied && start.elapsed().as_secs_f64() < 2.0 {
        let soon = NSDate::dateWithTimeIntervalSinceNow(0.05);
        // SAFETY: a constant of AppKit.
        NSRunLoop::currentRunLoop().runMode_beforeDate(unsafe { NSEventTrackingRunLoopMode }, &soon);
    }
    let seconds = start.elapsed().as_secs_f64();
    check!(format!("an open menu does not hold it: {seconds:.2} s"), (0.4..1.5).contains(&seconds));
    pause(true);
    check!("a pause has an icon of its own", app().icon() == MenuIcon::Paused);
    let clip = app().store().rows(&Query::default(), None).expect("rows")[0].id;
    app().use_clip(clip, false, false);
    check!("which stays when a clip is chosen", app().icon() == MenuIcon::Paused);
    pause(false);
    check!("and goes with the pause", app().icon() != MenuIcon::Paused && rests());
    app().apply(Settings { flash_icon: false, ..Settings::default() });
    text("tre");
    check!("without the blink the icon rests", app().icon() == MenuIcon::Rest);
    app().apply(Settings::default());

    let states = [MenuIcon::Rest, MenuIcon::Copied, MenuIcon::Paused, MenuIcon::NotSaved];
    for scale in [1, 2] {
        let all = states.map(|s| icon_pixels(s, scale, dir));
        let differ = |a: usize, b: usize| all[a].iter().zip(&all[b]).filter(|(a, b)| a.abs_diff(**b) > 64).count();
        let least = (0..4).flat_map(|a| (0..a).map(move |b| (a, b))).map(|(a, b)| differ(a, b)).min();
        check!(
            format!("at {scale}x the icons differ in {least:?} pixels or more"),
            least.is_some_and(|n| n > 30 * scale * scale)
        );
        // Two bars, 2 points wide and 1 apart, with nothing around them.
        let line = |y: usize| (9 * scale..18 * scale).map(move |x| y * 18 * scale + x);
        let column = |i: usize| matches!(i / scale, 2 | 3 | 5 | 6);
        let sharp = (12 * scale..17 * scale)
            .all(|y| line(y).enumerate().all(|(i, at)| all[2][at] == if column(i) { 255 } else { 0 }));
        check!(format!("at {scale}x the bars of the pause are sharp"), sharp);
    }
    check!("they follow the color of the menu bar", states.iter().all(|s| views::menu_icon(*s).isTemplate()));

    let font: Retained<AnyObject> = views::menu_number_font().into();
    // SAFETY: AppKit's own name, with the type it wants.
    let look = unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font]) };
    // SAFETY: the same.
    let width = |s: &str| unsafe { NSString::from_str(s).sizeWithAttributes(Some(&look)) }.width;
    let widths: Vec<f64> = (1..=12).map(|left| width(&views::menu_number(left, 12))).collect();
    let still = widths.iter().all(|w| (w - widths[0]).abs() < 0.01);
    check!(format!("the number is always {:.2} points wide", widths[0]), still && widths[0] > 10.0);
    check!("one that began short stays short", views::menu_number(9, 9) == "9");
    check!("and at the end there is none", views::menu_number(0, 12).is_empty());
}

// MARK: Updates

/// GitHub's description of a release, reduced to what we read.
fn release_json(version: &str, asset: &str, url: &str) -> String {
    format!(
        r#"{{"tag_name":"v{version}","body":"- **Faster** search.\n- See [#12](https://x.y).","assets":[
        {{"name":"other.txt","browser_download_url":"https://x.y/other.txt"}},
        {{"name":"{asset}","browser_download_url":"{url}"}}]}}"#
    )
}

fn release(version: &str) -> Release {
    let asset = format!("Copylatch-{version}.zip");
    let url = format!("https://github.com/Antka5/Copylatch/releases/download/v{version}/{asset}");
    update::parse(release_json(version, &asset, &url).as_bytes()).expect("a valid release")
}

fn updates(mtm: MainThreadMarker, dir: &Path) {
    let good = release("99.0.0");
    check!("a release is read", good.version.to_string() == "99.0.0" && good.notes == "• Faster search.\n• See #12.");
    let refused = |json: String| update::parse(json.as_bytes()).is_none();
    let zip = "Copylatch-99.0.0.zip";
    check!("a file from elsewhere is refused", refused(release_json("99.0.0", zip, "https://example.com/a.zip")));
    check!("a release without the app is refused", refused(release_json("99.0.0", "a.zip", "https://x.y/a.zip")));
    check!("an answer that is not a release is refused", refused("[]".into()) && refused("oops".into()));

    let u = app().updates();
    let window = || u.window().map(|w| w.window());
    let close = |index: usize| {
        if let Some(w) = u.window() {
            w.click(index);
        }
        spin(mtm, 0.1);
    };
    u.offer(good.clone(), None, false);
    let seen = window().is_some_and(|w| w.isVisible());
    check!("a new version opens a window", seen);
    if HIDDEN.with(Cell::get) {
        println!("skip: hidden windows never take the keyboard");
    } else {
        check!("which does not take the keyboard", window().is_some_and(|w| !w.isKeyWindow()));
    }
    close(1);
    check!("remind me later closes it", window().is_none() && app().settings().skipped_version.is_empty());
    u.offer(good.clone(), None, false);
    close(0);
    check!("skip remembers the version", window().is_none() && app().settings().skipped_version == "99.0.0");
    u.offer(good.clone(), None, false);
    check!("a skipped version stays quiet", window().is_none());
    u.offer(release("99.0.1"), None, false);
    check!("the one after it does not", window().is_some());
    close(1);
    u.offer(good, None, true);
    check!("asking shows a skipped version too", window().is_some());
    close(1);

    let same = release(&update::current().to_string());
    u.told.take();
    u.offer(same.clone(), None, false);
    check!("no news, no window", window().is_none() && u.told.borrow().is_empty());
    u.offer(same, None, true);
    check!("unless the user asked", window().is_none() && !u.told.borrow().is_empty());

    // The whole way, with a local file in place of GitHub.
    let feed = dir.join("feed.json");
    let url = format!("file://{}", dir.join(zip).display());
    std::fs::write(&feed, release_json("99.0.0", zip, &url)).expect("feed");
    let wait = |done: &dyn Fn() -> bool| {
        for _ in 0..100 {
            if done() {
                return true;
            }
            spin(mtm, 0.05);
        }
        false
    };
    app().apply(Settings { last_update_check: 0, ..app().settings() });
    // SAFETY: no other thread reads the environment at this point.
    unsafe { std::env::set_var("COPYLATCH_FEED", format!("file://{}", feed.display())) };
    u.check(true);
    check!("checking finds the new version", wait(&|| window().is_some()));
    check!("and remembers when", system::now() - app().settings().last_update_check < 10_000);
    close(1);
    u.told.take();
    // SAFETY: as above, the previous check is over.
    unsafe { std::env::set_var("COPYLATCH_FEED", "file:///nowhere.json") };
    u.check(true);
    check!("a failed check says so", wait(&|| !u.told.borrow().is_empty()) && window().is_none());
    let expected = format!("{}\n{}", tr().cannot_look, tr().check_connection);
    check!("and what to do, not what curl printed", *u.told.borrow() == expected);
    u.told.take();
    u.check(false);
    spin(mtm, 0.5);
    check!("but only when the user asked", u.told.borrow().is_empty());

    app().apply(Settings::default());
    let setting = app().settings().check_updates;
    app().open_settings();
    if let Some(p) = app().prefs() {
        p.click_daily_check();
    }
    check!("the daily check can be turned off", setting && !app().settings().check_updates);
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

// MARK: Menus

/// The items of a menu: title, action and shortcut. A separator has no title.
fn items(menu: &NSMenu) -> Vec<(String, String, String)> {
    let name = |i: &NSMenuItem| i.action().map_or(String::new(), |a| a.name().to_string_lossy().into_owned());
    menu.itemArray().iter().map(|i| (i.title().to_string(), name(&i), i.keyEquivalent().to_string())).collect()
}

/// The items of a menu that do something, with their keys as they are given to macOS.
fn keys_in(menu: &NSMenu) -> Vec<(String, String)> {
    let written = |i: &NSMenuItem| {
        let (key, flags) = (i.keyEquivalent().to_string(), i.keyEquivalentModifierMask());
        let down = [
            (NSEventModifierFlags::Control, "⌃"),
            (NSEventModifierFlags::Option, "⌥"),
            (NSEventModifierFlags::Shift, "⇧"),
            (NSEventModifierFlags::Command, "⌘"),
        ];
        let down: String = down.iter().filter(|(f, _)| flags.contains(*f)).map(|(_, s)| *s).collect();
        if key.is_empty() { key } else { down + &key }
    };
    let real = menu.itemArray().iter().filter(|i| i.action().is_some()).collect::<Vec<_>>();
    real.iter().map(|i| (i.title().to_string(), written(i))).collect()
}

/// Chooses from the menus without opening them: an open menu would show up on the
/// screen and wait there for a real click.
fn menus(mtm: MainThreadMarker) {
    let (gear, icon) = (app().gear_menu(), app().icon_menu());
    let item = |title: &str, action: &str, key: &str| (title.to_string(), action.to_string(), key.to_string());
    let expected = [
        item(tr().new_text, "newText:", "n"),
        item("", "", ""),
        item(tr().about_copylatch, "openAbout:", ""),
        item(tr().look_for_updates, "checkUpdates:", ""),
        item(tr().open_settings, "openSettings:", ","),
        item("", "", ""),
        item(tr().quit, "quit:", ""),
    ];
    check!("the menu of the gear has the usual items of an app", items(&gear) == expected);
    let command = |index| gear.itemAtIndex(index).map(|i| i.keyEquivalentModifierMask());
    let given = [0, 4].iter().all(|i| command(*i) == Some(NSEventModifierFlags::Command));
    check!("with ⌘N next to a new text and ⌘, to the settings", given);
    let mut same = expected.to_vec();
    same[0].2.clear();
    same[4].2.clear();
    check!("the menu of the icon ends with the same ones", items(&icon).ends_with(&same[2..]));
    check!("and begins with a new text too", items(&icon)[0] == same[0]);
    let shortcuts = |menu: &NSMenu| -> Vec<_> { keys_in(menu).into_iter().filter(|i| !i.1.is_empty()).collect() };
    let opens = |keys: &str| vec![(tr().open_history.to_string(), keys.to_string())];
    check!("and says how else to open the panel, but no keys that only work there", shortcuts(&icon) == opens("⇧⌘c"));
    let every = modifier::CONTROL | modifier::OPTION | modifier::SHIFT | modifier::COMMAND;
    app().apply(Settings { hotkey: Hotkey { key_code: 111, modifiers: every }, ..app().settings() });
    check!("also with a key that has a name", shortcuts(&app().icon_menu()) == opens("⌃⌥⇧⌘\u{F70F}"));
    app().apply(Settings { hotkey: Settings::default().hotkey, ..app().settings() });
    app().set_shortcut_refused(true);
    check!("not one that macOS refused", shortcuts(&app().icon_menu()).is_empty());
    app().set_shortcut_refused(false);
    for menu in [&gear, &icon] {
        menu.update();
        let real = || menu.itemArray().iter().filter(|i| !i.isSeparatorItem()).collect::<Vec<_>>();
        check!("every item can be chosen", real().iter().all(|i| i.isEnabled()));
        let icons = real().iter().filter(|i| i.image().is_some()).count();
        check!(
            "and has an icon where menus have them",
            icons == if available!(macos = 26.0) { real().len() } else { 0 }
        );
    }

    // Quit is the one left out: it would end the tests too.
    let is_open = || app().with_panel(|_| ()).is_some();
    let choose = |index: isize| {
        app().open_panel(false);
        spin(mtm, 0.05);
        let button = app().with_panel(|p| p.gear()).flatten().expect("the gear");
        let opens = button.action().is_some_and(|a| a.name() == c"openMenu:") && button.target().is_some();
        let label = button.accessibilityLabel().map(|l| l.to_string());
        // SAFETY: the constant is AppKit's own.
        let role = button.accessibilityRole().is_some_and(|r| *r == *unsafe { NSAccessibilityMenuButtonRole });
        check!("the gear opens a menu, and says so", opens && role && label.as_deref() == Some(tr().settings_and_more));
        app().gear_menu().performActionForItemAtIndex(index);
        spin(mtm, 0.3);
    };
    let page = || app().prefs().map(|p| (p.page_name(), p.window().frame().size));
    let close = || {
        if let Some(p) = app().prefs() {
            p.window().close();
        }
        spin(mtm, 0.1);
    };
    choose(2);
    let about = page();
    check!("About opens its page", about.as_ref().is_some_and(|p| p.0 == tr().about) && !is_open());
    close();
    choose(4);
    let first = page();
    check!("Settings opens the first page", first.as_ref().is_some_and(|p| p.0 == tr().general) && !is_open());
    app().open_about();
    spin(mtm, 0.6);
    check!("About turns the page of an open window", about.is_some() && page() == about && about != first);
    app().open_settings();
    spin(mtm, 0.1);
    check!("Settings leaves it where it is", page() == about);
    close();

    // Still the feed that does not exist, from the tests of the updates.
    let told = &app().updates().told;
    told.take();
    choose(3);
    check!("Check for Updates closes the panel", !is_open());
    let answered = (0..100).any(|_| {
        spin(mtm, 0.05);
        !told.borrow().is_empty()
    });
    check!("and gives an answer", answered);
    told.take();

    app().open_panel(false);
    spin(mtm, 0.05);
    press(mtm, 43, ",", NSEventModifierFlags::Command);
    check!("⌘, still opens the settings right away", app().prefs().is_some() && !is_open());
    close();
}

// MARK: Sharing

fn newest() -> i64 {
    app().store().rows(&Query::default(), None).expect("rows")[0].id
}

/// What would be shared, and the process that shares it, without its menu.
fn sharing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    app().store().clear().expect("cleared");
    let shared = |items: &[Item]| {
        copy(mtm, board, "Notes", items);
        let id = newest();
        let clip = app().store().clip(id).expect("clip").expect("exists");
        app().can_share(&clip).then(|| app().to_share(id))
    };
    let text = Contents::Text("Nota da\ncondividere".into());
    check!("a text is shared as it is", shared(&[&[(uti::TEXT, b"Nota da\ncondividere")]]) == Some(Some(text)));
    let link = Contents::Link("https://example.com/a".into());
    check!("a link as an address", shared(&[&[(uti::TEXT, b"https://example.com/a ")]]) == Some(Some(link)));
    check!("only formatting is not offered", shared(&[&[(uti::HTML, b"<b>Solo HTML</b>")]]).is_none());

    let [one, two] = [1, 2].map(|seed| painting(64, 48, seed, NSBitmapImageFileType::PNG));
    let pictures = shared(&[&[(uti::PNG, &one)], &[(uti::PNG, &two)]]);
    let pictures = match pictures {
        Some(Some(Contents::Files(f))) => f,
        _ => Vec::new(),
    };
    let read: Vec<_> = pictures.iter().filter_map(|f| std::fs::read(f).ok()).collect();
    check!("every picture of a clip as a file", read == [one, two]);

    let paths = ["Relazione finale.txt", "bozza.txt"].map(|n| dir.join(n));
    paths.iter().for_each(|p| std::fs::write(p, "testo").expect("sample file"));
    let urls = paths.each_ref().map(|p| format!("file://{}", p.display()).replace(' ', "%20"));
    let files: [Item; 2] = [&[(uti::FILE_URL, urls[0].as_bytes())], &[(uti::FILE_URL, urls[1].as_bytes())]];
    check!("every file of a clip", shared(&files) == Some(Some(Contents::Files(paths.to_vec()))));
    std::fs::remove_file(&paths[0]).expect("deleted");
    let left = Contents::Files(vec![paths[1].clone()]);
    check!("without the ones that are gone", app().to_share(newest()) == Some(left));
    std::fs::remove_file(&paths[1]).expect("deleted");
    check!("and nothing when they all are", app().to_share(newest()).is_none());
    app().open_panel(false);
    app().share(newest());
    check!("then no menu opens", app().shares().count() == 0 && app().with_panel(|_| ()).is_none());

    // A process that shows nothing, for a second.
    shared(&[&[(uti::PNG, &painting(80, 60, 3, NSBitmapImageFileType::PNG))]]);
    let id = newest();
    let files = || app().image_files(id, 0);
    let exists = |f: &[PathBuf]| !f.is_empty() && f.iter().all(|f| f.exists());
    REHEARSAL.set(("--hidden", 1.0));
    HELPER.store(0, Relaxed);
    app().open_panel(false);
    app().share(id);
    check!("sharing closes the panel", app().with_panel(|_| ()).is_none() && app().shares().count() == 1);
    let written = files();
    check!("another process does it", wait(mtm, &|| running(HELPER.load(Relaxed))));
    app().delete(&[id]);
    app().clear();
    check!("its files stay as long as it runs, even without the clip", exists(&written) && app().shares().count() == 1);
    check!("then it quits by itself", wait(mtm, &|| app().shares().count() == 0) && !running(HELPER.load(Relaxed)));
    app().purge();
    check!("its files last a little longer", exists(&written));
    app().clear();
    check!("and go away with the history", !written.iter().any(|f| f.exists()));
    // As when Messages takes over, in a window of its own.
    REHEARSAL.set(("--handed-over", 0.0));
    let start = std::time::Instant::now();
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Ancora una nota")]]);
    app().share(newest());
    let handed = (0..300).any(|_| {
        spin(mtm, 0.05);
        app().shares().count() == 0
    });
    let seconds = start.elapsed().as_secs_f64();
    check!(format!("handed over to another app, it lasts a little ({seconds:.0} s)"), handed && seconds > 9.0);
    REHEARSAL.set(("--hidden", 0.0));
}

fn running(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    pid != 0 && unsafe { libc::kill(pid as i32, 0) } == 0
}

/// Opens and closes the real menu, on the screen. Nothing is chosen, and nothing sent.
/// Keep off the mouse: a click elsewhere, or on the menu, is not what it expects.
fn share_menu(mtm: MainThreadMarker, board: &NSPasteboard) {
    const SECONDS: f64 = 1.5;
    /// With the menu in this process, the first one alone leaves 6 MB.
    const MAX_LEFT_MB: f64 = 3.0;
    let front = || NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier());
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Testo di prova")]]);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(1600, 1000, 1, NSBitmapImageFileType::PNG))]]);
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    REHEARSAL.set(("--shown", SECONDS));
    let cycle = |id: i64| {
        autoreleasepool(|_| app().open_panel(false));
        spin(mtm, 0.2);
        HELPER.store(0, Relaxed);
        let behind = front();
        let start = std::time::Instant::now();
        autoreleasepool(|_| app().share(id));
        let helper = || HELPER.load(Relaxed);
        let forward = wait(mtm, &|| helper() != 0 && front() == Some(helper() as i32));
        let ready = start.elapsed().as_millis();
        spin(mtm, SECONDS * 0.8);
        let (ours, theirs) = (footprint(), footprint_of(helper() as i32));
        let ended = wait(mtm, &|| app().shares().count() == 0);
        let back = wait(mtm, &|| front() == behind);
        println!("     in front after {ready} ms, {theirs:.1} MB, while we take {ours:.1} MB");
        [forward, ended, back]
    };
    // The panel alone fills a few caches the first times.
    for _ in 0..5 {
        autoreleasepool(|_| app().open_panel(false));
        spin(mtm, 0.2);
        autoreleasepool(|_| app().close_panel());
        spin(mtm, 0.1);
    }
    let before = settled(mtm);
    println!("     before the menu: {before:.1} MB");
    let mut rounds = vec![cycle(ids[0])];
    let once = settled(mtm);
    rounds.extend((1..5).map(|i| cycle(ids[i % ids.len()])));
    let after = settled(mtm);
    println!("     after opening it once: {once:.1} MB, five times: {after:.1} MB");
    check!("the menu comes to the front", rounds.iter().all(|r| r[0]));
    check!("its process quits once it is closed", rounds.iter().all(|r| r[1]));
    check!("the app behind it comes back", rounds.iter().all(|r| r[2]));
    check!(format!("it leaves less than {MAX_LEFT_MB} MB"), after - before < MAX_LEFT_MB);
}

fn tool(program: &str, args: &[&OsStr]) -> bool {
    std::process::Command::new(program).args(args).output().is_ok_and(|o| o.status.success())
}

/// A small made-up app, signed on the spot.
fn make_app(at: &Path, id: &str, version: &str) {
    let contents = at.join("Contents");
    std::fs::create_dir_all(contents.join("MacOS")).expect("bundle");
    std::fs::copy("/usr/bin/true", contents.join("MacOS/Copylatch")).expect("program");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
        <key>CFBundleExecutable</key><string>Copylatch</string><key>CFBundlePackageType</key><string>APPL</string>
        <key>CFBundleIdentifier</key><string>{id}</string>
        <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
    );
    std::fs::write(contents.join("Info.plist"), plist).expect("plist");
    let sign = ["--force", "--sign", "-"].map(OsStr::new);
    assert!(tool("/usr/bin/codesign", &[&sign[..], &[at.as_os_str()]].concat()), "signing");
}

fn zip_app(app: &Path, zip: &Path) {
    let pack = ["-c", "-k", "--keepParent"].map(OsStr::new);
    assert!(tool("/usr/bin/ditto", &[&pack[..], &[app.as_os_str(), zip.as_os_str()]].concat()), "zip");
}

/// Whether a made-up app is the new one, and whole.
fn is_two(at: &Path) -> bool {
    let plist = std::fs::read_to_string(at.join("Contents/Info.plist")).unwrap_or_default();
    plist.contains("<string>2.0.0</string>") && at.join("Contents/MacOS/Copylatch").exists()
}

/// Whether an app was whole each time somebody looked, while `what` went on. Its version may
/// change, but it can never be missing.
fn always_whole(app: &Path, what: &dyn Fn()) -> bool {
    let stop = AtomicBool::new(false);
    std::thread::scope(|threads| {
        let watching = threads.spawn(|| {
            let mut whole = true;
            while !stop.load(Relaxed) {
                let plist = std::fs::read_to_string(app.join("Contents/Info.plist")).unwrap_or_default();
                whole &= plist.ends_with("</plist>") && app.join("Contents/MacOS/Copylatch").exists();
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
            whole
        });
        what();
        stop.store(true, Relaxed);
        watching.join().expect("it only looks")
    })
}

/// Swaps made-up apps.
fn replacing(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let root = dir.join("updates");
    let installed = root.join("Applications/Copylatch.app");
    make_app(&installed, "test.copylatch", "1.0.0");
    check!("a copy built from source updates by hand", Place::at(&installed).is_none());
    let place = || Place::trusting(&installed, "identifier \"test.copylatch\"");
    let two = Version::parse("2.0.0").expect("a version");
    let begin = Cell::new(true);
    let attempt = |name: &str, id: &str, version: &str, damage: bool| {
        let source = root.join(name).join("Copylatch.app");
        make_app(&source, id, version);
        if damage {
            std::fs::write(source.join("Contents/MacOS/Copylatch"), "something else").expect("damage");
        }
        let zip = root.join(format!("{name}.zip"));
        zip_app(&source, &zip);
        let work = update::work_dir(&installed).expect("work folder");
        let done = update::replace(&zip, &work, two, &place(), &|| begin.get());
        let _ = std::fs::remove_dir_all(&work);
        done
    };
    let untouched = || installed.exists() && !is_two(&installed);
    check!("someone else's app is refused", attempt("other", "test.other", "2.0.0", false).is_err() && untouched());
    check!("a damaged app is refused", attempt("damaged", "test.copylatch", "2.0.0", true).is_err() && untouched());
    check!(
        "an unexpected version is refused",
        attempt("old", "test.copylatch", "0.9.0", false).is_err() && untouched()
    );
    begin.set(false);
    check!("so is any, once cancelled", attempt("late", "test.copylatch", "2.0.0", false).is_err() && untouched());
    begin.set(true);
    let folder = root.join("Applications");
    let lock = |mode| std::fs::set_permissions(&folder, PermissionsExt::from_mode(mode)).expect("permissions");
    let locked = || {
        lock(0o555);
        // The folder to work in is another one, and still there.
        begin.get()
    };
    let zip = root.join("late.zip");
    let work = update::work_dir(&installed).expect("work folder");
    let done = update::replace(&zip, &work, two, &place(), &locked);
    lock(0o755);
    check!("without the permission nothing moves", done.is_err() && untouched() && !work.join("old.app").exists());
    let _ = std::fs::remove_dir_all(&work);

    // Halfway through it stops for a while, if there is a halfway.
    PAUSE.store(300, Relaxed);
    let done = Cell::new(false);
    let whole = always_whole(&installed, &|| done.set(attempt("new", "test.copylatch", "2.0.0", false).is_ok()));
    check!("a genuine update takes its place", done.get());
    check!("and is complete", is_two(&installed));
    check!("the app is there at every moment", whole);
    PAUSE.store(0, Relaxed);

    std::fs::remove_dir_all(&installed).expect("removed");
    make_app(&installed, "test.copylatch", "1.0.0");
    NO_SWAP.store(true, Relaxed);
    let done = attempt("moved", "test.copylatch", "2.0.0", false);
    NO_SWAP.store(false, Relaxed);
    check!("a disk that cannot swap gets the update too", done.is_ok() && is_two(&installed));
    crossing(&root);
    flushes(&root);
}

/// Another version takes the place of the app while an update is on its way.
fn crossing(root: &Path) {
    let installed = root.join("Applications/Copylatch.app");
    let has = |version: &str| {
        let plist = std::fs::read_to_string(installed.join("Contents/Info.plist")).unwrap_or_default();
        plist.contains(&format!("<string>{version}</string>")) && installed.join("Contents/MacOS/Copylatch").exists()
    };
    let zips = ["2.0.0", "3.0.0"].map(|version| {
        let (app, zip) = (root.join(version).join("Copylatch.app"), root.join(format!("{version}.zip")));
        make_app(&app, "test.copylatch", version);
        zip_app(&app, &zip);
        (version, zip)
    });
    for (no_swap, late) in [(false, false), (false, true), (true, false), (true, true)] {
        for [slow, fast] in [[0, 1], [1, 0]] {
            let _ = std::fs::remove_dir_all(&installed);
            make_app(&installed, "test.copylatch", "1.0.0");
            let place = Place::trusting(&installed, "identifier \"test.copylatch\"");
            let update = |(version, zip): &(&str, PathBuf), begin: &dyn Fn() -> bool| {
                let work = update::work_dir(&installed).expect("work folder");
                let version = Version::parse(version).expect("a version");
                let done = update::replace(zip, &work, version, &place, begin);
                let _ = std::fs::remove_dir_all(&work);
                done
            };
            NO_SWAP.store(no_swap, Relaxed);
            let (other, its_place, its_bundle) = (zips[fast].clone(), place.clone(), installed.clone());
            let overtake = move || {
                let work = update::work_dir(&its_bundle).expect("work folder");
                let version = Version::parse(other.0).expect("a version");
                update::replace(&other.1, &work, version, &its_place, &|| true).expect("the faster one");
                let _ = std::fs::remove_dir_all(&work);
            };
            let done = if late {
                MEANWHILE.set(Some(Box::new(overtake)));
                update(&zips[slow], &|| true)
            } else {
                update(&zips[slow], &|| {
                    overtake();
                    true
                })
            };
            NO_SWAP.store(false, Relaxed);
            let how = if no_swap { "two moves" } else { "a swap" };
            let when = if late { "right before" } else { "meanwhile" };
            check!(
                format!("{} stays, installed {when} {how} to {}", zips[fast].0, zips[slow].0),
                done.is_err() && has(zips[fast].0)
            );
        }
    }

    // One takes the place of the app right before the swap, and another right before the way back.
    let _ = std::fs::remove_dir_all(&installed);
    make_app(&installed, "test.copylatch", "1.0.0");
    let place = Place::trusting(&installed, "identifier \"test.copylatch\"");
    let (bundle, aside) = (installed.clone(), root.join("aside"));
    std::fs::create_dir_all(&aside).expect("a folder");
    let install = move |version: &str| {
        std::fs::rename(&bundle, aside.join(version)).expect("out of the way");
        make_app(&bundle, "test.copylatch", version);
    };
    MEANWHILE.set(Some(Box::new(move || {
        install("3.0.0");
        MEANWHILE.set(Some(Box::new(move || install("4.0.0"))));
    })));
    let work = update::work_dir(&installed).expect("work folder");
    let done = update::replace(&zips[0].1, &work, Version::parse("2.0.0").expect("a version"), &place, &|| true);
    update::clean_up(&work);
    let kept = std::fs::read_to_string(work.join("old.app/Contents/Info.plist")).unwrap_or_default();
    check!("with two others at once, one is in place", done.is_err() && has("3.0.0"));
    check!("and the other is kept, and said where", {
        let said = done.is_err_and(|why| why.contains(&*work.to_string_lossy()));
        said && kept.contains("<string>4.0.0</string>")
    });
    let _ = std::fs::remove_dir_all(&work);
}

/// What an update writes to the disk for good, and what happens if it cannot.
fn flushes(root: &Path) {
    let installed = root.join("Applications/Copylatch.app");
    let applications = root.join("Applications");
    let zip = root.join("2.0.0.zip");
    let two = Version::parse("2.0.0").expect("a version");
    let attempt = |on_flush: OnFlush| {
        let _ = std::fs::remove_dir_all(&installed);
        make_app(&installed, "test.copylatch", "1.0.0");
        let place = Place::trusting(&installed, "identifier \"test.copylatch\"");
        let work = update::work_dir(&installed).expect("work folder");
        ON_FLUSH.set(Some(on_flush));
        let done = update::replace(&zip, &work, two, &place, &|| true);
        ON_FLUSH.set(None);
        let _ = std::fs::remove_dir_all(&work);
        (done.is_ok(), is_two(&installed), work)
    };
    for (what, error) in [("a broken disk", libc::EIO), ("a full disk", libc::ENOSPC)] {
        let (done, new, _) = attempt(Box::new(move |_| Some(error)));
        check!(format!("{what} stops the update before the app is touched"), !done && !new && installed.exists());
    }
    for error in [libc::ENOTSUP, libc::EOPNOTSUPP, libc::ENOTTY, libc::EINVAL] {
        let (done, new, _) = attempt(Box::new(move |_| Some(error)));
        check!(format!("a disk that cannot empty its memory does not: {error}"), done && new);
    }
    let its_own = applications.clone();
    let (done, new, _) = attempt(Box::new(move |path| (path == its_own).then_some(libc::EIO)));
    check!("once the new version is in place, an error does not undo it", done && new);

    let seen: Rc<RefCell<Vec<PathBuf>>> = Rc::default();
    let list = seen.clone();
    let (_, _, work) = attempt(Box::new(move |path| {
        list.borrow_mut().push(path.into());
        None
    }));
    let after = [work.join("new"), work, applications];
    check!("the folders that changed are written too", seen.borrow().ends_with(&after));

    // The last thing written before the app is touched is the folder around it.
    let (done, new, _) = attempt(Box::new(|path| {
        let program = path.join("Copylatch.app/Contents/MacOS/Copylatch");
        if path.ends_with("new") && program.exists() {
            std::fs::write(program, "something else").expect("damage");
        }
        None
    }));
    check!("the checks come after the writing", !done && !new);
}

/// A server on this Mac that answers once. It can then leave the line open, as a stalled
/// one does, and says when the other side has hung up.
fn serve(answer: Vec<u8>, stall: bool) -> (String, std::sync::mpsc::Receiver<()>) {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a server");
    let url = format!("http://{}/Copylatch-2.0.0.zip", server.local_addr().expect("its address"));
    let (send, gone) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let Ok((mut line, _)) = server.accept() else { return };
        let (mut asked, mut some) = (Vec::new(), [0; 1024]);
        while !asked.ends_with(b"\r\n\r\n") {
            match line.read(&mut some) {
                Ok(n) if n > 0 => asked.extend_from_slice(&some[..n]),
                _ => return,
            }
        }
        let _ = line.write_all(&answer);
        while stall && line.read(&mut some).is_ok_and(|n| n > 0) {}
        let _ = send.send(());
    });
    (url, gone)
}

/// What is written to the log meanwhile.
fn logged(file: &Path, what: &dyn Fn()) -> String {
    use std::os::fd::AsRawFd;
    let to = std::fs::File::create(file).expect("a file");
    // SAFETY: plain descriptors, and the standard error goes back to where it was.
    unsafe {
        let before = libc::dup(2);
        libc::dup2(to.as_raw_fd(), 2);
        what();
        libc::dup2(before, 2);
        libc::close(before);
    }
    std::fs::read_to_string(file).unwrap_or_default()
}

/// Downloads made-up updates from this Mac, in all the ways it can end.
fn downloading(mtm: MainThreadMarker, dir: &Path) {
    use std::time::{Duration, Instant};
    let root = dir.join("downloads");
    let installed = root.join("Applications/Copylatch.app");
    make_app(&installed, "test.copylatch", "1.0.0");
    let place = || Place::trusting(&installed, "identifier \"test.copylatch\"");
    let zipped = |name: &str, id: &str| {
        let (app, zip) = (root.join(name).join("Copylatch.app"), root.join(format!("{name}.zip")));
        make_app(&app, id, "2.0.0");
        zip_app(&app, &zip);
        std::fs::read(zip).expect("zip")
    };
    let (good, other) = (zipped("good", "test.copylatch"), zipped("other", "test.other"));
    let answer = |whole: &[u8], sent: usize| {
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", whole.len());
        [head.as_bytes(), &whole[..sent]].concat()
    };
    // Large enough for `curl` to write what has come so far.
    let large = format!("{} ", std::process::id()).repeat(50_000).into_bytes();
    let half = || answer(&large, large.len() / 2);
    let work = || WORK.lock().expect("a folder").clone();
    let cleared = || work().is_some_and(|w| !w.exists());
    let started = || work().is_some_and(|w| std::fs::metadata(w.join("update.zip")).is_ok_and(|m| m.len() > 0));

    let u = app().updates();
    let begin = |answer: Vec<u8>, stall: bool| {
        let (url, gone) = serve(answer, stall);
        let json = release_json("2.0.0", "Copylatch-2.0.0.zip", &url);
        u.offer(update::parse(json.as_bytes()).expect("a release"), Some(place()), true);
        u.told.take();
        WORK.lock().expect("a folder").take();
        let window = u.window().expect("the update");
        window.click(2);
        (window, gone)
    };
    let waits = |what: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !what() && start.elapsed().as_secs() < 30 {
            spin(mtm, 0.05);
        }
        what()
    };
    let untouched = || installed.exists() && !is_two(&installed);
    let failures = [
        ("a download cut short", half(), false, tr().check_connection),
        ("a stalled download", half(), true, tr().check_connection),
        ("a server that does not even answer", Vec::new(), true, tr().check_connection),
        (
            "a file that is not there",
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".into(),
            false,
            tr().bad_answer,
        ),
        ("an update signed by others", answer(&other, other.len()), false, tr().not_genuine),
    ];
    for (what, answer, stall, why) in failures {
        let (window, _gone) = begin(answer, stall);
        if stall {
            let there = !window.cancel_button().isHiddenOrHasHiddenAncestor();
            check!(format!("{what} can be cancelled"), there && window.cancel_button().isEnabled());
        }
        let start = Instant::now();
        let said = waits(&|| !u.told.borrow().is_empty());
        println!("     over after {:.1} s", start.elapsed().as_secs_f64());
        check!(format!("{what} says why"), said && *u.told.borrow() == format!("{}\n{why}", tr().update_not_installed));
        check!(format!("{what} leaves the app as it was"), untouched() && cleared());
        let back = window.cancel_button().isHiddenOrHasHiddenAncestor() && u.window().is_some();
        check!(format!("{what} can be tried again"), back);
        window.click(1);
        spin(mtm, 0.1);
    }

    let escape = |w: &NSWindow| {
        let event = key_event(w, 53, "\u{1b}", NSEventModifierFlags::empty(), false);
        event.is_some_and(|e| w.performKeyEquivalent(&e))
    };
    let quit = || {
        // SAFETY: the method takes a notification, with no object, and returns nothing.
        unsafe {
            let news = NSNotification::notificationWithName_object(ns_string!("test"), None);
            let _: () = msg_send![app(), leaving: &*news];
        }
    };
    for how in ["Cancel", "the close button", "Escape", "Quit"] {
        let (window, gone) = begin(half(), true);
        check!(format!("{how}: half a file is there"), waits(&started));
        if HIDDEN.with(Cell::get) {
            println!("skip: hidden windows are below all others");
        } else {
            check!("a busy window does not stay above the others", window.window().level() == NSNormalWindowLevel);
        }
        if how == "Cancel" {
            // SAFETY: a click with no sender is allowed.
            unsafe { window.cancel_button().performClick(None) };
        } else if how == "Escape" {
            escape(&window.window());
        } else if how == "Quit" {
            quit();
            u.close();
        } else {
            window.window().performClose(None);
        }
        check!(format!("{how} closes the window"), waits(&|| u.window().is_none()));
        check!(format!("{how} ends the download"), gone.recv_timeout(Duration::from_secs(2)).is_ok());
        // Right away: once the app has quit nobody deletes anything.
        let clean = if how == "Quit" { cleared() } else { waits(&cleared) };
        check!(format!("{how} leaves nothing behind"), clean && untouched());
        spin(mtm, 0.3);
        check!(format!("{how} is no error"), u.told.borrow().is_empty());
    }

    let (window, _gone) = begin(half(), true);
    waits(&started);
    // SAFETY: a click with no sender is allowed.
    unsafe { window.cancel_button().performClick(None) };
    quit();
    check!("quitting right after Cancel leaves nothing behind", cleared() && untouched());

    PAUSE.store(600, Relaxed);
    begin(answer(&good, good.len()), false);
    let unpacked = || work().is_some_and(|w| w.join("new/Copylatch.app/Contents/Info.plist").exists());
    check!("an update is unpacked", waits(&unpacked));
    quit();
    check!("quitting then leaves nothing behind", cleared() && untouched());
    u.close();
    spin(mtm, 0.1);

    // Where the update takes two moves, there is something to wait for.
    NO_SWAP.store(true, Relaxed);
    begin(answer(&good, good.len()), false);
    check!("for a moment there is no app", waits(&|| !installed.exists()));
    quit();
    check!("quitting then waits for the new one", is_two(&installed));
    u.close();
    spin(mtm, 0.7);
    PAUSE.store(0, Relaxed);
    let _ = std::fs::remove_dir_all(work().expect("a folder"));

    // Once the app has moved, a path that goes through it leads nowhere: neither the new
    // one nor the old one can take its place.
    std::fs::remove_dir_all(&installed).expect("removed");
    make_app(&installed, "test.copylatch", "1.0.0");
    let (url, _gone) = serve(answer(&good, good.len()), false);
    let json = release_json("2.0.0", "Copylatch-2.0.0.zip", &url);
    let lost = || Place::trusting(&installed.join("../Copylatch.app"), "identifier \"test.copylatch\"");
    u.offer(update::parse(json.as_bytes()).expect("a release"), Some(lost()), true);
    u.told.take();
    WORK.lock().expect("a folder").take();
    u.window().expect("the update").click(2);
    check!("an update that cannot be undone says so", waits(&|| !u.told.borrow().is_empty()) && !installed.exists());
    let folder = work().expect("a folder");
    let kept = folder.join("old.app");
    check!("the only copy left is kept", kept.join("Contents/MacOS/Copylatch").exists() && !is_two(&kept));
    check!("and the message says where", u.told.borrow().contains(&*folder.to_string_lossy()));
    u.close();
    spin(mtm, 0.1);
    let _ = std::fs::remove_dir_all(folder);
    make_app(&installed, "test.copylatch", "1.0.0");

    // The same while quitting, when there is nobody to tell.
    PAUSE.store(600, Relaxed);
    let (url, _gone) = serve(answer(&good, good.len()), false);
    let json = release_json("2.0.0", "Copylatch-2.0.0.zip", &url);
    u.offer(update::parse(json.as_bytes()).expect("a release"), Some(lost()), true);
    u.told.take();
    u.window().expect("the update").click(2);
    waits(&|| !installed.exists());
    let log = logged(&root.join("log.txt"), &quit);
    let folder = work().expect("a folder");
    check!("quitting then keeps the only copy too", folder.join("old.app/Contents/Info.plist").exists());
    check!("and the log says where", log.contains(&*folder.to_string_lossy()));
    u.close();
    spin(mtm, 0.1);
    check!("without a message", u.told.borrow().is_empty());
    let _ = std::fs::remove_dir_all(folder);
    make_app(&installed, "test.copylatch", "1.0.0");

    // One that was cancelled and hangs, and one that hangs too, but only once it has taken
    // the place of the app.
    PAUSE.store(9000, Relaxed);
    begin(answer(&good, good.len()), false);
    waits(&unpacked);
    let hanging = work().expect("a folder");
    check!("an update can be cancelled while it is unpacked", u.cancel());
    u.close();
    spin(mtm, 0.1);
    PAUSE.store(600, Relaxed);
    begin(answer(&good, good.len()), false);
    waits(&|| !installed.exists());
    PAUSE.store(9000, Relaxed);
    let start = Instant::now();
    quit();
    let seconds = start.elapsed().as_secs_f64();
    check!(format!("quitting does not wait for those that hang: {seconds:.1} s"), seconds < 5.6);
    check!("but does for the one that replaces the app", is_two(&installed));
    let folder = work().expect("a folder");
    check!("and the old version is left to be deleted", u.to_delete.borrow().contains(&folder));
    u.close();
    PAUSE.store(0, Relaxed);
    waits(&|| !hanging.exists());
    let _ = std::fs::remove_dir_all(work().expect("a folder"));
    std::fs::remove_dir_all(&installed).expect("removed");
    make_app(&installed, "test.copylatch", "1.0.0");

    NO_SWAP.store(false, Relaxed);

    // A link to itself cannot be read, which does not mean that nothing is there.
    let folder = root.join("unreadable");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::os::unix::fs::symlink("old.app", folder.join("old.app")).expect("a link");
    update::clean_up(&folder);
    check!("what cannot be read is not deleted", folder.exists());
    let _ = std::fs::remove_file(folder.join("old.app"));
    update::clean_up(&folder);
    check!("what is not needed is", !folder.exists());

    let (window, _gone) = begin(answer(&good, good.len()), false);
    check!("after a cancelled one, an update can be installed", waits(&|| is_two(&installed)));
    let cancel = window.cancel_button();
    check!("once the app is replaced it is too late to cancel", waits(&|| !cancel.isEnabled()) && !u.cancel());
    let close = window.window().standardWindowButton(NSWindowButton::CloseButton);
    check!("or to close the window", close.is_some_and(|b| !b.isEnabled()) && u.window().is_some());
    check!("no error either", u.told.borrow().is_empty());
    let old = work().expect("a folder").join("new/Copylatch.app");
    check!("the old version is in the folder to delete", old.exists() && !is_two(&old));
    u.close();
    spin(mtm, 0.1);
    // In the real app the next one deletes it.
    std::fs::remove_dir_all(work().expect("a folder")).expect("the old version");
}

/// Settings go to a file and come back, as they would on another Mac.
fn moving(mtm: MainThreadMarker, dir: &Path) {
    let language = strings::language();
    let (file, other) = (dir.join("Copylatch Settings.json"), dir.join("other.json"));
    let there = Settings {
        hotkey: Hotkey { key_code: 9, modifiers: modifier::CONTROL | modifier::OPTION },
        look: Look { theme: Theme::Dark, tint: Tint::Green, lines: 3, text_size: 115 },
        image_days: 7,
        ignored_apps: vec!["com.example.\"quoted\"".into(), "com.example.due".into()],
        skipped_version: "9.9.9".into(),
        ..Settings::default()
    };
    app().apply(there.clone());
    let mut pairs = settings_file::current();
    pairs.insert("language".into(), "pl".into());
    check!("settings are exported", settings_file::write(&file, &pairs).is_ok());
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    check!("without what is about this Mac", text.contains("\"image_days\"") && !text.contains("9.9.9"));
    check!("and read back as they were", settings_file::read(&file).is_ok_and(|p| p == pairs));

    app().apply(Settings::default());
    app().open_settings();
    if let Some(p) = app().prefs() {
        p.select_tab(0);
    }
    let before = app().prefs().map(|p| p.window());
    let done = settings_file::read(&file).map(|p| settings_file::apply(&p));
    // Except the apps never to save from, which are added to those of this Mac.
    let ignored_apps = [Settings::default().ignored_apps, there.ignored_apps.clone()].concat();
    let here = Settings { skipped_version: String::new(), ignored_apps, ..there };
    check!("importing them changes everything", done == Ok(Ok(())) && app().settings() == here);
    check!("the language too", strings::language() == Language::Polish);
    let window = app().prefs().map(|p| p.window());
    let page = window.as_ref().filter(|w| w.isVisible()).and_then(|w| w.contentView());
    let shown = page.is_some_and(|p| find::<NSButton>(&p).iter().any(|b| b.title().to_string() == "⌃⌥V"));
    check!("and the open window shows them", shown && before != window);

    // One that is gone since then.
    let old = settings_file::Pairs::from([("sound_name".into(), "paper".into())]);
    let taken = settings_file::apply(&old).is_ok();
    let chosen = app().prefs().and_then(|p| p.chosen_sound());
    check!("a sound of an older version becomes the nearest", taken && chosen.as_deref() == Some(tr().sounds.latch));
    let window = app().prefs().map(|p| p.window());
    let here = app().settings();

    let refused = |contents: &str| {
        std::fs::write(&other, contents).expect("a file");
        settings_file::read(&other).map_or(true, |p| settings_file::apply(&p).is_err()) && app().settings() == here
    };
    let wrong = ["", "[]", "{}", r#"{"settings":{"sound":"1"}}"#, r#"{"copylatch":"1.0.0","settings":{}}"#];
    check!("other files change nothing", wrong.into_iter().all(refused));
    check!("nor do huge ones", refused(&format!(r#"{{"copylatch":"1.0.0","x":"{}"}}"#, "x".repeat(1_000_000))));
    check!("nor files that are gone", settings_file::read(&dir.join("nowhere.json")).is_err());

    // Nobody shares a file to tell others to protect themselves less.
    strings::speak(Some(language));
    let file = |pairs: &[(&str, &str)]| -> settings_file::Pairs {
        [&[("lines", "1"), ("ignored_apps", "")], pairs]
            .concat()
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect()
    };
    let start = Settings { paste_directly: false, check_updates: true, ..here };
    // What was asked, and the settings after an answer.
    let import = |start: &Settings, pairs: &[(&str, &str)], answer: isize| {
        app().apply(start.clone());
        let question = RefCell::new(None);
        let done = settings_file::import_pairs(&file(pairs), |alert| {
            *question.borrow_mut() = Some((alert.informativeText().to_string(), keys_of(alert)));
            answer
        });
        (question.into_inner(), done.is_ok(), app().settings())
    };
    let (rest, all, cancel) = (NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertThirdButtonReturn);
    let both = [("check_updates", "0"), ("paste_directly", "1")];
    let (updates, paste) = ((tr().turns_off)(tr().daily_check), (tr().turns_on)(tr().paste_directly));
    let looks = Settings { look: Look { lines: 1, ..start.look }, ..start.clone() };

    let (asked, done, now) = import(&start, &both, rest);
    let text = asked.as_ref().map(|(text, _)| text.clone());
    check!("a file that turns off updates and turns on pasting asks", text == Some(format!("{updates}\n{paste}")));
    let keys = asked.map(|(_, keys)| keys);
    check!("return takes the rest and escape nothing", keys == Some(["\r", "", "\u{1b}"].map(String::from).to_vec()));
    check!("the rest is all but those two", done && now == looks);
    let (_, done, now) = import(&start, &both, all);
    check!("all is all", done && now == Settings { check_updates: false, paste_directly: true, ..looks.clone() });
    let (_, done, now) = import(&start, &both, cancel);
    check!("and cancel changes nothing", done && now == start);
    let asked = |start: &Settings, pairs: &[(&str, &str)]| import(start, pairs, rest).0.map(|(text, _)| text);
    check!("only what the file changes is named", {
        asked(&start, &both[..1]) == Some(updates) && asked(&start, &both[1..]) == Some(paste)
    });
    let shown = [("hide_secrets", "0")];
    check!("showing keys is named too", asked(&start, &shown) == Some((tr().turns_off)(tr().hide_secrets)));
    check!("and stays out of the rest", import(&start, &shown, rest).2 == looks);
    let open = Settings { check_updates: false, paste_directly: true, ..start.clone() };
    check!("there is no question where nothing gets worse", {
        asked(&open, &both).is_none() && asked(&open, &[("check_updates", "1"), ("paste_directly", "0")]).is_none()
    });
    check!("nor about a value that is wrong", asked(&start, &[("check_updates", "no")]).is_none());
    let (_, done, now) = import(&start, &[], all);
    check!("an empty list does not empty that of ignored apps", done && now == looks && !now.ignored_apps.is_empty());

    if let Some(w) = window {
        w.close();
    }
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    app().apply(Settings::default());
    spin(mtm, 0.6);
}

/// Keys and card numbers: in dots, in memory, and for ten minutes.
fn hiding(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path, shots: Option<&Path>) {
    const MINUTE: i64 = 60_000;
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let usual = || Settings { position: PanelPosition::Center, ..Settings::default() };
    // In two pieces, so that nobody takes this file for one with a key in it.
    let key = |end: &str| format!("{}{}{end}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6");
    let card = format!("4539 1488 {}", "0343 6467");
    let from = |app: &str, s: &str| copy(mtm, board, app, &[&[(uti::TEXT, s.as_bytes())]]);
    let text = |s: &str| from("Terminal", s);
    let start = || {
        app().close_panel();
        spin(mtm, 0.05);
        LATER.store(0, Relaxed);
        app().apply(usual());
        // Also what is pinned, which would stay the first.
        app().delete(
            &app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect::<Vec<_>>(),
        );
        app().store().clear().expect("cleared");
    };
    let first = || {
        let rows = app().store().rows(&Query::default(), None).expect("rows");
        rows.first().map(|r| app().store().clip(r.id).expect("clip").expect("exists"))
    };
    let is_hidden = || first().is_some_and(|c| c.hidden.is_some());
    let count = || app().store().rows(&Query::default(), None).expect("rows").len();
    let written = |s: &str| {
        let files = std::fs::read_dir(dir).expect("the folder").flatten().filter(|f| f.path().is_file());
        files
            .map(|f| std::fs::read(f.path()).unwrap_or_default())
            .any(|d| d.windows(s.len()).any(|w| w == s.as_bytes()))
    };
    let marked = || crate::pasteboard::marked(&crate::pasteboard::types(board));
    let pasted = || board.stringForType(ns_string!("public.utf8-plain-text")).map(|s| s.to_string());
    let side = || app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView());
    // All that the preview has written, also where VoiceOver does not go.
    let seen = || {
        let page = side().expect("a preview");
        let texts = find::<NSTextView>(&page).into_iter().map(|t| t.string().to_string());
        texts.chain(find::<NSTextField>(&page).into_iter().map(|t| t.stringValue().to_string())).collect::<Vec<_>>()
    };
    let shows = |s: &str| seen().iter().any(|t| t == s);
    let push = |title: &str| {
        let button = find::<NSButton>(&side().expect("a preview")).into_iter().find(|b| b.title().to_string() == title);
        // SAFETY: nothing is passed on.
        button.inspect(|b| unsafe { b.performClick(None) }).is_some()
    };
    let open = || {
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        see_preview(mtm);
    };
    let dots = |end: &str| format!("{}{end}", copylatch_core::hidden::DOTS);

    // What is seen, and what is not.
    start();
    let one = key("3f9a");
    text(&one);
    let clip = first().expect("a clip");
    check!("a key is hidden", clip.hidden.is_some() && clip.title.starts_with(&dots("")) && !clip.title.contains(&one));
    check!("a notification does not even have its end", {
        let said = crate::app::notification(&clip);
        said == tr().hidden_key && !said.contains("3f9a")
    });
    check!("nothing of it is on the disk", !written(&one) && !written("3f9a"));
    check!("the row says how long it has", {
        views::clip_subtitle(&clip, system::now()) == format!("Terminal · {}", (tr().minutes_left)(10))
    });
    LATER.store(MINUTE + 1000, Relaxed);
    check!("which gets shorter", views::clip_subtitle(&clip, system::now()).ends_with(&(tr().minutes_left)(9)));
    LATER.store(0, Relaxed);
    voice::heard::listen(true);
    open();
    voice::heard::take();
    let spoken = voice::describe(clip.id).expect("words");
    check!("voiceover has its last letters one by one", {
        let end = (tr().ends_with)("3 f 9 a");
        spoken == format!("{}, {end}, Terminal, {}", tr().hidden_key, (tr().minutes_left)(10))
    });
    check!("the preview has dots", shows(&clip.title) && !shows(&one));
    check!("show is a button", push(tr().show) && shows(&one));
    check!("voiceover does not find the text", {
        let page = side().expect("a preview");
        let view = find::<NSTextView>(&page).pop().expect("the text");
        view.isAccessibilityHidden() && voice::heard::take() == [tr().did_show]
    });
    check!("and so is hide", push(tr().hide) && !shows(&one) && voice::heard::take() == [tr().did_hide]);
    let menu = || {
        let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
        items(&menu).into_iter().map(|i| i.0).collect::<Vec<_>>()
    };
    let has = |title: &str| menu().iter().any(|t| t == title);
    check!("the menu has them too", has(tr().show) && has(tr().keep) && has(tr().pin));
    check!("and nothing that would write it elsewhere", !has(tr().edit) && !has(tr().rename) && !has(tr().share));
    press(mtm, 14, "e", command);
    press(mtm, 15, "r", command);
    check!("nor do the keys", app().editors().is_empty() && app().with_panel(|p| p.name_field()).flatten().is_none());
    push(tr().show);
    app().close_panel();
    open();
    check!("closing the panel hides it again", !shows(&one));
    text("altro");
    app().with_panel(|p| p.select_first());
    app().with_panel(|p| p.step(1));
    see_preview(mtm);
    push(tr().show);
    let was_shown = shows(&one);
    press(mtm, 126, "\u{F700}", none);
    press(mtm, 125, "\u{F701}", none);
    see_preview(mtm);
    check!("and so does going to another clip", was_shown && shows(&clip.title) && !shows(&one));
    check!("a search does not find it", titles("ghp").is_empty() && titles("3f9a").is_empty());

    // Used, it is marked, and has its time again.
    LATER.store(9 * MINUTE, Relaxed);
    app().use_clip(clip.id, false, false);
    check!("the pasteboard has it, for no other history", marked() && pasted().as_deref() == Some(&*one));
    LATER.store(18 * MINUTE, Relaxed);
    app().let_expired_go();
    check!("using it gives it more time", app().store().clip(clip.id).expect("read").is_some());
    LATER.store(20 * MINUTE, Relaxed);
    app().let_expired_go();
    check!("then it goes", wait(mtm, &|| app().store().clip(clip.id).expect("read").is_none()) && count() == 1);
    app().use_clip(first().expect("the other").id, false, false);
    check!("an ordinary clip has no marker", !marked());

    // With the panel open.
    start();
    text("prima");
    text(&one);
    open();
    LATER.store(11 * MINUTE, Relaxed);
    app().let_expired_go();
    check!("a selected one does not go under the hand", count() == 2 && app().deleted().is_empty());
    app().with_panel(|p| p.step(1));
    app().let_expired_go();
    check!("it goes from an open panel once another is selected", {
        wait(mtm, &|| count() == 1) && app().with_panel(|p| p.count()) == Some(1)
    });
    start();
    text(&one);
    open();
    LATER.store(11 * MINUTE, Relaxed);
    app().close_panel();
    check!("or as soon as the panel closes", wait(mtm, &|| count() == 0));

    // A menu, a button and VoiceOver are about the clip they were opened for.
    let (two, three) = (key("2222"), key("3333"));
    let kept = |id: i64| app().store().clip(id).expect("read").is_some_and(|c| c.hidden.is_none());
    let begin = || {
        start();
        [&three, &two, &one].into_iter().for_each(|k| text(k));
        open();
        app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect::<Vec<i64>>()
    };
    let next = || app().with_panel(|p| p.step(1));
    let choose = |menu: &NSMenu, title: &str| {
        let place = items(menu).iter().position(|i| i.0 == title).expect("the item");
        menu.performActionForItemAtIndex(place as isize);
    };
    let menu_of_first = || app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
    let ids = begin();
    let menu = menu_of_first();
    next();
    choose(&menu, tr().keep);
    check!("a menu keeps its own clip", kept(ids[0]) && !kept(ids[1]));
    choose(&menu, tr().delete);
    check!("and deletes only that", app().deleted().into_iter().collect::<Vec<_>>() == [ids[0]]);
    let beeps = app().beeps();
    voice::heard::take();
    [tr().keep, tr().pin, tr().copy, tr().delete].into_iter().for_each(|t| choose(&menu, t));
    check!("once it has gone it only beeps", {
        app().beeps() == beeps + 4 && !kept(ids[1]) && app().deleted().len() == 1 && voice::heard::take().is_empty()
    });
    let ids = begin();
    let menu = menu_of_first();
    next();
    choose(&menu, tr().show);
    see_preview(mtm);
    check!("show goes back to its clip", shows(&one) && app().with_panel(|p| p.chosen()) == Some(vec![ids[0]]));
    let ids = begin();
    push(tr().show);
    let menu = menu_of_first();
    next();
    choose(&menu, tr().hide);
    see_preview(mtm);
    check!("hide never shows", !shows(&one) && app().with_panel(|p| p.reveals(ids[0])) == Some(false));
    let ids = begin();
    next();
    // The preview comes a moment later.
    push(tr().keep);
    check!("a button keeps the clip of its preview", kept(ids[0]) && !kept(ids[1]));
    let ids = begin();
    let actions = app().with_panel(|p| p.spoken_actions(ids[0])).expect("the panel is open");
    let keep = actions.iter().find(|a| a.name().to_string() == tr().keep).expect("the action");
    // SAFETY: the block is alive as long as its action.
    unsafe { &*keep.handler() }.call(());
    next();
    check!("voiceover keeps the one it asked for", wait(mtm, &|| kept(ids[0]) || kept(ids[1])) && kept(ids[0]));

    // A copy that takes minutes to come.
    let slow = |s: &str, meanwhile: &dyn Fn()| {
        copy_only(board, &[&[(uti::TEXT, s.as_bytes())]]);
        HELD.store(board.changeCount(), Relaxed);
        app().check_pasteboard(origin("Terminal"));
        meanwhile();
        HELD.store(0, Relaxed);
        wait(mtm, &|| app().pending() == 0);
    };
    let hides = |hide_secrets| app().apply(Settings { hide_secrets, ..usual() });
    start();
    slow(&one, &|| hides(false));
    check!("hiding turned off meanwhile is for the next copy", is_hidden() && !written(&one));
    start();
    hides(false);
    slow(&one, &|| hides(true));
    check!("turned on meanwhile it is for this one too", is_hidden() && !written(&one));
    start();
    slow(&one, &|| LATER.store(4 * MINUTE, Relaxed));
    check!("its time is counted from the copy", {
        first().and_then(|c| c.hidden).is_some_and(|h| views::minutes_left(&h) == 6)
    });

    // Addresses are saved too.
    let address = format!("https://me:{}@example.com/", key("4444"));
    let page = format!("https://example.com/?token={}", key("4444"));
    start();
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"Pannello"), (uti::URL, address.as_bytes())]]);
    check!("a key in the copied address hides the clip", is_hidden() && !written(&key("4444")));
    start();
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"una riga"), (uti::CHROMIUM_SOURCE, page.as_bytes())]]);
    check!("one in the page only leaves out the page", {
        first().is_some_and(|c| c.hidden.is_none() && c.title == "una riga" && c.source_url.is_none())
            && !written(&key("4444"))
    });
    let picture = painting(20, 20, 7, NSBitmapImageFileType::PNG);
    start();
    copy(mtm, board, "Safari", &[&[(uti::PNG, &picture), (uti::URL, page.as_bytes()), (uti::TEXT, page.as_bytes())]]);
    check!("and so does one in the address of a picture", {
        first().is_some_and(|c| c.kind == Kind::Image && c.source_url.is_none()) && !written(&key("4444"))
    });

    // Without a plain text.
    let bare = key("7777");
    let rtf = format!("{{\\rtf1\\ansi {{\\b {bare}}}}}");
    for (kind, data) in [(uti::HTML, format!("<p><b>{bare}</b></p>")), (uti::RTF, rtf)] {
        start();
        copy(mtm, board, "Notes", &[&[(kind, data.as_bytes())]]);
        open();
        check!(format!("show has the text of {kind}"), is_hidden() && push(tr().show) && shows(&bare));
    }

    // Kept, pinned, or not a key.
    start();
    text(&one);
    open();
    check!("keep is a button", push(tr().keep) && first().is_some_and(|c| c.hidden.is_none() && c.title == one));
    check!("which says so", voice::heard::take().last().map(String::as_str) == Some(tr().did_keep));
    LATER.store(11 * MINUTE, Relaxed);
    app().let_expired_go();
    text(&one);
    check!("a kept one stays, and is not hidden again", count() == 1 && !is_hidden());
    start();
    text(&one);
    open();
    press(mtm, 35, "p", command);
    check!("so does a pinned one", first().is_some_and(|c| c.pinned && c.hidden.is_none() && c.title == one));
    start();
    for ordinary in ["9f86d081884c7d659a2feaa0c55ad015a3bf4f1b", "https://example.com/?id=4111", "ghp_", "1234 5678"] {
        text(ordinary);
        check!(format!("ordinary: {ordinary}"), !is_hidden());
    }
    text(&card);
    check!(
        "a card number is hidden",
        first().is_some_and(|c| views::hidden_name(c.hidden.as_ref().expect("hidden")) == tr().hidden_card)
    );
    text(&format!("export HOST=example.com\nexport TOKEN={one}\n"));
    check!("and a text with a key in it", first().is_some_and(|c| views::clip_title(&c) == (tr().text_with_key)(2)));
    let html = format!("<p>{}</p>", key("5678"));
    copy(mtm, board, "Terminal", &[&[(uti::HTML, html.as_bytes())]]);
    check!("also with nothing but a format", is_hidden() && !written(&key("5678")));
    app().apply(Settings { hide_secrets: false, ..usual() });
    text(&key("9999"));
    check!("not when the user does not want to", !is_hidden());

    // The ways it goes.
    start();
    text(&one);
    app().clear();
    check!("clearing the history takes it", wait(mtm, &|| count() == 0));
    text("resta");
    text(&one);
    let hidden = first().expect("a clip").id;
    open();
    app().never_save_from("com.apple.Terminal", "Terminal");
    check!("never save takes it from the list, and not the others", {
        app().deleted().contains(&hidden) && app().with_panel(|p| p.count()) == Some(1)
    });
    press(mtm, 6, "z", command);
    check!("undo brings it back", app().deleted().is_empty() && app().with_panel(|p| p.count()) == Some(2));
    app().never_save_from("com.apple.Terminal", "Terminal");
    app().close_panel();
    check!("without it, it is gone", {
        wait(mtm, &|| app().store().clip(hidden).expect("read").is_none()) && count() == 1
    });
    start();
    text(&one);
    app().apply(Settings { ignored_apps: vec!["com.apple.Terminal".into()], ..usual() });
    check!("so it is from the settings", wait(mtm, &|| count() == 0));
    start();
    text("resta");
    text(&one);
    // SAFETY: it is what macOS says when the app quits.
    unsafe {
        let news = NSNotification::notificationWithName_object(ns_string!("test"), None);
        let _: () = msg_send![app(), leaving: &*news];
    }
    check!("quitting takes it, and only it", titles("") == ["resta"]);
    check!("nothing was ever written", !written(&key("5678")) && !written(&card));

    // The disk refuses.
    start();
    text(&one);
    open();
    voice::heard::take();
    let beeps = app().beeps();
    meddle(dir, "CREATE TRIGGER refuse BEFORE INSERT ON reps BEGIN SELECT RAISE(ABORT, 'a test'); END");
    push(tr().keep);
    check!("a key that cannot be kept is not lost in silence", {
        is_hidden() && app().beeps() == beeps + 1 && voice::heard::take() == [tr().text_not_saved]
    });
    meddle(dir, "DROP TRIGGER refuse");
    voice::heard::listen(false);

    // Several, one by one: none goes away in the middle.
    start();
    let keys = ["cccc", "bbbb", "aaaa"].map(key);
    keys.iter().for_each(|k| text(k));
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    app().use_in_turn(&ids, false, false);
    LATER.store(11 * MINUTE, Relaxed);
    app().let_expired_go();
    check!("whoever waits for its turn does not go", count() == 3 && app().queue().left() == 3);
    let paste = || {
        let before = app().queue().left();
        app().set_pressing(1);
        let got = pasted();
        wait(mtm, &|| app().queue().left() < before);
        got.unwrap_or_default()
    };
    check!("and each paste gives the next one", paste() == keys[2] && paste() == keys[1]);
    LATER.store(22 * MINUTE, Relaxed);
    app().let_expired_go();
    wait(mtm, &|| count() == 1);
    check!("also after as long again", count() == 1 && app().queue().left() == 1);
    app().queue().stop();
    check!("stopped, the last one is marked", marked() && pasted().as_deref() == Some(&*keys[0]));
    check!("and what was overdue goes at once", wait(mtm, &|| count() == 0));

    // How it looks, in every language.
    let before = strings::language();
    let ns = NSApplication::sharedApplication(mtm);
    for l in Language::ALL {
        let shots = shots.filter(|_| [Language::English, Language::German, Language::Japanese].contains(&l));
        start();
        app().set_language(Some(l));
        from("Notes", "Lunch on Friday at 12:30?");
        text(&format!("export HOST=example.com\nexport TOKEN={one}\n"));
        from("Safari", &card);
        text(&one);
        for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
            ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
            open();
            spin(mtm, 0.1);
            let windows = || {
                let (main, side) = app().with_panel(|p| p.windows()).expect("the panel is open");
                [Some(main), side].into_iter().flatten().collect::<Vec<_>>()
            };
            check!(
                format!("{} has room for a hidden clip, {name}", l.name()),
                windows().iter().all(|w| cut(w).is_empty())
            );
            let shoot = |what: &str| {
                if let Some(dir) = shots {
                    spin(mtm, 0.4);
                    shoot(&windows(), &dir.join(format!("hidden-{what}-{}-{name}.png", l.code())));
                }
            };
            shoot("panel");
            push(tr().show);
            shoot("shown");
            app().close_panel();
            if let Some(dir) = shots {
                app().open_settings();
                let page = app().prefs().expect("the settings");
                page.select_tab(3);
                spin(mtm, 0.4);
                crate::selftest::shoot(&[page.window()], &dir.join(format!("hidden-settings-{}-{name}.png", l.code())));
                page.window().close();
            }
        }
    }
    app().set_language(before.into());
    ns.setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameAqua")).as_deref());
    start();
    app().apply(Settings::default());
}

/// Up to 0.3.0 the app was called ClipStack, and kept the history in a folder with that name.
fn old_name(dir: &Path) {
    let support = dir.join("support");
    let (old, new) = (support.join("ClipStack"), support.join("Copylatch"));
    let read = |folder: &Path| std::fs::read_to_string(folder.join("history.sqlite")).unwrap_or_default();
    std::fs::create_dir_all(&support).expect("folder");
    check!("a new copy starts with the new name", crate::app::history_folder(&support) == new && !new.exists());
    std::fs::create_dir(&old).expect("folder");
    std::fs::write(old.join("history.sqlite"), "from ClipStack").expect("history");
    check!("the history of ClipStack is kept", crate::app::history_folder(&support) == new && !old.exists());
    check!("with what was in it", read(&new) == "from ClipStack");
    // As when someone opens ClipStack again.
    std::fs::create_dir(&old).expect("folder");
    std::fs::write(old.join("history.sqlite"), "newer").expect("history");
    check!("and never replaced", crate::app::history_folder(&support) == new && read(&new) == "from ClipStack");
    check!("nor is the other one touched", read(&old) == "newer");
}

/// The contents of an alert, in a window of the same size: macOS does not draw the
/// alert itself until it waits for an answer.
fn shown(mtm: MainThreadMarker, alert: &NSAlert) -> Retained<NSWindow> {
    alert.layout();
    let contents = alert.window().contentView().expect("an alert has contents");
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::FullSizeContentView;
    // SAFETY: the window is owned by a Retained, which releases it.
    let window = unsafe {
        let w = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            contents.frame(),
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        w.setReleasedWhenClosed(false);
        w
    };
    window.setTitlebarAppearsTransparent(true);
    window.setContentView(Some(&contents));
    crate::app::present(&window, false);
    window
}

/// The keys that press its buttons, starting from the first.
fn keys_of(alert: &NSAlert) -> Vec<String> {
    alert.buttons().iter().map(|b| b.keyEquivalent().to_string()).collect()
}

/// How far to the right of the text of the question its check boxes begin.
fn off_text(window: &NSWindow, question: &Question) -> f64 {
    let left = |v: &NSView| v.convertRect_toView(v.alignmentRectForFrame(v.bounds()), None).origin.x;
    let detail = question.alert.informativeText();
    let texts = find::<NSTextField>(&window.contentView().expect("contents"));
    let text = texts.iter().find(|t| t.stringValue().isEqualToString(&detail)).expect("the text of the question");
    left(&question.history) - left(text)
}

/// Whoever was writing in another app goes on there after a question.
fn giving_back(mtm: MainThreadMarker) {
    if HIDDEN.with(Cell::get) {
        println!("skip: hidden, this process never takes the keyboard from the app in use");
        return;
    }
    let front = || NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier());
    let ours = std::process::id() as i32;
    let finder = NSRunningApplication::runningApplicationsWithBundleIdentifier(ns_string!("com.apple.finder"));
    let finder = finder.firstObject().expect("Finder is open");
    crate::share::give_back(mtm, Some(&finder));
    // macOS says who is in front a little before the app itself knows, and an app that
    // does not know has nothing to give back.
    let active = || NSApplication::sharedApplication(mtm).isActive();
    let behind = wait(mtm, &|| front().is_some_and(|f| f != ours) && !active());
    let before = front();
    let asked = crate::app::in_front_while(mtm, || wait(mtm, &|| front() == Some(ours) && active()));
    check!("a question comes to the front", behind && asked);
    check!("and then the app in use has the keyboard back", wait(mtm, &|| front() == before));
}

/// ⌘V comes a moment after a clip is chosen, and is only for the app it was chosen in.
fn aiming(mtm: MainThreadMarker, board: &NSPasteboard) {
    let none = NSEventModifierFlags::empty();
    let read = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string()).unwrap_or_default();
    app().clear();
    ["uno", "due", "tre"].iter().for_each(|t| copy(mtm, board, "Notes", &[&[(uti::TEXT, t.as_bytes())]]));
    let sounding = |name: &str| {
        let sound_name = name.into();
        app().apply(Settings { paste_directly: true, sound: true, sound_name, ..Settings::default() });
    };
    // The last one heard is not the one of a copy.
    sounding("dot");
    app().play_sound();
    sounding("glass");
    // The loop does not turn here, so ⌘V waits however slow the Mac is.
    let send_at_once = |window: Retained<NSWindow>, code: u16, chars: &str, flags| {
        let event = key_event(&window, code, chars, flags, false).expect("a key");
        autoreleasepool(|_| window.sendEvent(&event));
    };
    let at_once = |code: u16, chars: &str, flags| {
        send_at_once(app().with_panel(|p| p.windows().0).expect("a panel"), code, chars, flags);
    };
    let choose = |flags| {
        autoreleasepool(|_| app().open_panel(false));
        app().with_panel(|p| p.select_first());
        press(mtm, 125, "\u{F701}", none);
        at_once(36, "\r", flags);
    };
    // Whether ⌘V was pressed, with this app in front by then.
    let pressed = |then: i32| {
        PRESSED.set(0);
        let waiting = app().is_pasting();
        FRONT.set(Some(then).filter(|pid| *pid != 0));
        assert!(waiting && wait(mtm, &|| !app().is_pasting()), "a clip was chosen");
        PRESSED.get()
    };

    FRONT.set(Some(1));
    choose(none);
    check!("⌘V is pressed in the app that was in front", pressed(1) == 1 && read() == "due");
    check!("which makes no sound", app().last_sound() == Some("dot"));
    choose(none);
    check!("not if another one has come in front since then", pressed(2) == 0);
    check!(
        "the clip is there to be pasted, and heard as a copy",
        read() == "tre" && app().last_sound() == Some("glass")
    );
    choose(none);
    check!("the next one is for the new app", pressed(2) == 1 && read() == "due");

    FRONT.set(None);
    choose(none);
    check!("nor if nobody knows who is in front, not even both times", pressed(0) == 0 && read() == "tre");
    FRONT.set(Some(2));

    // Quicker than ⌘V. It is not lost: the panel stays, to choose it again.
    let id = newest();
    assert!(app().use_clip(id, false, true), "a clip to paste");
    let (first, beeps) = (read(), app().beeps());
    FRONT.set(Some(3));
    let is_open = || app().with_panel(|_| ()).is_some();
    // The second clip of the list, alone or with the third.
    let refused = [none, NSEventModifierFlags::Command, NSEventModifierFlags::Option].into_iter().all(|flags| {
        autoreleasepool(|_| app().open_panel(false));
        app().with_panel(|p| p.select_first());
        at_once(125, "\u{F701}", none);
        if flags == NSEventModifierFlags::Option {
            at_once(125, "\u{F701}", NSEventModifierFlags::Shift);
        }
        at_once(36, "\r", flags);
        is_open() && read() == first && app().is_pasting()
    });
    check!("nothing takes the place of what is about to be pasted", refused && app().beeps() == beeps + 3);
    check!("which is not pasted in the app of the second choice", pressed(3) == 0 && read() == first);
    at_once(36, "\r", none);
    check!("then the second one can be chosen", !is_open() && pressed(3) == 1 && read() != first);

    crate::voice::heard::listen(true);
    let said = |then: i32| {
        crate::voice::heard::take();
        let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
        app().use_clips(&ids[..2], false, true);
        let before = crate::voice::heard::take();
        pressed(then);
        (before, crate::voice::heard::take())
    };
    let words = |done: &str| vec![format!("{done}, {}", (tr().found)(2))];
    check!("pasting is said once, while there is a window to say it from", said(3) == (words(tr().did_paste), vec![]));
    check!("and corrected if nothing was pasted", said(2) == (words(tr().did_paste), words(tr().did_copy)));
    crate::voice::heard::listen(false);

    let edit = || {
        autoreleasepool(|_| app().open_panel(false));
        app().edit(newest());
        app().editors().into_iter().rfind(|e| !e.is_closed()).expect("a text to change")
    };
    let use_text = |text: &str| {
        let e = edit();
        e.text().setString(&NSString::from_str(text));
        e.text().didChangeText();
        send_at_once(e.window(), 36, "\r", NSEventModifierFlags::Command);
    };
    use_text("cambiato");
    check!("the same goes for a text that was changed", pressed(3) == 0 && read() == "cambiato");
    use_text("cambiato ancora");
    check!("which is pasted where it was written", pressed(3) == 1 && read() == "cambiato ancora");

    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    app().use_clips(&ids[..2], false, true);
    check!("for several clips together", pressed(4) == 0 && read() == "cambiato ancora\ncambiato");
    app().use_in_turn(&ids[..2], false, true);
    let held = pressed(5) == 0;
    check!("and for those one by one, which all wait", held && app().queue().left() == 2);
    app().queue().stop();

    // Quitting waits for ⌘V, also when there is none.
    use_text("prima di uscire");
    QUIT.set(false);
    PRESSED.set(0);
    FRONT.set(Some(6));
    NSApplication::sharedApplication(mtm).terminate(None);
    check!("quitting does not wait for ever", PRESSED.get() == 0 && wait(mtm, &|| QUIT.take()));
    FRONT.set(Some(1));
    app().apply(Settings::default());
    app().clear();
    spin(mtm, 0.6);
}

/// Removes a made-up app, with the temporary history of these tests.
fn uninstalling(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let history = dir.join("history.sqlite");
    let place = dir.join("Applications");
    // Anyone who finds it in the Trash can tell what it is.
    let bundle = place.join("Copylatch self-test.app");
    std::fs::create_dir_all(bundle.join("Contents")).expect("bundle");

    let hidden = dir.join("AppTranslocation/Copylatch.app");
    std::fs::create_dir_all(&hidden).expect("bundle");
    check!("an app in its place can go to the Trash", update::movable(&bundle));
    check!("not a copy macOS runs from a hidden folder", !update::movable(&hidden));
    let lock = |mode| std::fs::set_permissions(&place, std::fs::Permissions::from_mode(mode)).expect("permissions");
    let left = |history, settings| uninstall::left("un motivo", Keep { history, settings });
    let whole = |s: String| s.contains(tr().left_detail) && s.contains("un motivo");
    check!("what could not go can be deleted by hand with its folder", whole(left(false, false)));
    check!("but never when something in there was to be kept", {
        [(true, false), (false, true)].iter().all(|(h, s)| left(*h, *s) == "un motivo")
    });
    lock(0o500);
    check!("nor one in a folder of someone else", !update::movable(&bundle));

    let question = Question::new(mtm);
    check!("uninstalling deletes everything", question.keep() == Keep::default());
    // SAFETY: a click with no sender is allowed.
    unsafe { question.settings.performClick(None) };
    let keep = question.keep();
    check!("unless the user keeps something", keep == Keep { settings: true, history: false });
    check!("and Return does not answer", keys_of(&question.alert) == ["", "\u{1b}"]);
    check!("nor does it clear the history", keys_of(&crate::app::clear_question(mtm)) == ["", "\u{1b}"]);

    app().apply(Settings { max_mb: 250, ..Settings::default() });
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"PRIVATISSIMO")]]);
    app().toggle_pin(&[app().store().rows(&Query::parse("privatissimo"), None).expect("rows")[0].id]);
    let failed = uninstall::remove(&bundle, Keep::default()).is_err();
    check!("an app that cannot move loses nothing", failed && bundle.exists() && titles("privatissimo").len() == 1);
    lock(0o700);
    let trashed = uninstall::remove(&bundle, keep);
    let there = trashed.as_ref().is_ok_and(|p| p.join("Contents").exists() && !p.starts_with(dir));
    check!("the app goes to the Trash", there && !bundle.exists());
    if let Some(p) = trashed.ok().filter(|p| p.to_string_lossy().contains("Copylatch self-test")) {
        std::fs::remove_dir_all(p).expect("out of the Trash");
    }
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"PRIVATISSIMO, troppo tardi")]]);
    app().apply(Settings::default());
    let left: Vec<_> = std::fs::read_dir(dir).expect("folder").flatten().map(|f| f.path()).collect();
    check!("only the settings are left", left == [history.as_path()]);
    let data = std::fs::read(&history).unwrap_or_default();
    check!("with no trace of the clips", !data.windows(12).any(|w| w == b"PRIVATISSIMO"));
    let again = Store::open(&history).expect("the history");
    check!("and a new installation finds them", again.settings().is_ok_and(|s| s.max_mb == 250));

    // Preferences and caches under a made-up name, and a process that has already ended.
    let id = format!("test.copylatch.{}", std::process::id());
    let defaults = |args: &[&str]| std::process::Command::new("/usr/bin/defaults").args(args).output();
    let written = defaults(&["write", &id, "AppleLanguages", "-array", "it"]).is_ok_and(|o| o.status.success());
    let mut ended = std::process::Command::new("/usr/bin/true").spawn().expect("a process");
    ended.wait().expect("ended");
    let library = PathBuf::from(std::env::var_os("HOME").expect("home")).join("Library");
    let (file, caches) = (library.join(format!("Preferences/{id}.plist")), library.join("Caches").join(&id));
    let known = || defaults(&["read", &id]).is_ok_and(|o| o.status.success());
    std::fs::create_dir_all(caches.join("model")).expect("made-up caches");
    uninstall::clean_up(&id, ended.id(), Keep { settings: true, ..Keep::default() });
    spin(mtm, 1.0);
    check!("the caches go, and the preferences stay if asked", !caches.exists() && known());
    std::fs::create_dir_all(&caches).expect("made-up caches");
    uninstall::clean_up(&id, ended.id(), Keep::default());
    spin(mtm, 2.5);
    check!("the preferences go too, with their file", written && !known() && !file.exists() && !caches.exists());
}

// MARK: Pictures

/// Pictures come in different ways from different apps, and the mouse makes them large.
fn pictures(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    app().store().clear().expect("cleared");
    // In the middle, so the room for the preview does not depend on the pointer.
    let settings = Settings { position: copylatch_core::PanelPosition::Center, ..Settings::default() };
    app().apply(settings.clone());
    let count = |kind| app().store().rows(&Query::default(), Some(kind)).expect("rows").len();
    let offers = |t: &str| board.types().is_some_and(|all| all.iter().any(|o| o.to_string() == t));

    let shot = painting(2400, 1500, 3, NSBitmapImageFileType::PNG);
    let file = dir.join("Schermata 1@2x.png");
    std::fs::write(&file, &shot).expect("sample file");
    let url = format!("file://{}", file.display()).replace(' ', "%20");
    let shot: Item = &[(uti::FILE_URL, url.as_bytes()), (uti::PNG, &shot)];
    copy(mtm, board, "CleanShot X", &[shot]);
    let id = newest();
    let clip = app().store().clip(id).expect("clip").expect("exists");
    check!("a screenshot copied as a file is a picture", clip.kind == Kind::Image && clip.size == Some((2400, 1500)));
    check!("with its thumbnail", app().store().thumbnail(id).expect("thumb").is_some());
    check!("and found by the name of its file", titles("schermata").len() == 1);
    app().use_clip(id, false, true);
    check!("it is pasted as both", offers(uti::FILE_URL) && offers(uti::PNG));
    std::fs::remove_file(&file).expect("deleted");
    app().use_clip(id, false, true);
    check!("or just as a picture once the file is gone", !offers(uti::FILE_URL) && offers(uti::PNG));

    let icon = painting(64, 64, 1, NSBitmapImageFileType::TIFF);
    let finder: Item = &[(uti::FILE_URL, b"file:///nowhere/foto.png"), ("com.apple.icns", b"icon"), (uti::TIFF, &icon)];
    copy(mtm, board, "Finder", &[finder]);
    check!("an icon added by Finder is not the picture", (count(Kind::Image), count(Kind::File)) == (1, 1));
    let [one, two] = [2, 3].map(|seed| painting(64, 64, seed, NSBitmapImageFileType::TIFF));
    copy(mtm, board, "Mail", &[&[(uti::FILE_URL, b"file:///nowhere/logo.png"), (uti::TIFF, &one)]]);
    copy(mtm, board, "Mail", &[&[(uti::FILE_URL, b"file:///nowhere/logo.png")], &[(uti::TIFF, &two)]]);
    check!("a TIFF next to a file is, also as a separate item", (count(Kind::Image), count(Kind::File)) == (3, 1));
    app().store().clear().expect("cleared");
    app().apply(Settings { save_files: false, ..settings.clone() });
    copy(mtm, board, "Finder", &[finder]);
    copy(mtm, board, "Finder", &[finder, shot]);
    copy(mtm, board, "CleanShot X", &[shot]);
    check!("without files, screenshots are still kept", (count(Kind::Image), count(Kind::File)) == (1, 0));
    app().store().clear().expect("cleared");
    app().apply(Settings { save_images: false, ..settings.clone() });
    copy(mtm, board, "CleanShot X", &[shot]);
    check!("without images, only their file is", (count(Kind::Image), count(Kind::File)) == (0, 1));
    app().apply(settings);

    // Every preview, from the same place, without the mouse on it and with it.
    let show = |items: &[Item]| {
        copy(mtm, board, "CleanShot X", items);
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        let look = || {
            let place = preview(mtm).expect("the preview is open");
            let whole = app().with_panel(|p| p.windows().1).flatten().is_some_and(|w| cut(&w).is_empty());
            (place.size, whole && beside(place, frame()) && on_screen(mtm, place))
        };
        let (usual, usual_fits) = look();
        app().with_panel(|p| p.point_at(p.selected()));
        // Enough for those that grow to begin.
        spin(mtm, 0.3);
        let (pointed, pointed_fits) = look();
        app().close_panel();
        spin(mtm, 0.1);
        (usual, pointed, usual_fits && pointed_fits)
    };
    let (text, text_pointed, text_fits) = show(&[&[(uti::TEXT, b"solo testo")]]);
    let (icon, icon_pointed, icon_fits) = show(&[&[(uti::PNG, &painting(120, 80, 2, NSBitmapImageFileType::PNG))]]);
    let (shot, large, large_fits) = show(&[shot]);
    let (scroll, tall, tall_fits) = show(&[&[(uti::PNG, &painting(900, 4500, 5, NSBitmapImageFileType::PNG))]]);
    check!("pictures are small without the mouse", [icon, shot, scroll].iter().all(|s| s.width == text.width));
    check!(format!("and large under it ({} × {})", large.width, large.height), {
        large.width > shot.width && large.height > shot.height
    });
    check!("a small one is not blown up, nor a text", icon_pointed == icon && text_pointed == text);
    check!(format!("a tall one uses the height of the screen ({})", tall.height), tall.height > large.height);
    check!("previews stay on the screen, beside the panel, and whole", {
        text_fits && icon_fits && large_fits && tall_fits
    });
    app().apply(Settings::default());
}

// MARK: Text in images

/// Waits for the reading process. The first one ever, or after an update of macOS,
/// prepares the model and takes long.
fn wait_long(mtm: MainThreadMarker, what: &dyn Fn() -> bool) -> bool {
    let start = std::time::Instant::now();
    while !what() {
        if start.elapsed().as_secs() > 400 {
            return false;
        }
        spin(mtm, 0.05);
    }
    true
}

/// Reads all the images, without the pauses that there are when nobody uses the Mac.
fn read_all(mtm: MainThreadMarker) -> bool {
    wait_long(mtm, &|| {
        app().reader().read_others();
        !app().reader().is_busy() && app().store().unread_image().expect("images").is_none()
    })
}

/// Reads text in made-up images, with the real process that does it.
fn reading(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let (white, black) = (NSColor::whiteColor(), NSColor::blackColor());
    let page = |lines: &[&str]| written(1600, 900, 32.0, Some(&white), &black, lines);
    let copy_png = |png: &[u8]| {
        copy(mtm, board, "CleanShot X", &[&[(uti::PNG, png)]]);
        app().store().rows(&Query::default(), None).expect("rows")[0].id
    };
    let found = |q: &str| -> Vec<i64> {
        app().store().rows(&Query::parse(q), None).expect("rows").iter().map(|r| r.id).collect()
    };
    let text_of = |id: i64| app().store().image_text(id).expect("text").unwrap_or_default();

    let bill = page(&["Perché la città è così bella?", "Fattura n. 4821 del 12 marzo"]);
    let mixed = page(&["Cannot open the file: permission denied", "会議は木曜日の午後に始まります"]);
    let (bill, mixed) = (copy_png(&bill), copy_png(&mixed));
    let photo = copy_png(&painting(1600, 1000, 1, NSBitmapImageFileType::PNG));
    check!("images are listed before anyone reads them", found("").len() == 3 && found("fattura").is_empty());
    app().reader().hold(false);
    let start = std::time::Instant::now();
    check!("the images that were already there are read", read_all(mtm));
    println!("     reading three images, the first time: {:.1} s", start.elapsed().as_secs_f64());
    check!("an image is found by its text, in Italian", found("PERCHE citta 4821") == [bill]);
    check!("in English", found("permission denied") == [mixed]);
    check!("and in Japanese", found("木曜日") == [mixed]);
    check!(
        "with its accents and its lines",
        text_of(bill) == "Perché la città è così bella?\nFattura n. 4821 del 12 marzo"
    );
    let store = |id| (app().store().is_read(id).expect("read"), app().store().has_image_text(id).expect("text"));
    check!("one without text is read and has none", store(photo) == (true, false));

    // The menu and the preview, on the image without text, then on the one with it.
    app().open_panel(false);
    let offers = |row: isize| {
        let menu = app().with_panel(|p| p.clip_menu(row)).expect("the panel is open");
        preview(mtm);
        let window = app().with_panel(|p| p.windows().1).flatten().expect("the preview is open");
        let buttons = find::<NSButton>(&window.contentView().expect("contents"));
        let button = buttons.iter().any(|b| b.title().to_string() == tr().copy_text);
        (items(&menu).iter().position(|i| i.0 == tr().copy_text), button)
    };
    check!("without text there is nothing to copy", offers(1) == (None, false));
    let (item, button) = offers(2);
    check!("with text, the menu and the preview offer it", item == Some(1) && button);
    let menu = app().with_panel(|p| p.clip_menu(3)).expect("the panel is open");
    menu.performActionForItemAtIndex(1);
    spin(mtm, 0.1);
    let types: Vec<String> = board.types().map(|t| t.iter().map(|t| t.to_string()).collect()).unwrap_or_default();
    let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    check!(
        "it copies the text and not the image",
        text.as_ref() == Some(&text_of(bill)) && !types.iter().any(|t| t == uti::PNG)
    );
    check!("and closes the panel, without pasting", app().with_panel(|_| ()).is_none());
    look_at_board(mtm, "Notes");
    check!("the text does not become another clip", found("").len() == 3 && found("")[0] == bill);

    // From here on, what is copied is read by itself.
    app().open_panel(false);
    app().with_panel(|p| p.type_text("ricevuta 77"));
    let png = page(&["Ricevuta 77"]);
    let fresh = copy_png(&png);
    check!("a new image is there before its text", !store(fresh).0 && app().with_panel(|p| p.count()) == Some(0));
    let start = std::time::Instant::now();
    let listed = || app().with_panel(|p| p.count()) == Some(1);
    check!("which reaches the open search by itself", (0..20).any(|_| wait(mtm, &listed)));
    println!("     reading one image, and showing it: {:.1} s", start.elapsed().as_secs_f64());
    app().close_panel();
    copy_png(&painting(300, 200, 3, NSBitmapImageFileType::PNG));
    read_all(mtm);
    copy_png(&png);
    check!(
        "copied again it keeps the text, and is not read twice",
        !app().reader().is_busy() && found("ricevuta") == [fresh]
    );

    // Shapes that a single look would miss.
    let lines: Vec<String> = (1..=150).map(|i| format!("Riga {i} di una pagina molto lunga")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let long = copy_png(&written(1200, 6600, 26.0, Some(&white), &black, &lines));
    let menu =
        "lampada finestra treno giardino ponte carta fiume scala vento mercato porta libro strada notte mare pietra";
    let small = copy_png(&written(2560, 1440, 13.0, Some(&white), &black, &[menu, "Archivio 2024", menu]));
    let clear = copy_png(&written(800, 300, 26.0, None, &black, &["nero su trasparente"]));
    let glass = copy_png(&written(800, 300, 26.0, None, &white, &["bianco su trasparente"]));
    let mut broken = page(&["mai letto"]);
    broken.truncate(200);
    let broken = copy_png(&broken);
    check!("odd images are read too", read_all(mtm));
    let read = text_of(long);
    let all = lines.iter().filter(|l| read.lines().any(|r| r == **l)).count();
    check!(format!("a long page is read to the end, in order ({all} of 150)"), all > 145 && read.ends_with(lines[149]));
    check!(
        "small letters on a large screen are found, each line once",
        text_of(small) == format!("{menu}\nArchivio 2024\n{menu}")
    );
    check!("so is a text on nothing, dark or light", found("trasparente") == [glass, clear]);
    check!("a damaged image is not a problem", store(broken) == (true, false));

    app().apply(Settings { read_images: false, ..app().settings() });
    let ignored = copy_png(&page(&["non leggermi"]));
    app().reader().read_others();
    check!("turned off, nothing is read", !app().reader().is_busy() && !store(ignored).0);
    check!("but what was already read stays", found("fattura") == [bill]);
    app().apply(Settings { read_images: true, ..app().settings() });
    check!("turned on again, it catches up", read_all(mtm) && found("leggermi") == [ignored]);
    app().reader().hold(true);
    abandoned(&png);
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
}

/// The reading process ends when the app does, even if it is killed.
fn abandoned(png: &[u8]) {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    let start = || {
        let program = std::env::current_exe().expect("this program");
        let pipes =
            Command::new(program).arg(crate::reader::ARGUMENT).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
        let mut child = pipes.expect("started");
        let mut input = child.stdin.take().expect("a pipe");
        input.write_all(&(png.len() as u64).to_le_bytes()).expect("sent");
        (child, input)
    };
    for (name, whole) in [("while it waits for the image", false), ("while it reads", true)] {
        let (mut child, mut input) = start();
        input.write_all(if whole { png } else { &png[..100] }).expect("sent");
        drop(input);
        let mut text = String::new();
        child.stdout.take().expect("a pipe").read_to_string(&mut text).expect("nothing");
        let failed = !child.wait().expect("ended").success();
        check!(format!("without the app the reading ends, {name}"), failed && text.is_empty());
    }
}

/// The preview, once it shows the selected clip and stands still, with a picture as
/// large as asked. It follows the selection and the mouse with a small delay.
fn settled_preview(mtm: MainThreadMarker, large: Option<bool>) -> Option<NSRect> {
    let ready = || {
        let (selected, preview) = app().with_panel(|p| (p.selected(), p.preview()))?;
        let size = preview.as_ref()?.is_large()?;
        preview.filter(|p| p.clip() == selected && large.is_none_or(|l| l == size))
    };
    wait(mtm, &|| ready().is_some());
    Some(ready()?.window().frame())
}

/// The same, whatever is in it. After a move, the one from before may still be there.
fn preview(mtm: MainThreadMarker) -> Option<NSRect> {
    spin(mtm, 0.05);
    settled_preview(mtm, None)
}

/// The same, once the mouse has made its picture large, or its absence small.
fn resized(mtm: MainThreadMarker, large: bool) -> Option<NSRect> {
    settled_preview(mtm, Some(large))
}

/// A picture is large only while the mouse is on it, and gets there step by step.
fn pointing(mtm: MainThreadMarker, board: &NSPasteboard) {
    const TITLE: isize = 0;
    app().store().clear().expect("cleared");
    copy(mtm, board, "Notes", &[&[(uti::TEXT, "Una riga dopo l'altra.\n".repeat(60).as_bytes())]]);
    for seed in [8, 9] {
        copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(2400, 1500, seed, NSBitmapImageFileType::PNG))]]);
    }
    let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    let side = || app().with_panel(|p| p.preview()).flatten().expect("the preview is open");
    let point = |row: isize| app().with_panel(|p| p.point_at_row(row));
    // Without waiting for the delays, to look at what happens in between.
    let now = || app().with_panel(|p| p.update_preview());
    // From the top: a title, two pictures and a text.
    let look = |spot: u32| {
        app().close_panel();
        let panel = Arrangement { spot: Some((spot, 100_000)), ..Arrangement::default() };
        app().apply(Settings { panel, ..Settings::default() });
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        let small = preview(mtm).expect("the preview is open");
        check!("without the mouse a picture is small", side().is_large() == Some(false));
        point(1);
        now();
        let waits = side().is_large().is_none() && side().window().frame() == small;
        check!("under the mouse it starts from there", waits || still);
        let large = resized(mtm, true).expect("it gets large");
        check!("and gets large", large.size.width > small.size.width && large.size.height > small.size.height);
        (small, large)
    };
    let (small, large) = look(950_000);
    check!("on the left of the panel, the right edge stays", small.max().x == large.max().x);
    let (small, large) = look(50_000);
    check!("on its right, the left one", small.origin.x == large.origin.x);
    app().close_panel();
    app().open_panel(false);
    point(1);
    now();
    check!("with nothing selected, it starts small too", side().window().frame() == small || still);
    check!("and gets as large", resized(mtm, true) == Some(large));

    point(2);
    now();
    check!("another picture is large right away", side().is_large() == Some(true) && side().window().frame() == large);

    // From the list to the preview, and back out.
    point(TITLE);
    check!("away from it, a picture waits a little", side().is_large() == Some(true));
    let button = NSPoint::new(20.0, 20.0);
    app().with_panel(|p| p.point_at_preview(Some(button)));
    spin(mtm, 0.5);
    check!("on the preview it stays large, also over the buttons", side().is_large() == Some(true));
    app().with_panel(|p| p.point_at_preview(None));
    check!("without the mouse it goes back", resized(mtm, false) == Some(small));
    app().with_panel(|p| p.point_at_preview(Some(button)));
    spin(mtm, 0.5);
    check!("the buttons of a small one do nothing", side().is_large() == Some(false));
    let middle = side().content().expect("a picture").mid();
    app().with_panel(|p| p.point_at_preview(Some(middle)));
    check!("the picture itself does", resized(mtm, true) == Some(large));

    // The keyboard.
    press(mtm, 126, "\u{F700}", NSEventModifierFlags::empty());
    check!("with the arrows it is small again", wait(mtm, &|| side().is_large() == Some(false)));
    check!("at once", side().window().frame() == small);

    // The menu of a clip, which keeps the mouse for itself.
    point(1);
    check!("the mouse makes it large again", resized(mtm, true) == Some(large));
    app().with_panel(|p| p.menuDidClose(&NSMenu::new(mtm)));
    check!("after a menu it is small until the mouse moves", resized(mtm, false) == Some(small));

    // Halfway.
    point(1);
    now();
    side().grow(false);
    spin(mtm, 0.06);
    point(TITLE);
    now();
    check!("it can change its mind", resized(mtm, false) == Some(small));

    // A text is left alone, wherever it was scrolled.
    point(3);
    preview(mtm);
    let text = || side().window().contentView().and_then(|v| v.subviews().firstObject()).expect("a page");
    let before = text();
    point(TITLE);
    spin(mtm, 0.5);
    check!("a text stays as it is", text() == before);
    point(1);
    now();
    let start = side().window().frame().size;
    check!("after it, a picture starts small", start == small.size || still);
    app().close_panel();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

/// How high the text of a view comes out, as its own layout has it.
fn laid_out(view: &NSTextView) -> f64 {
    let layout = view.textLayoutManager().expect("the layout of a text");
    layout.ensureLayoutForRange(&layout.documentRange());
    layout.usageBoundsForTextContainer().size.height
}

/// The corners of a view, and how thick its edge is.
fn corners(view: &NSView) -> Option<(f64, f64)> {
    view.displayIfNeeded();
    let layer = view.layer()?;
    // SAFETY: properties of CALayer, with their types.
    unsafe {
        let whole: bool = msg_send![&*layer, masksToBounds];
        whole.then(|| (msg_send![&*layer, cornerRadius], msg_send![&*layer, borderWidth]))
    }
}

/// The preview shows all of a clip, with its parts in line and at the same distance.
fn previewing(mtm: MainThreadMarker, board: &NSPasteboard) {
    const MESSAGE: &str = "Hi Marta, I moved the meeting to Thursday at ten. Please bring the signed copy with you. \
                           Talk to you tomorrow, Anna";
    const WORDS: [&str; 16] = [
        "a",
        "di",
        "the",
        "come",
        "Anna",
        "copia",
        "firmata",
        "meeting",
        "Thursday",
        "però",
        "12:30",
        "appuntamento",
        "I",
        "straightforward",
        "e-mail,",
        "casa.",
    ];
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    // Texts whose words fall everywhere on the line, and what other alphabets and code do.
    let mut seed = 7u32;
    let mut random = |below: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % below
    };
    let mut texts: Vec<String> = (0..150)
        .map(|i| (0..6 + i % 60).map(|_| WORDS[random(WORDS.len() as u32) as usize]).collect::<Vec<_>>().join(" "))
        .collect();
    texts.extend([
        MESSAGE.into(),
        "Ciao".into(),
        String::new(),
        "Una riga\n\n\ne un'altra".into(),
        "fn main() {\n\tif true {\n\t\tprintln!(\"una riga di codice piuttosto lunga\");\n\t}\n}".into(),
        "https://example.com/articles/2026/12/a-very-long-address-without-spaces?with=many&parts=of&every=kind".into(),
        "~/Documents/Progetti/Una cartella/Relazione trimestrale definitiva (copia 2).pdf\n~/Desktop/foto.png".into(),
        "来週の木曜日の会議は十時に変更しました。署名した書類を持ってきてください。よろしくお願いします。".into(),
        "تم نقل الاجتماع إلى يوم الخميس في الساعة العاشرة، يرجى إحضار النسخة الموقعة معك".into(),
        "Ci vediamo 🎉👩‍👩‍👧 alle dieci 🇮🇹 davanti alla stazione, porta 📎📎📎 e anche il caffè ☕️ per tutti".into(),
        "l".repeat(3000),
        "l ".repeat(3000),
        "W".repeat(40),
    ]);
    let (mut cut, mut loose, mut tall, mut stuck) = (Vec::new(), 0, 0, 0);
    for text_size in Look::TEXT_SIZES {
        app().apply(Settings { look: Look { text_size, ..Look::default() }, ..usual.clone() });
        for text in &texts {
            autoreleasepool(|_| {
                let (view, size) = crate::preview::text_view(mtm, text).expect("a text");
                view.setFrameSize(size);
                view.layoutSubtreeIfNeeded();
                let needed = laid_out(&find::<NSTextView>(&view)[0]);
                // A longer one scrolls.
                if size.height < needed.min(crate::preview::MAX_CONTENT) {
                    cut.push(format!("{text_size}%, {needed} in {}: {}", size.height, text::prefix(text, 60)));
                }
                loose += usize::from(size.height >= needed + 1.0);
                let scrolls = view.downcast_ref::<NSScrollView>().is_some_and(|v| v.hasVerticalScroller());
                let longer = needed > crate::preview::MAX_CONTENT;
                tall += usize::from(longer);
                stuck += usize::from(scrolls != longer);
            });
        }
    }
    check!(format!("{} of {} texts are cut", cut.len(), texts.len() * Look::TEXT_SIZES.len()), cut.is_empty());
    cut.iter().take(5).for_each(|c| println!("     {c}"));
    check!(format!("and {loose} have empty room under them"), loose == 0);
    check!(format!("only the {tall} longer ones scroll, but for {stuck}"), tall > 0 && stuck == 0);

    // In the panel.
    app().store().clear().expect("cleared");
    app().apply(usual.clone());
    let page = || app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("a page");
    let show = |items: &[Item]| {
        app().close_panel();
        copy(mtm, board, "Notes", items);
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        preview(mtm).expect("the preview is open");
        page()
    };
    let place = |view: &NSView| view.convertRect_toView(view.bounds(), None);
    let side = show(&[&[(uti::TEXT, MESSAGE.as_bytes())]]);
    let text = &find::<NSTextView>(&side)[0];
    let room = place(&text.enclosingScrollView().expect("its room"));
    check!("the end of a message is there", laid_out(text) <= room.size.height);
    // SAFETY: a text view always has its container.
    let padding = unsafe { text.textContainer() }.expect("a container").lineFragmentPadding();
    let facts = find::<NSTextField>(&side);
    let name = facts.iter().find(|f| f.stringValue().to_string() == tr().app).expect("the name of a fact");
    // Labels keep two points free on each side.
    check!("it begins over the facts", place(text).origin.x + padding == place(name).origin.x + 2.0);
    let gap = |views: &[Retained<NSButton>]| place(&views[1]).origin.x - place(&views[0]).max().x;
    check!("the buttons are as far apart as the filters", gap(&find::<NSButton>(&side)) == 6.0);

    let white = drawing(1200, 800, NSBitmapImageFileType::PNG, || {
        NSColor::whiteColor().set();
        NSBezierPath::fillRect(NSRect::new(NSPoint::ZERO, NSSize::new(1200.0, 800.0)));
    });
    let black = drawing(1200, 800, NSBitmapImageFileType::PNG, || {
        NSColor::blackColor().set();
        NSBezierPath::fillRect(NSRect::new(NSPoint::ZERO, NSSize::new(1200.0, 800.0)));
    });
    for (theme, png, own) in [(Theme::Light, &white, [255; 3]), (Theme::Dark, &black, [0; 3])] {
        app().apply(Settings { look: Look { theme, ..Look::default() }, ..usual.clone() });
        let side = show(&[&[(uti::PNG, png)]]);
        let picture = picture_of(&side);
        let pixel = picture.convertSizeFromBacking(NSSize::new(1.0, 1.0)).width;
        check!(format!("a picture has round corners, {theme:?}"), corners(&picture) == Some((8.0, pixel)));
        // SAFETY: the constant is AppKit's own.
        let image = unsafe { NSAccessibilityImageRole };
        check!("VoiceOver has its name, and knows what it is", {
            picture.isAccessibilityElement()
                && picture.accessibilityRole().is_some_and(|r| &*r == image)
                && picture.accessibilityLabel().is_some_and(|l| !l.is_empty())
        });
        check!("and an edge that stands out from it", edge(&picture, own).is_some_and(|e| contrast(e, own) >= 1.2));
    }
    app().apply(usual);
    // An eighth of the short side, as it is right now, up to 8 points.
    let round = |picture: &NSView| {
        let (size, pixel) = (picture.frame().size, picture.convertSizeFromBacking(NSSize::new(1.0, 1.0)).width);
        let radius = (size.width.min(size.height) / 8.0).min(8.0);
        corners(picture).is_some_and(|c| (c.0 - radius).abs() < 0.01 && c.1 == pixel)
    };
    for (width, height, radius) in [(16, 16, 2.0), (1240, 60, 1.5)] {
        let side = show(&[&[(uti::PNG, &painting(width, height, 1, NSBitmapImageFileType::PNG))]]);
        let picture = picture_of(&side);
        check!(format!("less round when it is small, {width} × {height}"), {
            corners(&picture).is_some_and(|c| c.0 == radius) && round(&picture)
        });
    }
    let before = picture_of(&page()).frame().size;
    app().with_panel(|p| p.point_at(p.selected()));
    resized(mtm, true).expect("it gets large");
    let large = picture_of(&page());
    check!("a strip gets rounder as it grows", large.frame().size.height > before.height && round(&large));

    // From a large picture to another one of a very different shape.
    let tall = painting(400, 2000, 2, NSBitmapImageFileType::PNG);
    let wide = painting(2000, 400, 3, NSBitmapImageFileType::PNG);
    show(&[&[(uti::PNG, &tall)]]);
    show(&[&[(uti::PNG, &wide)]]);
    app().with_panel(|p| p.point_at_row(2));
    resized(mtm, true).expect("the tall one gets large");
    app().with_panel(|p| p.point_at_row(1));
    app().with_panel(|p| p.update_preview());
    let moves = app().with_panel(|p| p.preview()).flatten().expect("the preview is open").halfway();
    let picture = picture_of(&page());
    let NSSize { width, height } = picture.frame().size;
    check!(format!("halfway a picture is not stretched, {width:.0} × {height:.0}"), {
        let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        (moves || still) && (width / height - 5.0).abs() < 0.05
    });
    check!("and has the corners of that size", round(&picture));
    resized(mtm, true).expect("the wide one is there");
    let NSSize { width, height } = picture_of(&page()).frame().size;
    check!(format!("then it is whole, {width} × {height}"), width.fract() == 0.0 && height == (width / 5.0).round());

    // From the end of what is on show to the buttons.
    app().with_panel(|p| p.extend(true));
    app().with_panel(|p| p.update_preview());
    let side = page();
    let last = |side: &NSView| {
        find::<NSTextField>(side).iter().map(|f| place(f).origin.y).fold(f64::INFINITY, f64::min)
            - place(&find::<NSButton>(side)[0]).max().y
    };
    let several = last(&side);
    let one = last(&show(&[&[(uti::TEXT, b"nota")]]));
    check!(format!("the buttons are as close to several clips ({several}) as to one ({one})"), {
        (several - one).abs() <= 2.0
    });
    app().close_panel();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

fn picture_of(side: &NSView) -> Retained<Tile> {
    find::<Tile>(side).pop().expect("a picture")
}

/// Where the panel is.
fn frame() -> NSRect {
    app().with_panel(|p| p.windows().0.frame()).expect("the panel is open")
}

/// Whether the search, the filters and the list begin on the same line. The filters are
/// all there, one after the other.
fn lined_up() -> bool {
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
fn beside(a: NSRect, b: NSRect) -> bool {
    a.origin.x >= b.max().x || a.max().x <= b.origin.x
}

fn on_screen(mtm: MainThreadMarker, a: NSRect) -> bool {
    NSScreen::screens(mtm).iter().any(|s| inside(a, s.frame()))
}

fn inside(a: NSRect, b: NSRect) -> bool {
    a.origin.x >= b.origin.x
        && a.origin.y >= b.origin.y
        && a.origin.x + a.size.width <= b.origin.x + b.size.width
        && a.origin.y + a.size.height <= b.origin.y + b.size.height
}

// MARK: Place and size

/// Where the panel is once it has taken in what was done to its window. Waits for
/// that and not for a fixed time, which a busy computer may not make.
fn arranged(mtm: MainThreadMarker) -> NSRect {
    for _ in 0..40 {
        spin(mtm, 0.1);
        if app().with_panel(|p| p.settled()) == Some(true) {
            break;
        }
    }
    frame()
}

/// Presses the mouse at a point of the panel, moves it and lets it go. Only the
/// panel sees these events: the real pointer stays where it is.
fn hold(mtm: MainThreadMarker, from: NSPoint, by: NSSize) {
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

/// Pulls the panel by a point, and says where it ends up.
fn pull(mtm: MainThreadMarker, from: NSPoint, by: f64) -> NSRect {
    let before = frame();
    hold(mtm, from, NSSize::new(by, 0.0));
    (0..20).map(|_| arranged(mtm)).find(|now| *now != before).unwrap_or(before)
}

/// Moves and resizes the panel as macOS does for whoever drags it.
fn arranging(mtm: MainThreadMarker, board: &NSPasteboard) {
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let mine = || app().settings().panel;
    let usual = Arrangement::default();
    let drag = |to: NSRect| {
        app().with_panel(|p| p.windows().0.setFrame_display(to, true));
        arranged(mtm)
    };
    let reopen = |from_icon: bool| {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(from_icon);
        app().with_panel(|p| p.select_first());
        spin(mtm, 0.05);
        frame()
    };
    let grown = |f: NSRect, width: f64, height: f64| {
        // From the bottom right corner: the top left one stays.
        let size = NSSize::new(f.size.width + width, f.size.height + height);
        NSRect::new(NSPoint::new(f.origin.x, f.origin.y - height), size)
    };
    let moved = |f: NSRect, x: f64, y: f64| NSRect::new(NSPoint::new(f.origin.x + x, f.origin.y + y), f.size);
    // The list takes what the window gives, and its rows take all of the list.
    let filled = || {
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let page = window.contentView().expect("contents");
        let list = page.subviews().iter().find_map(|v| v.downcast::<NSScrollView>().ok()).expect("the list");
        let (page, room) = (page.frame().size, list.frame().size);
        (page.width - room.width, page.height - room.height) == (16.0, 114.0)
            && wait(mtm, &|| {
                let rows = clips(&list);
                !rows.is_empty() && rows.iter().all(|c| c.frame().size.width == room.width)
            })
    };

    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    ["uno", "due"].iter().for_each(|s| text(s));
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(2400, 1500, 6, NSBitmapImageFileType::PNG))]]);
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    spin(mtm, 0.05);
    let first = frame();
    check!("the usual panel has nothing to undo", app().with_panel(|p| p.reset_button().is_none()) == Some(true));
    check!("and its list fills it", filled());
    check!("the search and the filters begin where the list does", lined_up());
    preview(mtm);
    drag(moved(first, 3.0, -2.0));
    check!("a click that slips changes nothing", mine() == usual && preview(mtm).is_some());
    let slipped = frame();
    app().with_panel(|p| p.windows().0.setFrame_display(grown(slipped, 90.0, 0.0), true));
    drag(slipped);
    check!("nor does an edge put back where it was", mine() == usual && preview(mtm).is_some());

    // The hand on it. From here on the frame is set instead, to know what to expect.
    let first = reopen(false);
    let (width, height) = (first.size.width, first.size.height);
    let moves = |x: f64, from_top: f64| {
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        page.hitTest(NSPoint::new(x, height - from_top)).expect("something there").mouseDownCanMoveWindow()
    };
    let filters = app().with_panel(|p| p.filters()).expect("the panel is open");
    let around = [4.0, (filters[0].max().x + filters[1].origin.x) / 2.0, width - 20.0];
    check!("its empty spots move it", around.iter().all(|x| moves(*x, 58.0)) && moves(30.0, height - 18.0));
    check!("what can be used does not", {
        !filters.iter().any(|f| moves(f.mid().x, 58.0)) && ![24.0, 125.0].iter().any(|y| moves(40.0, *y))
    });
    let pulled = pull(mtm, NSPoint::new(width - 1.0, height / 2.0), 100.0).size.width;
    check!("its edges can be pulled", pulled > width + 50.0 && mine().width == Some(pulled as u32));
    check!("the filters stay where they were", lined_up());
    // As a slow hand does. What is lost in rounding must not add up.
    let steps = |by: f64| {
        for _ in 0..75 {
            app().with_panel(|p| p.windows().0.setFrame_display(grown(frame(), by, 0.0), true));
        }
        lined_up()
    };
    check!("one point at a time too", steps(1.0) && steps(-1.0));
    arranged(mtm);
    app().reset_panel();

    // One edge.
    let first = reopen(false);
    let wide = drag(grown(first, 140.0, 0.0));
    check!(
        "a wider panel is remembered",
        mine() == Arrangement { width: Some(560), ..usual } && wide.size.width == 560.0
    );
    check!("the list grows with it", filled());
    let seen = preview(mtm);
    check!("the preview comes back next to it", seen.is_some_and(|p| beside(p, wide) && on_screen(mtm, p)));
    ["tre", "quattro", "cinque", "sei", "sette", "otto"].iter().for_each(|s| text(s));
    let longer = reopen(false);
    check!("a longer list still makes it taller", longer.size.width == 560.0 && longer.size.height > wide.size.height);
    check!("and it still opens in the middle", (longer.mid().x - first.mid().x).abs() <= 1.0);

    // Both, then another place.
    let large = drag(grown(longer, 20.0, 30.0));
    check!("a taller panel is remembered", mine().height == Some(large.size.height as u32) && mine().spot.is_none());
    let away = drag(moved(large, -90.0, 40.0));
    check!("and so is where it was left", mine().spot.is_some() && away == moved(large, -90.0, 40.0));
    check!("it opens there again", reopen(false) == away);
    check!("from the icon too", reopen(true) == away);
    app().store().clear().expect("cleared");
    ["uno", "due"].iter().for_each(|s| text(s));
    check!("with any number of clips", reopen(false) == away && filled());

    // Out of the screen.
    let screen = app().with_panel(|p| p.windows().0.screen()).flatten().expect("on a screen").frame();
    // Mostly inside: beyond the edge there may be another screen, which would take it.
    let out = NSPoint::new(screen.max().x - away.size.width * 0.9, screen.origin.y - away.size.height * 0.2);
    let corner = drag(NSRect::new(out, away.size));
    check!("left partly out, it comes back whole", on_screen(mtm, corner) && corner.size == away.size);
    let seen = preview(mtm);
    check!("the preview changes side", seen.is_some_and(|p| p.max().x <= corner.origin.x && on_screen(mtm, p)));
    check!("and there it stays", reopen(false) == corner);
    let cut = drag(NSRect::new(NSPoint::new(corner.origin.x, corner.origin.y - 300.0), {
        NSSize::new(corner.size.width, corner.size.height + 300.0)
    }));
    check!("pulled out, it ends at the edge", cut == corner);
    let all = drag(screen);
    let seen = preview(mtm);
    check!("it can fill the screen", all.size.width == screen.size.width && on_screen(mtm, all) && filled());
    check!("the preview is then over it", seen.is_some_and(|p| inside(p, all)));

    // Back to how it was.
    let button = app().with_panel(|p| p.reset_button()).flatten();
    check!("a button undoes all this", button.is_some());
    if let Some(b) = button {
        // SAFETY: a click with no sender is allowed.
        unsafe { b.performClick(None) };
    }
    spin(mtm, 0.3);
    check!("size and place are the usual ones", mine() == usual && frame() == first && filled());
    check!("and the button is gone", app().with_panel(|p| p.reset_button().is_none()) == Some(true));
    check!("with the preview next to it", preview(mtm).is_some_and(|p| beside(p, first)));

    // Closed in a hurry, or with odd settings.
    app().with_panel(|p| p.windows().0.setFrame_display(moved(first, 70.0, 0.0), true));
    let again = reopen(false);
    check!("closing right after a move still counts", again == moved(first, 70.0, 0.0));
    app().apply(Settings { panel: Arrangement { spot: None, width: Some(1), height: Some(1) }, ..app().settings() });
    let small = reopen(false);
    check!(format!("never too small ({} × {})", small.size.width, small.size.height), {
        filled()
            && lined_up()
            && small.size.width > 250.0
            && small.size.height > 200.0
            && small.size.width < first.size.width
    });

    // The settings tell the same story.
    drag(moved(small, 50.0, 0.0));
    let spot = mine().spot;
    app().open_settings();
    if let Some(p) = app().prefs() {
        spin(mtm, 0.1);
        check!("the settings say it opens where it was left", p.places() == (4, 3) && p.reset_button().is_some());
        let height = p.window().frame().size.height;
        p.choose_place(1);
        let other = app().settings();
        check!("another place can be chosen", other.position == PanelPosition::MenuBar && mine().spot.is_none());
        check!("which leaves its size alone", mine().width == Some(1) && p.reset_button().is_some());
        p.choose_place(3);
        check!("or the same one again", spot.is_some() && mine().spot == spot);
        if let Some(b) = p.reset_button() {
            // SAFETY: a click with no sender is allowed.
            unsafe { b.performClick(None) };
        }
        spin(mtm, 0.3);
        check!("and all undone", mine() == usual && p.places().1 == 1 && p.reset_button().is_none());
        check!("the page takes the room back", p.window().frame().size.height < height - 15.0);
        p.window().close();
    }
    spin(mtm, 0.1);
    app().open_settings();
    check!("then there are three places again", app().prefs().is_some_and(|p| p.places() == (3, 1)));
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

// MARK: Selection

/// The panel opens with nothing selected, and waits for the user to choose.
fn selecting(mtm: MainThreadMarker, board: &NSPasteboard) {
    let none = NSEventModifierFlags::empty();
    let (command, control) = (NSEventModifierFlags::Command, NSEventModifierFlags::Control);
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let count = || app().with_panel(|p| p.count());
    let selected = || {
        let id = app().with_panel(|p| p.selected()).flatten()?;
        Some(app().store().clip(id).expect("clip").expect("exists").title)
    };
    let is = |title: &str| selected().as_deref() == Some(title);
    // Waits for longer than a preview takes to open.
    let nothing = || {
        spin(mtm, 0.4);
        selected().is_none() && app().with_panel(|p| p.windows().1.is_none()) == Some(true)
    };
    let at_the_top = || {
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        let list = page.subviews().iter().find_map(|v| v.downcast::<NSScrollView>().ok()).expect("the list");
        list.documentVisibleRect().origin.y == 0.0
    };
    let reopen = |from_icon: bool| {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(from_icon);
    };
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());

    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    (1..=30).for_each(|i| text(&format!("nota {i}")));
    for (from_icon, how) in [(true, "icon"), (false, "shortcut")] {
        reopen(from_icon);
        check!(format!("from the {how}, it opens with nothing selected"), nothing() && at_the_top());
    }

    // Moving into the list.
    press(mtm, 125, "\u{F701}", none);
    check!("down selects the first clip, with its preview", is("nota 30") && preview(mtm).is_some());
    reopen(false);
    press(mtm, 126, "\u{F700}", none);
    check!("up selects the last one", is("nota 1") && !at_the_top());
    press(mtm, 48, "\t", none);
    check!("another filter starts over", nothing() && at_the_top() && count() == Some(30));
    press(mtm, 45, "n", control);
    check!("control-N is like down", is("nota 30"));
    reopen(false);
    press(mtm, 35, "p", control);
    check!("control-P is like up", is("nota 1"));

    // Searching.
    app().with_panel(|p| p.type_text("nota 2"));
    check!("a search selects its first result", is("nota 29") && count() == Some(12) && preview(mtm).is_some());
    press(mtm, 48, "\t", none);
    check!("in another filter too", is("nota 29") && count() == Some(12) && preview(mtm).is_some());
    press(mtm, 53, "\u{1b}", none);
    check!("escape clears it and the selection", nothing() && at_the_top() && count() == Some(30));
    app().with_panel(|p| p.type_text("nota 2"));
    app().with_panel(|p| p.type_text(""));
    check!("so does deleting what was typed", nothing() && at_the_top() && count() == Some(30));

    // The list changes while it is open.
    text("arrivata");
    check!("a new copy selects nothing", nothing() && count() == Some(31));
    press(mtm, 125, "\u{F701}", none);
    text("https://example.com/pagina");
    check!("nor does it move the selection", is("arrivata"));
    press(mtm, 51, "\u{7f}", command);
    check!("after deleting a clip, the next one is selected", is("nota 30") && preview(mtm).is_some());

    // The window changes.
    reopen(false);
    let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let (at, size) = (window.frame().origin, window.frame().size);
    let larger = NSSize::new(size.width + 60.0, size.height - 40.0);
    window.setFrame_display(NSRect::new(NSPoint::new(at.x - 90.0, at.y + 20.0), larger), true);
    arranged(mtm);
    check!("moving and resizing the panel opens no preview", app().settings().panel.spot.is_some() && nothing());
    app().reset_panel();
    check!("nor does undoing it", app().settings().panel == Arrangement::default() && nothing());

    // Keys with nothing selected. The clip at the top is a link.
    let before = titles("");
    press(mtm, 35, "p", command);
    press(mtm, 31, "o", command);
    press(mtm, 51, "\u{7f}", command);
    let pinned = app().store().rows(&Query::default(), None).expect("rows").iter().any(|r| r.pinned);
    check!("pin, open and delete wait for a choice", nothing() && !pinned && titles("") == before);
    press(mtm, 36, "\r", none);
    let top = Some("https://example.com/pagina");
    check!("return uses the clip at the top", pasted().as_deref() == top && app().with_panel(|_| ()).is_none());
    reopen(false);
    [0, 1].iter().for_each(|_| press(mtm, 125, "\u{F701}", none));
    press(mtm, 36, "\r", none);
    check!("or the selected one", pasted().as_deref() == Some("nota 30") && app().with_panel(|_| ()).is_none());
    text("in cima");
    reopen(false);
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 8, "c", command);
    check!("command-C does the same", pasted().as_deref() == Some("nota 30"));
    app().close_panel();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

// MARK: Editing

/// Changes texts in their own window, to paste them or for good.
fn editing(mtm: MainThreadMarker, board: &NSPasteboard) {
    let none = NSEventModifierFlags::empty();
    let (command, shift) = (NSEventModifierFlags::Command, NSEventModifierFlags::Shift);
    app().store().clear().expect("cleared");
    app().apply(Settings { paste_directly: true, position: PanelPosition::Center, ..Settings::default() });
    let long = "x".repeat(crate::editor::MAX_BYTES as usize + 1);
    let html = b"<b>Cara</b> Anna";
    let page = (uti::CHROMIUM_SOURCE, &b"https://example.com/a"[..]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, long.as_bytes())]]);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(300, 200, 3, NSBitmapImageFileType::PNG))]]);
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/uno.pdf")]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"https://example.com/")]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"Cara Anna"), (uti::HTML, html), page]]);
    let ids = || app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect::<Vec<_>>();
    let clip = |id: i64| app().store().clip(id).expect("a clip");
    let all = ids();
    let possible: Vec<bool> = all.iter().map(|id| app().can_edit(&clip(*id).expect("exists"))).collect();
    check!("texts and links can be changed, unless they are endless", possible == [true, true, false, false, false]);

    app().open_panel(false);
    press(mtm, 14, "e", command);
    check!("command-E waits for a choice", app().editors().is_empty() && app().with_panel(|_| ()).is_some());
    let menu = |row: isize| app().with_panel(|p| p.clip_menu(row)).expect("the panel is open");
    let offered = |row: isize| items(&menu(row)).iter().any(|i| i.0 == tr().edit);
    check!("the menu of a text offers it, that of a file does not", offered(1) && !offered(3));
    app().with_panel(|p| p.select_first());
    preview(mtm);
    let side = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("the preview");
    let buttons = |v: &NSView| find::<NSButton>(v).iter().map(|b| b.title().to_string()).collect::<Vec<_>>();
    check!("and so does the preview", buttons(&side).iter().any(|b| b == tr().edit));
    let panel = frame();

    // From the panel to the window of a clip, given its position in the list.
    let open = |nth: usize| {
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        (0..nth).for_each(|_| press(mtm, 125, "\u{F701}", none));
        press(mtm, 14, "e", command);
        app().editors().into_iter().rfind(|e| !e.is_closed()).expect("a text to change")
    };
    let write = |e: &Editor, s: &str| {
        let text = e.text();
        // SAFETY: what the keyboard does, where the caret is.
        let _: () =
            unsafe { msg_send![&*text, insertText: &*NSString::from_str(s), replacementRange: text.selectedRange()] };
    };
    let says = |e: &Editor| e.text().string().to_string();
    let closed = |e: &Editor| !e.window().isVisible() && wait(mtm, &|| app().editors().is_empty());
    let types = || board.types().map(|t| t.iter().map(|t| t.to_string()).collect::<Vec<_>>()).unwrap_or_default();
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string()).unwrap_or_default();
    let rich = || types().iter().any(|t| t == uti::HTML);
    let pastes = app().times_pasted();

    let e = open(0);
    let place = e.window().frame();
    check!("a window with the text takes the place of the panel", {
        app().with_panel(|_| ()).is_none() && says(&e) == "Cara Anna" && e.window().isVisible() && {
            place.origin.x == panel.origin.x && place.max().y == panel.max().y && on_screen(mtm, place)
        }
    });
    check!("ready to go on from its end", e.text().selectedRange().location == 9);
    let note = |e: &Editor| e.window().contentView().is_some_and(|v| self::says(&v, tr().edit_note));
    check!("it says that the formatting would go", note(&e));
    write(&e, ", ciao");
    let silent = app().last_sound() != Some("glass");
    app().apply(Settings { sound: true, sound_name: "glass".into(), ..app().settings() });
    press_in(mtm, e.window(), 36, "\r", command);
    check!("command-return pastes the new text", app().times_pasted() == pastes + 1 && pasted() == "Cara Anna, ciao");
    check!("without a sound, because it is there to be seen", silent && app().last_sound() != Some("glass"));
    check!("without the old formatting", !rich());
    check!("and closes the window", closed(&e));
    let now = ids();
    let new = clip(now[0]).expect("a clip");
    check!(
        "it is a clip like the others",
        now.len() == all.len() + 1 && now[1..] == all[..] && {
            new.title == "Cara Anna, ciao" && new.app_name.as_deref() == Some("Safari")
        }
    );
    check!("from the same page", new.source_url.as_deref() == Some("https://example.com/a"));

    let e = open(1);
    press_in(mtm, e.window(), 36, "\r", command);
    check!("a text left as it was keeps its formatting", rich() && pasted() == "Cara Anna" && ids().len() == now.len());

    // For good. The clip is now the first one.
    app().toggle_pin(&[all[0]]);
    let e = open(0);
    write(&e, "!");
    let before = (pasted(), app().times_pasted());
    press_in(mtm, e.window(), 1, "s", command);
    let kept = clip(all[0]).expect("a clip");
    check!("command-S changes the clip", kept.title == "Cara Anna!" && kept.pinned && ids()[0] == all[0]);
    check!("and nothing else", closed(&e) && (pasted(), app().times_pasted()) == before && ids().len() == now.len());
    check!("the formatting is gone", !app().store().is_formatted(all[0]).expect("an answer") && !note(&open(0)));
    app().editors().iter().for_each(|e| e.window().close());
    app().toggle_pin(&[all[0]]);

    // A link is a link as long as it looks like one.
    let e = open(2);
    write(&e, "pagina");
    press_in(mtm, e.window(), 1, "s", command);
    let kind = || clip(all[1]).map(|c| (c.kind, c.title));
    check!("a link can be changed", kind() == Some((Kind::Link, "https://example.com/pagina".into())));
    let e = open(2);
    write(&e, " da leggere");
    press_in(mtm, e.window(), 1, "s", command);
    check!("and becomes a text with other words", kind().is_some_and(|k| k.0 == Kind::Text));

    // Closing without having changed anything, or having.
    let e = open(0);
    press_in(mtm, e.window(), 53, "\u{1b}", none);
    check!("escape closes a text left as it was", closed(&e));
    let e = open(0);
    write(&e, "?");
    press_in(mtm, e.window(), 53, "\u{1b}", none);
    let asks = |e: &Editor| e.window().isVisible() && e.asks();
    check!("not one with changes: it asks first", asks(&e));
    press_in(mtm, e.window(), 53, "\u{1b}", none);
    check!("escape goes back to the text", !e.asks() && e.window().isVisible() && says(&e) == "Cara Anna!?");
    e.window().performClose(None);
    check!("the red button asks too", asks(&e));
    write(&e, "?");
    check!("writing goes on", !e.asks() && says(&e) == "Cara Anna!??");
    press_in(mtm, e.window(), 13, "w", command);
    check!("and so does command-W", asks(&e));
    press_in(mtm, e.window(), 13, "w", command);
    e.window().performClose(None);
    check!("which is not an answer, and neither is the red button", asks(&e));
    for (name, code, chars, flags) in
        [("return", 36, "\r", none), ("escape", 53, "\u{1b}", none), ("command-delete", 51, "\u{7f}", command)]
    {
        repeat_in(mtm, e.window(), code, chars, flags);
        check!(format!("nor is {name}, if it was already down"), asks(&e) && says(&e) == "Cara Anna!??");
        if !e.window().isVisible() {
            return;
        }
        e.window().performClose(None);
    }
    press_in(mtm, e.window(), 36, "\r", none);
    check!("return goes back to the text too", !e.asks() && e.window().isVisible() && says(&e) == "Cara Anna!??");
    repeat_in(mtm, e.window(), 53, "\u{1b}", none);
    check!("escape kept down does not ask again", !e.asks() && e.window().isVisible());
    e.window().performClose(None);
    let contents = e.window().contentView().expect("contents");
    let button = |title: &str| {
        let all = find::<NSButton>(&contents);
        let b = all.into_iter().find(|b| b.title().to_string() == title).expect("a button");
        (b.keyEquivalent().to_string(), b.convertRect_toView(b.bounds(), None).origin.x)
    };
    let (keep, discard) = (button(tr().keep_editing), button(tr().discard));
    check!("keeping is the button in blue, on the right", keep.0 == "\r" && discard.0.is_empty() && keep.1 > discard.1);
    press_in(mtm, e.window(), 51, "\u{7f}", command);
    let same = clip(all[0]).is_some_and(|c| c.title == "Cara Anna!");
    check!("command-delete throws the changes away", closed(&e) && same);

    let e = open(0);
    write(&e, "?");
    press_in(mtm, e.window(), 6, "z", command);
    check!("command-Z undoes", says(&e) == "Cara Anna!");
    press_in(mtm, e.window(), 6, "z", command | shift);
    check!("and with shift it does again", says(&e) == "Cara Anna!?");
    press_in(mtm, e.window(), 0, "a", command);
    write(&e, "  ");
    let contents = e.window().contentView().expect("contents");
    let enabled = |title: &str| {
        find::<NSButton>(&contents).iter().find(|b| b.title().to_string() == title).is_some_and(|b| b.isEnabled())
    };
    let before = (app().times_pasted(), ids());
    press_in(mtm, e.window(), 36, "\r", command);
    press_in(mtm, e.window(), 1, "s", command);
    check!("an empty text can only be left", {
        !enabled(tr().paste) && !enabled(tr().save_text) && enabled(tr().cancel) && e.window().isVisible()
    });
    check!("and does nothing", before == (app().times_pasted(), ids()));

    // One window for each text, while the history goes on.
    let again = open(0);
    check!("the same text comes back to its window", app().editors().len() == 1 && says(&again) == "  ");
    write(&e, "Cara Bea");
    let other = open(1);
    check!("another one has its own", app().editors().len() == 2 && other.clip() != e.clip());
    press_in(mtm, other.window(), 53, "\u{1b}", none);
    app().delete(&[all[0]]);
    let count = ids().len();
    press_in(mtm, e.window(), 1, "s", command);
    check!("a text is not lost with its clip", closed(&e) && ids().len() == count + 1 && titles("")[0] == "Cara Bea");

    app().apply(Settings { paste_directly: false, ..app().settings() });
    let (count, pastes) = (ids().len(), app().times_pasted());
    let e = open(0);
    write(&e, ", segreto");
    pause(true);
    press_in(mtm, e.window(), 36, "\r", command);
    check!("in a pause it is only copied", pasted() == "  Cara Bea, segreto" && ids().len() == count);
    pause(false);
    check!("and pasted only by those who want it", closed(&e) && app().times_pasted() == pastes);
    app().apply(Settings::default());
}

/// Writes texts that nobody copied: they are pinned, with a name or without.
fn writing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let none = NSEventModifierFlags::empty();
    let (command, shift) = (NSEventModifierFlags::Command, NSEventModifierFlags::Shift);
    app().clear();
    app().apply(Settings { paste_directly: true, position: PanelPosition::Center, ..Settings::default() });
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"uno"), (uti::HTML, b"<b>uno</b>")]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"due")]]);
    app().toggle_pin(&[newest()]);
    let (count, pastes) = (board.changeCount(), app().times_pasted());
    let editors = || app().editors().into_iter().filter(|e| !e.is_closed()).collect::<Vec<_>>();
    let open = || {
        app().open_panel(false);
        press(mtm, 45, "n", command);
        editors().pop().expect("a text to write")
    };
    let field = |e: &Editor| e.name_field().expect("a field for the name");
    let in_name = |e: &Editor| field(e).currentEditor().is_some();
    // Where the keyboard is, as an input method does.
    let write = |e: &Editor, s: &str| {
        let to = views::writer(&field(e)).unwrap_or_else(|| e.text());
        // SAFETY: a method of every text view.
        let _: () =
            unsafe { msg_send![&*to, insertText: &*NSString::from_str(s), replacementRange: to.selectedRange()] };
    };
    let key = |e: &Editor, code: u16, chars: &str, flags| press_in(mtm, e.window(), code, chars, flags);
    let text = |e: &Editor| e.text().string().to_string();
    let named = |e: &Editor| field(e).stringValue().to_string();
    let button = |e: &Editor, title: &str| {
        let page = e.window().contentView().expect("contents");
        find::<NSButton>(&page).into_iter().find(|b| b.title().to_string() == title)
    };
    let clips = || {
        let rows = app().store().rows(&Query::default(), None).expect("rows");
        let clip = |id: i64| app().store().clip(id).expect("a clip").expect("exists");
        rows.iter().map(|r| clip(r.id)).collect::<Vec<_>>()
    };
    let asks = |e: &Editor| e.window().isVisible() && e.asks();

    app().open_panel(false);
    let panel = frame();
    press(mtm, 45, "n", NSEventModifierFlags::Control);
    check!("control-N only moves down", editors().is_empty() && app().with_panel(|p| p.selected()).flatten().is_some());
    let e = open();
    let place = e.window().frame();
    check!("command-N opens an empty text where the panel was", {
        app().with_panel(|_| ()).is_none() && e.is_new() && text(&e).is_empty() && place.origin.x == panel.origin.x
    });
    check!("on the same top, on the screen", place.max().y == panel.max().y && on_screen(mtm, place));
    check!("called as what it is", e.window().title().to_string() == tr().new_text_title);
    check!("with the keyboard in the name", in_name(&e) && field(&e).frame().size.height > 0.0);
    let box_height = {
        // SAFETY: the field is in its window.
        let around = unsafe { field(&e).superview().and_then(|v| v.superview()) };
        around.map(|v| v.frame().size.height)
    };
    check!(format!("which is 26 points high ({box_height:?})"), box_height == Some(26.0));
    let labels = [field(&e).accessibilityLabel(), e.text().accessibilityLabel()].map(|l| l.map(|l| l.to_string()));
    check!("VoiceOver has a name for both", labels == [Some(tr().name.into()), Some(tr().text.into())]);
    check!("there is only one way to save it", {
        button(&e, tr().save_text).is_none() && button(&e, tr().copy).is_none() && button(&e, tr().paste).is_none()
    });
    let ready = |e: &Editor| button(e, tr().save_and_pin).is_some_and(|b| b.isEnabled());
    write(&e, "Risposta");
    key(&e, 36, "\r", command);
    key(&e, 1, "s", command);
    check!("a name alone is not a text", !ready(&e) && e.window().isVisible() && clips().len() == 2);
    key(&e, 48, "\t", none);
    check!("tab goes to the text", !in_name(&e) && named(&e) == "Risposta");
    write(&e, " \n ");
    check!("nor are blanks", !ready(&e));
    key(&e, 0, "a", command);
    write(&e, &" ".repeat(1000));
    let blank = !ready(&e);
    key(&e, 1, "s", command);
    check!("however many", blank && !ready(&e) && e.window().isVisible() && clips().len() == 2);
    write(&e, "🎂");
    check!("a letter after them is enough", ready(&e));
    key(&e, 0, "a", command);
    write(&e, "Buongiorno,");
    check!("words are", ready(&e));
    key(&e, 48, "\u{19}", shift);
    check!("shift-tab goes back", in_name(&e) && text(&e) == "Buongiorno,");
    key(&e, 124, "\u{F703}", none);
    write(&e, " pronta");
    key(&e, 36, "\r", none);
    check!("return goes on to the text", !in_name(&e) && e.window().isVisible() && named(&e) == "Risposta pronta");
    write(&e, "\nin allegato");
    key(&e, 6, "z", command);
    check!("command-Z is about the text", text(&e) != "Buongiorno,\nin allegato" && named(&e) == "Risposta pronta");
    // Both places have the same list of what can be undone.
    (0..12).for_each(|_| key(&e, 6, "z", command));
    let left = (text(&e), named(&e));
    check!("as many times as one likes", left == (String::new(), "Risposta pronta".into()));
    key(&e, 48, "\u{19}", shift);
    (0..12).for_each(|_| key(&e, 6, "z", command));
    key(&e, 0, "a", command);
    write(&e, "Risposta pronta");
    key(&e, 48, "\t", none);
    key(&e, 0, "a", command);
    write(&e, "Buongiorno,\nin allegato");

    let again = open();
    check!("the second time it is the same one", editors().len() == 1 && text(&again) == "Buongiorno,\nin allegato");
    app().apply(Settings { sound: true, sound_name: "glass".into(), flash_icon: true, ..app().settings() });
    let heard_before = app().last_sound();
    pause(true);
    crate::voice::heard::listen(true);
    key(&e, 1, "s", command);
    let said = crate::voice::heard::take();
    crate::voice::heard::listen(false);
    pause(false);
    let all = clips();
    check!("command-S closes it, also in a pause", !e.window().isVisible() && all.len() == 3);
    check!("it is the last of those pinned", {
        let [first, new, rest] = &all[..] else { panic!("three clips") };
        first.title == "due" && new.pinned && !rest.pinned && new.name.as_deref() == Some("Risposta pronta") && {
            new.title == "Buongiorno, in allegato" && new.app_name.is_none()
        }
    });
    check!("VoiceOver says so, once", said == [tr().did_save_and_pin]);
    check!("without a sound", app().last_sound() == heard_before);
    check!("nothing is copied or pasted", board.changeCount() == count && app().times_pasted() == pastes);

    // A sign as for a copy, but in a pause the icon says that.
    let e = open();
    key(&e, 48, "\t", none);
    write(&e, "senza nome");
    spin(mtm, 0.6);
    let rest = app().icon();
    key(&e, 36, "\r", command);
    check!("command-return does the same, and the icon blinks", {
        !e.window().isVisible() && rest == views::MenuIcon::Rest && app().icon() == views::MenuIcon::Copied
    });
    check!("without a name it shows its words", {
        clips().iter().any(|c| c.name.is_none() && c.pinned && views::clip_title(c) == "senza nome")
    });

    // One that is there already.
    let e = open();
    write(&e, "Numero");
    key(&e, 48, "\t", none);
    write(&e, "uno");
    key(&e, 1, "s", command);
    let all = clips();
    let one = all.iter().find(|c| c.title == "uno").expect("the clip");
    check!("a text of the history is pinned, not doubled", {
        all.len() == 4 && one.pinned && one.name.as_deref() == Some("Numero") && one.copies == 1
    });
    check!("and keeps its formatting", app().store().is_formatted(one.id).expect("an answer"));

    // One that has the same letters only in its code.
    copy(mtm, board, "Safari", &[&[(uti::HTML, b"<b>tre</b>")]]);
    let html = clips().iter().find(|c| !c.pinned).expect("the copy").id;
    let e = open();
    key(&e, 48, "\t", none);
    write(&e, "<b>tre</b>");
    key(&e, 1, "s", command);
    let all = clips();
    let kept = all.iter().find(|c| c.title == "<b>tre</b>").expect("what was written");
    check!("what was written is not taken for a clip with only a format", {
        let text = app().store().text(kept.id, 100).expect("a text");
        !e.window().isVisible() && kept.pinned && kept.id != html && text.as_deref() == Some("<b>tre</b>")
    });
    check!("which stays as it was", all.iter().any(|c| c.id == html && !c.pinned && c.title == "tre"));

    // One just deleted, which would go when the panel closes.
    app().open_panel(false);
    app().delete(&[one.id]);
    let e = open();
    key(&e, 48, "\t", none);
    write(&e, "uno");
    key(&e, 1, "s", command);
    spin(mtm, 0.1);
    check!("one that was deleted comes back", clips().iter().filter(|c| c.title == "uno" && c.pinned).count() == 1);

    // Closing.
    let e = open();
    key(&e, 53, "\u{1b}", none);
    check!("escape closes an empty one", !e.window().isVisible());
    let e = open();
    write(&e, "Solo il nome");
    key(&e, 53, "\u{1b}", none);
    check!("not one with a name, which asks", asks(&e));
    key(&e, 36, "\r", none);
    check!("return keeps it", !e.asks() && in_name(&e) && named(&e) == "Solo il nome");
    key(&e, 48, "\t", none);
    write(&e, "e un testo");
    e.window().performClose(None);
    check!("nor one with a text", asks(&e));
    key(&e, 53, "\u{1b}", none);
    let waits = !e.asks() && !app().settle_texts(crate::app::Leaving::Updating);
    check!("which is not lost by leaving: it asks again", waits && asks(&e));
    key(&e, 53, "\u{1b}", none);

    // When the disk refuses it.
    let before = clips().len();
    meddle(dir, "CREATE TRIGGER refuse BEFORE UPDATE ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END");
    key(&e, 1, "s", command);
    let page = e.window().contentView().expect("contents");
    check!("a text that cannot be saved stays, with the reason", {
        e.window().isVisible() && text(&e) == "e un testo" && says(&page, tr().text_not_saved)
    });
    check!("and nothing is left half done", clips().len() == before);
    meddle(dir, "DROP TRIGGER refuse");
    key(&e, 1, "s", command);
    check!("then it is saved", !e.window().isVisible() && clips().len() == before + 1);

    // From the menus.
    app().icon_menu().performActionForItemAtIndex(0);
    let e = editors().pop().expect("a text to write");
    check!("the menu of the icon opens one without the panel", {
        e.is_new() && in_name(&e) && on_screen(mtm, e.window().frame())
    });
    key(&e, 53, "\u{1b}", none);
    app().open_panel(false);
    app().gear_menu().performActionForItemAtIndex(0);
    let e = editors().pop().expect("a text to write");
    check!("and so does the one of the gear", app().with_panel(|_| ()).is_none() && e.is_new());
    key(&e, 53, "\u{1b}", none);
    check!("they all go", wait(mtm, &|| app().editors().is_empty()));
    app().store().rows(&Query::default(), None).expect("rows").iter().for_each(|r| app().delete(&[r.id]));
    app().apply(Settings::default());
}

// MARK: Dates

/// Finds clips by the day they were copied, from the menu of the calendar in the search
/// and by typing.
fn dates(mtm: MainThreadMarker, dir: &Path) {
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    let now = system::now();
    let noon = |days| system::day_start(now, days) + 12 * 3_600_000;
    // Past the pasteboard, which only knows the present.
    let mut store = Store::open(&dir.join("history.sqlite")).expect("the history");
    let clips = [
        ("adesso", now),
        ("ieri", noon(1)),
        ("la fattura", noon(5)),
        ("un preventivo", noon(20)),
        ("vecchio", noon(60)),
    ];
    for (text, at) in clips {
        let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: text.into() }];
        let (clip, kind) = Capture { reps, ..Capture::default() }.normalize().expect("a clip");
        store.insert(&clip, kind, None, at).expect("stored");
    }
    drop(store);

    app().open_panel(false);
    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let search = find::<NSSearchField>(&page).pop().expect("the search field");
    let menu = app().with_panel(|p| p.date_menu()).expect("the panel is open");
    let t = tr();
    let days = [t.copied, t.today, t.yesterday, t.last_week, t.last_month, t.another_day];
    check!("the calendar has a menu with the days", items(&menu).iter().map(|i| i.0.as_str()).eq(days));
    let typed = || search.stringValue().to_string();
    let count = || app().with_panel(|p| p.count());
    let choose = |index: isize| {
        menu.performActionForItemAtIndex(index);
        (typed(), count())
    };
    for (i, found) in [1, 1, 3, 4].into_iter().enumerate() {
        let date = t.dates[i];
        // Each one takes the place of the one before.
        check!(format!("choosing one types {date}"), choose(i as isize + 1) == (format!("{date} "), Some(found)));
    }
    check!("the first result is selected", app().with_panel(|p| p.selected()).flatten().is_some());
    // What comes before the selection, and what is selected.
    let caret = || {
        let r = search.currentEditor().expect("the field has the keyboard").selectedRange();
        let typed: Vec<u16> = typed().encode_utf16().collect();
        let part = |units: &[u16]| String::from_utf16_lossy(units);
        (part(&typed[..r.location]), part(&typed[r.location..r.location + r.length]))
    };
    check!("ready for a word after it", caret() == (typed(), String::new()));
    app().with_panel(|p| p.type_text(&format!("{}fattura", typed())));
    check!("which can be typed", count() == Some(1));
    check!("and stays with another date", choose(3) == (format!("{} fattura ", t.dates[2]), Some(1)));
    choose(5);
    let (before, day) = caret();
    check!(format!("another day starts from {before}{day}, to type over"), {
        typed() == format!("{before}{day} fattura ") && t.dates[0].starts_with(&before) && day == views::short_day(now)
    });
    press(mtm, 53, "\u{1b}", NSEventModifierFlags::empty());
    check!("escape clears all of it", (typed(), count()) == (String::new(), Some(5)));
    // From the calendar while a name is being written: the keyboard goes back to the search.
    app().with_panel(|p| p.select_first());
    press(mtm, 15, "r", NSEventModifierFlags::Command);
    let naming = name_field().is_some();
    choose(5);
    let back = name_field().is_none() && search.currentEditor().is_some();
    check!("also in place of a name, another day is there to type over", naming && back && caret() == (before, day));
    press(mtm, 53, "\u{1b}", NSEventModifierFlags::empty());
    // The panel knows the order of day and month in the region of the Mac.
    app().with_panel(|p| p.type_text(&format!("date:{}", views::short_day(noon(60)))));
    check!("a date can be typed too", count() == Some(1));
    app().with_panel(|p| p.type_text(&format!("date:{}", &views::file_stamp(noon(5))[..10])));
    check!("with the year as well", count() == Some(1));
    app().close_panel();
    spin(mtm, 0.05);

    // The second line: a narrow row cuts its end, so how many copies comes last.
    let mut clip = app().store().clip(app().store().rows(&Query::default(), None).expect("rows")[0].id);
    let clip = clip.as_mut().expect("the history").as_mut().expect("a clip");
    clip.app_name = Some("Safari".into());
    clip.source_url = Some("https://example.com/a".into());
    clip.copies = 2;
    let line = views::clip_subtitle(clip, clip.last_at);
    check!(format!("when comes right after the app: {line}"), {
        line == format!("Safari · {} · example.com · {}", tr().now, (tr().copied_times)(2))
    });
    // Noon in Greenwich, on 30 August, 30 December 2026 and 2 January 2027. The first one is
    // moved to noon of that day here, because east of there it may be the 31st already.
    let [august, december, january] = [1_788_091_200_000, 1_798_632_000_000, 1_798_891_200_000];
    let near = [0, 1, -1].map(|days| system::day_start(august, days) + 12 * 3_600_000);
    let august = near.into_iter().find(|at| views::file_stamp(*at).starts_with("2026-08-30")).expect("30 August");
    let before = strings::language();
    for l in Language::ALL {
        strings::speak(Some(l));
        let [same, last, full] =
            [views::when(august, december), views::when(august, january), views::full_date(august)];
        // Japanese may write 30/08/26.
        let year = |s: &str| s.contains("26");
        check!(format!("{} says the year only of other years: {same}, {last}, {full}", l.name()), {
            same.contains("30") && !year(&same) && year(&last) && year(&full)
        });
    }
    strings::speak(Some(before));
}

// MARK: Search field

/// What is really drawn in a search field, from left to right: where each part begins and
/// ends. macOS says where it would put them, whatever their cell answers.
fn drawn_in(field: &NSSearchField) -> Vec<(f64, f64)> {
    /// Parts further from each other than this, in points, are two. Letters are closer.
    const APART: f64 = 8.0;
    let all = field.bounds();
    let bitmap = field.bitmapImageRepForCachingDisplayInRect(all).expect("a bitmap");
    field.cacheDisplayInRect_toBitmapImageRep(all, &bitmap);
    let scale = bitmap.pixelsWide() as f64 / all.size.width;
    let light = |x: isize, y: isize| {
        let color = bitmap.colorAtX_y(x, y).expect("a pixel");
        let color = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()).expect("a color");
        (color.redComponent() + color.greenComponent() + color.blueComponent()) / 3.0 * color.alphaComponent()
    };
    let pixels = |points: f64| (points * scale) as isize;
    let middle = pixels(all.size.height / 2.0);
    // Without its round ends. There is nothing between the magnifying glass and the text.
    let paper = light(pixels(40.0), middle);
    let ink = |x: isize| (middle - pixels(5.0)..middle + pixels(5.0)).any(|y| (light(x, y) - paper).abs() > 0.1);
    let mut parts: Vec<(f64, f64)> = Vec::new();
    for x in (pixels(8.0)..pixels(all.size.width - 8.0)).filter(|x| ink(*x)) {
        let (from, to) = (x as f64 / scale, (x + 1) as f64 / scale);
        match parts.last_mut().filter(|p| from - p.1 < APART) {
            Some(last) => last.1 = to,
            None => parts.push((from, to)),
        }
    }
    parts
}

/// The parts of the search field: in line with the list, and still doing their work.
fn in_the_search(mtm: MainThreadMarker, board: &NSPasteboard) {
    const NONE: NSEventModifierFlags = NSEventModifierFlags::empty();
    app().store().clear().expect("cleared");
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    ["uno", "due"].iter().for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let field = || find::<NSSearchField>(&page()).remove(0);
    let calendar = || app().with_panel(|p| p.calendar()).flatten();
    let at = |v: &NSView| v.convertRect_toView(v.bounds(), None);
    let part = |r: NSRect| field().convertRect_toView(r, None);
    // Where the caret is before the first letter, and where the titles begin.
    let writing = || {
        let editor = field().currentEditor().and_then(|e| e.downcast::<NSTextView>().ok());
        // SAFETY: the container of a text view that is still there.
        editor.map(|e| at(&e).origin.x + unsafe { e.textContainer() }.map_or(0.0, |c| c.lineFragmentPadding()))
    };
    let title = || at(&find::<NSTextField>(&clips(&page())[0])[0]).origin.x + 2.0;

    let mut wrong = Vec::new();
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            let look = Look { lines, text_size, ..Look::default() };
            app().apply(Settings { look, ..usual.clone() });
            app().open_panel(false);
            wait(mtm, &|| clips(&page()).len() == 2);
            let (text, wanted) = (writing(), title());
            if text != Some(wanted) {
                wrong.push(format!("{lines} lines at {text_size}%: text at {text:?}, not {wanted}"));
            }
            app().close_panel();
        }
    }
    check!("what one searches is written in line with the titles", wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));

    app().apply(usual.clone());
    app().open_panel(false);
    spin(mtm, 0.1);
    let days = calendar();
    check!("the search has a calendar", days.is_some());
    if let Some(days) = &days {
        let gear = app().with_panel(|p| p.gear()).flatten().expect("the gear");
        let named = days.accessibilityLabel().is_some_and(|l| l.to_string() == tr().search_by_day);
        // SAFETY: the constant is AppKit's own.
        let menu = days.accessibilityRole().is_some_and(|r| *r == *unsafe { NSAccessibilityMenuButtonRole });
        check!("which says what it is for, and that it opens a menu", named && menu);
        let on_top = page().hitTest(at(days).mid()).is_some_and(|v| v.isDescendantOf(days));
        check!("it can be clicked, inside the field", on_top && inside(at(days), at(&field())));
        check!("over the buttons at the bottom", (at(days).mid().x - at(&gear).mid().x).abs() <= 1.0);
        if HIDDEN.with(Cell::get) {
            println!("skip: the menu would show up on this screen");
        } else {
            // SAFETY: a click with no sender is allowed.
            let open = || unsafe { days.performClick(None) };
            let wanted = [tr().today, tr().yesterday, tr().last_week, tr().last_month, tr().another_day];
            check!("a click opens its menu", menu_opened_by(&open) == wanted);
        }
    }
    // The magnifying glass has no arrow: it is there only to be seen.
    check!("the magnifying glass has no menu", field().searchMenuTemplate().is_none());

    let typed = || (field().stringValue().to_string(), app().with_panel(|p| p.count()));
    let type_uno = || [(32, "u"), (45, "n"), (31, "o")].iter().for_each(|(code, s)| press(mtm, *code, s, NONE));
    let before = writing();
    type_uno();
    check!("typing finds clips", typed() == ("uno".into(), Some(1)));
    check!("the text stays in its place", before.is_some() && writing() == before);
    // Whatever the width. The clear button is drawn where it is clicked below.
    let clear = || {
        let cell = field().cell().and_then(|c| c.downcast::<NSSearchFieldCell>().ok()).expect("its cell");
        part(cell.cancelButtonRectForBounds(field().bounds()))
    };
    let near = |a: f64, b: f64| (a - b).abs() <= 1.0;
    let apart = || {
        let (drawn, clear, left) = (drawn_in(&field()), clear(), at(&field()).origin.x);
        let days = calendar().map(|b| at(&b));
        let [glass, text, button] = drawn[..] else { return false };
        // The first letter begins a little after the point where it could.
        near(left + glass.0, 20.0)
            && near(left + text.0, title() + 1.0)
            && near(left + (button.0 + button.1) / 2.0, clear.mid().x)
            && days.is_some_and(|d| clear.max().x <= d.origin.x)
    };
    check!("glass, text, clear button and calendar are in their places", apart());
    let usual_frame = frame();
    let wide = NSRect::new(usual_frame.origin, NSSize::new(usual_frame.size.width + 150.0, usual_frame.size.height));
    app().with_panel(|p| p.windows().0.setFrame_display(wide, true));
    check!("in a wider panel too", apart() && lined_up() && writing() == before);
    app().with_panel(|p| p.windows().0.setFrame_display(usual_frame, true));
    arranged(mtm);
    press(mtm, 53, "\u{1b}", NONE);
    let ready = || writing() == before && app().with_panel(|_| ()).is_some();
    check!("escape clears it, and one can type again", typed() == (String::new(), Some(2)) && ready());
    type_uno();
    let found = typed().1 == Some(1);
    hold(mtm, clear().mid(), NSSize::ZERO);
    let empty = || typed() == (String::new(), Some(2)) && ready();
    check!("and so does its button", found && wait(mtm, &empty));

    // What VoiceOver finds: the same as in any search field of the Mac.
    let native = NSSearchField::new(mtm);
    let spoken = |f: &NSSearchField| {
        f.setStringValue(ns_string!("uno"));
        let name = |what: &str| {
            let part = asked(f.cell().as_deref()?, what)?;
            asked(&part, "AXDescription")?.downcast::<NSString>().ok().map(|s| s.to_string())
        };
        [name("AXSearchButton"), name("AXClearButton")]
    };
    let names = spoken(&field());
    check!("VoiceOver finds its usual buttons", names == spoken(&native) && names[1].is_some());
    app().close_panel();
    spin(mtm, 0.05);
    app().apply(Settings::default());
}

// MARK: Names

/// Types in the field that has the keyboard, as an input method does.
fn write(s: &str) {
    if let Some(e) = name_field().and_then(|f| f.currentEditor()) {
        // SAFETY: a method of every text view. No range means where the caret is.
        let _: () = unsafe {
            msg_send![&*e, insertText: &*NSString::from_str(s), replacementRange: NSRange::new(NSNotFound as usize, 0)]
        };
    }
}

fn name_field() -> Option<Retained<NSTextField>> {
    app().with_panel(|p| p.name_field()).flatten()
}

/// Gives clips a name, in the list.
fn naming(mtm: MainThreadMarker, board: &NSPasteboard) {
    let none = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let rename = || press(mtm, 15, "r", command);
    let enter = || press(mtm, 36, "\r", none);
    let escape = || press(mtm, 53, "\u{1b}", none);
    let is_open = || app().with_panel(|_| ()).is_some();
    let name = |id: i64| app().store().clip(id).expect("clip").expect("exists").name;
    let named = |id: i64, n: &str| name(id).as_deref() == Some(n);
    let written = || name_field().map(|f| f.stringValue().to_string());
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let shown = |s: &str| clips(&page()).iter().any(|c| says(c, s));
    let selected = || app().with_panel(|p| p.selected()).flatten();
    let searching = || {
        let field = find::<NSSearchField>(&page()).remove(0);
        name_field().is_none() && field.currentEditor().is_some()
    };
    let select = |nth: usize| {
        app().with_panel(|p| p.select_first());
        (0..nth).for_each(|_| press(mtm, 125, "\u{F701}", none));
    };

    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let iban = "IT60 X054 2811 1010 0000 0123 456";
    let png = painting(1600, 1000, 5, NSBitmapImageFileType::PNG);
    let page_of = |url: &'static str| (uti::CHROMIUM_SOURCE, url.as_bytes());
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/scan.pdf")]]);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), page_of("https://one.example/")]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"https://example.com/a")]]);
    copy(mtm, board, "Mail", &[&[(uti::TEXT, iban.as_bytes()), (uti::HTML, b"<b>IT60</b>")]]);
    let all: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();

    app().open_panel(false);
    rename();
    check!("command-R waits for a choice", name_field().is_none() && is_open());
    let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
    let item = items(&menu).iter().position(|i| i.0 == tr().rename).expect("in the menu of a clip");
    menu.performActionForItemAtIndex(item as isize);
    check!("the menu of a clip opens a field", written().as_deref() == Some("") && selected() == Some(all[0]));
    let field = name_field().expect("a field");
    check!("which shows the title it would replace", {
        field.placeholderString().is_some_and(|s| s.to_string() == iban) && field.currentEditor().is_some()
    });
    let title = find::<NSTextField>(&clips(&page())[0]).into_iter().find(|l| says(l, "")).expect("the title");
    let at = |v: &NSView| v.convertRect_toView(v.bounds(), None);
    check!("right where that was", at(&field) == at(&title));
    let usual = frame();
    let wide = NSRect::new(usual.origin, NSSize::new(usual.size.width + 90.0, usual.size.height));
    app().with_panel(|p| p.windows().0.setFrame_display(wide, true));
    check!("also when the panel is resized", {
        at(&field) == at(&title) && at(&field).size.width > 380.0 && name_field().is_some()
    });
    app().with_panel(|p| p.windows().0.setFrame_display(usual, true));
    arranged(mtm);
    write("I");
    write("BAN");
    check!(
        "typing does not search",
        written().as_deref() == Some("IBAN") && app().with_panel(|p| p.count()) == Some(4)
    );
    enter();
    check!("return gives the name", named(all[0], "IBAN") && shown("IBAN") && !shown(iban));
    check!("the panel stays, and one can search again", is_open() && searching() && selected() == Some(all[0]));
    app().with_panel(|p| p.type_text("iban"));
    check!("the name is found", selected() == Some(all[0]) && app().with_panel(|p| p.count()) == Some(1));
    app().with_panel(|p| p.type_text("x054"));
    check!("and so is what is in the clip", selected() == Some(all[0]));

    // With something in the search, and its mark in the title.
    app().with_panel(|p| p.type_text("iban"));
    let marked = || {
        spin(mtm, 0.05);
        marks(&clips(&page())[0]).len()
    };
    let before = marked();
    rename();
    check!("the marks of a search leave with the title", before == 1 && marked() == 0);
    escape();
    check!("and come back with it", marked() == 1);
    app().with_panel(|p| p.type_text("x054"));
    rename();
    check!("the name is there to be changed", written().as_deref() == Some("IBAN"));
    write("Conto");
    escape();
    check!("escape leaves it as it was", named(all[0], "IBAN") && shown("IBAN") && is_open() && searching());
    let search = find::<NSSearchField>(&page()).remove(0);
    let caret = search.currentEditor().map(|e| e.selectedRange());
    check!("and the search too", search.stringValue().to_string() == "x054" && caret == Some(NSRange::new(4, 0)));
    app().with_panel(|p| p.type_text(""));

    // Every other type.
    for (nth, n) in [(1, "Orari"), (2, "Logo"), (3, "Contratto")] {
        select(nth);
        rename();
        write(n);
        press(mtm, 48, "\t", none);
        check!(format!("{n}: tab gives the name too"), named(all[nth], n) && shown(n) && searching());
    }
    check!("the filter stays the same", app().with_panel(|p| p.count()) == Some(4));
    app().close_panel();

    // What gets pasted.
    app().use_clip(all[0], false, true);
    let board_has = |t: &str| board.dataForType(&NSString::from_str(t)).map(|d| d.to_vec());
    check!("the clip itself is pasted", {
        board_has(uti::TEXT).as_deref() == Some(iban.as_bytes())
            && board_has(uti::HTML).as_deref() == Some(&b"<b>IT60</b>"[..])
    });
    copy(mtm, board, "Notes", &[&[(uti::TEXT, iban.as_bytes())]]);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), page_of("https://two.example/")]]);
    check!("copied again they keep their names", named(all[0], "IBAN") && named(all[2], "Logo"));
    check!("and are found by them", titles("iban").len() == 1 && titles("logo two.example").len() == 1);

    // An input method, whose Return ends a word and not the name.
    app().open_panel(false);
    select(0);
    rename();
    let compose = |s: &str| {
        let e = name_field().and_then(|f| f.currentEditor()).expect("a field");
        // SAFETY: a method of every text view, called as an input method does.
        let _: () = unsafe {
            msg_send![
                &*e,
                setMarkedText: &*NSString::from_str(s),
                selectedRange: NSRange::new(NSString::from_str(s).length(), 0),
                replacementRange: NSRange::new(NSNotFound as usize, 0)
            ]
        };
    };
    compose("じゅうしょ");
    let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let left = |code, chars: &str| {
        let event = key_event(&window, code, chars, none, false).expect("an event");
        app().with_panel(|p| p.key(&event)) == Some(false)
    };
    check!("while a word is composed, its keys go to the input method", {
        left(36, "\r") && left(53, "\u{1b}") && left(48, "\t") && left(125, "\u{F701}") && name_field().is_some()
    });
    write("住所");
    enter();
    check!("then return gives the name", named(all[2], "住所") && shown("住所"));
    rename();
    compose("なまえ");
    app().close_panel();
    check!("closing the panel keeps what was written", named(all[2], "なまえ"));

    // While a name is written, the rest waits.
    app().open_panel(false);
    select(1);
    rename();
    write("Banca");
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"arrivata adesso")]]);
    check!("a new copy waits", written().as_deref() == Some("Banca") && app().with_panel(|p| p.count()) == Some(4));
    press(mtm, 35, "p", command);
    press(mtm, 51, "\u{7f}", command);
    let clip = app().store().clip(all[0]).expect("clip").expect("still there");
    check!("no key does anything to the clip", !clip.pinned && written().as_deref() == Some(""));
    write("Banca");
    app().with_panel(|p| p.hover(3));
    enter();
    check!("then it is in the list, and the same clip is selected", {
        app().with_panel(|p| p.count()) == Some(5) && selected() == Some(all[0]) && named(all[0], "Banca")
    });

    // Clicks go straight to what is under the mouse: a hidden window has no keyboard,
    // and macOS would take them as a request for it.
    let click = |v: &NSView| {
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let from = at(v).mid();
        let event = |kind| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, from, none, 0.0, window.windowNumber(), None, 0, 1, 1.0,
            )
            .expect("an event")
        };
        NSApplication::sharedApplication(mtm).postEvent_atStart(&event(NSEventType::LeftMouseUp), false);
        page().hitTest(from).expect("something there").mouseDown(&event(NSEventType::LeftMouseDown));
        spin(mtm, 0.2);
    };
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    let last = pasted();
    rename();
    let field = name_field().expect("a field");
    click(&field);
    let caret = name_field().and_then(|f| f.currentEditor()).map(|e| e.selectedRange());
    check!("a click in the field moves the caret", caret == Some(NSRange::new(5, 0)));
    write(" mia");
    click(&clips(&page())[3]);
    check!("one on another clip ends the name, and does nothing else", {
        named(all[0], "Banca mia") && is_open() && searching() && pasted() == last && selected() == Some(all[0])
    });
    rename();
    write("Banca");
    app().with_panel(|p| p.windows().0.makeFirstResponder(Some(&find::<NSSearchField>(&page())[0])));
    spin(mtm, 0.1);
    check!("so does going to the search", named(all[0], "Banca") && searching());
    rename();
    write("Conto");
    app().with_panel(|p| p.set_filter(1));
    check!("and another filter", named(all[0], "Conto") && searching());
    app().with_panel(|p| p.set_filter(0));

    // Without a name.
    select(2);
    check!("the clip with a name is selected", selected() == Some(all[0]));
    rename();
    press(mtm, 0, "a", command);
    press(mtm, 51, "\u{7f}", none);
    enter();
    check!("an empty field gives the title back", name(all[0]).is_none() && shown(iban));
    app().close_panel();

    // In every look, and with the field out of sight.
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            app().apply(Settings { look: Look { lines, text_size, ..Look::default() }, ..app().settings() });
            app().open_panel(false);
            select(2);
            rename();
            write("Ågjy");
            let field = name_field().expect("a field");
            let needed = field.sizeThatFits(NSSize::new(1000.0, 1000.0)).height;
            let row = clips(&page()).into_iter().find(|c| at(c).origin.y <= at(&field).origin.y).expect("its row");
            // SAFETY: the superview is alive as long as the field.
            let around = unsafe { field.superview() }.expect("a box");
            let fits = needed <= field.frame().size.height && inside(at(&around), at(&row));
            check!(format!("{lines} lines at {text_size}%: the field fits its row"), fits);
            escape();
            app().close_panel();
        }
    }
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    (1..=30).for_each(|i| copy(mtm, board, "Notes", &[&[(uti::TEXT, format!("nota {i}").as_bytes())]]));
    app().open_panel(false);
    select(0);
    let first = selected().expect("a clip");
    rename();
    write("Lontano");
    let list = page().subviews().iter().find_map(|v| v.downcast::<NSScrollView>().ok()).expect("the list");
    let scroll = |y: f64| {
        list.contentView().scrollToPoint(NSPoint::new(0.0, y));
        list.reflectScrolledClipView(&list.contentView());
        spin(mtm, 0.2);
    };
    scroll(800.0);
    scroll(0.0);
    write("!");
    enter();
    check!("scrolling loses nothing", name(first).is_some_and(|n| n.starts_with("Lontano")) && searching());
    app().close_panel();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

/// Several clips, used together.
fn choosing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (none, shift) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Shift);
    let command = NSEventModifierFlags::Command;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string()).unwrap_or_default();
    let offers = |t: &str| board.types().is_some_and(|all| all.iter().any(|o| o.to_string() == t));
    let is_open = || app().with_panel(|_| ()).is_some();
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let row_of = |title: &str| {
        let row = titles("").iter().position(|t| t == title).expect("a clip") as isize;
        // Past the titles of the sections above it.
        (row..row + 6)
            .find(|r| app().with_panel(|p| (0..=*r).filter(|r| p.is_clip(*r)).count() as isize) == Some(row + 1))
    };
    let click = |title: &str, flags| app().with_panel(|p| p.click(row_of(title).expect("a row"), flags));
    let names = |ids: Vec<i64>| -> Vec<String> {
        ids.iter().map(|id| views::clip_title(&app().store().clip(*id).expect("clip").expect("exists"))).collect()
    };
    let chosen = || names(app().with_panel(|p| p.chosen()).unwrap_or_default());
    // As the rows say, in the order of their numbers, which must be 1, 2, 3...
    let numbered = || {
        // Rows that have just changed come at the next turn.
        spin(mtm, 0.03);
        let cells = clips(&page());
        let labels =
            |c: &ClipCell| find::<NSTextField>(c).iter().map(|l| l.stringValue().to_string()).collect::<Vec<_>>();
        let mut all: Vec<(usize, String)> =
            cells.iter().map(|c| labels(c)).filter_map(|l| Some((l[2].parse().ok()?, l[0].clone()))).collect();
        all.sort();
        let in_order = all.iter().enumerate().all(|(i, (n, _))| i + 1 == *n);
        (if in_order { all } else { Vec::new() }).into_iter().map(|(_, title)| title).collect::<Vec<_>>()
    };
    let highlighted = || {
        spin(mtm, 0.03);
        clips(&page()).iter().filter(|c| c.backgroundStyle() == NSBackgroundStyle::Emphasized).count()
    };
    let told = |what: &str| {
        spin(mtm, 0.2);
        let side = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView());
        side.is_some_and(|v| says(&v, what))
    };
    let buttons = || {
        app().with_panel(|p| p.update_preview());
        let side = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("the preview");
        find::<NSButton>(&side)
    };
    let offered = || buttons().iter().map(|b| b.title().to_string()).collect::<Vec<_>>();
    let reopen = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let up = |flags| press(mtm, 126, "\u{F700}", flags);
    let enter = |flags| press(mtm, 36, "\r", flags);
    let delete = || press(mtm, 51, "\u{7f}", command);
    let escape = || press(mtm, 53, "\u{1b}", none);

    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    (1..=4).for_each(|i| text(&format!("nota {i}")));
    text("con a capo\n");
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"ricco"), (uti::HTML, b"<b>ricco</b>")]]);
    text("https://example.com/pagina");
    let before = titles("");

    // With the mouse.
    reopen();
    let point = |title: &str| app().with_panel(|p| p.point_at_row(row_of(title).expect("a row")));
    point("nota 2");
    click("nota 2", command);
    check!("command-click keeps the clip under the mouse", chosen() == ["nota 2"] && numbered() == ["nota 2"]);
    point("nota 4");
    check!("the mouse does not take it away", chosen() == ["nota 2"] && highlighted() == 1);
    click("ricco", command);
    click("nota 3", command);
    point("nota 1");
    let three = ["nota 2", "ricco", "nota 3"];
    check!(
        "others join it, in the order of the clicks",
        chosen() == three && numbered() == three && highlighted() == 3
    );
    check!("the panel stays open", is_open());
    check!("the preview says how many they are", told(&(tr().selected)(3)) && told("ricco"));
    check!("and offers to copy them, but no action for only one", {
        offered() == [tr().copy, tr().one_by_one, tr().pin]
    });
    click("ricco", command);
    check!("another click takes one away", chosen() == ["nota 2", "nota 3"] && numbered() == ["nota 2", "nota 3"]);
    click("ricco", command);
    let menu = app().with_panel(|p| p.menu_of_chosen());
    let same = |a: Option<Vec<String>>, b: &[&str]| a.is_some_and(|a| a == b);
    check!("the menu is for all of them", same(menu, &[tr().copy, tr().one_by_one, tr().pin, &(tr().delete_clips)(3)]));

    let (changes, pastes) = (board.changeCount(), app().times_pasted());
    enter(none);
    check!("return joins the texts, in the order they were chosen", pasted() == "nota 2\nnota 3\nricco");
    check!("in one item, without a format", {
        board.pasteboardItems().is_some_and(|i| i.len() == 1)
            && !offers(uti::HTML)
            && board.changeCount() == changes + 1
    });
    check!("and closes the panel without pasting", !is_open() && app().times_pasted() == pastes);
    look_at_board(mtm, "Notes");
    let after = titles("");
    check!("they are not a new clip", after.len() == before.len());
    check!("but all move to the top, in that order", after[..3] == ["nota 2", "nota 3", "ricco"]);

    reopen();
    click("con a capo", command);
    click("https://example.com/pagina", command);
    click("nota 1", command);
    press(mtm, 8, "c", command);
    check!(
        "command-C too, and a line that ends stays one",
        pasted() == "con a capo\nhttps://example.com/pagina\nnota 1"
    );
    app().apply(Settings { paste_directly: true, ..app().settings() });
    reopen();
    let pastes = app().times_pasted();
    click("nota 4", command);
    click("nota 1", command);
    enter(shift);
    check!("they are pasted once", app().times_pasted() == pastes + 1 && pasted() == "nota 4\nnota 1");
    app().apply(Settings { paste_directly: false, ..app().settings() });
    reopen();
    click("nota 4", command);
    click("nota 1", command);
    click("nota 3", none);
    check!("a plain click uses that clip only", pasted() == "nota 3" && !is_open());
    reopen();
    click("nota 4", command);
    click("ricco", command);
    click("nota 1", command);
    click("ricco", none);
    check!("on a chosen one it uses them all, in their order", pasted() == "nota 4\nricco\nnota 1" && !is_open());
    reopen();
    click("nota 2", command);
    click("nota 1", command);
    heard::listen(true);
    let row =
        clips(&page()).into_iter().find(|c| c.accessibilityLabel().is_some_and(|l| l.to_string().contains("nota 2")));
    check!("and so does a press of VoiceOver", {
        row.is_some_and(|r| r.accessibilityPerformPress()) && wait(mtm, &|| !is_open()) && pasted() == "nota 2\nnota 1"
    });
    heard::listen(false);
    app().apply(Settings { paste_directly: true, ..app().settings() });
    reopen();
    click("nota 2", command);
    click("nota 1", command);
    let pastes = app().times_pasted();
    check!("the preview offers to paste them", offered() == [tr().paste, tr().one_by_one, tr().pin]);
    // SAFETY: what a click does, with no sender.
    unsafe { buttons()[0].performClick(None) };
    check!("and does it", pasted() == "nota 2\nnota 1" && !is_open() && app().times_pasted() == pastes + 1);
    app().apply(Settings { paste_directly: false, ..app().settings() });

    // With Shift, from the last chosen one to the one under the mouse.
    reopen();
    let list = titles("");
    let first = |n: &[usize]| n.iter().map(|i| list[*i].trim_end().to_string()).collect::<Vec<_>>();
    let click_nth = |n: usize, flags| click(&list[n], flags);
    click_nth(1, command);
    click_nth(4, shift);
    let four = first(&[1, 2, 3, 4]);
    check!("shift-click chooses all those in between", chosen() == four && numbered() == four && highlighted() == 4);
    check!("and the panel stays open", is_open());
    click_nth(4, shift);
    check!("on the last one it changes nothing", chosen() == four && is_open());
    click_nth(0, shift);
    check!("upwards it passes over those chosen already", chosen() == first(&[1, 2, 3, 4, 0]) && is_open());
    escape();
    click_nth(5, command);
    click_nth(3, shift);
    check!("and the order is that of the way", chosen() == first(&[5, 4, 3]));
    let all: Vec<_> = first(&[5, 4, 3]);
    click_nth(4, none);
    check!("a click then uses them all", pasted() == all.join("\n") && !is_open());
    reopen();
    click("ricco", command);
    enter(none);
    check!("one alone keeps its format", offers(uti::HTML));

    // Only where there is a format to remove.
    for (paste_directly, plain) in [(true, tr().paste_plain), (false, tr().copy_plain)] {
        app().apply(Settings { paste_directly, ..app().settings() });
        reopen();
        let has = |title: &str| {
            let row = row_of(title).expect("a row");
            let menu = app().with_panel(|p| p.clip_menu(row)).expect("the panel is open");
            [items(&menu).iter().any(|i| i.0 == plain), offered().iter().any(|b| b == plain)]
        };
        check!(format!("menu and preview offer \"{plain}\" for a text with a format"), has("ricco") == [true; 2]);
        let without = ["nota 1", "https://example.com/pagina"].map(has);
        check!("and not for one without, or for a link", without == [[false; 2]; 2]);
    }

    // With the keyboard. The clips from the top, to compare with.
    reopen();
    let list = titles("");
    let first = |n: &[usize]| n.iter().map(|i| list[*i].trim_end().to_string()).collect::<Vec<_>>();
    down(shift);
    check!("shift-down starts from the top", chosen() == first(&[0]));
    [0, 1].iter().for_each(|_| down(shift));
    check!("and goes on", chosen() == first(&[0, 1, 2]) && numbered() == first(&[0, 1, 2]));
    up(shift);
    check!("shift-up takes back the last one", chosen() == first(&[0, 1]) && numbered() == first(&[0, 1]));
    down(none);
    check!(
        "an arrow alone goes back to one clip",
        chosen() == first(&[2]) && numbered().is_empty() && highlighted() == 1
    );
    up(shift);
    up(shift);
    check!("upwards the order is the other way round", chosen() == first(&[2, 1, 0]));
    up(shift);
    check!("the selection stops at the top", chosen() == first(&[2, 1, 0]));
    escape();
    check!("escape lets them go, and the panel stays", chosen().is_empty() && highlighted() == 0 && is_open());
    down(none);
    down(shift);
    app().with_panel(|p| p.type_text("nota"));
    check!("a search starts over", chosen().len() == 1 && numbered().is_empty() && highlighted() == 1);
    escape();
    check!("and escape clears it", chosen().is_empty() && is_open());

    // Pinned, and still selected.
    let pinned = || {
        let rows = app().store().rows(&Query::default(), None).expect("rows");
        names(rows.iter().filter(|r| r.pinned).map(|r| r.id).collect())
    };
    click("nota 3", command);
    click("nota 1", command);
    click("ricco", command);
    let three = ["nota 3", "nota 1", "ricco"];
    press(mtm, 35, "p", command);
    check!("command-P pins them in that order", pinned() == three);
    check!("and they stay selected", chosen() == three && numbered() == three && highlighted() == 3);
    text("arrivata");
    check!("also when a new copy comes", chosen() == three && numbered() == three);
    press(mtm, 35, "p", command);
    check!("once more, and none is pinned", pinned().is_empty() && chosen() == three);
    click("ricco", command);
    press(mtm, 35, "p", command);
    click("ricco", command);
    press(mtm, 35, "p", command);
    check!("some pinned and some not become all pinned", pinned() == three);
    press(mtm, 35, "p", command);
    press(mtm, 31, "o", command);
    press(mtm, 1, "s", command);
    check!("open and save are not for several", is_open() && chosen() == three);

    // Deleted at once, and back in the same order.
    let before = titles("");
    let all_here = || titles("") == before;
    let gone = || titles("").len() == before.len() - 3 && !titles("").iter().any(|t| three.contains(&&**t));
    delete();
    check!("command-delete deletes them all at once", gone() && chosen().is_empty() && highlighted() == 0);
    delete();
    check!("once more, and nothing else goes", gone());
    press(mtm, 6, "z", command);
    check!("command-Z brings them all back", all_here());
    check!("still chosen, in the same order", chosen() == three && numbered() == three && highlighted() == 3);
    delete();
    app().close_panel();
    check!("they are gone once the panel closes", gone());

    // Pictures and files.
    let pictures = [5, 6].map(|seed| painting(300, 200, seed, NSBitmapImageFileType::PNG));
    for p in &pictures {
        copy(mtm, board, "Safari", &[&[(uti::PNG, p)]]);
    }
    let urls = ["file:///tmp/uno.pdf", "file:///tmp/due%20file.txt"];
    let items = urls.map(|u| [(uti::FILE_URL, u.as_bytes())]);
    copy(mtm, board, "Finder", &items.each_ref().map(|i| &i[..]));
    reopen();
    [0, 1, 2].iter().for_each(|_| down(shift));
    let count = titles("").len();
    enter(none);
    let given = || -> Vec<String> {
        let items = board.pasteboardItems().map(|i| i.to_vec()).unwrap_or_default();
        items
            .iter()
            .filter_map(|i| i.stringForType(&NSString::from_str(uti::FILE_URL)))
            .map(|s| s.to_string())
            .collect()
    };
    let files = given();
    check!("pictures and files go as files, in order", files.len() == 4 && files[..2] == urls);
    let paths = Capture {
        reps: files[2..]
            .iter()
            .map(|f| Representation { item: 0, uti: uti::FILE_URL.into(), data: f.as_bytes().into() })
            .collect(),
        ..Capture::default()
    }
    .files();
    let contents: Vec<_> = paths.iter().filter_map(|p| std::fs::read(p).ok()).collect();
    check!("the pictures are whole", contents.len() == 2 && contents[0] == pictures[1] && contents[1] == pictures[0]);
    let folders: Vec<&Path> = paths.iter().filter_map(|p| Path::new(p).parent()).collect();
    check!("in our own folder, with different names", {
        let [a, b] = [0, 1].map(|i| Path::new(&paths[i]).file_name());
        folders.iter().all(|f| f.starts_with(dir)) && a != b
    });
    look_at_board(mtm, "Finder");
    check!("they are not a new clip either", titles("").len() == count);
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
    for f in &folders {
        std::fs::File::open(f).and_then(|f| f.set_modified(long_ago)).expect("an older folder");
    }
    app().purge();
    check!("their files last as long as they can be pasted", paths.iter().all(|p| Path::new(p).exists()));
    text("altro");
    app().purge();
    check!("and no longer", !paths.iter().any(|p| Path::new(p).exists()));

    // Dragged.
    reopen();
    [0, 1, 2, 3].iter().for_each(|_| down(shift));
    let changes = board.changeCount();
    enter(none);
    check!("texts and pictures do not go together", is_open() && board.changeCount() == changes);
    check!("and the preview says so", told(tr().not_together));
    check!("with no button to try", offered() == [tr().one_by_one, tr().pin]);
    let four = chosen();
    click("altro", none);
    check!("a click on one of them does nothing either", {
        is_open() && board.changeCount() == changes && chosen() == four
    });
    let menu = app().with_panel(|p| p.menu_of_chosen());
    check!("the menu does not offer it", same(menu, &[tr().one_by_one, tr().pin, &(tr().delete_clips)(4)]));
    let row = row_of("altro").expect("a row");
    app().with_panel(|p| p.drag(row, board));
    check!("nor can they be dragged", board.types().is_none_or(|t| t.is_empty()));
    click("altro", command);
    app().with_panel(|p| p.drag(row + 1, board));
    check!("without the text they can", given().len() == 4 && given()[..2] == urls);
    app().with_panel(|p| p.drag(row, board));
    check!("a clip that is not selected leaves alone", pasted() == "altro");
    escape();
    click("nota 4", command);
    click("altro", command);
    app().with_panel(|p| p.drag(row, board));
    check!("texts leave as one", pasted() == "nota 4\naltro" && board.pasteboardItems().is_some_and(|i| i.len() == 1));

    // Only with a format.
    let rtf = br"{\rtf1\ansi solo {\b RTF}}";
    copy(mtm, board, "Notes", &[&[(uti::RTF, rtf)]]);
    copy(mtm, board, "Notes", &[&[(uti::HTML, b"<p>solo <i>HTML</i></p>")]]);
    reopen();
    [0, 1, 2].iter().for_each(|_| down(shift));
    enter(none);
    check!("a text without a plain one gets it", pasted() == "solo HTML\nsolo RTF\naltro");
    reopen();
    // Whether the menu and the preview of a row offer it, for a clip with a format.
    let plain = |row: isize| {
        let menu = app().with_panel(|p| p.clip_menu(row)).expect("the panel is open");
        let id = app().with_panel(|p| p.selected()).flatten().expect("a clip");
        let in_menu = menu.itemArray().iter().any(|i| i.title().to_string() == tr().copy_plain);
        let formatted = app().store().is_formatted(id).expect("an answer");
        (formatted, in_menu, offered().iter().any(|b| b == tr().copy_plain))
    };
    check!("alone, one with only HTML is offered as plain text too", plain(1) == (true, true, true));
    enter(shift);
    check!("and has no format then", pasted() == "solo HTML" && !offers(uti::HTML));
    reopen();
    check!("so is one with only RTF", plain(2) == (true, true, true));
    enter(shift);
    check!("which has none either", pasted() == "solo RTF" && !offers(uti::RTF));
    let word = Representation { item: 0, uti: uti::RTF.into(), data: rtf.to_vec() };
    check!("nor does it need the text that macOS adds", {
        crate::pasteboard::write(board, std::slice::from_ref(&word), true, false)
            && pasted() == "solo RTF"
            && !offers(uti::RTF)
    });
    app().close_panel();
    app().apply(Settings::default());
}

/// Deleting can be taken back as long as the panel is open, and is for good after that.
fn undoing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let shift = NSEventModifierFlags::Shift;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    // What is in the file, whatever the app says about it.
    let on_disk = || -> Vec<String> {
        let store = Store::open(&dir.join("history.sqlite")).expect("the history");
        let rows = store.rows(&Query::default(), None).expect("rows");
        rows.iter().map(|r| views::clip_title(&store.clip(r.id).expect("clip").expect("exists"))).collect()
    };
    let there = |title: &str| on_disk().iter().any(|t| t == title);
    let is_open = || app().with_panel(|_| ()).is_some();
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let shown = || -> Vec<String> {
        spin(mtm, 0.03);
        // As they are on the screen, from the top.
        let mut cells = clips(&page());
        let top = |c: &ClipCell| -c.convertRect_toView(c.bounds(), None).origin.y;
        cells.sort_by(|a, b| top(a).total_cmp(&top(b)));
        cells.iter().map(|c| find::<NSTextField>(c)[0].stringValue().to_string()).collect()
    };
    let name_of = |id: i64| views::clip_title(&app().store().clip(id).expect("clip").expect("exists"));
    let chosen =
        || -> Vec<String> { app().with_panel(|p| p.chosen()).unwrap_or_default().into_iter().map(name_of).collect() };
    let open = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let delete = || press(mtm, 51, "\u{7f}", command);
    let undo = || press(mtm, 6, "z", command);
    let close = || {
        app().close_panel();
        spin(mtm, 0.05);
    };
    let start = || {
        close();
        // Also the pinned ones.
        app().delete(
            &app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect::<Vec<_>>(),
        );
        app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
        ["quattro", "tre", "due", "uno"].into_iter().for_each(text);
        open();
    };

    // 1. The new copy finds the old row: it must not go away with it.
    start();
    down(none);
    delete();
    check!("a deleted clip leaves the list", shown() == ["due", "tre", "quattro"]);
    text("uno");
    check!("copied again, it is back", shown() == ["uno", "due", "tre", "quattro"]);
    close();
    check!("and it stays there once the panel closes", on_disk() == ["uno", "due", "tre", "quattro"]);
    let png = painting(300, 200, 21, NSBitmapImageFileType::PNG);
    let picture = || copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
    picture();
    open();
    down(none);
    delete();
    picture();
    close();
    let pictures = app().store().rows(&Query::default(), Some(Kind::Image)).expect("rows");
    check!("so does a picture, with its contents", {
        pictures.len() == 1 && app().store().image(pictures[0].id).expect("image").is_some_and(|i| i.data == png)
    });

    // 2. No way out forgets to erase.
    let leave: [(&str, &dyn Fn()); 7] = [
        ("closing the panel", &|| press(mtm, 53, "\u{1b}", none)),
        ("using another clip", &|| press(mtm, 36, "\r", none)),
        ("pasting one by one", &|| {
            down(shift);
            press(mtm, 36, "\r", NSEventModifierFlags::Option);
        }),
        ("changing a text", &|| {
            press(mtm, 14, "e", command);
            app().editors().iter().for_each(|e| e.window().close());
        }),
        ("opening the settings", &|| {
            press(mtm, 43, ",", command);
            app().prefs().expect("the settings").window().close();
        }),
        ("clearing the history", &|| {
            app().close_panel();
            app().clear();
        }),
        // Without a turn of the loop: there are no others when the app quits or the Mac
        // turns off, even with the panel open.
        ("quitting", &|| {
            // SAFETY: the method takes a notification, with no object, and returns nothing.
            unsafe {
                let news = NSNotification::notificationWithName_object(ns_string!("test"), None);
                let _: () = msg_send![app(), leaving: &*news];
            }
            check!("quitting does not wait to erase", !there("uno"));
        }),
    ];
    for (how, leave) in leave {
        start();
        app().toggle_pin(&[app().store().rows(&Query::parse("uno"), None).expect("rows")[0].id]);
        app().with_panel(|p| p.select_first());
        delete();
        leave();
        spin(mtm, 0.1);
        check!(format!("after {how}, a deleted clip is gone from the disk, also if pinned"), !there("uno"));
        app().queue().stop();
    }

    // A disk that is full, or a file that is locked. Copies still work here, so that one can
    // come back.
    let refuse = |on: bool| {
        let sql = if on {
            "CREATE TRIGGER refuse BEFORE DELETE ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END;
             CREATE TRIGGER refuse_too BEFORE UPDATE ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END"
        } else {
            "DROP TRIGGER refuse; DROP TRIGGER refuse_too"
        };
        let done = std::process::Command::new("/usr/bin/sqlite3").arg(dir.join("history.sqlite")).arg(sql).status();
        assert!(done.is_ok_and(|s| s.success()), "the history can be changed from outside");
    };
    let fail = || {
        refuse(true);
        down(none);
        delete();
        close();
        refuse(false);
    };
    start();
    fail();
    check!("a clip that could not be erased is still on the disk", there("uno"));
    open();
    check!("but it does not come back in the list", shown() == ["due", "tre", "quattro"]);
    undo();
    check!("not even with command-Z", shown() == ["due", "tre", "quattro"] && !app().can_undo());
    close();
    check!("and the next closing erases it", on_disk() == ["due", "tre", "quattro"]);
    start();
    fail();
    open();
    down(none);
    delete();
    let later = || std::time::Instant::now() + std::time::Duration::from_secs(11 * 60);
    app().erase_if_due(std::time::Instant::now());
    check!("the timer does not try every time", there("uno"));
    app().erase_if_due(later());
    check!("then it erases that one, and only that one", on_disk() == ["due", "tre", "quattro"]);
    undo();
    check!("what was deleted later can still come back", shown() == ["due", "tre", "quattro"]);
    start();
    fail();
    open();
    text("uno");
    check!("copied again, it is back in the list", shown() == ["uno", "due", "tre", "quattro"]);
    close();
    app().erase_if_due(later());
    check!("and nothing erases it any more", on_disk() == ["uno", "due", "tre", "quattro"]);
    let find_id = |t: &str| app().store().rows(&Query::parse(t), None).expect("rows")[0].id;
    start();
    fail();
    app().apply(Settings { paste_directly: true, ..app().settings() });
    app().set_erase_due();
    app().use_clips(&[find_id("due")], false, true);
    app().erase_if_due(std::time::Instant::now());
    check!("it does not try while a paste is on its way", there("uno"));
    app().erase_if_due(std::time::Instant::now() + std::time::Duration::from_secs(1));
    check!("but right after", !there("uno"));
    // Changed in its own window, which stays open when the panel closes.
    for written in [false, true] {
        start();
        let uno = find_id("uno");
        fail();
        if !written {
            refuse(true);
        }
        app().rewrite(Some(uno), "uno, cambiato");
        if !written {
            refuse(false);
        }
        open();
        let (seen, title) = (shown().len(), if written { "uno, cambiato" } else { "uno" });
        close();
        check!(format!("a deleted clip comes back changed only if that is written: {written}"), {
            seen == if written { 4 } else { 3 } && there(title) == written
        });
    }

    // 3. Everything is as it was.
    start();
    let id = |t: &str| app().store().rows(&Query::parse(t), None).expect("rows")[0].id;
    let pins = [id("quattro"), id("due"), id("tre")];
    pins.iter().for_each(|p| app().toggle_pin(&[*p]));
    app().rename(pins[1], "Mio");
    app().with_panel(|p| p.reload());
    let all = ["quattro", "Mio", "tre", "uno"];
    check!("three pinned clips, one with a name", shown() == all);
    app().with_panel(|p| p.select_first());
    down(none);
    let before = app().store().clip(pins[1]).expect("clip");
    delete();
    check!("a pinned one with a name goes too", shown() == ["quattro", "tre", "uno"]);
    undo();
    check!("command-Z brings it back in its place", shown() == all && chosen() == ["Mio"]);
    check!("with its pin, its name and its dates", app().store().clip(pins[1]).expect("clip") == before);
    close();
    check!("and it stays", on_disk() == all);

    // 4. From the last thing done to the first.
    start();
    app().apply(Settings { ignored_apps: vec!["com.apple.mail".into()], ..app().settings() });
    let ignored = || app().settings().ignored_apps;
    down(none);
    delete();
    delete();
    let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
    let never = items(&menu).iter().position(|i| i.0 == (tr().never_save_from)("Notes")).expect("in the menu");
    menu.performActionForItemAtIndex(never as isize);
    check!("two clips deleted and an app ignored", {
        shown() == ["tre", "quattro"] && ignored() == ["com.apple.mail", "com.apple.Notes"]
    });
    undo();
    check!("command-Z takes the app out of the list first", {
        ignored() == ["com.apple.mail"] && shown() == ["tre", "quattro"]
    });
    undo();
    check!("then comes the second clip", shown() == ["due", "tre", "quattro"] && chosen() == ["due"]);
    undo();
    check!("then the first", shown() == ["uno", "due", "tre", "quattro"] && chosen() == ["uno"]);
    undo();
    check!("and then nothing", shown().len() == 4 && ignored().len() == 1 && is_open());

    // 5. One press, one deletion.
    down(none);
    delete();
    (0..5).for_each(|_| keyboard(mtm, NSEventType::KeyDown, 51, "\u{7f}", command, true));
    check!("keeping command-delete down deletes one clip", shown().len() == 3);
    let pinned = || app().store().rows(&Query::default(), None).expect("rows").iter().filter(|r| r.pinned).count();
    press(mtm, 35, "p", command);
    (0..3).for_each(|_| keyboard(mtm, NSEventType::KeyDown, 35, "p", command, true));
    check!("and command-P pins once", pinned() == 1);

    // The text while one is writing it, the clip once one has gone to it.
    let field = || find::<NSSearchField>(&page()).remove(0);
    let typed = || field().stringValue().to_string();
    let write = |s: &str| {
        let e = field().currentEditor().expect("the search has the keyboard");
        // SAFETY: a method of every text view. No range means where the caret is.
        let _: () = unsafe {
            msg_send![&*e, insertText: &*NSString::from_str(s), replacementRange: NSRange::new(NSNotFound as usize, 0)]
        };
        spin(mtm, 0.03);
    };
    start();
    write("ue");
    check!("a search selects what it finds", typed() == "ue" && shown() == ["due"] && chosen() == ["due"]);
    text("altre due");
    check!("a new copy does not count as a choice", shown() == ["altre due", "due"] && chosen() == ["due"]);
    delete();
    check!("command-delete empties the search, and no clip goes", typed().is_empty() && shown().len() == 5);
    (0..5).for_each(|_| keyboard(mtm, NSEventType::KeyDown, 51, "\u{7f}", command, true));
    delete();
    check!("nor does any if one insists", shown().len() == 5);
    write("nota");
    write(" x");
    press(mtm, 123, "\u{F702}", command);
    if let Some(e) = field().currentEditor() {
        e.setSelectedRange(NSRange::new(4, 0));
    }
    delete();
    check!("only what is before the caret", typed() == " x");
    app().with_panel(|p| p.type_text(""));
    let choices: [(&str, &dyn Fn()); 4] = [
        ("an arrow", &|| {
            down(none);
            press(mtm, 126, "\u{F700}", none);
        }),
        ("command-up", &|| press(mtm, 126, "\u{F700}", command)),
        ("the mouse", &|| _ = app().with_panel(|p| p.point_at_row(1))),
        ("the menu", &|| _ = app().with_panel(|p| p.clip_menu(1))),
    ];
    for (how, choose) in choices {
        app().with_panel(|p| p.type_text(""));
        write("e");
        let (before, first) = (shown(), chosen());
        choose();
        delete();
        check!(format!("after {how} it is about the clip"), {
            typed() == "e" && first == before[..1] && shown() == before[1..]
        });
        undo();
    }

    // Two things to undo with the same key: the last one goes first.
    start();
    write("e");
    down(none);
    down(none);
    let (before, second) = (shown(), chosen());
    delete();
    write("n");
    check!("one deletes a clip, then writes", typed() == "en" && shown().is_empty());
    undo();
    check!("command-Z takes back the text first", typed() == "e" && shown().len() == before.len() - 1);
    undo();
    check!("then the clip, and the search stays", typed() == "e" && shown() == before && chosen() == second);
    undo();
    check!("then the text written before", typed().is_empty() && shown().len() == 4);
    down(none);
    delete();
    write("quattro");
    press(mtm, 53, "\u{1b}", none);
    undo();
    check!("a search that was closed does not come back", typed().is_empty() && shown().len() == 4);
    // With one of our windows active, macOS offers the key to the panel before the menu.
    down(none);
    delete();
    let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let event = key_event(&window, 6, "z", command, false).expect("an event");
    check!("the Edit menu does not get there first", window.performKeyEquivalent(&event) && shown().len() == 4);

    // The same after an app is ignored, with the key and with the button.
    let press_button = || {
        let button = app().with_panel(|p| p.notice_button()).flatten().expect("the button");
        // SAFETY: a click with no sender is allowed.
        unsafe { button.performClick(None) };
    };
    let ways: [(&str, &dyn Fn()); 2] = [("command-Z", &undo), ("the button", &press_button)];
    for (how, take_back) in ways {
        start();
        write("e");
        let before = ignored();
        let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
        let never = items(&menu).iter().position(|i| i.0 == (tr().never_save_from)("Notes")).expect("in the menu");
        menu.performActionForItemAtIndex(never as isize);
        let more = ignored().len() > before.len();
        take_back();
        check!(format!("{how} takes back the app that was ignored, not the search before it"), {
            more && ignored() == before && typed() == "e"
        });
    }
    start();

    // Out of sight.
    app().with_panel(|p| p.select_first());
    delete();
    check!("the clip is still on the disk", shown() == ["due", "tre", "quattro"] && there("uno"));
    app().with_panel(|p| p.type_text("tre"));
    undo();
    check!("a search that would hide the clip goes away", {
        typed().is_empty() && shown().len() == 4 && chosen() == ["uno"]
    });
    delete();
    app().with_panel(|p| p.set_filter(2));
    undo();
    check!("and so does a filter", shown().len() == 4 && chosen() == ["uno"]);
    (1..=30).for_each(|i| text(&format!("nota {i}")));
    app().with_panel(|p| p.select_first());
    press(mtm, 126, "\u{F700}", none);
    delete();
    app().with_panel(|p| p.select_first());
    undo();
    check!("one far away is scrolled to", chosen() == ["quattro"] && shown().iter().any(|t| t == "quattro"));

    // What the footer says.
    start();
    let says = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    let button = || app().with_panel(|p| p.notice_button()).flatten();
    let opened = says();
    down(none);
    let usual = says();
    delete();
    check!("the footer says that it is deleted, with a button", {
        says() == tr().did_delete && button().is_some_and(|b| b.title().to_string().starts_with(tr().undo))
    });
    text("intanto");
    app().with_panel(|p| p.point_at_row(3));
    spin(mtm, 0.3);
    check!("a new copy and the mouse leave it there", says() == tr().did_delete && button().is_some());
    keyboard(mtm, NSEventType::KeyDown, 51, "\u{7f}", command, true);
    check!("and so does a key still down", button().is_some());
    // SAFETY: a click with no sender is allowed.
    unsafe { button().expect("the button").performClick(None) };
    check!("the button brings the clip back", chosen() == ["uno"] && says() == usual && button().is_none());
    delete();
    down(none);
    check!("the next key takes it away", says() == usual && button().is_none());
    undo();
    check!("and one can still undo", shown().len() == 5);
    delete();
    let click = |at: NSPoint, kind| {
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, at, none, 0.0, app().with_panel(|p| p.windows().0.windowNumber()).unwrap_or(0), None, 0, 1, 1.0,
        );
        app().with_panel(|p| p.windows().0).expect("the panel is open").sendEvent(&event.expect("an event"));
    };
    let gear = app().with_panel(|p| p.gear()).flatten().expect("the gear");
    gear.setEnabled(false);
    click(gear.convertRect_toView(gear.bounds(), None).mid(), NSEventType::LeftMouseDown);
    check!("a click somewhere else too", says() == usual);
    delete();
    text("due");
    check!("not the one of a clip that was copied again", shown().contains(&"due".to_string()));
    close();
    open();
    check!("nothing is left of it at the next opening", says() == opened && !app().can_undo());
    down(none);
    let first = shown().remove(0);
    delete();
    text(&first);
    check!("copied again, there is nothing to undo", says() == usual && !app().can_undo());

    start();
    down(none);
    delete();
    delete();
    text("uno");
    check!("the button stays if what comes back is something else", says() == tr().did_delete && button().is_some());
    press_button();
    check!("and does its own work", shown() == ["uno", "due", "tre", "quattro"] && !app().can_undo());
    app().with_panel(|p| p.select_first());
    down(shift);
    delete();
    text("uno");
    check!("one of two copied again leaves the button for the other", {
        shown() == ["uno", "tre", "quattro"] && button().is_some()
    });
    text("due");
    check!("which goes away with the last one", says() == opened && button().is_none());

    // An app, by name.
    let menu = || {
        let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
        let line = |i: Retained<NSMenuItem>| if i.isSeparatorItem() { "-".into() } else { i.title().to_string() };
        menu.itemArray().iter().map(line).collect::<Vec<_>>()
    };
    let never = (tr().never_save_from)("Notes");
    check!("never save stays away from delete", menu().ends_with(&[never.clone(), "-".into(), tr().delete.into()]));
    app().with_panel(|p| p.point_at_row(1));
    app().never_save_from("com.apple.Notes", "Notes");
    check!("the footer says that too", says() == (tr().did_ignore)("Notes") && button().is_some());
    check!("and the menu does not offer it again", {
        let menu = menu();
        !menu.contains(&never)
            && menu.ends_with(&["-".into(), tr().delete.into()])
            && !menu.ends_with(&["-".into(), "-".into(), tr().delete.into()])
    });
    undo();
    check!("until it is undone", menu().contains(&never));

    // A long name leaves room for the button, whatever the width.
    let long = "Un’applicazione dal nome davvero molto lungo, di quelle che non finiscono mai";
    app().never_save_from("com.example.long", long);
    let fits = || {
        let (b, main) = (button().expect("the button"), app().with_panel(|p| p.windows().0).expect("the panel"));
        let right = b.convertRect_toView(b.bounds(), None).max().x;
        let first = app().with_panel(|p| p.footer_buttons()).expect("the panel is open");
        let icons = first.iter().map(|b| b.convertRect_toView(b.bounds(), None).origin.x).fold(f64::INFINITY, f64::min);
        right <= icons && right > main.frame().size.width - 160.0
    };
    let main = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let mut wider = main.frame();
    let narrow = fits();
    wider.size.width += 120.0;
    main.setFrame_display(wider, true);
    check!("a long name leaves room for the button", narrow && fits());
    arranged(mtm);
    app().reset_panel();

    // The text of a clip deleted while it was being changed.
    start();
    down(none);
    let id = app().with_panel(|p| p.selected()).flatten().expect("a clip");
    delete();
    app().rewrite(Some(id), "uno, cambiato");
    close();
    check!("a changed text is not lost with its clip", there("uno, cambiato") && on_disk().len() == 4);
    close();
    app().delete(&app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect::<Vec<_>>());
    app().apply(Settings::default());
}

/// Changes the history from outside, as only a test can. A trigger is a disk that is full.
fn meddle(dir: &Path, sql: &str) {
    let done = std::process::Command::new("/usr/bin/sqlite3").arg(dir.join("history.sqlite")).arg(sql).status();
    assert!(done.is_ok_and(|s| s.success()), "the history can be changed from outside");
}

/// What the user is told when something does not work.
fn failing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let none = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let usual = || Settings { position: PanelPosition::Center, ..Settings::default() };
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let refuse = |what: &str| {
        meddle(dir, &format!("CREATE TRIGGER refuse BEFORE {what} BEGIN SELECT RAISE(ABORT, 'a test'); END"));
    };
    let allow = || meddle(dir, "DROP TRIGGER refuse");
    let open = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let is_open = || app().with_panel(|_| ()).is_some();
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    // The lines at the top of the menu of the icon that only say something.
    let menu = || -> Vec<String> {
        let all = app().icon_menu().itemArray();
        all.iter().take_while(|i| !i.isEnabled() && !i.isSeparatorItem()).map(|i| i.title().to_string()).collect()
    };
    let said = |what: &str| app().tip().lines().any(|l| l == what);
    let warns = || app().icon() == MenuIcon::NotSaved;
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    app().close_panel();
    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(usual());
    ["due", "uno"].into_iter().for_each(text);
    check!("while all is well nobody says anything", !warns() && menu().is_empty() && app().tip() == "Copylatch");

    // The history cannot be written.
    let beeps = app().beeps();
    heard::listen(true);
    refuse("INSERT ON clips");
    text("perso");
    check!("a copy that cannot be saved is a warning", warns() && titles("") == ["uno", "due"]);
    check!("in the menu and in the tip", menu() == [tr().copy_not_saved] && said(tr().copy_not_saved));
    check!("it is heard, also with VoiceOver", app().beeps() == beeps + 1 && heard::take() == [tr().copy_not_saved]);
    text("perso anche questo");
    check!("only once", app().beeps() == beeps + 1 && warns() && heard::take().is_empty());
    allow();
    refuse("INSERT ON settings");
    app().apply(Settings { max_mb: 250, ..usual() });
    app().apply(usual());
    check!("something else that breaks is said too, with no other sound", {
        app().beeps() == beeps + 1 && heard::take() == [tr().settings_not_saved]
    });
    allow();
    app().apply(usual());
    check!("what works again is not", warns() && heard::take().is_empty());
    heard::listen(false);
    refuse("INSERT ON clips");
    open();
    check!("the bottom of the panel says so", footer() == tr().copy_not_saved);
    pause(true);
    check!("a pause takes the icon, and nothing else", {
        app().icon() == MenuIcon::Paused && said(tr().copy_not_saved) && footer() == tr().copy_not_saved
    });
    pause(false);
    allow();
    text("tre");
    check!("until a copy is saved", !warns() && menu().is_empty() && footer() != tr().copy_not_saved);
    app().close_panel();

    // Over the limit.
    let large = "x".repeat(crate::pasteboard::MAX_BYTES + 1);
    let too_large = Trouble::TooLarge.text();
    copy(mtm, board, "Notes", &[&[(uti::TEXT, large.as_bytes()), ("org.nspasteboard.ConcealedType", b"")]]);
    check!("a large secret is left alone in silence", menu().is_empty());
    let beeps = app().beeps();
    text(&large);
    check!("a copy over the limit is a line in the menu", menu() == [too_large.as_str()] && said(&too_large));
    check!("not a warning", !warns() && app().beeps() == beeps && too_large.contains("100"));
    heard::listen(true);
    open();
    check!("the panel says it when it opens", footer() == too_large && heard::take() == [too_large.as_str()]);
    open();
    check!("once", footer() != too_large && !menu().is_empty() && heard::take().is_empty());
    heard::listen(false);
    text("quattro");
    check!("and the next copy is the end of it", menu().is_empty());
    text(&large);
    check!("with the panel open, it says it right away", footer() == too_large);
    let line = || menu() == [too_large.as_str()];
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"segreto"), ("org.nspasteboard.ConcealedType", b"")]]);
    check!("a private copy is the end of it too, everywhere", !line() && footer() != too_large);
    // A picture takes longer than the copy after it.
    let picture = painting(5000, 4000, 7, NSBitmapImageFileType::TIFF);
    write_items(board, &[&[(uti::TIFF, &picture)]]);
    app().check_pasteboard(origin("Preview"));
    let read = wait(mtm, &|| app().waiting() == 0);
    write_items(board, &[&[(uti::TEXT, large.as_bytes())]]);
    app().check_pasteboard(origin("Notes"));
    // On a busy Mac the picture may be ready first all the same.
    let both = read && wait_long(mtm, &|| app().pending() == 0);
    check!("one from before is not", both && line());

    // It is not there for good, and it leaves what can be undone where it was.
    PASSING.set(0.3);
    text("da eliminare");
    open();
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 51, "\u{7f}", command);
    let undo = || app().with_panel(|p| p.notice_button()).flatten().is_some();
    check!("a deleted clip can come back", footer() == tr().did_delete && undo());
    text(&large);
    check!("the notice of a large copy covers that", footer() == too_large && !undo());
    check!("for a moment", wait(mtm, &|| footer() == tr().did_delete && undo()));
    spin(mtm, 0.4);
    check!("the other one has no hurry", footer() == tr().did_delete && undo());
    press(mtm, 6, "z", command);
    check!("and still works", titles("")[0] == "da eliminare");
    open();
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 51, "\u{7f}", command);
    app().with_panel(|p| p.show_passing(tr().copy_refused));
    text("da eliminare");
    check!("what is no longer deleted leaves the other notice alone", footer() == tr().copy_refused);
    check!("and nothing to undo under it", wait(mtm, &|| footer() != tr().copy_refused) && !undo());
    drop(large);
    text("cinque");

    // macOS does not take the clip.
    app().apply(Settings { paste_directly: true, ..usual() });
    let before = titles("");
    let refused = |what: &str, keys: &dyn Fn()| {
        open();
        app().with_panel(|p| p.select_first());
        let (beeps, pasted) = (app().beeps(), app().times_pasted());
        heard::listen(true);
        REFUSES.set(1);
        keys();
        REFUSES.set(0);
        let told = heard::take().iter().filter(|s| *s == tr().copy_refused).count();
        heard::listen(false);
        check!("which is said once", told == 1);
        check!(format!("{what}, refused by macOS, leaves the panel open"), is_open() && footer() == tr().copy_refused);
        check!("with a beep and no paste", app().beeps() == beeps + 1 && app().times_pasted() == pasted);
        check!("and the clips stay where they were", titles("") == before && app().still_to_paste().is_none());
    };
    let down = || press(mtm, 125, "\u{F701}", none);
    refused("a clip", &|| {
        down();
        press(mtm, 36, "\r", none);
    });
    let extend = || press(mtm, 125, "\u{F701}", NSEventModifierFlags::Shift);
    refused("several clips", &|| {
        extend();
        press(mtm, 36, "\r", none);
    });
    refused("clips one by one", &|| {
        extend();
        press(mtm, 36, "\r", NSEventModifierFlags::Option);
    });
    refused("a clip with its number", &|| press(mtm, 18, "1", command));
    refused("a clip with a click", &|| {
        app().with_panel(|p| p.click(1, none));
        spin(mtm, 0.05);
    });
    let Hotkey { key_code, modifiers } = app().settings().hotkey;
    refused("a clip that was held", &|| {
        app().with_panel(|p| p.hold(key_code as u16, system::from_carbon(modifiers)));
        app().press_shortcut();
        keyboard(mtm, NSEventType::FlagsChanged, 55, "", none, false);
    });
    press(mtm, 125, "\u{F701}", none);
    check!("the next key brings back what was there", footer() != tr().copy_refused);
    refused("a clip again", &|| press(mtm, 36, "\r", none));
    check!("and so does a moment without one", wait(mtm, &|| footer() != tr().copy_refused) && is_open());
    PASSING.set(4.0);

    // A text that was changed, and could not go anywhere.
    let edit = || {
        open();
        app().with_panel(|p| p.select_first());
        press(mtm, 14, "e", command);
        let e = app().editors().into_iter().rfind(|e| !e.is_closed()).expect("a text to change");
        e.text().setString(ns_string!("una frase lunga"));
        e
    };
    let there = |e: &Editor, why: &str| {
        let page = e.window().contentView().expect("contents");
        e.window().isVisible() && e.text().string().to_string() == "una frase lunga" && says(&page, why)
    };
    let e = edit();
    let (beeps, pasted) = (app().beeps(), app().times_pasted());
    REFUSES.set(1);
    press_in(mtm, e.window(), 36, "\r", command);
    REFUSES.set(0);
    check!("a text that macOS refuses is still in its window, which says why", there(&e, tr().copy_refused));
    check!("and nothing is pasted", app().beeps() == beeps + 1 && app().times_pasted() == pasted);
    refuse("UPDATE ON clips");
    press_in(mtm, e.window(), 1, "s", command);
    check!("so is one that cannot be saved", there(&e, tr().text_not_saved) && app().beeps() == beeps + 2);
    allow();
    press_in(mtm, e.window(), 1, "s", command);
    check!("then it is saved", !e.window().isVisible() && titles("")[0] == "una frase lunga");
    drop(e);
    let count = titles("").len();
    check!("a text can also be new", app().rewrite(None, "mai copiata") && titles("").len() == count + 1);

    // Without the permission to paste.
    app().set_may_paste(false);
    open();
    let copies = |s: &str| s.starts_with(&format!("↩ {}", tr().key_copy));
    check!("without the permission the panel promises a copy", copies(&footer()));
    let offers = |what: &str| {
        let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
        items(&menu).iter().any(|i| i.0 == what)
    };
    check!("and so does the menu", offers(tr().copy) && !offers(tr().paste));
    app().with_panel(|p| p.select_first());
    press(mtm, 14, "e", command);
    let e = app().editors().into_iter().rfind(|e| !e.is_closed()).expect("a text to change");
    let button = |title: &str| {
        let page = e.window().contentView().expect("contents");
        find::<NSButton>(&page).iter().any(|b| b.title().to_string() == title)
    };
    check!("and the button of a text", button(tr().copy) && !button(tr().paste));
    e.window().close();
    drop(e);
    let html: Item = &[(uti::TEXT, b"ricca"), (uti::HTML, b"<b>ricca</b>")];
    copy(mtm, board, "Safari", &[html]);
    open();
    let actions = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
    let plain = items(&actions).iter().position(|i| i.0 == tr().copy_plain).expect("a plain copy");
    actions.performActionForItemAtIndex(plain as isize);
    spin(mtm, 0.1);
    let kinds = crate::pasteboard::types(board);
    check!("copying as plain text only copies, and explains nothing", {
        !is_open()
            && app().prefs().is_none()
            && kinds.iter().any(|t| t == uti::TEXT)
            && kinds.iter().all(|t| t != uti::HTML)
    });
    if let Some(p) = app().prefs() {
        p.window().close();
        spin(mtm, 0.1);
    }
    app().set_may_paste(false);
    let choose = || {
        open();
        press(mtm, 36, "\r", none);
        spin(mtm, 0.1);
    };
    let pasted = app().times_pasted();
    app().apply(Settings { sound: true, sound_name: "glass".into(), ..app().settings() });
    choose();
    check!("a clip is copied, and heard", app().times_pasted() == pasted && app().last_sound() == Some("glass"));
    check!("the first time the settings explain it", app().prefs().is_some());
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    spin(mtm, 0.1);
    choose();
    check!("only the first", !is_open() && app().prefs().is_none());
    app().set_may_paste(true);
    app().apply(Settings { sound: true, sound_name: "dot".into(), ..app().settings() });
    choose();
    check!("one that is pasted is only seen", {
        app().times_pasted() == pasted + 1 && app().last_sound() == Some("glass")
    });
    app().apply(usual());

    // The settings.
    let on_disk = || Store::open(&dir.join("history.sqlite")).expect("the history").settings().expect("settings");
    let beeps = app().beeps();
    refuse("INSERT ON settings");
    app().apply(Settings { max_mb: 250, ..usual() });
    check!("settings that cannot be saved are a warning too", warns() && menu() == [tr().settings_not_saved]);
    app().apply(Settings { max_mb: 500, ..usual() });
    check!("said once, and used all the same", app().beeps() == beeps + 1 && app().settings().max_mb == 500);
    allow();
    text("sei");
    check!("they are saved as soon as it works", !warns() && menu().is_empty() && on_disk().max_mb == 500);
    app().open_settings();
    let alerts = |in_use: bool, change: &dyn Fn()| {
        heard::listen(true);
        ALERTS.take();
        IN_USE.set(in_use);
        change();
        spin(mtm, 0.1);
        IN_USE.set(false);
        ALERTS.take()
    };
    let fail = || {
        refuse("INSERT ON settings");
        app().apply(usual());
    };
    check!("somebody who is changing them is told", alerts(true, &fail) == [tr().settings_not_saved]);
    check!("by the alert, which VoiceOver reads by itself", heard::take().is_empty());
    allow();
    text("sette");
    check!("not somebody who has gone elsewhere", alerts(false, &fail).is_empty() && warns());
    check!("who hears it", heard::take() == [tr().settings_not_saved]);
    allow();
    text("otto");
    let and_then_works = || {
        fail();
        allow();
        // As the next copy would do, but without waiting for a thread.
        app().purge();
    };
    check!("nor when it has worked in the meantime", alerts(true, &and_then_works).is_empty() && !warns());
    alerts(false, &fail);
    let change = || app().apply(Settings { max_mb: 250, ..usual() });
    check!("who changes another one later is told then", alerts(true, &change) == [tr().settings_not_saved]);
    check!("once", alerts(true, &change).is_empty() && warns());
    allow();
    text("nove");
    alerts(false, &fail);
    let back = || {
        // SAFETY: the method takes a notification, with no object, and returns nothing.
        unsafe {
            let news = NSNotification::notificationWithName_object(ns_string!("test"), None);
            let _: () = msg_send![&*app().prefs().expect("the settings"), windowDidBecomeKey: &*news];
        }
    };
    check!("and so is who comes back to them", alerts(true, &back) == [tr().settings_not_saved]);
    heard::listen(false);
    allow();
    text("nove");
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    spin(mtm, 0.1);
    app().apply(usual());

    // The history that somebody wants to clear.
    refuse("DELETE ON clips");
    let before = titles("");
    ALERTS.take();
    app().clear();
    check!("a history that cannot be cleared is an alert", ALERTS.take() == [tr().not_cleared] && titles("") == before);
    check!("and nothing that goes on", !warns() && menu().is_empty());
    allow();
    text("dieci");
    check!("nor is it tried again by itself", titles("").len() == before.len() + 1);

    // A deleted clip.
    refuse("DELETE ON clips");
    let secret = "parola d'ordine";
    text(secret);
    open();
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 51, "\u{7f}", command);
    check!("deleting says nothing until the panel closes", !warns());
    app().close_panel();
    spin(mtm, 0.05);
    check!("a deleted clip that is still on the disk is a warning", warns() && menu() == [tr().not_erased]);
    check!("that never says which one", !app().tip().contains(secret) && !menu()[0].contains(secret));
    allow();
    app().set_erase_due();
    app().erase_if_due(std::time::Instant::now());
    check!("until it is erased", !warns() && menu().is_empty());

    // A history that cannot be read is not an empty one.
    meddle(dir, "ALTER TABLE clips RENAME TO away");
    open();
    check!("the panel does not look empty when it cannot read", says(&page(), tr().cannot_open_history));
    app().close_panel();
    meddle(dir, "ALTER TABLE away RENAME TO clips");
    open();
    check!("and goes on once it can", app().with_panel(|p| p.count()) == Some(titles("").len()));
    app().close_panel();
    spin(mtm, 0.05);
    app().set_damaged();
    app().open_panel(false);
    let first = is_open();
    spin(mtm, 0.05);
    app().open_panel(false);
    check!("a damaged one is explained before the panel opens", !first && is_open());
    app().close_panel();

    // The shortcut belongs to another app.
    app().open_settings();
    let prefs = app().prefs().expect("the settings");
    prefs.select_tab(0);
    spin(mtm, 0.4);
    let page = prefs.window().contentView().expect("contents");
    let note = || {
        let all = find::<NSTextField>(&page);
        all.iter().any(|t| t.stringValue().to_string() == tr().shortcut_taken && !t.isHiddenOrHasHiddenAncestor())
    };
    let height = || prefs.window().frame().size.height;
    let before = (note(), height());
    app().set_shortcut_refused(true);
    app().shortcut_changed();
    spin(mtm, 0.4);
    check!("the settings say that the shortcut is taken", !before.0 && note() && height() > before.1);
    app().set_shortcut_refused(false);
    app().shortcut_changed();
    spin(mtm, 0.4);
    check!("for as long as it is", !note() && height() == before.1);
    prefs.window().close();
    drop((prefs, page));
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

/// Two copies of the app never work on the same history.
fn being_alone(mtm: MainThreadMarker, dir: &Path) {
    use std::time::Duration;
    let first = alone::alone(dir, Duration::ZERO);
    check!("the history belongs to the first one", first.is_some());
    check!("not to the second one", alone::alone(dir, Duration::from_millis(100)).is_none());
    check!("another history is free", {
        let other = dir.join("another");
        std::fs::create_dir_all(&other).expect("a folder");
        let free = alone::alone(&other, Duration::ZERO).is_some();
        std::fs::remove_dir_all(&other).expect("removed");
        free
    });
    // The programs it starts, such as the one that reads images, must not keep it.
    let mut child = std::process::Command::new("/bin/sleep").arg("20").spawn().expect("a process");
    let place = dir.to_path_buf();
    let second = std::thread::spawn(move || alone::alone(&place, Duration::from_secs(10)).is_some());
    std::thread::sleep(Duration::from_millis(200));
    drop(first);
    check!("the second one waits for the first to close", second.join().is_ok_and(|got| got));
    let _ = child.kill().and_then(|()| child.wait());

    alone::answer_the_others(app(), dir);
    let open = || app().with_panel(|_| ()).is_some();
    alone::call_the_other(&dir.join("another"));
    spin(mtm, 0.3);
    check!("a call about another history is not for us", !open());
    alone::call_the_other(dir);
    check!("the one that is running shows its panel", wait(mtm, &open));
    app().close_panel();
    spin(mtm, 0.1);
}

/// A large history is cleared a little at a time, and nobody notices.
fn clearing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let history = dir.join("history.sqlite");
    // From outside, or it would take a thousand looks at the pasteboard.
    let fill = |many: usize, size: usize| {
        let mut store = Store::open(&history).expect("the history");
        for i in 0..many {
            let data = format!("riga {i} {}", "parola ".repeat(size / 7)).into_bytes();
            let c =
                Capture { reps: vec![Representation { item: 0, uti: uti::TEXT.into(), data }], ..Capture::default() };
            let (c, kind) = c.normalize().expect("a text");
            store.insert(&c, kind, None, system::now()).expect("stored");
        }
    };
    let on_disk = || {
        let count = std::process::Command::new("/usr/bin/sqlite3")
            .arg(&history)
            .arg("PRAGMA busy_timeout = 5000; SELECT COUNT(*) FROM clips")
            .output()
            .expect("a number");
        String::from_utf8_lossy(&count.stdout).lines().last().and_then(|l| l.parse::<usize>().ok()).expect("a number")
    };
    fill(3000, 5000);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"fissato")]]);
    app().toggle_pin(&[newest()]);
    let start = std::time::Instant::now();
    app().clear();
    let took = start.elapsed().as_millis();
    let left = on_disk();
    check!("a cleared history is empty at once", titles("") == ["fissato"]);
    check!(format!("without erasing all of it before going on ({took} ms, {left} left)"), left > 1);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"nuovo")]]);
    app().open_panel(false);
    spin(mtm, 0.2);
    let before = on_disk();
    spin(mtm, 0.3);
    check!("it waits for who is at the panel", on_disk() == before && before > 2);
    check!("who sees only what is there", app().with_panel(|p| p.count()) == Some(2));
    app().close_panel();
    let done = (0..20).any(|_| wait(mtm, &|| !app().store().is_clearing()));
    check!("then it goes on to the end by itself", done && on_disk() == 2);
    check!("and what was copied meanwhile stays", titles("") == ["fissato", "nuovo"]);

    // Something stops it halfway.
    let warns = || app().troubles().fault().is_some();
    fill(300, 100);
    app().store().start_clearing().expect("started");
    meddle(dir, "CREATE TRIGGER refuse BEFORE DELETE ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END");
    app().set_erase_due();
    app().erase_if_due(std::time::Instant::now());
    check!("what cannot be erased is said, and does not come back", warns() && titles("") == ["fissato"]);
    meddle(dir, "DROP TRIGGER refuse");
    app().set_erase_due();
    app().erase_if_due(std::time::Instant::now());
    let done = wait(mtm, &|| !app().store().is_clearing());
    check!("then it is tried again", done && !warns() && on_disk() == 1);

    // Quitting waits for clips that were deleted. A small one before a large one is where
    // it once waited for ever.
    fill(1, 9_000_000);
    fill(1, 10);
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
    (0..2).for_each(|_| press(mtm, 51, "\u{7f}", NSEventModifierFlags::Command));
    let two = app().deleted().len() == 2;
    let start = std::time::Instant::now();
    app().finish_deleting();
    app().finish_erasing();
    let took = start.elapsed().as_secs_f64();
    let done = two && on_disk() == 1 && titles("") == ["fissato"];
    check!(format!("quitting erases a small clip and a large one ({took:.1} s)"), done && took < 5.0);
    app().close_panel();

    // A lower limit.
    fill(1500, 5000);
    app().apply(Settings { max_mb: 1, ..app().settings() });
    app().purge();
    let done = (0..20).any(|_| wait(mtm, &|| app().store().usage().is_ok_and(|u| u.1 <= 1_005_000)));
    check!("a lower limit is applied in the same way", done && titles("").len() > 150);
    app().apply(Settings::default());
    unpin_all();
    app().clear();
}

/// Puts noise where a table or an index of the history begins, as a bad disk would.
fn damage(dir: &Path, name: &str) {
    use std::os::unix::fs::FileExt;
    let history = dir.join("history.sqlite");
    // Everything has to be in the file, and nothing in the log or in memory.
    let sql = format!("PRAGMA wal_checkpoint(TRUNCATE); SELECT rootpage FROM sqlite_master WHERE name = '{name}'");
    let found = std::process::Command::new("/usr/bin/sqlite3").arg(&history).arg(sql).output().expect("a page");
    app().store().release_memory();
    let page: u64 = String::from_utf8_lossy(&found.stdout).lines().last().and_then(|l| l.parse().ok()).expect("a page");
    let file = std::fs::OpenOptions::new().write(true).open(&history).expect("the history");
    file.write_all_at(&[0xA5; 4096], (page - 1) * 4096).expect("damaged");
}

/// A history that turns out to be damaged while the app is in use.
fn recovering(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    unpin_all();
    app().store().clear().expect("cleared");
    let usual = Settings { position: PanelPosition::Center, max_mb: 250, ..Settings::default() };
    app().apply(usual.clone());
    let clips = ["tre", "due", "uno"];
    clips.iter().rev().for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    let ids = || -> HashSet<i64> {
        app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect()
    };
    let aside = || {
        let files = std::fs::read_dir(dir).expect("folder").flatten();
        files.filter(|f| f.file_name().to_string_lossy().starts_with("history.damaged-")).count()
    };
    let before = ids();
    app().recover_if_damaged();
    check!("a good history is left alone", titles("") == clips && aside() == 0);
    damage(dir, "clips");
    ALERTS.take();
    app().open_panel(false);
    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    check!("a list that cannot be read does not look empty", says(&page, tr().cannot_open_history));
    drop(page);
    app().recover_if_damaged();
    check!("then the panel gives way to what happened", app().with_panel(|_| ()).is_none());
    check!("which is said", wait(mtm, &|| ALERTS.take() == [tr().history_damaged]));
    let mut back = titles("");
    back.sort();
    check!("the clips are there again, the same ones", back == ["due", "tre", "uno"] && ids() == before);
    check!("the damaged file is kept, because their dates are lost", aside() == 1);
    check!("the settings are those in use", app().store().settings().is_ok_and(|s| s == usual));
    let mode = std::fs::metadata(dir.join("settings.json")).expect("a file").permissions().mode() & 0o777;
    let kept = settings_file::kept(dir);
    check!("which are also in a file of their own, only for the user", kept == Some(usual.clone()) && mode == 0o600);
    app().pause_until(Settings::UNTIL_RESUMED);
    let paused = settings_file::kept(dir).is_some_and(|s| s.paused_until == Settings::UNTIL_RESUMED);
    app().pause_until(0);
    check!("a pause too", paused && settings_file::kept(dir) == Some(usual.clone()));
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"quattro")]]);
    check!("and copies are saved again", titles("quattro").len() == 1);
    app().open_panel(false);
    check!("it is said once", app().with_panel(|_| ()).is_some());
    app().close_panel();
    spin(mtm, 0.1);
    app().clear();
    check!("clearing the history deletes the damaged file", aside() == 0);
}

/// Quitting, in any way, does not throw away a text that was changed.
fn leaving(mtm: MainThreadMarker, board: &NSPasteboard) {
    let command = NSEventModifierFlags::Command;
    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    ["due", "uno"].iter().for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    let edit = |nth: usize| {
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        (0..nth).for_each(|_| press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty()));
        press(mtm, 14, "e", command);
        app().editors().into_iter().rfind(|e| !e.is_closed()).expect("a text to change")
    };
    let ns = NSApplication::sharedApplication(mtm);
    // SAFETY: a method of the app, with the type its protocol gives it.
    let ask = || -> NSApplicationTerminateReply { unsafe { msg_send![app(), applicationShouldTerminate: &*ns] } };
    let quit = || {
        spin(mtm, 0.05);
        QUIT.take()
    };
    // Where it has to happen, a slow Mac can take longer.
    let quits = || wait(mtm, &|| QUIT.take());
    let discard = |e: &Editor| press_in(mtm, e.window(), 51, "\u{7f}", command);
    let keep = |e: &Editor| press_in(mtm, e.window(), 53, "\u{1b}", NSEventModifierFlags::empty());

    let (one, two) = (edit(0), edit(1));
    ask();
    check!("texts left as they were do not stop anybody", quits() && !one.asks() && !two.asks());
    [&one, &two].iter().for_each(|e| e.text().setString(ns_string!("cambiato")));
    check!("quitting waits for the changed ones", ask() == NSApplicationTerminateReply::TerminateLater && !quit());
    check!("which ask, all of them", one.asks() && two.asks());
    keep(&one);
    check!("keeping one keeps them all, and Copylatch", !one.asks() && !two.asks() && !quit());
    discard(&one);
    check!("then closing one quits nothing", one.window().isVisible());
    ask();
    discard(&one);
    check!("with one answer it still waits", !one.window().isVisible() && two.asks() && !quit());
    press_in(mtm, two.window(), 1, "s", command);
    check!("with the last it quits, and what was saved is there", quits() && titles("") == ["uno", "cambiato"]);
    drop((one, two));
    spin(mtm, 0.6);

    // The others are still there to be written in, and nobody has asked about them.
    let write = |e: &Editor, text: &str| {
        e.text().setString(&NSString::from_str(text));
        e.text().didChangeText();
    };
    let (one, two) = (edit(0), edit(1));
    write(&one, "uno, cambiato");
    ask();
    write(&two, "due, cambiato");
    check!("writing in another text is going on with it", !one.asks() && !two.asks());
    one.window().close();
    two.window().close();
    check!("and then Copylatch stays", !quit());
    drop((one, two));
    spin(mtm, 0.6);
    let (one, two) = (edit(0), edit(1));
    write(&one, "uno, cambiato");
    ask();
    // In the same turn of the loop, and without a word from the keyboard.
    one.window().close();
    two.text().setString(ns_string!("due, cambiato"));
    check!("they are looked at again just before quitting", !quit() && two.window().isVisible());
    two.window().close();
    drop((one, two));
    spin(mtm, 0.6);

    // As macOS does it, which stops here until the answer.
    let e = edit(0);
    e.text().setString(ns_string!("cambiato ancora"));
    let keep_soon = |e: &Editor| {
        // SAFETY: the selector exists and takes one object argument.
        unsafe {
            let modes = NSArray::from_slice(&[NSRunLoopCommonModes]);
            e.performSelector_withObject_afterDelay_inModes(sel!(keepEditing:), None, 0.3, &modes);
        }
    };
    keep_soon(&e);
    let start = std::time::Instant::now();
    ns.terminate(None);
    let waited = start.elapsed().as_secs_f64();
    check!(format!("macOS waits for the answer: {waited:.1} s"), waited > 0.25 && e.window().isVisible() && !e.asks());

    e.window().close();
    drop(e);
    spin(mtm, 0.6);
    app().apply(Settings { paste_directly: true, ..app().settings() });
    let e = edit(0);
    write(&e, "da incollare");
    // SAFETY: as above.
    unsafe {
        let modes = NSArray::from_slice(&[NSRunLoopCommonModes]);
        e.performSelector_withObject_afterDelay_inModes(sel!(useText:), None, 0.2, &modes);
    }
    let pasted = app().times_pasted();
    TOO_SOON.set(false);
    ns.terminate(None);
    check!("a text used while macOS waits is pasted, and then it quits", {
        app().times_pasted() == pasted + 1 && quits() && !TOO_SOON.get()
    });
    drop(e);
    spin(mtm, 0.6);
    let (one, two) = (edit(0), edit(1));
    write(&one, "da incollare per primo");
    write(&two, "da incollare per secondo");
    ask();
    // Before the first has been pasted.
    // SAFETY: the method takes one object, or nothing.
    [&one, &two].iter().for_each(|e| unsafe { msg_send![&***e, useText: None::<&AnyObject>] });
    let there = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    check!("a second text does not take the place of the first", {
        there.as_deref() == Some("da incollare per primo") && two.window().isVisible() && !one.window().isVisible()
    });
    spin(mtm, 0.2);
    check!("and Copylatch waits for it", !quit() && two.asks());
    press_in(mtm, two.window(), 36, "\r", command);
    spin(mtm, 0.2);
    check!("which can be pasted after that", quits() && !TOO_SOON.get() && !two.window().isVisible());
    drop((one, two));
    spin(mtm, 0.6);
    app().apply(Settings { paste_directly: false, ..app().settings() });
    let e = edit(0);
    write(&e, "cambiato ancora");

    // An update has already put the new version in place.
    keep_soon(&e);
    app().restart();
    spin(mtm, 0.1);
    check!("an update asks too, and lets one go on", !quit() && e.window().isVisible() && !e.asks());
    e.window().close();
    check!("then it restarts once the text is closed", quits());
    drop(e);
    spin(mtm, 0.6);

    let e = edit(0);
    e.text().setString(ns_string!("cambiato di nuovo"));
    check!("uninstalling asks before it begins", !app().settle_texts(Leaving::Uninstalling) && e.asks());
    keep(&e);

    // An update asks before it touches anything. This one would fail, and say so.
    let u = app().updates();
    let nowhere = std::env::temp_dir().join("copylatch-self-test-nowhere/Copylatch.app");
    let url = format!("file://{}", nowhere.with_extension("zip").display());
    let new = release_json("99.0.0", "Copylatch-99.0.0.zip", &url);
    let offer = || u.offer(update::parse(new.as_bytes()).expect("valid"), Some(Place::trusting(&nowhere, "")), true);
    let install = || {
        u.told.take();
        u.window().expect("the new version").click(2);
        spin(mtm, 0.6);
    };
    let failed = || !u.told.borrow().is_empty();
    offer();
    // Forgets the threads of the updates before.
    u.leave();
    install();
    check!("an update asks before it is installed", e.asks() && !failed());
    keep(&e);
    spin(mtm, 0.6);
    check!("it is not, if one goes on writing, but it is still offered", !failed() && u.window().is_some());
    check!("and nothing works on it out of sight", !u.has_worked());
    install();
    let asked = e.asks();
    u.window().expect("the new version").click(1);
    spin(mtm, 0.1);
    check!("whoever then puts it off is not asked any more", asked && !e.asks() && u.window().is_none());
    offer();
    e.window().close();
    drop(e);
    spin(mtm, 0.6);
    check!("and the next time it waits for a click", !failed() && u.window().is_some());
    let e = edit(0);
    write(&e, "un altro cambiato");
    install();
    discard(&e);
    check!("without the text it goes on by itself", wait(mtm, &failed) && u.has_worked());
    drop(e);

    // What opens the new version waits for this one to quit, but not for long.
    let e = edit(0);
    write(&e, "scritto intanto");
    keep_soon(&e);
    u.left_behind.take();
    u.relaunch(&nowhere);
    spin(mtm, 0.1);
    check!("nothing waits for Copylatch to quit while one is writing", !quit() && u.left_behind.get() == 0);
    e.window().close();
    let leave = || {
        // SAFETY: the method takes a notification, with no object, and returns nothing.
        unsafe {
            let news = NSNotification::notificationWithName_object(ns_string!("test"), None);
            let _: () = msg_send![app(), leaving: &*news];
        }
    };
    let restarts = quits();
    leave();
    leave();
    check!("only when it does, and once", restarts && u.left_behind.get() == 1);
    u.close();
    drop(e);
    spin(mtm, 0.6);
    app().apply(Settings::default());
}

/// ⌫ alone deletes clips too, but never while it may still be about the search.
fn deleting(mtm: MainThreadMarker, board: &NSPasteboard) {
    const BACK: u16 = 51;
    const FORWARD: u16 = 117;
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let shift = NSEventModifierFlags::Shift;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let field = || {
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        find::<NSSearchField>(&page).remove(0)
    };
    let typed = || field().stringValue().to_string();
    let writing = || field().currentEditor().expect("the search has the keyboard");
    let write = |s: &str| {
        let range = NSRange::new(NSNotFound as usize, 0);
        // SAFETY: a method of every text view. No range means where the caret is.
        let _: () = unsafe { msg_send![&*writing(), insertText: &*NSString::from_str(s), replacementRange: range] };
        spin(mtm, 0.03);
    };
    let chosen = || app().with_panel(|p| p.chosen()).unwrap_or_default();
    let selected = || {
        let id = app().with_panel(|p| p.selected()).flatten()?;
        Some(app().store().clip(id).expect("clip").expect("exists").title)
    };
    let is = |title: &str| selected().as_deref() == Some(title);
    let point = |row: isize| _ = app().with_panel(|p| p.point_at_row(row));
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let undo = || press(mtm, 6, "z", command);
    // The time is that of the event: the tests need not wait.
    let clock = Cell::new(0.0);
    let hit = |code: u16, flags: NSEventModifierFlags, after: f64, repeated: bool| {
        clock.set(clock.get() + after);
        let s = NSString::from_str(if code == BACK { "\u{7f}" } else { "\u{F728}" });
        // As a real keyboard does.
        let flags = if code == FORWARD { flags | NSEventModifierFlags::Function } else { flags };
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, NSPoint::ZERO, flags, clock.get(), window.windowNumber(), None, &s, &s, repeated, code,
        );
        send(mtm, window, event);
    };
    // Long after anything else, and one right after the other.
    let delete = |code| hit(code, none, 10.0, false);
    let tap = |code| hit(code, none, 0.2, false);
    let keep = |code| (0..5).for_each(|_| hit(code, none, 0.05, true));
    let all = ["uno", "due", "tre", "quattro"];
    let start = || {
        app().close_panel();
        spin(mtm, 0.02);
        app().store().clear().expect("cleared");
        app().apply(Settings::default());
        all.iter().rev().for_each(|s| text(s));
        app().open_panel(false);
        spin(mtm, 0.05);
        clock.set(NSProcessInfo::processInfo().systemUptime());
    };

    for (key, code) in [("delete", BACK), ("forward delete", FORWARD)] {
        // What it deletes, and how it comes back.
        start();
        delete(code);
        check!(format!("{key} with nothing selected deletes nothing"), titles("") == all && selected().is_none());
        point(2);
        delete(code);
        check!(format!("{key} deletes the clip under the mouse"), titles("") == ["uno", "tre", "quattro"]);
        check!("and the footer says it", { app().with_panel(|p| p.notice_button()).flatten().is_some() && is("tre") });
        keep(code);
        check!(format!("{key} kept down deletes one"), {
            titles("").len() == 3 && app().with_panel(|p| p.notice_button()).flatten().is_some()
        });
        tap(code);
        check!("pressed again, it deletes the next one", titles("") == ["uno", "quattro"] && is("quattro"));
        undo();
        check!("command-Z brings back the last one", titles("") == ["uno", "tre", "quattro"] && is("tre"));
        undo();
        check!("and then the first", titles("") == all && is("due"));
        app().with_panel(|p| p.select_first());
        down(none);
        delete(code);
        check!(format!("{key} deletes the clip chosen with the arrows"), titles("") == ["uno", "tre", "quattro"]);
        undo();
        app().with_panel(|p| p.select_first());
        down(shift);
        delete(code);
        check!(format!("{key} deletes several clips"), titles("") == ["tre", "quattro"] && chosen().is_empty());
        keep(code);
        check!("also when kept down, the button to undo stays", {
            app().with_panel(|p| p.notice_button()).flatten().is_some()
        });
        tap(code);
        check!("and then nothing else", titles("") == ["tre", "quattro"]);
        undo();
        check!("they come back together", titles("") == all && chosen().len() == 2);

        // With a text it is about the text, wherever the mouse is.
        start();
        write("tre");
        if code == FORWARD {
            writing().setSelectedRange(NSRange::new(0, 0));
        }
        let left = if code == BACK { ["tr", "t", ""] } else { ["re", "e", ""] };
        for left in left {
            point(1);
            tap(code);
            check!(format!("{key} edits the search: “{left}”"), typed() == left && titles("") == all);
        }
        check!("once it is empty nothing is selected", selected().is_none());
        // The mouse is bumped, and the row under it is selected.
        point(1);
        check!("the mouse selects a clip", is("uno"));
        (0..6).for_each(|_| tap(code));
        check!(format!("{key} pressed many times to empty the search deletes no clip"), titles("") == all);
        delete(code);
        check!("but it does after a pause", titles("") == all[1..]);
        undo();

        // The same with one long press, also when the first repeat takes its time.
        write("t");
        if code == FORWARD {
            writing().setSelectedRange(NSRange::new(0, 0));
        }
        delete(code);
        check!("one press empties a short search", typed().is_empty());
        point(1);
        hit(code, none, 2.0, true);
        keep(code);
        check!(format!("{key} kept down to empty the search deletes no clip"), titles("") == all && is("uno"));
        tap(code);
        check!("nor does letting go and pressing again", titles("") == all);

        // Whatever emptied the search, the taps that were meant for it may still come.
        let escape = || press(mtm, 53, "\u{1b}", none);
        // As the clear button and Cut do, without the pasteboard.
        let cut = || {
            writing().setSelectedRange(NSRange::new(0, 3));
            write("");
        };
        // The clip that comes back is not among the results, so the search goes away.
        let bring_back = || {
            point(1);
            press(mtm, 51, "\u{7f}", command);
            app().with_panel(|p| p.set_filter(2));
            undo();
        };
        for (how, empty) in [("escape", &escape as &dyn Fn()), ("cutting", &cut), ("undoing", &bring_back)] {
            start();
            write("tre");
            empty();
            check!(format!("{how} empties the search"), typed().is_empty() && titles("") == all);
            point(1);
            // One pressed before, that arrives late, does not make the pause shorter.
            hit(code, none, -0.8, false);
            hit(code, none, 0.9, false);
            (0..6).for_each(|_| tap(code));
            keep(code);
            check!(format!("{key} right after {how} deletes no clip"), titles("") == all && is("uno"));
            delete(code);
            check!("but it does after a pause", titles("") == all[1..]);
        }

        // While an input method is composing, the key is its own.
        start();
        let (nowhere, caret) = (NSRange::new(NSNotFound as usize, 0), NSRange::new(1, 0));
        // SAFETY: a method of every text view.
        let _: () = unsafe {
            msg_send![&*writing(), setMarkedText: ns_string!("か"), selectedRange: caret, replacementRange: nowhere]
        };
        point(1);
        delete(code);
        check!(format!("{key} leaves clips alone while composing"), titles("") == all);
        app().with_panel(|p| p.type_text(""));
        point(1);
        tap(code);
        check!("also right after", titles("") == all);

        // While a name is being written, too.
        start();
        point(1);
        press(mtm, 15, "r", command);
        check!("a name is being written", name_field().is_some());
        (0..3).for_each(|_| delete(code));
        check!(format!("{key} in an empty name deletes no clip"), titles("").len() == 4 && name_field().is_some());
        press(mtm, 53, "\u{1b}", none);

        // Other modifiers make it another key, unless they are down for the shortcut.
        let control = NSEventModifierFlags::Control;
        for flags in [shift, control, NSEventModifierFlags::Option] {
            point(2);
            hit(code, flags, 10.0, false);
        }
        check!(format!("{key} with other modifiers deletes no clip"), titles("") == all);
        app().close_panel();
        app().open_panel(false);
        for held in [command | shift, control | NSEventModifierFlags::Option] {
            app().with_panel(|p| p.hold(8, held));
            point(1);
            hit(code, held, 10.0, false);
            check!(format!("{key} works with the shortcut still down"), titles("") == all[1..]);
            app().with_panel(|p| p.modifiers(none));
            undo();
        }
    }
    app().close_panel();
    spin(mtm, 0.05);
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
}

/// A wheel that turns by this many points, as macOS tells it to a view.
fn wheel(points: i32) -> Retained<NSEvent> {
    #[repr(C)]
    struct CgEvent([u8; 0]);
    // SAFETY: how CoreGraphics names what a CGEventRef points to.
    unsafe impl RefEncode for CgEvent {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateScrollWheelEvent2(
            source: *mut c_void,
            units: u32,
            wheels: u32,
            first: i32,
            second: i32,
            third: i32,
        ) -> *mut CgEvent;
        fn CFRelease(object: *mut c_void);
    }
    // SAFETY: the event is only made, never posted, and released once.
    unsafe {
        let event = CGEventCreateScrollWheelEvent2(std::ptr::null_mut(), 0, 1, points, 0, 0);
        let made: Option<Retained<NSEvent>> = msg_send![NSEvent::class(), eventWithCGEvent: event];
        CFRelease(event.cast());
        made.expect("an event")
    }
}

/// The mouse and the arrows on the same list: neither takes the selection from the other.
fn steering(mtm: MainThreadMarker, board: &NSPasteboard) {
    const DOWN: (u16, &str) = (125, "\u{F701}");
    const UP: (u16, &str) = (126, "\u{F700}");
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let selected = || {
        let id = app().with_panel(|p| p.selected()).flatten()?;
        Some(app().store().clip(id).expect("clip").expect("exists").title)
    };
    let is = |title: &str| selected().as_deref() == Some(title);
    let clock = || NSProcessInfo::processInfo().systemUptime();
    let press = |mtm, code, chars: &str, flags| {
        keyboard_at(mtm, clock(), NSEventType::KeyDown, code, chars, flags, false);
    };
    let key = |(code, chars): (u16, &str)| press(mtm, code, chars, none);
    let repeat = |(code, chars): (u16, &str), times: usize| {
        (0..times).for_each(|_| keyboard_at(mtm, clock(), NSEventType::KeyDown, code, chars, none, true));
    };
    // The time is that of the key, however late a slow Mac hears it.
    let delete_at = |when: f64| {
        for flags in [none, command] {
            keyboard_at(mtm, when, NSEventType::KeyDown, 51, "\u{7f}", flags, false);
        }
    };
    // The middle of a row, that far from the left of the list.
    let on_row = |row: isize, x: f64| {
        let (list, window) = (list(), app().with_panel(|p| p.windows().0).expect("the panel is open"));
        let at = NSPoint::new(x, list.rectOfRow(row).mid().y);
        window.convertPointToScreen(list.convertPoint_toView(at, None))
    };
    let mouse = |at: NSPoint| _ = app().with_panel(|p| p.move_mouse(at));
    let by = |at: NSPoint, x: f64, y: f64| NSPoint::new(at.x + x, at.y + y);
    let part = |a: NSPoint, b: NSPoint, way: f64| NSPoint::new(a.x + (b.x - a.x) * way, a.y + (b.y - a.y) * way);
    // Goes there a few points at a time, and says which clips were selected on the way.
    let glide = |from: NSPoint, to: NSPoint| {
        let steps = ((to.x - from.x).hypot(to.y - from.y) / 7.0).ceil() as usize;
        let mut seen: Vec<String> = Vec::new();
        for step in 0..=steps {
            mouse(part(from, to, step as f64 / steps as f64));
            seen.extend(selected());
        }
        seen.dedup();
        seen
    };
    let roll = |points: f64| {
        let (list, scroll) = (list(), list().enclosingScrollView().expect("a scroll view"));
        let clip = scroll.contentView();
        clip.scrollToPoint(NSPoint::new(0.0, list.visibleRect().origin.y + points));
        scroll.reflectScrolledClipView(&clip);
        // SAFETY: the constant is AppKit's own. This is how it says that the user did it.
        unsafe {
            NSNotificationCenter::defaultCenter()
                .postNotificationName_object(NSScrollViewDidLiveScrollNotification, Some(&scroll));
        }
    };
    let shown = || app().with_panel(|p| p.preview()).flatten().and_then(|p| p.clip());
    let id = || app().with_panel(|p| p.selected()).flatten();
    let top = || press(mtm, UP.0, UP.1, command);
    // Longer than anything here waits for.
    let pause = || spin(mtm, 0.4);
    let start = |spot: u32| {
        app().close_panel();
        let panel = Arrangement { spot: Some((spot, 100_000)), ..Arrangement::default() };
        app().apply(Settings { panel, ..Settings::default() });
        app().open_panel(false);
        spin(mtm, 0.05);
    };

    app().close_panel();
    app().store().clear().expect("cleared");
    // Row 0 is the title, and row n is clip n.
    (1..=30).rev().for_each(|i| copy(mtm, board, "Notes", &[&[(uti::TEXT, format!("nota {i}").as_bytes())]]));

    // A bump.
    start(50_000);
    let rest = on_row(5, 100.0);
    mouse(rest);
    check!("coming from afar, the mouse selects", is("nota 5"));
    top();
    key(DOWN);
    mouse(by(rest, 1.0, 0.0));
    mouse(by(rest, 3.0, 4.0));
    check!("after a key, a bump of the mouse selects nothing", is("nota 2"));
    mouse(by(rest, 4.0, 4.0));
    check!("after more than five points the mouse counts", is("nota 5"));
    let edge = by(on_row(5, 100.0), 0.0, -list().rectOfRow(5).size.height / 2.0);
    mouse(by(edge, 0.0, 1.0));
    mouse(by(edge, 0.0, -1.0));
    check!("and from there every point does", is("nota 6"));
    key(UP);
    mouse(by(edge, 0.0, 2.0));
    check!("until the next key", is("nota 5"));
    press(mtm, 35, "p", command);
    press(mtm, 35, "p", command);
    mouse(by(edge, 0.0, -2.0));
    check!("whatever it does", is("nota 5"));

    // The end of the list.
    start(50_000);
    repeat(DOWN, 1);
    check!("an arrow that repeats enters the list", is("nota 1"));
    repeat(DOWN, 33);
    check!("held down, it stops at the end", is("nota 30"));
    key(DOWN);
    check!("a new press starts again from the top", is("nota 1"));
    repeat(UP, 2);
    check!("held up, it stops at the top", is("nota 1"));
    key(UP);
    check!("a new press goes to the end", is("nota 30"));
    let control = NSEventModifierFlags::Control;
    keyboard(mtm, NSEventType::KeyDown, 45, "n", control, true);
    check!("control-N held down stops too", is("nota 30"));
    press(mtm, 45, "n", control);
    check!("and starts again when pressed", is("nota 1"));

    // When the preview follows.
    start(50_000);
    let since = std::time::Instant::now();
    key(DOWN);
    check!("the first preview waits", shown().is_none() || since.elapsed().as_secs_f64() > 0.12);
    preview(mtm);
    let quick = |go: &dyn Fn()| {
        go();
        let before = std::time::Instant::now();
        spin(mtm, 0.03);
        (id().is_some() && shown() == id(), before.elapsed().as_secs_f64() < 0.1)
    };
    check!("with one open, an arrow changes it at once", quick(&|| key(DOWN)).0);
    let waits = |(shown, soon): (bool, bool)| !shown || !soon;
    check!("not one that repeats", waits(quick(&|| repeat(DOWN, 1))));
    pause();
    check!("until it rests", shown() == id());
    check!(
        "nor the mouse",
        waits(quick(&|| {
            mouse(on_row(7, 100.0));
            mouse(on_row(8, 100.0));
        }))
    );
    pause();
    check!("until it rests too", is("nota 8") && shown() == id());

    // On the way to the preview.
    for (spot, side, x) in [(50_000, "right", 130.0), (950_000, "left", 270.0)] {
        start(spot);
        mouse(on_row(7, x));
        mouse(on_row(8, x));
        let window = preview(mtm).expect("the preview is open");
        let right = beside(window, frame()) && window.min().x > frame().min().x;
        check!(format!("the preview is on the {side}"), right == (side == "right"));
        // One of its buttons, near the bottom.
        let button =
            NSPoint::new(if right { window.min().x + 60.0 } else { window.max().x - 60.0 }, window.min().y + 22.0);
        let from = on_row(8, x);
        let far = NSPoint::new(if right { window.max().x - 30.0 } else { window.min().x + 30.0 }, button.y);
        check!("on the way to its farthest button the clip stays", glide(from, far) == ["nota 8"]);
        mouse(on_row(7, x));
        mouse(from);
        preview(mtm);
        check!("and to the nearest", glide(from, button) == ["nota 8"]);
        pause();
        check!("and also there", is("nota 8") && shown() == id());

        // Back, and stopping halfway.
        mouse(on_row(8, x));
        check!("coming back selects as always", is("nota 8"));
        // On the same way, but only as far as two rows above.
        let near = part(from, button, (on_row(6, x).y - from.y) / (button.y - from.y));
        check!("over two other clips", glide(from, near) == ["nota 8"]);
        // Before it is selected: on a slow Mac it would be told too late.
        let landing = clock();
        check!("whoever stops there means the clip under the mouse", wait(mtm, &|| is("nota 6")));
        delete_at(landing + 0.1);
        check!("but cannot delete it before seeing it", titles("").len() == 30 && is("nota 6"));
        pause();
        for (flags, late) in [(none, 0.1), (command, -0.3)] {
            keyboard_at(mtm, landing + late, NSEventType::KeyDown, 51, "\u{7f}", flags, false);
        }
        check!("not even with a key pressed then and heard later", titles("").len() == 30 && is("nota 6"));
        press(mtm, 51, "\u{7f}", none);
        check!("only after", titles("").len() == 29);
        press(mtm, 6, "z", command);

        mouse(on_row(7, x));
        mouse(from);
        preview(mtm);
        glide(from, near);
        app().with_panel(|p| p.click(6, command));
        check!("a click means the clip under the mouse, and only that", {
            is("nota 6") && app().with_panel(|p| p.chosen().len()) == Some(1)
        });
        press(mtm, 53, "\u{1b}", none);
        // The click is heard when the mouse is already somewhere else.
        mouse(on_row(7, x));
        mouse(from);
        preview(mtm);
        glide(from, near);
        app().with_panel(|p| p.mouse_is_at(part(from, button, (on_row(5, x).y - from.y) / (button.y - from.y))));
        app().with_panel(|p| p.click(6, command));
        check!("it is about where it was, not where the mouse is now", {
            is("nota 6") && app().with_panel(|p| p.chosen().len()) == Some(1)
        });
        press(mtm, 51, "\u{7f}", command);
        check!("and what was clicked can be deleted at once", titles("").len() == 29);
        press(mtm, 6, "z", command);

        // Any other direction.
        mouse(on_row(7, x));
        mouse(on_row(8, x));
        preview(mtm);
        check!("straight up, every clip is selected", glide(from, on_row(5, x)).len() == 4);
        mouse(on_row(8, x));
        let away = on_row(6, if right { 20.0 } else { 380.0 });
        check!("and away from the preview", glide(on_row(8, x), away).len() == 3);

        // The mouse stood still at the edge of the row, and then went to the preview.
        let edge = by(on_row(8, x), 0.0, list().rectOfRow(8).size.height / 2.0);
        mouse(on_row(7, x));
        mouse(by(edge, 0.0, -3.0));
        preview(mtm);
        pause();
        mouse(by(edge, if right { 6.0 } else { -6.0 }, 2.0));
        check!("after a pause, only the new direction counts", is("nota 8"));
        pause();

        // A key comes first.
        mouse(on_row(8, x));
        glide(from, near);
        key(DOWN);
        pause();
        check!("a key wins over a mouse that has stopped", is("nota 9"));
        mouse(on_row(7, x));
        mouse(from);
        preview(mtm);
        glide(from, near);
        roll(20.0);
        check!("and the wheel does not wait", selected().is_some() && !is("nota 8"));

        // A flick, an arrow while the list still goes, and then to the preview.
        start(spot);
        mouse(on_row(7, x));
        mouse(from);
        preview(mtm);
        let flick = std::time::Instant::now();
        roll(6.0);
        key(DOWN);
        let kept = selected();
        mouse(part(from, button, 0.05));
        roll(6.0);
        glide(part(from, button, 0.05), near);
        roll(6.0);
        let in_time = flick.elapsed().as_secs_f64() < 0.12;
        check!("a list that goes by itself does not stop who goes to the preview", !in_time || selected() == kept);
    }

    // The wheel.
    start(50_000);
    let under = || {
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let at = list().convertPoint_fromView(window.convertPointFromScreen(rest), None);
        format!("nota {}", list().rowAtPoint(at))
    };
    mouse(rest);
    top();
    roll(2.0);
    roll(-2.0);
    check!("a wheel that is only brushed selects nothing", is("nota 1"));
    roll(60.0);
    check!("the wheel selects what comes under the mouse", is(&under()) && !is("nota 1"));
    let (turning, coming) = (std::time::Instant::now(), clock());
    roll(120.0);
    check!("and goes on", is(&under()));
    delete_at(coming + 0.1);
    check!("a clip that has just come there is not deleted", titles("").len() == 30);
    roll(120.0);
    // On a slow Mac it can be another turn by now.
    let same = turning.elapsed().as_secs_f64() < 0.15;
    check!("the same turn does not take the selection back from a key", !same || !is(&under()));
    pause();
    roll(60.0);
    check!("a new one does", is(&under()));
    pause();
    press(mtm, 51, "\u{7f}", none);
    check!("after a while it is deleted", titles("").len() == 29);
    press(mtm, 6, "z", command);

    pause();
    app().with_panel(|p| p.select_first());
    repeat(DOWN, 20);
    check!("a list scrolled by the arrows means nothing", is("nota 21") && under() != "nota 5");
    pause();
    roll(2.0);
    check!("nor do the points it went by count for the wheel", is("nota 21"));
    press(mtm, 125, "\u{F701}", NSEventModifierFlags::Shift);
    pause();
    roll(-200.0);
    check!("the wheel leaves several clips alone", app().with_panel(|p| p.chosen().len()) == Some(2));
    press(mtm, 53, "\u{1b}", none);

    // As macOS tells it, and not as we do.
    start(50_000);
    mouse(rest);
    top();
    list().enclosingScrollView().expect("a scroll view").scrollWheel(&wheel(-150));
    check!("a real turn of the wheel does it too", { wait(mtm, &|| under() != "nota 5" && is(&under())) });
    app().close_panel();
    spin(mtm, 0.05);
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
}

/// Several clips, pasted one by one.
fn in_turn(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let none = NSEventModifierFlags::empty();
    let (command, option) = (NSEventModifierFlags::Command, NSEventModifierFlags::Option);
    let shift = NSEventModifierFlags::Shift;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let is_open = || app().with_panel(|_| ()).is_some();
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    let open = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let choose = |title: &str| {
        let nth = titles("").iter().position(|t| t == title).expect("a clip");
        app().with_panel(|p| {
            let row = (0..1000).filter(|r| p.is_clip(*r)).nth(nth).expect("a row");
            p.click(row, command);
        });
    };
    // Chooses these clips, and begins to paste them one by one.
    let start = |all: &[&str], flags| {
        open();
        all.iter().for_each(|t| choose(t));
        press(mtm, 36, "\r", option | flags);
        spin(mtm, 0.05);
    };
    let left = || app().queue().left();
    let offers = |kind: &str| crate::pasteboard::types(board).iter().any(|t| t == kind);
    let temporary = || offers("org.nspasteboard.TransientType");
    // An app reads the pasteboard: by itself, or because somebody pastes.
    let read = |kind: &str| {
        let data = autoreleasepool(|_| board.dataForType(&NSString::from_str(kind)).map(|d| d.to_vec()));
        data.unwrap_or_default()
    };
    let paste = |kind: &str| {
        let before = left();
        app().set_pressing(1);
        let got = read(kind);
        // After the last one there is nothing to wait for.
        if before == 0 {
            spin(mtm, 0.2);
        } else {
            wait(mtm, &|| left() < before);
        }
        got
    };
    let paste_all =
        |n: usize| (0..n).map(|_| String::from_utf8_lossy(&paste(uti::TEXT)).into_owned()).collect::<Vec<_>>();

    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    ["uno", "due", "tre", "quattro"].into_iter().for_each(text);
    open();
    let usual = footer();
    let before = titles("");
    start(&["uno", "due", "tre"], none);
    check!("option-return closes the panel, with three to paste", !is_open() && left() == 3);
    check!("the pasteboard says that it is only for a moment", temporary());
    open();
    check!("the panel says how many are left", footer() == (tr().still_to_paste)(3));
    app().close_panel();
    check!("each paste gives the next one", paste_all(3) == ["uno", "due", "tre"] && left() == 0);
    check!("without sounds it ends in silence", app().last_sound() != Some("done"));
    check!("the last one can be pasted again", paste_all(1) == ["tre"]);
    look_at_board(mtm, "Notes");
    check!("they are used like any other clip", titles("")[..3] == ["tre", "due", "uno"]);
    check!("and nothing is saved twice", titles("").len() == before.len());
    open();
    check!("the footer is the usual one again", footer() == usual);
    // Also where macOS puts off all other timers, as on GitHub's machines.
    use std::time::Instant;
    thread_local! { static RANG: Cell<Option<Instant>> = const { Cell::new(None) }; }
    extern "C" fn ring(_: *mut c_void) {
        RANG.set(Some(Instant::now()));
    }
    let alarm = system::Alarm::new(ring);
    let mut late = [0; 5].map(|_| {
        let start = Instant::now();
        alarm.set(0.05);
        spin(mtm, 0.12);
        RANG.take().map_or(1.0, |r| (r - start).as_secs_f64() - 0.05)
    });
    late.sort_by(f64::total_cmp);
    check!("the next clip is never late", (0.0..0.015).contains(&late[2]));

    let id = |t: &str| app().store().rows(&Query::parse(t), None).expect("rows")[0].id;

    // Who only looks at the pasteboard.
    start(&["uno", "due"], none);
    let looks = |n: usize| {
        (0..n).all(|_| {
            let before = board.changeCount();
            read(uti::TEXT) == b"uno" && wait(mtm, &|| board.changeCount() > before) && left() == 2
        })
    };
    check!("a look is not a paste", looks(3) && paste_all(1) == ["uno"] && left() == 1);
    check!("the number next to the icon keeps its room", app().queue().begun() == 2 && left() == 1);
    app().set_pressing(0);
    [0; 4].iter().for_each(|_| {
        read(uti::TEXT);
        spin(mtm, 0.2);
    });
    let count = board.changeCount();
    read(uti::TEXT);
    spin(mtm, 0.2);
    check!("whoever reads all that is copied is left alone", board.changeCount() == count && left() == 1);
    check!("and the clip is still there", read(uti::TEXT) == b"due");

    // The end is heard, because nobody is looking at the number next to the icon.
    let sounds = |sound| app().apply(Settings { sound, sound_name: "glass".into(), ..app().settings() });
    sounds(true);
    start(&["uno", "due"], none);
    check!("the first one sounds like a copy", app().last_sound() == Some("glass"));
    check!("one in the middle is silent", paste_all(1) == ["uno"] && app().last_sound() == Some("glass"));
    check!("the last one has a sound of its own", paste_all(1) == ["due"] && app().last_sound() == Some("done"));
    app().play_sound();
    check!("heard once", paste_all(1) == ["due"] && app().last_sound() == Some("glass"));
    start(&["uno", "due"], none);
    app().queue().stop();
    check!("stopped by hand it ends in silence", left() == 0 && app().last_sound() == Some("glass"));
    start(&["uno", "due"], none);
    app().delete(&[id("due")]);
    app().queue().forget(&[id("uno")]);
    check!("and so when they are deleted", left() == 0 && app().last_sound() == Some("glass"));
    ["uno", "due"].into_iter().for_each(text);
    start(&["uno", "due"], none);
    REFUSES.set(1);
    let first = paste_all(1) == ["uno"];
    let refused = REFUSES.replace(0) == 0;
    check!("and when macOS refuses the last one", {
        first && refused && left() == 0 && app().last_sound() == Some("glass")
    });
    sounds(false);

    // What ends it.
    start(&["uno", "due", "tre"], none);
    let menu = app().icon_menu();
    check!("the menu of the icon can stop it", items(&menu)[0].0 == tr().stop_one_by_one);
    open();
    let gear = items(&app().gear_menu());
    check!("and the one of the gear, next to where it is said", {
        gear[0].0 == tr().stop_one_by_one && gear[1].0.is_empty() && gear[2].0 == tr().new_text
    });
    app().close_panel();
    paste(uti::TEXT);
    menu.performActionForItemAtIndex(0);
    check!("the next one stays there for good", left() == 0 && !temporary() && read(uti::TEXT) == b"due");
    check!("and the menu is the usual one", items(&app().icon_menu())[0].0 == tr().new_text);
    check!("also in the panel", items(&app().gear_menu())[0].0 == tr().new_text);
    start(&["uno", "due", "tre"], none);
    paste(uti::TEXT);
    text("copiato intanto");
    check!("another copy ends it", left() == 0 && titles("")[0] == "copiato intanto");
    start(&["uno", "due", "tre"], none);
    app().use_clip(id("quattro"), false, true);
    check!("and so does another clip", left() == 0 && !temporary() && read(uti::TEXT) == b"quattro");

    // macOS does not take one. It is not as if it was gone: what comes after it would be
    // pasted in its place.
    let stops = |what: &dyn Fn()| {
        start(&["uno", "due", "tre"], none);
        let beeps = app().beeps();
        REFUSES.set(1);
        what();
        spin(mtm, 0.2);
        let refused = REFUSES.replace(0) == 0;
        refused && left() == 0 && app().beeps() == beeps + 1 && read(uti::TEXT).is_empty()
    };
    check!("the next one, refused by macOS, ends it with a beep", stops(&|| assert!(paste(uti::TEXT) == b"uno")));
    let looks = || {
        app().set_pressing(0);
        read(uti::TEXT);
    };
    check!("and so does the same one after a look", stops(&looks));
    check!("or after deleting the one whose turn it was", stops(&|| app().delete(&[id("uno")])));
    text("uno");
    // The history cannot be read for a while, which is not the same as a clip that is gone.
    let unreadable = |what: &dyn Fn()| {
        start(&["uno", "due", "tre"], none);
        let beeps = app().beeps();
        what();
        meddle(dir, "ALTER TABLE reps RENAME TO away");
        spin(mtm, 0.3);
        meddle(dir, "ALTER TABLE away RENAME TO reps");
        left() == 0 && app().beeps() == beeps + 1 && read(uti::TEXT).is_empty()
    };
    let pastes = || {
        app().set_pressing(1);
        read(uti::TEXT);
    };
    check!("one that cannot be read ends it with a beep too", unreadable(&pastes));
    check!("also after a look", unreadable(&looks));
    start(&["uno", "due", "tre"], none);
    let beeps = app().beeps();
    meddle(dir, "ALTER TABLE reps RENAME TO away");
    app().set_pressing(1);
    let nothing = read(uti::TEXT).is_empty();
    meddle(dir, "ALTER TABLE away RENAME TO reps");
    spin(mtm, 0.3);
    check!("or when an app asks for it", nothing && left() == 0 && app().beeps() == beeps + 1);
    // Gone while an app was only having a look, as the oldest ones may be.
    start(&["uno", "due", "tre"], none);
    looks();
    meddle(dir, &format!("PRAGMA foreign_keys = ON; DELETE FROM clips WHERE id = {}", id("uno")));
    spin(mtm, 0.3);
    check!("one that is gone after a look is skipped", left() == 2 && paste_all(2) == ["due", "tre"]);
    text("uno");

    // Deleted while they wait.
    let again = || ["uno", "due", "tre"].into_iter().for_each(text);
    start(&["uno", "due", "tre"], none);
    app().delete(&[id("due")]);
    check!("one that is deleted is skipped", left() == 2 && paste_all(2) == ["uno", "tre"]);
    again();
    start(&["uno", "due", "tre"], none);
    app().delete(&[id("uno"), id("due")]);
    check!("also when it is its turn", left() == 1 && paste_all(1) == ["tre"] && left() == 0);
    again();
    start(&["uno", "due"], none);
    app().delete(&[id("uno"), id("due")]);
    check!("with all of them gone it ends", left() == 0 && !temporary() && read(uti::TEXT) == b"uno");
    again();

    // The other ways to begin.
    start(&["due"], none);
    check!("one alone is an ordinary clip", left() == 0 && !temporary() && read(uti::TEXT) == b"due");
    open();
    ["uno", "due"].into_iter().for_each(choose);
    app().with_panel(|p| p.update_preview());
    let side = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("the preview");
    let button = find::<NSButton>(&side).into_iter().find(|b| b.title().to_string() == tr().one_by_one);
    // SAFETY: a click with no sender is allowed.
    unsafe { button.expect("a button").performClick(None) };
    spin(mtm, 0.05);
    check!("the button in the preview begins too", !is_open() && paste_all(2) == ["uno", "due"] && left() == 0);
    app().apply(Settings { paste_directly: true, ..app().settings() });
    let pastes = app().times_pasted();
    start(&["uno", "due"], none);
    check!("the first is pasted right away, if chosen so", app().times_pasted() == pastes + 1 && left() == 2);
    start(&["uno", "due"], command);
    check!("but not with command", app().times_pasted() == pastes + 1 && paste_all(2) == ["uno", "due"]);
    app().apply(Settings { paste_directly: false, ..app().settings() });

    // Whatever they are.
    copy(mtm, board, "Mail", &[&[(uti::TEXT, b"grassetto"), (uti::HTML, b"<b>grassetto</b>")]]);
    let urls = ["file:///tmp/a.pdf", "file:///tmp/b.pdf"];
    let files = urls.map(|f| [(uti::FILE_URL, f.as_bytes())]);
    copy(mtm, board, "Finder", &files.each_ref().map(|f| &f[..]));
    let png = painting(300, 200, 3, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Preview", &[&[(uti::PNG, &png)]]);
    let picture = titles("")[0].clone();
    let several = titles("")[1].clone();
    start(&[&picture, "grassetto", &several, "uno"], none);
    check!("texts, pictures and files wait together", left() == 4 && offers(uti::PNG) && !offers(uti::TEXT));
    check!("a picture is pasted whole", paste(uti::PNG) == png);
    check!("a formatted text keeps its formats", paste(uti::HTML) == b"<b>grassetto</b>");
    app().set_pressing(1);
    let items = board.pasteboardItems().map(|i| i.to_vec()).unwrap_or_default();
    let url = |i: &Retained<NSPasteboardItem>| i.stringForType(&NSString::from_str(uti::FILE_URL));
    let given: Vec<String> = items.iter().filter_map(url).map(|u| u.to_string()).collect();
    check!("files copied together stay together", given == urls);
    spin(mtm, 0.2);
    check!("and count as one", left() == 1 && paste_all(1) == ["uno"]);
    start(&["grassetto", "uno"], none);
    let slow = paste(uti::HTML) == b"<b>grassetto</b>" && left() == 1 && read(uti::TEXT) == b"grassetto";
    check!("an app that is slow to paste one gets nothing of the next", slow);
    spin(mtm, 0.2);
    check!("which is still to be pasted", left() == 1 && paste_all(1) == ["uno"] && left() == 0);
    // Pressed three times at once: the app was busy, and does the other two later.
    start(&["uno", "due", "tre", "quattro"], none);
    app().set_pressing(3);
    let read_all = |n: usize| {
        let one = || {
            let (before, got) = (left(), read(uti::TEXT));
            wait(mtm, &|| left() < before);
            String::from_utf8_lossy(&got).into_owned()
        };
        (0..n).map(|_| one()).collect::<Vec<_>>()
    };
    check!("an app that is behind gets one for each time", read_all(3) == ["uno", "due", "tre"] && left() == 1);
    let more = read(uti::TEXT);
    spin(mtm, 0.2);
    check!("and no more than that", more == b"tre" && left() == 1 && paste_all(1) == ["quattro"]);
    start(&["grassetto", "uno"], shift);
    check!("with shift they are plain", !offers(uti::HTML) && paste_all(2) == ["grassetto", "uno"]);
    app().close_panel();
    spin(mtm, 0.05);
    app().apply(Settings::default());
}

/// Where the keys are written: at the bottom of the panel, in its first row, in the menus
/// and on the buttons of the preview.
fn commands(mtm: MainThreadMarker, board: &NSPasteboard) {
    let (none, shift) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Shift);
    let command = NSEventModifierFlags::Command;
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    // What is written at the right of the rows, from the top.
    let rows = || {
        spin(mtm, 0.05);
        let mut all = clips(&page());
        all.sort_by(|a, b| {
            let top = |c: &ClipCell| c.convertRect_toView(c.bounds(), None).origin.y;
            top(b).total_cmp(&top(a))
        });
        all.iter().map(|c| find::<NSTextField>(c)[2].stringValue().to_string()).collect::<Vec<_>>()
    };
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let escape = || press(mtm, 53, "\u{1b}", none);
    let t = tr();
    let first = format!("↩ {}    ↑↓ {}", t.key_copy, t.key_choose);
    let one = format!("↩ {}    ⇧↩ {}    ⌘P {}", t.key_copy, t.key_plain, t.key_pin);
    let together = format!("↩ {}    ⌥↩ {}    ⌘⌫ {}", t.key_copy, t.key_one_by_one, t.key_delete);
    let apart = format!("⌥↩ {}    ⌘P {}    ⌘⌫ {}", t.key_one_by_one, t.key_pin, t.key_delete);
    let name = format!("↩ {}    ⎋ {}", t.key_save, t.key_cancel);

    delete_all();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    app().open_panel(false);
    check!("an empty panel teaches no key", footer().is_empty());
    let png = painting(300, 200, 3, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), (uti::CHROMIUM_SOURCE, b"https://example.com/foto")]]);
    check!("a first copy brings them", footer() == first && rows() == ["↩"]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"due"), (uti::HTML, b"<b>due</b>")]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"uno")]]);
    check!("with nothing selected, the first row is the one of return", {
        footer() == first && rows() == ["↩", "⌘2", "⌘3"]
    });
    down(none);
    check!("once one is, the bottom says what can be done with it", footer() == one);
    check!("and the first row has its number back", rows() == ["⌘1", "⌘2", "⌘3"]);
    press(mtm, 15, "r", command);
    check!("while a clip gets a name, the bottom says how to end", footer() == name);
    app().troubles().set(Trouble::Copy, true);
    app().with_panel(|p| p.update_footer());
    check!("before anything that is broken", footer() == name);
    escape();
    check!("which comes before the keys", footer() == t.copy_not_saved);
    app().troubles().set(Trouble::Copy, false);
    app().with_panel(|p| p.update_footer());
    check!("then they are the ones of a clip again", footer() == one);
    down(shift);
    check!("several texts have their own", footer() == together);
    check!("and their numbers", rows() == ["1", "2", "⌘3"]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"zero")]]);
    check!("also after a new copy", footer() == together && rows() == ["⌘1", "1", "2", "⌘4"]);
    down(shift);
    check!("with a picture they only go one by one", footer() == apart);
    let several = app().with_panel(|p| p.clip_menu(2)).expect("the panel is open");
    let item = |title: &str, keys: &str| (title.to_string(), keys.to_string());
    check!("as in their menu", {
        let delete = (t.delete_clips)(3);
        keys_in(&several) == [item(t.one_by_one, "⌥\r"), item(t.pin, "⌘p"), item(&delete, "⌘\u{8}")]
    });
    escape();
    check!("with none of them again, it is as on opening", footer() == first && rows()[0] == "↩");
    app().with_panel(|p| p.type_text("niente di simile"));
    check!("a search that finds nothing teaches no key", footer().is_empty());
    escape();
    check!("and leaves them as they were", footer() == first && rows()[0] == "↩");

    // Pinned ones. The first clip stays in the first row when it is.
    let one_pinned = one.replace(t.key_pin, t.key_unpin);
    let apart_pinned = apart.replace(t.key_pin, t.key_unpin);
    down(none);
    press(mtm, 35, "p", command);
    check!("with a pinned clip the same key takes the pin away, and says so", footer() == one_pinned);
    press(mtm, 35, "p", command);
    check!("then it pins again", footer() == one);
    let id = |kind| app().store().rows(&Query::default(), Some(kind)).expect("rows")[0].id;
    let two = [id(Kind::Text), id(Kind::Image)];
    app().toggle_pin(&two);
    app().with_panel(|p| p.select_first());
    down(shift);
    check!("so with several, when all are pinned", footer() == apart_pinned);
    down(shift);
    check!("and not with one that is not", footer() == apart);
    let sums = |f: &dyn Fn()| {
        let before = SUMS.load(Relaxed);
        f();
        SUMS.load(Relaxed) - before
    };
    let step = |down| move || _ = app().with_panel(|p| p.extend(down));
    check!("each change looks at the clips once", sums(&step(true)) == 1 && sums(&step(false)) == 1);
    check!("also when it changes what the keys do", {
        sums(&step(false)) == 1 && footer() == apart_pinned && sums(&step(true)) == 1 && footer() == apart
    });
    app().with_panel(|p| p.extend(false));
    press(mtm, 35, "p", command);
    check!("without their pins, the key is to pin again", footer() == apart);
    escape();

    // The row of the text with a format, and the one of the picture.
    let menu = |row: isize| keys_in(&app().with_panel(|p| p.clip_menu(row)).expect("the panel is open"));
    let tips = || {
        app().with_panel(|p| p.update_preview());
        let side = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("the preview");
        let tip = |b: &NSButton| b.toolTip().map(|t| t.to_string()).unwrap_or_default();
        find::<NSButton>(&side).iter().map(|b| (b.title().to_string(), tip(b))).collect::<Vec<_>>()
    };
    let never = item(&(t.never_save_from)("Safari"), "");
    let rest = |keys: &[(String, String)]| [keys, &[never.clone(), item(t.delete, "⌘\u{8}")]].concat();
    let (edit, pin, rename) = (item(t.edit, "⌘e"), item(t.pin, "⌘p"), item(t.rename, "⌘r"));
    let share = item(t.share, "");
    check!("the menu of a clip says its keys, and copying is always the same one", {
        let copies = [item(t.copy, "⌘c"), item(t.copy_plain, "⇧\r")];
        menu(3) == rest(&[&copies[..], &[edit.clone(), pin.clone(), rename.clone(), share.clone()]].concat())
    });
    check!("so do the buttons of the preview", {
        tips() == [item(t.pin, "⌘P"), item(t.edit, "⌘E"), item(t.copy_plain, "⇧↩")]
    });
    let real = [item(t.copy, "⌘c"), pin.clone(), rename.clone(), item(t.save_image, "⌘s"), item(t.open_page, "⌘o")];
    check!("a picture has others", menu(4) == rest(&[&real[..], std::slice::from_ref(&share)].concat()));
    check!("in the preview too", { tips() == [item(t.pin, "⌘P"), item(t.save, "⌘S"), item(t.open_page, "⌘O")] });
    app().apply(Settings { paste_directly: true, ..app().settings() });
    // Not the real key: with the menu open it would paste, whatever item one had gone to.
    let pastes = [item(t.paste, "↩"), item(t.paste_plain, "⇧\r"), item(t.copy, "⌘c")];
    check!("return is only next to Paste", menu(3) == rest(&[&pastes[..], &[edit, pin, rename, share]].concat()));
    let icons = |menu: &NSMenu| {
        let real: Vec<_> = menu.itemArray().iter().filter(|i| i.action().is_some()).collect();
        (real.iter().filter(|i| i.image().is_some()).count(), real.len())
    };
    let all = [icons(&app().with_panel(|p| p.clip_menu(3)).expect("the panel is open")), icons(&several)];
    let wanted = |n: usize| if available!(macos = 26.0) { n } else { 0 };
    check!("each item has a symbol where menus have them", all.iter().all(|(some, n)| *some == wanted(*n)));
    app().close_panel();
    app().apply(Settings::default());
}

/// The shortcut held down, as with Command-Tab: pressed again it moves down the list,
/// and letting go chooses.
fn holding(mtm: MainThreadMarker, board: &NSPasteboard) {
    const C: u16 = 8;
    let none = NSEventModifierFlags::empty();
    let (command, shift) = (NSEventModifierFlags::Command, NSEventModifierFlags::Shift);
    let both = command | shift;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let selected = || {
        let id = app().with_panel(|p| p.selected()).flatten()?;
        Some(app().store().clip(id).expect("clip").expect("exists").title)
    };
    let is = |title: &str| selected().as_deref() == Some(title);
    let is_open = || app().with_panel(|_| ()).is_some();
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    // What Carbon says of the shortcut, and then the panel of its modifiers.
    let shortcut = |times: usize| (0..times).for_each(|_| app().press_shortcut());
    let down = |flags| keyboard(mtm, NSEventType::FlagsChanged, 55, "", flags, false);
    let left_open = || {
        down(none);
        is_open()
    };
    let start_again = || {
        app().close_panel();
        spin(mtm, 0.02);
    };
    let fresh = |paste_directly: bool| {
        start_again();
        app().store().clear().expect("cleared");
        app().apply(Settings { paste_directly, ..Settings::default() });
        (1..=5).for_each(|i| text(&format!("nota {i}")));
    };

    // Once, as always.
    fresh(false);
    shortcut(1);
    check!("the shortcut opens the panel with nothing selected", is_open() && selected().is_none());
    let count = board.changeCount();
    check!("letting go leaves it there", left_open() && selected().is_none() && board.changeCount() == count);
    shortcut(1);
    check!("pressing it later closes it", !is_open());

    // Again, without letting go.
    shortcut(2);
    check!("held and pressed again, it selects the copy before the last", is("nota 4"));
    shortcut(1);
    check!("and then the one before", is("nota 3"));
    down(shift);
    check!("one modifier still down is not letting go", is_open() && is("nota 3"));
    let pastes = app().times_pasted();
    down(none);
    check!("letting go chooses", !is_open() && pasted().as_deref() == Some("nota 3") && app().times_pasted() == pastes);
    shortcut(2);
    check!("the clip in use is skipped", is("nota 5"));
    down(none);
    check!("so twice goes back and forth", pasted().as_deref() == Some("nota 5"));

    // The modifiers of the shortcut do not choose several clips.
    shortcut(1);
    check!("a click with them down uses one clip", app().with_panel(|p| p.pick(2, both)) == Some(false));
    press(mtm, 125, "\u{F701}", both);
    press(mtm, 125, "\u{F701}", both);
    check!("and an arrow moves to one", app().with_panel(|p| p.chosen().len()) == Some(1));
    down(none);
    start_again();

    // As Return, and not as Shift-Return.
    let html = b"<b>ricca</b>";
    fresh(true);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"ricca"), (uti::HTML, html)]]);
    text("dopo");
    let rich = || board.dataForType(&NSString::from_str(uti::HTML)).is_some_and(|d| d.to_vec() == html);
    let pastes = app().times_pasted();
    shortcut(2);
    down(shift);
    down(none);
    check!("it also pastes, if asked to, with the formatting", rich() && app().times_pasted() == pastes + 1);
    // Until then no other clip can be chosen.
    wait(mtm, &|| !app().is_pasting());
    text("ancora dopo");
    shortcut(2);
    press(mtm, 36, "\r", both);
    check!("return while held is a plain return", !is_open() && rich() && app().times_pasted() == pastes + 2);

    // Where it starts.
    fresh(false);
    let id = |title: &str| app().store().rows(&Query::parse(title), None).expect("rows")[0].id;
    app().toggle_pin(&[id("nota 1")]);
    app().toggle_pin(&[id("nota 2")]);
    shortcut(2);
    check!("pinned clips are not where it starts", is("nota 4"));
    shortcut(2);
    check!("they come after the last one", is("nota 1"));
    start_again();
    app().toggle_pin(&[id("nota 5")]);
    shortcut(2);
    check!("the last copy may be pinned", is("nota 4"));
    start_again();
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"hunter2"), ("org.nspasteboard.ConcealedType", b"")]]);
    app().toggle_pin(&[id("nota 5")]);
    shortcut(2);
    check!("after a copy that was not saved, it starts from the last clip", is("nota 5"));
    ["nota 1", "nota 2"].iter().for_each(|t| app().toggle_pin(&[id(t)]));

    // A change of mind.
    fresh(false);
    let count = board.changeCount();
    shortcut(3);
    press(mtm, 53, "\u{1b}", both);
    check!("escape closes it", !is_open());
    shortcut(1);
    app().with_panel(|p| p.type_text("nota"));
    shortcut(1);
    press(mtm, 53, "\u{1b}", both);
    check!("also during a search", !is_open());
    shortcut(2);
    press(mtm, 35, "p", both);
    check!(
        "another key too, and it still does its own",
        left_open() && app().store().clip(id("nota 4")).unwrap().unwrap().pinned
    );
    app().toggle_pin(&[id("nota 4")]);
    start_again();
    shortcut(2);
    press(mtm, 7, "x", none);
    check!("and so does typing", left_open());
    start_again();
    shortcut(2);
    hold(mtm, NSPoint::new(3.0, 3.0), NSSize::ZERO);
    check!("and a click", left_open());
    start_again();
    check!("none of these chooses anything", board.changeCount() == count);

    // Other ways to move.
    shortcut(1);
    press(mtm, 125, "\u{F701}", both);
    check!("while held an arrow moves by one", is("nota 5"));
    check!("but does not choose by itself", left_open() && board.changeCount() == count);
    press(mtm, 125, "\u{F701}", command);
    check!("later, with Command, it goes to the end", is("nota 1"));
    start_again();
    shortcut(2);
    let row = |title: &str| {
        let wanted = id(title);
        let found = (0..20).find(|r| {
            app().with_panel(|p| p.point_at_row(*r));
            app().with_panel(|p| p.selected()).flatten() == Some(wanted)
        });
        found.is_some()
    };
    check!("bumping the mouse does not change the clip", !row("nota 2") && is("nota 4"));
    press(mtm, 125, "\u{F701}", both);
    down(none);
    check!("the arrows do", !is_open() && pasted().as_deref() == Some("nota 3"));
    shortcut(1);
    check!("before that, the mouse selects as always", row("nota 2"));
    shortcut(1);
    check!("and the shortcut goes on from there", is("nota 1"));
    start_again();

    // The key itself stays down, and repeats.
    let repeat = |flags| (0..5).for_each(|_| keyboard(mtm, NSEventType::KeyDown, C, "c", flags, true));
    shortcut(1);
    repeat(both);
    repeat(command);
    check!("a key held down counts once", is_open() && selected().is_none());
    shortcut(1);
    let before = selected();
    repeat(both);
    repeat(command);
    check!("also after moving", is_open() && selected() == before && before.is_some());
    text("arrivata adesso");
    check!("a new copy does not move it", selected() == before);
    down(none);
    check!("and letting go still chooses", !is_open() && pasted() == before);

    // Let go before the panel had the keyboard.
    let count = board.changeCount();
    let look = |flags| app().with_panel(|p| p.look(flags));
    shortcut(1);
    look(both);
    look(none);
    look(command);
    look(none);
    shortcut(1);
    check!("a single look at the keyboard is not enough", is_open() && selected().is_some());
    start_again();
    shortcut(1);
    look(none);
    look(none);
    check!("two are, and the panel stays", is_open() && selected().is_none());
    shortcut(1);
    check!("so the next press closes it", !is_open());
    shortcut(2);
    press(mtm, 125, "\u{F701}", none);
    check!("a key without the modifiers says it too", left_open() && board.changeCount() == count);
    shortcut(1);
    check!("and then the next press closes it", !is_open());

    // Any shortcut.
    let control = NSEventModifierFlags::Control;
    let set = |key_code, modifiers| {
        app().apply(Settings { hotkey: Hotkey { key_code, modifiers }, ..app().settings() });
    };
    set(9, modifier::CONTROL);
    shortcut(2);
    let before = selected();
    down(control);
    press(mtm, 45, "n", control);
    check!("control-N moves too", is_open() && selected().is_some() && selected() != before);
    let before = selected();
    down(none);
    check!("one modifier is enough", !is_open() && pasted() == before);
    set(96, 0);
    shortcut(2);
    check!("with none, it opens and closes", !is_open());
    set(8, modifier::COMMAND | modifier::SHIFT);
    app().open_panel(true);
    shortcut(1);
    check!("a panel opened from the icon closes", !is_open());
    app().store().clear().expect("cleared");
    shortcut(3);
    check!("an empty list has nothing to choose", left_open());
    app().close_panel();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

// MARK: Look

/// The views of a kind that are on show, wherever they are.
fn find<T: DowncastTarget>(view: &NSView) -> Vec<Retained<T>> {
    match view.downcast_ref::<T>() {
        Some(c) => vec![c.retain()],
        None => view.subviews().iter().flat_map(|v| find(&v)).collect(),
    }
}

fn clips(view: &NSView) -> Vec<Retained<ClipCell>> {
    find(view)
}

/// The color a view is filled with, from 0 to 255. Its layer knows: how a view
/// comes out in a picture changes from one macOS to another.
fn painted(view: &NSView) -> Option<[i32; 3]> {
    view.displayIfNeeded();
    // SAFETY: a property of CALayer, with its type.
    let color: Option<&_> = unsafe { msg_send![&*view.layer()?, backgroundColor] };
    parts(&*NSColor::colorWithCGColor(color?)?)
}

fn parts(color: &NSColor) -> Option<[i32; 3]> {
    let c = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some([c.redComponent(), c.greenComponent(), c.blueComponent()].map(|n| (n * 255.0).round() as i32))
}

/// What `read` gives with the colors of the app as it looks now, light or dark.
fn as_drawn<T: Default>(mtm: MainThreadMarker, read: impl Fn() -> T) -> T {
    let out = RefCell::new(T::default());
    let block = StackBlock::new(|| *out.borrow_mut() = read());
    NSApplication::sharedApplication(mtm).effectiveAppearance().performAsCurrentDrawingAppearance(&block);
    out.into_inner()
}

/// The color of the selection, as the app looks now.
fn selection(mtm: MainThreadMarker, tint: Tint) -> Option<[i32; 3]> {
    as_drawn(mtm, || parts(&views::color(tint)))
}

/// The same color, but for what is lost from one color space to another.
fn alike(a: Option<[i32; 3]>, b: Option<[i32; 3]>) -> bool {
    a.zip(b).is_some_and(|(a, b)| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 6))
}

fn is_dark(window: &NSWindow) -> bool {
    window.effectiveAppearance().name().to_string().contains("Dark")
}

/// The texts of a clip, or of a section title, that do not have all the height they
/// need, or leave it.
fn squeezed(row: &NSTableCellView) -> Vec<String> {
    let labels: Vec<_> = row.subviews().iter().filter_map(|v| v.downcast::<NSTextField>().ok()).collect();
    let shown = labels.iter().filter(|l| !l.isHidden() && !l.stringValue().is_empty());
    let bad = shown.filter(|l| {
        let needed = l.sizeThatFits(NSSize::new(l.frame().size.width, 1000.0)).height;
        needed > l.frame().size.height || !inside(l.frame(), row.bounds())
    });
    bad.map(|l| l.stringValue().to_string()).collect()
}

/// The panel looks as chosen in the settings.
fn looks(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    app().apply(usual.clone());
    let long = "Un testo che non sta su una riga sola, e nemmeno su due. ".repeat(6);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(2400, 1500, 7, NSBitmapImageFileType::PNG))]]);
    for s in ["https://example.com/articles/clipboard", &long, "breve"] {
        copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    }
    let open = || {
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        let preview = preview(mtm).is_some();
        let (panel, side) = app().with_panel(|p| p.windows()).expect("the panel is open");
        let page = panel.contentView().expect("contents");
        wait(mtm, &|| clips(&page).len() >= 4);
        (panel, side.filter(|_| preview), page)
    };
    let height = |page: &NSView| clips(page).first().map_or(0.0, |c| c.frame().size.height);
    let selected = |page: &NSView| {
        let chosen = clips(page).into_iter().find(|c| c.backgroundStyle() == NSBackgroundStyle::Emphasized);
        chosen.and_then(|c| painted(&c))
    };
    // Colors get to the screen a moment later.
    let shows = |page: &NSView, color| wait(mtm, &|| alike(selected(page), color));
    let (_, _, page) = open();
    check!("the usual rows are compact", height(&page) == 38.0);
    app().close_panel();

    app().open_settings();
    let prefs = app().prefs().expect("the settings are open");
    let window = prefs.window();
    let tabs =
        window.contentViewController().and_then(|c| c.downcast::<NSTabViewController>().ok()).expect("the pages");
    let page = tabs.tabViewItems().objectAtIndex(1).viewController(mtm).expect("the page with the look");
    // Changing page, the window gets there with an animation.
    let fits = || window.contentRectForFrameRect(window.frame()).size.height == page.preferredContentSize().height;
    prefs.select_tab(1);
    wait(mtm, &fits);
    let before = window.frame().size.height;
    let mac = selection(mtm, Tint::Mac);
    check!("a sample shows the color of the Mac", shows(&prefs.sample(), mac));
    prefs.choose_look(2, 7, 2, 4);
    let look = Look { theme: Theme::Dark, tint: Tint::Green, lines: 3, text_size: 150 };
    check!("the look is chosen in the settings", app().look() == look);
    check!("which become dark at once", is_dark(&window));
    let green = selection(mtm, Tint::Green);
    check!("with a sample in the new color", shows(&prefs.sample(), green) && !alike(mac, green));
    check!("and room for it", wait(mtm, &fits) && window.frame().size.height > before);
    window.close();
    let (panel, side, page) = open();
    check!("the panel and its preview are dark too", is_dark(&panel) && side.is_some_and(|w| is_dark(&w)));
    check!("the selected clip has that color", shows(&page, green));
    let filters = filters(&page);
    let gray = painted(&filters[0]).is_some_and(|c| c[0] == c[1] && c[1] == c[2]);
    check!("the filter that hides nothing has no color", gray);
    app().with_panel(|p| p.set_filter(1));
    check!("the others have the one of the selection", alike(painted(&filters[1]), green));
    app().with_panel(|p| p.set_filter(2));
    check!("until another one is chosen", !alike(painted(&filters[1]), green));
    app().close_panel();

    let mut wrong = Vec::new();
    let mut heights = Vec::new();
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            app().apply(Settings { look: Look { lines, text_size, ..Look::default() }, ..usual.clone() });
            let (_, _, page) = open();
            heights.push(height(&page));
            let clips = clips(&page);
            let rows = find::<NSTableCellView>(&page);
            wrong.extend(rows.iter().flat_map(|r| squeezed(r)).map(|s| format!("{lines} at {text_size}%: {s}")));
            check!(format!("{lines} lines at {text_size}%: every kind of clip is there"), clips.len() >= 4);
            app().close_panel();
        }
    }
    check!(format!("no text is cut, in rows from {} to {} points", heights[0], heights[14]), wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));
    check!("larger text takes more room", heights.chunks(5).all(|h| h.is_sorted_by(|a, b| a < b)));
    // The last look is the largest: with two more clips the list has to scroll.
    ["uno", "due"].iter().for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    let (_, _, page) = open();
    let list = page.subviews().iter().find_map(|v| v.downcast::<NSScrollView>().ok()).expect("the list");
    let room = list.contentView().bounds().size;
    let scrolls = list.documentView().is_some_and(|rows| rows.frame().size.height > room.height);
    let clear = clips(&page).iter().all(|c| c.frame().size.width == room.width);
    check!("the bar of a long list does not cover its clips", scrolls && clear);
    app().close_panel();

    app().open_settings();
    if let Some(p) = app().prefs() {
        p.choose_look(0, 0, 1, 1);
        p.window().close();
    }
    let undone = app().look() == Look::default() && NSApplication::sharedApplication(mtm).appearance().is_none();
    check!("all of it can be undone", undone);
}

/// The accent colors one can choose in macOS, in light and in dark.
const ACCENTS: [(&str, [u32; 2]); 8] = [
    ("blue", [0x00_7A_FF; 2]),
    ("purple", [0x95_3D_96, 0xA5_50_A7]),
    ("pink", [0xF7_4F_9E; 2]),
    ("red", [0xE0_38_3E, 0xFF_52_57]),
    ("orange", [0xF7_82_1B; 2]),
    ("yellow", [0xFF_C7_26; 2]),
    ("green", [0x62_BA_46; 2]),
    ("graphite", [0x98_98_98, 0x8C_8C_8C]),
];

thread_local! {
    static ACCENT: Cell<[u32; 2]> = const { Cell::new([0; 2]) };
}

/// Answers for the accent color of the Mac, which is not ours to change. Gives back the
/// answer it replaces.
fn answer_accent(answer: Imp) -> Imp {
    let asked = NSColor::class().class_method(sel!(controlAccentColor)).expect("a method");
    // SAFETY: every answer passed here takes nothing and returns an autoreleased color.
    unsafe { asked.set_implementation(answer) }
}

fn accent(colors: [u32; 2]) -> Imp {
    extern "C-unwind" fn answer(_: &AnyObject, _: Sel) -> *mut NSColor {
        let now = NSAppearance::currentDrawingAppearance().name().to_string();
        let rgb = ACCENT.get()[usize::from(now.contains("Dark"))];
        let [r, g, b] = [rgb >> 16, rgb >> 8, rgb].map(|c| f64::from(c & 0xFF) / 255.0);
        Retained::autorelease_ptr(NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0))
    }
    ACCENT.set(colors);
    // SAFETY: `Imp` stands for a function of any type.
    answer_accent(unsafe { std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> *mut NSColor, Imp>(answer) })
}

/// The filters of the panel, from the left.
fn filters(page: &NSView) -> Vec<Retained<NSButton>> {
    let radio = |b: &NSButton| {
        // SAFETY: the constant is AppKit's own.
        b.accessibilityRole().is_some_and(|r| *r == *unsafe { NSAccessibilityRadioButtonRole })
    };
    find::<NSButton>(page).into_iter().filter(|b| radio(b)).collect()
}

/// The color a view is filled with, which may let through part of what is behind it.
fn behind(view: &NSView, over: [i32; 3]) -> Option<[i32; 3]> {
    view.displayIfNeeded();
    // SAFETY: a property of CALayer, with its type.
    let color: Option<&_> = unsafe { msg_send![&*view.layer()?, backgroundColor] };
    blend(&*NSColor::colorWithCGColor(color?)?, over)
}

/// What a button is filled with, and what is drawn on it.
fn colors_of(mtm: MainThreadMarker, b: &NSButton, glass: [i32; 3]) -> (Option<[i32; 3]>, Option<[i32; 3]>) {
    let back = behind(b, glass);
    (back, b.contentTintColor().and_then(|c| as_drawn(mtm, || blend(&c, back.unwrap_or(glass)))))
}

/// The panel is open while the Mac goes from light to dark, or its settings change.
fn recoloring(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    ["uno", "due"].iter().for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let ns = NSApplication::sharedApplication(mtm);
    let turn_to = |look: &str| {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        spin(mtm, 0.1);
    };
    let real = (accent(ACCENTS[5].1), increase_contrast(true));
    let (light, dark) = ([0xEA; 3], [0x2C; 3]);
    turn_to("NSAppearanceNameAqua");
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let page = window.contentView().expect("contents");
    wait(mtm, &|| clips(&page).len() == 2);
    let caret = window.firstResponder().and_then(|r| r.downcast::<NSTextView>().ok()).map(|t| t.insertionPointColor());
    let caret = caret.and_then(|c| as_drawn(mtm, || parts(&c)));
    check!("the caret is gold too, with the yellow of the Mac", alike(caret, selection(mtm, Tint::Mac)));

    let filters = filters(&page);
    let stand_out = |(back, text): (Option<_>, Option<_>), glass| {
        let enough = |a: Option<_>, b: Option<_>, least| a.zip(b).is_some_and(|(a, b)| contrast(a, b) >= least);
        enough(back, Some(glass), 3.0) && enough(text, back, 4.5)
    };
    let edge_of = |glass| edge(&filters[0], glass).is_some_and(|e| contrast(e, glass) > 7.0);
    let reads =
        |i: usize, glass| stand_out(colors_of(mtm, &filters[i], glass), glass) && edge_width(&filters[i]) == 1.0;
    check!("the filter that hides nothing can be read in light", reads(0, light) && edge_of(light));
    turn_to("NSAppearanceNameDarkAqua");
    check!("and once the panel is dark", reads(0, dark) && edge_of(dark));
    turn_to("NSAppearanceNameAqua");
    check!("and light again", reads(0, light) && edge_of(light));
    app().with_panel(|p| p.set_filter(1));
    app().with_panel(|p| p.select_first());
    turn_to("NSAppearanceNameDarkAqua");
    let row =
        || clips(&page).iter().find(|c| c.backgroundStyle() == NSBackgroundStyle::Emphasized).and_then(|c| painted(c));
    let yellow = selection(mtm, Tint::Mac);
    check!("another filter changes with the selected clip", {
        reads(1, dark) && wait(mtm, &|| alike(row(), yellow)) && alike(painted(&filters[1]), yellow)
    });

    accent(ACCENTS[3].1);
    // SAFETY: the constants are AppKit's own, and nothing goes with the notification.
    unsafe {
        NSNotificationCenter::defaultCenter().postNotificationName_object(NSSystemColorsDidChangeNotification, None)
    };
    let red = selection(mtm, Tint::Mac);
    check!("a new accent color shows at once", {
        !alike(red, yellow) && wait(mtm, &|| alike(row(), red)) && alike(painted(&filters[1]), red) && reads(1, dark)
    });

    let small = || {
        let clip = clips(&page).into_iter().find(|c| c.backgroundStyle() != NSBackgroundStyle::Emphasized);
        let text = clip.and_then(|c| find::<NSTextField>(&c)[1].textColor());
        text.and_then(|c| as_drawn(mtm, || blend(&c, dark))).map_or(0.0, |c| contrast(c, dark))
    };
    let rest = |i: usize| app().with_panel(|p| look(&p.footer_buttons()[i]).1);
    let strong = (small(), edge_width(&filters[1]), rest(0));
    increase_contrast(false);
    // SAFETY: as above.
    unsafe {
        NSWorkspace::sharedWorkspace()
            .notificationCenter()
            .postNotificationName_object(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, None);
    }
    spin(mtm, 0.1);
    let usual = (small(), edge_width(&filters[1]), rest(0));
    check!("and so does the end of Increase Contrast", {
        strong.0 > 7.0
            && usual.0 < 7.0
            && (strong.1, usual.1) == (1.0, 0.0)
            && (strong.2, usual.2) == (Some(100), Some(85))
    });
    app().close_panel();
    answer_accent(real.0);
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), real.1);
    ns.setAppearance(None);
    app().apply(Settings::default());
}

/// How wide the edge of a view is.
fn edge_width(view: &NSView) -> f64 {
    view.displayIfNeeded();
    // SAFETY: a property of CALayer, with its type.
    view.layer().map_or(0.0, |l| unsafe { msg_send![&*l, borderWidth] })
}

/// The filters, and what is written small or on a color, can be read with every accent
/// color, in light and dark, with and without Increase Contrast.
fn contrasts(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    ["nota uno", "nota due", "nota tre"]
        .iter()
        .for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    let real = (accent(ACCENTS[0].1), increase_contrast(false));
    let mac = ACCENTS.iter().map(|(name, colors)| (format!("{name} of the Mac"), Tint::Mac, *colors));
    let own = Tint::ALL.into_iter().filter(|t| *t != Tint::Mac).map(|t| (format!("{t:?}"), t, ACCENTS[0].1));
    let mut wrong = Vec::new();
    let mut looks = 0;
    for ((name, tint, colors), theme, more) in mac
        .chain(own)
        .flat_map(|c| [Theme::Light, Theme::Dark].map(|t| (c.clone(), t)))
        .flat_map(|(c, t)| [false, true].map(|more| (c.clone(), t, more)))
    {
        accent(colors);
        increase_contrast(more);
        app().apply(Settings { look: Look { theme, tint, ..Look::default() }, ..usual.clone() });
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        let is_selected = |c: &Retained<ClipCell>| c.backgroundStyle() == NSBackgroundStyle::Emphasized;
        wait(mtm, &|| clips(&page).iter().filter(|c| is_selected(c)).count() == 1);
        looks += 1;
        let mut need = |what: &str, a: Option<[i32; 3]>, b: Option<[i32; 3]>, least: f64| {
            let found = a.zip(b).map_or(0.0, |(a, b)| contrast(a, b));
            if found < least {
                wrong.push(format!("{what}, {name}, {theme:?}, more contrast: {more}: {found:.2}"));
            }
        };
        // The glass over the picture of the desktop that GitHub has.
        let glass = if theme == Theme::Light { [0xEA; 3] } else { [0x2C; 3] };
        let write = |l: &NSTextField, over: [i32; 3]| as_drawn(mtm, || blend(&*l.textColor()?, over));
        let (selected, others): (Vec<_>, Vec<_>) = clips(&page).into_iter().partition(is_selected);
        let row = painted(&selected[0]);
        need("the selected row", row, Some(glass), 3.0);
        for l in find::<NSTextField>(&selected[0]) {
            need("a text on the selected row", write(&l, row.unwrap_or(glass)), row, 4.5);
        }
        // The title of the section, and what is small in the other rows.
        let title = find::<NSTableCellView>(&page).into_iter().find(|c| c.downcast_ref::<ClipCell>().is_none());
        let titles = title.iter().flat_map(|c| find::<NSTextField>(c));
        for l in titles.chain(others.iter().flat_map(|c| find::<NSTextField>(c).split_off(1))) {
            need("a small text", write(&l, glass), Some(glass), if more { 7.0 } else { 4.5 });
        }
        let keys = app().with_panel(|p| p.footer_text()).expect("the panel is open");
        for l in find::<NSTextField>(&page).iter().filter(|l| l.stringValue().to_string() == keys) {
            need("the keys at the bottom", write(l, glass), Some(glass), if more { 7.0 } else { 4.5 });
        }
        let looks_on = |b: &NSButton| colors_of(mtm, b, glass);
        // The button of a pause that goes on, and one next to it.
        pause(true);
        let buttons = app().with_panel(|p| p.footer_buttons()).expect("the panel is open");
        for (b, what) in [(&buttons[1], "the pause"), (&buttons[0], "the gear")] {
            let (back, icon) = looks_on(b);
            need(&format!("{what} at rest"), icon, back, 3.0);
            point(b, true);
            let (back, icon) = looks_on(b);
            need(&format!("{what} under the mouse"), icon, back, 3.0);
            b.highlight(true);
            let (back, icon) = looks_on(b);
            need(&format!("{what} pressed"), icon, back, 3.0);
            b.highlight(false);
            point(b, false);
        }
        pause(false);
        let filters = filters(&page);
        let (back, text) = looks_on(&filters[0]);
        need("the filter that hides nothing", back, Some(glass), if more { 3.0 } else { 1.5 });
        need("its name", text, back, 4.5);
        let row_edge = |c: &ClipCell| c.subviews().firstObject().map_or(0.0, |e| edge_width(&e));
        let edges = [row_edge(&selected[0]), edge_width(&filters[0]), row_edge(&others[0]), edge_width(&filters[1])];
        app().with_panel(|p| p.set_filter(1));
        let (back, text) = looks_on(&filters[1]);
        need("another filter", back, Some(glass), 3.0);
        need("its name", text, back, 4.5);
        // How a title comes out over a word that was found, in the rows not selected.
        app().with_panel(|p| p.type_text("nota"));
        let found = || clips(&page).iter().find(|c| !is_selected(c)).and_then(|c| marks(c).pop());
        wait(mtm, &|| found().is_some_and(|m| behind(&m, glass).is_some()));
        let mark = found().and_then(|m| behind(&m, glass));
        let title = match (more, theme == Theme::Light) {
            (true, light) => [if light { 0 } else { 255 }; 3],
            (false, true) => [0x47; 3],
            (false, false) => [0xE9; 3],
        };
        need("a word that was found", Some(title), mark, 4.5);
        need("its mark", mark, Some(glass), if more { 1.8 } else { 1.35 });
        if !alike(back, row) || filters.iter().any(|b| b.frame().size.height != 22.0) {
            wrong.push(format!("a filter of another color or height, {name}, {theme:?}"));
        }
        let wanted = if more { [1.0, 1.0, 0.0, 0.0] } else { [0.0; 4] };
        if edges != wanted || edge_width(&filters[1]) != wanted[0] || edge_width(&filters[0]) != 0.0 {
            wrong.push(format!("edges, {name}, {theme:?}, more contrast: {more}: {edges:?}"));
        }
        app().close_panel();
    }
    check!(format!("everything can be read in {looks} looks"), looks == 64 && wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));

    let texts = |on: bool| {
        increase_contrast(on);
        app().open_panel(false);
        let buttons = app().with_panel(|p| p.footer_buttons()).expect("the panel is open");
        let rest = look(&buttons[0]);
        point(&buttons[0], true);
        let lit = look(&buttons[0]);
        point(&buttons[0], false);
        app().close_panel();
        (rest, lit)
    };
    let (usual_buttons, stronger) = (texts(false), texts(true));
    check!("with Increase Contrast the buttons are opaque", usual_buttons.0.1 < 100 && stronger.0.1 == 100);
    check!("and light up more", stronger.1.0 > usual_buttons.1.0);
    answer_accent(real.0);
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), real.1);
    app().apply(Settings::default());
}

// MARK: Rows

/// Clips of every kind, with pictures of every shape.
fn every_kind(mtm: MainThreadMarker, board: &NSPasteboard) {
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

/// Where one sees what comes before the text of a clip. An icon has room around it.
fn front(c: &ClipCell) -> NSRect {
    if let Some(tile) = find::<Tile>(c).into_iter().find(|t| !t.isHidden()) {
        return tile.frame();
    }
    let icon = &find::<NSImageView>(c)[0];
    let image = icon.image().expect("an icon");
    let pixels = image.representations().objectAtIndex(0).downcast::<NSBitmapImageRep>().expect("pixels");
    let (wide, high, row) = (pixels.pixelsWide() as usize, pixels.pixelsHigh() as usize, pixels.bytesPerRow() as usize);
    // SAFETY: rows of pixels, four bytes for each. The last one says how opaque it is.
    let data = unsafe { std::slice::from_raw_parts(pixels.bitmapData(), row * high) };
    // Its shadow does not count.
    let solid = |x: usize, y: usize| data[y * row + x * 4 + 3] >= 128;
    let columns: Vec<usize> = (0..wide).filter(|x| (0..high).any(|y| solid(*x, y))).collect();
    let rows: Vec<usize> = (0..high).filter(|y| (0..wide).any(|x| solid(x, *y))).collect();
    let (left, right, top, bottom) = (columns[0], columns[columns.len() - 1] + 1, rows[0], rows[rows.len() - 1] + 1);
    let (at, point) = (icon.frame(), |pixels: usize| pixels as f64 * icon.frame().size.width / wide as f64);
    NSRect::new(
        NSPoint::new(at.origin.x + point(left), at.origin.y + point(high - bottom)),
        NSSize::new(point(right - left), point(bottom - top)),
    )
}

/// The rows are like those of a table, whatever is in them.
fn aligning(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    every_kind(mtm, board);
    let count = app().store().usage().expect("usage").0 as usize;
    let panel = Arrangement { height: Some(500), ..Arrangement::default() };
    let usual = Settings { position: PanelPosition::Center, panel, ..Settings::default() };
    let on_tile = |c: &ClipCell| find::<Tile>(c).iter().any(|t| !t.isHidden());
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let (mut wrong, mut widest) = (Vec::new(), 0.0f64);
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            app().apply(Settings { look: Look { lines, text_size, ..Look::default() }, ..usual.clone() });
            app().open_panel(false);
            let mut rows = std::collections::BTreeMap::new();
            // Tall rows do not all fit: from the last one, which is before the first, up a
            // few at a time.
            for _ in 0..count {
                spin(mtm, 0.05);
                for c in clips(&page()) {
                    let title = find::<NSTextField>(&c)[0].clone();
                    rows.insert(title.stringValue().to_string(), (front(&c), title.frame().origin.x, on_tile(&c)));
                }
                if rows.len() == count {
                    break;
                }
                [0; 3].iter().for_each(|_| press(mtm, 126, "\u{F700}", NSEventModifierFlags::empty()));
            }
            app().close_panel();
            let (tile, text, _) = *rows.values().find(|r| r.2).expect("a tile");
            widest = widest.max(tile.size.width);
            let mut bad = Vec::new();
            for (name, (front, title, on_tile)) in &rows {
                let (right, top) = (front.origin.x + front.size.width, front.origin.y + front.size.height);
                let out = [
                    tile.origin.x - front.origin.x,
                    right - tile.origin.x - tile.size.width,
                    tile.origin.y - front.origin.y,
                    top - tile.origin.y - tile.size.height,
                ];
                let file = ["Holiday photos", "Quarterly report.pdf"].contains(&name.as_str());
                // Too little to see.
                let near = (tile.size.width / 20.0).max(1.0);
                let fits = match (on_tile, file) {
                    (true, _) => *front == tile,
                    (_, false) => out.iter().all(|d| d.abs() <= near),
                    // They have many shapes: in the middle, and never out of the column.
                    (_, true) => out.iter().all(|d| *d <= near) && (out[0] - out[1]).abs() <= 2.0 * near,
                };
                if !fits || *title != text {
                    bad.push(format!("{name}: {front:?}, text at {title}"));
                }
            }
            if !bad.is_empty() || rows.len() != count {
                wrong.push(format!("{lines} lines at {text_size}%, {} clips, {tile:?}: {bad:?}", rows.len()));
            }
        }
    }
    check!("icons, pictures and colors are one under the other, and so are the texts", wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));
    // Two pixels for each point, and thumbnails have 128.
    check!(format!("a square picture stays sharp, at most {widest} points wide"), widest <= 64.0);

    app().apply(usual);
    let symbol = |clip: &str| {
        let c = clips(&page()).into_iter().find(|c| on_tile(c) && says(c, clip))?;
        find::<Tile>(&c)[0].symbol()
    };
    // The history keeps the words of the language of that day.
    for language in [Language::English, Language::Japanese] {
        strings::speak(Some(language));
        app().open_panel(false);
        spin(mtm, 0.1);
        let elsewhere = symbol("https://example.com/recipes/lemon-cake") == Some("laptopcomputer.and.iphone");
        let gone = symbol("It came from an old app") == Some("app.dashed");
        check!(format!("a clip without an icon has a symbol, in {}", language.name()), elsewhere && gone);
        app().close_panel();
    }
    strings::speak(None);

    // A click there is for the clip, not for the panel behind it.
    app().open_panel(false);
    spin(mtm, 0.1);
    let clips = clips(&page());
    let taken = clips.iter().all(|c| {
        let hit = page().hitTest(c.convertPoint_toView(front(c).mid(), None)).expect("something there");
        hit.isDescendantOf(c) && !hit.mouseDownCanMoveWindow()
    });
    check!(format!("each of {} clips can be taken by what comes before its text", clips.len()), taken);
    app().close_panel();
    app().apply(Settings::default());
}

/// How high the blocks of selected clips are, from the top, along a line this far from the
/// left side of the panel. In points, and as they come out on the screen.
fn selected_along(window: &Retained<NSWindow>, x: f64, dir: &Path) -> Vec<f64> {
    let path = dir.join("list.png");
    let data = shoot(std::slice::from_ref(window), &path).then(|| std::fs::read(&path).ok()).flatten();
    let picture = data.and_then(|d| NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(&d))).expect("a picture");
    let (scale, wide) = (window.backingScaleFactor(), picture.pixelsWide() as f64);
    // The shadow is as wide on the left as on the right.
    let column = ((wide - window.frame().size.width * scale) / 2.0 + x * scale) as isize;
    let blue = |y: isize| {
        let color = picture.colorAtX_y(column, y).and_then(|c| c.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()));
        color.is_some_and(|c| c.blueComponent() - c.redComponent() > 0.4)
    };
    let mut parts = Vec::new();
    for y in 0..picture.pixelsHigh() {
        match (blue(y), y > 0 && blue(y - 1)) {
            (true, false) => parts.push(1.0 / scale),
            (true, true) => *parts.last_mut().expect("it has begun") += 1.0 / scale,
            _ => {}
        }
    }
    // A filter can have the same color, but no row is as low.
    parts.retain(|height| *height > 24.0);
    parts
}

/// What is pinned stays when the history is cleared, also for the checks that follow.
fn unpin_all() {
    let rows = app().store().rows(&Query::default(), None).expect("rows");
    rows.iter().filter(|r| r.pinned).for_each(|r| app().toggle_pin(&[r.id]));
}

/// What is together in the list looks so: the clips of a section, those chosen one after
/// the other, and what goes on beyond the edges.
fn grouping(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let window = || app().with_panel(|p| p.windows().0).expect("the panel is open");
    let page = || window().contentView().expect("contents");
    let scroll = || find::<NSScrollView>(&page()).remove(0);
    let look = Look { tint: Tint::Blue, ..Look::default() };
    let usual = Settings { position: PanelPosition::Center, look, ..Settings::default() };
    app().store().clear().expect("cleared");
    (1..=6).for_each(|i| text(&format!("nota {i}")));
    let pin = app().store().rows(&Query::default(), None).expect("rows")[0].id;
    app().toggle_pin(&[pin]);

    // The rows are a title, a pinned clip, another title and five clips.
    let mut wrong = Vec::new();
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            app().apply(Settings { look: Look { lines, text_size, ..Look::default() }, ..usual.clone() });
            app().open_panel(false);
            wait(mtm, &|| clips(&page()).len() >= 2);
            let title = |row: isize| {
                let view = list().viewAtColumn_row_makeIfNecessary(0, row, true).expect("a title");
                let label = find::<NSTextField>(&view).remove(0);
                let whole = label.cell().is_some_and(|c| c.cellSize().width <= label.frame().size.width);
                (list().rectOfRow(row).size.height, label.frame(), label.font().expect("a font"), whole)
            };
            let ((first, at, font, whole), (second, below, _, whole_too)) = (title(0), title(2));
            // SAFETY: AppKit font weight constant.
            let weight = unsafe { NSFontWeightSemibold };
            let bold = NSFont::systemFontOfSize_weight(11.0 * (f64::from(text_size) / 100.0), weight);
            // As far from the clips under it, and with more room above.
            let good = second == first + 6.0 && at.origin == below.origin && at.max().y <= first && *font == *bold;
            let good = good && whole && whole_too;
            if !good {
                wrong.push(format!("{lines} lines at {text_size}%: {first} and {second} points, {at:?}, {below:?}"));
            }
            app().close_panel();
        }
    }
    check!("titles stand out, and are further from the clips above than from their own", wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));

    app().apply(usual.clone());
    let click = |row: isize| app().with_panel(|p| p.click(row, command));
    // Just inside the edge of the rows, where round corners leave something out, and further
    // in, where nothing does.
    let blocks = || {
        spin(mtm, 0.2);
        [8.5, 17.0].map(|x| selected_along(&window(), x, dir))
    };
    let row = 38.0;
    // One part for each block, as high as it is, but for its two round ends.
    let are = |wanted: &[f64]| {
        let [edge, whole] = blocks();
        let round = |seen: f64, all: f64| (all - 14.0..all - 4.0).contains(&seen);
        let good = whole == wanted && edge.len() == wanted.len() && edge.iter().zip(wanted).all(|(s, w)| round(*s, *w));
        if !good {
            println!("     {edge:?} at the edge, {whole:?} inside, not {wanted:?}");
        }
        good
    };
    app().open_panel(false);
    app().with_panel(|p| p.point_at_row(3));
    check!("a selected clip has round corners", are(&[row]));
    [4, 6, 5].iter().for_each(|r| _ = click(*r));
    check!("chosen clips that touch are one block", are(&[4.0 * row]));
    click(1);
    check!("a title between them keeps them apart", are(&[row, 4.0 * row]));
    click(5);
    check!("without one in the middle there are two", are(&[row, 2.0 * row, row]));
    press(mtm, 35, "p", command);
    // Pinned, they are at the top: a title, the four of them, a title and the other two.
    check!("they are one again when the list changes", are(&[4.0 * row]));
    press(mtm, 53, "\u{1b}", none);
    app().with_panel(|p| p.point_at_row(2));
    check!("and one alone is round again", are(&[row]));
    app().close_panel();

    let real = increase_contrast(true);
    app().open_panel(false);
    app().with_panel(|p| p.point_at_row(2));
    [3, 4].iter().for_each(|r| _ = click(*r));
    spin(mtm, 0.2);
    // How far the edge of a row goes beyond it, above and below, where the row cuts it.
    let beyond = |row: isize| {
        let cell = list().viewAtColumn_row_makeIfNecessary(0, row, false)?;
        let (all, edge) = (cell.bounds(), cell.subviews().firstObject()?);
        let shown = !edge.isHidden() && border(&edge) == 1.0 && cell.clipsToBounds();
        shown.then(|| (edge.frame().max().y - all.max().y, all.origin.y - edge.frame().origin.y))
    };
    let around = [1, 2, 3, 4].map(beyond);
    let one = around == [None, Some((0.0, 14.0)), Some((14.0, 14.0)), Some((14.0, 0.0))];
    check!("with Increase Contrast a block has one edge around it", one);
    if !one {
        println!("     {around:?}");
    }
    app().close_panel();
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), real);

    // One pixel, as wide as the panel, where the list ends. At the top and at the bottom.
    let edges = || {
        let (all, list) = (page().bounds(), scroll().frame());
        let pixel = 1.0 / window().backingScaleFactor();
        let lines = page().subviews().iter().map(|v| (v.frame(), v)).collect::<Vec<_>>();
        let there = |y: f64| {
            let line = NSRect::new(NSPoint::new(0.0, y), NSSize::new(all.size.width, pixel));
            lines.iter().find(|(f, _)| *f == line).map(|(_, v)| v.clone())
        };
        [there(list.max().y), there(list.origin.y - pixel)]
    };
    let shown = || edges().map(|e| e.is_some_and(|v| v.alphaValue() == 1.0 && !v.isHidden()));
    let moving = || edges().iter().flatten().any(|v| fading(v));
    let real = reduce_motion(false);
    app().open_panel(false);
    spin(mtm, 0.1);
    check!(
        "a list with nothing more to show has no lines",
        edges().iter().all(Option::is_some) && shown() == [false; 2]
    );
    check!("and the panel is as high as its clips", {
        list().frame().size.height == scroll().contentView().bounds().size.height
            && list().rectOfRow(list().numberOfRows() - 1).max().y == list().frame().size.height
    });
    app().close_panel();
    (7..=20).for_each(|i| text(&format!("nota {i}")));
    app().open_panel(false);
    check!("a long one has a line at the bottom, from the start", shown() == [false, true] && !moving());
    spin(mtm, 0.1);
    check!("which stays", shown() == [false, true] && !moving());
    app().with_panel(|p| p.step(10));
    app().with_panel(|p| p.step(3));
    check!("another one comes at the top as the list goes down", shown() == [true, true] && moving());
    app().with_panel(|p| p.step(10));
    check!("the one at the bottom goes at the end", shown() == [true, false]);
    app().with_panel(|p| p.select_first());
    check!("and the one at the top at the beginning", shown() == [false, true]);
    app().with_panel(|p| p.type_text("nota 12"));
    spin(mtm, 0.1);
    check!("a search with few results has none", shown() == [false; 2]);
    press(mtm, 53, "\u{1b}", none);
    spin(mtm, 0.1);
    check!("they are back with the whole list", shown() == [false, true]);
    let (usual_frame, more) = (window().frame(), 400.0);
    let high = NSSize::new(usual_frame.size.width + 60.0, usual_frame.size.height + more);
    window().setFrame_display(NSRect::new(usual_frame.origin, high), true);
    check!("a panel with room for all has none, wherever its edges are", {
        edges().iter().all(Option::is_some) && shown() == [false; 2]
    });
    window().setFrame_display(usual_frame, true);
    check!("until it is small again", shown() == [false, true]);
    // The fades above have to end first.
    wait(mtm, &|| !moving());
    reduce_motion(true);
    app().with_panel(|p| p.step(10));
    app().with_panel(|p| p.step(3));
    check!("with Reduce Motion they come at once", shown() == [true, true] && !moving());
    app().close_panel();
    unpin_all();
    answer_setting(sel!(accessibilityDisplayShouldReduceMotion), real);
    app().apply(Settings::default());
}

/// The title of the pinned clips hides them and shows them, with the keyboard, the mouse
/// and VoiceOver.
fn folding(mtm: MainThreadMarker, board: &NSPasteboard, dir: Option<&Path>) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let (shift, option) = (NSEventModifierFlags::Shift, NSEventModifierFlags::Option);
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let t = tr();
    let window = || app().with_panel(|p| p.windows().0).expect("the panel is open");
    let page = || window().contentView().expect("contents");
    let title = |id: i64| app().store().clip(id).expect("clip").expect("exists").title;
    let selected = || app().with_panel(|p| p.selected()).flatten().map(title);
    let is = |wanted: &str| selected().as_deref() == Some(wanted);
    let count = || app().with_panel(|p| p.count()).unwrap_or_default();
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    let is_open = || app().with_panel(|_| ()).is_some();
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    let (left, right) = (|| press(mtm, 123, "\u{F702}", none), || press(mtm, 124, "\u{F703}", none));
    let (up, down) = (|flags| press(mtm, 126, "\u{F700}", flags), |flags| press(mtm, 125, "\u{F701}", flags));
    let enter = || press(mtm, 36, "\r", none);
    let escape = || press(mtm, 53, "\u{1b}", none);
    let id = |title: &str| app().store().rows(&Query::parse(title), None).expect("rows")[0].id;
    let fold_title = || find::<FoldTitle>(&page()).into_iter().next();
    // What is written after the name, if anything.
    let number = || {
        let labels = find::<NSTextField>(&*fold_title()?);
        labels.get(1).filter(|l| !l.isHidden()).map(|l| l.stringValue().to_string())
    };
    let folded = || app().folds_pinned();
    // The title is the first row, and no clip is selected with it.
    let on_title =
        || list().selectedRow() == 0 && selected().is_none() && footer().starts_with(&format!("↩ {}", t.key_open));
    let key_of = |wanted: &str| {
        let cell = clips(&page()).into_iter().find(|c| says(c, wanted))?;
        Some(find::<NSTextField>(&cell)[2].stringValue().to_string())
    };
    let reopen = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let said = |wanted: &[String]| {
        let heard = heard::take();
        let good = heard == wanted;
        if !good {
            println!("     heard {heard:?}, not {wanted:?}");
        }
        good
    };
    let words = |n: u64, state: &str| format!("{}, {}, {state}", t.pinned, (t.found)(n));
    let read = |name: &str| heard::fresh(voice::describe(id(name)).expect("a clip"));

    delete_all();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    (1..=6).for_each(|i| text(&format!("nota {i}")));
    ["nota 1", "nota 2", "nota 3"].iter().for_each(|n| app().toggle_pin(&[id(n)]));
    app().open_panel(false);
    spin(mtm, 0.05);
    check!("the pinned clips are listed, under a title that can hide them", {
        count() == 6 && !folded() && fold_title().is_some() && number().is_none()
    });

    // With the keyboard.
    down(none);
    check!("the first stop is a clip: an open title is not one", is("nota 1") && preview(mtm).is_some());
    left();
    check!("left hides them and selects the title", folded() && on_title() && count() == 3);
    check!("which says how many they are", number().as_deref() == Some("3"));
    check!("the first of the others is the first clip", key_of("nota 6").as_deref() == Some("⌘1"));
    let no_preview = || {
        spin(mtm, 0.3);
        app().with_panel(|p| p.windows().1.is_none()) == Some(true)
    };
    check!("a title has no preview, and the one of the clip is gone", no_preview());
    let (before, changes) = (titles(""), board.changeCount());
    for (code, key) in [(8, "c"), (35, "p"), (14, "e"), (15, "r"), (51, "\u{7f}"), (1, "s"), (31, "o")] {
        press(mtm, code, key, command);
    }
    press(mtm, 51, "\u{7f}", none);
    press(mtm, 36, "\r", NSEventModifierFlags::Control);
    up(command | option);
    check!("the keys for clips do nothing to it", {
        is_open()
            && on_title()
            && titles("") == before
            && board.changeCount() == changes
            && app().editors().is_empty()
            && app().with_panel(|p| p.name_field().is_none()) == Some(true)
            && app().store().clip(id("nota 1")).expect("clip").expect("exists").pinned
    });
    down(none);
    check!("down goes on to the first clip", is("nota 6"));
    left();
    check!("where left does nothing", is("nota 6") && folded());
    up(none);
    check!("and up comes back", on_title());
    up(none);
    check!("the last clip is before it", is("nota 4"));
    down(none);
    down(shift);
    check!("shift-down passes over it", is("nota 6"));
    down(shift);
    up(shift);
    up(shift);
    check!("shift-up does not choose it", app().with_panel(|p| p.chosen()) == Some(vec![id("nota 6")]));
    escape();
    down(none);
    enter();
    check!("return shows them, with the first one selected", !folded() && is("nota 1") && count() == 6);
    keyboard(mtm, NSEventType::KeyDown, 36, "\r", none, true);
    check!("still down, it does not use it", is_open() && board.changeCount() == changes);
    down(none);
    left();
    right();
    check!("right shows them too", !folded() && is("nota 1"));

    // It stays as it was left.
    left();
    let saved = app().store().settings().expect("settings").folded;
    check!("it is written with the settings", saved == [String::new()]);
    reopen();
    check!("closing the panel changes nothing", folded() && count() == 3 && number().as_deref() == Some("3"));
    check!("with nothing selected, return is for the first clip", key_of("nota 6").as_deref() == Some("↩"));
    if let Some(dir) = dir {
        fold_shots(mtm, dir);
        reopen();
    }
    enter();
    check!("and uses that one", !is_open() && pasted().as_deref() == Some("nota 6"));
    app().press_shortcut();
    app().press_shortcut();
    check!("the shortcut, held, passes over the title", is("nota 5"));
    (0..2).for_each(|_| app().press_shortcut());
    check!("also from the last clip", is("nota 6"));
    app().close_panel();
    spin(mtm, 0.05);

    // Searches and filters.
    app().open_panel(false);
    app().with_panel(|p| p.type_text("nota 2"));
    check!("a search finds a folded clip", is("nota 2") && fold_title().is_none());
    let field = find::<NSSearchField>(&page()).remove(0);
    let caret = || field.currentEditor().map(|e| e.selectedRange()).map(|r| (r.location, r.length));
    if let Some(e) = field.currentEditor() {
        e.setSelectedRange(NSRange::new(6, 0));
    }
    left();
    let before = caret();
    right();
    let moved = before == Some((5, 0)) && caret() == Some((6, 0));
    if !moved {
        println!("     the caret went to {before:?}, then to {:?}", caret());
    }
    check!("where left and right move the caret", moved && folded() && is("nota 2"));
    escape();
    check!("without it they are folded again", count() == 3 && selected().is_none() && fold_title().is_some());
    press(mtm, 48, "\t", none);
    check!("a filter shows them all", count() == 6 && fold_title().is_none());
    down(none);
    left();
    check!("and cannot fold them", is("nota 1") && count() == 6);
    press(mtm, 48, "\t", shift);
    check!("until it is off", count() == 3);

    // Pinning, deleting and undoing.
    down(none);
    down(none);
    down(none);
    press(mtm, 35, "p", command);
    check!("a clip that gets a pin goes under the title, which counts it", {
        folded() && count() == 2 && number().as_deref() == Some("4") && is("nota 4")
    });
    enter_first(mtm);
    down(none);
    press(mtm, 51, "\u{7f}", command);
    up(none);
    left();
    check!("one of three is deleted", folded() && number().as_deref() == Some("3"));
    press(mtm, 6, "z", command);
    check!("bringing it back shows them", !folded() && is("nota 2") && count() == 6);
    press(mtm, 51, "\u{7f}", command);
    app().with_panel(|p| p.select_first());
    left();
    app().with_panel(|p| p.type_text("nota 6"));
    press(mtm, 6, "z", command);
    check!("also from a search that hides it", !folded() && is("nota 2") && count() == 6);
    text("nota 7");
    app().with_panel(|p| p.select_first());
    left();
    text("nota 8");
    check!("a new copy leaves the title selected", on_title() && count() == 4);

    // The mouse.
    let click = |row: isize| {
        app().with_panel(|p| p.click(row, none));
        // The rows come when they are drawn.
        spin(mtm, 0.05);
    };
    click(0);
    check!("a click on the title shows them, and selects none", !folded() && count() == 8 && selected().is_none());
    check!("so return is for the first one", key_of("nota 1").as_deref() == Some("↩"));
    click(0);
    check!("another click hides them", folded() && count() == 4 && on_title());
    app().with_panel(|p| p.point_at_row(2));
    check!("the mouse selects the clips under it", is("nota 8"));
    app().with_panel(|p| p.point_at_row(0));
    check!("and the title", on_title());
    let at = list().convertPoint_toView(list().rectOfRow(0).mid(), None);
    let moves = panel_moves(|| hold(mtm, at, NSSize::new(40.0, 0.0)));
    spin(mtm, 0.05);
    check!("dragged by the title, the panel moves and nothing opens", folded() && moves == 1);
    let moves = panel_moves(|| hold(mtm, at, NSSize::new(3.0, 0.0)));
    check!("a click that slips is still a click", !folded() && moves == 0);
    click(0);

    // Clips chosen one by one, some of them out of sight.
    click(0);
    [1, 6].iter().for_each(|row| _ = app().with_panel(|p| p.pick(*row, command)));
    let both = app().with_panel(|p| p.chosen()).unwrap_or_default();
    click(0);
    let left_over = app().with_panel(|p| p.chosen()).unwrap_or_default();
    check!("a chosen clip that is hidden is not chosen any more", both.len() == 2 && left_over == both[1..]);

    // What VoiceOver says.
    reopen();
    heard::listen(true);
    down(none);
    check!("the title is read, with how many clips it hides", said(&[words(4, t.is_folded)]));
    enter();
    check!("then that it is open, and the clip", said(&[format!("{}. {}", t.did_open, read("nota 1"))]));
    left();
    check!("and that it is folded again", said(&[words(4, t.is_folded)]));
    let button = fold_title().expect("the title");
    // SAFETY: the constant is AppKit's own.
    let role = button.accessibilityRole().is_some_and(|r| *r == *unsafe { NSAccessibilityButtonRole });
    let label = button.accessibilityLabel().map(|l| l.to_string());
    check!("it is a button that says its state", role && label == Some(words(4, t.is_folded)));
    check!("which can be pressed", button.accessibilityPerformPress() && wait(mtm, &|| !folded()) && is("nota 1"));
    let label = fold_title().and_then(|b| b.accessibilityLabel()).map(|l| l.to_string());
    check!("and says the other one", label == Some(words(4, t.is_open)));
    heard::take();
    left();
    down(none);
    heard::take();
    press(mtm, 35, "p", command);
    let next = selected().expect("a clip");
    check!("after a pin, the clip that is selected now", said(&[format!("{}. {}", t.did_pin, read(&next))]));
    heard::listen(false);

    // Nothing but pinned clips.
    let all: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    app().close_panel();
    let others: Vec<i64> =
        all.into_iter().filter(|id| !app().store().clip(*id).expect("clip").expect("exists").pinned).collect();
    app().toggle_pin(&others);
    reopen();
    check!("a title alone is what return opens", {
        count() == 0 && selected().is_none() && footer().starts_with(&format!("↩ {}", t.key_open))
    });
    enter();
    check!("so nothing is out of reach", count() == 8 && is("nota 1"));
    app().close_panel();
    unpin_all();
    app().apply(Settings::default());
    app().open_panel(false);
    check!("without pinned clips there is nothing to fold", fold_title().is_none());
    app().close_panel();
    spin(mtm, 0.05);
}

/// How many times macOS is asked to move the panel with the mouse. It follows the real one,
/// so here it would go nowhere.
fn panel_moves(f: impl FnOnce()) -> u32 {
    static MOVES: AtomicU32 = AtomicU32::new(0);
    extern "C-unwind" fn moves(_: &NSWindow, _: Sel, _: &NSEvent) {
        MOVES.fetch_add(1, Relaxed);
    }
    MOVES.store(0, Relaxed);
    let method = NSWindow::class().instance_method(sel!(performWindowDragWithEvent:)).expect("a method");
    // SAFETY: `Imp` stands for a function of any type, and this one has the right type.
    let real = unsafe {
        method.set_implementation(std::mem::transmute::<extern "C-unwind" fn(&NSWindow, Sel, &NSEvent), Imp>(moves))
    };
    f();
    // SAFETY: the implementation it had.
    unsafe { method.set_implementation(real) };
    MOVES.load(Relaxed)
}

/// Goes to the title from anywhere, and opens it.
fn enter_first(mtm: MainThreadMarker) {
    app().with_panel(|p| p.select_first());
    press(mtm, 36, "\r", NSEventModifierFlags::empty());
}

/// The title of the pinned clips, folded and not, selected and not.
fn fold_shots(mtm: MainThreadMarker, dir: &Path) {
    let before = app().settings();
    let ns = NSApplication::sharedApplication(mtm);
    let language = strings::language();
    let languages = [Language::English, Language::German, Language::Japanese];
    for language in languages {
        app().close_panel();
        app().set_language(Some(language));
        for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
            ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
            for (large, size) in [("", 100), ("-large", 150)] {
                app().apply(Settings { look: Look { text_size: size, ..before.look }, ..before.clone() });
                app().open_panel(false);
                for state in ["folded", "selected", "open"] {
                    match state {
                        "selected" => _ = app().with_panel(|p| p.select_first()),
                        "open" => press(mtm, 36, "\r", NSEventModifierFlags::empty()),
                        _ => {}
                    }
                    spin(mtm, 0.2);
                    let main = app().with_panel(|p| p.windows().0).expect("the panel is open");
                    let path = dir.join(format!("fold-{}-{name}-{state}{large}.png", language.code()));
                    check!(format!("screenshot: {}", path.display()), shoot(&[main], &path));
                }
                app().close_panel();
            }
        }
    }
    app().set_language(Some(language));
    ns.setAppearance(None);
    app().apply(before);
}

/// How a view is getting to its place: for how long, and the curve. Nothing when it is
/// there already.
fn glide(view: &NSView) -> Option<(f64, [f32; 4])> {
    let layer = view.layer()?;
    // SAFETY: methods of CALayer, CAAnimation and CAMediaTimingFunction, with their types.
    unsafe {
        let keys: Option<Retained<NSArray<NSString>>> = msg_send![&*layer, animationKeys];
        let of_place = keys?.iter().find(|k| k.to_string().starts_with("position"))?;
        let animation: Option<Retained<AnyObject>> = msg_send![&*layer, animationForKey: &*of_place];
        let animation = animation?;
        let curve: Option<Retained<AnyObject>> = msg_send![&*animation, timingFunction];
        let mut points = [0.0; 4];
        for (i, two) in points.chunks_mut(2).enumerate() {
            let _: () = msg_send![&*curve.clone()?, getControlPointAtIndex: i + 1, values: two.as_mut_ptr()];
        }
        Some((msg_send![&*animation, duration], points))
    }
}

/// What moves in the list, and what does not. For the keys and the mouse, all of it is
/// already where it goes.
fn gliding(mtm: MainThreadMarker, board: &NSPasteboard) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let nudge = command | NSEventModifierFlags::Option;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let real = reduce_motion(false);
    MOTION.set(true);

    // The clips as the history has them, from the top, and the table that shows them.
    let is_clip = |row: isize| app().with_panel(|p| p.is_clip(row)) == Some(true);
    let row_views = || find::<ClipRow>(&list());
    let scroll = || find::<NSScrollView>(&app().with_panel(|p| p.windows().0.contentView()).flatten().expect("page"));
    let top = || scroll()[0].contentView().bounds().origin.y;
    let scroll_to = |y: f64| {
        let clip = scroll()[0].contentView();
        // Never past the end, where nobody can scroll.
        let most = list().frame().size.height - clip.bounds().size.height;
        clip.scrollToPoint(NSPoint::new(0.0, y.min(most)));
        scroll()[0].reflectScrolledClipView(&clip);
    };
    let moving = || row_views().iter().filter_map(|r| glide(r)).collect::<Vec<_>>();
    let drawn = |row: &ClipRow| row.convertRect_toView(row.bounds(), Some(&list()));
    // macOS may also move the views themselves, a little at a time.
    let on_its_way = |r: &Retained<ClipRow>| {
        let row = list().rowForView(r);
        glide(r).is_some() || row >= 0 && (drawn(r).origin.y - list().rectOfRow(row).origin.y).abs() > 0.01
    };
    let glides = || row_views().iter().any(on_its_way);
    // Whether every row on show is the right one and where it should be, whatever is still
    // moving: for the mouse, for the keys and for what is drawn at the end.
    let right = |titles_now: &[String], settled: bool| {
        let (t, mut nth, mut wrong) = (list(), 0, Vec::new());
        for row in 0..t.numberOfRows() {
            let place = t.rectOfRow(row);
            let high = if is_clip(row) {
                38.0
            } else if row == 0 {
                22.0
            } else {
                28.0
            };
            if (place.size.height - high).abs() > 0.01 || t.rowAtPoint(place.mid()) != row {
                wrong.push(format!("row {row} is at {place:?}"));
            }
            nth += usize::from(is_clip(row));
            let Some(view) = t.rowViewAtRow_makeIfNecessary(row, false) else { continue };
            let drawn = view.convertRect_toView(view.bounds(), Some(&t));
            if settled && ((drawn.origin.y - place.origin.y).abs() > 0.01 || (drawn.size.height - high).abs() > 0.01) {
                wrong.push(format!("row {row} is drawn at {drawn:?}, not {place:?}"));
            }
            let selected = |row: isize| row >= 0 && t.isRowSelected(row);
            let knows = [view.isPreviousRowSelected(), view.isSelected(), view.isNextRowSelected()];
            let is = [selected(row - 1), selected(row), selected(row + 1)];
            if knows != is {
                wrong.push(format!("around row {row} the selected ones are {is:?}, and it knows {knows:?}"));
            }
            if !is_clip(row) {
                continue;
            }
            let says: Vec<String> = find::<NSTextField>(&view).iter().map(|f| f.stringValue().to_string()).collect();
            let key = match nth {
                1 if t.selectedRow() < 0 => "↩".into(),
                1..=9 => format!("⌘{nth}"),
                _ => String::new(),
            };
            if titles_now.get(nth - 1) != says.first() || says.last() != Some(&key) {
                wrong.push(format!("row {row} says {says:?}, not {:?} and {key}", titles_now.get(nth - 1)));
            }
        }
        if nth != titles_now.len() {
            wrong.push(format!("{nth} clips, not {}", titles_now.len()));
        }
        wrong.iter().for_each(|w| println!("     {w}"));
        wrong.is_empty()
    };
    let all_right = || right(&titles(""), false);
    // At the end nothing else is left over the list.
    let ends = || {
        let shown = |r: &Retained<ClipRow>| list().rowForView(r) >= 0 && r.alphaValue() == 1.0 && !r.isHidden();
        wait(mtm, &|| !glides() && row_views().iter().all(shown)) && right(&titles(""), true)
    };
    let selected = || {
        let id = app().with_panel(|p| p.selected()).flatten();
        id.map(|id| views::clip_title(&app().store().clip(id).expect("clip").expect("exists")))
    };
    let is_selected = |title: &str| selected().as_deref() == Some(title);
    let down = || press(mtm, 125, "\u{F701}", none);
    // Without giving the app time to do anything in between.
    let now = |code: u16, chars: &str, flags, repeated| {
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let s = NSString::from_str(chars);
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, NSPoint::ZERO, flags, 0.0, window.windowNumber(), None, &s, &s, repeated, code,
        );
        autoreleasepool(|_| window.sendEvent(&event.expect("an event")));
    };
    let delete = || now(51, "\u{7f}", command, false);
    let undo = |repeated| now(6, "z", command, repeated);
    let pin = || now(35, "p", command, false);
    let start = |clips: usize| {
        app().close_panel();
        app().finish_deleting();
        let all: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
        app().delete(&all);
        (1..=clips).rev().for_each(|i| text(&format!("nota {i}")));
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });

    // Deleting. The second one comes while the rows still move.
    start(8);
    down();
    delete();
    let ways = moving();
    check!("the clips below a deleted one move up", glides() && all_right() && is_selected("nota 2"));
    check!("in 0.16 seconds, fast at first", ways.iter().all(|w| *w == (0.16, [0.215, 0.61, 0.355, 1.0])));
    delete();
    check!("a second key in the meantime deletes the next one", {
        all_right() && is_selected("nota 3") && titles("").len() == 6
    });
    spin(mtm, 0.05);
    delete();
    now(125, "\u{F701}", none, false);
    check!("and a third, and an arrow", all_right() && is_selected("nota 5") && titles("").len() == 5);
    check!("in the end all is in its place", ends() && is_selected("nota 5"));
    undo(false);
    check!(
        "command-Z brings the last one back, and makes room for it",
        glides() && all_right() && is_selected("nota 3")
    );
    undo(false);
    undo(false);
    check!("the others too, while it does", all_right() && is_selected("nota 1") && titles("").len() == 8);
    check!("and they stay", ends() && is_selected("nota 1"));
    delete();
    undo(false);
    check!("undone at once, it is as before", all_right() && is_selected("nota 1") && ends());
    delete();
    undo(true);
    check!("a key that repeats moves nothing slowly", all_right() && is_selected("nota 1") && ends());
    delete();
    ends();
    undo(true);
    check!("not even for a moment", !glides() && all_right());

    delete();
    app().with_panel(|p| p.click(3, none));
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    check!("a click in the middle uses the clip that will be there", {
        wait(mtm, &|| app().with_panel(|_| ()).is_none()) && pasted().as_deref() == Some("nota 4")
    });
    start(8);
    down();

    // Several, one under the other and apart.
    [1, 2, 5].iter().for_each(|r| _ = app().with_panel(|p| p.click(*r, command)));
    delete();
    check!("several clips go together", glides() && all_right() && titles("").len() == 5 && selected().is_none());
    undo(false);
    check!("and come back together, still chosen", {
        titles("").len() == 8 && app().with_panel(|p| p.chosen().len()) == Some(3)
    });
    press(mtm, 53, "\u{1b}", none);
    check!("in their places", ends());

    // What is done to the list as a whole does not wait either.
    down();
    delete();
    app().with_panel(|p| p.type_text("nota 5"));
    check!(
        "a search in the middle shows its results",
        !glides() && right(&titles("nota 5"), true) && is_selected("nota 5")
    );
    app().with_panel(|p| p.type_text(""));
    check!("and the whole list comes back at once", !glides() && ends());
    down();
    delete();
    app().close_panel();
    spin(mtm, 0.3);
    check!("closing in the middle is as good as at the end", titles("").len() == 6);

    // Pinning, with a title that comes and goes. In a list that scrolls already: with scroll
    // bars that always show, one that comes makes it narrower, and the rows are there at once.
    start(20);
    (0..4).for_each(|_| down());
    spin(mtm, 0.3);
    pin();
    check!(
        "a pinned clip moves to its place",
        glides() && all_right() && is_selected("nota 4") && titles("")[0] == "nota 4"
    );
    pin();
    check!(
        "and turns back if it is unpinned on the way",
        all_right() && is_selected("nota 4") && titles("")[3] == "nota 4"
    );
    pin();
    check!("the first title takes less room than the others, also when it changes", ends());
    let says = || {
        let window = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView());
        window.map_or(Vec::new(), |v| find::<NSButton>(&v)).iter().map(|b| b.title().to_string()).collect::<Vec<_>>()
    };
    check!("the preview says how to unpin it", wait(mtm, &|| says().contains(&tr().unpin.to_string())));
    down();
    pin();
    press(mtm, 126, "\u{F700}", none);
    ends();

    // Changing their order.
    now(125, "\u{F701}", nudge, false);
    check!(
        "two pinned clips that change places cross",
        row_views().iter().filter(|r| on_its_way(r)).count() == 2 && all_right() && is_selected("nota 4")
    );
    now(126, "\u{F700}", nudge, false);
    check!("also halfway back", all_right() && titles("")[0] == "nota 4" && ends());
    now(125, "\u{F701}", nudge, true);
    check!("with a key that repeats they are there at once", !glides() && all_right() && titles("")[1] == "nota 4");
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    by_hand(|| {
        let hand = pull_row(mtm, 1, 12.0).expect("a drag");
        hand.over(down_row(2, 0.8));
        check!("and so they are when the mouse has carried one", hand.release() && !glides() && all_right());
    });
    let after: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    check!("in the other order", after[..2] == [ids[1], ids[0]]);

    // Far away.
    start(30);
    (0..25).for_each(|_| now(125, "\u{F701}", none, false));
    pin();
    check!(
        "a clip that goes out of sight does not fly there",
        !glides() && all_right() && is_selected("nota 25") && top() == 0.0
    );
    pin();
    check!("nor does it come back flying", !glides() && all_right() && is_selected("nota 25") && top() > 0.0);
    delete();
    app().with_panel(|p| p.select_first());
    undo(false);
    check!(
        "one that was deleted out there is only shown",
        !glides() && all_right() && is_selected("nota 25") && top() > 0.0
    );
    now(125, "\u{F701}", command, false);
    let bottom = top();
    delete();
    check!("at the end the list scrolls instead, at once", {
        !glides() && all_right() && is_selected("nota 29") && top() < bottom && {
            let there = top();
            spin(mtm, 0.2);
            top() == there
        }
    });

    // A clip that arrives.
    start(30);
    text("arriva");
    check!("with the list at the top, a new clip comes in from there", glides() && top() == 0.0 && all_right());
    check!("and nothing is selected", ends() && selected().is_none());
    let place = |title: &str| {
        let row =
            (0..list().numberOfRows()).filter(|r| is_clip(*r)).nth(titles("").iter().position(|t| t == title)?)?;
        Some(list().rectOfRow(row).origin.y - top())
    };
    scroll_to(200.0);
    let before = ["nota 7", "nota 10", "nota 13"].map(place);
    text("arriva ancora");
    check!(
        "further down, nothing moves",
        !glides() && ["nota 7", "nota 10", "nota 13"].map(place) == before && all_right()
    );
    check!("the new one is above", top() == 238.0 && titles("")[0] == "arriva ancora");
    text("nota 25");
    check!("copied again, one from below goes there too", {
        ["nota 7", "nota 10", "nota 13"].map(place) == before && titles("")[0] == "nota 25" && all_right()
    });
    text("nota 2");
    check!("and one from above moves nothing", ["nota 7", "nota 10", "nota 13"].map(place) == before && all_right());
    app().with_panel(|p| p.select_first());
    scroll_to(0.0);
    app().with_panel(|p| p.point_at_row(4));
    let (aimed, before) = (selected().expect("a clip"), top());
    let was = place(&aimed);
    text("sotto il mouse");
    check!("the clip under the mouse stays under it", {
        !glides() && place(&aimed) == was && is_selected(&aimed) && top() == before + 38.0 && all_right()
    });
    scroll_to(400.0);
    let there = top();
    text("lontano");
    check!("the list never goes back to a selected clip out of sight", top() == there + 38.0 && is_selected(&aimed));
    app().with_panel(|p| p.select_first());
    let count = |from: f64| (0..30).take_while(|r| list().rectOfRow(*r).max().y <= from).count();
    let last = count(scroll()[0].contentView().bounds().size.height);
    (2..last).for_each(|_| now(125, "\u{F701}", none, false));
    let (edge, was) = (selected().expect("a clip"), top());
    let where_it_was = place(&edge);
    text("in cima");
    check!("the last clip on show is not pushed out while it is selected", {
        was == 0.0 && place(&edge) == where_it_was && top() == 38.0 && is_selected(&edge)
    });
    app().with_panel(|p| p.select_first());
    text("nota 20");
    check!("one from out of sight comes like a new one", glides() && all_right() && top() == 0.0);
    check!("with its row up to date", ends());

    // A pinned clip on show stays at the top whatever arrives, and the pointer is on one that
    // is cut by the bottom of the list.
    start(30);
    down();
    pin();
    ends();
    let high = scroll()[0].contentView().bounds().size.height;
    let cut = (0..30).find(|r| list().rectOfRow(*r).max().y > high + 0.5).expect("a row that is cut");
    app().with_panel(|p| p.point_at_row(cut));
    let aimed = selected().expect("a clip");
    let was = place(&aimed);
    text("in mezzo");
    let under = list().rowAtPoint(NSPoint::new(60.0, was.unwrap_or_default() + 4.0 + top()));
    check!("a clip under the mouse that is only partly on show stays there", {
        was.is_some_and(|y| y < high) && place(&aimed) == was && list().selectedRow() == under && all_right()
    });

    // Something arrives while the last clip on show gets a name.
    start(30);
    let last = (0..30).take_while(|r| list().rectOfRow(*r).max().y <= high + 0.5).count() as isize - 1;
    (0..last).for_each(|_| now(125, "\u{F701}", none, false));
    let named = app().with_panel(|p| p.selected()).flatten().expect("a clip");
    let in_sight = || {
        let place = list().rectOfRow(list().selectedRow());
        place.origin.y >= top() - 0.5 && place.max().y <= top() + high + 0.5
    };
    now(15, "r", command, false);
    text("intanto");
    text("e ancora");
    write("Mio");
    press(mtm, 36, "\r", none);
    check!("a clip that has just got a name is on show", {
        app().with_panel(|p| p.selected()).flatten() == Some(named) && in_sight() && is_selected("Mio")
    });

    // Chosen with a click, one alone or with one that is pinned already.
    start(30);
    (0..25).for_each(|_| now(125, "\u{F701}", none, false));
    let row = list().selectedRow();
    press(mtm, 53, "\u{1b}", none);
    app().open_panel(false);
    scroll_to(list().rectOfRow(row).origin.y - 200.0);
    app().with_panel(|p| p.click(row, command));
    pin();
    check!("one clip chosen with a click does not fly out of sight", {
        !glides() && titles("")[0] == "nota 25" && in_sight() && app().with_panel(|p| p.chosen().len()) == Some(1)
    });
    let badges = || {
        let texts: Vec<_> = find::<NSTextField>(&list()).iter().map(|f| f.stringValue().to_string()).collect();
        texts.iter().filter(|t| *t == "1").count()
    };
    check!("and keeps its number", wait(mtm, &|| badges() == 1));
    press(mtm, 53, "\u{1b}", none);
    app().with_panel(|p| p.click(1, command));
    scroll_to(list().rectOfRow(row).origin.y - 200.0);
    app().with_panel(|p| p.click(row, command));
    pin();
    check!("nor does one of two, when the other is pinned already", !glides() && titles("")[1] == "nota 23");

    // With Increase Contrast, a block that loses the clip in the middle and gets it back.
    let less = increase_contrast(true);
    start(8);
    [2, 3, 4].iter().for_each(|r| _ = app().with_panel(|p| p.click(*r, command)));
    let middle = app().with_panel(|p| p.chosen()[1]).expect("three clips");
    // The rows that have an edge, and how far it goes on above and below them.
    let edges = || {
        let edge = |row: isize| {
            let cell = list().viewAtColumn_row_makeIfNecessary(0, row, false)?;
            let (all, edge) = (cell.bounds(), cell.subviews().firstObject()?);
            let beyond = (edge.frame().max().y - all.max().y, all.origin.y - edge.frame().origin.y);
            (is_clip(row) && !edge.isHidden()).then_some((row, beyond))
        };
        (0..list().numberOfRows()).filter_map(edge).collect::<Vec<_>>()
    };
    let block = [(2, (0.0, 14.0)), (3, (14.0, 14.0)), (4, (14.0, 0.0))];
    check!("three chosen clips have one edge", wait(mtm, &|| edges() == block));
    // The rows show in which order they were chosen, so `all_right` is not for them.
    let moves_to = |wanted: &[(isize, (f64, f64))]| {
        app().toggle_pin(&[middle]);
        // With scroll bars that always show, they may be there at once.
        wait(mtm, &|| !glides() && edges() == wanted)
    };
    let apart = [(1, (0.0, 0.0)), (4, (0.0, 14.0)), (5, (14.0, 0.0))];
    check!("without the one in the middle the edge closes around the others", moves_to(&apart));
    check!("and it opens again when that one comes back", moves_to(&block));
    app().close_panel();
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), less);

    // Few clips: the list has nowhere to scroll.
    start(3);
    app().with_panel(|p| p.point_at_row(2));
    text("quarto");
    check!(
        "with few clips all of them move, also under the mouse",
        glides() && all_right() && is_selected("nota 2") && ends()
    );
    text("nota 3");
    check!(
        "a clip that is copied again goes to the top",
        glides() && all_right() && titles("")[0] == "nota 3" && ends()
    );

    // The first preview.
    let window = || app().with_panel(|p| p.windows().1).flatten();
    let opacity = || window().map(|w| w.alphaValue());
    let until_there = || {
        (0..200).any(|_| {
            window().is_some() || {
                spin(mtm, 0.005);
                false
            }
        })
    };
    app().with_panel(|p| p.select_first());
    press(mtm, 53, "\u{1b}", none);
    start(3);
    now(125, "\u{F701}", none, false);
    until_there();
    let first = opacity();
    check!("the first preview fades in", first.is_some_and(|o| o < 1.0) && wait(mtm, &|| opacity() == Some(1.0)));
    now(125, "\u{F701}", none, false);
    let changed = wait(mtm, &|| {
        app().with_panel(|p| p.preview()).flatten().and_then(|p| p.clip())
            == app().with_panel(|p| p.selected()).flatten()
    });
    check!("the next ones are there at once", changed && opacity() == Some(1.0));
    app().close_panel();
    // Whatever these calls leave to be freed later has to go too, before looking.
    let (halfway, left) = autoreleasepool(|_| {
        app().open_panel(false);
        now(125, "\u{F701}", none, false);
        until_there();
        let w = window().expect("the preview");
        let halfway = w.alphaValue() < 1.0;
        app().close_panel();
        (halfway, Weak::from_retained(&w))
    });
    check!("closing in the middle of the fade leaves nothing", {
        halfway && wait(mtm, &|| autoreleasepool(|_| left.load().is_none()))
    });

    // Reduce Motion.
    reduce_motion(true);
    start(5);
    now(125, "\u{F701}", none, false);
    until_there();
    check!("with Reduce Motion the preview is there at once", opacity() == Some(1.0));
    delete();
    let still = !glides() && all_right();
    undo(false);
    let still = still && !glides() && all_right();
    pin();
    let still = still && !glides() && all_right();
    text("sesto");
    check!("and so are the rows", still && !glides() && all_right() && ends());
    // Clearing the history would leave the pinned ones to the next tests.
    start(0);
    app().close_panel();
    answer_setting(sel!(accessibilityDisplayShouldReduceMotion), real);
    MOTION.set(false);
    app().apply(Settings::default());
}

/// The panel with a clip of every kind, in rows of every height.
fn row_shots(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    app().store().clear().expect("cleared");
    every_kind(mtm, board);
    let before = app().settings();
    let panel = Arrangement { height: Some(900), ..Arrangement::default() };
    for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        for lines in Look::LINES {
            let look = Look { theme, tint: Tint::Blue, lines, ..Look::default() };
            app().apply(Settings { look, panel, ..before.clone() });
            app().open_panel(false);
            app().with_panel(|p| p.select_first());
            press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
            spin(mtm, 0.4);
            let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
            let path = dir.join(format!("panel-rows-{lines}-{name}.png"));
            check!(format!("screenshot: rows with {lines} lines, {name}"), shoot(&[window], &path));
            app().close_panel();
        }
    }
    app().apply(before);
}

// MARK: Colors

/// The colors on show in a view, and the views that show them.
fn swatches(view: &NSView) -> Vec<Retained<Tile>> {
    find::<Tile>(view).into_iter().filter(|s| !s.isHiddenOrHasHiddenAncestor()).collect()
}

/// A color that may let through part of the one behind it.
fn blend(color: &NSColor, over: [i32; 3]) -> Option<[i32; 3]> {
    let (own, part) = (parts(color)?, color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?.alphaComponent());
    Some([0, 1, 2].map(|i| (f64::from(own[i]) * part + f64::from(over[i]) * (1.0 - part)).round() as i32))
}

/// The edge of a view, as opaque as it is over a color.
fn edge(view: &NSView, over: [i32; 3]) -> Option<[i32; 3]> {
    view.displayIfNeeded();
    // SAFETY: a property of CALayer, with its type.
    let color: Option<&_> = unsafe { msg_send![&*view.layer()?, borderColor] };
    blend(&*NSColor::colorWithCGColor(color?)?, over)
}

/// How much two colors stand out from each other, from 1 to 21, as WCAG counts it.
fn contrast(a: [i32; 3], b: [i32; 3]) -> f64 {
    let light = |c: [i32; 3]| {
        let [r, g, b] = c.map(|n| {
            let n = f64::from(n) / 255.0;
            if n <= 0.04045 { n / 12.92 } else { ((n + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    light(a).max(light(b)) / light(a).min(light(b))
}

/// A clip that is the code of a color shows it.
fn colors(mtm: MainThreadMarker, board: &NSPasteboard) {
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    let open = || {
        app().close_panel();
        app().open_panel(false);
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        wait(mtm, &|| !clips(&page).is_empty());
        page
    };
    // What a row says, and the color next to it.
    let says = |c: &ClipCell| find::<NSTextField>(c)[0].stringValue().to_string();
    let color = |c: &ClipCell| swatches(c).first().map(|s| painted(s));
    let icon = |c: &ClipCell| find::<NSImageView>(c).iter().any(|i| !i.isHidden() && i.image().is_some());

    app().store().clear().expect("cleared");
    app().apply(usual.clone());
    ["123456", "facade", "Il colore #FF8800", "#1234"].iter().for_each(|s| text(s));
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/%23FF8800")]]);
    let page = open();
    check!("numbers, words and files are not colors", {
        let all = clips(&page);
        all.len() == 5 && all.iter().all(|c| color(c).is_none() && icon(c))
    });

    app().store().clear().expect("cleared");
    ["  #0af\n", "#FF8800"].iter().for_each(|s| text(s));
    let page = open();
    let all = clips(&page);
    check!("the code of a color shows it, in place of the icon", {
        let is = |c: &ClipCell, rgb| alike(color(c).flatten(), Some(rgb)) && !icon(c);
        all.len() == 2 && is(&all[0], [0xFF, 0x88, 0x00]) && is(&all[1], [0x00, 0xAA, 0xFF])
    });
    app().with_panel(|p| p.select_first());
    let shown = preview(mtm).and_then(|_| app().with_panel(|p| p.windows().1).flatten()?.contentView());
    check!("the preview shows it larger, with its code", {
        let large = shown.as_ref().and_then(|page| swatches(page).pop());
        large.is_some_and(|s| {
            let (large, small) = (s.frame().size, swatches(&all[0])[0].frame().size);
            alike(painted(&s), Some([0xFF, 0x88, 0x00])) && large.height > 2.0 * small.height
        }) && shown.is_some_and(|page| self::says(&page, "#FF8800"))
    });

    // Rows are used again for other clips.
    app().store().clear().expect("cleared");
    for i in 0..60 {
        text(&if i % 2 == 0 { format!("#{:06X}", i * 0x04_03_02) } else { format!("nota {i}") });
    }
    let page = open();
    let mut seen = std::collections::HashSet::new();
    let mut right = true;
    let mut look = || {
        spin(mtm, 0.05);
        for c in clips(&page) {
            let title = says(&c);
            let own = u32::from_str_radix(title.trim_start_matches('#'), 16).ok().filter(|_| title.starts_with('#'));
            let own = own.map(|n| [n >> 16, n >> 8, n].map(|b| (b & 0xFF) as i32));
            right &= icon(&c) == own.is_none() && color(&c).is_some() == own.is_some();
            right &= own.is_none() || alike(color(&c).flatten(), own);
            seen.insert(title);
        }
    };
    look();
    for (code, key) in [(121, "\u{F72D}"), (116, "\u{F72C}")] {
        for _ in 0..8 {
            press(mtm, code, key, NSEventModifierFlags::empty());
            look();
        }
    }
    for q in ["nota", "#", ""] {
        app().with_panel(|p| p.type_text(q));
        look();
    }
    check!(format!("each of {} rows has its own color, or none", seen.len()), right && seen.len() == 60);

    // Over a selection of the same color, and where the usual suspects disappear.
    let suspects = ["#FFFFFF", "#000000", "#FFFFFF00"];
    let (mut lost, mut opaque) = (Vec::new(), true);
    for theme in [Theme::Light, Theme::Dark] {
        for tint in Tint::ALL {
            app().store().clear().expect("cleared");
            app().apply(Settings { look: Look { theme, tint, ..Look::default() }, ..usual.clone() });
            let same = selection(mtm, tint).expect("a color");
            text(&format!("#{:02X}{:02X}{:02X}", same[0], same[1], same[2]));
            suspects.iter().for_each(|s| text(s));
            let page = open();
            for _ in 0..4 {
                press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
                for c in clips(&page) {
                    let selected = c.backgroundStyle() == NSBackgroundStyle::Emphasized;
                    // About as light and as dark as the glass of the panel gets.
                    let glass = if theme == Theme::Light { [225; 3] } else { [60; 3] };
                    let back = if selected { painted(&c).unwrap_or(same) } else { glass };
                    let swatch = &swatches(&c)[0];
                    let enough = edge(swatch, back).is_some_and(|e| contrast(e, back) >= 1.5);
                    if !enough {
                        lost.push(format!("{} on {tint:?}, {theme:?}, selected: {selected}", says(&c)));
                    }
                    // What is behind a transparent one is not the panel.
                    opaque &= (says(&c) == "#FFFFFF00") == is_pattern(swatch);
                }
            }
        }
    }
    check!("every color stands out, on every selection, in light and dark", lost.is_empty());
    lost.iter().for_each(|l| println!("     {l}"));
    check!("squares show through the transparent ones only", opaque);
    app().close_panel();
    app().apply(Settings::default());
}

fn is_pattern(view: &NSView) -> bool {
    // SAFETY: a property of CALayer, with its type.
    let color: Option<&_> = view.layer().and_then(|l| unsafe { msg_send![&*l, backgroundColor] });
    color.and_then(NSColor::colorWithCGColor).is_some_and(|c| c.r#type() == NSColorType::Pattern)
}

/// The panel with a few colors, and those that are hard to see.
fn color_shots(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    app().store().clear().expect("cleared");
    let text = |from: &str, s: &str| copy(mtm, board, from, &[&[(uti::TEXT, s.as_bytes())]]);
    text("Mail", "Lunch on Thursday at 12:30, usual place?");
    ["#000000", "#FFFFFF", "#00000000", "#0A84FF80"].iter().for_each(|c| text("Safari", c));
    text("Notes", "The new orange is #FF8800");
    ["#34C759", "#F80", "#FF8800CC", "#FF8800"].iter().for_each(|c| text("Notes", c));
    let before = app().settings();
    for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        for (size, lines) in [("", 2), ("-compact", 1)] {
            let look = Look { theme, tint: Tint::Blue, lines, ..Look::default() };
            app().apply(Settings { look, ..before.clone() });
            app().open_panel(false);
            // After the pinned text and an opaque color.
            (0..3).for_each(|_| press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty()));
            let open = preview(mtm).is_some();
            spin(mtm, 0.3);
            if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
                let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
                let path = dir.join(format!("panel-colors{size}-{name}.png"));
                check!(format!("screenshot: colors{size}, {name}"), open && shoot(&windows, &path));
            }
            app().close_panel();
        }
    }
    app().apply(before);
}

// MARK: Words of a search

/// The colors behind the words found in a clip, from left to right and from the top.
fn marks(clip: &ClipCell) -> Vec<Retained<NSView>> {
    clip.subviews().iter().filter_map(|v| v.downcast::<Flipped>().ok()).flat_map(|v| v.subviews()).collect()
}

fn marking(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    let hidden = format!("{} infine una nota", "Un testo molto lungo. ".repeat(6));
    for s in [hidden.as_str(), "👋 Perché, NOTA e perche\u{301} nota!", "nota"] {
        copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    }
    let shown = || {
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        spin(mtm, 0.05);
        clips(&page)
    };
    let title = |c: &ClipCell| c.subviews().iter().find_map(|v| v.downcast::<NSTextField>().ok()).expect("a title");
    // From the last copy to the first.
    let count = |search: &str| {
        app().with_panel(|p| p.type_text(search));
        shown().iter().map(|c| marks(c).len()).collect::<Vec<_>>()
    };

    app().apply(usual.clone());
    app().open_panel(false);
    check!("nothing is marked before a search", count("") == [0, 0, 0]);
    check!("a word is marked every time, unless it is cut", count("nota") == [1, 2, 0]);
    check!("without looking at case and accents", count("PERCHE") == [2]);
    check!("so are several words", count("perche nota") == [4]);
    check!("but not the filters", count("app:notes type:text") == [0, 0, 0]);
    check!("an emptied search leaves no marks", count("nota").len() == 3 && count("") == [0, 0, 0]);
    app().close_panel();

    let mut wrong = Vec::new();
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            app().apply(Settings { look: Look { lines, text_size, ..Look::default() }, ..usual.clone() });
            app().open_panel(false);
            app().with_panel(|p| p.type_text("nota perche"));
            let clip = shown().remove(0);
            let title = title(&clip);
            let width = |s: &str| {
                let l = views::label(mtm, s, 0.0, &NSColor::labelColor());
                l.setFont(title.font().as_deref());
                // Without the margins of a label.
                l.sizeThatFits(NSSize::new(10_000.0, 100.0)).width - 4.0
            };
            let text = title.stringValue().to_string();
            for (mark, word) in marks(&clip).iter().zip(["Perché", "NOTA", "perche\u{301}", "nota"]) {
                let (at, before) = (mark.frame(), text.split_once(word).expect("in the title").0);
                // On the second line there is no telling what is before it.
                let far = at.origin.y < 5.0 && (at.origin.x - 1.0 - width(before)).abs() > 2.0;
                if far || (at.size.width - 2.0 - width(word)).abs() > 2.0 || !inside(at, title.bounds()) {
                    wrong.push(format!("{word}, {lines} lines at {text_size}%: {at:?}"));
                }
            }
            app().close_panel();
        }
    }
    check!("marks are behind their words, with every size", wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));

    for tint in [Tint::Green, Tint::Yellow] {
        app().apply(Settings { look: Look { theme: Theme::Light, tint, ..Look::default() }, ..usual.clone() });
        app().open_panel(false);
        app().with_panel(|p| p.type_text("nota"));
        let selected = Some(if tint == Tint::Yellow { [255; 3] } else { [0; 3] });
        let others = selection(mtm, tint);
        let are = |colors: [_; 2]| {
            let same = |(c, color): (&Retained<ClipCell>, _)| marks(c).iter().all(|m| alike(painted(m), color));
            wait(mtm, &|| shown().iter().zip(colors).all(same))
        };
        let before = are([selected, others]);
        press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
        check!(format!("marks change color with the selection, {tint:?}"), before && are([others, selected]));
        app().close_panel();
    }
    app().apply(Settings::default());
}

// MARK: Buttons in the footer

/// The mouse enters or leaves a button. The real pointer stays where it is.
fn point(b: &IconButton, inside: bool) {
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

/// How opaque the background of a button and the whole of it are, in hundredths.
fn look(b: &IconButton) -> (i64, i64) {
    let layer = b.layer().expect("a layer");
    // SAFETY: a property of CALayer, with its type. These buttons always have a color.
    let back = unsafe { msg_send![&*layer, backgroundColor] };
    let back = NSColor::colorWithCGColor(back).map_or(0.0, |c| c.alphaComponent());
    let hundredths = |part: f64| (part * 100.0).round() as i64;
    (hundredths(back), hundredths(b.alphaValue()))
}

/// Whether a button is on its way to that look. How the fade goes on is up to
/// macOS, which is in no hurry with windows that no one sees.
fn fading(b: &NSView) -> bool {
    let layer = b.layer().expect("a layer");
    // SAFETY: a method of CALayer, with its type.
    let fades: Option<Retained<NSArray<NSString>>> = unsafe { msg_send![&*layer, animationKeys] };
    fades.is_some_and(|f| !f.is_empty())
}

/// Answers for the setting of macOS, which is the same for the whole Mac and not
/// ours to change. Gives back the answer it replaces.
fn answer_setting(setting: Sel, answer: Imp) -> Imp {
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

fn reduce_motion(on: bool) -> Imp {
    turn(sel!(accessibilityDisplayShouldReduceMotion), on)
}

fn increase_contrast(on: bool) -> Imp {
    turn(sel!(accessibilityDisplayShouldIncreaseContrast), on)
}

fn buttons(mtm: MainThreadMarker) {
    let real = reduce_motion(false);
    // Somewhere else than usual, so that all three are there.
    let panel = Arrangement { spot: Some((50_000, 100_000)), ..Arrangement::default() };
    app().apply(Settings { panel, ..Settings::default() });
    app().open_panel(false);
    spin(mtm, 0.1);
    let all = app().with_panel(|p| p.footer_buttons()).expect("the panel is open");
    let [gear, pause_button, reset] = &all[..] else { panic!("three buttons") };
    let rest = look(gear);
    let frames: Vec<NSRect> = all.iter().map(|b| b.frame()).collect();
    check!("three buttons in the footer, in a row", {
        let alike = |f: &NSRect| f.size == frames[0].size && f.origin.y == frames[0].origin.y;
        frames.iter().all(alike) && frames[0].origin.x - frames[1].origin.x == frames[1].origin.x - frames[2].origin.x
    });
    check!("all quiet at rest", rest.0 == 0 && all.iter().all(|b| look(b) == rest));
    let listens = |b: &IconButton| {
        let wanted = NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::MouseEnteredAndExited;
        b.trackingAreas().iter().any(|a| {
            let mine = a.owner().is_some_and(|o| std::ptr::eq(&raw const *o, (&raw const *b).cast()));
            mine && a.options().contains(wanted)
        })
    };
    check!("they hear the mouse while another app is active", all.iter().all(|b| listens(b)));

    for (b, name) in [(gear, "settings"), (pause_button, "pause"), (reset, "reset")] {
        point(b, true);
        let lit = look(b);
        check!(format!("{name} fades in under the mouse"), lit.0 > rest.0 && lit.1 > rest.1 && fading(b));
        check!("and only that one", all.iter().filter(|o| look(o) != rest).count() == 1);
        b.highlight(true);
        check!("more when pressed, and at once", look(b).0 > lit.0 && !fading(b));
        b.highlight(false);
        check!("then as before", look(b) == lit && fading(b));
        point(b, false);
        check!("and it fades out with the mouse", look(b) == rest && fading(b));
    }

    // Real clicks, and one that changes its mind.
    let click = |b: &IconButton, slip: f64| {
        hold(mtm, b.frame().mid(), NSSize::new(slip, 0.0));
        spin(mtm, 0.2);
    };
    click(reset, -200.0);
    check!("letting go elsewhere does nothing", !reset.isHidden() && look(reset) == rest);
    // Its menu would show up on the screen: the tests of the pause choose from it.
    // SAFETY: the constant is AppKit's own.
    let menu = |b: &IconButton| b.accessibilityRole().is_some_and(|r| *r == *unsafe { NSAccessibilityMenuButtonRole });
    check!("the pause says it opens a menu", menu(pause_button));
    pause(true);
    let on = look(pause_button);
    let colored = pause_button.contentTintColor() != gear.contentTintColor();
    check!("a pause shows without the mouse", on.1 > rest.1 && colored);
    point(pause_button, true);
    check!("and still lights up under it", look(pause_button).0 > on.0);
    point(pause_button, false);
    check!("then it has no menu", !menu(pause_button));
    click(pause_button, 0.0);
    check!("and a click resumes", !app().paused() && look(pause_button) == rest);

    reduce_motion(true);
    point(gear, true);
    let still = look(gear);
    check!("with Reduce Motion it lights up at once", still.0 > rest.0 && still.1 > rest.1 && !fading(gear));
    point(gear, false);
    check!("and goes out at once", look(gear) == rest && !fading(gear));

    // It goes away under the mouse, which will not be there when it comes back.
    point(reset, true);
    // SAFETY: a click with no sender is allowed.
    unsafe { reset.performClick(None) };
    spin(mtm, 0.1);
    check!("the reset button goes away unlit", reset.isHidden() && look(reset) == rest);
    app().close_panel();
    app().apply(Settings::default());
    answer_setting(sel!(accessibilityDisplayShouldReduceMotion), real);
}

// MARK: VoiceOver

/// What VoiceOver would be asked to say. It stays off, and nothing is sent to it.
fn speaking(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let none = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let t = tr();
    let down = || press(mtm, 125, "\u{F701}", none);
    let write = |s: &str| app().with_panel(|p| p.type_text(s));
    // Everything said by now, or in the pause after typing.
    let said = |what: &[&str]| {
        let heard = heard::take();
        let same = heard == what;
        if !same {
            println!("     heard {heard:?}, not {what:?}");
        }
        same
    };
    let pause = || spin(mtm, voice::PAUSE + 0.3);
    let found = |n: u64| (t.found)(n);

    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    // Past the pasteboard, which only knows the present.
    let at = system::day_start(system::now(), 1) + 60_000;
    let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: "Nota di ieri".into() }];
    let old = Capture { reps, app_name: Some("Mail".into()), ..Capture::default() };
    let (old, kind) = old.normalize().expect("a clip");
    let mut store = Store::open(&dir.join("history.sqlite")).expect("the history");
    store.insert(&old, kind, None, at).expect("stored");
    drop(store);
    let png = painting(300, 200, 5, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), (uti::CHROMIUM_SOURCE, b"https://www.example.com/foto")]]);
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/uno.pdf")]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"https://example.com/pagina")]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Prima nota")]]);
    let note = format!("{}, Prima nota, Notes, {}", t.text, t.now);
    let link = format!("{}, example.com/pagina, Safari, {}", t.link, t.now);
    let file = format!("{}, uno.pdf, Finder, {}", t.file, t.now);

    app().open_panel(false);
    down();
    write("nota");
    press(mtm, 48, "\t", none);
    press(mtm, 35, "p", command);
    press(mtm, 35, "p", command);
    check!("with VoiceOver off there is nothing to say", !voice::on() && heard::take().is_empty());
    app().close_panel();
    spin(mtm, 0.05);

    // As in everyday use: the panel opens over another app, which stays in front and
    // keeps its menus. `isActive` cannot tell: it is true for whoever has the keyboard.
    let ns = NSApplication::sharedApplication(mtm);
    let shared = NSWorkspace::sharedWorkspace();
    let front = || [shared.frontmostApplication(), shared.menuBarOwningApplication()];
    let ours = |a: &Retained<NSRunningApplication>| a.processIdentifier() == std::process::id() as i32;
    let behind = || front().iter().all(|a| a.as_ref().is_some_and(|a| !ours(a)));
    let name = || {
        let name = |a: Option<Retained<NSRunningApplication>>| a.and_then(|a| a.localizedName());
        front().map(|a| name(a).map_or("nobody".into(), |n| n.to_string())).join(", menus of ")
    };
    if !HIDDEN.with(Cell::get) {
        println!("     in front after the other tests: {}", name());
        let finder = NSRunningApplication::runningApplicationsWithBundleIdentifier(ns_string!("com.apple.finder"));
        if let Some(finder) = finder.firstObject().filter(|_| !behind()) {
            ns.yieldActivationToApplication(&finder);
            finder.activateWithOptions(NSApplicationActivationOptions::empty());
        }
        let there = wait(mtm, &behind);
        check!(format!("another app is in front: {}", name()), there);
    }
    heard::listen(true);
    app().open_panel(false);
    pause();
    check!("opening the panel is left to VoiceOver", said(&[]));
    if HIDDEN.with(Cell::get) {
        println!("skip: hidden windows never take the keyboard, so they are not the ones that speak");
    } else {
        let panel = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let speaks = std::ptr::eq(Retained::as_ptr(&voice::speaker()).cast(), Retained::as_ptr(&panel));
        check!("the panel is the one that speaks", speaks);
        check!(format!("and the other app stays in front: {}", name()), behind());
    }
    down();
    check!("down reads the clip", said(&[&note]));
    down();
    check!("a link is read without its scheme", said(&[&link]));
    down();
    check!("a file has its name", said(&[&file]));
    down();
    check!("a picture has its size and the site", {
        said(&[&format!("{} 300 × 200, Safari, example.com, {}", t.image, t.now)])
    });
    down();
    let time = views::when(at, system::now());
    check!("yesterday is said", said(&[&format!("{}, Nota di ieri, Mail, {} {time}", t.text, t.yesterday)]));
    press(mtm, 126, "\u{F700}", command);
    check!("command-up reads the first one", said(&[&note]));
    app().with_panel(|p| p.point_at_row(2));
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Seconda nota")]]);
    pause();
    check!("the mouse and new copies say nothing", said(&[]));
    let long = "parola ".repeat(60);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, long.as_bytes())]]);
    app().with_panel(|p| p.select_first());
    down();
    press(mtm, 126, "\u{F700}", none);
    let heard = heard::take();
    let short = heard.last().is_some_and(|s| s.chars().count() < 130 && s.contains("…, Notes"));
    check!("a long text is cut, and the rest is still heard", short);
    press(mtm, 51, "\u{7f}", command);
    heard::take();

    // Searching.
    // A slow Mac may take longer than the pause from one letter to the next: then
    // again, and at last with no time in between.
    let typed = (0..4).any(|time| {
        write("");
        pause();
        heard::take();
        ["n", "no", "not", "nota"].iter().all(|s| {
            let start = std::time::Instant::now();
            write(s);
            if time < 3 {
                spin(mtm, 0.1);
            }
            start.elapsed().as_secs_f64() < voice::PAUSE
        })
    });
    check!("typing is not talked over", typed && said(&[]));
    pause();
    let second = format!("{}, Seconda nota, Notes, {}", t.text, t.now);
    check!("then one hears how many clips, and the first", said(&[&format!("{}. {second}", found(3))]));
    write("nota s");
    write("niente di simile");
    pause();
    check!("or that there are none", said(&[t.no_results]));
    write("prima");
    write("nota");
    down();
    pause();
    check!("moving comes before the results", said(&[&note]));
    write("nota");
    press(mtm, 53, "\u{1b}", none);
    pause();
    check!("clearing the search says how many there are", said(&[&found(6)]));

    press(mtm, 48, "\t", none);
    pause();
    check!("a filter says its name and what it has", said(&[&format!("{}, {}", t.text, found(3))]));
    app().with_panel(|p| p.set_filter(3));
    check!("also when it is empty or has one", said(&[&format!("{}, {}", t.links, found(1))]));
    app().with_panel(|p| p.set_filter(0));
    heard::take();

    // Doing something.
    down();
    heard::take();
    press(mtm, 35, "p", command);
    check!("pinning is said", said(&[t.did_pin]));
    press(mtm, 126, "\u{F700}", command);
    check!("and then the clip says it", said(&[&format!("{second}, {}", t.is_pinned)]));
    press(mtm, 35, "p", command);
    check!("so is unpinning", said(&[t.did_unpin]));
    press(mtm, 51, "\u{7f}", command);
    let deleted = format!("{}. {}. {note}", t.did_delete, t.undo_hint);
    check!("deleting is said, with how to undo it and the clip that comes next", said(&[&deleted]));
    press(mtm, 6, "z", command);
    check!("undoing it is said, with the clip", said(&[&format!("{}. {second}", t.did_restore)]));
    press(mtm, 51, "\u{7f}", command);
    heard::take();
    press(mtm, 8, "c", command);
    spin(mtm, 0.05);
    check!("copying is said", said(&[t.did_copy]) && app().with_panel(|_| ()).is_none());
    app().apply(Settings { paste_directly: true, ..app().settings() });
    app().open_panel(false);
    press(mtm, 36, "\r", none);
    check!("and so is pasting", wait(mtm, &|| !app().is_pasting()) && said(&[t.did_paste]));
    app().open_panel(false);
    press(mtm, 36, "\r", NSEventModifierFlags::Command);
    spin(mtm, 0.05);
    check!("which is not the same as copying", said(&[t.did_copy]));
    app().use_clip(i64::MAX, false, false);
    check!("a clip that is gone says nothing", said(&[]));

    app().store().clear().expect("cleared");
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"ultima")]]);
    app().open_panel(false);
    down();
    heard::take();
    press(mtm, 51, "\u{7f}", command);
    check!("after the last clip, the list is empty", {
        said(&[&format!("{}. {}. {}", t.did_delete, t.undo_hint, t.nothing_yet)])
    });
    app().close_panel();
    spin(mtm, 0.05);

    // Several clips, their order and a name.
    app().apply(Settings::default());
    for text in ["tre", "due", "uno"] {
        copy(mtm, board, "Notes", &[&[(uti::TEXT, text.as_bytes())]]);
    }
    let read = |s: &str| format!("{}, {s}, Notes, {}", t.text, t.now);
    app().open_panel(false);
    down();
    heard::take();
    press(mtm, 125, "\u{F701}", NSEventModifierFlags::Shift);
    check!("a clip that joins the others is read, with how many they are", {
        said(&[&format!("{}. {}", found(2), read("due"))])
    });
    press(mtm, 51, "\u{7f}", command);
    check!("deleting them says how many they are", {
        said(&[&format!("{}, {}. {}. {}", t.did_delete, found(2), t.undo_hint, found(1))])
    });
    press(mtm, 6, "z", command);
    check!("and so does having them back", said(&[&format!("{}, {}", t.did_restore, found(2))]));
    press(mtm, 35, "p", command);
    check!("pinning them is said once, with how many they are", said(&[&format!("{}, {}", t.did_pin, found(2))]));
    press(mtm, 53, "\u{1b}", none);
    app().with_panel(|p| p.select_first());
    press(mtm, 125, "\u{F701}", NSEventModifierFlags::Option | command);
    check!("moving a pinned clip says its new place", said(&[&format!("2. {}, {}", read("uno"), t.is_pinned)]));
    press(mtm, 15, "r", command);
    self::write("Primo");
    press(mtm, 36, "\r", none);
    check!("a new name is read", said(&[&format!("{}, {}", read("Primo"), t.is_pinned)]));
    app().close_panel();
    spin(mtm, 0.05);
    app().press_shortcut();
    app().press_shortcut();
    check!("so is the clip chosen by holding the shortcut", said(&[&read("tre")]));
    app().close_panel();
    spin(mtm, 0.05);
    heard::listen(false);
    // Emptying the history would leave the pinned ones to the next tests.
    let all = app().store().rows(&Query::default(), None).expect("rows");
    app().delete(&all.iter().map(|r| r.id).collect::<Vec<_>>());
    app().apply(Settings::default());
}

/// Asks what VoiceOver asks when it goes through a window: first the parts of the
/// list as macOS makes them, then ours.
fn asked(of: &AnyObject, what: &str) -> Option<Retained<AnyObject>> {
    // SAFETY: every accessible object of AppKit answers to it.
    unsafe { msg_send![of, accessibilityAttributeValue: &*NSString::from_str(what)] }
}

fn asked_all(of: &AnyObject, what: &str) -> Vec<Retained<AnyObject>> {
    let list = asked(of, what).and_then(|l| l.downcast::<NSArray>().ok());
    list.map(|l| l.iter().collect()).unwrap_or_default()
}

/// The list as VoiceOver goes through it, one row at a time.
fn exploring(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(300, 200, 6, NSBitmapImageFileType::PNG))]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"https://example.com/pagina")]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"Prima nota")]]);
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    app().toggle_pin(&[ids[2]]);
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    app().open_panel(false);
    wait(mtm, &|| clips(&page()).len() == 3);

    let table = find::<NSTableView>(&page()).remove(0);
    check!("the list has a name", table.accessibilityLabel().is_some_and(|l| l.to_string() == tr().history));
    let cells: Vec<_> = asked_all(&table, "AXRows").iter().flat_map(|r| asked_all(r, "AXChildren")).collect();
    let label =
        |c: &AnyObject| asked(c, "AXDescription").map(|l| l.downcast::<NSString>().expect("a text").to_string());
    let labels: Vec<_> = cells.iter().filter_map(|c| label(c)).collect();
    let wanted = [ids[2], ids[0], ids[1]].into_iter().filter_map(voice::describe);
    let wanted: Vec<_> = wanted.enumerate().map(|(n, clip)| format!("{clip}, ⌘{}", n + 1)).collect();
    let pinned = labels[1].contains(tr().is_pinned);
    check!("each clip is one stop, which says what it is and its keys", labels[1..] == wanted && pinned);
    let inside = cells.iter().filter(|c| label(c).is_some()).map(|c| asked_all(c, "AXChildren").len());
    check!("with nothing else inside", inside.sum::<usize>() == 0);
    // The title of the pinned clips is a button: it can hide them.
    check!(
        "so is the title that folds",
        labels[0] == format!("{}, {}, {}", tr().pinned, (tr().found)(1), tr().is_open)
    );
    let titles = cells.iter().filter(|c| label(c).is_none()).flat_map(|c| asked_all(c, "AXChildren"));
    let titles: Vec<_> = titles.filter_map(|t| asked(&t, "AXValue")?.downcast::<NSString>().ok()).collect();
    let titles: Vec<_> = titles.iter().map(|t| t.to_string()).collect();
    check!("and the other sections are there too", titles == [tr().today]);

    let actions = |id: i64| app().with_panel(|p| p.spoken_actions(id)).expect("the panel is open");
    let offered = |id: i64| actions(id).iter().map(|a| a.name().to_string()).collect::<Vec<_>>();
    let never = (tr().never_save_from)("Safari");
    check!("a picture offers what its menu has", {
        offered(ids[2]) == [tr().copy, tr().unpin, tr().rename, tr().save_image, tr().share, &never, tr().delete]
    });
    check!("and so does a link", {
        let all = [tr().copy, tr().edit, tr().pin, tr().rename, tr().open_page, tr().share];
        offered(ids[1]) == [&all[..], &[&never, tr().delete]].concat()
    });
    let run = |id: i64, name: &str| {
        let action = actions(id).iter().find(|a| a.name().to_string() == name).expect("the action");
        // SAFETY: the block is alive as long as its action.
        unsafe { &*action.handler() }.call(()).as_bool()
    };
    if HIDDEN.with(Cell::get) {
        println!("skip: the menu would show up on this screen");
    } else {
        // Both ways in: as a key, and as macOS asks for it since version 15.
        let enter = || press(mtm, 36, "\r", NSEventModifierFlags::Control);
        let asks = || {
            let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
            let field = window.firstResponder().expect("the search field");
            // SAFETY: a method of every responder where it exists, and the event is not used.
            unsafe { msg_send![&field, contextMenuKeyDown: &*NSEvent::new()] }
        };
        // The link is the last one.
        app().with_panel(|p| p.step(-1));
        let wanted = offered(ids[1]);
        check!("control-return opens the menu of the clip", menu_opened_by(&enter) == wanted);
        if available!(macos = 15.0) {
            check!("and so do the keys chosen for macOS", menu_opened_by(&asks) == wanted);
        }
    }
    heard::listen(true);
    let pinned = || app().store().clip(ids[1]).expect("clip").expect("exists").pinned;
    let pins = run(ids[1], tr().pin) && wait(mtm, &pinned) && heard::take() == [tr().did_pin];
    check!("an action works on its own row, whatever is selected", pins);
    check!("which becomes the selected one", app().with_panel(|p| p.selected()).flatten() == Some(ids[1]));
    let gone = actions(ids[0]).iter().next().expect("an action");
    check!("deleting works too", run(ids[0], tr().delete) && wait(mtm, &|| titles_of(&ids) == 2));
    // SAFETY: as above.
    check!("a row that is gone does nothing", !unsafe { &*gone.handler() }.call(()).as_bool());
    heard::take();

    // The same as a click.
    let row =
        clips(&page()).into_iter().find(|c| c.accessibilityLabel().is_some_and(|l| l.to_string().contains("pagina")));
    check!("a press is accepted", row.is_some_and(|r| r.accessibilityPerformPress()));
    let closed = wait(mtm, &|| app().with_panel(|_| ()).is_none());
    let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    let copied = text.as_deref() == Some("https://example.com/pagina") && heard::take() == [tr().did_copy];
    check!("and uses the clip", copied && closed);
    heard::listen(false);

    // The filters are one choice out of five.
    app().open_panel(false);
    app().with_panel(|p| p.set_filter(2));
    // SAFETY: the constants are AppKit's own.
    let (one, group) = unsafe { (NSAccessibilityRadioButtonRole, NSAccessibilityRadioGroupRole) };
    let all = page().subviews();
    let group = all.iter().find(|v| v.accessibilityRole().is_some_and(|r| *r == *group)).expect("the filters");
    check!("the filters have a name", group.accessibilityLabel().is_some_and(|l| l.to_string() == tr().filter));
    let filters = find::<NSButton>(&group);
    let role = filters.iter().all(|b| b.accessibilityRole().is_some_and(|r| *r == *one));
    let on: Vec<_> = filters.iter().map(|b| b.state() == NSControlStateValueOn).collect();
    check!("and one of them is on", role && on == [false, false, true, false, false]);
    app().close_panel();
    spin(mtm, 0.05);
    app().apply(Settings::default());
}

/// What can be seen and would not be heard: how often a clip was copied, its keys, the end
/// of a pause, a name, an empty panel, and what an action was about.
fn telling(mtm: MainThreadMarker, board: &NSPasteboard) {
    let none = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let t = tr();
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let down = || press(mtm, 125, "\u{F701}", none);
    let open = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let said = |what: &[&str]| {
        let heard = heard::take();
        if heard != what {
            println!("     heard {heard:?}, not {what:?}");
        }
        heard == what
    };
    // What comes after a pause, on a slow Mac too, and nothing after it.
    let then_said = |what: &str| {
        let heard = RefCell::new(Vec::new());
        wait(mtm, &|| {
            heard.borrow_mut().extend(heard::take());
            !heard.borrow().is_empty()
        });
        spin(mtm, voice::PAUSE + 0.3);
        heard.borrow_mut().extend(heard::take());
        let heard = heard.into_inner();
        if heard != [what] {
            println!("     heard {heard:?}, not {what:?}");
        }
        heard == [what]
    };
    app().close_panel();
    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    heard::listen(true);

    // An empty panel.
    open();
    let begin = (t.then_press)(&system::describe(app().settings().hotkey));
    check!("an empty panel says how to begin", then_said(&format!("{}. {begin}", t.nothing_yet)));
    app().pause_menu().performActionForItemAtIndex(4);
    check!("a pause is said when it begins", said(&[t.paused]));
    open();
    check!("and by the empty panel", then_said(t.paused));

    // Something else in the moment before it is read. The time starts before the opening:
    // on a slow Mac that moment may be over, and then it is tried again.
    let before_it = |act: &dyn Fn()| {
        (0..5).any(|_| {
            app().close_panel();
            app().pause_until(0);
            app().store().clear().expect("cleared");
            spin(mtm, 0.05);
            heard::take();
            let start = std::time::Instant::now();
            app().open_panel(false);
            act();
            start.elapsed().as_secs_f64() < voice::PAUSE
        })
    };
    let quick = before_it(&|| app().pause_menu().performActionForItemAtIndex(4));
    check!("a pause that begins right after the panel opens is said once", quick && then_said(t.paused));
    let quick = before_it(&|| text("subito"));
    spin(mtm, voice::PAUSE + 0.3);
    check!("a first copy says nothing", quick && said(&[]));
    let quick = before_it(&|| _ = app().with_panel(|p| p.type_text("zzz")));
    check!("a search says only what it finds", quick && then_said(t.no_results));
    app().close_panel();
    app().store().clear().expect("cleared");
    spin(mtm, 0.05);
    app().open_panel(false);
    pause(true);
    heard::take();

    // The end of a pause.
    app().icon_menu().performActionForItemAtIndex(2);
    check!("and when somebody ends it", !app().paused() && said(&[t.did_resume]));
    app().close_panel();
    app().pause_until(0);
    app().resume_if_due();
    check!("with no pause nothing ends", said(&[]));
    app().pause_until(system::now() + 60_000);
    heard::take();
    app().resume_if_due();
    check!("nor before its time", app().paused() && said(&[]));
    app().apply(Settings { paused_until: system::now(), ..app().settings() });
    app().resume_if_due();
    app().resume_if_due();
    check!("its end is said once when the time is up", !app().paused() && said(&[t.did_resume]));
    app().pause_menu().performActionForItemAtIndex(0);
    check!("a pause for one copy is said", said(&[t.paused_for_next_copy]));
    text("segreto");
    check!("and its end, after that copy", !app().paused() && said(&[t.did_resume]));
    text("uno");
    check!("the copies after it say nothing", said(&[]) && titles("") == ["uno"]);

    // How many times, and the keys.
    ["due", "uno"].into_iter().for_each(text);
    let read = |s: &str| format!("{}, {s}, Notes, {}", t.text, t.now);
    let twice = format!("{}, {}", read("uno"), (t.copied_times)(2));
    open();
    down();
    check!("the arrows say how many times a clip was copied, and not its keys", said(&[&twice]));
    press(mtm, 35, "p", command);
    heard::take();
    (3..=10).for_each(|n| text(&format!("nota {n}")));
    wait(mtm, &|| clips(&page()).len() == 10);
    let table = find::<NSTableView>(&page()).remove(0);
    let label = |row: isize| {
        let cell = table.viewAtColumn_row_makeIfNecessary(0, row, true)?;
        Some(heard::fresh(cell.accessibilityLabel()?.to_string()))
    };
    let labels: Vec<_> = (0..table.numberOfRows()).filter_map(label).filter(|l| l.contains("Notes")).collect();
    let keys = |n: usize, l: &String| l.ends_with(&format!(", ⌘{}", n + 1));
    check!("the first nine rows say theirs", labels.len() == 10 && (0..9).all(|n| keys(n, &labels[n])));
    check!("the tenth has none", !labels[9].contains('⌘'));
    check!("after the rest", labels[0] == format!("{twice}, {}, ⌘1", t.is_pinned));

    // A name, however one leaves it.
    open();
    down();
    down();
    heard::take();
    press(mtm, 15, "r", command);
    write("Primo");
    press(mtm, 48, "\t", none);
    check!("a name is said once", said(&[&read("Primo")]));
    press(mtm, 15, "r", command);
    write("Secondo");
    let window = app().with_panel(|p| p.windows().0).expect("the panel");
    let search = find::<NSSearchField>(&page()).remove(0);
    window.makeFirstResponder(Some(&search));
    check!("also when the keyboard goes back to the search", then_said(&read("Secondo")));
    press(mtm, 15, "r", command);
    write("Terzo");
    press(mtm, 53, "\u{1b}", none);
    spin(mtm, 0.1);
    check!("not when it is not kept", said(&[]));
    press(mtm, 15, "r", command);
    write("Quarto");
    app().with_panel(|p| p.click(1, none));
    check!("a click on another clip says it too", then_said(&read("Quarto")) && name_field().is_none());

    // The actions of a row that is one of several.
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    let run = |id: i64, name: &str| {
        let actions = app().with_panel(|p| p.spoken_actions(id)).expect("the panel is open");
        let action = actions.iter().find(|a| a.name().to_string() == name).expect("the action");
        // SAFETY: the block is alive as long as its action.
        unsafe { &*action.handler() }.call(()).as_bool()
    };
    let pinned = |id: i64| app().store().clip(id).expect("clip").expect("exists").pinned;
    let choose_three = || {
        open();
        down();
        down();
        (0..2).for_each(|_| press(mtm, 125, "\u{F701}", NSEventModifierFlags::Shift));
        heard::take();
        app().with_panel(|p| p.chosen()).expect("the panel is open")
    };
    let three = choose_three();
    check!("three clips are chosen", three == ids[1..4]);
    check!("an action of one of them is about that one", {
        run(three[1], t.pin) && wait(mtm, &|| pinned(three[1])) && !pinned(three[0]) && !pinned(three[2])
    });
    check!("and says so", said(&[t.did_pin]) && app().with_panel(|p| p.chosen()) == Some(vec![three[1]]));
    app().toggle_pin(&[three[1]]);
    let three = choose_three();
    let gone = || app().deleted();
    check!("also to delete", run(three[1], t.delete) && wait(mtm, &|| !gone().is_empty()) && gone().len() == 1);
    check!("which is not what the keys do", heard::take()[0].starts_with(&format!("{}. ", t.did_delete)));
    press(mtm, 6, "z", command);
    for (target, which) in [(ids[1], "the clip"), (ids[2], "another clip")] {
        open();
        down();
        down();
        press(mtm, 15, "r", command);
        write("Quinto");
        heard::take();
        let done = run(target, t.delete) && wait(mtm, &|| gone().contains(&target));
        spin(mtm, 0.1);
        let (heard, title) = (heard::take(), voice::describe(target).expect("not erased yet"));
        let listed =
            clips(&page()).iter().any(|c| c.accessibilityLabel().is_some_and(|l| l.to_string().contains(&title)));
        check!(format!("while a name is written, deleting {which} ends that and takes it away"), {
            done && gone().len() == 1 && !listed && name_field().is_none()
        });
        let once = heard.len() == 1 && heard[0].starts_with(&format!("{}. ", t.did_delete));
        check!(format!("and says what comes next: {heard:?}"), once && !heard[0].contains(&title));
        press(mtm, 6, "z", command);
    }
    let three = choose_three();
    press(mtm, 8, "c", command);
    spin(mtm, 0.05);
    let all = format!("{}, {}", t.did_copy, (t.found)(three.len() as u64));
    check!("copying them all says how many they are", said(&[&all]));
    open();
    choose_three();
    press(mtm, 36, "\r", NSEventModifierFlags::Option);
    spin(mtm, 0.05);
    check!("one by one, only the first is copied", said(&[t.did_copy]));
    app().queue().stop();

    heard::listen(false);
    app().close_panel();
    spin(mtm, 0.05);
    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
}

/// The menu that `open` shows, closed as soon as it is there.
fn menu_opened_by(open: &dyn Fn()) -> Vec<String> {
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

/// How many of these clips are still in the history.
fn titles_of(ids: &[i64]) -> usize {
    let (store, deleted) = (app().store(), app().deleted());
    ids.iter().filter(|id| !deleted.contains(id) && matches!(store.clip(**id), Ok(Some(_)))).count()
}

/// The controls on show that VoiceOver could not name.
fn nameless(view: &NSView) -> Vec<String> {
    if view.isHidden() || view.downcast_ref::<ClipCell>().is_some() {
        return Vec::new();
    }
    let named = |l: Option<Retained<NSString>>| l.is_some_and(|l| !l.is_empty());
    let ok = if let Some(b) = view.downcast_ref::<NSPopUpButton>() {
        named(b.accessibilityLabel())
    } else if let Some(b) = view.downcast_ref::<NSButton>() {
        named(b.accessibilityLabel()) || !b.title().is_empty()
    } else if let Some(i) = view.downcast_ref::<NSImageView>() {
        named(i.accessibilityLabel()) || i.cell().is_some_and(|c| !c.isAccessibilityElement())
    } else if let Some(t) = view.downcast_ref::<NSTableView>() {
        named(t.accessibilityLabel())
    } else if let Some(p) = view.downcast_ref::<NSProgressIndicator>() {
        named(p.accessibilityLabel()) || !p.isAccessibilityElement()
    } else if let Some(l) = view.downcast_ref::<NSTextField>().filter(|l| !l.isEditable()) {
        !l.stringValue().is_empty() || l.cell().is_some_and(|c| !c.isAccessibilityElement())
    } else {
        true
    };
    let bad = (!ok).then(|| view.class().name().to_string_lossy().into_owned());
    bad.into_iter().chain(view.subviews().iter().flat_map(|v| nameless(&v))).collect()
}

fn names(mtm: MainThreadMarker, board: &NSPasteboard) {
    let check = |window: &NSWindow, what: &str| {
        let bad = nameless(&window.contentView().expect("contents"));
        check!(format!("{what}: every control has a name {}", bad.join(", ")), bad.is_empty());
    };
    // What the test is worth.
    let (menu, image) = (NSPopUpButton::new(mtm), NSImageView::new(mtm));
    let found = [nameless(&menu).len(), nameless(&image).len()] == [1, 1];
    views::decorative(&image);
    check!("a menu and a picture with no name are found", found && nameless(&image).is_empty());

    // Moved, so that every button is there.
    let panel = Arrangement { spot: Some((50_000, 100_000)), ..Arrangement::default() };
    app().apply(Settings { panel, paste_directly: true, ..Settings::default() });
    app().open_panel(false);
    // The picture is the last one.
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(640, 400, 8, NSBitmapImageFileType::PNG))]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"nota")]]);
    press(mtm, 126, "\u{F700}", NSEventModifierFlags::empty());
    check!("the preview is open", preview(mtm).is_some());
    let (main, side) = app().with_panel(|p| p.windows()).expect("the panel is open");
    let side = side.expect("the preview");
    check(&main, "the panel");
    check(&side, "the preview");
    check!("the windows too", main.title().to_string() == "Copylatch" && side.title().to_string() == tr().preview);
    drop((main, side));
    app().close_panel();

    app().open_settings();
    let prefs = app().prefs().expect("the settings are open");
    for (tab, page) in ["general", "appearance", "history", "privacy", "about"].iter().enumerate() {
        prefs.select_tab(tab as isize);
        if tab == 0 {
            prefs.show_not_allowed();
        }
        spin(mtm, 0.1);
        check(&prefs.window(), page);
    }
    // Chosen without the mouse, which the button did not take.
    prefs.select_tab(0);
    spin(mtm, 0.1);
    heard::listen(true);
    let keys = system::describe(app().settings().hotkey);
    let page = prefs.window().contentView().expect("contents");
    let button = find::<NSButton>(&page).into_iter().find(|b| b.title().to_string() == keys).expect("the shortcut");
    let says = |s: &str| button.accessibilityLabel().is_some_and(|l| l.to_string().ends_with(s));
    let before = says(&keys);
    // SAFETY: a click with no sender is allowed.
    unsafe { button.performClick(None) };
    check!("the shortcut can be changed from the keyboard", before && says(tr().press_keys));
    check!("and says to press the keys", heard::take() == [tr().press_keys]);
    // SAFETY: as above.
    unsafe { button.performClick(None) };
    check!("or left as it was", says(&keys));
    prefs.window().close();
    drop((prefs, page, button));
    spin(mtm, 0.1);

    app().updates().offer(release("99.0.0"), None, true);
    let update = app().updates().window().expect("the update");
    check(&update.window(), "the update");
    update.set_busy(true);
    check(&update.window(), "the update on its way");
    check!("which is said", heard::take() == [tr().installing]);
    heard::listen(false);
    app().updates().close();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

// MARK: Settings

/// The rows of the page on show: where the name ends, and where the control begins
/// and ends, from the left edge of the window. The page about the app has none.
fn columns(window: &NSWindow) -> Vec<[f64; 3]> {
    let page = window.contentView().expect("contents");
    page.layoutSubtreeIfNeeded();
    let Some(grid) = find::<NSGridView>(&page).pop() else { return Vec::new() };
    let sides = |column, row| {
        let v = grid.cellAtColumnIndex_rowIndex(column, row).contentView().expect("a control");
        // Without the margins macOS keeps around a control.
        let f = grid.convertRect_toView(v.alignmentRectForFrame(v.frame()), None);
        [f.origin.x, f.origin.x + f.size.width]
    };
    (0..grid.numberOfRows()).map(|row| [sides(0, row)[1], sides(1, row)[0], sides(1, row)[1]]).collect()
}

fn border(view: &NSView) -> f64 {
    // SAFETY: a property of CALayer, with its type.
    view.layer().map_or(0.0, |l| unsafe { msg_send![&*l, borderWidth] })
}

fn settings_pages(mtm: MainThreadMarker) {
    let gone = "com.example.gone";
    let mut ignored = Settings::default().ignored_apps;
    ignored.push(gone.into());
    app().apply(Settings { ignored_apps: ignored.clone(), ..Settings::default() });
    app().open_settings();
    let prefs = app().prefs().expect("the settings are open");
    let window = prefs.window();
    let page = || prefs.window().contentView().expect("contents");

    let groups: [(&str, &[f64]); 5] = [
        (tr().general, &[0.0, 0.0, 12.0, 0.0, 0.0, 0.0, 12.0, 0.0, 0.0]),
        (tr().appearance, &[0.0, 0.0, 12.0, 0.0]),
        (tr().history, &[0.0, 0.0, 0.0, 12.0, 0.0, 0.0, 0.0, 0.0, 12.0, 0.0]),
        (tr().privacy, &[0.0, 0.0, 0.0, 12.0]),
        (tr().about, &[]),
    ];
    let (mut titled, mut level, mut grouped) = (true, true, true);
    for (tab, (name, group)) in groups.into_iter().enumerate() {
        prefs.select_tab(tab as isize);
        spin(mtm, 0.4);
        titled &= window.title().to_string() == name;
        let widths: Vec<f64> = find::<NSPopUpButton>(&page())
            .iter()
            .filter(|m| m.accessibilityLabel().is_none_or(|l| l.to_string() != tr().play_sound))
            .map(|m| m.alignmentRectForFrame(m.frame()).size.width)
            .collect();
        level &= widths.windows(2).all(|w| (w[0] - w[1]).abs() < 0.5);
        let above: Vec<f64> = find::<NSGridView>(&page())
            .iter()
            .flat_map(|g| (0..g.numberOfRows()).map(|r| g.rowAtIndex(r).topPadding()).collect::<Vec<_>>())
            .collect();
        grouped &= above == group;
    }
    check!("the window has the name of its page", titled);
    check!("the menus of a page are all as wide", level);
    check!("the settings are in groups", grouped);

    prefs.select_tab(0);
    spin(mtm, 0.4);
    heard::listen(true);
    let keys = system::describe(app().settings().hotkey);
    let button = find::<NSButton>(&page()).into_iter().find(|b| b.title().to_string() == keys).expect("the shortcut");
    let wide = button.frame().size.width;
    let shows = |s: &str| button.title().to_string() == s;
    check!("the shortcut looks like a field", border(&button) == 1.0);
    // SAFETY: a click with no sender is allowed.
    unsafe { button.performClick(None) };
    check!("which shows that it is waiting", border(&button) == 2.0 && heard::take() == [tr().press_keys]);
    for (what, flags) in [("a letter", NSEventModifierFlags::empty()), ("⇧ alone", NSEventModifierFlags::Shift)] {
        press_in(mtm, window.clone(), 3, "f", flags);
        let told = shows(tr().needs_modifier) && heard::take() == [tr().needs_modifier];
        check!(format!("{what} is refused, and it says why"), told);
        check!("while it still waits", border(&button) == 2.0 && button.frame().size.width == wide);
    }
    press_in(mtm, window.clone(), 53, "\u{1b}", NSEventModifierFlags::empty());
    check!("Escape leaves the shortcut as it was", shows(&keys) && border(&button) == 1.0);
    heard::listen(false);

    prefs.select_tab(3);
    spin(mtm, 0.4);
    let table = find::<NSTableView>(&page()).pop().expect("the ignored apps");
    let remove = find::<NSButton>(&page()).into_iter().find(|b| b.title().to_string() == tr().remove).expect("Remove");
    let mut named = true;
    for (row, id) in ignored.iter().enumerate() {
        let cell = table.viewAtColumn_row_makeIfNecessary(0, row as isize, true).expect("a row");
        let installed = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id));
        let expected = match id.as_str() {
            _ if installed.is_some() => None,
            "com.1password.1password" => Some("1Password"),
            "com.agilebits.onepassword7" => Some("1Password 7"),
            "com.bitwarden.desktop" => Some("Bitwarden"),
            "org.keepassxc.keepassxc" => Some("KeePassXC"),
            other => Some(other),
        };
        named &= expected.is_none_or(|name| says(&cell, name));
        named &= !find::<NSImageView>(&cell).is_empty() && cell.toolTip().is_some_and(|t| t.to_string() == *id);
    }
    check!("the ignored apps have a name and an icon", named);
    // The name shares its line with the first app, and does not stand above it.
    let line = |v: &NSView, s: &str| {
        let label = find::<NSTextField>(v).into_iter().find(|l| s.is_empty() || l.stringValue().to_string() == s);
        let label = label.expect("a text");
        let f = label.convertRect_toView(label.bounds(), None);
        f.origin.y + f.size.height - label.firstBaselineOffsetFromTop()
    };
    let first = table.viewAtColumn_row_makeIfNecessary(0, 0, true).expect("a row");
    let (name, app_name) = (line(&page(), &format!("{}{}", tr().ignored_apps, tr().colon)), line(&first, ""));
    check!(format!("their title is on the line of the first ({name}, {app_name})"), (name - app_name).abs() <= 1.0);
    check!("nothing to remove until an app is chosen", !remove.isEnabled());
    table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(ignored.len() - 1), false);
    check!("then there is", remove.isEnabled());
    // SAFETY: a click with no sender is allowed.
    unsafe { remove.performClick(None) };
    check!("and it goes", !app().settings().ignored_apps.iter().any(|a| a == gone));
    let app_url = |path: &str| NSURL::fileURLWithPath(&NSString::from_str(path));
    prefs.add_apps(&NSArray::from_retained_slice(&[
        app_url("/System/Applications/Calculator.app"),
        app_url("/System/Applications/Chess.app"),
        app_url("/System/Applications/Calculator.app"),
    ]));
    let added = &app().settings().ignored_apps;
    check!(
        "several apps are added together, each one once",
        added.ends_with(&["com.apple.calculator", "com.apple.Chess"].map(String::from))
    );
    check!("the button follows the choice", remove.isEnabled() == (table.selectedRow() >= 0));

    // Whatever was on show comes back, but the page about the app, which is in the menus.
    let on_show = || app().prefs().map(|p| (p.page_name(), p.window().frame().size));
    let close = || {
        if let Some(p) = app().prefs() {
            p.window().close();
        }
        spin(mtm, 0.1);
    };
    let left = on_show();
    drop((prefs, window, button, table, remove, first));
    close();
    app().open_settings();
    check!("the settings open where they were left", left.is_some() && on_show() == left);
    app().open_about();
    close();
    app().open_settings();
    check!("which a look at About does not change", on_show() == left);
    app().open_about();
    for tab in [2, 4] {
        if let Some(p) = app().prefs() {
            p.select_tab(tab);
        }
        spin(mtm, 0.4);
    }
    close();
    app().open_settings();
    let about = on_show().is_some_and(|(name, _)| name == tr().about);
    check!("unless About is then chosen in the window", about);
    if let Some(p) = app().prefs() {
        p.select_tab(0);
    }
    close();
    app().apply(Settings::default());
}

// MARK: Real keys

/// A plain window that writes down the keys it receives.
fn target(mtm: MainThreadMarker) {
    let ns = NSApplication::sharedApplication(mtm);
    ns.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    // SAFETY: standard initializer. The window lives until the process ends.
    let window = unsafe {
        let w = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(80.0, 80.0), NSSize::new(320.0, 120.0)),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        );
        w.setReleasedWhenClosed(false);
        w
    };
    window.setTitle(ns_string!("Copylatch test target"));
    window.makeKeyAndOrderFront(None);
    let log = block2::RcBlock::new(|e: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid event.
        let e = unsafe { e.as_ref() };
        println!("key {} command {}", e.keyCode(), e.modifierFlags().contains(NSEventModifierFlags::Command));
        std::ptr::null_mut()
    });
    // SAFETY: the monitor swallows every key, so nothing is ever pasted here.
    let _monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &log) };
    #[allow(deprecated)]
    ns.activateIgnoringOtherApps(true);
    println!("ready");
    spin(mtm, 20.0);
}

fn real_keys(mtm: MainThreadMarker, board: &NSPasteboard) {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    const K: u16 = 40;
    const RETURN: u16 = 36;
    const CONTROL_OPTION_COMMAND: u64 = 0x0004_0000 | 0x0008_0000 | 0x0010_0000;

    if !system::can_paste(false) {
        return println!("skip: no Accessibility permission");
    }
    for text in ["incollami", "tenendo premuto"] {
        copy(mtm, board, "Notes", &[&[(uti::TEXT, text.as_bytes())]]);
    }
    let all = modifier::CONTROL | modifier::OPTION | modifier::COMMAND;
    app().apply(Settings {
        hotkey: Hotkey { key_code: u32::from(K), modifiers: all },
        paste_directly: true,
        ..Settings::default()
    });
    app().go_live();
    autoreleasepool(|_| write_items(board, &[&[(uti::TEXT, b"dal timer")]]));
    let kept = (0..60).any(|_| {
        spin(mtm, 0.05);
        titles("").first().map(String::as_str) == Some("dal timer")
    });
    check!("a new copy is noticed by itself", kept);

    let me = std::env::current_exe().expect("path");
    let mut child =
        Command::new(me).args(["--self-test", "--target"]).stdout(Stdio::piped()).spawn().expect("target window");
    let pid = child.id() as i32;
    let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let (sink, out) = (lines.clone(), child.stdout.take().expect("output"));
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            sink.lock().expect("lock").push(l);
        }
    });
    let in_front = || {
        objc2_app_kit::NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .is_some_and(|a| a.processIdentifier() == pid)
    };
    let wait = |what: &dyn Fn() -> bool| wait(mtm, what);
    let is_open = || app().with_panel(|p| p.windows().0.isKeyWindow()) == Some(true);

    // No key is ever sent unless the test window has the keyboard.
    if wait(&in_front) {
        system::press_key(K, CONTROL_OPTION_COMMAND);
        check!("the global shortcut opens the panel", wait(&is_open));
        check!("the other app stays in front", in_front());
        if is_open() && in_front() {
            system::press_key(RETURN, 0);
            let pasted = || lines.lock().expect("lock").iter().any(|l| l == "key 9 command true");
            check!("return pastes into the other app", wait(&pasted));
            check!("and nothing else reaches it", lines.lock().expect("lock").len() == 2);
            let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
            check!("the clip is on the pasteboard", text.as_deref() == Some("dal timer"));
        }
        if in_front() {
            system::press_key(K, CONTROL_OPTION_COMMAND);
            let opened = wait(&is_open);
            system::press_key(K, CONTROL_OPTION_COMMAND);
            check!("the shortcut also closes the panel", opened && wait(&|| app().with_panel(|_| ()).is_none()));
        }
        // The same three modifiers, one after the other, and then back up.
        let modifiers = |down: bool| {
            let keys = [(59, 0x0004_0001), (58, 0x0008_0020), (55, 0x0010_0008)];
            let flags = |n: usize| keys[..n].iter().map(|(_, flag)| flag).sum();
            match down {
                true => (0..3).for_each(|n| system::send_key(keys[n].0, flags(n + 1), true, true)),
                false => (0..3).rev().for_each(|n| system::send_key(keys[n].0, flags(n), false, true)),
            }
        };
        let is_closed = || app().with_panel(|_| ()).is_none();
        let selected = || app().with_panel(|p| p.selected()).flatten();
        if in_front() {
            let before = lines.lock().expect("lock").len();
            modifiers(true);
            system::press_key(K, CONTROL_OPTION_COMMAND);
            let opened = wait(&is_open) && selected().is_none();
            system::press_key(K, CONTROL_OPTION_COMMAND);
            let moved = wait(&|| selected().is_some());
            // Always, whatever happens: nobody else would let them go.
            modifiers(false);
            check!("held and pressed again, it moves down the list", opened && moved);
            check!("letting go pastes", wait(&|| is_closed() && lines.lock().expect("lock").len() > before));
            spin(mtm, 0.3);
            let last = lines.lock().expect("lock").split_off(before);
            check!("once, and nothing else", last == ["key 9 command true"]);
            let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
            check!("the copy before the last", text.as_deref() == Some("tenendo premuto"));
        }
        if in_front() {
            // Faster than any hand: the panel is not there yet.
            modifiers(true);
            system::press_key(K, CONTROL_OPTION_COMMAND);
            modifiers(false);
            let opened = wait(&is_open);
            spin(mtm, 0.3);
            check!("let go before the panel opens, it stays there", opened && is_open() && selected().is_none());
            modifiers(true);
            system::press_key(K, CONTROL_OPTION_COMMAND);
            modifiers(false);
            check!("and closes the next time", wait(&is_closed));
        }
        if in_front() {
            app().open_panel(false);
            wait(&is_open);
            press(mtm, 43, ",", NSEventModifierFlags::Command);
            let on_top = || app().prefs().is_some_and(|p| p.window().isKeyWindow());
            check!("settings come to the front", wait(&on_top));
        }
    } else {
        println!("skip: the test window could not come to the front");
    }
    let _ = child.kill();
    let _ = child.wait();
}

// MARK: Opening at login

/// One step of `scripts/test-login.sh`, which runs it from made-up apps, never from
/// the real one.
fn login_item(step: &str) {
    let agent = login::agent().filter(|a| a.to_string_lossy().contains("/test.copylatch."));
    let agent = agent.expect("a made-up app");
    match step {
        "accepted" => {
            check!("macOS opens the app at login", login::set(true).is_ok() && login::is_on() && !agent.exists());
        }
        "again" => {
            check!("macOS does not know the app any more", !login::is_on() && !login::is_there());
            check!("it opens at login all the same", login::set(true).is_ok() && login::is_on());
            // macOS 27 refuses, 26 does not. Two at once would open it twice.
            let accepted = login::status() == SMAppServiceStatus::Enabled;
            println!("     macOS {}", if accepted { "accepted" } else { "refused" });
            check!("in one way only", accepted != agent.exists());
            if accepted {
                let changed = login::set(false).and_then(|()| login::add_agent("no agent".into()));
                check!("the other way works too", changed.is_ok() && login::is_on() && agent.exists());
            }
        }
        "moved" => {
            let before = std::fs::read_to_string(&agent).expect("the agent");
            login::keep_up();
            let now = std::fs::read_to_string(&agent).expect("the agent");
            check!("it follows an app that moves", now != before && login::is_on());
        }
        "off" => {
            check!("it can be turned off", login::set(false).is_ok() && !login::is_there() && !agent.exists());
        }
        _ => panic!("no such step"),
    }
    let failed = FAILED.with(Cell::get);
    std::process::exit(i32::from(failed > 0));
}

// MARK: Memory

fn footprint() -> f64 {
    footprint_of(std::process::id() as i32)
}

fn footprint_of(pid: i32) -> f64 {
    // SAFETY: fills a plain struct, or leaves it empty if there is no such process.
    unsafe {
        let mut info: libc::rusage_info_v4 = std::mem::zeroed();
        libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut info).cast());
        info.ri_phys_footprint as f64 / 1_048_576.0
    }
}

/// What was allocated and not freed yet. The footprint also counts what the app has
/// given back and macOS has not taken yet, which goes up and down by several MB.
/// macOS may keep the pictures it draws in memory that it empties when it likes, so
/// that one does not count.
fn in_use() -> f64 {
    #[repr(C)]
    #[derive(Default)]
    struct Statistics {
        blocks: u32,
        in_use: usize,
        most: usize,
        reserved: usize,
    }
    unsafe extern "C" {
        fn malloc_zone_statistics(zone: *mut c_void, out: *mut Statistics);
        fn malloc_default_purgeable_zone() -> *mut c_void;
    }
    let (mut all, mut purgeable) = (Statistics::default(), Statistics::default());
    // SAFETY: fills plain structs. A null zone means "all zones".
    unsafe {
        malloc_zone_statistics(std::ptr::null_mut(), &mut all);
        malloc_zone_statistics(malloc_default_purgeable_zone(), &mut purgeable);
    }
    (all.in_use as f64 - purgeable.in_use as f64) / 1_048_576.0
}

/// What is left once the system has freed the last picture shown. That can take
/// it several seconds, and would look like growth.
fn settled(mtm: MainThreadMarker) -> f64 {
    let sample = |_| {
        spin(mtm, 0.1);
        footprint()
    };
    (0..80).map(sample).fold(f64::MAX, f64::min)
}

/// Asleep or locked. Then macOS never turns to the GPU, and never ends its
/// animations: every opening leaves a thread behind, which looks like growth.
fn display_asleep() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayIsAsleep(display: u32) -> u32;
        fn CGSessionCopyCurrentDictionary() -> *mut NSDictionary<NSString, AnyObject>;
    }
    // SAFETY: they only answer, the last one with a dictionary to release, or null.
    let (asleep, session) = unsafe {
        let asleep = CGDisplayIsAsleep(CGMainDisplayID()) != 0;
        (asleep, Retained::from_raw(CGSessionCopyCurrentDictionary()))
    };
    // The key is there only while the screen is locked.
    asleep || session.is_some_and(|s| s.objectForKey(ns_string!("CGSSessionScreenIsLocked")).is_some())
}

/// Reads a queue of screenshots. The work is in another process: here only the image
/// goes by, and nothing may stay.
fn measure_reading(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    let (white, black) = (NSColor::whiteColor(), NSColor::blackColor());
    for i in 0..16 {
        let lines: Vec<String> = (0..30).map(|n| format!("Riga {n} della schermata {i}, con del testo")).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        copy(mtm, board, "Safari", &[&[(uti::PNG, &written(2560, 1440, 26.0, Some(&white), &black, &lines))]]);
    }
    let found = || app().store().rows(&Query::parse("schermata"), None).expect("rows").len();
    let most = Cell::new(0.0f64);
    let read = |many: usize| {
        wait_long(mtm, &|| {
            most.set(most.get().max(footprint()));
            if found() < many {
                app().reader().read_others();
            }
            found() >= many && !app().reader().is_busy()
        })
    };
    let quiet = settled(mtm);
    app().reader().hold(false);
    let mut all = read(8);
    let held = in_use();
    let start = std::time::Instant::now();
    all &= read(16);
    let each = start.elapsed().as_secs_f64() / 8.0;
    let (growth, after) = (in_use() - held, settled(mtm));
    println!("     before reading: {quiet:.1} MB, while it reads: {:.1} MB at most, then: {after:.1} MB", most.get());
    println!("     in use: {held:.1} MB after 8 screenshots, and {growth:.2} MB more after 16");
    println!("     each one takes {each:.1} s");
    check!("a queue of images is read to the end", all && found() == 16);
    check!(format!("reading adds no more than {MAX_READING_MB} MB to the app"), most.get() - quiet < MAX_READING_MB);
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 8 readings"), growth < MAX_GROWTH_MB);
}

/// The history of Maccy: a thousand clips, a hundred of them Retina screenshots. Twice, and
/// what the second time adds would be there after every other.
fn measure_import(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let mut sql = String::new();
    for i in 1..=1000usize {
        sql += &if i % 10 == 0 {
            // Unlike those of `measure`.
            let name = format!("{i}.png");
            let mut png = painting(2560, 1440, i as u32 / 10, NSBitmapImageFileType::PNG);
            // As large as a real one: noise after its end changes nothing of the picture.
            let mut noise = i as u64;
            png.extend((0..1_000_000).map(|_| {
                noise = noise.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (noise >> 56) as u8
            }));
            std::fs::write(dir.join(&name), &png).expect("written");
            in_maccy(i, i, "com.apple.Safari", "", "", uti::PNG, &format!("readfile('{name}')"))
        } else {
            let text = format!("Appunto numero {i}. {}", "Testo di prova abbastanza lungo. ".repeat(20));
            in_maccy(i, i, "com.apple.Notes", "", "Appunto", uti::TEXT, &text)
        };
    }
    make_maccy(dir, &sql);
    let megabytes = std::fs::metadata(maccy_history().expect("its place")).map_or(0, |m| m.len()) / 1_000_000;
    let (most, longest) = (Cell::new(0.0f64), Cell::new(0.0f64));
    let import = |clips: u64| {
        longest.set(0.0);
        app().store().clear().expect("cleared");
        app().store().release_memory();
        ALERTS.take();
        let start = std::time::Instant::now();
        let going = Arc::new(AtomicBool::new(true));
        // On a thread of its own, or what storing a step takes would not be seen.
        let highest = std::thread::spawn({
            let going = going.clone();
            move || {
                let mut highest = 0.0f64;
                while going.load(Relaxed) {
                    highest = highest.max(footprint());
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                highest
            }
        });
        app().imports().start(false);
        while app().imports().is_running() && start.elapsed().as_secs() < 120 {
            let turn = std::time::Instant::now();
            autoreleasepool(|_| {
                let until = NSDate::dateWithTimeIntervalSinceNow(0.001);
                // SAFETY: a constant of Foundation.
                NSRunLoop::currentRunLoop().runMode_beforeDate(unsafe { NSDefaultRunLoopMode }, &until);
            });
            longest.set(longest.get().max(turn.elapsed().as_secs_f64() * 1000.0));
        }
        let took = start.elapsed().as_secs_f64();
        going.store(false, Relaxed);
        most.set(highest.join().expect("measured"));
        spin(mtm, 0.5);
        let said = ALERTS.take();
        if said != [(tr().imported)(clips)] {
            println!("     told {said:?}");
        }
        (said == [(tr().imported)(clips)], took)
    };
    app().close_panel();
    // What macOS keeps for itself after the first pictures and the first alert is not of this.
    let outcome = maccy::Outcome { new: 1, left: Left::default(), end: End::Whole };
    autoreleasepool(|_| drop(maccy::alert(mtm, &outcome)));
    for i in 0..5u32 {
        let mut png = painting(2560, 1440, i, NSBitmapImageFileType::PNG);
        png.extend(i.to_le_bytes());
        copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
    }
    let quiet = settled(mtm);
    let (first, took) = import(1000);
    let (most_first, longest_first) = (most.get(), longest.get());
    let (held, after_one) = (in_use(), settled(mtm));
    let (second, _) = import(1000);
    let (most_mb, stop) = (most.get().max(most_first), longest.get().max(longest_first));
    let (growth, after) = (in_use() - held, settled(mtm));
    println!("     before an import: {quiet:.1} MB, during it: {most_mb:.1} MB at most");
    println!("     then: {after_one:.1} MB, and after another: {after:.1} MB, {growth:.2} MB more in use");
    println!("     1000 clips, {megabytes} MB, in {took:.1} s, {stop:.0} ms at most at a time");
    check!("a thousand clips are imported, twice", first && second);
    check!(format!("an import adds no more than {MAX_IMPORT_MB} MB"), most_mb - quiet < MAX_IMPORT_MB);
    check!(format!("and leaves less than {MAX_IMPORT_LEFT_MB} MB"), after - quiet < MAX_IMPORT_LEFT_MB);
    check!(format!("nor does what is in use grow over {MAX_GROWTH_MB} MB"), growth < MAX_GROWTH_MB);
    check!(format!("the main thread never stops for {MAX_STOP_MS} ms"), stop < MAX_STOP_MS);

    // Four texts that are too large, and four that are nearly so.
    let large = |i: usize| {
        let half = if i <= 4 { 45_000_000 } else { 15_000_000 } + i;
        in_maccy(i, i, "com.apple.Notes", "", "", uti::TEXT, &format!("hex(zeroblob({half}))"))
    };
    make_maccy(dir, &(1..=8).map(large).collect::<String>());
    let (done, took) = import(4);
    let left = IMPORTED.take().map(|o| o.left.unwanted);
    let (most_mb, stop, after) = (most.get(), longest.get(), settled(mtm));
    println!("     large texts: {most_mb:.1} MB at most, then {after:.1} MB, in {took:.1} s, {stop:.0} ms at a time");
    check!("of eight large texts the four of 90 MB are left out", done && left == Some(4));
    check!(format!("and they add no more than {MAX_LARGE_IMPORT_MB} MB"), most_mb - quiet < MAX_LARGE_IMPORT_MB);
    check!(format!("nor leave more than {MAX_LARGE_COPY_MB} MB"), after - quiet < MAX_LARGE_COPY_MB);
    MACCY.set(None);
}

/// A thousand clips, a hundred of them Retina screenshots, then forty openings
/// and a large one.
fn measure(mtm: MainThreadMarker, board: &NSPasteboard) {
    println!("     empty: {:.1} MB", footprint());
    for i in 0..1000u32 {
        if i % 10 == 0 {
            // Different pixels every time, or they would count as the same clip.
            let mut png = painting(2560, 1440, i / 10, NSBitmapImageFileType::PNG);
            png.extend(i.to_le_bytes());
            copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
        } else if i % 10 == 5 {
            // Half of them transparent.
            let color = if i % 20 == 5 { format!("#{:06X}", i * 5003) } else { format!("#{:06X}80", i * 5003) };
            copy(mtm, board, "Notes", &[&[(uti::TEXT, color.as_bytes())]]);
        } else {
            let text = format!("Appunto numero {i}. {}", "Testo di prova abbastanza lungo. ".repeat(20));
            copy(mtm, board, "Notes", &[&[(uti::TEXT, text.as_bytes())]]);
        }
    }
    check!("a thousand clips stored", app().store().usage().expect("usage").0 == 1000);
    spin(mtm, 0.5);
    system::trim_memory();
    let idle = footprint();
    println!("     with 1000 clips, never opened: {idle:.1} MB");

    // In the middle, so the room for the preview does not depend on the pointer.
    app().apply(Settings { position: copylatch_core::PanelPosition::Center, ..app().settings() });
    let mut opening = Vec::new();
    let pictures = Cell::new(true);
    let cycle = |opening: &mut Vec<f64>| {
        let t = std::time::Instant::now();
        autoreleasepool(|_| app().open_panel(false));
        opening.push(t.elapsed().as_secs_f64() * 1000.0);
        autoreleasepool(|_| {
            app().with_panel(|p| p.select_first());
            for _ in 0..12 {
                press(mtm, 121, "\u{F72D}", NSEventModifierFlags::empty());
            }
            // Ends on a picture, the heaviest thing to preview.
            for _ in 0..3 {
                press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
            }
        });
        autoreleasepool(|_| app().with_panel(|p| p.point_at(p.selected())));
        let shown = resized(mtm, true);
        pictures.set(pictures.get() && shown.is_some_and(|f| f.size.width > crate::preview::WIDTH));
        spin(mtm, 0.15);
        let open = footprint();
        autoreleasepool(|_| app().close_panel());
        spin(mtm, 0.15);
        open
    };
    let mut open = 0.0f64;
    let mut asleep = display_asleep();
    for _ in 0..10 {
        open = open.max(cycle(&mut opening));
    }
    let after_ten = settled(mtm);
    for _ in 0..10 {
        open = open.max(cycle(&mut opening));
    }
    // By now macOS has filled its own caches.
    let held = in_use();
    for _ in 0..20 {
        open = open.max(cycle(&mut opening));
    }
    let (after_forty, growth) = (settled(mtm), in_use() - held);
    // The clip on top is a text, and the tenth is a picture.
    let rows = app().store().rows(&Query::default(), None).expect("rows");
    let share = |i: usize| {
        autoreleasepool(|_| app().open_panel(false));
        spin(mtm, 0.05);
        autoreleasepool(|_| app().share(rows[i].id));
        wait(mtm, &|| app().shares().count() == 0)
    };
    let mut shared = 0;
    let mut five = || {
        shared += (1..=5).filter(|i| share(i * 2)).count();
        in_use()
    };
    // The pictures shown before go away one at a time, and would hide a growth.
    let (mut before, mut held_sharing) = (in_use(), five());
    let mut sharings = 5;
    while held_sharing < before - 0.1 && sharings < 60 {
        (before, held_sharing) = (held_sharing, five());
        sharings += 5;
    }
    five();
    let growth_sharing = five() - held_sharing;
    sharings += 10;
    let after_sharing = settled(mtm);
    asleep |= display_asleep();
    opening.sort_by(f64::total_cmp);
    println!("     panel open on a picture: {open:.1} MB at most");
    println!("     closed after 10 openings: {after_ten:.1} MB, after 40: {after_forty:.1} MB");
    println!("     in use: {held:.1} MB, and {growth:.2} MB more after 20 openings");
    println!("     opening takes {:.0} ms (median)", opening[opening.len() / 2]);
    println!(
        "     after sharing {sharings} clips: {after_sharing:.1} MB, {growth_sharing:.2} MB more in use in the last ten"
    );
    check!("a large picture was shown every time", pictures.get());
    check!("every clip was shared", shared == sharings);
    check!(format!("idle under {MAX_IDLE_MB} MB"), idle < MAX_IDLE_MB);
    check!(format!("under {MAX_USED_MB} MB after forty openings"), after_forty < MAX_USED_MB);
    choose_many(mtm, board, open);
    if asleep {
        return println!("skip: growth and large panels, which take a display that is on and not locked");
    }
    check!(format!("no growth over {MAX_OPENING_GROWTH_MB} MB in 20 openings"), growth < MAX_OPENING_GROWTH_MB);
    check!("nor in sharing 10 clips", growth_sharing < MAX_GROWTH_MB);

    let (found, typing) = search(mtm);
    println!("     with a search: {found:.1} MB, {typing:.1} ms for each letter");

    // Wide rows with something drawn in them would make macOS turn to the GPU.
    let large_text = Look { lines: 3, text_size: 150, ..Look::default() };
    for (name, width, look) in [("the widest panel", 10_000, Look::default()), ("large text", 900, large_text)] {
        let panel = Arrangement { width: Some(width), height: Some(900), ..Arrangement::default() };
        app().apply(Settings { panel, look, ..app().settings() });
        let large = cycle(&mut opening);
        println!("     {name}, on the same picture: {large:.1} MB");
        check!(format!("{name} takes no more than {MAX_LARGE_MB} MB over that"), large - open < MAX_LARGE_MB);
        let (found, typing) = search(mtm);
        println!("     {name}, with a search: {found:.1} MB, {typing:.1} ms for each letter");
        check!(format!("nor does a search in {name}"), found - open < MAX_LARGE_MB);
    }
    editors(mtm);
}

/// The window to change a text, on one that fills it.
fn editors(mtm: MainThreadMarker) {
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let (before, first) = (settled(mtm), in_use());
    let cycle = || {
        autoreleasepool(|_| {
            app().open_panel(false);
            app().with_panel(|p| p.type_text("numero 999"));
            press(mtm, 14, "e", NSEventModifierFlags::Command);
        });
        spin(mtm, 0.3);
        let open = footprint();
        autoreleasepool(|_| app().editors().iter().for_each(|e| e.window().close()));
        spin(mtm, 0.6);
        open
    };
    let mut open = (0..5).map(|_| cycle()).fold(0.0, f64::max);
    let held = in_use();
    open = (0..10).map(|_| cycle()).fold(open, f64::max);
    let (after, growth) = (settled(mtm), in_use() - held);
    // What it takes while it is open is not checked: macOS may turn to the GPU for a long
    // text, until the window closes.
    println!("     changing a text: {open:.1} MB, closed {after:.1} MB, before {before:.1} MB");
    // The rest of what was left is not ours: macOS has not taken it back yet.
    println!("     in use: {first:.1} MB before the fifteen, {:.2} MB more after them", in_use() - first);
    // Compared with what was in use before, which the large pictures have already raised.
    check!(format!("changing fifteen texts leaves less than {MAX_LEFT_MB} MB"), after - before < MAX_LEFT_MB);
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 10 texts ({growth:.2} MB)"), growth < MAX_GROWTH_MB);
    measure_new_texts(mtm);
    measure_names(mtm);
    measure_hidden(mtm);
}

/// The same window, with two places to write.
fn measure_new_texts(mtm: MainThreadMarker) {
    let cycle = |n: u32| {
        autoreleasepool(|_| {
            app().open_panel(false);
            press(mtm, 45, "n", NSEventModifierFlags::Command);
        });
        spin(mtm, 0.15);
        autoreleasepool(|_| {
            for e in app().editors().iter().filter(|e| !e.is_closed()) {
                e.text().setString(&NSString::from_str(&format!("Testo {n}")));
                e.window().close();
            }
        });
        spin(mtm, 0.6);
    };
    (0..5).for_each(cycle);
    let held = in_use();
    (5..15).for_each(cycle);
    settled(mtm);
    let growth = in_use() - held;
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 10 new texts ({growth:.2} MB)"), growth < MAX_GROWTH_MB);
}

/// Every name takes the keyboard from the search, and gives it back.
fn measure_names(mtm: MainThreadMarker) {
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let cycle = |n: u32| {
        autoreleasepool(|_| {
            app().open_panel(false);
            app().with_panel(|p| p.select_first());
            press(mtm, 15, "r", NSEventModifierFlags::Command);
            write(&format!("Nome {n}"));
            press(mtm, 36, "\r", NSEventModifierFlags::empty());
        });
        spin(mtm, 0.15);
        autoreleasepool(|_| app().close_panel());
        spin(mtm, 0.15);
    };
    // The pictures shown before go away one at a time, and would hide a growth.
    let mut written = 0;
    let mut five = || {
        (written..written + 5).for_each(cycle);
        written += 5;
        in_use()
    };
    let (mut before, mut held) = (in_use(), five());
    for _ in 0..12 {
        if held > before - 0.1 {
            break;
        }
        (before, held) = (held, five());
    }
    let steady = held > before - 0.1;
    five();
    let growth = five() - held;
    println!("     in use: {held:.1} MB, and {growth:.2} MB more after 10 names, {written} in all");
    check!("the last name is there", titles(&format!("nome {}", written - 1)).len() == 1);
    check!("the memory is steady before measuring names", steady);
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 10 names"), growth < MAX_GROWTH_MB);
}

/// Hidden clips are only in memory, and must not stay there.
fn measure_hidden(mtm: MainThreadMarker) {
    let (mut made, mut hidden, mut written) = (0, true, true);
    let mut twenty = || {
        for _ in 0..20 {
            made += 1;
            let key = format!("{}{made:0>8}aB3dE5fG7hJ9kL1mN2pQ4rS6tU8v", "ghp_");
            copy(mtm, app().board(), "Terminal", &[&[(uti::TEXT, key.as_bytes())]]);
        }
        let rows = app().store().rows(&Query::default(), None).expect("rows");
        hidden &= rows.iter().take(20).all(|r| app().store().is_hidden(r.id).expect("read"));
        LATER.fetch_add(11 * 60_000, Relaxed);
        autoreleasepool(|_| app().let_expired_go());
        wait(mtm, &|| app().deleted().is_empty());
        in_use()
    };
    twenty();
    let held = twenty();
    (0..3).for_each(|_| _ = twenty());
    let growth = twenty() - held;
    println!("     in use: {held:.1} MB, and {growth:.2} MB more after 80 hidden clips");
    check!("the keys are hidden", hidden);
    check!("all of them are gone", app().store().expired_hidden(i64::MAX).is_ok_and(|ids| ids.is_empty()));
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 80 hidden clips"), growth < MAX_GROWTH_MB);

    // Written by hand in a window, which keeps what it needs to undo it until it closes.
    let mut five = || {
        for _ in 0..5 {
            made += 1;
            let key = format!("{}{made:0>8}aB3dE5fG7hJ9kL1mN2pQ4rS6tU8v", "ghp_");
            autoreleasepool(|_| {
                app().open_panel(false);
                app().with_panel(|p| p.type_text("numero 999"));
                press(mtm, 14, "e", NSEventModifierFlags::Command);
                let e = app().editors().pop().expect("an editor");
                let text = e.text();
                // SAFETY: what the keyboard does, in place of all there is.
                let _: () = unsafe {
                    text.selectAll(None);
                    msg_send![&*text, insertText: &*NSString::from_str(&key), replacementRange: text.selectedRange()]
                };
                press_in(mtm, e.window(), 36, "\r", NSEventModifierFlags::Command);
            });
            spin(mtm, 0.6);
            written &= app().editors().is_empty() && titles("").iter().any(|t| t.ends_with("tU8v") && t.len() < 40);
            LATER.fetch_add(11 * 60_000, Relaxed);
            autoreleasepool(|_| app().let_expired_go());
        }
        in_use()
    };
    let held = five();
    five();
    let growth = five() - held;
    println!("     in use: {held:.1} MB, and {growth:.2} MB more after 10 keys written by hand");
    check!("the keys written by hand are hidden", written);
    check!(format!("no growth over {MAX_GROWTH_MB} MB in 10 keys written by hand"), growth < MAX_GROWTH_MB);
}

/// All the thousand clips selected, and the hundred pictures copied together. `open` is
/// what the panel takes with one of them.
fn choose_many(mtm: MainThreadMarker, board: &NSPasteboard, open: f64) {
    let choose = |filter: usize, count: usize| {
        autoreleasepool(|_| {
            app().open_panel(false);
            app().with_panel(|p| p.set_filter(filter));
            app().with_panel(|p| p.select_first());
        });
        let t = std::time::Instant::now();
        (1..count).for_each(|_| autoreleasepool(|_| app().with_panel(|p| p.extend(true))).unwrap_or(()));
        let each = t.elapsed().as_secs_f64() * 1000.0 / count as f64;
        spin(mtm, 0.4);
        (app().with_panel(|p| p.chosen().len()) == Some(count), each)
    };
    let close = || {
        autoreleasepool(|_| app().close_panel());
        spin(mtm, 0.15);
    };
    let (mut all, mut each) = choose(0, 1000);
    let many = footprint();
    close();
    let held = in_use();
    for _ in 0..5 {
        let (whole, time) = choose(0, 1000);
        (all, each) = (all && whole, each.max(time));
        close();
    }
    let growth = in_use() - held;
    println!("     1000 clips selected: {many:.1} MB, {each:.1} ms for each one, {growth:.2} MB more after 5 times");
    check!("a thousand clips are selected", all);
    check!("they take no more than one", many - open < 5.0);
    check!("nor does selecting them leave anything behind", growth < MAX_GROWTH_MB);

    let (whole, _) = choose(2, 100);
    let t = std::time::Instant::now();
    press(mtm, 36, "\r", NSEventModifierFlags::empty());
    let time = t.elapsed().as_secs_f64() * 1000.0;
    let pasted = footprint();
    println!("     100 pictures copied together: {pasted:.1} MB, in {time:.0} ms");
    check!("a hundred pictures are copied", whole && board.pasteboardItems().is_some_and(|i| i.len() == 100));
    check!("without having them all in memory", pasted - open < 5.0);
    look_at_board(mtm, "Finder");

    // More than once: the first time macOS also gets ready to draw the numbers next to
    // the icon, and keeps that. On CI it also has about 1 MB that comes and goes. Something
    // left behind would be there every time: more after each 60 pictures, not only once.
    let left = || app().queue().left();
    let thirty = || {
        let (whole, _) = choose(2, 30);
        press(mtm, 36, "\r", NSEventModifierFlags::Option);
        spin(mtm, 0.15);
        let pasted = (0..30)
            .take_while(|_| {
                let before = left();
                app().set_pressing(1);
                let png = autoreleasepool(|_| board.dataForType(&NSString::from_str(uti::PNG)).map_or(0, |d| d.len()));
                png > 0 && wait(mtm, &|| left() < before)
            })
            .count();
        (whole && pasted == 30 && left() == 0, in_use())
    };
    let before = in_use();
    let rounds = [(); 5].map(|()| thirty());
    let after = footprint();
    let held = rounds.map(|(_, held)| held - before);
    let growth = held.windows(3).map(|w| w[2] - w[0]).fold(f64::INFINITY, f64::min);
    println!("     30 pictures pasted one by one: {after:.1} MB, and more in use after each time: {held:.2?}");
    check!("pictures are pasted one by one", rounds.iter().all(|(pasted, _)| *pasted));
    check!("each one only when it is asked for", growth < MAX_GROWTH_MB && after - open < 5.0);
    app().queue().stop();
}

/// Types two words that are many times in every text. Gives the memory with the
/// panel open on what they find, and the time a letter takes to be on the screen.
fn search(mtm: MainThreadMarker) -> (f64, f64) {
    autoreleasepool(|_| app().open_panel(false));
    let words = "testo prova";
    let mut typing: Vec<f64> = (1..=words.len())
        .map(|typed| {
            let t = std::time::Instant::now();
            autoreleasepool(|_| {
                app().with_panel(|p| p.type_text(&words[..typed]));
                app().with_panel(|p| p.windows().0.displayIfNeeded());
            });
            let took = t.elapsed().as_secs_f64() * 1000.0;
            spin(mtm, 0.05);
            took
        })
        .collect();
    spin(mtm, 0.5);
    let open = footprint();
    autoreleasepool(|_| app().close_panel());
    spin(mtm, 0.15);
    typing.sort_by(f64::total_cmp);
    (open, typing[typing.len() / 2])
}

// MARK: Languages

/// The texts of a window that are cut short or stick out of it.
fn cut(window: &NSWindow) -> Vec<String> {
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

fn says(view: &NSView, text: &str) -> bool {
    view.downcast_ref::<NSTextField>().is_some_and(|l| l.stringValue().to_string() == text)
        || view.subviews().iter().any(|v| says(&v, text))
}

/// Waits for the preview of the selected clip. Without it, says what there is.
fn see_preview(mtm: MainThreadMarker) {
    if preview(mtm).is_none() {
        let seen = app().with_panel(|p| (p.selected(), p.preview().map(|x| (x.clip(), x.is_large()))));
        panic!("no preview: {seen:?}");
    }
}

/// Opens every window in every language. With `dir` it also saves them.
fn languages(mtm: MainThreadMarker, data: &Path, dir: Option<&Path>) {
    /// Noon in Greenwich.
    const AUGUST_30: i64 = 1_788_091_200_000;
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    // The clip with the most facts and buttons: pinned, formatted, from a page. Its
    // date is the widest there is, or it would fit or not depending on the day.
    let at = system::day_start(AUGUST_30, 0) + (10 * 60 + 44) * 60_000;
    let page = "https://example.com/a";
    let reps = [(uti::TEXT, "Testo"), (uti::HTML, "<b>Testo</b>"), (uti::CHROMIUM_SOURCE, page)];
    let reps = reps.map(|(t, s)| Representation { item: 0, uti: t.into(), data: s.into() });
    let clip = Capture { reps: reps.into(), app_name: Some("Safari".into()), ..Capture::default() };
    let (clip, kind) = clip.normalize().expect("a clip");
    // Past the pasteboard, which only knows the present.
    let mut store = Store::open(&data.join("history.sqlite")).expect("the history");
    let [_, id] = [1, 2].map(|_| store.insert(&clip, kind, None, at).expect("stored").id);
    // And the image with the most buttons.
    let png = painting(400, 300, 1, NSBitmapImageFileType::PNG);
    let reps = [(uti::PNG, &png[..]), (uti::CHROMIUM_SOURCE, page.as_bytes())];
    let reps = reps.map(|(t, d)| Representation { item: 0, uti: t.into(), data: d.into() });
    let clip = Capture { reps: reps.into(), app_name: Some("Safari".into()), ..Capture::default() };
    let (clip, kind) = clip.normalize().expect("an image");
    let image = store.insert(&clip, kind, None, at - 1).expect("stored").id;
    store.set_image_text(image, Some("Testo")).expect("stored");
    // Enough of them not to be all listed when they are selected together.
    for i in 1..=12 {
        let (uti, kind) = if i == 1 { (uti::PNG, Kind::Image) } else { (uti::TEXT, Kind::Text) };
        let rep = Representation { item: 0, uti: uti.into(), data: format!("{i}").into() };
        store.insert(&Capture { reps: vec![rep], ..Capture::default() }, kind, None, at).expect("stored");
    }
    drop(store);
    app().toggle_pin(&[id]);
    app().toggle_pin(&[image]);
    let before = strings::language();
    for l in Language::ALL {
        let (mut wrong, mut astray) = (Vec::new(), false);
        let mut look = |windows: &[Retained<NSWindow>], name: &str| {
            wrong.extend(windows.iter().flat_map(|w| cut(w)));
            if let Some(dir) = dir {
                shoot(windows, &dir.join(format!("{}-{name}.png", l.code())));
            }
        };
        app().set_language(Some(l));
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        see_preview(mtm);
        for (paste_directly, paused) in [(false, true), (true, false), (false, false)] {
            app().apply(Settings { paste_directly, ..app().settings() });
            pause(paused);
            app().with_panel(|p| p.update_footer());
            // Drawn before the picture is taken.
            spin(mtm, 0.05);
            if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
                let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
                look(&windows, if paused { "paused" } else { "panel" });
                astray |= !lined_up();
            }
        }
        app().with_panel(|p| p.step(1));
        see_preview(mtm);
        if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
            look(&[Some(main), preview].into_iter().flatten().collect::<Vec<_>>(), "image");
        }
        // Some texts, which go together.
        app().with_panel(|p| {
            p.select_first();
            p.step(5);
            (0..2).for_each(|_| p.extend(true));
        });
        for (paste_directly, name) in [(true, "together-paste"), (false, "together")] {
            app().apply(Settings { paste_directly, ..app().settings() });
            app().with_panel(|p| p.update_preview());
            spin(mtm, 0.05);
            if let Some((main, Some(preview))) = app().with_panel(|p| p.windows()) {
                check!(
                    "three clips can be used together",
                    find::<NSButton>(&preview.contentView().expect("contents")).len() == 3
                );
                look(&[main, preview], name);
            }
        }
        app().with_panel(|p| {
            p.select_first();
            p.step(1);
        });
        // All of them, which do not go together.
        app().with_panel(|p| (1..13).for_each(|_| p.extend(true)));
        app().with_panel(|p| p.update_preview());
        spin(mtm, 0.05);
        if let Some((main, Some(preview))) = app().with_panel(|p| p.windows()) {
            look(&[main, preview], "several");
        }
        app().close_panel();
        // As narrow as it gets, with all of its buttons.
        let narrow = Arrangement { spot: Some((100_000, 100_000)), width: Some(1), height: Some(1) };
        let largest = Look { text_size: 150, ..Look::default() };
        app().apply(Settings { panel: narrow, look: largest, ..app().settings() });
        app().open_panel(false);
        // Every text there can be at the bottom.
        let all: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
        let [soon, tomorrow] = [1, 13].map(|hours| system::now() + hours * 3_600_000);
        let pauses = [Settings::UNTIL_RESUMED, Settings::UNTIL_NEXT_COPY, soon, tomorrow, 0];
        for (until, in_turn) in pauses.map(|p| (p, false)).into_iter().chain([(0, true)]) {
            app().pause_until(until);
            if in_turn {
                app().queue().start(&all, false);
            }
            spin(mtm, 0.05);
            if let Some((main, _)) = app().with_panel(|p| p.windows()) {
                look(&[main], if in_turn { "one-by-one" } else { "narrow" });
                astray |= !lined_up();
            }
        }
        // And the keys, whatever they are about.
        app().queue().stop();
        for (paste_directly, name) in [(true, "keys-paste"), (false, "keys")] {
            app().close_panel();
            app().apply(Settings { paste_directly, ..app().settings() });
            app().open_panel(false);
            let mut said = HashSet::new();
            for about in ["list", "title", "pinned", "pinned-apart", "clip", "together", "apart", "name"] {
                match about {
                    "title" => {
                        app().with_panel(|p| p.select_first());
                        press(mtm, 123, "\u{F702}", NSEventModifierFlags::empty());
                    }
                    "pinned" => {
                        press(mtm, 36, "\r", NSEventModifierFlags::empty());
                    }
                    "clip" => {
                        _ = app().with_panel(|p| {
                            p.select_first();
                            p.step(5);
                        })
                    }
                    "pinned-apart" | "together" => _ = app().with_panel(|p| p.extend(true)),
                    "apart" => _ = app().with_panel(|p| (0..12).for_each(|_| p.extend(true))),
                    "name" => {
                        app().with_panel(|p| p.select_first());
                        press(mtm, 15, "r", NSEventModifierFlags::Command);
                    }
                    _ => {}
                }
                spin(mtm, 0.03);
                said.insert(app().with_panel(|p| p.footer_text()).unwrap_or_default());
                let main = app().with_panel(|p| p.windows().0).expect("the panel is open");
                let least = main.minSize().width;
                look(&[main], &format!("{name}-{about}"));
                if least > 420.0 {
                    println!("     {}: {least} points for the keys", l.name());
                    astray = true;
                }
            }
            check!(format!("{} has keys for all that can be selected", l.name()), said.len() == 8);
            app().with_panel(|p| p.stop_naming(false));
        }
        app().with_panel(|p| p.select_first());
        press(mtm, 51, "\u{7f}", NSEventModifierFlags::Command);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            look(&[main], "deleted");
        }
        press(mtm, 6, "z", NSEventModifierFlags::Command);
        app().never_save_from("com.example.test", "Safari");
        spin(mtm, 0.05);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            look(&[main], "ignored");
        }
        press(mtm, 6, "z", NSEventModifierFlags::Command);
        for trouble in Trouble::ALL {
            app().troubles().set(trouble, true);
            app().with_panel(|p| p.show_passing(&trouble.text()));
            spin(mtm, 0.05);
            if let Some((main, _)) = app().with_panel(|p| p.windows()) {
                look(std::slice::from_ref(&main), &format!("trouble-{trouble:?}").to_lowercase());
                let (width, least) = (main.frame().size.width, main.minSize().width);
                check!(
                    format!("{}: {least} points are enough, {trouble:?}", l.name()),
                    least <= 420.0 && width >= least
                );
            }
            app().troubles().set(trouble, false);
        }
        app().with_panel(|p| p.show_passing(tr().copy_refused));
        spin(mtm, 0.05);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            look(&[main], "copy-refused");
        }
        app().queue().stop();
        // Nothing left, with the longest shortcut there can be.
        let every = modifier::CONTROL | modifier::OPTION | modifier::SHIFT | modifier::COMMAND;
        app().apply(Settings { hotkey: Hotkey { key_code: 111, modifiers: every }, ..app().settings() });
        app().delete(&all);
        spin(mtm, 0.05);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            let page = main.contentView().expect("contents");
            check!(format!("{} says how to begin", l.name()), says(&page, &(tr().then_press)("⌃⌥⇧⌘F12")));
            look(&[main], "empty");
        }
        MACCY.set(Some(data.join("no-maccy")));
        app().with_panel(|p| p.reload());
        spin(mtm, 0.05);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            check!(
                format!("{} offers the history of Maccy", l.name()),
                find::<NSButton>(&main.contentView().expect("contents"))
                    .iter()
                    .any(|b| b.title().to_string() == tr().import_from_maccy && !b.isHidden())
            );
            look(&[main], "empty-import");
        }
        app().undo();
        // The window of a text is never narrower than its buttons, and may be asking.
        app().apply(Settings { paste_directly: true, ..Settings::default() });
        app().with_panel(|p| p.select_first());
        press(mtm, 14, "e", NSEventModifierFlags::Command);
        for e in app().editors() {
            look(&[e.window()], "edit");
            e.text().setString(ns_string!("Altro"));
            e.window().performClose(None);
            spin(mtm, 0.05);
            check!(format!("{} asks before closing a text", l.name()), e.asks());
            look(&[e.window()], "discard");
            REFUSES.set(1);
            press_in(mtm, e.window(), 36, "\r", NSEventModifierFlags::Command);
            REFUSES.set(0);
            look(&[e.window()], "refused");
            e.window().close();
        }
        app().new_text();
        for e in app().editors().iter().filter(|e| !e.is_closed()) {
            spin(mtm, 0.05);
            look(&[e.window()], "new");
            e.text().setString(ns_string!("Altro"));
            e.window().performClose(None);
            spin(mtm, 0.05);
            look(&[e.window()], "new-discard");
            e.window().close();
        }

        app().open_settings();
        let mut rows = Vec::new();
        for (tab, name) in ["general", "appearance", "history", "privacy", "about"].iter().enumerate() {
            if let Some(p) = app().prefs() {
                p.select_tab(tab as isize);
                if tab == 0 {
                    app().apply(Settings { notify: true, ..app().settings() });
                    app().told_to_notify(false);
                    app().set_shortcut_refused(true);
                    p.show_refusal();
                    p.show_not_allowed();
                }
                spin(mtm, 0.3);
                look(&[p.window()], name);
                rows.extend(columns(&p.window()));
            }
        }
        // One line between names and controls, on all the pages.
        let [name, start, _] = rows[0];
        let still = rows.iter().all(|r| (r[0] - name).abs() < 0.5 && (r[1] - start).abs() < 0.5);
        let end = rows.iter().map(|r| r[2]).fold(0.0, f64::max);
        check!(format!("{}: names end at {name}, controls go from {start} to {end}", l.name()), still);
        check!("and stay in their column", end - start <= 302.5);
        if let Some(p) = app().prefs() {
            p.window().close();
        }
        MACCY.set(None);
        app().set_shortcut_refused(false);
        app().told_to_notify(true);
        app().apply(Settings::default());

        for place in [None, Some(Place::trusting(Path::new("/Applications/Copylatch.app"), ""))] {
            app().updates().offer(release("99.0.0"), place, true);
            if let Some(w) = app().updates().window() {
                spin(mtm, 0.1);
                look(&[w.window()], "update");
                w.set_busy(true);
                spin(mtm, 0.1);
                look(&[w.window()], "busy");
            }
            app().updates().close();
        }
        let by_hand = |title| uninstall::by_hand(mtm, title, tr().by_hand_detail);
        let damaged = |clips, kept: Option<PathBuf>| {
            let settings = kept.is_none();
            damage_alert(mtm, &Recovered { clips, kept, settings }, AUGUST_30)
        };
        let imported =
            |end| maccy::alert(mtm, &maccy::Outcome { new: 993, left: Left { private: 12, unwanted: 30 }, end });
        let question = Question::new(mtm);
        let alerts = [
            (question.alert.clone(), "uninstall"),
            (crate::app::clear_question(mtm), "clear"),
            (settings_file::question(mtm, true, true, true), "import"),
            (by_hand(tr().uninstall_by_hand), "uninstall-by-hand"),
            (
                uninstall::by_hand(mtm, tr().not_all_deleted, &uninstall::left("disk I/O error", Keep::default())),
                "uninstall-left",
            ),
            (damaged(961, Some("history".into())), "history-damaged"),
            (damaged(1000, None), "history-recovered"),
        ];
        // With one button there is nothing to choose, and any key will do.
        for (alert, name) in [
            (crate::app::cannot_open(mtm, "disk I/O error"), "cannot-open"),
            (crate::app::settings_alert(mtm), "settings-not-saved"),
            (crate::app::not_cleared(mtm, "disk I/O error"), "not-cleared"),
            (imported(End::Whole), "maccy"),
            (imported(End::NoRoom), "maccy-no-room"),
            (imported(End::Closed(Closed::Refused)), "maccy-refused"),
            (imported(End::Closed(Closed::Unknown)), "maccy-unknown"),
            (imported(End::Closed(Closed::Missing)), "maccy-empty"),
        ] {
            let window = shown(mtm, &alert);
            spin(mtm, 0.1);
            look(std::slice::from_ref(&window), name);
            window.orderOut(None);
        }
        for (alert, name) in alerts {
            let window = shown(mtm, &alert);
            spin(mtm, 0.1);
            look(std::slice::from_ref(&window), name);
            let escape = keys_of(&alert).last().is_some_and(|k| k == "\u{1b}");
            check!(format!("{}: escape leaves the question, {name}", l.name()), escape);
            if name == "uninstall" {
                let off = off_text(&window, &question);
                check!(format!("{}: its boxes are in line with the text ({off:.1})", l.name()), off.abs() < 0.6);
            }
            let title = alert.messageText().to_string();
            assert!(window.contentView().is_some_and(|v| says(&v, &title)), "the texts of an alert are not looked at");
            window.orderOut(None);
        }
        spin(mtm, 0.05);
        check!(format!("{} fits {}", l.name(), wrong.join(", ")), wrong.is_empty());
        check!("with the filters in line with the list", !astray);
    }

    // The menu in the settings changes the texts right away.
    app().set_language(Some(Language::English));
    app().open_settings();
    let place = app().prefs().map(|p| p.window().frame().origin);
    if let Some(p) = app().prefs() {
        p.select_tab(0);
        p.choose_language(Language::Japanese as isize + 1);
    }
    spin(mtm, 0.1);
    check!("choosing a language changes the texts", tr().open_settings == "設定…");
    let window = app().prefs().map(|p| p.window());
    let page = window.as_ref().filter(|w| w.isVisible()).and_then(|w| w.contentView());
    check!("and the open window", page.is_some_and(|p| says(&p, "言語:")));
    check!("which stays where it was", window.map(|w| w.frame().origin.x) == place.map(|p| p.x));
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    spin(mtm, 0.6);
    // Kept under the name of this program, far from the settings of the real app.
    strings::remember(Some(Language::Polish));
    strings::speak(None);
    let kept = strings::choice() == Some(Language::Polish) && strings::language() == Language::Polish;
    strings::remember(None);
    check!("the choice is kept, and can be taken back", kept && strings::choice().is_none());
    app().set_language(Some(before));
}

// MARK: Screenshots

fn screenshots(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    unpin_all();
    app().store().clear().expect("cleared");
    // Where the pointer happens to be must not decide where windows go.
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let t = |s: &'static str| -> &'static [u8] { s.as_bytes() };
    copy(mtm, board, "Notes", &[&[(uti::TEXT, t("Best regards,\nThe Copylatch team"))]]);
    let pin = app().store().rows(&Query::default(), None).expect("rows")[0].id;
    app().toggle_pin(&[pin]);
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, t("file:///tmp/Quarterly%20report.pdf"))]]);
    copy(mtm, board, "Mail", &[&[(uti::TEXT, t("Lunch on Thursday at 12:30, usual place?"))]]);
    for _ in 0..3 {
        copy(mtm, board, "Terminal", &[&[(uti::TEXT, t("git commit -m \"First release\""))]]);
    }
    copy(mtm, board, "Safari", &[&[(uti::TEXT, t("https://example.com/articles/clipboard"))]]);
    let png = painting(2560, 1440, 4, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), (uti::CHROMIUM_SOURCE, t("https://example.com/dashboard"))]]);

    let ns = NSApplication::sharedApplication(mtm);
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        app().open_panel(false);
        spin(mtm, 0.6);
        if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
            let path = dir.join(format!("panel-opened-{name}.png"));
            check!(format!("screenshot: panel just opened, {name}"), preview.is_none() && shoot(&[main], &path));
        }
        app().with_panel(|p| p.select_first());
        press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty());
        spin(mtm, 0.6);
        if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
            let windows: Vec<Retained<NSWindow>> = [Some(main), preview].into_iter().flatten().collect();
            let path = dir.join(format!("panel-{name}.png"));
            check!(format!("screenshot: panel, {name}"), shoot(&windows, &path));
        }
        app().close_panel();
        spin(mtm, 0.2);
    }
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        app().open_panel(false);
        spin(mtm, 0.3);
        let shot = |what: &str| {
            spin(mtm, 0.5);
            let windows = app().with_panel(|p| p.windows()).map(|(main, side)| [Some(main), side]);
            let windows: Vec<_> = windows.into_iter().flatten().flatten().collect();
            let path = dir.join(format!("panel-{what}-{name}.png"));
            check!(format!("screenshot: {what}, {name}"), windows.len() == 2 && shoot(&windows, &path));
        };
        // Out of order: the text at the bottom, the link, and one from the terminal.
        for row in [6, 4, 5] {
            app().with_panel(|p| p.click(row, NSEventModifierFlags::Command));
        }
        shot("several");
        // What was done, at the bottom. The name of the app may take more room than there is.
        let bottom = |what: &str| {
            spin(mtm, 0.5);
            let main = app().with_panel(|p| p.windows().0).expect("the panel is open");
            let path = dir.join(format!("panel-{what}-{name}.png"));
            check!(format!("screenshot: {what}, {name}"), shoot(&[main], &path));
        };
        press(mtm, 51, "\u{7f}", NSEventModifierFlags::Command);
        bottom("deleted");
        press(mtm, 6, "z", NSEventModifierFlags::Command);
        app().never_save_from("com.example.test", "Safari");
        bottom("ignored");
        press(mtm, 6, "z", NSEventModifierFlags::Command);
        app().with_panel(|p| p.click(3, NSEventModifierFlags::Command));
        shot("mixed");
        app().close_panel();
        spin(mtm, 0.2);
    }
    footers(mtm, dir);
    ns.setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameAqua")).as_deref());
    app().open_panel(false);
    preview(mtm);
    // After a title, the pinned text and another title.
    app().with_panel(|p| p.point_at_row(3));
    let large = resized(mtm, true).is_some();
    if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
        let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
        check!("screenshot: panel, large picture", large && shoot(&windows, &dir.join("panel-picture.png")));
    }
    app().close_panel();
    let before = app().settings();
    let panel = Arrangement { spot: Some((50_000, 100_000)), width: Some(620), height: Some(420) };
    app().apply(Settings { panel, ..before.clone() });
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    spin(mtm, 0.6);
    if let Some((main, _)) = app().with_panel(|p| p.windows()) {
        check!("screenshot: panel, another size", shoot(&[main], &dir.join("panel-resized.png")));
    }
    app().close_panel();
    let compact = Look { theme: Theme::Light, tint: Tint::Purple, lines: 1, text_size: 100 };
    let large = Look { theme: Theme::Dark, tint: Tint::Orange, lines: 3, text_size: 130 };
    for (name, look) in [("compact", compact), ("large", large)] {
        app().apply(Settings { look, ..before.clone() });
        app().open_panel(false);
        spin(mtm, 0.6);
        if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
            let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
            check!(format!("screenshot: panel, {name}"), shoot(&windows, &dir.join(format!("panel-{name}.png"))));
        }
        app().close_panel();
    }
    app().apply(before.clone());
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        app().open_panel(false);
        app().with_panel(|p| p.type_text("lunch"));
        press(mtm, 14, "e", NSEventModifierFlags::Command);
        spin(mtm, 0.6);
        for e in app().editors() {
            check!(format!("screenshot: text, {name}"), shoot(&[e.window()], &dir.join(format!("edit-{name}.png"))));
            e.text().setString(ns_string!("Lunch on Friday at 12:30, usual place?"));
            e.window().performClose(None);
            spin(mtm, 0.2);
            check!(
                format!("screenshot: question, {name}"),
                shoot(&[e.window()], &dir.join(format!("edit-{name}-question.png")))
            );
            REFUSES.set(1);
            press_in(mtm, e.window(), 36, "\r", NSEventModifierFlags::Command);
            REFUSES.set(0);
            spin(mtm, 0.1);
            check!(
                format!("screenshot: refused, {name}"),
                shoot(&[e.window()], &dir.join(format!("edit-{name}-refused.png")))
            );
            e.window().close();
        }
        app().new_text();
        for e in app().editors().iter().filter(|e| !e.is_closed()) {
            spin(mtm, 0.6);
            check!(format!("screenshot: new text, {name}"), shoot(&[e.window()], &dir.join(format!("new-{name}.png"))));
            e.name_field().expect("a field").setStringValue(ns_string!("Quote reply"));
            e.text().setString(ns_string!("Good morning,\nhere is the quote you asked for.\n\nKind regards"));
            e.text().didChangeText();
            spin(mtm, 0.2);
            let path = dir.join(format!("new-{name}-written.png"));
            check!(format!("screenshot: new text, written, {name}"), shoot(&[e.window()], &path));
            e.window().close();
        }
        spin(mtm, 0.2);
    }
    ns.setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameAqua")).as_deref());
    // Two names, and one being written.
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    app().rename(ids[0], "Email signature");
    app().rename(ids[1], "Dashboard, before the summer");
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        for (state, typed) in [("empty", ""), ("written", "Work address")] {
            app().open_panel(false);
            app().with_panel(|p| p.select_first());
            [0; 4].iter().for_each(|_| press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty()));
            press(mtm, 15, "r", NSEventModifierFlags::Command);
            write(typed);
            spin(mtm, 0.6);
            if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
                let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
                let path = dir.join(format!("name-{name}-{state}.png"));
                check!(format!("screenshot: name, {state}, {name}"), shoot(&windows, &path));
            }
            press(mtm, 53, "\u{1b}", NSEventModifierFlags::empty());
            app().close_panel();
            spin(mtm, 0.2);
        }
    }
    ns.setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameAqua")).as_deref());
    ids.iter().for_each(|id| app().rename(*id, ""));
    by_hand(|| {
        let texts =
            ["https://example.com/calendar", "Via Garibaldi 12, second floor", "IT60 X054 2811 1010 0000 0123 456"];
        let pins = texts.map(|text| {
            copy(mtm, board, if text.starts_with("https") { "Safari" } else { "Notes" }, &[&[(uti::TEXT, t(text))]]);
            let rows = app().store().rows(&Query::default(), None).expect("rows");
            let id = rows.iter().find(|r| !r.pinned).expect("the new clip").id;
            app().toggle_pin(&[id]);
            id
        });
        app().open_panel(false);
        app().with_panel(|p| p.point_at_row(4));
        spin(mtm, 0.6);
        let hand = pull_row(mtm, 4, 12.0).expect("a drag");
        hand.over(down_row(2, 0.4));
        spin(mtm, 0.6);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            check!("screenshot: moving a pinned clip", shoot(&[main], &dir.join("panel-order.png")));
        }
        hand.release();
        app().close_panel();
        pins.iter().for_each(|id| app().delete(&[*id]));
    });
    // More clips than the panel can show at once.
    let more = [
        ("Notes", "Passport, charger, headphones, the book for Anna"),
        ("Safari", "https://example.com/recipes/lemon-cake"),
        ("Terminal", "cargo test --workspace"),
        (
            "Mail",
            "Thanks, the second draft reads much better. I would only shorten the ending, and then it is ready to go.",
        ),
        ("Notes", "Via Garibaldi 12, second floor"),
        ("Safari", "https://example.com/trains/timetable?from=Turin"),
        ("Mail", "See you on Monday"),
    ];
    for (app, text) in more {
        copy(mtm, board, app, &[&[(uti::TEXT, t(text))]]);
    }
    let png = painting(1200, 1200, 2, NSBitmapImageFileType::PNG);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), (uti::CHROMIUM_SOURCE, t("https://example.com/logo"))]]);
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, t("file:///tmp/Holiday%20photos.zip"))]]);
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        app().open_panel(false);
        spin(mtm, 0.6);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            check!(format!("screenshot: full, {name}"), shoot(&[main], &dir.join(format!("panel-full-{name}.png"))));
        }
        app().with_panel(|p| p.type_text("on"));
        spin(mtm, 0.6);
        if let Some((main, _)) = app().with_panel(|p| p.windows()) {
            check!(
                format!("screenshot: search, {name}"),
                shoot(&[main], &dir.join(format!("panel-search-{name}.png")))
            );
        }
        app().close_panel();
    }
    ns.setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameAqua")).as_deref());
    app().apply(Settings { panel, ..before.clone() });
    app().open_settings();
    if let Some(p) = app().prefs() {
        spin(mtm, 0.4);
        check!("screenshot: panel moved", shoot(&[p.window()], &dir.join("settings-moved.png")));
        app().apply(Settings { paste_directly: true, ..before });
        p.refresh();
        spin(mtm, 0.4);
        check!("screenshot: pasting on", shoot(&[p.window()], &dir.join("settings-pasting.png")));
        app().apply(Settings { paste_directly: false, ..app().settings() });
        p.refresh();
    }
    for (i, name) in ["general", "appearance", "history", "privacy", "about"].iter().enumerate() {
        if let Some(p) = app().prefs() {
            p.select_tab(i as isize);
            spin(mtm, 0.6);
            check!(format!("screenshot: {name}"), shoot(&[p.window()], &dir.join(format!("settings-{name}.png"))));
        }
    }
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
        let bundle = Path::new("/Applications/Copylatch.app");
        app().updates().offer(release("99.0.0"), Some(Place::trusting(bundle, "")), true);
        if let Some(w) = app().updates().window() {
            spin(mtm, 0.6);
            check!(
                format!("screenshot: update, {name}"),
                shoot(&[w.window()], &dir.join(format!("update-{name}.png")))
            );
            w.set_busy(true);
            spin(mtm, 0.4);
            check!(format!("screenshot: busy, {name}"), shoot(&[w.window()], &dir.join(format!("busy-{name}.png"))));
        }
        app().updates().close();
        let window = shown(mtm, &Question::new(mtm).alert);
        spin(mtm, 0.4);
        let path = dir.join(format!("uninstall-{name}.png"));
        check!(format!("screenshot: uninstall, {name}"), shoot(std::slice::from_ref(&window), &path));
        window.orderOut(None);
        spin(mtm, 0.2);
    }
    color_shots(mtm, board, dir);
    row_shots(mtm, board, dir);
    contrast_shots(mtm, board, dir);
    empty_shots(mtm, dir);
}

/// The panel with Increase Contrast, also while it filters and marks what it found.
fn contrast_shots(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    app().store().clear().expect("cleared");
    for s in ["#FF8800", "Lunch on Thursday at 12:30", "Notes for Friday", "The notes of the meeting"] {
        copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    }
    let before = app().settings();
    let real = increase_contrast(true);
    for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        app().apply(Settings { look: Look { theme, ..Look::default() }, ..before.clone() });
        app().open_panel(false);
        for state in ["", "-several", "-search"] {
            if state == "-search" {
                app().with_panel(|p| p.set_filter(1));
                app().with_panel(|p| p.type_text("notes"));
            }
            app().with_panel(|p| p.select_first());
            if state == "-several" {
                (0..2).for_each(|_| press(mtm, 125, "\u{F701}", NSEventModifierFlags::Shift));
            }
            spin(mtm, 0.4);
            if let Some((main, preview)) = app().with_panel(|p| p.windows()) {
                let windows: Vec<_> = [Some(main), preview].into_iter().flatten().collect();
                let path = dir.join(format!("panel-contrast{state}-{name}.png"));
                check!(format!("screenshot: more contrast{state}, {name}"), shoot(&windows, &path));
            }
        }
        app().close_panel();
    }
    answer_setting(sel!(accessibilityDisplayShouldIncreaseContrast), real);
    app().apply(before);
}

/// The panel of the first launch, and the same one while Copylatch is paused.
fn empty_shots(mtm: MainThreadMarker, dir: &Path) {
    delete_all();
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        let look = NSAppearance::appearanceNamed(&NSString::from_str(look));
        NSApplication::sharedApplication(mtm).setAppearance(look.as_deref());
        app().open_panel(false);
        for (paused, state) in [(false, "empty"), (true, "empty-paused")] {
            pause(paused);
            spin(mtm, 0.4);
            let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
            let path = dir.join(format!("panel-{state}-{name}.png"));
            check!(format!("screenshot: {state}, {name}"), shoot(&[window], &path));
        }
        pause(false);
        app().close_panel();
        spin(mtm, 0.2);
    }
}

/// The buttons in the footer, all three of them, in every state.
fn footers(mtm: MainThreadMarker, dir: &Path) {
    let before = app().settings();
    let panel = Arrangement { spot: Some((50_000, 100_000)), ..Arrangement::default() };
    app().apply(Settings { panel, ..before.clone() });
    for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
        let look = NSAppearance::appearanceNamed(&NSString::from_str(look));
        NSApplication::sharedApplication(mtm).setAppearance(look.as_deref());
        app().open_panel(false);
        let all = app().with_panel(|p| p.footer_buttons()).expect("the panel is open");
        for state in ["rest", "hover", "pressed", "paused", "next-copy", "not-saved"] {
            app().troubles().set(Trouble::Copy, state == "not-saved");
            point(&all[0], state == "hover" || state == "pressed");
            all[0].highlight(state == "pressed");
            app().pause_until(match state {
                "paused" => Settings::UNTIL_RESUMED,
                "next-copy" => Settings::UNTIL_NEXT_COPY,
                _ => 0,
            });
            spin(mtm, 0.5);
            let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
            let path = dir.join(format!("buttons-{name}-{state}.png"));
            check!(format!("screenshot: buttons, {state}, {name}"), shoot(&[window], &path));
        }
        app().troubles().set(Trouble::Copy, false);
        pause(false);
        app().close_panel();
        spin(mtm, 0.2);
    }
    app().apply(before);
}

/// Saves our own windows, shadows and translucency included.
fn shoot(windows: &[Retained<NSWindow>], path: &Path) -> bool {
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
