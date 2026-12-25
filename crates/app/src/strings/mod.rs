//! The words of the interface, one file per language.
//!
//! A text missing from a language does not compile, and neither does one that
//! nobody uses. macOS keeps the choice, where System Settings also puts the
//! language of a single app, so the two always agree.

use copylatch_core::{Version, text};
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSBundle, NSLocale, NSProcessInfo, NSString, NSUserDefaults, ns_string};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

mod de;
mod en;
mod es;
mod fr;
mod it;
mod ja;
mod nl;
mod pl;
mod pt_br;
mod zh_hans;

/// `en.rs` says where each text appears and which ones have little room.
pub struct Strings {
    pub decimal_comma: bool,
    pub byte: char,
    pub colon: &'static str,

    pub search: &'static str,
    pub search_by_day: &'static str,
    pub dates: [&'static str; 4],
    pub all: &'static str,
    pub text: &'static str,
    pub images: &'static str,
    pub links: &'static str,
    pub files: &'static str,
    pub pinned: &'static str,
    pub today: &'static str,
    pub yesterday: &'static str,
    pub last_week: &'static str,
    pub last_month: &'static str,
    pub another_day: &'static str,
    pub older: &'static str,
    pub show_clips: &'static str,
    pub hide_clips: &'static str,
    pub no_results: &'static str,
    pub nothing_yet: &'static str,
    pub then_press: fn(&str) -> String,
    pub key_copy: &'static str,
    pub key_paste: &'static str,
    pub key_plain: &'static str,
    pub key_pin: &'static str,
    pub key_unpin: &'static str,
    pub key_choose: &'static str,
    pub key_open: &'static str,
    pub key_one_by_one: &'static str,
    pub key_delete: &'static str,
    pub key_save: &'static str,
    pub key_cancel: &'static str,
    pub key_import: &'static str,
    pub undo: &'static str,
    pub paused: &'static str,
    pub still_to_paste: fn(u64) -> String,
    pub pause: &'static str,
    pub resume: &'static str,
    pub for_next_copy: &'static str,
    pub for_15_minutes: &'static str,
    pub for_1_hour: &'static str,
    pub until_tomorrow: &'static str,
    pub until_resumed: &'static str,
    pub paused_until: fn(&str) -> String,
    pub paused_until_tomorrow: &'static str,
    pub paused_for_next_copy: &'static str,
    pub settings_and_more: &'static str,

    pub now: &'static str,
    pub minutes_ago: fn(i64) -> String,
    pub minutes_left: fn(i64) -> String,
    pub copied_times: fn(u32) -> String,
    pub image: &'static str,
    pub formatted_text: &'static str,
    pub another_device: &'static str,

    pub app: &'static str,
    pub from: &'static str,
    pub copied: &'static str,
    pub first_time: &'static str,
    pub copies: &'static str,
    pub dimensions: &'static str,
    pub size: &'static str,
    pub pin: &'static str,
    pub unpin: &'static str,
    pub save: &'static str,
    pub open_page: &'static str,
    pub text_with_key: fn(u32) -> String,
    pub time_left: &'static str,
    pub minutes: fn(i64) -> String,
    pub show: &'static str,
    pub hide: &'static str,
    pub keep: &'static str,

    pub selected: fn(u64) -> String,
    pub and_more: fn(u64) -> String,
    pub not_together: &'static str,
    pub too_large: fn(&str) -> String,
    pub delete_clips: fn(u64) -> String,
    pub one_by_one: &'static str,

    pub paste: &'static str,
    pub paste_plain: &'static str,
    pub copy: &'static str,
    pub copy_plain: &'static str,
    pub rename: &'static str,
    pub copy_text: &'static str,
    pub save_image: &'static str,
    pub share: &'static str,
    pub never_save_from: fn(&str) -> String,
    pub delete: &'static str,

    pub edit: &'static str,
    pub edit_text: &'static str,
    pub edit_note: &'static str,
    pub save_text: &'static str,
    pub discard_question: &'static str,
    pub discard: &'static str,
    pub keep_editing: &'static str,

    pub new_text: &'static str,
    pub new_text_title: &'static str,
    pub name: &'static str,
    pub optional: &'static str,
    pub save_and_pin: &'static str,

    pub stop_one_by_one: &'static str,
    pub open_history: &'static str,
    pub clear_history: &'static str,
    pub about_copylatch: &'static str,
    pub open_settings: &'static str,
    pub look_for_updates: &'static str,
    pub quit: &'static str,

    pub clear_question: &'static str,
    pub clear_detail: &'static str,
    pub clear: &'static str,
    pub cancel: &'static str,

    pub preview: &'static str,
    pub filter: &'static str,
    pub found: fn(u64) -> String,
    pub link: &'static str,
    pub file: &'static str,
    pub is_pinned: &'static str,
    pub is_folded: &'static str,
    pub is_open: &'static str,
    pub did_open: &'static str,
    pub did_copy: &'static str,
    pub did_paste: &'static str,
    pub did_pin: &'static str,
    pub did_unpin: &'static str,
    pub did_save_and_pin: &'static str,
    pub did_delete: &'static str,
    pub did_ignore: fn(&str) -> String,
    pub did_restore: &'static str,
    pub did_resume: &'static str,
    pub undo_hint: &'static str,
    pub hidden_key: &'static str,
    pub hidden_card: &'static str,
    pub ends_with: fn(&str) -> String,
    pub did_show: &'static str,
    pub did_hide: &'static str,
    pub did_keep: &'static str,

    pub general: &'static str,
    pub appearance: &'static str,
    pub history: &'static str,
    pub privacy: &'static str,
    pub about: &'static str,

    pub language: &'static str,
    pub automatic: &'static str,
    pub shortcut: &'static str,
    pub shortcut_tip: &'static str,
    pub press_keys: &'static str,
    pub needs_modifier: &'static str,
    pub shortcut_taken: &'static str,
    pub open: &'static str,
    pub at_pointer: &'static str,
    pub under_icon: &'static str,
    pub in_the_middle: &'static str,
    pub where_left: &'static str,
    pub move_note: &'static str,
    pub reset_panel: &'static str,
    pub on_selection: &'static str,
    pub paste_directly: &'static str,
    pub may_paste: &'static str,
    pub may_not_paste: &'static str,
    pub allow: &'static str,
    pub allow_note: &'static str,
    pub on_copy: &'static str,
    pub blink: &'static str,
    pub play_sound: &'static str,
    pub notify: &'static str,
    pub may_not_notify: &'static str,
    pub startup: &'static str,
    pub open_at_login: &'static str,
    pub change_refused: &'static str,
    pub settings_file: &'static str,
    pub settings: &'static str,
    pub export: &'static str,
    pub import: &'static str,
    pub import_note: &'static str,
    pub import_question: &'static str,
    pub turns_off: fn(&str) -> String,
    pub turns_on: fn(&str) -> String,
    pub import_rest: &'static str,
    pub import_all: &'static str,
    pub not_settings: &'static str,
    pub settings_not_exported: &'static str,
    pub sounds: SoundNames,

    pub theme: &'static str,
    pub as_mac: &'static str,
    pub light: &'static str,
    pub dark: &'static str,
    pub color: &'static str,
    pub lines: &'static str,
    pub text_size: &'static str,
    pub tints: TintNames,

    pub also_save: &'static str,
    pub text_in_images: &'static str,
    pub read_images: &'static str,
    pub read_images_note: &'static str,
    pub keep_text: &'static str,
    pub keep_images: &'static str,
    pub keep_files: &'static str,
    pub use_at_most: &'static str,
    pub limits_note: &'static str,
    pub in_use: &'static str,
    pub clips: fn(u64, &str) -> String,
    pub one_day: &'static str,
    pub one_week: &'static str,
    pub one_month: &'static str,
    pub three_months: &'static str,
    pub six_months: &'static str,
    pub one_year: &'static str,
    pub forever: &'static str,
    pub no_limit: &'static str,

    pub import_from_maccy: &'static str,
    pub importing: &'static str,
    pub imported: fn(u64) -> String,
    pub nothing_new: &'static str,
    pub left_private: fn(u64) -> String,
    pub left_unwanted: fn(u64) -> String,
    pub maccy_keeps: &'static str,
    pub maccy_empty: &'static str,
    pub maccy_refused: &'static str,
    pub maccy_refused_detail: &'static str,
    pub maccy_unknown: &'static str,
    pub maccy_unknown_detail: &'static str,
    pub import_stopped: &'static str,
    pub import_again: &'static str,
    pub disk_full: &'static str,

    pub ignored_apps: &'static str,
    pub add: &'static str,
    pub remove: &'static str,
    pub confidential_note: &'static str,
    pub hide_secrets: &'static str,
    pub hide_secrets_note: &'static str,

    pub version: &'static str,
    pub code: &'static str,
    pub daily_check: &'static str,
    pub uninstall: &'static str,

    pub uninstall_question: &'static str,
    pub uninstall_detail: &'static str,
    pub delete_history: &'static str,
    pub delete_settings: &'static str,
    pub uninstall_now: &'static str,
    pub uninstall_by_hand: &'static str,
    pub by_hand_detail: &'static str,
    pub show_folder: &'static str,
    pub not_all_deleted: &'static str,
    pub left_detail: &'static str,

    pub software_update: &'static str,
    pub new_version: &'static str,
    pub version_ready: fn(Version, Version) -> String,
    pub install: &'static str,
    pub later: &'static str,
    pub skip: &'static str,
    pub download_page: &'static str,
    pub installing: &'static str,
    pub restart_waits: &'static str,
    pub up_to_date: &'static str,
    pub latest_version: fn(Version) -> String,
    pub close: &'static str,

    pub cannot_open_history: &'static str,
    pub image_not_saved: &'static str,
    pub nothing_to_share: &'static str,
    pub nothing_to_share_detail: &'static str,
    pub update_not_installed: &'static str,
    pub cannot_look: &'static str,
    pub check_connection: &'static str,
    pub bad_answer: &'static str,
    pub not_genuine: &'static str,
    pub cannot_replace: &'static str,
    pub old_version_kept: fn(&str) -> String,

    pub copy_not_saved: &'static str,
    pub copy_too_large: fn(&str) -> String,
    pub not_erased: &'static str,
    pub settings_not_saved: &'static str,
    pub settings_not_saved_detail: &'static str,
    pub not_cleared: &'static str,
    pub not_cleared_detail: &'static str,
    pub copy_refused: &'static str,
    pub text_not_saved: &'static str,
    pub change_not_saved: &'static str,
    pub history_damaged: &'static str,
    pub history_recovered: fn(&str) -> String,
    pub history_partly: fn(&str, &str) -> String,
    pub delete_now: &'static str,
    pub settings_started_over: &'static str,
    pub cannot_open_detail: &'static str,
}

pub struct SoundNames {
    pub pulse: &'static str,
    pub latch: &'static str,
    pub dot: &'static str,
    pub bubble: &'static str,
    pub prism: &'static str,
    pub shimmer: &'static str,
    pub glass: &'static str,
    pub duet: &'static str,
}

pub struct TintNames {
    pub blue: &'static str,
    pub purple: &'static str,
    pub pink: &'static str,
    pub red: &'static str,
    pub orange: &'static str,
    pub yellow: &'static str,
    pub green: &'static str,
    pub graphite: &'static str,
}

/// In the order of the menu, which is alphabetical.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    German,
    English,
    Spanish,
    French,
    Italian,
    Dutch,
    Polish,
    Portuguese,
    Japanese,
    Chinese,
}

