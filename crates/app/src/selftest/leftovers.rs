//! The folder of a test, and those that stopped tests have left behind.

use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const FOLDER: &str = "copylatch-self-test-";

/// A name that no other test ever has: the numbers of processes come back.
pub(super) fn new_name() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("after 1970");
    format!("{FOLDER}{}-{}", std::process::id(), now.as_nanos())
}

/// If something is there already it is not ours, and the test ends.
pub(super) fn make(folder: &Path) {
    std::fs::DirBuilder::new().mode(0o700).create(folder).expect("a new folder");
}

/// The process that made a folder with this name, if it is of a test. Up to 0.8.1 there was no
/// time in it. Nobody touches those: a test of then may be about to use the same number again.
fn maker(name: &str) -> Option<i32> {
    // Written as we write them: no sign, no zeros before, nothing else.
    let number = |s: &str| s.parse().ok().filter(|n: &u128| *n > 0 && n.to_string() == s);
    let rest = name.strip_prefix(FOLDER)?;
    let (pid, time) = rest.split_once('-')?;
    number(time)?;
    number(pid)?.try_into().ok()
}

fn is_gone(pid: i32) -> bool {
    // SAFETY: signal 0 is never sent, it only asks. A process of somebody else says no, and is there.
    unsafe { libc::kill(pid, 0) == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) }
}

/// Only folders: a file may have another name somewhere else, and a link leads anywhere.
fn unlock(folder: &Path) {
    let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700));
    for f in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if f.file_type().is_ok_and(|t| t.is_dir()) {
            unlock(&f.path());
        }
    }
}

/// Also what a test had locked when it was stopped.
pub(super) fn remove(folder: &Path) {
    if std::fs::remove_dir_all(folder).is_err() && folder.exists() {
        unlock(folder);
        if let Err(e) = std::fs::remove_dir_all(folder)
            // Another test may have been quicker.
            && folder.exists()
        {
            println!("     cannot remove {}: {e}", folder.display());
        }
    }
}

/// A folder of this user, where nobody else can write, nor in those above it. The path has no
/// links in it.
fn is_private(folder: &Path, user: u32) -> bool {
    let safe = |f: &Path, whose: &[u32]| {
        f.symlink_metadata().is_ok_and(|m| m.is_dir() && whose.contains(&m.uid()) && m.mode() & 0o022 == 0)
    };
    safe(folder, &[user]) && folder.ancestors().skip(1).all(|f| safe(f, &[0, user]))
}

/// Takes away the folders of tests that were stopped or that failed half way. Not where others
/// can write: one of them could put something else in the place of a folder just looked at.
pub(super) fn clean_up(temporary: &Path) {
    // SAFETY: it only answers.
    let user = unsafe { libc::geteuid() };
    // From here on only this path: somebody could move a link.
    let Some(temporary) = temporary.canonicalize().ok().filter(|t| is_private(t, user)) else {
        println!("     others can write in {} or above it: what tests left there stays", temporary.display());
        return;
    };
    for f in std::fs::read_dir(temporary).into_iter().flatten().flatten() {
        let made_by = f.file_name().to_str().and_then(maker);
        // Of the folder itself: a link may lead anywhere.
        let ours = f.metadata().is_ok_and(|m| m.is_dir() && m.uid() == user);
        if ours && made_by.is_some_and(is_gone) {
            remove(&f.path());
        }
    }
}

/// In a folder of this test, never in the real one.
pub(super) fn tidying(dir: &Path) {
    use super::FAILED;
    use std::os::unix::fs::symlink;
    // SAFETY: it only answers.
    let user = unsafe { libc::geteuid() };
    let dir = dir.canonicalize().expect("a real path");
    if !is_private(&dir, user) {
        return println!("     others can write above {}: the clean-up is not tried", dir.display());
    }
    let above = dir.join("above");
    let temporary = above.join("temporary");
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("folder");
    let kept_file = elsewhere.join("kept");
    std::fs::write(&kept_file, "x").expect("file");
    std::fs::set_permissions(&kept_file, std::fs::Permissions::from_mode(0o440)).expect("read only");
    std::fs::set_permissions(&elsewhere, std::fs::Permissions::from_mode(0o750)).expect("a mode of its own");
    let mut ended = std::process::Command::new("/usr/bin/true").spawn().expect("a process");
    let _ = ended.wait();
    let (gone, here) = (ended.id(), std::process::id());
    let old = format!("{FOLDER}{gone}-1766690000000000000");
    // As when `uninstalling` is stopped at the wrong moment.
    let locked = temporary.join(&old).join("Applications");
    std::fs::create_dir_all(locked.join("Copylatch.app")).expect("folder");
    symlink(&elsewhere, locked.join("link")).expect("link");
    std::fs::hard_link(&kept_file, locked.join("other name")).expect("another name");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).expect("locked");
    let others = [
        // As up to 0.8.1, and of a test at work.
        format!("{gone}"),
        format!("{here}-12"),
        "1-5".into(),
        format!("0{gone}-5"),
        format!("+{gone}-5"),
        format!("{gone}-"),
        format!("{gone}-x"),
        format!("{gone}-012"),
        format!("{gone}-1-2"),
        format!("drag-{gone}"),
        "nowhere".into(),
    ];
    let mut kept: Vec<String> = others.iter().map(|o| format!("{FOLDER}{o}")).collect();
    kept.push(format!("x{FOLDER}{gone}"));
    kept.iter().for_each(|n| std::fs::create_dir(temporary.join(n)).expect("folder"));
    // The right name, but not a folder.
    kept.extend([format!("{FOLDER}{gone}-3"), format!("{FOLDER}{gone}-4")]);
    std::fs::write(temporary.join(format!("{FOLDER}{gone}-3")), "x").expect("file");
    symlink(&elsewhere, temporary.join(format!("{FOLDER}{gone}-4"))).expect("link");

    let is_there = |n: &String| temporary.join(n).symlink_metadata().is_ok();
    let set = |f: &Path, mode: u32| {
        std::fs::set_permissions(f, std::fs::Permissions::from_mode(mode)).expect("a mode");
    };
    set(&temporary, 0o700);
    let link = dir.join("link");
    symlink(&above, &link).expect("link");
    let shared = |f: &Path| {
        let stays = [0o777, 0o1777, 0o770].into_iter().all(|mode| {
            set(f, mode);
            [&temporary, &link.join("temporary")].into_iter().for_each(|t| clean_up(t));
            is_there(&old)
        });
        set(f, 0o700);
        stays
    };
    check!("nothing goes where others can write", shared(&temporary));
    check!("nor in a folder that is only ours, inside one where they can", shared(&above));
    check!("nor in one of another user", is_private(&temporary, user) && !is_private(&temporary, user + 1));
    // The link is resolved first.
    clean_up(&link.join("temporary"));
    check!("what stopped tests left behind goes, also if it is locked", !is_there(&old));
    let lost: Vec<_> = kept.iter().filter(|n| !is_there(n)).collect();
    check!(format!("nothing else does, nor what a test at work has: {lost:?}"), lost.is_empty());
    let modes = [&elsewhere, &kept_file].map(|f| f.metadata().map_or(0, |m| m.mode() & 0o777));
    check!("nor what a link leads to, which stays as it was", modes == [0o750, 0o440]);
    let ours = new_name();
    check!("a new test has a name of its own", maker(&ours) == Some(here as i32) && ours != new_name());
}
