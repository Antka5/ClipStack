//! Several clips pasted one by one: each ⌘V gives the next.
//!
//! macOS tells nobody that something was pasted, and watching the keyboard takes a
//! permission. So the clip whose turn it is goes on the pasteboard as a promise: the app
//! where it is pasted asks for it, and a moment later the next one takes its place.

use crate::app::app;
use crate::pasteboard;
use crate::system::{Alarm, Moment};
use objc2::rc::{Retained, autoreleasepool};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardItemDataProvider, NSPasteboardType};
use objc2_foundation::{NSObject, NSObjectProtocol};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;

/// Seconds between the last question of an app and the next clip. It may take the same
/// text in two forms, and nobody pastes again that soon.
const REST: f64 = 0.1;
/// The most for an app that is behind, which is slow to take it too.
const LONG_REST: f64 = 0.25;
/// Seconds after a paste. Who asks sooner than this, with nothing pressed, is not done with
/// it, and an app that is behind does what was pressed before within the other.
const LATE: f64 = 1.0;
const BEHIND: f64 = 5.0;
/// Seconds. Who asks sooner than this, time after time, is reading all that is copied.
const SOON: f64 = 2.0;
const MOST_TRIES: u32 = 3;

pub struct Source {
    clip: i64,
    plain: bool,
    item: u32,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Promise has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchPromise"]
    #[ivars = Source]
    pub struct Promise;

    unsafe impl NSObjectProtocol for Promise {}

    unsafe impl NSPasteboardItemDataProvider for Promise {
        /// Gives everything at once, and not only what was asked: one question for each
        /// paste is enough to follow.
        #[unsafe(method(pasteboard:item:provideDataForType:))]
        fn provide(&self, _: Option<&NSPasteboard>, item: &NSPasteboardItem, _: &NSPasteboardType) {
            let (v, queue) = (self.ivars(), app().queue());
            let (clip, rest) = queue.asked(self).unwrap_or((v.clip, REST));
            match app().contents(clip) {
                Some(reps) => pasteboard::fill(item, &reps, v.plain, v.item),
                // An empty answer. Moving on would leave this one out without a word.
                None => queue.unread.set(true),
            }
            queue.go_on_in(rest);
        }
    }
);