impl Language {
    pub const ALL: [Language; 10] = [
        Language::German,
        Language::English,
        Language::Spanish,
        Language::French,
        Language::Italian,
        Language::Dutch,
        Language::Polish,
        Language::Portuguese,
        Language::Japanese,
        Language::Chinese,
    ];

    /// The way macOS writes it. `Info.plist` lists the same codes.
    pub fn code(self) -> &'static str {
        match self {
            Language::German => "de",
            Language::English => "en",
            Language::Spanish => "es",
            Language::French => "fr",
            Language::Italian => "it",
            Language::Dutch => "nl",
            Language::Polish => "pl",
            Language::Portuguese => "pt-BR",
            Language::Japanese => "ja",
            Language::Chinese => "zh-Hans",
        }
    }

    /// Always in the language itself, so everyone finds their own.
    pub fn name(self) -> &'static str {
        match self {
            Language::German => "Deutsch",
            Language::English => "English",
            Language::Spanish => "Español",
            Language::French => "Français",
            Language::Italian => "Italiano",
            Language::Dutch => "Nederlands",
            Language::Polish => "Polski",
            Language::Portuguese => "Português (Brasil)",
            Language::Japanese => "日本語",
            Language::Chinese => "简体中文",
        }
    }

    fn strings(self) -> &'static Strings {
        match self {
            Language::German => &de::STRINGS,
            Language::English => &en::STRINGS,
            Language::Spanish => &es::STRINGS,
            Language::French => &fr::STRINGS,
            Language::Italian => &it::STRINGS,
            Language::Dutch => &nl::STRINGS,
            Language::Polish => &pl::STRINGS,
            Language::Portuguese => &pt_br::STRINGS,
            Language::Japanese => &ja::STRINGS,
            Language::Chinese => &zh_hans::STRINGS,
        }
    }

    /// Reads codes such as "pt-PT" or "zh-Hans-CN". Whoever reads traditional
    /// Chinese gets their next language instead of the wrong script.
    pub fn from_tag(tag: &str) -> Option<Language> {
        let mut parts = tag.split(['-', '_']);
        let base = parts.next()?;
        if base == "zh" && parts.any(|p| matches!(p, "Hant" | "TW" | "HK" | "MO")) {
            return None;
        }
        Language::ALL.into_iter().find(|l| l.code().split('-').next() == Some(base))
    }

    /// The first of the user's languages that we speak.
    fn best(tags: &[String]) -> Language {
        tags.iter().find_map(|t| Language::from_tag(t)).unwrap_or(Language::English)
    }
}

