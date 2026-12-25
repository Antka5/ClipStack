//! Only one Copylatch at a time works on a history. With one in Downloads and one in
//! Applications, each copy would be counted twice and the shortcut would be of one alone.

use crate::app::App;
use copylatch_core::store::LOCK;
use objc2::sel;
use objc2_foundation::{NSDistributedNotificationCenter, NSNotificationSuspensionBehavior, NSString, ns_string};
use std::fs::{File, OpenOptions, TryLockError};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

/// After an update the old version may still be closing.
pub const WAIT: Duration = Duration::from_secs(5);

/// The history is ours for as long as this lives. macOS frees it also after a crash.
pub struct Alone {
    _lock: Option<File>,
}

/// Nothing if another Copylatch still has the history after this long. Without a lock, as
/// on a full disk, it is better to go on than not to open.
pub fn alone(dir: &Path, wait: Duration) -> Option<Alone> {
    let file = OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(dir.join(LOCK));
    let Ok(file) = file.inspect_err(|e| eprintln!("copylatch: cannot lock the history: {e}")) else {
        return Some(Alone { _lock: None });
    };
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Some(Alone { _lock: Some(file) }),
            Err(TryLockError::Error(e)) => {
                eprintln!("copylatch: cannot lock the history: {e}");
                return Some(Alone { _lock: None });
            }
            Err(TryLockError::WouldBlock) if start.elapsed() >= wait => return None,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Asks the Copylatch that has this history to show its panel.
pub fn call_the_other(dir: &Path) {
    // SAFETY: there is nothing more in the message.
    unsafe {
        NSDistributedNotificationCenter::defaultCenter().postNotificationName_object_userInfo_deliverImmediately(
            ns_string!("io.github.antka5.clipstack.show"),
            Some(&name(dir)),
            None,
            true,
        );
    }
}

/// From now on `showPanel:` is called when another one asks for it.
pub fn answer_the_others(app: &App, dir: &Path) {
    // SAFETY: the selector exists on this class and takes one object argument, and the app is
    // never freed. An app that is not active would get the message only later.
    unsafe {
        NSDistributedNotificationCenter::defaultCenter().addObserver_selector_name_object_suspensionBehavior(
            app,
            sel!(showPanel:),
            Some(ns_string!("io.github.antka5.clipstack.show")),
            Some(&name(dir)),
            NSNotificationSuspensionBehavior::DeliverImmediately,
        );
    }
}

/// Which history it is about: the self-tests have others.
fn name(dir: &Path) -> objc2::rc::Retained<NSString> {
    NSString::from_str(&dir.to_string_lossy())
}
