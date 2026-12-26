//! Owns the history and connects pasteboard, menu bar icon, panel and settings.

use crate::alone;
use crate::editor::{self, Editor};
use crate::incoming::{self, Answer, Copy, Progress, Reply, Request};
use crate::login;
use crate::maccy::Import;
use crate::panel::{Change, Panel};
use crate::pasteboard::{self, Origin};
use crate::prefs::Prefs;
use crate::queue::Queue;
use crate::reader::Reader;
use crate::settings_file;
use crate::share::{self, Contents, Shares};
use crate::sounds::{self, Sound};
use crate::strings::{self, Language, tr};
use crate::system::{self, Moment, RegisteredHotkey};
use crate::trouble::{Trouble, Troubles};
use crate::uninstall;
use crate::update::Updates;
use crate::views::MenuIcon;
use crate::{views, voice};
use copylatch_core::classify::is_image;
use copylatch_core::secrets::{self, Secret};
use copylatch_core::store::Thumbnail;
use copylatch_core::{
    Arrangement, Capture, Clip, Hotkey, Keep, Kind, Look, Recovered, Representation, Retention, Settings, Store, Sum,
    Together, several, text, uti,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSAccessibility;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSApplication, NSApplicationActivationPolicy,
    NSApplicationDelegate, NSApplicationTerminateReply, NSApplicationWillTerminateNotification, NSBeep,
    NSCellImagePosition, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSHapticFeedbackManager,
    NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime, NSHapticFeedbackPerformer, NSMenu, NSMenuItem,
    NSModalResponseOK, NSPasteboard, NSRunningApplication, NSSavePanel, NSScreen, NSSound, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength, NSWindow, NSWorkspace, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification,
};
use objc2_foundation::{
    NSArray, NSBundle, NSError, NSNotification, NSNotificationCenter, NSObject, NSObjectNSDelayedPerforming,
    NSObjectProtocol, NSRect, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer, NSURL, ns_string,
};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest, UNUserNotificationCenter,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// The file with clips and settings, in the folder of the app.
const HISTORY: &str = "history.sqlite";
const CHECK_EVERY: f64 = 0.5;
/// Seconds the icon shows a copy. Less than between two looks at the pasteboard, so that
/// two copies are two signs.
const SHOW_COPIED: f64 = 0.45;
/// Seconds. A notification has the beginning of what was copied, and would stay in
/// Notification Center for everybody to read.
const SHOW_NOTIFICATION: f64 = 5.0;
/// Seconds. By then the app behind has got what we pasted.
const PASTED_AFTER: f64 = 0.5;
const PURGE_EVERY_MS: i64 = 10 * 60 * 1000;
const ERASE_AGAIN_AFTER: Duration = Duration::from_secs(10 * 60);
/// How long erasing may keep the app busy at once. One or two clips take less.
const ERASE_FOR: Duration = Duration::from_millis(50);
/// Seconds left to everything else before it goes on.
const ERASE_PAUSE: f64 = 0.02;
/// How long quitting waits for a history that is being cleared. The next launch goes on.
const ERASE_LAST: Duration = Duration::from_secs(5);
/// Bytes of formatted text without a plain one in which keys are looked for.
const MOST_FORMATTED: usize = 1_000_000;
/// The same for clips that were deleted, which would come back. Far more than they take:
/// quitting must end also when something that nobody thought of goes wrong.
const DELETE_LAST: Duration = Duration::from_secs(30);
const HOUR_MS: i64 = 60 * 60 * 1000;
/// The most apps that may keep us waiting for a copy at the same time.
const MOST_WAITING: usize = 4;
/// How long the panel waits for the last copy. An app that is not busy takes much less.
const LAST_COPY: Duration = Duration::from_millis(30);

/// Its name for macOS.
const NOTIFICATION: &str = "copy";

thread_local! {
    static APP: OnceCell<&'static App> = const { OnceCell::new() };
}

/// The running app. Lives until the process ends.
pub fn app() -> &'static App {
    APP.with(|a| *a.get().expect("the app is created before any callback"))
}

/// A copy that a thread is reading.
struct Reading {
    /// The change count of the pasteboard. No two copies have the same.
    count: isize,
    taken: Taken,
    /// Where it was copied.
    origin: Origin,
    /// What was to be saved then.
    pictures: bool,
    files: bool,
    since: Instant,
    progress: Progress,
    /// It is not to be stored: the question is whether it is the copy to leave out.
    asks: bool,
    /// False once the history was cleared, or the question does not matter any more.
    wanted: bool,
}

/// The moment of a copy, which may be read much later.
#[derive(Clone, Copy)]
struct Taken {
    /// By the clock.
    at: i64,
    /// By the one that nobody can put back.
    steady: i64,
    /// Whether keys were to be hidden.
    hides: bool,
}

/// Whether to apply the limits, this long after the last time. A clock moved back makes
/// it negative.
fn purge_due(elapsed: i64) -> bool {
    !(0..=PURGE_EVERY_MS).contains(&elapsed)
}

/// What ⌘Z can take back while the panel is open.
enum Undo {
    /// Clips left out of the list and still in the history, until the panel has closed.
    Deleted(Vec<i64>),
    /// Clips that got a pin and went under the folded title, out of sight.
    Pinned(Vec<i64>),
    /// An app whose copies are no longer saved.
    /// Its hidden clips go with it, and are out of the list too.
    Ignored { id: String, name: String, hidden: Vec<i64> },
}

impl Undo {
    /// What the footer says of it.
    fn said(&self) -> String {
        match self {
            Undo::Deleted(ids) => several_clips(tr().did_delete, ids.len()),
            Undo::Pinned(ids) => several_clips(tr().did_pin, ids.len()),
            Undo::Ignored { name, .. } => (tr().did_ignore)(name),
        }
    }
}

/// What waits for an answer about the texts that were changed and not saved.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Leaving {
    /// macOS is waiting too.
    Quitting,
    Uninstalling,
    /// Before the new version is downloaded.
    Updating,
}

pub struct Ivars {
    store: RefCell<Store>,
    settings: RefCell<Settings>,
    dir: PathBuf,
    board: Retained<NSPasteboard>,
    /// False in self-tests: no hotkey, no synthetic keys, no sounds, no pointer.
    live: bool,
    seen: Cell<isize>,
    /// The last clip that was on the pasteboard, and the change count of that moment.
    current: Cell<Option<(isize, i64)>>,
    /// The clips that came or were used after a copy that is still being read, with the
    /// change count of that moment.
    latest: RefCell<Vec<(isize, i64)>>,
    /// The change count when our own files were put on the pasteboard, if ever.
    lent: Cell<Option<isize>>,
    front: RefCell<Origin>,
    status: RefCell<Option<Retained<NSStatusItem>>>,
    /// The icon is showing that something was copied.
    copied: Cell<bool>,
    hotkey: RefCell<Option<RegisteredHotkey>>,
    panel: RefCell<Option<Retained<Panel>>>,
    /// How many times the panel of the first launch has looked for the icon, while it waits.
    welcoming: Cell<Option<u32>>,
    /// Closed, but possibly still on the call stack: freed on the next turn.
    closing: RefCell<Option<Retained<Panel>>>,
    closing_prefs: RefCell<Option<Retained<Prefs>>>,
    /// One for each text being changed. The closed ones are freed later too.
    editors: RefCell<Vec<Retained<Editor>>>,
    prefs: RefCell<Option<Retained<Prefs>>>,
    /// The page the settings open on: the last one seen, until the app quits.
    settings_page: Cell<isize>,
    /// The last sound played. Released any earlier, it would stop halfway.
    playing: RefCell<Option<(&'static str, Retained<NSSound>)>>,
    updates: Updates,
    reader: Reader,
    imports: Import,
    shares: Shares,
    readings: RefCell<Vec<Reading>>,
    answers: (Sender<Reply>, Receiver<Reply>),
    /// A copy that has to wait for the answer about the one before: its change count,
    /// where it came from and when.
    next: RefCell<Option<(isize, Origin, Taken)>>,
    queue: Queue,
    /// The last thing done comes last. Emptied right after the panel closes.
    undo: RefCell<Vec<Undo>>,
    /// Deleted for good, and still on the disk if erasing them did not work.
    to_erase: RefCell<HashSet<i64>>,
    troubles: Troubles,
    /// The last copy was not saved, by itself, and the panel has not said it yet.
    unsaid: Cell<bool>,
    /// The settings could not be saved, and the alert has still to be shown.
    settings_unsaid: Cell<bool>,
    /// The change count of that copy.
    unsaved_at: Cell<isize>,
    /// The history was damaged, and nobody knows yet. With what became of it, and when.
    damaged: RefCell<Option<(Recovered, i64)>>,
    /// It is done once: if it does not help, it would not the next time either.
    has_recovered: Cell<bool>,
    /// Another app has our shortcut.
    shortcut_refused: Cell<bool>,
    /// macOS lets us paste, as far as we know.
    may_paste: Cell<bool>,
    leaving: Cell<Option<Leaving>>,
    /// ⌘V is about to be pressed, in the app behind, for this many clips.
    pasting: Cell<Option<usize>>,
    /// The process in front when a clip was last chosen.
    chosen_in: Cell<Option<i32>>,
    /// A new version is in place and waits for this one to quit.
    restarting: Cell<bool>,
    beeps: Cell<u32>,
    taps: Cell<u32>,
    /// The clip in the notification on show.
    notified: Cell<Option<i64>>,
    /// macOS has been asked whether we may show them, and has not answered.
    asking_to_notify: Cell<bool>,
    /// What it said the last time.
    refuses_to_notify: Cell<bool>,
    /// When to try again, if nothing closes before.
    erase_after: Cell<Instant>,
    /// Since when the app in front is there.
    in_front: Cell<Moment>,
    /// How many times we pressed ⌘V, and when. In the self-tests, when somebody did.
    pressed: Cell<Option<(u32, Instant)>>,
    purged: Cell<i64>,
    /// The limits are being applied, one step at a time.
    purging: Cell<bool>,
    asked: Cell<bool>,
    pastes: Cell<u32>,
    permission_requests: Cell<u32>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and App has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchApp"]
    #[ivars = Ivars]
    pub struct App;

    unsafe impl NSObjectProtocol for App {}

    unsafe impl NSApplicationDelegate for App {
        /// Whoever asks: our menu, macOS at the end of the day, or an update.
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _: &NSApplication) -> NSApplicationTerminateReply {
            let waiting = self.ivars().leaving.get() == Some(Leaving::Quitting);
            let mut settled = self.settle_texts(Leaving::Quitting);
            if settled && self.is_pasting() {
                // Pressing ⌘V goes on from here.
                self.ivars().leaving.set(Some(Leaving::Quitting));
                settled = false;
            }
            match settled {
                #[cfg(feature = "self-test")]
                true if !self.ivars().live => {
                    crate::selftest::has_quit();
                    NSApplicationTerminateReply::TerminateCancel
                }
                true => NSApplicationTerminateReply::TerminateNow,
                // It already waits for the same answer.
                false if waiting => NSApplicationTerminateReply::TerminateCancel,
                false => NSApplicationTerminateReply::TerminateLater,
            }
        }
    }

    impl App {
        #[unsafe(method(tick:))]
        fn tick(&self, _: &NSTimer) {
            self.resume_if_due();
            self.recover_if_damaged();
            let front = self.ivars().front.borrow().clone();
            self.check_pasteboard(front);
            // The oldest clips may be waiting to be pasted one by one. Those just deleted
            // may come back, and until then they should not take the room of others.
            let waiting = self.ivars().queue.left() > 0 || self.can_undo();
            if purge_due(system::now() - self.ivars().purged.get()) && !waiting {
                self.purge();
            }
            self.let_expired_go();
            if self.store().may_hold_hidden() {
                self.with_panel(Panel::count_down);
            }
            // The panel is not to be slowed down. Closing it goes on.
            if self.ivars().panel.borrow().is_none() {
                self.erase_if_due(Instant::now());
            }
            self.ivars().updates.check_if_due();
            self.ivars().reader.read_others_if_idle();
        }

        /// Attributes a copy made just before switching apps to the right one.
        #[unsafe(method(appActivated:))]
        fn app_activated(&self, note: &NSNotification) {
            self.ivars().in_front.set(Moment::now());
            let previous = self.ivars().front.borrow().clone();
            self.check_pasteboard(previous);
            // SAFETY: the notification carries the application under this key.
            let app = note.userInfo().and_then(|i| i.objectForKey(unsafe { NSWorkspaceApplicationKey }));
            let origin = match app.and_then(|a| a.downcast::<NSRunningApplication>().ok()) {
                Some(a) => Origin {
                    id: a.bundleIdentifier().map(|s| s.to_string()),
                    name: a.localizedName().map(|s| s.to_string()),
                },
                None => Origin::frontmost(),
            };
            *self.ivars().front.borrow_mut() = origin;
        }

        #[unsafe(method(statusClicked:))]
        fn status_clicked(&self, _: Option<&AnyObject>) {
            let event = NSApplication::sharedApplication(self.mtm()).currentEvent();
            let menu = event.is_some_and(|e| {
                e.r#type() == NSEventType::RightMouseDown || e.modifierFlags().contains(NSEventModifierFlags::Control)
            });
            if menu { self.show_menu() } else { self.toggle_panel(true) }
        }

        /// macOS gives the icon its place a moment after the app has begun.
        #[unsafe(method(welcomeUnderIcon:))]
        fn welcome_under_icon(&self, _: Option<&AnyObject>) {
            let Some(tries) = self.ivars().welcoming.get() else { return };
            let on_top = |icon: NSRect| {
                NSScreen::screens(self.mtm()).iter().any(|s| is_on_top(icon, s.frame()))
            };
            // Where the menu bar has no room for the icon, the panel opens all the same.
            if tries < 20 && self.icon_frame().is_some_and(|icon| !on_top(icon)) {
                return self.welcome_after(tries + 1, 0.1);
            }
            self.open_panel(true);
        }

        #[unsafe(method(openFromMenu:))]
        fn open_from_menu(&self, _: Option<&AnyObject>) { self.open_panel(true) }

        /// Another Copylatch was opened, and has left again: whoever did it wants this one.
        #[unsafe(method(showPanel:))]
        fn show_panel(&self, _: &NSNotification) { self.open_panel(true) }

        #[unsafe(method(newText:))]
        fn new_text_action(&self, _: Option<&AnyObject>) { self.new_text() }

        /// The item says for how long.
        #[unsafe(method(pause:))]
        fn pause(&self, item: &NSMenuItem) {
            if let Some((_, until)) = pauses(system::now()).get(item.tag() as usize) {
                self.pause_until(*until);
            }
        }

        #[unsafe(method(resume:))]
        fn resume(&self, _: Option<&AnyObject>) { self.pause_until(0) }

        #[unsafe(method(openAbout:))]
        fn open_about_action(&self, _: Option<&AnyObject>) { self.open_about() }

        #[unsafe(method(openSettings:))]
        fn open_settings_action(&self, _: Option<&AnyObject>) { self.open_settings() }

        #[unsafe(method(checkUpdates:))]
        fn check_updates(&self, _: Option<&AnyObject>) {
            // It would cover the answer, which comes in a window of its own.
            self.close_panel();
            self.ivars().updates.check(true);
        }

