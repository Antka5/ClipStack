//! The settings in a file, to use them again or on another Mac.
//!
//! It holds the pairs kept next to the history, except for those about this Mac
//! alone, and two things that macOS keeps for us: the language and opening at login.
//! Never anything about the clips.
//!
//! All the pairs are also in a file next to the history, for the day it is damaged: the
//! list of the apps that are never saved must not start over.

use crate::app::{add_answers, app};
use crate::login;
use crate::strings::{self, Language, tr};
use copylatch_core::{Settings, store::SETTINGS_COPY};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSModalResponse, NSModalResponseOK, NSOpenPanel,
    NSSavePanel,
};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSJSONReadingOptions, NSJSONSerialization, NSJSONWritingOptions, NSString, ns_string,
};
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Ours take about 1 KB. Someone may choose a very large file by mistake.
const MAX_BYTES: u64 = 1_000_000;
const LANGUAGE: &str = "language";
const LOGIN: &str = "open_at_login";

pub type Pairs = HashMap<String, String>;

// MARK: The buttons

pub fn export() {
    let panel = NSSavePanel::savePanel(app().main_thread());
    panel.setNameFieldStringValue(&NSString::from_str(&format!("Copylatch {}.json", tr().settings)));
    if panel.runModal() != NSModalResponseOK {
        return;
    }
    let Some(path) = panel.URL().and_then(|u| u.path()) else { return };
    if let Err(why) = write(Path::new(&path.to_string()), &current()) {
        tell(tr().settings_not_exported, &why);
    }
}

pub fn import() {
    let panel = NSOpenPanel::openPanel(app().main_thread());
    panel.setMessage(Some(&NSString::from_str(tr().import_note)));
    // The newer way takes one more framework, for the same result.
    #[allow(deprecated)]
    panel.setAllowedFileTypes(Some(&NSArray::from_slice(&[ns_string!("json")])));
    if panel.runModal() != NSModalResponseOK {
        return;
    }
    let Some(path) = panel.URL().and_then(|u| u.path()) else { return };
    match read(Path::new(&path.to_string())) {
        Ok(pairs) => {
            if let Err((title, why)) = import_pairs(&pairs, |alert| alert.runModal()) {
                tell(title, &why);
            }
        }
        Err(why) => tell(tr().not_settings, &why),
    }
}

fn tell(title: &str, detail: &str) {
    let alert = NSAlert::new(app().main_thread());
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(detail));
    alert.runModal();
}

// MARK: The change

/// Takes the settings of a file, but not in silence those that protect less: people
/// share these files for how the app looks. `ask` shows the question and waits.
pub fn import_pairs(
    pairs: &Pairs,
    ask: impl FnOnce(&NSAlert) -> NSModalResponse,
) -> Result<(), (&'static str, String)> {
    let old = app().settings();
    // Without anything of ours in it, `apply` says so.
    let new = old.updated(pairs).unwrap_or_else(|| old.clone());
    let updates_off = old.check_updates && !new.check_updates;
    let paste_on = !old.paste_directly && new.paste_directly;
    let secrets_shown = old.hide_secrets && !new.hide_secrets;
    if !updates_off && !paste_on && !secrets_shown {
        return apply(pairs);
    }
    let answer = ask(&question(app().main_thread(), updates_off, paste_on, secrets_shown));
    if answer == NSAlertSecondButtonReturn {
        return apply(pairs);
    }
    if answer != NSAlertFirstButtonReturn {
        return Ok(());
    }
    let mut rest = pairs.clone();
    // As they are here, and not left out: there may be nothing else in the file.
    if updates_off {
        rest.insert("check_updates".into(), "1".into());
    }
    if paste_on {
        rest.insert("paste_directly".into(), "0".into());
    }
    if secrets_shown {
        rest.insert("hide_secrets".into(), "1".into());
    }
    apply(&rest)
}

/// Names what the file changes for the worse. Return leaves that out, and Escape all.
pub fn question(mtm: MainThreadMarker, updates_off: bool, paste_on: bool, secrets_shown: bool) -> Retained<NSAlert> {
    let t = tr();
    let changes = [
        updates_off.then(|| (t.turns_off)(t.daily_check)),
        paste_on.then(|| (t.turns_on)(t.paste_directly)),
        secrets_shown.then(|| (t.turns_off)(t.hide_secrets)),
    ];
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(t.import_question));
    alert.setInformativeText(&NSString::from_str(&changes.into_iter().flatten().collect::<Vec<_>>().join("\n")));
    alert.addButtonWithTitle(&NSString::from_str(t.import_rest));
    add_answers(&alert, t.import_all, t.cancel, false);
    alert
}

