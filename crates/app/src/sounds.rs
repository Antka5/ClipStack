//! The sounds of a copy. Ours are made by `scripts/make-sounds.py` and live in the
//! binary, so they also work outside the bundle and cost no memory until one plays.

use crate::strings::{SoundNames, tr};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::NSSound;
use objc2_foundation::{NSData, NSString, ns_string};
use std::ffi::c_void;
use std::ptr::null;

pub struct Sound {
    /// What the settings remember: never change it.
    pub id: &'static str,
    name: fn(&SoundNames) -> &'static str,
    /// None for the one that comes with macOS.
    wav: Option<&'static [u8]>,
}

macro_rules! wav {
    ($id:ident) => {
        Some(include_bytes!(concat!("../resources/sounds/", stringify!($id), ".wav")))
    };
}

/// The name in the settings, in `SoundNames` and of the file are the same.
macro_rules! ours {
    ($id:ident) => {
        Sound { id: stringify!($id), name: |n| n.$id, wav: wav!($id) }
    };
}

/// In the order of the menu: short and dry first, long and ringing last.
pub const ALL: &[Sound] = &[
    Sound { id: "pop", name: |_| "Pop", wav: None },
    ours!(pulse),
    ours!(latch),
    ours!(dot),
    ours!(bubble),
    ours!(prism),
    ours!(shimmer),
    ours!(glass),
    ours!(duet),
];

/// The last clip of "one by one" was pasted. The same whatever the copies sound like, and
/// not in the menu.
pub const DONE: &Sound = &Sound { id: "done", name: |_| "", wav: wav!(done) };

/// Up to 0.5.2 there were more. Whoever had chosen one that is gone hears the nearest, and
/// so does a file of settings from then. Two of them were nearest to Pop, the first.
const GONE: &[(&str, &str)] = &[
    ("maple", "bubble"),
    ("drop", "dot"),
    ("paper", "latch"),
    ("glide", "latch"),
    ("bass", "pulse"),
    ("felt", "pulse"),
    ("bloom", "pop"),
    ("link", "pop"),
];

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
    let id = GONE.iter().find(|(gone, _)| *gone == id).map_or(id, |(_, nearest)| nearest);
    ALL.iter().position(|s| s.id == id).unwrap_or(0)
}

// MARK: Where they are heard

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

/// One property of an audio object, if it has it.
///
/// # Safety
/// `T` must be the type that the headers of CoreAudio give for the property.
unsafe fn property<T>(object: u32, selector: &[u8; 4], mut value: T) -> Option<T> {
    let address = Address { selector: u32::from_be_bytes(*selector), scope: u32::from_be_bytes(*b"glob"), element: 0 };
    let mut size = size_of::<T>() as u32;
    // SAFETY: the caller promises the type, and there is room for exactly one.
    let error = unsafe { AudioObjectGetPropertyData(object, &address, 0, null(), &mut size, (&raw mut value).cast()) };
    (error == 0 && size as usize == size_of::<T>()).then_some(value)
}

/// The device that System Settings plays sound effects through. It may not be the one of
/// the music, and it may change at any time.
pub fn effects_device() -> Option<Retained<NSString>> {
    const SYSTEM: u32 = 1;
    // SAFETY: the default system output device is an object, and its UID a CFString, which
    // is an NSString, to be released by whoever asks.
    unsafe {
        let device = property(SYSTEM, b"sOut", 0u32).filter(|d| *d != 0)?;
        Retained::from_raw(property(device, b"uid ", std::ptr::null_mut::<NSString>())?)
    }
}