        #[unsafe(method(clearHistory:))]
        fn clear_history(&self, _: Option<&AnyObject>) { self.confirm_clear() }

        #[unsafe(method(quit:))]
        fn quit(&self, _: Option<&AnyObject>) {
            // Closing is when the panel remembers where it was just moved.
            self.close_panel();
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }

        #[unsafe(method(pressPaste:))]
        fn press_paste(&self, _: Option<&AnyObject>) {
            let count = self.ivars().pasting.take().unwrap_or(1);
            // Where it is not known who is in front, nobody can say that it is the same one.
            let same = self.in_front().is_some_and(|front| self.ivars().chosen_in.get() == Some(front));
            if same {
                self.press_in_front();
            } else {
                // What was chosen is not for the app that came in front. It is on the
                // pasteboard, so this is heard as the copy it is.
                self.say_used(false, count);
                if self.ivars().settings.borrow().sound {
                    self.play_sound();
                }
            }
            if self.ivars().leaving.get().is_some() && self.changed_texts().is_empty() {
                self.leave();
            }
        }

        #[unsafe(method(stopPasting:))]
        fn stop_pasting(&self, _: Option<&AnyObject>) { self.ivars().queue.stop() }

        /// Nobody will be there to keep a promise, to erase what was deleted, or to finish an
        /// update. After one that is done, the new version has to open. Nothing can stop
        /// the app any more: every changed text has had its answer.
        #[unsafe(method(leaving:))]
        fn leaving(&self, _: &NSNotification) {
            self.finish_deleting();
            self.finish_erasing();
            self.ivars().queue.stop();
            check("cannot forget the hidden clips", self.store().forget_hidden());
            self.end_notification();
            self.ivars().updates.leave();
            self.ivars().updates.open_next();
        }

        /// Every changed text has had its answer.
        #[unsafe(method(goOn:))]
        fn go_on(&self, _: Option<&AnyObject>) { self.leave() }

        #[unsafe(method(restart:))]
        fn restart_action(&self, _: Option<&AnyObject>) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }

        #[unsafe(method(sayDamaged:))]
        fn say_damaged(&self, _: Option<&AnyObject>) {
            let Some((what, at)) = self.ivars().damaged.take() else { return };
            let alert = damage_alert(self.mtm(), &what, at);
            if !self.ivars().live {
                return self.alert(&alert);
            }
            let answer = in_front_while(self.mtm(), || alert.runModal());
            if what.kept.is_none() {
                return;
            }
            if answer == NSAlertFirstButtonReturn {
                uninstall::show_folder();
            } else if answer == NSAlertSecondButtonReturn {
                self.delete_damaged();
            }
        }

        #[unsafe(method(sayImport:))]
        fn say_import(&self, _: Option<&AnyObject>) { self.ivars().imports.say(self) }

        #[unsafe(method(saySettings:))]
        fn say_settings(&self, _: Option<&AnyObject>) {
            // Somebody who has gone elsewhere sees the icon, and it may work again by now.
            let in_use = self.ivars().prefs.borrow().as_ref().is_some_and(|p| p.is_in_use());
            if in_use && self.ivars().settings_unsaid.take() {
                self.alert(&settings_alert(self.mtm()));
            }
        }

        #[unsafe(method(reap:))]
        fn reap(&self, _: Option<&AnyObject>) {
            self.ivars().closing.borrow_mut().take();
            self.ivars().closing_prefs.borrow_mut().take();
            self.ivars().editors.borrow_mut().retain(|e| !e.is_closed());
            self.ivars().updates.reap();
            // Something else may have closed, with the panel still open.
            if self.ivars().panel.borrow().is_none() {
                self.finish_deleting();
                self.erase_if_due(Instant::now());
            }
            // What was selected, or waiting for its turn, may be overdue.
            self.let_expired_go();
            self.ivars().store.borrow().release_memory();
            system::trim_memory();
        }

        #[unsafe(method(eraseMore:))]
        fn erase_more(&self, _: Option<&AnyObject>) {
            // While somebody is at the panel nothing must slow it down: closing it goes on.
            if self.ivars().panel.borrow().is_none() {
                self.erase_if_due(Instant::now());
            }
        }

        #[unsafe(method(unflash:))]
        fn unflash(&self, _: Option<&AnyObject>) {
            self.ivars().copied.set(false);
            self.draw_icon();
        }

        #[unsafe(method(unnotify:))]
        fn unnotify(&self, _: Option<&AnyObject>) { self.end_notification() }
    }
);

extern "C" fn hotkey_pressed(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 {
    app().press_shortcut();
    0
}

extern "C" fn may_notify(_: *mut c_void) {
    app().told_to_notify(true);
}

extern "C" fn may_not_notify(_: *mut c_void) {
    app().told_to_notify(false);
}

extern "C" fn copies_ready(_: *mut c_void) {
    // One was waiting for the answer. If yet another copy has come, that one is from the
    // app in front.
    if app().ivars().next.borrow().is_some() {
        let front = app().ivars().front.borrow().clone();
        app().check_pasteboard(front);
    } else {
        app().take_answers();
    }
}

/// Whether the icon is in the menu bar of this screen. Before that, macOS keeps it at the
/// bottom.
fn is_on_top(icon: NSRect, screen: NSRect) -> bool {
    let (icon, middle) = (icon.mid(), screen.mid().y);
    (screen.origin.x..=screen.max().x).contains(&icon.x) && (middle..=screen.max().y).contains(&icon.y)
}

/// How long a pause can be, in the order of the menus: its name, and when it ends.
fn pauses(now: i64) -> [(&'static str, i64); 5] {
    [
        (tr().for_next_copy, Settings::UNTIL_NEXT_COPY),
        (tr().for_15_minutes, now + HOUR_MS / 4),
        (tr().for_1_hour, now + HOUR_MS),
        (tr().until_tomorrow, system::next_morning(now)),
        (tr().until_resumed, Settings::UNTIL_RESUMED),
    ]
}

/// The beginning of a clip, or only what a hidden one is.
pub fn notification(clip: &Clip) -> String {
    match &clip.hidden {
        Some(hidden) => views::hidden_name(hidden).into(),
        None => text::prefix(&views::clip_title(clip), 100).into(),
    }
}

/// The key or the card number in a copy. Also one that comes only with a format, or in the
/// address of a link.
pub fn secret_in(capture: &Capture, kind: Kind) -> Option<Secret> {
    if !matches!(kind, Kind::Text | Kind::Link) {
        return None;
    }
    let size = |plain: bool| -> usize {
        capture.reps.iter().filter(|r| (r.uti == uti::TEXT) == plain).map(|r| r.data.len()).sum()
    };
    // A key is short, and reading a large document would stop everything else.
    let text = if size(true) > secrets::MOST || size(false) > MOST_FORMATTED && size(true) == 0 {
        None
    } else if size(false) > MOST_FORMATTED {
        let plain = capture.reps.iter().filter(|r| r.uti == uti::TEXT);
        Some(pasteboard::plain_text(&plain.cloned().collect::<Vec<_>>()))
    } else {
        Some(pasteboard::plain_text(&capture.reps))
    };
    text.as_deref().and_then(secrets::find).or_else(|| {
        // The clip is more than its address, so nothing is told of its end.
        let mut found = capture.reps.iter().filter(|r| r.uti == uti::URL).find_map(secret_of)?;
        (found.tail, found.lines) = (None, Some(text.map_or(1, |t| t.lines().count().max(1)) as u32));
        Some(found)
    })
}

fn secret_of(r: &Representation) -> Option<Secret> {
    secrets::find(&String::from_utf8_lossy(&r.data))
}

/// Where a copy comes from is not what the user wanted: with a key in it, it is not saved.
/// For a picture or a file the address next to it, and what else is written there, is that too.
pub fn leave_out_pages(capture: &mut Capture, kind: Kind) {
    capture.source_url.take_if(|page| secrets::find(page).is_some());
    if matches!(kind, Kind::Image | Kind::File) {
        capture.reps.retain(|r| is_image(&r.uti) || r.uti == uti::FILE_URL || secret_of(r).is_none());
    }
}

/// Logs a storage error. The app keeps working: one lost clip is not a crash.
fn check<T>(what: &str, r: Result<T, impl std::fmt::Display>) -> Option<T> {
    r.map_err(|e| eprintln!("copylatch: {what}: {e}")).ok()
}

/// Where the history lives, readable only by this user.
fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    history_folder(&home.join("Library/Application Support"))
}

/// The app was called ClipStack up to 0.3.0, and so was its folder: it gets the new
/// name, with the history inside. If that fails, the history is used where it is.
pub fn history_folder(support: &Path) -> PathBuf {
    let (old, new) = (support.join("ClipStack"), support.join("Copylatch"));
    if new.exists() || !old.exists() {
        return new;
    }
    match std::fs::rename(&old, &new) {
        Ok(()) => new,
        Err(e) => {
            eprintln!("copylatch: cannot rename the folder of the history: {e}");
            old
        }
    }
}

pub fn run(mtm: MainThreadMarker) {
    let ns = NSApplication::sharedApplication(mtm);
    ns.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let dir = data_dir();
    if let Err(e) = make_folder(&dir) {
        return give_up(mtm, &e);
    }
    // Held until the process ends. Before looking at what is in the folder.
    let Some(_alone) = alone::alone(&dir, alone::WAIT) else {
        eprintln!("copylatch: another one is using the history");
        // At login nobody has asked for anything.
        if !login::just_now() {
            alone::call_the_other(&dir);
        }
        return;
    };
    let first_run = !dir.join(HISTORY).exists();
    let app = match App::start(mtm, dir, NSPasteboard::generalPasteboard(), true) {
        Ok(a) => a,
        Err(e) => return give_up(mtm, &e),
    };
    app.go_live();
    login::keep_up();
    // At login somebody may already be working: then it waits for them to come here.
    let by_hand = !login::just_now();
    if by_hand && app.shortcut_refused() {
        app.open_settings();
    } else if by_hand && first_run {
        app.welcome();
    }
    if by_hand {
        app.explain_damage();
    }
    ns.run();
}

/// The history cannot be used, and there is nothing to do without it.
fn give_up(mtm: MainThreadMarker, why: &str) {
    eprintln!("copylatch: cannot open the history: {why}");
    // Whoever then opens it, because the icon is not there, will read why.
    if !login::just_now() {
        come_forward(mtm);
        cannot_open(mtm, why).runModal();
    }
}

fn make_folder(dir: &Path) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| e.to_string())?;
    // Also fixes the permissions of a folder that already existed.
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())
}

