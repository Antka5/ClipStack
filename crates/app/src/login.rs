//! Opening Copylatch when the user logs in.
//!
//! macOS has a service for it, but it remembers how the app was signed the first time.
//! Version 0.1.0 was signed in a way that changes at every build. For whoever turned
//! this on back then, as soon as the app is in another place, as after installing it
//! again, macOS 27 takes it for another one and refuses for good: turning it off too.
//! Then a launch agent, a file in the library of the user, does the same.

use crate::system;
use objc2_foundation::{NSBundle, NSString, NSURL};
use objc2_service_management::{SMAppService, SMAppServiceStatus as Status};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The agent starts this same program, so that System Settings shows its name.
pub const ARGUMENT: &str = "--at-login";

pub fn is_on() -> bool {
    status() == Status::Enabled || agent().is_some_and(|a| a.exists() && !blocked(&a))
}

/// The error is what macOS says about it.
pub fn set(on: bool) -> Result<(), String> {
    if on { turn_on() } else { turn_off() }
}

/// Whether there is something to turn off, even if the user stopped it in System Settings.
pub fn is_there() -> bool {
    [Status::Enabled, Status::RequiresApproval].contains(&status()) || agent().is_some_and(|a| a.exists())
}

/// The user said no in System Settings, and only there it can be a yes again.
pub fn show_if_blocked() {
    if status() == Status::RequiresApproval || agent().is_some_and(|a| blocked(&a)) {
        // SAFETY: only opens a page of System Settings.
        unsafe { SMAppService::openSystemSettingsLoginItems() };
    }
}

/// Whether the user has just logged in, so that who opened Copylatch may well be macOS.
pub fn just_now() -> bool {
    const A_WHILE: i64 = 3 * 60;
    let mut last = 0;
    // SAFETY: only the main thread reads this list, and each entry is copied before the
    // next one takes its place.
    unsafe {
        libc::setutxent();
        while let Some(entry) = libc::getutxent().as_ref() {
            let console = entry.ut_line.iter().zip(c"console".to_bytes()).all(|(a, b)| *a as u8 == *b);
            if entry.ut_type == libc::USER_PROCESS && console {
                last = last.max(entry.ut_tv.tv_sec);
            }
        }
        libc::endutxent();
    }
    (0..A_WHILE).contains(&(system::now() / 1000 - last))
}

/// The app may have moved since then.
pub fn keep_up() {
    let Some((agent, wanted)) = agent().zip(contents()) else { return };
    if std::fs::read_to_string(&agent).is_ok_and(|now| now != wanted) {
        let _ = std::fs::write(&agent, wanted).inspect_err(|e| eprintln!("copylatch: cannot open at login: {e}"));
    }
}

/// Opens the app as Finder does, in place of this process: what macOS starts by itself
/// ends together with everything it has started, also the end of an update.
pub fn open_and_exit() -> ! {
    let bundle = NSBundle::mainBundle().bundlePath().to_string();
    let why = Command::new("/usr/bin/open").args(["-g", &bundle]).exec();
    eprintln!("copylatch: cannot open at login: {why}");
    std::process::exit(1)
}

fn turn_on() -> Result<(), String> {
    // SAFETY: registers this very app as a login item.
    let Err(why) = (unsafe { SMAppService::mainAppService().registerAndReturnError() }) else {
        return remove_agent();
    };
    let why = why.localizedDescription().to_string();
    // A no of the user, not to be avoided in another way.
    if status() == Status::RequiresApproval {
        return Err(why);
    }
    add_agent(why)
}

/// `why` macOS refused to do it is the error, if this does not work either.
pub fn add_agent(why: String) -> Result<(), String> {
    let (agent, contents) = agent().zip(contents()).ok_or_else(|| why.clone())?;
    let folder = agent.parent().expect("a file in a folder");
    std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&agent, contents)).map_err(|e| e.to_string())?;
    if blocked(&agent) { Err(why) } else { Ok(()) }
}

fn turn_off() -> Result<(), String> {
    remove_agent()?;
    if ![Status::Enabled, Status::RequiresApproval].contains(&status()) {
        return Ok(());
    }
    // SAFETY: removes this very app from the login items.
    let done = unsafe { SMAppService::mainAppService().unregisterAndReturnError() };
    done.map_err(|e| e.localizedDescription().to_string())
}

fn remove_agent() -> Result<(), String> {
    match agent().map(std::fs::remove_file) {
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

pub fn status() -> Status {
    // SAFETY: reading the status of our own login item.
    unsafe { SMAppService::mainAppService().status() }
}

/// Whether the user turned the agent off in System Settings.
fn blocked(agent: &Path) -> bool {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&agent.to_string_lossy()));
    // SAFETY: only reads the status of a file of ours.
    unsafe { SMAppService::statusForLegacyURL(&url) == Status::RequiresApproval }
}

// MARK: The agent

fn id() -> Option<String> {
    NSBundle::mainBundle().bundleIdentifier().map(|id| id.to_string())
}

/// Where the agent goes. None outside of a bundle.
pub fn agent() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(home.join("Library/LaunchAgents").join(format!("{}.login.plist", id()?)))
}

/// None for a copy that macOS runs from a hidden folder, which will not be there.
fn contents() -> Option<String> {
    let program = std::env::current_exe().ok()?.to_str()?.to_string();
    (!program.contains("/AppTranslocation/")).then_some(program).zip(id()).map(|(program, id)| describe(&id, &program))
}

pub fn describe(id: &str, program: &str) -> String {
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (id, program) = (safe(id), safe(program));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{id}.login</string>
	<key>ProgramArguments</key>
	<array>
		<string>{program}</string>
		<string>{ARGUMENT}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>LimitLoadToSessionType</key>
	<string>Aqua</string>
</dict>
</plist>
"#
    )
}
