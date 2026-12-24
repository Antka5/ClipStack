//! Several clips pasted one by one: each ⌘V gives the next.
//!
//! macOS tells nobody that something was pasted, and watching the keyboard takes a
//! permission. So the clip whose turn it is goes on the pasteboard as a promise: the app
//! where it is pasted asks for it, and a moment later the next one takes its place.

use crate::app::app;
use crate::pasteboard;
use crate::system::Moment;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardItemDataProvider, NSPasteboardType};
use objc2_foundation::{NSActivityOptions, NSObject, NSObjectProtocol, NSProcessInfo, ns_string};
use std::cell::RefCell;
use std::collections::VecDeque;

/// Seconds between the last question of an app and the next clip. It may take the same
/// text in two forms, and nobody pastes again that soon. An app that is behind does.
const REST: f64 = 0.1;
const SHORT_REST: f64 = 0.05;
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
        fn provide(&self, _: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSPasteboardType) {
            let v = self.ivars();
            #[cfg(feature = "self-test")]
            crate::probe::asked(v.clip, kind);
            #[cfg(not(feature = "self-test"))]
            let _ = kind;
            let (clip, rest) = app().queue().asked(self).unwrap_or((v.clip, REST));
            pasteboard::fill(item, &app().contents(clip), v.plain, v.item);
            app().go_on_in(rest);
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

#[derive(Default)]
pub struct Queue {
    now: RefCell<Option<Turn>>,
    next: RefCell<VecDeque<i64>>,
    awake: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
}

impl Queue {
    /// How many clips are still to be pasted.
    pub fn left(&self) -> usize {
        let now = self.now.borrow().as_ref().is_some_and(|t| !t.last);
        self.next.borrow().len() + usize::from(now)
    }

    pub fn start(&self, clips: &[i64], plain: bool) {
        self.next.replace(clips.iter().copied().collect());
        self.stay_awake(true);
        self.turn(plain, Past::nothing());
    }

    /// The next clip. Those deleted in the meantime are skipped.
    fn turn(&self, plain: bool, past: Past) {
        loop {
            let next = self.next.borrow_mut().pop_front();
            match next {
                Some(clip) if self.promise(clip, plain, past, 0) => break,
                Some(_) => {}
                None => {
                    // The last one stays: it can be pasted again.
                    self.now.borrow_mut().iter_mut().for_each(|t| t.last = true);
                    self.stay_awake(false);
                    break;
                }
            }
        }
        app().queue_changed();
    }

    /// Puts a clip on the pasteboard. False if it is not in the history any more.
    fn promise(&self, clip: i64, plain: bool, past: Past, tries: u32) -> bool {
        let reps = app().contents(clip);
        if reps.is_empty() {
            return false;
        }
        let promise = |item| Promise::new(app().main_thread(), Source { clip, plain, item });
        let (count, promises) = pasteboard::promise(app().board(), &reps, plain, promise);
        app().wrote(count);
        #[cfg(feature = "self-test")]
        crate::probe::say(format!("   put {clip}"));
        let turn = Turn { clip, plain, past, count, promises, asked: None, tries, last: false };
        // Only now, or the pasteboard would still have the promises of the one before.
        self.now.replace(Some(turn));
        true
    }

    /// Somebody asks for what is on the pasteboard. Says which clip to give, and how long to
    /// wait for the next: an app that is not done with a paste needs more of the same one.
    fn asked(&self, promise: &Promise) -> Option<(i64, f64)> {
        let mut now = self.now.borrow_mut();
        let turn = now.as_mut().filter(|t| t.promises.iter().any(|p| std::ptr::eq(&**p, promise)))?;
        let past = turn.past;
        let paste = turn.asked.filter(|(_, pastes)| *pastes > 0);
        let (when, pastes) = paste.unwrap_or_else(|| {
            let same = past.since.ago() < BEHIND && app().same_app(past.since);
            (Moment::now(), app().pastes_due(past.since) + if same { past.behind } else { 0 })
        });
        turn.asked = Some((when, pastes));
        let last = past.clip.filter(|_| pastes == 0 && past.since.ago() < LATE);
        #[cfg(feature = "self-test")]
        crate::probe::say(format!(
            "     pastes {pastes}, behind {}, more of the last one {}",
            past.behind,
            last.is_some()
        ));
        Some((last.unwrap_or(turn.clip), if pastes > 1 { SHORT_REST } else { REST }))
    }

    /// Called a moment after the last question.
    pub fn go_on(&self) {
        self.check();
        let now = self.now.borrow().as_ref().filter(|t| !t.last).map(|t| (t.clip, t.plain, t.past, t.asked, t.tries));
        let Some((clip, plain, past, Some((since, pastes)), tries)) = now else { return };
        if pastes > 0 {
            self.turn(plain, Past { since, clip: Some(clip), behind: pastes - 1 });
            // Only now, or the next one would have to wait for the disk.
            app().pasted(clip);
            return;
        }
        // The answer stays on the pasteboard, so nobody would ask again to paste it.
        let tries = if past.since.ago() > SOON { 0 } else { tries + 1 };
        if tries <= MOST_TRIES {
            self.promise(clip, plain, Past { since, clip: None, behind: 0 }, tries);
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
            self.turn(plain, Past::nothing());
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
            self.stay_awake(false);
            app().queue_changed();
        }
    }

    /// macOS may slow down the timers of an app with no windows. The next clip would be
    /// late, and the same one would be pasted twice.
    fn stay_awake(&self, on: bool) {
        let mac = NSProcessInfo::processInfo();
        let options = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep;
        let awake = on.then(|| mac.beginActivityWithOptions_reason(options, ns_string!("Pasting one by one")));
        if let Some(before) = self.awake.replace(awake) {
            // SAFETY: it comes from the method above, and ends once.
            unsafe { mac.endActivity(&before) };
        }
    }
}