// MARK: Current language

const UNKNOWN: u8 = u8::MAX;
/// Also read by the threads that look for updates.
static CURRENT: AtomicU8 = AtomicU8::new(UNKNOWN);

pub fn language() -> Language {
    if let Some(l) = Language::ALL.get(usize::from(CURRENT.load(Relaxed))) {
        return *l;
    }
    let l = Language::best(&preferred());
    CURRENT.store(l as u8, Relaxed);
    l
}

/// The texts in the current language.
pub fn tr() -> &'static Strings {
    language().strings()
}

/// The history keeps where a clip came from in the language of that day.
pub fn is_another_device(app: &str) -> bool {
    Language::ALL.into_iter().any(|l| l.strings().another_device == app)
}

/// A size such as "1.5 MB", the way this language writes it.
pub fn bytes(n: u64) -> String {
    text::bytes(n, tr().decimal_comma, tr().byte)
}

/// Changes the texts from now on. Nothing means the language of the Mac.
pub fn speak(choice: Option<Language>) {
    CURRENT.store(choice.unwrap_or_else(|| Language::best(&preferred())) as u8, Relaxed);
}

// MARK: The choice

/// The app's own list if there is one, or else that of the Mac.
fn preferred() -> Vec<String> {
    let list = NSUserDefaults::standardUserDefaults().stringArrayForKey(ns_string!("AppleLanguages"));
    list.map(|l| l.iter().map(|s| s.to_string()).collect()).unwrap_or_default()
}

