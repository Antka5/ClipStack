//! What did not work and is still so. The panel may stay closed for hours, so the menu
//! bar icon says it too, with its menu, its tip and the bottom of the panel.

use crate::pasteboard::MAX_BYTES;
use crate::strings::{self, tr};
use std::cell::Cell;

/// The most important one comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The last copy is not in the history, because it cannot be written.
    Copy,
    /// A deleted clip is still on the disk. Nothing ever says which one.
    Erasing,
    /// The settings are used, but the next launch will not find them.
    Settings,
    /// The last copy is over the limit. Nothing is broken.
    TooLarge,
    /// The app of the last copy has not handed it over yet. It may still come.
    Late,
}

impl Trouble {
    pub const ALL: [Trouble; 5] =
        [Trouble::Copy, Trouble::Erasing, Trouble::Settings, Trouble::TooLarge, Trouble::Late];
    /// Those about the last copy alone. The next one ends them.
    pub const PASSING: [Trouble; 2] = [Trouble::TooLarge, Trouble::Late];

    pub fn text(self) -> String {
        match self {
            Trouble::Copy | Trouble::Late => tr().copy_not_saved.into(),
            Trouble::Erasing => tr().not_erased.into(),
            Trouble::Settings => tr().settings_not_saved.into(),
            Trouble::TooLarge => (tr().copy_too_large)(&strings::bytes(MAX_BYTES as u64)),
        }
    }

    /// Something is broken, and more may be lost.
    pub fn is_fault(self) -> bool {
        !Trouble::PASSING.contains(&self)
    }
}

#[derive(Default)]
pub struct Troubles([Cell<bool>; Trouble::ALL.len()]);

impl Troubles {
    /// Returns whether this is news.
    pub fn set(&self, trouble: Trouble, on: bool) -> bool {
        self.0[trouble as usize].replace(on) != on
    }

    pub fn has(&self, trouble: Trouble) -> bool {
        self.0[trouble as usize].get()
    }

    pub fn all(&self) -> impl Iterator<Item = Trouble> {
        // Two lines about the last copy would be one too many.
        let twice = self.has(Trouble::Copy);
        Trouble::ALL.into_iter().filter(move |t| self.has(*t) && !(twice && !t.is_fault()))
    }

    pub fn fault(&self) -> Option<Trouble> {
        self.all().find(|t| t.is_fault())
    }
}