impl Promise {
    fn new(mtm: MainThreadMarker, source: Source) -> Retained<Promise> {
        let this = Self::alloc(mtm).set_ivars(source);
        // SAFETY: NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// The last time somebody asked for a clip.
#[derive(Clone, Copy)]
struct Past {
    /// What is pressed from then on is for the next one, even if it is not there yet.
    since: Moment,
    /// What was pasted, if it was.
    clip: Option<i64>,
    /// How many pastes were pressed before that, and are still to be done.
    behind: u32,
}

impl Past {
    fn nothing() -> Past {
        Past { since: Moment::now(), clip: None, behind: 0 }
    }
}

/// The clip on the pasteboard.
struct Turn {
    clip: i64,
    plain: bool,
    past: Past,
    /// The change count of the pasteboard when it got there.
    count: isize,
    /// One for each item of the clip. The pasteboard does not say that it keeps them.
    promises: Vec<Retained<Promise>>,
    /// When somebody asked for it, and for how many pastes. None if it was only a look.
    asked: Option<(Moment, u32)>,
    /// How many times in a row somebody only had a look.
    tries: u32,
    /// Pasted, with nothing after it.
    last: bool,
}

/// What came of a clip that was to go on the pasteboard.
#[derive(PartialEq, Eq)]
enum Put {
    Done,
    /// It is not in the history any more.
    Gone,
    /// macOS did not take it, or it cannot be read. There is nothing on the pasteboard.
    Refused,
}

#[derive(Default)]
pub struct Queue {
    now: RefCell<Option<Turn>>,
    next: RefCell<VecDeque<i64>>,
    /// How many there were at the beginning.
    begun: Cell<usize>,
    /// Somebody asked for a clip, and it could not be read.
    unread: Cell<bool>,
    /// Rings when it is time for the next one.
    alarm: OnceCell<Alarm>,
}

impl Queue {
    /// How many clips are still to be pasted.
    pub fn left(&self) -> usize {
        let now = self.now.borrow().as_ref().is_some_and(|t| !t.last);
        self.next.borrow().len() + usize::from(now)
    }

    /// Those clips.
    pub fn waiting(&self) -> Vec<i64> {
        let now = self.now.borrow().as_ref().filter(|t| !t.last).map(|t| t.clip);
        now.into_iter().chain(self.next.borrow().iter().copied()).collect()
    }

    pub fn begun(&self) -> usize {
        self.begun.get()
    }

    /// False if the first one could not go on the pasteboard: then nothing has begun.
    pub fn start(&self, clips: &[i64], plain: bool) -> bool {
        self.begun.set(clips.len());
        self.unread.set(false);
        self.next.replace(clips.iter().copied().collect());
        self.turn(plain, Past::nothing())
    }

    /// The next clip. Those deleted in the meantime are skipped. One that cannot be read, or
    /// that macOS does not take, ends everything, and gives false: with the one after it in its place, somebody
    /// would paste the wrong thing.
    fn turn(&self, plain: bool, past: Past) -> bool {
        loop {
            let next = self.next.borrow_mut().pop_front();
            let Some(clip) = next else {
                // The last one stays: it can be pasted again.
                self.now.borrow_mut().iter_mut().for_each(|t| t.last = true);
                // Not if the others were only deleted.
                if past.clip.is_some() {
                    app().all_pasted();
                }
                break;
            };
            match self.promise(clip, plain, past, 0) {
                Put::Done => break,
                Put::Gone => {}
                Put::Refused => {
                    self.end();
                    return false;
                }
            }
        }
        app().queue_changed();
        true
    }

    /// The same, when nobody is looking at the panel.
    fn turn_or_say(&self, plain: bool, past: Past) {
        if !self.turn(plain, past) {
            app().turn_refused();
        }
    }

    /// Ends here, with nothing on the pasteboard.
    fn refused(&self) {
        self.end();
        app().turn_refused();
    }

    /// Puts a clip on the pasteboard.
    fn promise(&self, clip: i64, plain: bool, past: Past, tries: u32) -> Put {
        let Some(reps) = app().contents(clip) else {
            // The one before is still there, and would be pasted again. Unless somebody has
            // copied something else.
            self.check();
            if self.now.borrow().is_some() {
                app().board().clearContents();
            }
            return Put::Refused;
        };
        if reps.is_empty() {
            return Put::Gone;
        }
        let promise = |item| Promise::new(app().main_thread(), Source { clip, plain, item });
        let Some((count, promises)) = pasteboard::promise(app().board(), &reps, plain, promise) else {
            return Put::Refused;
        };
        app().wrote(count);
        let turn = Turn { clip, plain, past, count, promises, asked: None, tries, last: false };
        // Only now, or the pasteboard would still have the promises of the one before.
        self.now.replace(Some(turn));
        Put::Done
    }

    /// Somebody asks for what is on the pasteboard. Says which clip to give, and how long to
    /// wait for the next: an app that is not done with a paste needs more of the same one.
    fn asked(&self, promise: &Promise) -> Option<(i64, f64)> {
        let mut now = self.now.borrow_mut();
        let turn = now.as_mut().filter(|t| t.promises.iter().any(|p| std::ptr::eq(&**p, promise)))?;
        let past = turn.past;
        let paste = turn.asked.filter(|(_, pastes)| *pastes > 0);
        let (when, pastes) = paste.unwrap_or_else(|| {
            let behind = past.since.ago() < BEHIND && app().still_behind(past.since);
            (Moment::now(), app().pastes_due(past.since) + if behind { past.behind } else { 0 })
        });
        turn.asked = Some((when, pastes));
        let last = past.clip.filter(|_| pastes == 0 && past.since.ago() < LATE);
        // Half of what the one before took: still in time for the one after.
        let took = past.clip.filter(|_| pastes > 1).map_or(0.0, |_| past.since.ago());
        Some((last.unwrap_or(turn.clip), (took / 2.0).clamp(REST, LONG_REST)))
    }

    /// Moves on in some seconds, counting from the last question.
    fn go_on_in(&self, seconds: f64) {
        extern "C" fn ring(_: *mut c_void) {
            autoreleasepool(|_| app().queue().go_on());
        }
        self.alarm.get_or_init(|| Alarm::new(ring)).set(seconds);
    }

    fn go_on(&self) {
        self.check();
        if self.unread.take() && self.now.borrow().is_some() {
            app().board().clearContents();
            return self.refused();
        }
        let now = self.now.borrow().as_ref().filter(|t| !t.last).map(|t| (t.clip, t.plain, t.past, t.asked, t.tries));
        let Some((clip, plain, past, Some((since, pastes)), tries)) = now else { return };
        if pastes > 0 {
            self.turn_or_say(plain, Past { since, clip: Some(clip), behind: pastes - 1 });
            // Only now, or the next one would have to wait for the disk.
            app().pasted(clip);
            return;
        }
        // The answer stays on the pasteboard, so nobody would ask again to paste it.
        let tries = if past.since.ago() > SOON { 0 } else { tries + 1 };
        if tries > MOST_TRIES {
            return;
        }
        let past = Past { since, clip: None, behind: 0 };
        match self.promise(clip, plain, past, tries) {
            Put::Done => {}
            Put::Gone => self.turn_or_say(plain, past),
            Put::Refused => self.refused(),
        }
    }

    /// Whatever is copied in the meantime ends it.
    pub fn check(&self) {
        let count = self.now.borrow().as_ref().map(|t| t.count);
        if count.is_some_and(|c| c != app().board().changeCount()) {
            self.end();
        }
    }

    /// These clips are about to be deleted.
    pub fn forget(&self, clips: &[i64]) {
        self.check();
        let Some((clip, plain)) = self.now.borrow().as_ref().map(|t| (t.clip, t.plain)) else { return };
        let left = {
            let mut next = self.next.borrow_mut();
            next.retain(|c| !clips.contains(c));
            next.len()
        };
        if !clips.contains(&clip) {
            app().queue_changed();
        } else if left > 0 {
            self.turn_or_say(plain, Past::nothing());
        } else {
            // As any other clip that was used and then deleted.
            self.stop();
        }
    }

    /// Ends here. The clip whose turn it is stays on the pasteboard, without us.
    pub fn stop(&self) {
        self.check();
        let now = self.now.borrow().as_ref().map(|t| (t.clip, t.plain));
        if let Some((clip, plain)) = now {
            app().put_for_good(clip, plain);
        }
    }

    /// The pasteboard has something else.
    pub fn end(&self) {
        self.next.borrow_mut().clear();
        if self.now.take().is_some() {
            app().queue_changed();
        }
    }
}