impl App {
    pub fn start(
        mtm: MainThreadMarker,
        dir: PathBuf,
        board: Retained<NSPasteboard>,
        live: bool,
    ) -> Result<&'static App, String> {
        make_folder(&dir)?;
        let now = system::now();
        let (store, damaged) =
            Store::open_or_recover(&dir.join(HISTORY), now, || settings_file::kept(&dir)).map_err(|e| e.to_string())?;
        if damaged.is_some() {
            eprintln!("copylatch: the history was damaged");
        }
        let settings = store.settings().map_err(|e| e.to_string())?;
        // An older version of the app may have changed them without telling this file.
        check("cannot write the settings again", settings_file::keep(&dir, &settings));
        let seen = board.changeCount();
        let this = App::alloc(mtm).set_ivars(Ivars {
            store: RefCell::new(store),
            settings: RefCell::new(settings),
            dir,
            board,
            live,
            seen: Cell::new(seen),
            current: Cell::new(None),
            latest: RefCell::default(),
            lent: Cell::new(None),
            front: RefCell::default(),
            status: RefCell::default(),
            copied: Cell::new(false),
            hotkey: RefCell::default(),
            panel: RefCell::default(),
            welcoming: Cell::default(),
            closing: RefCell::default(),
            closing_prefs: RefCell::default(),
            editors: RefCell::default(),
            prefs: RefCell::default(),
            settings_page: Cell::new(0),
            playing: RefCell::default(),
            updates: Updates::new(),
            reader: Reader::new(),
            imports: Import::default(),
            shares: Shares::new(),
            readings: RefCell::default(),
            answers: channel(),
            next: RefCell::default(),
            queue: Queue::default(),
            undo: RefCell::default(),
            to_erase: RefCell::default(),
            troubles: Troubles::default(),
            unsaid: Cell::default(),
            settings_unsaid: Cell::default(),
            unsaved_at: Cell::default(),
            has_recovered: Cell::new(damaged.is_some()),
            damaged: RefCell::new(damaged.map(|what| (what, now))),
            shortcut_refused: Cell::default(),
            may_paste: Cell::new(true),
            leaving: Cell::default(),
            pasting: Cell::default(),
            restarting: Cell::default(),
            beeps: Cell::default(),
            taps: Cell::default(),
            notified: Cell::default(),
            asking_to_notify: Cell::default(),
            refuses_to_notify: Cell::default(),
            erase_after: Cell::new(Instant::now()),
            in_front: Cell::new(Moment::now()),
            pressed: Cell::new(None),
            chosen_in: Cell::new(None),
            purged: Cell::new(0),
            purging: Cell::default(),
            asked: Cell::new(false),
            pastes: Cell::new(0),
            permission_requests: Cell::new(0),
        });
        // SAFETY: NSObject's designated initializer.
        let this: Retained<App> = unsafe { msg_send![super(this), init] };
        let this: &'static App = Box::leak(Box::new(this));
        APP.with(|a| a.set(this)).map_err(|_| "already running".to_string())?;
        // It does not keep it, and the app is never freed.
        NSApplication::sharedApplication(mtm).setDelegate(Some(ProtocolObject::from_ref(this)));
        this.dress();
        this.resume_if_due();
        this.purge();
        Ok(this)
    }

    /// Icon, hotkey, timer: everything that touches the user's desktop.
    pub fn go_live(&self) {
        let mtm = self.mtm();
        views::install_main_menu(mtm);

        let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        // The name of the app up to 0.3.0: macOS remembers the place of the icon by it.
        status.setAutosaveName(Some(ns_string!("ClipStack")));
        if let Some(b) = status.button(mtm) {
            // SAFETY: the target is this object, which is never freed.
            unsafe {
                b.setTarget(Some(self));
                b.setAction(Some(sel!(statusClicked:)));
            }
            b.sendActionOn(NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown);
            b.setAccessibilityLabel(Some(ns_string!("Copylatch")));
            b.setFont(Some(&views::menu_number_font()));
        }
        *self.ivars().status.borrow_mut() = Some(status);
        self.draw_icon();

        alone::answer_the_others(self, &self.ivars().dir);
        system::on_hotkey(hotkey_pressed);
        self.set_hotkey_enabled(true);

        // Left there by a crash, or by an older version. Without notifications there is
        // nothing to look for, and their framework is not loaded.
        if self.ivars().settings.borrow().notify {
            self.remove_notification();
        }

        *self.ivars().front.borrow_mut() = Origin::frontmost();
        // SAFETY: selectors exist on this class and take one object argument.
        unsafe {
            NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(
                self,
                sel!(appActivated:),
                Some(NSWorkspaceDidActivateApplicationNotification),
                None,
            );
            let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                CHECK_EVERY,
                self,
                sel!(tick:),
                None,
                true,
            );
            // Lets macOS group our wake-ups with others and save energy.
            timer.setTolerance(CHECK_EVERY / 5.0);
            NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                self,
                sel!(leaving:),
                Some(NSApplicationWillTerminateNotification),
                None,
            );
        }
    }

    // MARK: Copies

    /// Only looks at the count and the names of the formats. A thread reads the contents.
    pub fn check_pasteboard(&self, origin: Origin) {
        let v = self.ivars();
        v.queue.check();
        // Storing a large copy takes a while, and `origin` is of this moment. What changes
        // meanwhile is for the next look, which knows where it comes from.
        let count = v.board.changeCount();
        self.take_answers();
        // Also when what is there now will not be saved, or not even looked at.
        if v.unsaved_at.get() != count {
            Trouble::PASSING.into_iter().for_each(|t| self.set_trouble(t, false));
        }
        self.say_if_late(count);
        let skipping = v.settings.borrow().paused_until == Settings::UNTIL_NEXT_COPY;
        // Resuming takes the count of that moment, so a pause leaves nothing behind.
        if (self.paused() && !skipping) || v.seen.get() == count {
            return;
        }
        // Still empty, it may be about to be filled, which does not change the count.
        let types = pasteboard::types(&v.board);
        if types.is_empty() || v.board.changeCount() != count {
            return;
        }
        let next = v.next.take().filter(|(n, ..)| *n == count);
        let (_, origin, taken) = next.unwrap_or_else(|| (count, origin, self.taken_now()));
        if self.is_asking() {
            *v.next.borrow_mut() = Some((count, origin, taken));
            return;
        }
        v.seen.set(count);
        if skipping {
            match pasteboard::is_a_copy(&types) {
                Some(true) => self.end_skipping(),
                Some(false) => {}
                None => self.start_reading(count, origin, taken, &types, true),
            }
        } else if !pasteboard::marked(&types) && !origin.id.as_ref().is_some_and(|id| self.ignores(id)) {
            self.start_reading(count, origin, taken, &types, false);
        }
    }

    /// The copy to leave out has come. What was put on the pasteboard after it is not part
    /// of the pause, and what we wrote ourselves is still ours.
    fn end_skipping(&self) {
        let v = self.ivars();
        let (seen, next) = (v.seen.get(), v.next.take());
        self.pause_until(0);
        v.seen.set(seen);
        *v.next.borrow_mut() = next;
    }

    /// Whether the last copy may still be the one to leave out. An app that does not answer
    /// does not keep the next ones waiting: then the pause goes on, and one of them ends it.
    fn is_asking(&self) -> bool {
        let mut readings = self.ivars().readings.borrow_mut();
        for r in readings.iter_mut().filter(|r| r.asks && r.since.elapsed() >= late_after()) {
            r.wanted = false;
        }
        readings.iter().any(|r| r.asks && r.wanted)
    }

    fn taken_now(&self) -> Taken {
        Taken { at: system::now(), steady: system::steady(), hides: self.ivars().settings.borrow().hide_secrets }
    }

    fn start_reading(&self, count: isize, mut origin: Origin, taken: Taken, types: &[String], asks: bool) {
        if pasteboard::is_remote(types) {
            origin = Origin { id: None, name: Some(tr().another_device.into()) };
        }
        let Settings { save_images: pictures, save_files: files, .. } = *self.ivars().settings.borrow();
        let (since, progress) = (Instant::now(), Progress::default());
        self.start_thread(Reading { count, taken, origin, pictures, files, since, progress, asks, wanted: true });
    }

    fn start_thread(&self, reading: Reading) {
        let v = self.ivars();
        let (count, asks) = (reading.count, reading.asks);
        if v.readings.borrow().iter().filter(|r| r.progress.waits()).count() >= MOST_WAITING {
            // Without an answer the pause goes on.
            if !asks {
                self.left_out(Trouble::Late, count);
            }
            return;
        }
        let request = Request {
            board: v.board.name().to_string(),
            count,
            origin: reading.origin.clone(),
            pictures: reading.pictures,
            files: reading.files,
            progress: reading.progress.clone(),
        };
        v.readings.borrow_mut().push(reading);
        let send = v.answers.0.clone();
        std::thread::spawn(move || {
            let answer = if asks { incoming::ask(&request) } else { incoming::read(&request) };
            let _ = send.send((count, answer));
            system::on_main(copies_ready);
        });
    }

    /// The threads end by themselves, and what they bring is thrown away.
    fn stop_reading(&self, which: impl Fn(&Reading) -> bool) {
        self.ivars().readings.borrow_mut().iter_mut().filter(|r| which(r)).for_each(|r| r.wanted = false);
    }

    /// The app that copied is taking its time. What may be private is not worth a word.
    fn say_if_late(&self, count: isize) {
        let v = self.ivars();
        let late = |r: &Reading| {
            r.count == count
                && r.wanted
                && !r.asks
                && r.progress.waits_for_contents()
                && r.since.elapsed() >= late_after()
        };
        if !v.troubles.has(Trouble::Late)
            && v.readings.borrow().iter().any(late)
            && !pasteboard::marked(&pasteboard::types(&v.board))
        {
            self.left_out(Trouble::Late, count);
        }
    }

    /// The panel opens with the last copy on top, unless its app is slow.
    fn wait_for_last_copy(&self) {
        let v = self.ivars();
        let until = Instant::now() + LAST_COPY;
        while v.readings.borrow().iter().any(|r| r.count == v.seen.get() && r.wanted) {
            match v.answers.1.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok((count, answer)) => self.take_answer(count, answer),
                Err(_) => return,
            }
        }
    }

    fn take_answers(&self) {
        while let Ok((count, answer)) = self.ivars().answers.1.try_recv() {
            self.take_answer(count, answer);
        }
    }

    /// They come when they are ready, so a text does not wait for the picture before it.
    /// Each has the time when it was copied, which gives it its place.
    fn take_answer(&self, count: isize, answer: Answer) {
        let v = self.ivars();
        let Some(place) = v.readings.borrow().iter().position(|r| r.count == count) else { return };
        let reading = v.readings.borrow_mut().remove(place);
        let is_last = v.board.changeCount() == count;
        // It has come after all, or it was better not to say anything.
        if is_last && !matches!(answer, Answer::Nothing) {
            self.set_trouble(Trouble::Late, false);
        }
        match answer {
            Answer::Copy(mut copy) => {
                // The marker may have come after the last look of the thread.
                let types = if is_last { pasteboard::types(&v.board) } else { Vec::new() };
                let private = pasteboard::marked(&types);
                // So may the address of a page, which only a thread can read.
                let new_page = pasteboard::has_page(&types)
                    && incoming::paged_now(&v.board, count)
                        .is_none_or(|now| now.iter().any(|item| !copy.paged.contains(item)));
                if reading.wanted && !private && !new_page {
                    let Copy { capture, kind, thumb, .. } = &mut *copy;
                    self.keep(capture, *kind, thumb.as_ref(), reading.taken, count, false);
                }
                copy.free();
                if reading.wanted && !private && new_page {
                    // With the settings of then: this is still the same copy.
                    self.start_thread(Reading { since: Instant::now(), progress: Progress::default(), ..reading });
                }
            }
            Answer::TooLarge if reading.wanted && is_last => self.left_out(Trouble::TooLarge, count),
            Answer::IsACopy(true) if reading.wanted => {
                // The program may have said only now that it was there for a moment.
                let passing = is_last && pasteboard::is_a_copy(&pasteboard::types(&v.board)) == Some(false);
                if !passing {
                    self.end_skipping();
                }
            }
            _ => {}
        }
    }

    /// The clip was copied or used at this change count. A copy made before it may still
    /// be read, and must not take the clip back. The clock does not say it: an app may take
    /// minutes, and somebody may set it.
    fn is_latest(&self, id: i64, count: isize) {
        let v = self.ivars();
        let mut latest = v.latest.borrow_mut();
        latest.push((count, id));
        latest.retain(|(n, _)| v.readings.borrow().iter().any(|r| r.count < *n));
    }

    /// `pasted` is for a text that we are also pasting.
    fn keep(
        &self,
        capture: &mut Capture,
        kind: Kind,
        thumb: Option<&Thumbnail>,
        taken: Taken,
        count: isize,
        pasted: bool,
    ) {
        #[cfg(feature = "self-test")]
        crate::selftest::storing();
        let Taken { at, steady, hides } = taken;
        // Also if the user has turned it on, or off, while it was being read.
        let hides = hides || self.ivars().settings.borrow().hide_secrets;
        let secret = if hides { secret_in(capture, kind) } else { None };
        if hides {
            leave_out_pages(capture, kind);
        }
        // The user may have said so while it was being read.
        if secret.is_some() && capture.app_id.as_ref().is_some_and(|id| self.ignores(id)) {
            return;
        }
        let newer =
            self.ivars().latest.borrow().iter().filter(|(n, _)| *n > count).map(|(_, id)| *id).collect::<Vec<_>>();
        let stored = match secret {
            Some(secret) => self.ivars().store.borrow_mut().insert_hidden(capture, kind, &secret, at, steady, &newer),
            None => self.ivars().store.borrow_mut().insert_late(capture, kind, thumb, at, &newer),
        };
        let stored = check("cannot store a clip", stored);
        self.set_trouble(Trouble::Copy, stored.is_none());
        let Some(stored) = stored else { return };
        self.is_latest(stored.id, count);
        if self.ivars().troubles.has(Trouble::Settings) {
            // The disk takes things again.
            self.save_settings();
        }
        // The same thing may have just been deleted. It is this very clip.
        self.not_deleted(stored.id);
        // Pictures take a while: something else may be on the pasteboard by now.
        if self.ivars().seen.get() == count {
            self.ivars().current.set(Some((count, stored.id)));
        }
        self.signal(stored.id, pasted);
        if let Some(p) = self.ivars().panel.borrow().as_ref() {
            p.change(Change::Arrived(stored.id));
        }
        if kind == Kind::Image {
            self.ivars().reader.copied(stored.id);
        }
    }

    /// Takes away the hidden clips whose time is up. Those deleted with the open panel go
    /// when it closes, and so do those selected in it: the user is about to do something
    /// with them. Those still to be pasted one by one go when that ends.
    pub fn let_expired_go(&self) {
        let v = self.ivars();
        let expired = check("cannot read the hidden clips", v.store.borrow().expired_hidden(system::steady()));
        let expired = expired.unwrap_or_default();
        if expired.is_empty() {
            return;
        }
        let mut stay = self.deleted();
        stay.extend(self.with_panel(Panel::chosen).into_iter().flatten());
        stay.extend(v.queue.waiting());
        self.erase_hidden(&expired.into_iter().filter(|id| !stay.contains(id)).collect::<Vec<_>>());
    }

    /// Erases them now, with nothing to undo.
    fn erase_hidden(&self, ids: &[i64]) {
        if ids.is_empty() {
            return;
        }
        self.ivars().to_erase.borrow_mut().extend(ids);
        self.erase();
        self.with_panel(Panel::reload);
    }

    /// The clip that ⌘V would paste now. Nothing when the pasteboard holds something
    /// that was not saved, such as a password.
    pub fn on_pasteboard(&self) -> Option<i64> {
        let v = self.ivars();
        v.current.get().filter(|(count, _)| *count == v.board.changeCount()).map(|(_, id)| id)
    }

    /// Tells the user a clip was copied, in the ways they chose. It may be new, or
    /// an old one taken from the panel. One that we paste is there to be seen: only the
    /// icon says it. The same goes for a new text, which was written here.
    fn signal(&self, id: i64, pasted: bool) {
        let s = self.ivars().settings.borrow();
        if s.sound && !pasted {
            self.play_sound();
        }
        if s.flash_icon {
            self.ivars().copied.set(true);
            self.draw_icon();
            // SAFETY: the selector exists and takes one object argument.
            unsafe {
                // The end of the one before would cut this one short.
                NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(self, sel!(unflash:), None);
                // Also while a menu is open.
                let modes = NSArray::from_slice(&[NSRunLoopCommonModes]);
                self.performSelector_withObject_afterDelay_inModes(sel!(unflash:), None, SHOW_COPIED, &modes);
            }
        }
        if s.notify
            && !pasted
            && let Some(clip) = check("cannot read a clip", self.ivars().store.borrow().clip(id)).flatten()
        {
            self.notify(&clip);
        }
    }

    // MARK: Notifications

    /// macOS has none for programs that are not in an app bundle.
    fn notifications(&self) -> Option<Retained<UNUserNotificationCenter>> {
        let ours = self.ivars().live && NSBundle::mainBundle().bundleIdentifier().is_some();
        ours.then(UNUserNotificationCenter::currentNotificationCenter)
    }

    /// One at a time: each takes the place of the one before.
    fn notify(&self, clip: &Clip) {
        self.ivars().notified.set(Some(clip.id));
        if let Some(center) = self.notifications() {
            let content = UNMutableNotificationContent::new();
            content.setTitle(&NSString::from_str(tr().copied));
            content.setBody(&NSString::from_str(&notification(clip)));
            let id = ns_string!(NOTIFICATION);
            let request = UNNotificationRequest::requestWithIdentifier_content_trigger(id, &content, None);
            center.addNotificationRequest_withCompletionHandler(&request, None);
        }
        // SAFETY: the selector exists and takes one object argument.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(self, sel!(unnotify:), None);
            let modes = NSArray::from_slice(&[NSRunLoopCommonModes]);
            self.performSelector_withObject_afterDelay_inModes(sel!(unnotify:), None, SHOW_NOTIFICATION, &modes);
        }
    }

    /// Takes the text of a clip away from Notification Center.
    fn end_notification(&self) {
        if self.ivars().notified.take().is_some() {
            self.remove_notification();
        }
    }

    fn remove_notification(&self) {
        if let Some(center) = self.notifications() {
            center.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_slice(&[ns_string!(NOTIFICATION)]));
        }
    }

    /// Asks macOS whether we may show them. Only the first time ever does the user see a
    /// question, and after that the answer is the one in System Settings.
    pub fn ask_to_notify(&self) {
        let v = self.ivars();
        if !v.settings.borrow().notify {
            return;
        }
        let Some(center) = self.notifications() else { return };
        if v.asking_to_notify.replace(true) {
            return;
        }
        // It is not called on the main thread.
        let done = block2::RcBlock::new(|granted: objc2::runtime::Bool, _: *mut NSError| {
            system::on_main(if granted.as_bool() { may_notify } else { may_not_notify });
        });
        center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &done);
    }

    /// The setting stays as the user wants it. The settings window shows what comes of it.
    pub fn told_to_notify(&self, allowed: bool) {
        let v = self.ivars();
        v.asking_to_notify.set(false);
        let news = !v.refuses_to_notify.replace(!allowed) && !allowed;
        let prefs = v.prefs.borrow().clone();
        if let Some(p) = prefs {
            p.refresh();
            if news && v.settings.borrow().notify {
                voice::say(|| tr().may_not_notify.into());
            }
        }
    }

    pub fn refuses_to_notify(&self) -> bool {
        self.ivars().refuses_to_notify.get()
    }

    /// Plays the chosen sound, from the start if it was already playing.
    pub fn play_sound(&self) {
        self.play(&sounds::ALL[sounds::position(&self.ivars().settings.borrow().sound_name)]);
    }

    /// The last clip of "one by one" was pasted. Eyes are on a form and not on the number in
    /// the menu bar, and one more ⌘V would paste the same clip again.
    pub fn all_pasted(&self) {
        if self.ivars().settings.borrow().sound {
            self.play(sounds::DONE);
        }
    }

    fn play(&self, wanted: &'static Sound) {
        let mut playing = self.ivars().playing.borrow_mut();
        if let Some((_, old)) = playing.as_ref() {
            old.stop();
        }
        if playing.as_ref().is_none_or(|(id, _)| *id != wanted.id) {
            *playing = wanted.load().map(|s| (wanted.id, s));
        }
        let Some((_, sound)) = playing.as_ref() else { return };
        // Each time: headphones come and go.
        sound.setPlaybackDeviceIdentifier(sounds::effects_device().as_deref());
        if self.ivars().live && !sound.play() {
            // That device does not want it. The usual one is better than silence.
            sound.setPlaybackDeviceIdentifier(None);
            sound.play();
        }
    }

    // MARK: What did not work

    /// The history stops in silence only once: it is heard when it begins, not at every
    /// copy that follows.
    fn set_trouble(&self, what: Trouble, on: bool) {
        let v = self.ivars();
        let before = v.troubles.fault();
        if !v.troubles.set(what, on) {
            return;
        }
        if !what.is_fault() {
            v.unsaid.set(on);
            if !on {
                self.with_panel(|p| p.stop_saying(&what.text()));
            }
        }
        if before.is_none() && v.troubles.fault().is_some() {
            self.beep();
        }
        // Each one, because each loses something else. Who is in the settings gets an alert,
        // which VoiceOver reads.
        let by_alert = || what == Trouble::Settings && v.prefs.borrow().as_ref().is_some_and(|p| p.is_in_use());
        if on && what.is_fault() && !by_alert() {
            voice::say(|| what.text());
        }
        self.draw_icon();
        self.with_panel(Panel::update_footer);
    }

    /// The bottom of the panel says it for a moment, now or when it opens. It is about the
    /// copy with this change count, and ends with any other.
    fn left_out(&self, why: Trouble, count: isize) {
        self.ivars().unsaved_at.set(count);
        self.set_trouble(why, true);
        self.with_panel(|p| self.say_left_out(p));
    }

    fn say_left_out(&self, panel: &Panel) {
        let v = self.ivars();
        if let Some(why) = Trouble::PASSING.into_iter().find(|t| v.troubles.has(*t))
            && v.unsaid.take()
        {
            panel.show_passing(&why.text());
            voice::say(|| {
                panel.forget_results();
                why.text()
            });
        }
    }

    pub fn troubles(&self) -> &Troubles {
        &self.ivars().troubles
    }

    /// macOS did not take a clip, so there is nothing to paste.
    fn refused(&self) {
        // A text being changed says it in its own window.
        self.with_panel(|p| {
            p.show_passing(tr().copy_refused);
            voice::say(|| tr().copy_refused.into());
        });
    }

    /// The alert sound of the Mac, for something that was asked and cannot be done.
    pub fn beep(&self) {
        self.ivars().beeps.set(self.ivars().beeps.get() + 1);
        if self.ivars().live {
            NSBeep();
        }
    }

    /// Under the finger, on a trackpad that can and if macOS is set to do it.
    pub fn tap(&self) {
        self.ivars().taps.set(self.ivars().taps.get() + 1);
        if self.ivars().live {
            NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
                NSHapticFeedbackPattern::Alignment,
                NSHapticFeedbackPerformanceTime::DrawCompleted,
            );
        }
    }

    /// Shows a message and waits. Nothing in self-tests, where nobody would answer.
    pub fn alert(&self, alert: &NSAlert) {
        #[cfg(feature = "self-test")]
        crate::selftest::alerted(&alert.messageText().to_string());
        if self.ivars().live {
            in_front_while(self.mtm(), || alert.runModal());
        }
    }

    /// Says what became of a damaged history, in a window. Returns whether there was
    /// something to say.
    fn explain_damage(&self) -> bool {
        let damaged = self.ivars().damaged.borrow().is_some();
        if damaged {
            // SAFETY: the selector exists and takes one object argument.
            unsafe { self.performSelector_withObject_afterDelay(sel!(sayDamaged:), None, 0.0) };
        }
        damaged
    }

    /// Damage in the middle of the file is only noticed on the way there. Then it is done
    /// what is done at launch, and clips keep their identifiers: all the rest goes on.
    pub fn recover_if_damaged(&self) {
        let v = self.ivars();
        if !v.store.borrow().is_damaged() || v.has_recovered.replace(true) {
            return;
        }
        eprintln!("copylatch: the history is damaged");
        let (path, now) = (v.dir.join(HISTORY), system::now());
        let Some(nowhere) = check("cannot recover the history", Store::in_memory()) else { return };
        // Closed first: nobody else may be using the file.
        drop(v.store.replace(nowhere));
        // The settings in use are the good ones.
        let recovered = Store::recover(&path, now, Some(&v.settings.borrow()));
        let store = match recovered {
            Ok((store, what)) => {
                *v.damaged.borrow_mut() = Some((what, now));
                Ok(store)
            }
            // As it was before, with what still works.
            Err(e) => {
                eprintln!("copylatch: cannot recover the history: {e}");
                Store::open(&path)
            }
        };
        match store {
            Ok(store) => drop(v.store.replace(store)),
            Err(e) => {
                // What is copied from now on would be lost, and nobody would know.
                self.alert(&cannot_open(self.mtm(), &e.to_string()));
                return NSApplication::sharedApplication(self.mtm()).terminate(None);
            }
        }
        // Whoever is looking at the list is told now, the others when they come.
        if v.damaged.borrow().is_some() && v.panel.borrow().is_some() {
            self.close_panel();
            self.explain_damage();
        }
    }

    /// The damaged history that was set aside, for those who do not want to wait.
    fn delete_damaged(&self) {
        if let Err(why) = self.store().delete_damaged(i64::MAX) {
            self.alert(&not_cleared(self.mtm(), &why.to_string()));
        }
    }

    pub fn purge(&self) {
        let now = system::now();
        self.ivars().purged.set(now);
        if self.ivars().troubles.has(Trouble::Settings) {
            self.save_settings();
        }
        self.ivars().purging.set(true);
        self.erase();
        // Files made for the other apps are only needed for a moment. Those on the
        // pasteboard may be pasted at any time.
        let lent = self.ivars().lent.get() == Some(self.ivars().board.changeCount());
        self.remove_dragged(|f| {
            if lent {
                return false;
            }
            let age = f.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
            age.is_some_and(|a| a.as_secs() > 3600)
        });
    }

    fn remove_dragged(&self, unwanted: impl Fn(&std::fs::DirEntry) -> bool) {
        let files = std::fs::read_dir(self.drag_dir()).into_iter().flatten().flatten();
        // AirDrop may still be sending the ones that are being shared.
        let free = |f: &std::fs::DirEntry| !self.ivars().shares.need(&f.file_name());
        for f in files.filter(|f| free(f) && unwanted(f)) {
            // A folder for each clip. Version 0.2 left files here.
            let _ = std::fs::remove_dir_all(f.path()).or_else(|_| std::fs::remove_file(f.path()));
        }
    }

    fn drag_dir(&self) -> PathBuf {
        self.ivars().dir.join("Drag")
    }

    // MARK: Panel

    /// The first press opens the panel. As long as the modifiers stay down, each other
    /// one moves down the list. Once they have been let go, the next one closes it.
    pub fn press_shortcut(&self) {
        if self.with_panel(Panel::press_again) == Some(true) {
            return;
        }
        let Hotkey { key_code, modifiers } = self.ivars().settings.borrow().hotkey;
        let modifiers = system::from_carbon(modifiers);
        // Before opening, which takes a moment. The tests have a keyboard of their own.
        let down = if self.ivars().live { system::modifiers_down() } else { modifiers };
        self.toggle_panel(false);
        // Function keys may have no modifiers: there is nothing to let go.
        if down.intersects(modifiers) {
            self.with_panel(|p| p.hold(key_code as u16, modifiers));
        }
    }

    pub fn toggle_panel(&self, from_icon: bool) {
        if self.ivars().panel.borrow().is_some() { self.close_panel() } else { self.open_panel(from_icon) }
    }

    /// Where the icon is on the screen, once it is in the menu bar.
    fn icon_frame(&self) -> Option<NSRect> {
        let status = self.ivars().status.borrow();
        status.as_ref().and_then(|s| s.button(self.mtm())).and_then(|b| b.window()).map(|w| w.frame())
    }

    pub fn open_panel(&self, from_icon: bool) {
        // Whoever has seen it does not need the welcome any more.
        self.ivars().welcoming.set(None);
        if self.ivars().panel.borrow().is_some() {
            return;
        }
        // Closing the panel is the end of what could be undone, also when it opens again
        // at once. What could not be erased before does not keep the panel waiting.
        if self.can_undo() {
            self.finish_deleting();
        }
        // Before an empty list, which would look like the end of everything.
        if self.explain_damage() {
            return;
        }
        self.look_at_permission();
        let front = self.ivars().front.borrow().clone();
        self.check_pasteboard(front);
        self.wait_for_last_copy();
        let panel = Panel::new(self.mtm(), self.icon_frame(), from_icon);
        *self.ivars().panel.borrow_mut() = Some(panel.clone());
        panel.show();
        self.say_left_out(&panel);
    }

    /// The first time ever, the panel shows where Copylatch lives and what to do.
    pub fn welcome(&self) {
        self.welcome_after(0, 0.0);
    }

    fn welcome_after(&self, tries: u32, seconds: f64) {
        self.ivars().welcoming.set(Some(tries));
        // SAFETY: the selector exists and takes one object argument.
        unsafe { self.performSelector_withObject_afterDelay(sel!(welcomeUnderIcon:), None, seconds) };
    }

    pub fn close_panel(&self) {
        // Taken out first: closing makes the window resign key, which calls us again.
        let Some(panel) = self.ivars().panel.borrow_mut().take() else { return };
        panel.close();
        *self.ivars().closing.borrow_mut() = Some(panel);
        // SAFETY: the selector exists and takes one object argument.
        unsafe { self.performSelector_withObject_afterDelay(sel!(reap:), None, 0.0) };
    }

    /// Forgets where the panel was dragged and how large it was made.
    pub fn reset_panel(&self) {
        self.apply(Settings { panel: Arrangement::default(), ..self.settings() });
        self.with_panel(Panel::arrange);
    }

    pub fn with_panel<R>(&self, f: impl FnOnce(&Panel) -> R) -> Option<R> {
        let panel = self.ivars().panel.borrow().clone();
        panel.map(|p| f(&p))
    }

    pub fn store(&self) -> std::cell::Ref<'_, Store> {
        self.ivars().store.borrow()
    }

    /// Damage is remembered for as long as the history is open. For the tests that make some
    /// and mend it.
    #[cfg(feature = "self-test")]
    pub fn open_history_again(&self) {
        let v = self.ivars();
        drop(v.store.replace(Store::in_memory().expect("a history")));
        v.store.replace(Store::open(&v.dir.join(HISTORY)).expect("the history"));
    }

    // MARK: Actions on a clip

    /// Whether choosing a clip pastes it. Whoever asks for it without giving the
    /// permission only gets a copy, and everything says so.
    pub fn pastes(&self) -> bool {
        self.ivars().settings.borrow().paste_directly && self.ivars().may_paste.get()
    }

    /// It may have changed in System Settings. Once for each window that opens and each
    /// paste, not for each row.
    pub fn look_at_permission(&self) {
        if self.ivars().live {
            self.ivars().may_paste.set(system::can_paste(false));
        }
    }

    /// Puts the clip back on the pasteboard and, if asked, pastes it. False if it could
    /// not: then the panel stays, and there is nothing to paste. Like the other ways to
    /// choose, not while ⌘V is still to be pressed: it would paste this one instead.
    pub fn use_clip(&self, id: i64, plain: bool, paste: bool) -> bool {
        let v = self.ivars();
        if self.is_pasting() {
            return false;
        }
        v.chosen_in.set(self.in_front());
        let Some(reps) = check("cannot read a clip", v.store.borrow().representations(id)) else { return false };
        if reps.is_empty() {
            return false;
        }
        let reps = pasteboard::without_lost_file(reps);
        self.put(&reps, plain, &[id], paste)
    }

    /// The same for several clips, as a single copy. False also when they do not go
    /// together. They are not a new clip, as the one of `use_clip` is
    /// not: all of them move to the top. Together they never have a format, whatever
    /// `plain` says.
    pub fn use_clips(&self, ids: &[i64], plain: bool, paste: bool) -> bool {
        if let [id] = ids {
            return self.use_clip(*id, plain, paste);
        }
        if self.is_pasting() {
            return false;
        }
        self.ivars().chosen_in.set(self.in_front());
        let Some(reps) = self.together(ids) else { return false };
        if !self.put(&reps, false, ids, paste) {
            return false;
        }
        if reps.iter().any(|r| r.uti == uti::FILE_URL) {
            self.ivars().lent.set(Some(self.ivars().seen.get()));
        }
        true
    }

    fn put(&self, reps: &[Representation], plain: bool, ids: &[i64], paste: bool) -> bool {
        let v = self.ivars();
        let secret = self.any_hidden(ids);
        if !self.write(reps, plain, secret) {
            self.refused();
            return false;
        }
        if let [id] = ids {
            v.current.set(Some((v.seen.get(), *id)));
        }
        check("cannot update a clip", v.store.borrow().touch_all(ids, system::now()));
        self.hold_longer(ids);
        ids.iter().for_each(|id| self.is_latest(*id, v.seen.get()));
        self.finish_choice(ids, paste);
        true
    }

    fn any_hidden(&self, ids: &[i64]) -> bool {
        ids.iter().any(|id| check("cannot read a clip", self.store().is_hidden(*id)).unwrap_or(true))
    }

    fn hold_longer(&self, ids: &[i64]) {
        check("cannot hold a clip", self.store().hold_longer(ids, system::steady()));
    }

    /// These clips are on the pasteboard: says so, and pastes them if asked to.
    fn finish_choice(&self, ids: &[i64], paste: bool) {
        self.look_at_permission();
        let pasted = paste && self.pastes();
        // Before the panel closes, or there would be no window to say it from. It is rare
        // that a paste is then given up, and `press_paste` says so.
        self.say_used(pasted, ids.len());
        self.close_panel();
        // Once for several clips.
        if let Some(id) = ids.first() {
            self.signal(*id, pasted);
        }
        if paste {
            self.paste(ids.len());
        }
    }

    /// Texts can be changed, unless they are as long as a book.
    pub fn can_edit(&self, clip: &Clip) -> bool {
        let long = || check("cannot read a clip", self.store().text_bytes(clip.id)).unwrap_or(0);
        clip.hidden.is_none()
            && matches!(clip.kind, Kind::Text | Kind::Link)
            && (1..=editor::MAX_BYTES).contains(&long())
    }

    /// Whether pasting it as plain text would make a difference.
    pub fn has_format(&self, clip: &Clip) -> bool {
        matches!(clip.kind, Kind::Text | Kind::Link)
            && check("cannot read a clip", self.store().is_formatted(clip.id)).unwrap_or(false)
    }

    /// Opens a text in a window of its own, where the panel was.
    pub fn edit(&self, id: i64) {
        let open = self.ivars().editors.borrow().iter().find(|e| e.clip() == Some(id) && !e.is_closed()).cloned();
        let Some(editor) = open.or_else(|| self.new_editor(id)) else { return };
        self.close_panel();
        editor.show();
    }

    fn new_editor(&self, id: i64) -> Option<Retained<Editor>> {
        check("cannot read a clip", self.store().clip(id)).flatten().filter(|c| self.can_edit(c))?;
        let text = check("cannot read a clip", self.store().text(id, editor::MAX_BYTES as u32)).flatten()?;
        let formatted = check("cannot read a clip", self.store().is_formatted(id)).unwrap_or(false);
        let (panel, area) = self.with_panel(Panel::place)?;
        let editor = Editor::new(self.mtm(), Some(id), &text, formatted, panel, area);
        self.ivars().editors.borrow_mut().push(editor.clone());
        Some(editor)
    }

    /// Opens an empty text to write, where the panel is or else under the icon. There is
    /// one at a time: the second time it comes back, with what is in it.
    pub fn new_text(&self) {
        let open = self.ivars().editors.borrow().iter().find(|e| e.is_new() && !e.is_closed()).cloned();
        let editor = open.unwrap_or_else(|| {
            let (place, area) = self.with_panel(Panel::place).unwrap_or_else(|| self.under_icon());
            let editor = Editor::new(self.mtm(), None, "", false, place, area);
            self.ivars().editors.borrow_mut().push(editor.clone());
            editor
        });
        self.close_panel();
        editor.show();
    }

    /// A point to open a window from, and the part of its screen that windows can use. In the
    /// middle, if the menu bar has no room for the icon.
    fn under_icon(&self) -> (NSRect, NSRect) {
        let screens = NSScreen::screens(self.mtm());
        let icon = self.icon_frame();
        let on = icon.and_then(|i| Some((i, screens.iter().find(|s| is_on_top(i, s.frame()))?.visibleFrame())));
        if let Some((icon, area)) = on {
            return (views::rect(icon.origin.x, icon.origin.y - 4.0, 0.0, 0.0), area);
        }
        let area = NSScreen::mainScreen(self.mtm()).map_or(NSRect::ZERO, |s| s.visibleFrame());
        (views::rect(area.mid().x - 220.0, area.mid().y, 440.0, 100.0), area)
    }

    pub fn with_editor<R>(&self, window: &NSWindow, f: impl FnOnce(&Editor) -> R) -> Option<R> {
        let editor = self.ivars().editors.borrow().iter().find(|e| e.is(window)).cloned();
        editor.map(|e| f(&e))
    }

    pub fn editor_closed(&self) {
        // SAFETY: the selector exists and takes one object argument.
        unsafe { self.performSelector_withObject_afterDelay(sel!(reap:), None, 0.5) };
        self.show_restart();
        if self.changed_texts().is_empty() {
            if self.ivars().leaving.get().is_some() {
                // The window is still closing. While macOS waits, only some modes run.
                // SAFETY: as above.
                unsafe {
                    let modes = NSArray::from_slice(&[NSRunLoopCommonModes]);
                    self.performSelector_withObject_afterDelay_inModes(sel!(goOn:), None, 0.0, &modes);
                }
            } else if self.ivars().restarting.get() {
                self.restart();
            }
        }
    }

    // MARK: Leaving

    fn changed_texts(&self) -> Vec<Retained<Editor>> {
        self.ivars().editors.borrow().iter().filter(|e| !e.is_closed() && e.is_changed()).cloned().collect()
    }

    /// Whether no changed text would be lost by leaving now. Otherwise each window asks,
    /// and once all of them have closed it goes on by itself.
    pub fn settle_texts(&self, leaving: Leaving) -> bool {
        self.show_restart();
        let texts = self.changed_texts();
        if texts.is_empty() {
            return true;
        }
        // macOS cannot be left without its answer.
        if self.ivars().leaving.get() != Some(Leaving::Quitting) {
            self.ivars().leaving.set(Some(leaving));
        }
        for e in texts {
            e.show();
            e.ask(true);
        }
        false
    }

    /// Goes on with what was waiting for the changed texts.
    fn leave(&self) {
        // The app behind is still waiting for its ⌘V, which then comes back here.
        if self.is_pasting() {
            return;
        }
        // One of the others may have changed since they were looked at.
        if !self.changed_texts().is_empty() {
            return self.kept_editing();
        }
        match self.ivars().leaving.take() {
            Some(Leaving::Quitting) => self.answer_quitting(true),
            Some(Leaving::Uninstalling) => uninstall::start(),
            Some(Leaving::Updating) => self.ivars().updates.install(),
            None => {}
        }
    }

    /// One answer of this kind is enough to stay, and so is writing in any of the texts.
    pub fn kept_editing(&self) {
        let Some(leaving) = self.ivars().leaving.take() else { return };
        self.changed_texts().iter().for_each(|e| e.ask(false));
        if leaving == Leaving::Quitting {
            self.answer_quitting(false);
            if self.ivars().restarting.get() {
                voice::say(|| tr().restart_waits.into());
            }
        }
    }

    /// The window of an update that is in place says whether a text keeps it waiting.
    fn show_restart(&self) {
        if self.ivars().restarting.get()
            && let Some(w) = self.updates().window()
        {
            w.set_waiting(!self.changed_texts().is_empty());
        }
    }

    fn answer_quitting(&self, quit: bool) {
        #[cfg(feature = "self-test")]
        if quit && !self.ivars().live {
            crate::selftest::has_quit();
            return self.answer_quitting(false);
        }
        NSApplication::sharedApplication(self.mtm()).replyToApplicationShouldTerminate(quit);
    }

    /// Quits for the new version, which starts by itself. If somebody goes on with a
    /// text, it waits until that is done.
    pub fn restart(&self) {
        self.ivars().restarting.set(true);
        // Later: inside a block of the main queue, the others would wait for the answer.
        // SAFETY: the selector exists and takes one object argument.
        unsafe { self.performSelector_withObject_afterDelay(sel!(restart:), None, 0.0) };
    }

    /// The tests never quit for good, and the next app would not have to restart.
    #[cfg(feature = "self-test")]
    pub fn start_afresh(&self) {
        self.ivars().restarting.set(false)
    }

    // MARK: Changed texts

    /// A text written by hand, from where the one it was came from, if there was one.
    fn changed(&self, id: Option<i64>, text: &str) -> Option<(Capture, Kind)> {
        let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: text.into() }];
        let clip = id.and_then(|id| check("cannot read a clip", self.store().clip(id)).flatten());
        let from = clip.map(|c| (c.app_id, c.app_name, c.source_url)).unwrap_or_default();
        Capture { reps, app_id: from.0, app_name: from.1, source_url: from.2 }.normalize()
    }

    /// Copies a changed text, and pastes it if that is what choosing a clip does. It
    /// is a new clip: the other one stays as it was. False if macOS did not take it.
    pub fn use_text(&self, id: Option<i64>, text: &str) -> bool {
        let v = self.ivars();
        if self.is_pasting() {
            return false;
        }
        v.chosen_in.set(self.in_front());
        let Some((mut capture, kind)) = self.changed(id, text) else { return false };
        let taken = self.taken_now();
        if !self.write(&capture.reps, false, taken.hides && secret_in(&capture, kind).is_some()) {
            self.refused();
            return false;
        }
        self.look_at_permission();
        let pasted = self.pastes();
        self.say_used(pasted, 1);
        if !self.paused() {
            self.keep(&mut capture, kind, None, taken, v.seen.get(), pasted);
        }
        self.paste(1);
        true
    }

    /// Changes a text of the history for good, or adds it. False if it is not there.
    pub fn rewrite(&self, id: Option<i64>, text: &str) -> bool {
        let Some((capture, kind)) = self.changed(id, text) else { return false };
        let there = id.map_or(Some(false), |id| {
            let there = check("cannot change a clip", self.ivars().store.borrow_mut().rewrite(id, &capture, kind));
            // What was written is not lost, not even with its clip. If it was not written,
            // the old text is still to be erased.
            if there == Some(true) {
                self.not_deleted(id);
            }
            there
        });
        let saved = there.is_some_and(|there| {
            // It was erased in the meantime.
            there || {
                let new = self.ivars().store.borrow_mut().insert(&capture, kind, None, system::now());
                check("cannot store a clip", new).inspect(|new| self.not_deleted(new.id)).is_some()
            }
        });
        self.with_panel(Panel::reload);
        saved
    }

    /// Adds a text written by hand to the pinned clips, with a name unless it is empty. Not a
    /// copy: nothing goes on the pasteboard, and it works also in a pause. False if it is not
    /// in the history.
    pub fn add_text(&self, name: &str, text: &str) -> bool {
        let Some((capture, kind)) = self.changed(None, text) else { return false };
        let stored = self.ivars().store.borrow_mut().insert_pinned(&capture, kind, name, system::now());
        let Some(stored) = check("cannot store a clip", stored) else { return false };
        self.not_deleted(stored.id);
        voice::say(|| tr().did_save_and_pin.into());
        self.signal(stored.id, true);
        self.with_panel(Panel::reload);
        true
    }

    /// Puts the text inside an image on the pasteboard. It does not become a clip: the
    /// image, which goes to the top, is found by it. False if it could not.
    pub fn copy_image_text(&self, id: i64) -> bool {
        let v = self.ivars();
        if self.is_pasting() {
            return false;
        }
        let Some(text) = check("cannot read a clip", v.store.borrow().image_text(id)).flatten() else { return false };
        let text = Representation { item: 0, uti: uti::TEXT.into(), data: text.into_bytes() };
        if !self.write(&[text], true, false) {
            self.refused();
            return false;
        }
        check("cannot update a clip", v.store.borrow().touch(id, system::now()));
        self.is_latest(id, v.seen.get());
        self.say_used(false, 1);
        self.close_panel();
        self.signal(id, false);
        true
    }

    fn say_used(&self, pasted: bool, count: usize) {
        voice::say(|| several_clips(if pasted { tr().did_paste } else { tr().did_copy }, count));
    }

    /// False if macOS did not take the contents.
    fn write(&self, reps: &[Representation], plain: bool, secret: bool) -> bool {
        let v = self.ivars();
        let written = pasteboard::write(&v.board, reps, plain, secret);
        // Our own copy is not a new one.
        v.seen.set(v.board.changeCount());
        v.queue.end();
        written
    }

    pub fn sum(&self, ids: &[i64]) -> Sum {
        #[cfg(feature = "self-test")]
        crate::selftest::SUMS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        check("cannot read the clips", self.ivars().store.borrow().sum(ids)).unwrap_or_default()
    }

    /// What several clips are as a single copy, in this order: one text, or many files.
    /// Nothing when they do not go together.
    pub fn together(&self, ids: &[i64]) -> Option<Vec<Representation>> {
        match self.sum(ids).together(pasteboard::MAX_BYTES as u64) {
            Together::Text => {
                let mut all = String::new();
                for id in ids {
                    several::add_text(&mut all, &self.plain_text(*id)?);
                }
                Some(vec![Representation { item: 0, uti: uti::TEXT.into(), data: all.into_bytes() }])
            }
            Together::Files => {
                let (mut all, mut pictures) = (Vec::new(), 0);
                for id in ids {
                    let kind = check("cannot read a clip", self.store().clip(*id)).flatten()?.kind;
                    let files = if kind == Kind::Image {
                        // One at a time, so they are never in memory together.
                        let files = self.image_files(*id, pictures);
                        pictures += files.len();
                        files.iter().enumerate().flat_map(|(n, f)| file(n as u32, f)).collect()
                    } else {
                        check("cannot read a clip", self.store().representations(*id))?
                    };
                    if files.is_empty() {
                        return None;
                    }
                    several::add_items(&mut all, files);
                }
                Some(all)
            }
            Together::Mixed | Together::TooLarge => None,
        }
    }

    fn plain_text(&self, id: i64) -> Option<String> {
        let store = self.store();
        if check("cannot read a clip", store.is_formatted(id))? {
            let texts = pasteboard::texts(&check("cannot read a clip", store.representations(id))?);
            let texts: Vec<String> = texts.into_iter().map(|(_, text)| text).collect();
            return (!texts.is_empty()).then(|| texts.join("\n"));
        }
        check("cannot read a clip", store.text(id, pasteboard::MAX_BYTES as u32))?
    }

    /// The process that gets the keys. Not the window: an app may have a panel that takes
    /// the keyboard without coming to the front.
    fn in_front(&self) -> Option<i32> {
        #[cfg(feature = "self-test")]
        if !self.ivars().live {
            return crate::selftest::in_front();
        }
        NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier())
    }

    fn press_in_front(&self) {
        #[cfg(feature = "self-test")]
        crate::selftest::pressed_paste();
        if self.ivars().live {
            self.ivars().pressed.set(Some((1, Instant::now())));
            system::press_paste();
        }
    }

    /// Pastes what was just copied, for those who want so.
    fn paste(&self, count: usize) {
        let v = self.ivars();
        if !v.settings.borrow().paste_directly {
            return;
        }
        if !v.may_paste.get() {
            // Where the permission is missing it is explained, once per launch. macOS may
            // not show its own dialog, and does not say so.
            if !v.asked.replace(true) {
                self.show_settings(Some(tr().general));
            }
            return;
        }
        v.pastes.set(v.pastes.get() + 1);
        // The paste comes first.
        v.erase_after.set(v.erase_after.get().max(Instant::now() + Duration::from_secs_f64(PASTED_AFTER)));
        v.pasting.set(Some(count));
        // The app behind needs a moment to get the keyboard back. Also while macOS waits to
        // quit.
        // SAFETY: the selector exists and takes one object argument.
        unsafe {
            let modes = NSArray::from_slice(&[NSRunLoopCommonModes]);
            self.performSelector_withObject_afterDelay_inModes(sel!(pressPaste:), None, 0.06, &modes);
        }
        if !v.live {
            return;
        }
        if !self.deleted().is_empty() {
            // Erasing many clips takes longer than that, and the paste comes first.
            // SAFETY: as above, and it cancels only a request made by this object.
            unsafe {
                NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(self, sel!(reap:), None);
                self.performSelector_withObject_afterDelay(sel!(reap:), None, PASTED_AFTER);
            }
        }
    }

    /// The user wants to let us paste.
    pub fn request_paste(&self) {
        let v = self.ivars();
        v.permission_requests.set(v.permission_requests.get() + 1);
        if v.live {
            system::request_paste();
        }
    }

    /// Takes clips out of the list. They are erased once the panel has closed, and until
    /// then they can come back.
    pub fn delete(&self, ids: &[i64]) {
        if self.ivars().notified.get().is_some_and(|id| ids.contains(&id)) {
            self.end_notification();
        }
        if self.with_panel(|_| ()).is_none() {
            // Nowhere to undo it from.
            self.ivars().to_erase.borrow_mut().extend(ids);
            return self.erase();
        }
        self.ivars().undo.borrow_mut().push(Undo::Deleted(ids.to_vec()));
        self.with_panel(|p| p.change(Change::Done));
        self.show_undo();
        voice::say(|| {
            let what = several_clips(tr().did_delete, ids.len());
            let next = self.with_panel(Panel::after_delete);
            [Some(what), Some(tr().undo_hint.into()), next].into_iter().flatten().collect::<Vec<_>>().join(". ")
        });
    }

    /// Erases what was deleted, cleared or is over the limits, for a moment. What is left
    /// goes on by itself, with room in between for everything else.
    fn erase(&self) {
        if self.erase_for(ERASE_FOR) {
            // SAFETY: the selector exists and takes one object argument. It cancels only a
            // request made by this object.
            unsafe {
                NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(self, sel!(eraseMore:), None);
                self.performSelector_withObject_afterDelay(sel!(eraseMore:), None, ERASE_PAUSE);
            }
        }
    }

    /// Nobody will be there later. What is deleted would come back, so it is waited for, but
    /// not when a step fails or erases nothing.
    pub fn finish_erasing(&self) {
        // The limits can wait.
        self.ivars().purging.set(false);
        let start = Instant::now();
        while self.erase_for(Duration::ZERO) {
            let deleted = !self.ivars().to_erase.borrow().is_empty();
            if start.elapsed() >= if deleted { DELETE_LAST } else { ERASE_LAST } {
                break;
            }
        }
    }

    /// One step at least. Returns whether there is more. What cannot be erased stays out of
    /// the list, and it tries again later: with the next panel that closes, or after a while.
    fn erase_for(&self, longest: Duration) -> bool {
        let v = self.ivars();
        let start = Instant::now();
        loop {
            let deleting = !v.to_erase.borrow().is_empty() || v.store.borrow().is_clearing();
            let more = if deleting { self.erase_step() } else { self.purge_step() };
            if deleting {
                self.set_trouble(Trouble::Erasing, more.is_none());
                if more.is_none() {
                    v.erase_after.set(Instant::now() + ERASE_AGAIN_AFTER);
                }
            }
            if more != Some(true) || start.elapsed() >= longest {
                return more == Some(true);
            }
        }
    }

    /// Nothing if it did not work.
    fn erase_step(&self) -> Option<bool> {
        let v = self.ivars();
        let mut ids: Vec<i64> = v.to_erase.borrow().iter().copied().collect();
        // Always the same one first, or two large ones would take turns and never end.
        ids.sort_unstable_by(|a, b| b.cmp(a));
        if ids.is_empty() {
            let more = check("cannot clear the history", v.store.borrow().clear_some())?;
            return Some(more || v.purging.get());
        }
        v.queue.forget(&ids);
        // Also if the disk does not let us erase the rest.
        check("cannot forget the hidden clips", v.store.borrow().let_go(&ids));
        let gone = check("cannot delete a clip", v.store.borrow().erase_some(&ids))?;
        v.to_erase.borrow_mut().retain(|id| !ids[..gone].contains(id));
        let gone: HashSet<String> = ids[..gone].iter().map(i64::to_string).collect();
        self.remove_dragged(|f| gone.contains(&*f.file_name().to_string_lossy()));
        Some(gone.len() < ids.len() || v.store.borrow().is_clearing() || v.purging.get())
    }

    fn purge_step(&self) -> Option<bool> {
        let v = self.ivars();
        // The oldest clips may be waiting to be pasted, or room may be made by an undo.
        if !v.purging.get() || v.queue.left() > 0 || self.can_undo() {
            return Some(false);
        }
        let limits = Retention::from(&*v.settings.borrow());
        let step = check("cannot apply the limits", v.store.borrow().enforce_some(&limits, system::now()));
        let more = step.is_some_and(|s| s.is_some());
        v.purging.set(more);
        Some(more)
    }

    /// Not every time: with a locked file each try can take seconds.
    pub fn erase_if_due(&self, now: Instant) {
        let v = self.ivars();
        let busy = !v.to_erase.borrow().is_empty() || v.store.borrow().is_clearing() || v.purging.get();
        if busy && now >= v.erase_after.get() {
            self.erase();
        }
    }

    // MARK: Undo

    pub fn can_undo(&self) -> bool {
        !self.ivars().undo.borrow().is_empty()
    }

    /// The clips that are out of the list and not erased yet.
    pub fn deleted(&self) -> HashSet<i64> {
        let undo = self.ivars().undo.borrow();
        let deleted = undo.iter().flat_map(|u| match u {
            Undo::Deleted(ids) | Undo::Ignored { hidden: ids, .. } => &ids[..],
            Undo::Pinned(_) => &[],
        });
        deleted.chain(self.ivars().to_erase.borrow().iter()).copied().collect()
    }

    /// The footer says the last thing that can be taken back, with the button that does it.
    fn show_undo(&self) {
        let said = self.ivars().undo.borrow().last().map(Undo::said);
        if let Some(said) = said {
            self.with_panel(|p| p.show_notice(&said, (tr().undo, sel!(undoLast:))));
        }
    }

    /// Takes back the last thing done since the panel is open. Then the footer says what
    /// comes next, if there is more.
    pub fn undo(&self) {
        let Some(last) = self.ivars().undo.borrow_mut().pop() else { return };
        if let Undo::Pinned(ids) = &last
            && check("cannot unpin a clip", self.store().pin_all(ids, false)).is_none()
        {
            self.ivars().undo.borrow_mut().push(last);
            self.show_undo();
            return self.not_done(tr().change_not_saved);
        }
        let bring_back = |ids: &[i64], done: &str| {
            self.with_panel(|p| p.bring_back(ids));
            voice::say(|| match ids {
                [id] => {
                    [Some(done.into()), voice::describe(*id)].into_iter().flatten().collect::<Vec<String>>().join(". ")
                }
                _ => several_clips(done, ids.len()),
            });
        };
        match last {
            Undo::Deleted(ids) => bring_back(&ids, tr().did_restore),
            Undo::Pinned(ids) => bring_back(&ids, tr().did_unpin),
            Undo::Ignored { id, name, hidden } => {
                let mut s = self.settings();
                s.ignored_apps.retain(|a| *a != id);
                self.apply(s);
                if !hidden.is_empty() {
                    self.with_panel(Panel::reload);
                }
                voice::say(|| format!("{}, {name}", tr().did_restore));
            }
        }
        self.show_undo();
    }

    /// Copied again or changed, a clip is not to be erased any more.
    fn not_deleted(&self, id: i64) {
        self.ivars().to_erase.borrow_mut().remove(&id);
        let mut undo = self.ivars().undo.borrow_mut();
        undo.retain_mut(|u| {
            let (ids, ends) = match u {
                Undo::Deleted(ids) => (ids, true),
                Undo::Ignored { hidden, .. } => (hidden, false),
                Undo::Pinned(_) => return true,
            };
            ids.retain(|i| *i != id);
            !(ends && ids.is_empty())
        });
        // The notice is about the last thing done, and how many clips it was.
        let last = undo.last().map(Undo::said);
        drop(undo);
        self.with_panel(|p| p.correct_notice(last));
        if self.ivars().to_erase.borrow().is_empty() {
            self.set_trouble(Trouble::Erasing, false);
        }
    }

    /// Erases what was deleted while the panel was open. From here on there is no way
    /// back. Whatever stops the app for a while, such as a question, has to call it first.
    pub fn finish_deleting(&self) {
        let deleted = self.deleted();
        self.ivars().undo.borrow_mut().clear();
        self.ivars().to_erase.replace(deleted);
        if !self.ivars().to_erase.borrow().is_empty() {
            self.erase();
        }
    }

    /// Empties the history, keeping what is pinned.
    pub fn clear(&self) {
        // Those that were pinned would stay.
        self.finish_deleting();
        self.ivars().queue.stop();
        self.end_notification();
        self.stop_reading(|r| !r.asks);
        self.ivars().imports.stop();
        // It can fail for the damaged files alone.
        let started = self.store().start_clearing();
        // If the first step works, the others will.
        let first = self.store().clear_some();
        if first.is_err() {
            check("cannot stop clearing the history", self.store().stop_clearing());
        }
        self.remove_dragged(|_| true);
        self.erase();
        if let Err(why) = started.and(first.map(drop)) {
            eprintln!("copylatch: cannot clear the history: {why}");
            self.alert(&not_cleared(self.mtm(), &why.to_string()));
        }
    }

    /// Pins the clips, or unpins them if they all are.
    pub fn toggle_pin(&self, ids: &[i64]) {
        let v = self.ivars();
        let pinned = self.sum(ids).all_pinned();
        let hidden = self.any_hidden(ids);
        let listed = |ids: &[i64]| {
            let of = |p: &Panel| ids.iter().copied().filter(|id| p.lists(*id)).collect::<Vec<_>>();
            self.with_panel(of).unwrap_or_default()
        };
        let mut gone = listed(ids);
        let done = check("cannot pin a clip", v.store.borrow().pin_all(ids, !pinned));
        self.with_panel(|p| p.change(Change::Done));
        if done.is_none() {
            // It would go away while the user believes that it stays.
            return self.not_done(if hidden { tr().text_not_saved } else { tr().change_not_saved });
        }
        // What was done to them before does not count any more.
        v.undo.borrow_mut().retain_mut(|u| {
            let Undo::Pinned(before) = u else { return true };
            before.retain(|id| !ids.contains(id));
            !before.is_empty()
        });
        let still = listed(&gone);
        gone.retain(|id| !still.contains(id));
        let what = several_clips(if pinned { tr().did_unpin } else { tr().did_pin }, ids.len());
        // Under the folded title a clip seems to be lost, and another one is selected. A key
        // that was hidden is on the disk by now, and to unpin it would not take that back.
        let undoes = !pinned && !gone.is_empty() && !hidden;
        if undoes {
            v.undo.borrow_mut().push(Undo::Pinned(gone));
            self.with_panel(Panel::settle_text);
            self.show_undo();
        } else if !gone.is_empty() {
            self.with_panel(|p| p.show_passing(&what));
        }
        voice::say(|| {
            let hint = undoes.then(|| tr().undo_hint.into());
            let next = self.with_panel(|p| p.next_if_gone(ids)).flatten();
            [Some(what), hint, next].into_iter().flatten().collect::<Vec<_>>().join(". ")
        });
    }

    /// Makes an ordinary clip of a hidden one.
    pub fn keep_hidden(&self, id: i64) {
        if !self.any_hidden(&[id]) {
            return;
        }
        let kept = check("cannot store a clip", self.store().keep_hidden(&[id])).is_some();
        self.with_panel(|p| p.change(Change::Done));
        if kept {
            voice::say(|| tr().did_keep.into());
        } else {
            self.not_done(tr().text_not_saved);
        }
    }

    /// The disk refused what was asked.
    fn not_done(&self, what: &'static str) {
        self.beep();
        self.with_panel(|p| p.show_passing(what));
        voice::say(|| what.into());
    }

    /// Shows a name in place of the title of a clip. An empty one gives the title back. False
    /// if it was not saved.
    pub fn rename(&self, id: i64, name: &str) -> bool {
        let done = check("cannot name a clip", self.ivars().store.borrow().set_name(id, name)).is_some();
        if !done {
            self.not_done(tr().change_not_saved);
        }
        done
    }

    /// Puts a pinned clip in the place of another one. False if that was not saved.
    pub fn move_pinned(&self, id: i64, to: i64) -> bool {
        let done = check("cannot move a clip", self.ivars().store.borrow().move_pinned(id, to)).is_some();
        self.with_panel(|p| p.change(Change::Done));
        if !done {
            self.not_done(tr().change_not_saved);
        }
        done
    }

    pub fn ignore_app(&self, id: &str) {
        if !self.ignores(id) {
            let mut s = self.settings();
            s.ignored_apps.push(id.into());
            self.apply(s);
        }
    }

    /// The same from the panel, where nothing else would show it and it can be undone.
    pub fn never_save_from(&self, id: &str, name: &str) {
        if self.ignores(id) {
            return;
        }
        self.ignore_app(id);
        let hidden = check("cannot read the hidden clips", self.store().hidden_from(id)).unwrap_or_default();
        let gone = !hidden.is_empty();
        self.ivars().undo.borrow_mut().push(Undo::Ignored { id: id.into(), name: name.into(), hidden });
        if gone {
            self.with_panel(|p| p.change(Change::Done));
        }
        self.show_undo();
        voice::say(|| format!("{}. {}", (tr().did_ignore)(name), tr().undo_hint));
    }

    pub fn ignores(&self, id: &str) -> bool {
        self.ivars().settings.borrow().ignored_apps.iter().any(|a| a == id)
    }

    /// Opens the page a clip came from, or the link itself.
    pub fn open_source(&self, id: i64) {
        let Some(url) = self.source_of(id) else { return };
        self.close_panel();
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(&url))
            && self.ivars().live
        {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }

    pub fn source_of(&self, id: i64) -> Option<String> {
        let store = self.ivars().store.borrow();
        let clip = check("cannot read a clip", store.clip(id)).flatten().filter(|c| c.hidden.is_none())?;
        let link = || check("cannot read a clip", store.text(id, 4096)).flatten().map(|t| t.trim().to_string());
        if clip.kind == Kind::Link { link() } else { clip.source_url }
    }

    pub fn save_image(&self, id: i64) {
        let Some(image) = check("cannot read a clip", self.ivars().store.borrow().image(id)).flatten() else { return };
        self.close_panel();
        self.finish_deleting();
        let mtm = self.mtm();
        in_front_while(mtm, || {
            let save = NSSavePanel::savePanel(mtm);
            save.setNameFieldStringValue(&NSString::from_str(&image_name(&image, 0)));
            if save.runModal() != NSModalResponseOK {
                return;
            }
            let Some(path) = save.URL().and_then(|u| u.path()) else { return };
            if let Err(e) = std::fs::write(path.to_string(), &image.data) {
                alert(mtm, tr().image_not_saved, &e.to_string(), None).runModal();
            }
        });
    }

    /// Opens the share menu of macOS where the pointer is.
    pub fn share(&self, id: i64) {
        let contents = self.to_share(id);
        self.close_panel();
        match contents {
            Some(c) => self.ivars().shares.open(id, c, NSEvent::mouseLocation(), self.look().theme),
            None => self.nothing_to_share(id),
        }
    }

    /// Whether there is something other apps can take. Only formatting is not enough.
    pub fn can_share(&self, clip: &Clip) -> bool {
        let text = || check("cannot read a clip", self.ivars().store.borrow().text(clip.id, 1)).flatten();
        clip.hidden.is_none() && (!matches!(clip.kind, Kind::Text | Kind::Link) || text().is_some())
    }

    /// Every picture and file of the clip that is still there, or its text.
    pub fn to_share(&self, id: i64) -> Option<Contents> {
        let store = self.ivars().store.borrow();
        let text = || check("cannot read a clip", store.text(id, 10_000_000)).flatten();
        let files = match check("cannot read a clip", store.clip(id)).flatten()?.kind {
            Kind::Text => return text().map(Contents::Text),
            Kind::Link => return text().map(|t| Contents::Link(t.trim().into())),
            Kind::Image => self.image_files(id, 0),
            Kind::File => {
                let reps = check("cannot read a clip", store.representations(id)).unwrap_or_default();
                // Checking that a file exists needs no permission, unlike opening it.
                pasteboard::files(&reps).into_iter().filter(|f| f.exists()).collect()
            }
        };
        (!files.is_empty()).then_some(Contents::Files(files))
    }

    /// Says why, instead of opening a menu with nothing in it.
    fn nothing_to_share(&self, id: i64) {
        if !self.ivars().live {
            return;
        }
        self.finish_deleting();
        let clip = check("cannot read a clip", self.ivars().store.borrow().clip(id)).flatten();
        let (title, detail) = match clip {
            // Its file could not be written: the disk may be full.
            Some(c) if c.kind == Kind::Image => (tr().image_not_saved, ""),
            _ => (tr().nothing_to_share, tr().nothing_to_share_detail),
        };
        in_front_while(self.mtm(), || alert(self.mtm(), title, detail, None).runModal());
    }

    /// The process with the share menu has quit. Its files last a while more: the app
    /// that received them may be slow to read them.
    pub fn share_ended(&self) {
        for id in self.ivars().shares.take_ended() {
            let folder = std::fs::File::open(self.drag_dir().join(id.to_string()));
            // Not there for a text.
            let _ = folder.and_then(|f| f.set_modified(std::time::SystemTime::now()));
        }
        system::trim_memory();
    }

    /// Writes the pictures to files, for the app they are being dragged to, pasted into
    /// or shared with. Their names count from `first`: together they need different ones.
    pub fn image_files(&self, id: i64, first: usize) -> Vec<PathBuf> {
        let reps = check("cannot read a clip", self.ivars().store.borrow().representations(id)).unwrap_or_default();
        let images = reps.iter().filter(|r| is_image(&r.uti)).enumerate();
        let dir = self.drag_dir().join(id.to_string());
        images.filter_map(|(n, r)| check("cannot write a picture", export(&dir, first + n, r))).collect()
    }

    // MARK: One by one

    /// The other way to use several clips, whatever they are. The first goes like any
    /// other, and each time one is pasted the next takes its place on the pasteboard.
    pub fn use_in_turn(&self, ids: &[i64], plain: bool, paste: bool) -> bool {
        let v = self.ivars();
        if let [id] = ids {
            return self.use_clip(*id, plain, paste);
        }
        if self.is_pasting() {
            return false;
        }
        v.chosen_in.set(self.in_front());
        if !v.queue.start(ids, plain) {
            self.refused();
            return false;
        }
        if v.queue.left() == 0 {
            // All of them are gone.
            v.queue.end();
            return false;
        }
        self.hold_longer(&v.queue.waiting());
        // The others come later.
        self.finish_choice(&ids[..1], paste);
        true
    }

    /// The clip whose turn it was could not go on the pasteboard, and the others do not wait any more.
    pub fn turn_refused(&self) {
        self.beep();
        self.with_panel(|p| p.show_passing(tr().copy_refused));
        voice::say(|| tr().copy_refused.into());
    }

    pub fn queue(&self) -> &Queue {
        &self.ivars().queue
    }

    pub fn board(&self) -> &NSPasteboard {
        &self.ivars().board
    }

    /// What a clip puts on the pasteboard: an empty list if it was deleted, and nothing if
    /// it cannot be read.
    pub fn contents(&self, id: i64) -> Option<Vec<Representation>> {
        check("cannot read a clip", self.store().representations(id)).map(pasteboard::without_lost_file)
    }

    /// The pasteboard has a clip of the queue.
    pub fn wrote(&self, count: isize) {
        self.ivars().seen.set(count);
        self.ivars().pressed.set(None);
    }

    /// The same clip, but no longer for the time of a paste.
    pub fn put_for_good(&self, id: i64, plain: bool) {
        if self.write(&self.contents(id).unwrap_or_default(), plain, self.any_hidden(&[id])) {
            self.ivars().current.set(Some((self.ivars().seen.get(), id)));
        }
    }

    /// How many pastes the app that asks for a clip has to do. None if it is only looking.
    pub fn pastes_due(&self, since: Moment) -> u32 {
        let v = self.ivars();
        match v.pressed.get() {
            // Where nothing can be pasted, ⌘V does nothing. Later it does not count any more.
            Some((times, when)) if when.elapsed().as_secs_f64() < 1.0 => times,
            _ if v.live => system::pastes(since, v.in_front.get()),
            _ => 0,
        }
    }

    /// Whether an app that was behind then may still be: nobody has gone to another one, or
    /// opened a menu, for which some apps have a look.
    pub fn still_behind(&self, since: Moment) -> bool {
        let v = self.ivars();
        v.in_front.get().ago() > since.ago() && !(v.live && system::menu_opened(since))
    }

    pub fn pasted(&self, id: i64) {
        check("cannot update a clip", self.store().touch(id, system::now()));
        // Whoever is filling a form goes on with the others.
        self.hold_longer(&[&[id], &self.ivars().queue.waiting()[..]].concat());
        self.is_latest(id, self.ivars().seen.get());
        self.with_panel(|p| p.change(Change::Arrived(id)));
    }

    pub fn queue_changed(&self) {
        self.draw_icon();
        self.with_panel(Panel::update_footer);
        if self.ivars().queue.left() == 0 {
            // SAFETY: the selector exists and takes one object argument.
            unsafe { self.performSelector_withObject_afterDelay(sel!(reap:), None, 0.0) };
        }
    }

    /// How many clips are still to be pasted one by one, if any.
    pub fn still_to_paste(&self) -> Option<String> {
        let left = self.ivars().queue.left();
        (left > 0).then(|| (tr().still_to_paste)(left as u64))
    }

    // MARK: Settings

    pub fn settings(&self) -> Settings {
        self.ivars().settings.borrow().clone()
    }

    /// Without copying the rest, for those who ask at every row.
    pub fn look(&self) -> Look {
        self.ivars().settings.borrow().look
    }

    /// Whether only the title of the pinned clips is in the list.
    pub fn folds_pinned(&self) -> bool {
        self.ivars().settings.borrow().folded.iter().any(String::is_empty)
    }

    pub fn fold_pinned(&self, on: bool) {
        let mut s = self.settings();
        s.folded.retain(|name| !name.is_empty());
        if on {
            s.folded.push(String::new());
        }
        self.apply(s);
    }

    /// Light or dark for all of our windows. The menu bar icon follows the menu bar.
    fn dress(&self) {
        views::dress(self.mtm(), self.look().theme);
    }

    pub fn apply(&self, s: Settings) {
        let old = self.ivars().settings.replace(s.clone());
        self.save_settings();
        if old.hotkey != s.hotkey {
            self.set_hotkey_enabled(true);
        }
        if old.look.theme != s.look.theme {
            self.dress();
        }
        if old.read_images != s.read_images {
            self.ivars().reader.switched();
        }
        // With the panel open, `never_save_from` lets the user take it back.
        if self.ivars().panel.borrow().is_none() {
            let new = s.ignored_apps.iter().filter(|a| !old.ignored_apps.contains(a));
            let hidden = new.filter_map(|a| check("cannot read the hidden clips", self.store().hidden_from(a)));
            self.erase_hidden(&hidden.flatten().collect::<Vec<_>>());
        }
        if Retention::from(&old) != Retention::from(&s) {
            // Not right away: a wrong click must not delete anything. The timer
            // applies the new limits a few minutes from now.
            self.ivars().purged.set(system::now());
        }
    }

    /// Until it works, it is tried again after each copy and with the limits.
    fn save_settings(&self) {
        let v = self.ivars();
        let saved = v.store.borrow_mut().save_settings(&v.settings.borrow());
        // Nobody needs to know: it only matters if the history is damaged one day.
        if v.store.borrow().is_on_disk() {
            check("cannot write the settings again", settings_file::keep(&v.dir, &v.settings.borrow()));
        }
        let saved = check("cannot save the settings", saved).is_some();
        let news = !saved && !v.troubles.has(Trouble::Settings);
        v.settings_unsaid.set(!saved && (news || v.settings_unsaid.get()));
        self.set_trouble(Trouble::Settings, !saved);
        self.say_settings_soon();
    }

    /// Where the settings are being changed the bottom of the panel is not there to say that
    /// they were not saved. Until somebody is there to read it, the alert waits.
    pub fn say_settings_soon(&self) {
        let v = self.ivars();
        if v.settings_unsaid.get() && v.prefs.borrow().is_some() {
            // Later: this one may still be changing.
            // SAFETY: the selector exists and takes one object argument.
            unsafe { self.performSelector_withObject_afterDelay(sel!(saySettings:), None, 0.0) };
        }
    }

    /// macOS did not give us the shortcut of the settings.
    pub fn shortcut_refused(&self) -> bool {
        self.ivars().shortcut_refused.get()
    }

    /// Off while recording a new shortcut, or pressing it would open the panel.
    pub fn set_hotkey_enabled(&self, on: bool) -> bool {
        let mut slot = self.ivars().hotkey.borrow_mut();
        // The old one must go first, or registering the same keys fails.
        *slot = None;
        if on && self.ivars().live {
            *slot = RegisteredHotkey::new(self.ivars().settings.borrow().hotkey);
            self.ivars().shortcut_refused.set(slot.is_none());
        }
        slot.is_some()
    }

    pub fn open_settings(&self) {
        self.show_settings(None);
    }

    /// What macOS calls "About" is a page of the settings here.
    pub fn open_about(&self) {
        self.show_settings(Some(tr().about));
    }

    fn show_settings(&self, page: Option<&str>) {
        self.close_panel();
        // They say how many clips there are.
        self.finish_deleting();
        let mtm = self.mtm();
        if self.ivars().prefs.borrow().is_none() {
            let prefs = Prefs::new(mtm);
            *self.ivars().prefs.borrow_mut() = Some(prefs);
        }
        if let Some(p) = self.ivars().prefs.borrow().as_ref() {
            if let Some(page) = page {
                p.turn_to(page);
            }
            p.show();
        }
        if self.ivars().live {
            come_forward(mtm);
        }
    }

    /// Nothing means the language of the Mac.
    pub fn set_language(&self, choice: Option<Language>) {
        if self.ivars().live {
            strings::remember(choice);
        }
        strings::speak(choice);
        self.draw_icon();
        let Some(old) = self.ivars().prefs.borrow_mut().take() else { return };
        old.leave();
        let new = Prefs::new(self.mtm());
        new.replace(&old);
        *self.ivars().prefs.borrow_mut() = Some(new);
        // It is still handling the click, so it is freed later.
        *self.ivars().closing_prefs.borrow_mut() = Some(old);
        self.set_hotkey_enabled(true);
        // SAFETY: the selector exists and takes one object argument.
        unsafe { self.performSelector_withObject_afterDelay(sel!(reap:), None, 0.5) };
    }

    /// Or it has been left as it was: another app may have let it go.
    pub fn shortcut_changed(&self) {
        let prefs = self.ivars().prefs.borrow().clone();
        if let Some(p) = prefs {
            p.show_refusal();
        }
    }

    pub fn settings_page(&self) -> &Cell<isize> {
        &self.ivars().settings_page
    }

    pub fn settings_closed(&self) {
        // Called while the window is still closing, so it is freed later.
        let prefs = self.ivars().prefs.borrow_mut().take();
        *self.ivars().closing_prefs.borrow_mut() = prefs;
        self.set_hotkey_enabled(true);
        // SAFETY: the selector exists and takes one object argument.
        unsafe { self.performSelector_withObject_afterDelay(sel!(reap:), None, 0.5) };
    }

    pub fn updates(&self) -> &Updates {
        &self.ivars().updates
    }

    pub fn reader(&self) -> &Reader {
        &self.ivars().reader
    }

    pub fn update_window_closed(&self) {
        self.ivars().updates.window_closed();
        // The texts have nothing to answer any more, or the next offer would install itself.
        if self.ivars().leaving.get() == Some(Leaving::Updating) {
            self.kept_editing();
        }
        // SAFETY: the selector exists and takes one object argument.
        unsafe { self.performSelector_withObject_afterDelay(sel!(reap:), None, 0.5) };
    }

    /// Also when the time is up, until `resume_if_due` has left out what was copied
    /// in the meantime.
    pub fn paused(&self) -> bool {
        self.ivars().settings.borrow().paused_until != 0
    }

    /// When the pause ends, or that it does not. Nothing while not paused.
    pub fn paused_text(&self) -> Option<String> {
        pause_text(self.ivars().settings.borrow().paused_until)
    }

    /// Saves nothing until then. 0 is to start again. It is a setting, so it lasts
    /// also when the Mac restarts.
    pub fn pause_until(&self, until: i64) {
        if until != 0 || self.paused() {
            // First: that it could not be saved matters more, and would be cut short.
            voice::say(|| pause_text(until).unwrap_or_else(|| tr().did_resume.into()));
        }
        self.with_panel(Panel::forget_opening);
        self.stop_reading(|r| r.asks);
        self.ivars().next.take();
        self.apply(Settings { paused_until: until, ..self.settings() });
        // Whatever was copied while paused stays out for good.
        self.ivars().seen.set(self.ivars().board.changeCount());
        self.draw_icon();
        self.with_panel(Panel::update_empty);
        self.with_panel(Panel::update_footer);
    }

    pub fn resume_if_due(&self) {
        if self.paused() && self.ivars().settings.borrow().paused_until <= system::now() {
            self.pause_until(0);
        }
    }

    pub fn confirm_clear(&self) {
        self.close_panel();
        self.finish_deleting();
        let mtm = self.mtm();
        if in_front_while(mtm, || clear_question(mtm).runModal()) == NSAlertFirstButtonReturn {
            self.clear();
            if let Some(p) = self.ivars().prefs.borrow().as_ref() {
                p.refresh();
            }
        }
    }

    /// Closes the history and deletes what is not to be kept, just before quitting
    /// for good. From here on nothing is written to the disk.
    pub fn erase_data(&self, keep: Keep) -> Result<(), String> {
        // Closing is when the panel saves where it was just moved.
        self.close_panel();
        self.ivars().imports.stop();
        self.finish_deleting();
        self.finish_erasing();
        check("cannot forget the hidden clips", self.store().forget_hidden());
        let nowhere = Store::in_memory().map_err(|e| e.to_string())?;
        self.ivars().store.replace(nowhere).remove(&self.ivars().dir, keep)
    }

    /// The folder of the history and the settings.
    pub fn dir(&self) -> &Path {
        &self.ivars().dir
    }

    // MARK: The history of Maccy

    pub fn imports(&self) -> &Import {
        &self.ivars().imports
    }

    pub fn history_file(&self) -> PathBuf {
        self.ivars().dir.join(HISTORY)
    }

    pub fn store_mut(&self) -> std::cell::RefMut<'_, Store> {
        self.ivars().store.borrow_mut()
    }

    /// It has begun, has gone on or is `over`. Whoever is choosing a clip meanwhile finds the
    /// others where they were.
    pub fn import_changed(&self, over: bool) {
        self.with_panel(|p| {
            if over || p.is_empty() {
                p.reload()
            }
        });
        if let Some(p) = self.ivars().prefs.borrow().as_ref() {
            p.refresh();
        }
        if over {
            self.ivars().reader.look_again();
        }
    }

    // MARK: Menu bar

    /// What the icon says now.
    pub fn icon(&self) -> MenuIcon {
        MenuIcon::of(self.paused(), self.ivars().troubles.fault().is_some(), self.ivars().copied.get())
    }

    /// Also what VoiceOver reads on the icon.
    pub fn tip(&self) -> String {
        let troubles = self.ivars().troubles.all().map(Trouble::text);
        let rest = [self.still_to_paste(), self.paused_text()].into_iter().flatten();
        ["Copylatch".to_string()].into_iter().chain(troubles).chain(rest).collect::<Vec<_>>().join("\n")
    }

    fn draw_icon(&self) {
        if let Some(b) = self.ivars().status.borrow().as_ref().and_then(|s| s.button(self.mtm())) {
            b.setImage(Some(&views::menu_icon(self.icon())));
            let left = self.ivars().queue.left();
            b.setTitle(&NSString::from_str(&views::menu_number(left, self.ivars().queue.begun())));
            b.setImagePosition(if left > 0 {
                NSCellImagePosition::ImageLeading
            } else {
                NSCellImagePosition::ImageOnly
            });
            let tip = self.tip();
            b.setToolTip(Some(&NSString::from_str(&tip)));
            // Otherwise VoiceOver would only read the number.
            b.setAccessibilityLabel(Some(&NSString::from_str(&tip.replace('\n', ", "))));
        }
    }

    /// The menu of the icon. It ends like the one in the panel.
    pub fn icon_menu(&self) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm());
        for trouble in self.ivars().troubles.all() {
            // Only to be read: there is nothing to choose.
            let line = NSMenuItem::new(self.mtm());
            line.setTitle(&NSString::from_str(&trouble.text()));
            line.setEnabled(false);
            menu.addItem(&line);
        }
        if menu.numberOfItems() > 0 {
            menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        }
        self.add_way_out(&menu);
        self.add_new_text(&menu);
        let open = self.add_item(&menu, tr().open_history, "list.clipboard", sel!(openFromMenu:));
        if !self.shortcut_refused() {
            views::set_keys(&open, &system::describe(self.settings().hotkey));
        }
        if self.paused() {
            self.add_item(&menu, tr().resume, "play.circle", sel!(resume:));
        } else {
            let pause = self.add_item(&menu, tr().pause, "pause.circle", sel!(pause:));
            pause.setSubmenu(Some(&self.pause_menu()));
        }
        self.add_item(&menu, tr().clear_history, "trash", sel!(clearHistory:));
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        self.add_app_items(&menu);
        menu
    }

    /// For how long to pause. Also the menu of the button in the panel.
    pub fn pause_menu(&self) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm());
        for (i, (name, _)) in pauses(0).iter().enumerate() {
            self.add_item(&menu, name, "", sel!(pause:)).setTag(i as isize);
        }
        menu
    }

    /// The menu of the gear in the panel, where ⌘N and ⌘, work even without the menu.
    pub fn gear_menu(&self) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm());
        self.add_way_out(&menu);
        views::set_keys(&self.add_new_text(&menu), "⌘N");
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        views::set_keys(&self.add_app_items(&menu), "⌘,");
        menu
    }

    fn add_new_text(&self, menu: &NSMenu) -> Retained<NSMenuItem> {
        self.add_item(menu, tr().new_text, "doc.badge.plus", sel!(newText:))
    }

    /// While clips are pasted one by one, how to stop. In both menus: one is next to the
    /// number that says so, the other next to the words.
    fn add_way_out(&self, menu: &NSMenu) {
        if self.ivars().queue.left() > 0 {
            self.add_item(menu, tr().stop_one_by_one, "stop.circle", sel!(stopPasting:));
            menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        }
    }

    /// Adds what every Mac app has under its name. Returns the item of the settings.
    fn add_app_items(&self, menu: &NSMenu) -> Retained<NSMenuItem> {
        self.add_item(menu, tr().about_copylatch, "info.circle", sel!(openAbout:));
        self.add_item(menu, tr().look_for_updates, "arrow.triangle.2.circlepath", sel!(checkUpdates:));
        let settings = self.add_item(menu, tr().open_settings, "gear", sel!(openSettings:));
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        self.add_item(menu, tr().quit, "xmark.rectangle", sel!(quit:));
        settings
    }

    /// `action` must be one of this class. Choices of the same kind have no icon.
    fn add_item(&self, menu: &NSMenu, title: &str, icon: &str, action: Sel) -> Retained<NSMenuItem> {
        // SAFETY: the action exists on this class, and the target is never freed.
        let item = unsafe {
            let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.mtm()),
                &NSString::from_str(title),
                Some(action),
                ns_string!(""),
            );
            item.setTarget(Some(self));
            item
        };
        views::set_symbol(&item, icon);
        menu.addItem(&item);
        item
    }

    fn show_menu(&self) {
        let mtm = self.mtm();
        let menu = self.icon_menu();
        let status = self.ivars().status.borrow().clone();
        if let Some(s) = status {
            // Attached only while open, so a normal click still opens the panel.
            s.setMenu(Some(&menu));
            if let Some(b) = s.button(mtm) {
                // SAFETY: a plain click on our own button.
                unsafe { b.performClick(None) };
            }
            s.setMenu(None);
        }
    }

    pub fn live(&self) -> bool {
        self.ivars().live
    }

    pub fn main_thread(&self) -> MainThreadMarker {
        self.mtm()
    }

    // MARK: Self-test hooks

    #[cfg(feature = "self-test")]
    pub fn permission_requests(&self) -> u32 {
        self.ivars().permission_requests.get()
    }

    #[cfg(feature = "self-test")]
    pub fn shares(&self) -> &Shares {
        &self.ivars().shares
    }

    #[cfg(feature = "self-test")]
    pub fn last_sound(&self) -> Option<&'static str> {
        self.ivars().playing.borrow().as_ref().map(|(id, _)| *id)
    }

    #[cfg(feature = "self-test")]
    pub fn taps(&self) -> u32 {
        self.ivars().taps.get()
    }

    /// The clip in the notification on show, which the self-tests never make.
    #[cfg(feature = "self-test")]
    pub fn notified(&self) -> Option<i64> {
        self.ivars().notified.get()
    }

    /// Where the last sound would be heard.
    #[cfg(feature = "self-test")]
    pub fn last_device(&self) -> Option<String> {
        let playing = self.ivars().playing.borrow();
        playing.as_ref().and_then(|(_, s)| s.playbackDeviceIdentifier()).map(|d| d.to_string())
    }

    #[cfg(feature = "self-test")]
    pub fn times_pasted(&self) -> u32 {
        self.ivars().pastes.get()
    }

    #[cfg(feature = "self-test")]
    pub fn prefs(&self) -> Option<Retained<Prefs>> {
        self.ivars().prefs.borrow().clone()
    }

    /// Whether whoever asks for the pasteboard is pasting.
    #[cfg(feature = "self-test")]
    pub fn set_pressing(&self, times: u32) {
        self.ivars().pressed.set((times > 0).then(|| (times, Instant::now())));
    }

    /// As if the time to try again to erase had come.
    #[cfg(feature = "self-test")]
    pub fn set_erase_due(&self) {
        self.ivars().erase_after.set(Instant::now());
    }

    #[cfg(feature = "self-test")]
    pub fn editors(&self) -> Vec<Retained<Editor>> {
        self.ivars().editors.borrow().clone()
    }

    /// Whether ⌘V is still to be pressed. Until then the pasteboard must stay as it is.
    pub fn is_pasting(&self) -> bool {
        self.ivars().pasting.get().is_some()
    }

    #[cfg(feature = "self-test")]
    pub fn beeps(&self) -> u32 {
        self.ivars().beeps.get()
    }

    #[cfg(feature = "self-test")]
    pub fn set_may_paste(&self, may: bool) {
        self.ivars().may_paste.set(may);
        self.ivars().asked.set(false);
    }

    #[cfg(feature = "self-test")]
    pub fn set_shortcut_refused(&self, refused: bool) {
        self.ivars().shortcut_refused.set(refused);
    }

    #[cfg(feature = "self-test")]
    pub fn set_damaged(&self) {
        let what = Recovered { clips: 3, kept: None, settings: true };
        *self.ivars().damaged.borrow_mut() = Some((what, system::now()));
    }

    /// How many apps keep us waiting.
    #[cfg(feature = "self-test")]
    pub fn waiting(&self) -> usize {
        self.ivars().readings.borrow().iter().filter(|r| r.progress.waits()).count()
    }

    #[cfg(feature = "self-test")]
    pub fn pending(&self) -> usize {
        self.ivars().readings.borrow().len()
    }
}

