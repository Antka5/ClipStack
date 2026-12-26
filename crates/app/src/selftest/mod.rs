//! Drives the real app without touching the user's desktop: a private
//! pasteboard, a temporary history, no hotkey and no synthetic keys.
//!
//! `--self-test DIR` checks behaviour and saves screenshots in DIR.
//! `--self-test --languages DIR` looks for texts that do not fit, in every
//! language, and saves every window in DIR.
//! `--self-test --memory` measures memory with a thousand clips. `--import` measures only an
//! import.
//! `--self-test --speed` measures how much work the panel is, and fails above the limits.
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

use crate::app::{App, app};
use crate::maccy;
use arrivals::arriving;
use block2::RcBlock;
use clips::{choosing, deleting, selecting, undoing};
use copies::{behaviour, hiding, odd_copies, pausing, skipping, slow_apps};
use editing::{dates, editing, in_the_search, leaving, naming, writing};
use footer::answering;
use helpers::{GIVER, Hand, by_hand, give};
pub use helpers::{copy, drawing, press, spin, wait};
use history::{being_alone, clearing, failing, importing, old_name, recovering};
use look::{aligning, buttons, colors, contrasts, looks, marking, recoloring};
use memory::{measure, measure_import, measure_large, measure_reading, share_menu};
use objc2::rc::Retained;
use objc2::runtime::{Bool, Imp, Sel};
use objc2::{ClassType, MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDidBecomeActiveNotification, NSPanel, NSPasteboard,
    NSWindow, NSWindowDidBecomeKeyNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSString};
use opening::opening;
use pasting::{aiming, in_turn, sharing};
use preview::{arranging, decoding, pictures, pointing, previewing, reading};
use rows::{folding, gliding, grouping, ordering, typing};
use screenshots::{languages, screenshots};
use settings::{commands, confirming, menu_bar, menus, notifying, other_keyboards, settings_pages, welcoming};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::Mutex;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32};
use steering::{holding, real_keys, steering, target};
use updates::{downloading, giving_back, login_item, moving, replacing, uninstalling, updates};
use voice::{exploring, names, speaking, telling};

/// The last process started to share something.
pub static HELPER: AtomicU32 = AtomicU32::new(0);

/// How many times several clips were looked up in the history to know what they are.
pub static SUMS: AtomicU32 = AtomicU32::new(0);

/// How many times one clip was looked up to know what its keys do.
pub static TRAITS: AtomicU32 = AtomicU32::new(0);

/// How many rows were made, and how many titles laid out to find the words of a search.
pub static CELLS: AtomicU32 = AtomicU32::new(0);
pub static TITLES: AtomicU32 = AtomicU32::new(0);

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

// After `check!`, or they would not see it.
mod arrivals;
mod clips;
mod copies;
mod editing;
mod footer;
mod helpers;
mod history;
mod leftovers;
mod look;
mod memory;
mod opening;
mod pasting;
mod preview;
mod rows;
mod screenshots;
mod settings;
mod speed;
mod steering;
mod updates;
mod voice;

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

/// Whether the windows are out of sight, while somebody may be using this Mac.
pub fn is_hidden() -> bool {
    HIDDEN.get()
}

/// Hidden windows refuse the keyboard, whoever offers it: `makeKeyWindow`, a click, or macOS
/// when another one closes. What is typed goes to the window that has it, also while another
/// app is in front, so whoever is using this Mac would lose letters. `KeyPanel` has an answer
/// of its own, and gives the same. If one gets it all the same, the tests end there.
fn refuse_the_keyboard() {
    extern "C-unwind" fn never(_: &NSWindow, _: Sel) -> Bool {
        Bool::NO
    }
    for class in [NSWindow::class(), NSPanel::class()] {
        let method = class.instance_method(sel!(canBecomeKeyWindow)).expect("a method");
        // SAFETY: `Imp` stands for a function of any type, and this one has the right type.
        unsafe {
            method.set_implementation(std::mem::transmute::<extern "C-unwind" fn(&NSWindow, Sel) -> Bool, Imp>(never))
        };
    }
    let taken = RcBlock::new(|_: NonNull<NSNotification>| give_up("a hidden window took the keyboard"));
    // SAFETY: the names are AppKit's own, and the block needs nothing. It stays until the end.
    unsafe {
        // Active is also who has the keyboard while another app is in front.
        for news in [NSWindowDidBecomeKeyNotification, NSApplicationDidBecomeActiveNotification] {
            let center = NSNotificationCenter::defaultCenter();
            std::mem::forget(center.addObserverForName_object_queue_usingBlock(Some(news), None, None, &taken));
        }
    }
}

