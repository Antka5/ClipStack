//! Takes Copylatch away from this Mac, with what it saved if the user wants so.
//!
//! The order matters. macOS forgets who had a permission a few seconds after the
//! app is in the Trash, so that comes before. Data goes only once the app is in the
//! Trash: until then something can still fail, and nothing must be lost for that.

use crate::app::{app, come_forward};
use crate::strings::tr;
use crate::{system, update};
use copylatch_core::Keep;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSButton, NSControlStateValueOff, NSControlStateValueOn,
    NSLayoutAttribute, NSStackView, NSUserInterfaceLayoutOrientation, NSWorkspace,
};
use objc2_foundation::{NSArray, NSBundle, NSFileManager, NSRect, NSString, NSURL, ns_string};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The button in the settings. Quits if the answer is yes.
pub fn start() {
    let bundle = PathBuf::from(NSBundle::mainBundle().bundlePath().to_string());
    if !update::movable(&bundle) {
        return explain(tr().uninstall_by_hand, tr().by_hand_detail);
    }
    let mtm = app().main_thread();
    let Some(keep) = Question::new(mtm).ask() else { return };
    match remove(&bundle, keep) {
        Ok(_) => NSApplication::sharedApplication(mtm).terminate(None),
        Err(why) => explain(tr().uninstall_by_hand, &format!("{why}\n\n{}", tr().by_hand_detail)),
    }
}

/// Returns where the app is now. On an error it has not moved, and its data is
/// untouched. Self-tests only touch files, all of them made up.
pub fn remove(bundle: &Path, keep: Keep) -> Result<PathBuf, String> {
    let id = NSBundle::mainBundle().bundleIdentifier().filter(|_| app().live()).map(|id| id.to_string());
    let at_login = app().live() && set_login(false);
    if let Some(id) = &id {
        withdraw_permissions(id);
    }
    let trashed = trash(bundle).inspect_err(|_| {
        if at_login {
            set_login(true);
        }
    })?;
    if let Err(why) = app().erase(keep) {
        explain(tr().not_all_deleted, &why);
    }
    if let Some(id) = id {
        clean_up(&id, std::process::id(), keep);
    }
    Ok(trashed)
}

// MARK: The question

/// What to delete, everything unless the user says otherwise.
pub struct Question {
    pub alert: Retained<NSAlert>,
    pub history: Retained<NSButton>,
    pub settings: Retained<NSButton>,
}

impl Question {
    pub fn new(mtm: MainThreadMarker) -> Question {
        let check = |title: &str| {
            // SAFETY: without a target there is no action to get wrong.
            let b = unsafe { NSButton::checkboxWithTitle_target_action(&NSString::from_str(title), None, None, mtm) };
            b.setState(NSControlStateValueOn);
            b
        };
        let (history, settings) = (check(tr().delete_history), check(tr().delete_settings));
        let choices = NSStackView::initWithFrame(NSStackView::alloc(mtm), NSRect::ZERO);
        choices.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        choices.setAlignment(NSLayoutAttribute::Leading);
        choices.addArrangedSubview(&history);
        choices.addArrangedSubview(&settings);
        choices.setFrameSize(choices.fittingSize());

        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(tr().uninstall_question));
        alert.setInformativeText(&NSString::from_str(tr().uninstall_detail));
        alert.setAccessoryView(Some(&choices));
        let uninstall = alert.addButtonWithTitle(&NSString::from_str(tr().uninstall_now));
        uninstall.setHasDestructiveAction(true);
        // Return must not be enough to lose the history.
        uninstall.setKeyEquivalent(ns_string!(""));
        alert.addButtonWithTitle(&NSString::from_str(tr().cancel)).setKeyEquivalent(ns_string!("\u{1b}"));
        Question { alert, history, settings }
    }

    /// Nothing if the user changed their mind, and in self-tests, where nobody
    /// would answer.
    fn ask(&self) -> Option<Keep> {
        if !app().live() {
            return None;
        }
        come_forward(app().main_thread());
        (self.alert.runModal() == NSAlertFirstButtonReturn).then(|| self.keep())
    }

    pub fn keep(&self) -> Keep {
        let off = |b: &NSButton| b.state() == NSControlStateValueOff;
        Keep { history: off(&self.history), settings: off(&self.settings) }
    }
}

/// Says what the user has to do by hand, and shows where.
fn explain(title: &str, detail: &str) {
    if !app().live() {
        return;
    }
    let mtm = app().main_thread();
    let alert = by_hand(mtm, title, detail);
    come_forward(mtm);
    if alert.runModal() == NSAlertFirstButtonReturn {
        let folder = NSURL::fileURLWithPath(&NSString::from_str(&app().dir().to_string_lossy()));
        NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[folder]));
    }
}

pub fn by_hand(mtm: MainThreadMarker, title: &str, detail: &str) -> Retained<NSAlert> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(detail));
    alert.addButtonWithTitle(&NSString::from_str(tr().show_folder));
    alert.addButtonWithTitle(&NSString::from_str(tr().close));
    alert
}

// MARK: The steps

/// Returns whether something changed.
fn set_login(on: bool) -> bool {
    // SAFETY: registers or removes this very app as a login item.
    let done = unsafe {
        let service = SMAppService::mainAppService();
        let status = service.status();
        let waiting = status == SMAppServiceStatus::RequiresApproval;
        if on == (status == SMAppServiceStatus::Enabled || waiting) {
            return false;
        }
        if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() }
    };
    done.map_err(|e| eprintln!("copylatch: cannot change the login item: {}", e.localizedDescription())).is_ok()
}

/// Takes the app off the lists of System Settings, as if it had never asked.
fn withdraw_permissions(id: &str) {
    match Command::new("/usr/bin/tccutil").args(["reset", "All", id]).output() {
        Ok(out) if out.status.success() => {}
        Ok(out) => eprintln!("copylatch: permissions stay: {}", String::from_utf8_lossy(&out.stderr).trim()),
        Err(e) => eprintln!("copylatch: permissions stay: {e}"),
    }
}

/// Returns where it is now: the Trash may have needed another name.
fn trash(bundle: &Path) -> Result<PathBuf, String> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&bundle.to_string_lossy()));
    let mut now = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut now))
        .map_err(|e| e.localizedDescription().to_string())?;
    Ok(now.and_then(|u| u.path()).map(|p| PathBuf::from(p.to_string())).unwrap_or_default())
}

/// What macOS keeps for the app. The caches, from reading text in images, always go.
/// The preferences hold the language, with a few notes of its own. It may still
/// write some while the app quits, so they go after that, and the command that
/// deletes them leaves an empty file behind. `:?` stops at an empty name.
pub fn clean_up(id: &str, pid: u32, keep: Keep) {
    let caches = "rm -rf \"${HOME:?}/Library/Caches/${2:?}\";";
    let preferences = "defaults delete \"$2\"; sleep 1; rm -f \"$HOME/Library/Preferences/$2.plist\"";
    let commands = if keep.settings { caches.into() } else { format!("{caches} {preferences}") };
    system::after_quitting(pid, &commands, &[OsStr::new(id)]);
}