/// After this long without the contents of a copy, it is said that it was not saved.
fn late_after() -> Duration {
    #[cfg(feature = "self-test")]
    return Duration::from_secs_f64(crate::selftest::patience());
    #[cfg(not(feature = "self-test"))]
    Duration::from_secs(3)
}

/// What is said of a pause with this end. Nothing without one.
fn pause_text(until: i64) -> Option<String> {
    Some(match until {
        0 => return None,
        Settings::UNTIL_RESUMED => tr().paused.into(),
        Settings::UNTIL_NEXT_COPY => tr().paused_for_next_copy.into(),
        // From here on the time alone cannot be of another day.
        _ if until - system::now() < 12 * HOUR_MS => (tr().paused_until)(&views::time(until)),
        _ => tr().paused_until_tomorrow.into(),
    })
}

/// "Deleted", or "Deleted, 3 clips".
pub fn several_clips(done: &str, count: usize) -> String {
    if count == 1 { done.into() } else { format!("{done}, {}", (tr().found)(count as u64)) }
}

/// Shows a window. The self-tests keep theirs out of the way, unless asked not to.
pub fn present(window: &NSWindow, take_keyboard: bool) {
    #[cfg(feature = "self-test")]
    if crate::selftest::hide(window) {
        return;
    }
    if take_keyboard {
        window.makeKeyAndOrderFront(None);
    } else {
        window.orderFrontRegardless();
    }
}

