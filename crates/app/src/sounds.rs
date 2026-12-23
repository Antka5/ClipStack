//! The sounds of a new copy. Ours are made by `scripts/make-sounds.py` and live in the
//! binary, so they also work outside the bundle and cost no memory until one plays.

use crate::strings::{SoundNames, tr};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::NSSound;
use objc2_foundation::{NSData, ns_string};

pub struct Sound {
    /// What the settings remember: never change it.
    pub id: &'static str,
    name: fn(&SoundNames) -> &'static str,
    /// None for the one that comes with macOS.
    wav: Option<&'static [u8]>,
}

/// The name in the settings, in `SoundNames` and of the file are the same.
macro_rules! ours {
    ($id:ident) => {
        Sound {
            id: stringify!($id),
            name: |n| n.$id,
            wav: Some(include_bytes!(concat!("../resources/sounds/", stringify!($id), ".wav"))),
        }
    };
}

/// In the order of the menu.
pub const ALL: &[Sound] = &[
    Sound { id: "pop", name: |_| "Pop", wav: None },
    ours!(pulse),
    ours!(dot),
    ours!(prism),
    ours!(bass),
    ours!(glide),
    ours!(link),
    ours!(shimmer),
    ours!(bloom),
    ours!(maple),
    ours!(felt),
    ours!(paper),
    ours!(latch),
    ours!(drop),
    ours!(glass),
    ours!(bubble),
    ours!(duet),
];

type Title = (&'static str, fn(&SoundNames) -> &'static str);
/// Titles of the menu, each above the sound with that id.
const TITLES: &[Title] = &[("pulse", |n| n.modern), ("maple", |n| n.natural)];

/// Positions in the list where a title goes, and the titles.
pub fn titles() -> impl DoubleEndedIterator<Item = (usize, &'static str)> {
    TITLES.iter().map(|(id, title)| (position(id), title(&tr().sounds)))
}

impl Sound {
    pub fn name(&self) -> &'static str {
        (self.name)(&tr().sounds)
    }

    pub fn load(&self) -> Option<Retained<NSSound>> {
        match self.wav {
            Some(wav) => NSSound::initWithData(NSSound::alloc(), &NSData::with_bytes(wav)),
            None => NSSound::soundNamed(ns_string!("Pop")),
        }
    }
}

/// Position in the menu. A name from another version falls back to the first.
pub fn position(id: &str) -> usize {
    ALL.iter().position(|s| s.id == id).unwrap_or(0)
}
