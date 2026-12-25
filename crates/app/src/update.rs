//! Looks for new versions on GitHub and installs them.
//!
//! Network, unpacking and signature checks are left to tools that come with
//! macOS, each in its own short process. The networking frameworks would stay in
//! our memory for good, for something that happens once a day.

use crate::app::{Leaving, add_answers, app, come_forward};
use crate::strings::tr;
use crate::system;
use crate::update_window::UpdateWindow;
use copylatch_core::{Version, text};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSWorkspace};
use objc2_foundation::{
    NSArray, NSBundle, NSData, NSDictionary, NSFileManager, NSJSONReadingOptions, NSJSONSerialization,
    NSSearchPathDirectory, NSSearchPathDomainMask, NSString, NSURL,
};
use std::cell::{Cell, RefCell};
use std::ffi::{OsStr, c_void};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

const LATEST: &str = "https://api.github.com/repos/Antka5/Copylatch/releases/latest";
const PAGE: &str = "https://github.com/Antka5/Copylatch/releases/latest";
const DOWNLOADS: &str = "https://github.com/Antka5/Copylatch/releases/download/";
/// Self-tests may also read local files. The app we publish never does.
const PROTOCOLS: &str = if cfg!(feature = "self-test") { "=https,file" } else { "=https" };

const SECOND: i64 = 1000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// A published version.
#[derive(Clone, Debug)]
pub struct Release {
    pub version: Version,
    pub notes: String,
    url: String,
}

/// A copy of the app that can replace itself.
#[derive(Clone, Debug)]
pub struct Place {
    bundle: PathBuf,
    /// What macOS calls the designated requirement: who must have signed it.
    requirement: String,
}

enum Event {
    Checked(Result<(Release, Option<Place>), String>),
    /// Carries the folder that holds the old version, to be deleted.
    Installed(Result<PathBuf, String>),
}

pub struct Updates {
    window: RefCell<Option<Retained<UpdateWindow>>>,
    /// Closed, but possibly still on the call stack.
    closing: RefCell<Option<Retained<UpdateWindow>>>,
    offered: RefCell<Option<(Release, Option<Place>)>>,
    /// The new version is in place: the folder with the old one, and what to open.
    next: RefCell<Option<[PathBuf; 2]>>,
    events: (Sender<Event>, Receiver<Event>),
    checking: Cell<bool>,
    /// The user asked, so they get an answer even when there is nothing new.
    manual: Cell<bool>,
    /// Nothing is looked up before this moment.
    not_before: Cell<i64>,
    #[cfg(feature = "self-test")]
    pub told: RefCell<String>,
    /// How many times something was left behind to open the new version.
    #[cfg(feature = "self-test")]
    pub left_behind: Cell<u32>,
}

pub fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("our own version is valid")
}

extern "C" fn events_ready(_: *mut c_void) {
    app().updates().receive();
}

impl Updates {
    pub fn new() -> Updates {
        Updates {
            window: RefCell::default(),
            closing: RefCell::default(),
            offered: RefCell::default(),
            next: RefCell::default(),
            events: channel(),
            checking: Cell::new(false),
            manual: Cell::new(false),
            // Leaves the Mac alone while it starts up.
            not_before: Cell::new(system::now() + 10 * SECOND),
            #[cfg(feature = "self-test")]
            told: RefCell::default(),
            #[cfg(feature = "self-test")]
            left_behind: Cell::default(),
        }
    }

    // MARK: Checking

    /// Called all the time: must cost nothing when there is nothing to do.
    pub fn check_if_due(&self) {
        let now = system::now();
        if now < self.not_before.get() {
            return;
        }
        self.not_before.set(now + MINUTE);
        let s = app().settings();
        // `min` covers a clock that was wrong and has been set back.
        if s.check_updates && now - s.last_update_check.min(now) >= DAY && self.window.borrow().is_none() {
            self.check(false);
        }
    }