/// Ends the tests at once: from here on they would harm somebody.
fn give_up(why: &str) -> ! {
    println!("FAIL {why}: the tests stop here");
    std::process::exit(3);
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

/// What is done for the pictures of the preview. Beyond so many the thread waits before it
/// decodes, and so does the reading of a piece.
pub struct Pictures {
    pub decoded: AtomicU32,
    /// Of the last one.
    pub clip: AtomicI64,
    pub most_decoded: AtomicU32,
    pub pieces: AtomicU32,
    pub most_pieces: AtomicU32,
}

pub static PICTURES: Pictures = Pictures {
    decoded: AtomicU32::new(0),
    clip: AtomicI64::new(0),
    most_decoded: AtomicU32::new(u32::MAX),
    pieces: AtomicU32::new(0),
    most_pieces: AtomicU32::new(u32::MAX),
};

pub fn hold_picture(clip: i64) {
    PICTURES.clip.store(clip, Relaxed);
    let nth = PICTURES.decoded.fetch_add(1, Relaxed) + 1;
    while nth > PICTURES.most_decoded.load(Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Whether another piece may be read.
pub fn next_piece() -> bool {
    let may = PICTURES.pieces.load(Relaxed) < PICTURES.most_pieces.load(Relaxed);
    PICTURES.pieces.fetch_add(u32::from(may), Relaxed);
    may
}

/// How many steps of an import may go on, or it would be over before anyone looks.
static STEPS: AtomicU32 = AtomicU32::new(u32::MAX);

/// How many were ready.
static GIVEN: AtomicU32 = AtomicU32::new(0);

pub fn imported(outcome: maccy::Outcome) {
    IMPORTED.set(Some(outcome));
}

/// Whether the thread of the small pictures waits, whether it can start, and what each one
/// was given, while a step looks at it.
static HOLD_THUMBS: AtomicBool = AtomicBool::new(false);
static NO_THUMBS: AtomicBool = AtomicBool::new(false);
static THUMBS: Mutex<Option<Vec<Vec<i64>>>> = Mutex::new(None);

pub fn hold_thumbs(ids: Vec<i64>) {
    if let Some(all) = THUMBS.lock().expect("the list").as_mut() {
        all.push(ids);
    }
    while HOLD_THUMBS.load(Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

pub fn no_thumbs() -> bool {
    NO_THUMBS.load(Relaxed)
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

/// The place of a name given by hand among those there are.
fn place(names: &[&str], name: &str) -> usize {
    names.iter().position(|n| *n == name).unwrap_or_else(|| {
        println!("there is no step called {name}");
        std::process::exit(2);
    })
}

pub fn run(mtm: MainThreadMarker) {
    let args: Vec<String> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let (memory, keys, share) = (has("--memory"), has("--keys"), has("--share-menu"));
    // The target of `--keys` has to get them.
    let seen = ["--target", "--demo", "--listing", "--visible"].iter().any(|flag| has(flag));
    HIDDEN.with(|h| h.set(!keys && !share && !seen));
    let ns = NSApplication::sharedApplication(mtm);
    if is_hidden() {
        refuse_the_keyboard();
    }
    if has("--target") {
        return target(mtm);
    }
    if let Some(at) = args.iter().position(|a| a == GIVER) {
        return give(mtm, &args[at + 1..]);
    }
    if let Some(at) = args.iter().position(|a| a == "--limits") {
        return speed::write_limits(&args[at + 1..]);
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

    let name = leftovers::new_name();
    let dir = std::env::temp_dir().join(&name);
    // A name of its own: "unique" names collide when tests run in parallel.
    let board = NSPasteboard::pasteboardWithName(&NSString::from_str(&name));
    let given = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
    // The last word, unless it belongs to the one before.
    let shots =
        args.last().filter(|_| !["--only", "--from", "--until", "--again"].iter().any(|f| given(f) == args.last()));
    let shots = shots.filter(|a| !a.starts_with("--")).map(PathBuf::from);
    let start = || {
        leftovers::clean_up(&std::env::temp_dir());
        leftovers::make(&dir);
        App::start(mtm, dir.clone(), board.clone(), keys).expect("the app starts");
        if let Some(shots) = &shots {
            std::fs::create_dir_all(shots).expect("screenshot folder");
        }
    };
    // The others look first at the names given by hand, and make nothing if one is wrong.
    if memory || keys || share || ["--demo", "--listing", "--languages"].iter().any(|f| has(f)) {
        start();
    }
    let mut slow = 0;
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
    } else if has("--speed") {
        let only = given("--only").map(|names| names.split(',').map(|n| place(&speed::names(), n)).collect());
        let again = given("--again").map_or(1, |n| n.parse().expect("how many times"));
        start();
        slow = speed::speed(speed::Speed::new(only, again, !has("--unjudged")), mtm, &board, &dir);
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
            ("decoding", &|| decoding(mtm, &board, &dir)),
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
            ("answering", &|| answering(mtm, &board, &dir, shots.as_deref())),
            ("holding", &|| holding(mtm, &board)),
            ("buttons", &|| buttons(mtm)),
            ("looks", &|| looks(mtm, &board)),
            ("contrasts", &|| contrasts(mtm, &board)),
            ("recoloring", &|| recoloring(mtm, &board)),
            ("aligning", &|| aligning(mtm, &board)),
            ("grouping", &|| grouping(mtm, &board, &dir)),
            ("folding", &|| folding(mtm, &board, shots.as_deref())),
            ("typing", &|| by_hand(|| typing(mtm, &board, &dir))),
            ("opening", &|| opening(mtm, &board)),
            ("gliding", &|| gliding(mtm, &board)),
            ("arriving", &|| arriving(mtm, &board, &dir)),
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
            ("tidying", &|| leftovers::tidying(&dir)),
            ("limits", &speed::limiting),
            ("clearing", &|| clearing(mtm, &board, &dir)),
            ("recovering", &|| recovering(mtm, &board, &dir)),
            // The last one: it takes the history away.
            ("uninstalling", &|| uninstalling(mtm, &board, &dir)),
        ];
        // `--only editing,naming` runs those and nothing else. `--from` begins at a step and
        // `--until` ends before one, so that two Macs can share all of them.
        let names: Vec<&str> = steps.iter().map(|(n, _)| *n).collect();
        if has("--steps") {
            return names.iter().for_each(|n| println!("{n}"));
        }
        let place = |name: &str| place(&names, name);
        let only: Option<Vec<usize>> = given("--only").map(|names| names.split(',').map(place).collect());
        let (from, until) =
            (given("--from").map_or(0, |n| place(n)), given("--until").map_or(steps.len(), |n| place(n)));
        start();
        for (i, (_, step)) in steps.iter().enumerate().take(until).skip(from) {
            if only.as_ref().is_none_or(|o| o.contains(&i)) {
                step();
            }
        }
    }
    // SAFETY: gives the private pasteboard back to the system.
    let _: () = unsafe { msg_send![&*board, releaseGlobally] };
    leftovers::remove(&dir);
    let failed = FAILED.with(Cell::get);
    println!("{}", if failed == 0 { "all good".to_string() } else { format!("{failed} failed") });
    std::process::exit(speed::ending(failed, slow));
}
