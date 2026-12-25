//! Imports the history of Maccy, when the user asks for it.
//!
//! A thread reads it, draws the thumbnails and works out all it can, and the main one stores a
//! step at a time: at most 100 clips or 2 MB, or one larger clip, with everything else in
//! between. Only two steps are in memory at once, the one being stored and the next.

use crate::app::{self, App, app, leave_out_pages, secret_in};
use crate::incoming;
use crate::strings::tr;
use crate::{images, system, voice};
use copylatch_core::maccy::{Closed, Found, Left, Maccy, Next, Ready};
use copylatch_core::{Kind, Retention, Settings, room};
use objc2::rc::{Retained, autoreleasepool};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSAlert, NSWorkspace};
use objc2_foundation::{NSFileManager, NSObjectNSDelayedPerforming, NSString, ns_string};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

const CLIPS: usize = 100;
/// What a step writes goes to the disk before the main thread does anything else, and a busy
/// disk takes its time.
const BYTES: usize = 2_000_000;
/// A larger clip stays in Maccy. One that was just copied may be three times as large, but that
/// is one, and these may be many: two are in memory together, and SQLite makes copies of each.
/// A picture as large as a 4K screen, not compressed, takes 33 MB.
const LARGEST: usize = 34_000_000;
/// Left to the user, besides the room for a second copy of that history.
const SPARE: u64 = 100_000_000;

/// How it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Whole,
    Closed(Closed),
    NoRoom,
    /// Something could not be read or written. What came in before stays.
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub new: u64,
    pub left: Left,
    pub end: End,
}

struct Item {
    clip: Ready,
    /// It has a key or a card number in it.
    secret: bool,
}

enum Step {
    Clips(Vec<Item>),
    End(End, Left),
}

struct Running {
    steps: Receiver<Step>,
    /// Each step, as soon as it is taken: only then the next one is prepared.
    taken: Sender<()>,
    new: u64,
    left: Left,
}

/// The other end, for the thread that reads.
struct Line {
    steps: Sender<Step>,
    taken: Receiver<()>,
}

#[derive(Default)]
pub struct Import {
    running: RefCell<Option<Running>>,
    /// Still to be told.
    outcome: Cell<Option<Outcome>>,
    /// Whoever began in the panel finds the clips there.
    from_panel: Cell<bool>,
}

extern "C" fn step_ready(_: *mut c_void) {
    app().imports().take_step();
}

/// Where Maccy keeps its history, if macOS knows the app. Nobody looks in that folder.
fn history() -> Option<PathBuf> {
    #[cfg(feature = "self-test")]
    if !app().live() {
        return crate::selftest::maccy_history();
    }
    NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(ns_string!("org.p0deje.Maccy"))?;
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(home.join("Library/Containers/org.p0deje.Maccy/Data/Library/Application Support/Maccy/Storage.sqlite"))
}

pub fn is_there() -> bool {
    history().is_some()
}

impl Import {
    pub fn is_running(&self) -> bool {
        self.running.borrow().is_some()
    }

    /// Only after a click: here macOS may ask the user about the data of another app.
    pub fn start(&self, from_panel: bool) {
        let Some(file) = history().filter(|_| !self.is_running()) else { return };
        let ((send, steps), (taken, was_taken)) = (channel(), channel());
        self.running.replace(Some(Running { steps, taken, new: 0, left: Left::default() }));
        self.from_panel.set(from_panel);
        let (settings, ours) = (app().settings(), app().history_file());
        std::thread::spawn(move || {
            let line = Line { steps: send, taken: was_taken };
            let (end, left) = read(&file, &ours, &settings, &line);
            system::trim_memory();
            line.give(Step::End(end, left));
        });
        app().import_changed(false);
        voice::say(|| tr().importing.into());
    }

    /// The history is being cleared, or taken away. The thread ends by itself.
    pub fn stop(&self) {
        if self.running.take().is_some() {
            app().import_changed(false);
        }
    }

    fn take_step(&self) {
        // It may be of one that was stopped.
        let step = self.running.borrow().as_ref().and_then(|r| {
            let step = r.steps.try_recv().ok()?;
            let _ = r.taken.send(());
            Some(step)
        });
        match step {
            Some(Step::Clips(items)) => {
                let settings = app().settings();
                let (clips, left) = wanted(items, &settings);
                let stored = app().store_mut().import(&clips, Retention::from(&settings).max_bytes);
                clips.into_iter().for_each(free);
                match stored {
                    Ok((new, over)) => {
                        if let Some(r) = self.running.borrow_mut().as_mut() {
                            r.new += new;
                            r.left.private += left.private;
                            r.left.unwanted += left.unwanted + over;
                        }
                        app().import_changed(false);
                    }
                    Err(e) => {
                        eprintln!("copylatch: cannot import a clip: {e}");
                        let full = e.sqlite_error_code() == Some(copylatch_core::store::FULL);
                        self.finish(if full { End::NoRoom } else { End::Stopped }, Left::default());
                    }
                }
            }
            Some(Step::End(end, left)) => self.finish(end, left),
            None => {}
        }
    }

    fn finish(&self, end: End, mut left: Left) {
        let Some(r) = self.running.take() else { return };
        left.private += r.left.private;
        left.unwanted += r.left.unwanted;
        self.outcome.set(Some(Outcome { new: r.new, left, end }));
        app().store().release_memory();
        system::trim_memory();
        app().import_changed(true);
        // Not from here: what comes to the main thread in this way waits for the alert.
        // SAFETY: the selector exists and takes one object argument.
        unsafe { app().performSelector_withObject_afterDelay(sel!(sayImport:), None, 0.0) };
    }