/// What was chosen for this app alone, here or in System Settings.
pub fn choice() -> Option<Language> {
    let id = NSBundle::mainBundle().bundleIdentifier().unwrap_or_else(|| NSProcessInfo::processInfo().processName());
    let own = NSUserDefaults::standardUserDefaults().persistentDomainForName(&id)?;
    let list = own.objectForKey(ns_string!("AppleLanguages"))?.downcast::<NSArray>().ok()?;
    let first = list.firstObject()?.downcast::<NSString>().ok()?;
    Language::from_tag(&first.to_string())
}

/// From the next launch the system's own dialogs follow too.
pub fn remember(choice: Option<Language>) {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = ns_string!("AppleLanguages");
    match choice {
        // SAFETY: a list of strings, as this key expects.
        Some(l) => unsafe {
            defaults.setObject_forKey(Some(&NSArray::from_retained_slice(&[NSString::from_str(l.code())])), key);
        },
        None => defaults.removeObjectForKey(key),
    }
}

/// For dates, when the language was changed after launch: until then the system
/// already uses the right one. Keeps the user's region.
pub fn other_locale() -> Option<Retained<NSLocale>> {
    let now = NSLocale::currentLocale();
    if Language::from_tag(&now.languageCode().to_string()) == Some(language()) {
        return None;
    }
    let id = locale_id(language(), &now.localeIdentifier().to_string());
    Some(NSLocale::localeWithLocaleIdentifier(&NSString::from_str(&id)))
}

