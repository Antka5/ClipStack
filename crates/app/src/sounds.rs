//! The sounds of a new copy. Ours are made by `scripts/make-sounds.py` and live in the
//! binary, so they also work outside the bundle and cost no memory until one plays.

use crate::strings::tr;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::NSSound;
use objc2_foundation::{NSData, ns_string};

pub struct Sound {
    /// What the settings remember: never change it.
    pub id: &'static str,
    en: &'static str,
    it: &'static str,
    /// None for the one that comes with macOS.
    wav: Option<&'static [u8]>,
}

macro_rules! ours {
    ($id:literal, $en:literal, $it:literal) => {
        Sound { id: $id, en: $en, it: $it, wav: Some(include_bytes!(concat!("../resources/sounds/", $id, ".wav"))) }
    };
}

/// In the order of the menu.
pub const ALL: &[Sound] = &[
    Sound { id: "pop", en: "Pop", it: "Pop", wav: None },
    ours!("pulse", "Pulse", "Impulso"),
    ours!("dot", "Dot", "Punto"),
    ours!("prism", "Prism", "Prisma"),
    ours!("bass", "Bass", "Basso"),
    ours!("glide", "Glide", "Scia"),
    ours!("link", "Link", "Connessione"),
    ours!("shimmer", "Shimmer", "Luccichio"),
    ours!("bloom", "Bloom", "Fioritura"),
    ours!("maple", "Maple", "Acero"),
    ours!("felt", "Felt", "Feltro"),
    ours!("paper", "Paper", "Carta"),
    ours!("latch", "Latch", "Scatto"),
    ours!("drop", "Drop", "Goccia"),
    ours!("glass", "Glass", "Cristallo"),
    ours!("bubble", "Bubble", "Bolla"),
    ours!("duet", "Duet", "Duetto"),
];

/// Titles of the menu, each above the sound with that id.
const TITLES: &[(&str, &str, &str)] = &[("pulse", "Modern", "Moderni"), ("maple", "Natural", "Naturali")];

/// Positions in the list where a title goes, and the titles.
pub fn titles() -> impl DoubleEndedIterator<Item = (usize, &'static str)> {
    TITLES.iter().map(|(id, en, it)| (position(id), tr(en, it)))
}

impl Sound {
    pub fn name(&self) -> &'static str {
        tr(self.en, self.it)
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