    /// Tells how it went, in a window: when macOS asks its question the panel closes.
    pub fn say(&self, app: &App) {
        let Some(outcome) = self.outcome.take() else { return };
        #[cfg(feature = "self-test")]
        crate::selftest::imported(outcome);
        app.alert(&alert(app.main_thread(), &outcome));
        if self.from_panel.get() && outcome.new > 0 {
            app.open_panel(true);
        }
    }
}

/// What the settings of now let in, and how many stay out. The user may have changed them
/// since the thread began: an app never to save from, or keys to be hidden.
fn wanted(items: Vec<Item>, s: &Settings) -> (Vec<Ready>, Left) {
    let (mut clips, mut left) = (Vec::with_capacity(items.len()), Left::default());
    for Item { mut clip, secret } in items {
        let found = clip.found();
        let out = if found.capture.app_id.as_ref().is_some_and(|id| s.ignored_apps.contains(id)) {
            &mut left.unwanted
        } else if s.hide_secrets && secret && !found.pinned {
            // Here an old one is of no use. But whoever pinned something wants it, whatever it is.
            &mut left.private
        } else {
            if s.hide_secrets {
                clip.leave_out(leave_out_pages);
            }
            clips.push(clip);
            continue;
        };
        *out += 1;
        free(clip);
    }
    (clips, left)
}

fn free(clip: Ready) {
    clip.into_found().capture.reps.into_iter().for_each(|r| incoming::free(r.data));
}

pub fn alert(mtm: MainThreadMarker, o: &Outcome) -> Retained<NSAlert> {
    let t = tr();
    let count = |n: u64, text: fn(u64) -> String| (n > 0).then(|| text(n));
    let came = || (o.new > 0).then(|| (t.imported)(o.new));
    let title = match o.end {
        End::Closed(Closed::Missing) => t.maccy_empty.into(),
        End::Closed(Closed::Refused) => t.maccy_refused.into(),
        End::Closed(Closed::Unknown) => t.maccy_unknown.into(),
        End::NoRoom | End::Stopped => t.import_stopped.into(),
        End::Whole => came().unwrap_or_else(|| t.nothing_new.into()),
    };
    let (private, unwanted) = (count(o.left.private, t.left_private), count(o.left.unwanted, t.left_unwanted));
    let detail = match o.end {
        End::Closed(Closed::Refused) => vec![Some(t.maccy_refused_detail.into())],
        End::Closed(Closed::Unknown) => vec![Some(t.maccy_unknown_detail.into())],
        End::Closed(Closed::Missing) => vec![],
        End::NoRoom => vec![Some(t.disk_full.into()), came(), private, unwanted, Some(t.import_again.into())],
        End::Stopped => vec![came(), private, unwanted, Some(t.import_again.into())],
        End::Whole => vec![private, unwanted, Some(t.maccy_keeps.into())],
    };
    app::alert(mtm, &title, &detail.into_iter().flatten().collect::<Vec<_>>().join("\n"), None)
}

// MARK: Off the main thread

impl Line {
    /// Waits until it is taken. False once nobody wants it any more.
    fn give(&self, step: Step) -> bool {
        #[cfg(feature = "self-test")]
        crate::selftest::hold_import();
        if self.steps.send(step).is_err() {
            return false;
        }
        system::on_main(step_ready);
        self.taken.recv().is_ok()
    }
}

fn read(file: &Path, ours: &Path, settings: &Settings, to: &Line) -> (End, Left) {
    let maccy = match Maccy::open(file) {
        Ok(maccy) => maccy,
        Err(why) => return (End::Closed(why), Left::default()),
    };
    if room(ours).is_some_and(|room| room < maccy.bytes().saturating_add(SPARE)) {
        return (End::NoRoom, Left::default());
    }
    let mut names = HashMap::new();
    let (mut step, mut bytes) = (Vec::new(), 0);
    let left = maccy.read(settings, system::now(), LARGEST, images::is_known, |next| match next {
        // Before reading it, or a large one would be in memory besides two steps.
        Next::Soon(size) => {
            let full = !step.is_empty() && (step.len() == CLIPS || bytes + size > BYTES);
            if full {
                bytes = 0;
            }
            !full || to.give(Step::Clips(std::mem::take(&mut step)))
        }
        Next::Clip(found) => {
            let item = autoreleasepool(|_| prepare(*found, &mut names));
            bytes += item.clip.found().bytes();
            step.push(item);
            true
        }
    });
    if !step.is_empty() {
        to.give(Step::Clips(step));
    }
    match left {
        Ok(left) => (End::Whole, left),
        Err(e) => {
            eprintln!("copylatch: cannot read the history of Maccy: {e}");
            (End::Stopped, Left::default())
        }
    }
}

/// Adds what Maccy does not know: the name of the app, and the thumbnail. And does here what
/// would keep the main thread busy.
fn prepare(mut found: Found, names: &mut HashMap<String, Option<String>>) -> Item {
    if let Some(id) = found.capture.app_id.clone() {
        found.capture.app_name = names.entry(id).or_insert_with_key(|id| app_name(id)).clone();
    }
    if found.kind == Kind::Image {
        let copy = incoming::prepare(found.capture, Vec::new());
        (found.capture, found.thumb) = (copy.capture, copy.thumb);
    }
    Item { secret: secret_in(&found.capture, found.kind).is_some(), clip: found.into() }
}

/// As macOS shows it. Nothing for an app that is no longer there.
fn app_name(id: &str) -> Option<String> {
    let app = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?;
    let name = NSFileManager::defaultManager().displayNameAtPath(&*app.path()?).to_string();
    Some(name.strip_suffix(".app").map(String::from).unwrap_or(name))
}