    pub fn check(&self, manual: bool) {
        if manual {
            if let Some(w) = self.window.borrow().as_ref() {
                return w.show(true);
            }
            self.manual.set(true);
        }
        if self.checking.replace(true) {
            return;
        }
        let send = self.events.0.clone();
        std::thread::spawn(move || {
            let found = latest().map(|r| (r, Place::current()));
            let _ = send.send(Event::Checked(found));
            system::on_main(events_ready);
        });
    }

    fn receive(&self) {
        while let Ok(event) = self.events.1.try_recv() {
            match event {
                Event::Checked(found) => {
                    self.checking.set(false);
                    self.checked(found, self.manual.take());
                }
                Event::Installed(Ok(old)) => self.relaunch(&old),
                Event::Installed(Err(why)) => {
                    if let Some(w) = self.window.borrow().as_ref() {
                        w.set_busy(false);
                    }
                    self.failed(tr().update_not_installed, &why);
                }
            }
        }
    }

    fn checked(&self, found: Result<(Release, Option<Place>), String>, manual: bool) {
        match found {
            Ok((release, place)) => {
                let mut s = app().settings();
                s.last_update_check = system::now();
                app().apply(s);
                self.offer(release, place, manual);
            }
            Err(why) => {
                eprintln!("copylatch: cannot look for updates: {why}");
                self.not_before.set(system::now() + HOUR);
                if manual {
                    self.failed(tr().cannot_look, &why);
                }
            }
        }
    }

    /// Shows the new version, unless there is a reason not to.
    pub fn offer(&self, release: Release, place: Option<Place>, manual: bool) {
        if release.version <= current() {
            if manual {
                self.tell(tr().up_to_date, &(tr().latest_version)(current()));
            }
            return;
        }
        // Skipping silences the daily check, not the user's own question.
        if self.window.borrow().is_some() || !manual && app().settings().skipped_version == release.version.to_string()
        {
            return;
        }
        let window = UpdateWindow::new(app().main_thread(), &release, place.is_some());
        *self.offered.borrow_mut() = Some((release, place));
        *self.window.borrow_mut() = Some(window.clone());
        window.show(manual);
    }

    // MARK: Answers

    pub fn skip(&self) {
        if let Some((release, _)) = self.offered.borrow().as_ref() {
            let mut s = app().settings();
            s.skipped_version = release.version.to_string();
            app().apply(s);
        }
        self.close();
    }

    /// The next daily check offers it again.
    pub fn close(&self) {
        let window = self.window.borrow().clone();
        if let Some(w) = window {
            w.close();
        }
    }

    pub fn install(&self) {
        let Some((release, place)) = self.offered.borrow().clone() else { return };
        let Some(place) = place else {
            open_page();
            return self.close();
        };
        // It ends with a restart. Whoever goes on writing has not chosen this moment.
        if !app().settle_texts(Leaving::Updating) {
            return;
        }
        if let Some(w) = self.window.borrow().as_ref() {
            w.set_busy(true);
        }
        let send = self.events.0.clone();
        std::thread::spawn(move || {
            let _ = send.send(Event::Installed(install(&release, &place)));
            system::on_main(events_ready);
        });
    }

    /// The window is closing. It is freed later, with the others.
    pub fn window_closed(&self) {
        *self.closing.borrow_mut() = self.window.borrow_mut().take();
        self.offered.borrow_mut().take();
    }

    pub fn reap(&self) {
        self.closing.borrow_mut().take();
    }

    /// The new version is in place, and this one can quit.
    pub fn relaunch(&self, old: &Path) {
        let place = self.offered.borrow().as_ref().and_then(|(_, p)| p.clone());
        let Some(place) = place else { return };
        self.next.replace(Some([old.into(), place.bundle]));
        app().restart();
    }

    /// This version is quitting: what it leaves behind opens the next, if there is one. It
    /// does not wait for long, so this is not for when somebody may still answer no.
    pub fn open_next(&self) {
        let Some(paths) = self.next.take() else { return };
        #[cfg(feature = "self-test")]
        self.left_behind.set(self.left_behind.get() + 1);
        if app().live() {
            let paths = paths.each_ref().map(|p| p.as_os_str());
            system::after_quitting(std::process::id(), "rm -rf \"$2\"; open \"$3\"", &paths);
        }
    }