/// Takes the settings of a file. An error is what to tell the user: the file has
/// none, or macOS refused one of them and the others have changed all the same.
pub fn apply(pairs: &Pairs) -> Result<(), (&'static str, String)> {
    let old = app().settings();
    let Some(new) = old.updated(pairs) else { return Err((tr().not_settings, String::new())) };
    app().apply(new.clone());
    let taken = app().live() && new.hotkey != old.hotkey && !app().set_hotkey_enabled(true);
    if taken {
        app().apply(Settings { hotkey: old.hotkey, ..new.clone() });
    }
    if new.notify && !old.notify {
        app().ask_to_notify();
    }
    let login = match pairs.get(LOGIN).map(String::as_str) {
        Some("1") => Some(true),
        Some("0") => Some(false),
        _ => None,
    };
    let login = login.filter(|_| app().live());
    let refused = login.filter(|on| *on != login::is_on()).and_then(|on| login::set(on).err());

    // Last, because it builds the settings window again, with everything as it is now.
    let language = match pairs.get(LANGUAGE).map(String::as_str) {
        Some("") => None,
        Some(tag) => Language::from_tag(tag).or_else(strings::choice),
        None => strings::choice(),
    };
    app().set_language(language);
    match refused {
        _ if taken => Err((tr().shortcut_taken, String::new())),
        Some(why) => Err((tr().change_refused, why)),
        None => Ok(()),
    }
}

// MARK: The file

/// Every setting to export, as it is now.
pub fn current() -> Pairs {
    let mut pairs: Pairs = app().settings().portable_pairs().into_iter().map(|(k, v)| (k.into(), v)).collect();
    // Empty is the language of the Mac, whatever that is there.
    pairs.insert(LANGUAGE.into(), strings::choice().map_or("", Language::code).into());
    pairs.insert(LOGIN.into(), if login::is_on() { "1" } else { "0" }.into());
    pairs
}

pub fn write(path: &Path, pairs: &Pairs) -> Result<(), String> {
    std::fs::write(path, json(pairs)?).map_err(|e| e.to_string())
}

fn json(pairs: &Pairs) -> Result<Vec<u8>, String> {
    let (keys, values): (Vec<_>, Vec<_>) =
        pairs.iter().map(|(k, v)| (NSString::from_str(k), NSString::from_str(v))).unzip();
    let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    let settings = NSDictionary::from_retained_objects(&keys, &values);
    let version = NSString::from_str(env!("CARGO_PKG_VERSION"));
    let root: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(
        &[ns_string!("copylatch"), ns_string!("settings")],
        &[version.as_ref(), settings.as_ref()],
    );
    let options = NSJSONWritingOptions::PrettyPrinted | NSJSONWritingOptions::SortedKeys;
    // SAFETY: dictionaries of strings, which JSON can hold.
    let json = unsafe { NSJSONSerialization::dataWithJSONObject_options_error(&root, options) };
    json.map(|j| j.to_vec()).map_err(|e| e.localizedDescription().to_string())
}

/// Writes all the settings next to the history, in one step: the file is always whole.
/// The history has them too, and as long as it can be read this one is not looked at.
pub fn keep(dir: &Path, settings: &Settings) -> Result<(), String> {
    let json = json(&settings.to_pairs().into_iter().map(|(k, v)| (k.into(), v)).collect())?;
    let (file, new) = (dir.join(SETTINGS_COPY), dir.join(format!("{SETTINGS_COPY}.new")));
    if std::fs::read(&file).is_ok_and(|old| old == json) {
        return Ok(());
    }
    // One left by a crash may be open to others.
    let _ = std::fs::remove_file(&new);
    let mut out = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new).map_err(|e| e.to_string())?;
    let written = out.write_all(&json).and_then(|()| out.sync_all()).and_then(|()| std::fs::rename(&new, &file));
    written.inspect_err(|_| drop(std::fs::remove_file(&new))).map_err(|e| e.to_string())
}

/// Those that `keep` has written, if they are there.
pub fn kept(dir: &Path) -> Option<Settings> {
    let pairs = read(&dir.join(SETTINGS_COPY)).ok()?;
    (!pairs.is_empty()).then(|| Settings::from_pairs(&pairs))
}

/// An empty error means that the file can be read, but it is something else.
pub fn read(path: &Path) -> Result<Pairs, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_BYTES {
        return Err(String::new());
    }
    parse(&std::fs::read(path).map_err(|e| e.to_string())?).ok_or_else(String::new)
}

fn parse(json: &[u8]) -> Option<Pairs> {
    let data = NSData::with_bytes(json);
    let root = NSJSONSerialization::JSONObjectWithData_options_error(&data, NSJSONReadingOptions::empty()).ok()?;
    let root: Retained<NSDictionary> = root.downcast().ok()?;
    root.objectForKey(ns_string!("copylatch"))?;
    let settings = root.objectForKey(ns_string!("settings"))?.downcast::<NSDictionary>().ok()?;
    let (keys, values) = settings.to_vecs();
    let text = |o: Retained<AnyObject>| o.downcast::<NSString>().ok().map(|s| s.to_string());
    Some(keys.into_iter().zip(values).filter_map(|(k, v)| Some((text(k)?, text(v)?))).collect())
}