/// "en_US@rg=itzzzz" in German is "de_US@rg=itzzzz".
fn locale_id(language: Language, current: &str) -> String {
    let region = current.find(['_', '@']).map_or("", |i| &current[i..]);
    let base = if language == Language::Portuguese { "pt" } else { language.code() };
    format!("{base}{region}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use copylatch_core::{Query, query::Days};

    fn best(tags: &[&str]) -> Language {
        Language::best(&tags.iter().map(|t| t.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn the_first_language_we_speak_wins() {
        assert_eq!(best(&["it-IT", "en-US"]), Language::Italian);
        assert_eq!(best(&["sv-SE", "de-AT", "en-US"]), Language::German);
        assert_eq!(best(&["pt-PT"]), Language::Portuguese);
        assert_eq!(best(&["sv-SE"]), Language::English);
        assert_eq!(best(&[]), Language::English);
    }

    #[test]
    fn chinese_scripts_are_not_mixed_up() {
        assert_eq!(best(&["zh-Hans-CN"]), Language::Chinese);
        assert_eq!(best(&["zh-Hant-TW", "ja-JP"]), Language::Japanese);
        assert_eq!(best(&["zh-HK"]), Language::English);
    }

    #[test]
    fn languages_match_their_position_and_code() {
        for (i, l) in Language::ALL.into_iter().enumerate() {
            assert_eq!(l as usize, i);
            assert_eq!(Language::from_tag(l.code()), Some(l));
        }
    }

    #[test]
    fn macos_knows_every_language() {
        let plist = include_str!("../../resources/Info.plist");
        let list = plist.split_once("<key>CFBundleLocalizations</key>").and_then(|(_, t)| t.split_once("</array>"));
        let list = list.expect("a list of languages").0;
        for l in Language::ALL {
            assert!(list.contains(&format!("<string>{}</string>", l.code())), "{l:?}");
        }
        assert_eq!(list.matches("<string>").count(), Language::ALL.len());
    }

    #[test]
    fn the_search_understands_its_own_menu() {
        let days = [Days::Ago(0), Days::Ago(1), Days::Last(7), Days::Last(30)].map(Some);
        for l in Language::ALL {
            assert_eq!(l.strings().dates.map(|d| Query::parse(d).days), days, "{l:?}");
        }
    }

    #[test]
    fn dates_keep_the_region() {
        assert_eq!(locale_id(Language::German, "en_US@rg=itzzzz"), "de_US@rg=itzzzz");
        assert_eq!(locale_id(Language::Chinese, "it_IT"), "zh-Hans_IT");
        assert_eq!(locale_id(Language::Portuguese, "en"), "pt");
    }

    #[test]
    fn plurals() {
        let clips = |l: Language, n| (l.strings().clips)(n, "1 MB");
        assert_eq!(clips(Language::English, 1), "1 clip, 1 MB");
        assert_eq!(clips(Language::Italian, 0), "0 elementi, 1 MB");
        for (n, word) in [(1, "element"), (3, "elementy"), (5, "elementów"), (12, "elementów"), (22, "elementy")] {
            assert_eq!(clips(Language::Polish, n), format!("{n} {word}, 1 MB"));
        }
        assert_eq!((Language::Polish.strings().copied_times)(2), "skopiowano 2 razy");
    }
}