    // MARK: Messages

    fn tell(&self, title: &str, detail: &str) {
        if let Some(alert) = self.alert(title, detail) {
            alert.runModal();
        }
    }

    /// An error, with the way to get the new version by hand.
    fn failed(&self, title: &str, why: &str) {
        let Some(alert) = self.alert(title, why) else { return };
        add_answers(&alert, tr().download_page, tr().close, false);
        if alert.runModal() == NSAlertFirstButtonReturn {
            open_page();
        }
    }

    /// Nothing in self-tests, where nobody would answer.
    fn alert(&self, title: &str, detail: &str) -> Option<Retained<NSAlert>> {
        #[cfg(feature = "self-test")]
        self.told.replace(title.to_string());
        let mtm: MainThreadMarker = app().main_thread();
        app().live().then(|| {
            let alert = NSAlert::new(mtm);
            alert.setMessageText(&NSString::from_str(title));
            alert.setInformativeText(&NSString::from_str(detail));
            come_forward(mtm);
            alert
        })
    }

    #[cfg(feature = "self-test")]
    pub fn window(&self) -> Option<Retained<UpdateWindow>> {
        self.window.borrow().clone()
    }
}

fn open_page() {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(PAGE)).filter(|_| app().live()) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

// MARK: Off the main thread

/// Self-tests can point to a file instead.
fn feed() -> String {
    #[cfg(feature = "self-test")]
    if let Ok(file) = std::env::var("COPYLATCH_FEED") {
        return file;
    }
    LATEST.into()
}

fn latest() -> Result<Release, String> {
    let json = curl(&["--max-time", "30", "--max-filesize", "1000000", &feed()])?;
    parse(&json).ok_or_else(|| tr().bad_answer.into())
}

/// Reads GitHub's description of a release.
pub fn parse(json: &[u8]) -> Option<Release> {
    let root =
        NSJSONSerialization::JSONObjectWithData_options_error(&NSData::with_bytes(json), NSJSONReadingOptions::empty());
    let root = root.ok()?.downcast::<NSDictionary>().ok()?;
    let string = |d: &NSDictionary, key: &str| {
        Some(d.objectForKey(&NSString::from_str(key))?.downcast::<NSString>().ok()?.to_string())
    };
    let version = Version::parse(&string(&root, "tag_name")?)?;
    let name = format!("Copylatch-{version}.zip");
    let assets = root.objectForKey(&NSString::from_str("assets"))?.downcast::<NSArray>().ok()?;
    let url = assets
        .iter()
        .filter_map(|a| a.downcast::<NSDictionary>().ok())
        .find(|a| string(a, "name").as_deref() == Some(&name))
        .and_then(|a| string(&a, "browser_download_url"))
        .filter(|u| u.starts_with(DOWNLOADS) || cfg!(feature = "self-test") && u.starts_with("file://"))?;
    Some(Release { version, notes: text::plain_notes(&string(&root, "body").unwrap_or_default()), url })
}

impl Place {
    fn current() -> Option<Place> {
        Place::at(Path::new(&NSBundle::mainBundle().bundlePath().to_string()))
    }

    /// Nothing when the user has to update by hand: a copy built from source has
    /// no certificate, and one opened from Downloads may run from a hidden folder.
    pub fn at(bundle: &Path) -> Option<Place> {
        if !movable(bundle) {
            return None;
        }
        let shown = run("/usr/bin/codesign", ["-d".as_ref(), "-r-".as_ref(), bundle.as_os_str()]).ok()?;
        let shown = String::from_utf8(shown).ok()?;
        let requirement = shown.lines().find_map(|l| l.split_once("designated => "))?.1.trim().to_string();
        requirement.contains("certificate").then(|| Place { bundle: bundle.into(), requirement })
    }

    #[cfg(feature = "self-test")]
    pub fn trusting(bundle: &Path, requirement: &str) -> Place {
        Place { bundle: bundle.into(), requirement: requirement.into() }
    }
}