/// Puts our windows in front. The newer `activate` politely waits for the active
/// app to give way, so a window opened from the menu bar could stay hidden.
pub fn come_forward(mtm: MainThreadMarker) {
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
}

/// Brings Copylatch to the front for something that waits for an answer, then gives
/// the keyboard back to the app in use.
pub fn in_front_while<T>(mtm: MainThreadMarker, ask: impl FnOnce() -> T) -> T {
    let behind = share::in_front();
    come_forward(mtm);
    let answer = ask();
    share::give_back(mtm, behind.as_deref());
    answer
}

/// A message with a title, what to do about it and, in brackets, the technical reason. It has
/// the button of macOS, unless others are added.
pub fn alert(mtm: MainThreadMarker, title: &str, advice: &str, why: Option<&str>) -> Retained<NSAlert> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    let detail = why.map_or_else(|| advice.into(), |why| format!("{advice}\n({why})"));
    alert.setInformativeText(&NSString::from_str(&detail));
    alert
}

/// Adds the two buttons of a question. What cannot be undone never answers to Return.
/// Escape always leaves: by itself macOS gives it only to a button called Cancel, in
/// the language the app was opened in.
pub fn add_answers(alert: &NSAlert, act: &str, leave: &str, destructive: bool) {
    let act = alert.addButtonWithTitle(&NSString::from_str(act));
    if destructive {
        act.setHasDestructiveAction(true);
        act.setKeyEquivalent(ns_string!(""));
    }
    alert.addButtonWithTitle(&NSString::from_str(leave)).setKeyEquivalent(ns_string!("\u{1b}"));
}

