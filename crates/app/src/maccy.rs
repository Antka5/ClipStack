//! Imports the history of Maccy, when the user asks for it.
//!
//! A thread reads it and draws the thumbnails, and the main one stores a step at a time: at
//! most 100 clips or 8 MB, with everything else in between. Of what was read only three
//! steps are in memory at once.

use crate::app::{App, app, leave_out_pages, secret_in};
use crate::incoming;
use crate::pasteboard::MAX_BYTES;
use crate::strings::tr;
use crate::{images, system, voice};
use copylatch_core::maccy::{Closed, Found, Left, Maccy};
use copylatch_core::{Kind, Retention, Settings, room};
use objc2::rc::{Retained, autoreleasepool};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSAlert, NSWorkspace};
use objc2_foundation::{NSFileManager, NSObjectNSDelayedPerforming, NSString, ns_string};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

const CLIPS: usize = 100;
const BYTES: usize = 8_000_000;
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

enum Step {
    Clips(Vec<Found>),
    End(End, Left),
}

struct Running {
    steps: Receiver<Step>,
    new: u64,
    over: u64,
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
        let (send, steps) = sync_channel(1);
        self.running.replace(Some(Running { steps, new: 0, over: 0 }));
        self.from_panel.set(from_panel);
        let (settings, ours) = (app().settings(), app().history_file());
        std::thread::spawn(move || {
            let (end, left) = read(&file, &ours, &settings, &send);
            system::trim_memory();
            give(&send, Step::End(end, left));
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
        let step = self.running.borrow().as_ref().and_then(|r| r.steps.try_recv().ok());
        match step {
            Some(Step::Clips(clips)) => {
                let most = Retention::from(&app().settings()).max_bytes;
                let stored = app().store_mut().import(&clips, most);
                clips.into_iter().flat_map(|f| f.capture.reps).for_each(|r| incoming::free(r.data));
                match stored {
                    Ok((new, over)) => {
                        if let Some(r) = self.running.borrow_mut().as_mut() {
                            r.new += new;
                            r.over += over;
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
        left.unwanted += r.over;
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
        app.alert(&alert(app.main_thread(), &outcome));
        if self.from_panel.get() && outcome.new > 0 {
            app.open_panel(true);
        }
    }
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
    let detail = match o.end {
        End::Closed(Closed::Refused) => vec![Some(t.maccy_refused_detail.into())],
        End::Closed(_) => vec![],
        End::NoRoom => vec![Some(t.disk_full.into()), came()],
        End::Stopped => vec![came()],
        End::Whole => {
            vec![
                count(o.left.private, t.left_private),
                count(o.left.unwanted, t.left_unwanted),
                Some(t.maccy_keeps.into()),
            ]
        }
    };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&title));
    alert.setInformativeText(&NSString::from_str(&detail.into_iter().flatten().collect::<Vec<_>>().join("\n")));
    alert
}

// MARK: Off the main thread

/// False once nobody wants it any more.
fn give(to: &SyncSender<Step>, step: Step) -> bool {
    #[cfg(feature = "self-test")]
    crate::selftest::hold_import();
    let wanted = to.send(step).is_ok();
    if wanted {
        system::on_main(step_ready);
    }
    wanted
}

fn read(file: &Path, ours: &Path, settings: &Settings, to: &SyncSender<Step>) -> (End, Left) {
    let maccy = match Maccy::open(file) {
        Ok(maccy) => maccy,
        Err(why) => return (End::Closed(why), Left::default()),
    };
    if room(ours).is_some_and(|room| room < maccy.bytes().saturating_add(SPARE)) {
        return (End::NoRoom, Left::default());
    }
    let mut names = HashMap::new();
    let (mut step, mut bytes) = (Vec::new(), 0);
    let mut keys = 0;
    let left = maccy.read(settings, system::now(), MAX_BYTES, images::is_known, |mut found| {
        if settings.hide_secrets {
            // Here an old one is of no use. But whoever pinned something wants it, whatever it is.
            if !found.pinned && autoreleasepool(|_| secret_in(&found.capture, found.kind).is_some()) {
                keys += 1;
                return true;
            }
            leave_out_pages(&mut found.capture, found.kind);
        }
        let found = autoreleasepool(|_| prepare(found, &mut names));
        let size = found.bytes();
        let full = !step.is_empty() && (step.len() == CLIPS || bytes + size > BYTES);
        if full && !give(to, Step::Clips(std::mem::take(&mut step))) {
            return false;
        }
        bytes = if full { size } else { bytes + size };
        step.push(found);
        true
    });
    if !step.is_empty() {
        give(to, Step::Clips(step));
    }
    match left {
        Ok(left) => (End::Whole, Left { private: left.private + keys, ..left }),
        Err(e) => {
            eprintln!("copylatch: cannot read the history of Maccy: {e}");
            (End::Stopped, Left::default())
        }
    }
}

/// Adds what Maccy does not know: the name of the app, and the thumbnail.
fn prepare(mut found: Found, names: &mut HashMap<String, Option<String>>) -> Found {
    if let Some(id) = found.capture.app_id.clone() {
        found.capture.app_name = names.entry(id).or_insert_with_key(|id| app_name(id)).clone();
    }
    if found.kind == Kind::Image {
        let copy = incoming::prepare(found.capture, Vec::new());
        (found.capture, found.thumb) = (copy.capture, copy.thumb);
    }
    found
}

/// As macOS shows it. Nothing for an app that is no longer there.
fn app_name(id: &str) -> Option<String> {
    let app = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?;
    let name = NSFileManager::defaultManager().displayNameAtPath(&*app.path()?).to_string();
    Some(name.strip_suffix(".app").map(String::from).unwrap_or(name))
}