/// Whether the app may take its own bundle away from where it is.
pub fn movable(bundle: &Path) -> bool {
    let hidden = bundle.components().any(|c| c.as_os_str() == "AppTranslocation");
    let app = bundle.extension() == Some(OsStr::new("app"));
    app && !hidden && writable(bundle) && bundle.parent().is_some_and(writable)
}

fn writable(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    // SAFETY: a valid C string.
    unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 }
}

/// Downloads the release and puts it in place of the running app. Returns the
/// folder where the old version is now.
fn install(release: &Release, place: &Place) -> Result<PathBuf, String> {
    let work = work_dir(&place.bundle)?;
    let zip = work.join("update.zip");
    let zip_name = zip.to_string_lossy();
    let done = curl(&["--max-time", "900", "--max-filesize", "200000000", "--output", &zip_name, &release.url])
        .and_then(|_| replace(&zip, &work, release.version, place));
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    done.map(|()| work)
}

/// A folder on the same disk as the app, so that moving is a single step.
pub fn work_dir(bundle: &Path) -> Result<PathBuf, String> {
    let near = NSURL::fileURLWithPath(&NSString::from_str(&bundle.to_string_lossy()));
    let url = NSFileManager::defaultManager().URLForDirectory_inDomain_appropriateForURL_create_error(
        NSSearchPathDirectory::ItemReplacementDirectory,
        NSSearchPathDomainMask::UserDomainMask,
        Some(&near),
        true,
    );
    let url = url.map_err(|e| e.localizedDescription().to_string())?;
    url.path().map(|p| PathBuf::from(p.to_string())).ok_or_else(|| "no temporary folder".into())
}

/// Unpacks, checks and only then touches the installed app.
pub fn replace(zip: &Path, work: &Path, version: Version, place: &Place) -> Result<(), String> {
    let fake = |detail: String| {
        eprintln!("copylatch: update refused: {detail}");
        tr().not_genuine.to_string()
    };
    let unpacked = work.join("new");
    let new = unpacked.join("Copylatch.app");
    run("/usr/bin/ditto", ["-x".as_ref(), "-k".as_ref(), zip.as_os_str(), unpacked.as_os_str()]).map_err(fake)?;
    if !std::fs::symlink_metadata(&new).is_ok_and(|m| m.is_dir()) {
        return Err(fake("no app inside".into()));
    }
    let requirement = format!("-R={}", place.requirement);
    let args = ["--verify", "--strict", "--all-architectures", &requirement].map(OsStr::new);
    run("/usr/bin/codesign", args.into_iter().chain([new.as_os_str()])).map_err(fake)?;
    // An old version is genuine too, but going back could bring back a fixed bug.
    let plist = new.join("Contents/Info.plist");
    let args = ["-extract", "CFBundleShortVersionString", "raw", "-o", "-"].map(OsStr::new);
    let found = run("/usr/bin/plutil", args.into_iter().chain([plist.as_os_str()])).map_err(fake)?;
    if Version::parse(String::from_utf8_lossy(&found).trim()) != Some(version) {
        return Err(fake("wrong version".into()));
    }

    let old = work.join("old.app");
    let refused = |e: std::io::Error| {
        let why = tr().cannot_replace;
        format!("{why} ({e})")
    };
    std::fs::rename(&place.bundle, &old).map_err(refused)?;
    std::fs::rename(&new, &place.bundle).map_err(|e| {
        if let Err(e) = std::fs::rename(&old, &place.bundle) {
            eprintln!("copylatch: cannot put the old version back: {e}");
        }
        refused(e)
    })
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    // `-q` ignores the user's own curl settings.
    let fixed = ["-q", "--fail", "--silent", "--show-error", "--location", "--connect-timeout", "15"];
    let secure = ["--proto", PROTOCOLS, "--proto-redir", "=https"];
    run("/usr/bin/curl", fixed.iter().chain(&secure).chain(args).map(OsStr::new))
}

/// Runs a system tool. The error is what it printed.
fn run<'a>(tool: &str, args: impl IntoIterator<Item = &'a OsStr>) -> Result<Vec<u8>, String> {
    let out = Command::new(tool).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{tool}: {e}"))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(if why.is_empty() { format!("{tool}: {}", out.status) } else { why })
}