/// The history cannot be used, not even a new one, and the app is about to quit.
pub fn cannot_open(mtm: MainThreadMarker, why: &str) -> Retained<NSAlert> {
    alert(mtm, tr().cannot_open_history, tr().cannot_open_detail, Some(why))
}

/// With nothing left aside there is only something to know.
pub fn damage_alert(mtm: MainThreadMarker, what: &Recovered, at: i64) -> Retained<NSAlert> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(tr().history_damaged));
    let clips = (tr().found)(what.clips);
    let detail = match what.kept {
        Some(_) => (tr().history_partly)(&clips, &views::date(Recovered::until(at))),
        None => (tr().history_recovered)(&clips),
    };
    let detail = if what.settings { detail } else { format!("{detail}\n\n{}", tr().settings_started_over) };
    alert.setInformativeText(&NSString::from_str(&detail));
    if what.kept.is_some() {
        alert.addButtonWithTitle(&NSString::from_str(tr().show_folder));
        let delete = alert.addButtonWithTitle(&NSString::from_str(tr().delete_now));
        delete.setHasDestructiveAction(true);
        delete.setKeyEquivalent(ns_string!(""));
    }
    alert.addButtonWithTitle(&NSString::from_str(tr().close)).setKeyEquivalent(ns_string!("\u{1b}"));
    alert
}

