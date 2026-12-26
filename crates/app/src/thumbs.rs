//! The small pictures of the first rows, made by a thread while the main one builds the
//! panel. Here they are only bytes: nothing belongs to AppKit, and the history is not read.

use crate::views;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{Builder, JoinHandle};

/// More than the usual panel has room for. The rows after these make their own.
pub const MOST: usize = 24;

/// There is one thread at most, also when the panel closes before it ends and opens again.
static MAKING: AtomicBool = AtomicBool::new(false);

struct Making;

impl Making {
    fn begin() -> Option<Making> {
        // Not `then_some`: it would make one in any case, and its end would let others in.
        (!MAKING.swap(true, Ordering::AcqRel)).then(|| Making)
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        MAKING.store(false, Ordering::Release);
    }
}

/// A clip, and the pixels of its square.
type Thumb = (i64, Vec<u8>);

#[derive(Default)]
pub struct Thumbs {
    coming: Option<JoinHandle<Vec<Thumb>>>,
    ready: Vec<Thumb>,
}

impl Thumbs {
    /// From the small pictures that the history has.
    pub fn start(wanted: Vec<(i64, Vec<u8>)>, side: f64) -> Thumbs {
        let making = if wanted.is_empty() { None } else { Making::begin() };
        let Some(making) = making else { return Thumbs::default() };
        let work = move || {
            let _making = making;
            #[cfg(feature = "self-test")]
            crate::selftest::hold_thumbs(wanted.iter().map(|w| w.0).collect());
            wanted.into_iter().filter_map(|(id, png)| Some((id, views::square_pixels(&png, side)?))).collect()
        };
        #[cfg(feature = "self-test")]
        if crate::selftest::no_thumbs() {
            drop(work);
            return Thumbs::default();
        }
        // Without a thread each row makes its own.
        Thumbs { coming: Builder::new().spawn(work).ok(), ready: Vec::new() }
    }

    /// Each is taken once. The first row waits for all of them: they are few, and what they
    /// are made from is already in memory.
    pub fn take(&mut self, id: i64) -> Option<Vec<u8>> {
        if let Some(coming) = self.coming.take() {
            self.ready = coming.join().unwrap_or_default();
        }
        let at = self.ready.iter().position(|t| t.0 == id)?;
        Some(self.ready.swap_remove(at).1)
    }
}
