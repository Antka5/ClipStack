//! The interface speaks English and Italian, following the system language.

use objc2_foundation::NSLocale;
use std::sync::OnceLock;

pub fn italian() -> bool {
    static ITALIAN: OnceLock<bool> = OnceLock::new();
    *ITALIAN
        .get_or_init(|| NSLocale::preferredLanguages().firstObject().is_some_and(|l| l.to_string().starts_with("it")))
}

/// Picks the text for the current language.
pub fn tr(en: &'static str, it: &'static str) -> &'static str {
    if italian() { it } else { en }
}