pub fn settings_alert(mtm: MainThreadMarker) -> Retained<NSAlert> {
    alert(mtm, tr().settings_not_saved, tr().settings_not_saved_detail, None)
}

pub fn not_cleared(mtm: MainThreadMarker, why: &str) -> Retained<NSAlert> {
    alert(mtm, tr().not_cleared, tr().not_cleared_detail, Some(why))
}

pub fn clear_question(mtm: MainThreadMarker) -> Retained<NSAlert> {
    let alert = alert(mtm, tr().clear_question, tr().clear_detail, None);
    add_answers(&alert, tr().clear, tr().cancel, true);
    alert
}

/// An item of the pasteboard with a file, as Finder makes them: apps that only take
/// text get its name.
fn file(item: u32, path: &Path) -> Vec<Representation> {
    let Some(url) = path.to_str().and_then(|p| NSURL::fileURLWithPath(&NSString::from_str(p)).absoluteString()) else {
        return Vec::new();
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    [(uti::FILE_URL, url.to_string()), (uti::TEXT, name.into_owned())]
        .map(|(uti, data)| Representation { item, uti: uti.into(), data: data.into_bytes() })
        .into()
}

/// The name is the one the file keeps where it is dropped.
fn export(dir: &Path, nth: usize, image: &Representation) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(image_name(image, nth));
    std::fs::write(&path, &image.data)?;
    Ok(path)
}

fn image_name(image: &Representation, nth: usize) -> String {
    let ext = match image.uti.as_str() {
        uti::JPEG => "jpg",
        uti::HEIC => "heic",
        uti::GIF => "gif",
        uti::TIFF => "tiff",
        _ => "png",
    };
    let several = if nth > 0 { format!(" {}", nth + 1) } else { String::new() };
    format!("{} {}{several}.{ext}", tr().image, views::file_stamp(system::now()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limits_do_not_wait_for_a_clock_moved_back() {
        assert!(!purge_due(0) && !purge_due(PURGE_EVERY_MS));
        assert!(purge_due(PURGE_EVERY_MS + 1) && purge_due(-1));
    }

    #[test]
    fn the_icon_is_in_the_menu_bar_of_one_of_the_screens() {
        let icon = |x, y| views::rect(x, y, 30.0, 24.0);
        let (main, left) = (views::rect(0.0, 0.0, 1470.0, 956.0), views::rect(-1920.0, -200.0, 1920.0, 1080.0));
        assert!(is_on_top(icon(1200.0, 932.0), main) && !is_on_top(icon(1200.0, 932.0), left));
        assert!(is_on_top(icon(-400.0, 856.0), left) && !is_on_top(icon(-400.0, 856.0), main));
        // Not there yet, or left out.
        assert!([icon(0.0, 0.0), icon(0.0, -24.0), icon(1200.0, 980.0)].iter().all(|i| !is_on_top(*i, main)));
    }
}
