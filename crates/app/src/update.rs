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
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const LATEST: &str = "https://api.github.com/repos/Antka5/Copylatch/releases/latest";
const PAGE: &str = "https://github.com/Antka5/Copylatch/releases/latest";
const DOWNLOADS: &str = "https://github.com/Antka5/Copylatch/releases/download/";
/// Self-tests may also read local files and a server of their own. The app we publish
/// never does.
const PROTOCOLS: &str = if cfg!(feature = "self-test") { "=https,file,http" } else { "=https" };
/// Seconds without news after which a download has failed. Self-tests wait less.
const STALLED: &str = if cfg!(feature = "self-test") { "3" } else { "30" };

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
    /// The very app that was there when the update was looked for.
    installed: Option<Identity>,
}

/// Its disk and its number there. Whatever takes its place has another one.
type Identity = (u64, u64);

fn identity(path: &Path) -> Option<Identity> {
    use std::os::unix::fs::MetadataExt;
    // A link is what would be moved, and not what it leads to.
    std::fs::symlink_metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

/// The version that was installed, in the folder of the download, when the disk cannot swap
/// it with the new one. Otherwise it is where the new one was.
const OLD: &str = "old.app";

enum Event {
    Checked(Result<(Release, Option<Place>), String>),
    /// Too late to cancel.
    Replacing(Arc<Underway>),
    /// Carries the folder that holds the old version, to be deleted.
    Installed(Arc<Underway>, Result<PathBuf, String>),
}

/// An update on its way, shared with the thread that brings it. It can be cancelled
/// until the installed app is touched, and from then on never.
#[derive(Default)]
pub struct Underway(Mutex<Progress>);

#[derive(Default)]
struct Progress {
    download: Option<Child>,
    step: Step,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Step {
    #[default]
    Preparing,
    Cancelled,
    /// On some disks there may be no app in its place.
    Replacing,
    /// The new one is there, or the old one again.
    Settled,
}

impl Underway {
    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.0.lock().expect("no thread panics")
    }

    /// False when it is too late.
    pub fn cancel(&self) -> bool {
        let mut p = self.progress();
        if matches!(p.step, Step::Replacing | Step::Settled) {
            return false;
        }
        p.step = Step::Cancelled;
        if let Some(Err(e)) = p.download.as_mut().map(Child::kill) {
            eprintln!("copylatch: cannot stop the download: {e}");
        }
        true
    }

    /// The last moment before the installed app is touched. False when cancelled.
    fn replace(&self) -> bool {
        let mut p = self.progress();
        let go = p.step == Step::Preparing;
        if go {
            p.step = Step::Replacing;
        }
        go
    }

    fn is_replacing(&self) -> bool {
        self.progress().step == Step::Replacing
    }

    /// Nothing will touch the installed app any more.
    fn settled(&self) {
        let mut p = self.progress();
        if p.step == Step::Replacing {
            p.step = Step::Settled;
        }
    }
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
    underway: RefCell<Option<Arc<Underway>>>,
    /// The threads that install, also after a cancel, while they clean up.
    workers: RefCell<Vec<(Arc<Underway>, JoinHandle<()>)>>,
    /// The user asked, so they get an answer even when there is nothing new.
    manual: Cell<bool>,
    /// Nothing is looked up before this moment.
    not_before: Cell<i64>,
    #[cfg(feature = "self-test")]
    pub told: RefCell<String>,
    /// How many times something was left behind to open the new version.
    #[cfg(feature = "self-test")]
    pub left_behind: Cell<u32>,
    /// The folders that quitting has left to be deleted.
    #[cfg(feature = "self-test")]
    pub to_delete: RefCell<Vec<PathBuf>>,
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
            underway: RefCell::default(),
            workers: RefCell::default(),
            manual: Cell::new(false),
            // Leaves the Mac alone while it starts up.
            not_before: Cell::new(system::now() + 10 * SECOND),
            #[cfg(feature = "self-test")]
            told: RefCell::default(),
            #[cfg(feature = "self-test")]
            left_behind: Cell::default(),
            #[cfg(feature = "self-test")]
            to_delete: RefCell::default(),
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
            // First, or it could be a version even newer than the one that is found.
            let place = Place::current();
            let found = latest().map(|r| (r, place));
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
                // What is left of an update that was cancelled.
                Event::Replacing(which) | Event::Installed(which, _) if !self.is_underway(&which) => {}
                Event::Replacing(_) => {
                    if let Some(w) = self.window.borrow().as_ref() {
                        w.set_replacing();
                    }
                }
                Event::Installed(_, Ok(old)) => self.relaunch(&old),
                Event::Installed(_, Err(why)) => {
                    self.underway.take();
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
        let underway = Arc::new(Underway::default());
        let its_own = underway.clone();
        self.underway.replace(Some(underway.clone()));
        let send = self.events.0.clone();
        let worker = std::thread::spawn(move || {
            let tell = |event| {
                let _ = send.send(event);
                system::on_main(events_ready);
            };
            let begin = || {
                let go = underway.replace();
                if go {
                    tell(Event::Replacing(underway.clone()));
                }
                go
            };
            let done = install(&release, &place, &underway, &begin);
            tell(Event::Installed(underway.clone(), done));
            // Only now, or who is quitting would not know that there is a folder to delete.
            underway.settled();
            #[cfg(feature = "self-test")]
            crate::selftest::pause_update();
        });
        let mut workers = self.workers.borrow_mut();
        workers.retain(|(_, w)| !w.is_finished());
        workers.push((its_own, worker));
    }

    /// The app is quitting, and its threads end with it. Replacing it is waited for
    /// however long it takes: on some disks there would be no app left. All the rest is
    /// cancelled, and has a few seconds in all to clean up: the Mac may be turning off.
    pub fn leave(&self) {
        const CLEANING: Duration = Duration::from_secs(5);
        self.cancel();
        let start = Instant::now();
        for (underway, worker) in self.workers.take() {
            while !worker.is_finished() && (underway.is_replacing() || start.elapsed() < CLEANING) {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        // Replaced just now: the user is quitting, so only the old version has to go.
        while let Ok(event) = self.events.1.try_recv() {
            let Event::Installed(_, Ok(old)) = event else { continue };
            #[cfg(feature = "self-test")]
            self.to_delete.borrow_mut().push(old.clone());
            if app().live() {
                system::after_quitting(std::process::id(), "rm -rf \"$2\"", &[old.as_os_str()]);
            }
        }
    }

    /// Whether a thread was started to install something since `leave`.
    #[cfg(feature = "self-test")]
    pub fn has_worked(&self) -> bool {
        !self.workers.borrow().is_empty()
    }

    /// Gives up the update on its way, if there is one. False when it is too late.
    pub fn cancel(&self) -> bool {
        let stopped = self.underway.borrow().as_ref().is_none_or(|u| u.cancel());
        if stopped {
            self.underway.take();
        }
        stopped
    }

    fn is_underway(&self, which: &Arc<Underway>) -> bool {
        self.underway.borrow().as_ref().is_some_and(|u| Arc::ptr_eq(u, which))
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
        self.told.replace(format!("{title}\n{detail}"));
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
    let json = curl(&["--max-time", "30", "--max-filesize", "1000000", &feed()], &Underway::default())?;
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
        .filter(|u| u.starts_with(DOWNLOADS) || cfg!(feature = "self-test") && is_local(u))?;
    Some(Release { version, notes: text::plain_notes(&string(&root, "body").unwrap_or_default()), url })
}

/// Where the self-tests keep their downloads.
fn is_local(url: &str) -> bool {
    url.starts_with("file://") || url.starts_with("http://127.0.0.1:")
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
        let installed = identity(bundle);
        let shown = run("/usr/bin/codesign", ["-d".as_ref(), "-r-".as_ref(), bundle.as_os_str()]).ok()?;
        let shown = String::from_utf8(shown).ok()?;
        let requirement = shown.lines().find_map(|l| l.split_once("designated => "))?.1.trim().to_string();
        requirement.contains("certificate").then(|| Place { bundle: bundle.into(), requirement, installed })
    }

    #[cfg(feature = "self-test")]
    pub fn trusting(bundle: &Path, requirement: &str) -> Place {
        Place { bundle: bundle.into(), requirement: requirement.into(), installed: identity(bundle) }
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
fn install(release: &Release, place: &Place, underway: &Underway, begin: &dyn Fn() -> bool) -> Result<PathBuf, String> {
    let work = work_dir(&place.bundle)?;
    #[cfg(feature = "self-test")]
    crate::selftest::WORK.lock().expect("a folder").replace(work.clone());
    let zip = work.join("update.zip");
    let zip_name = zip.to_string_lossy();
    // Slower than 1 KB per second counts as stalled.
    let limits = ["--max-time", "900", "--speed-limit", "1024", "--speed-time", STALLED];
    let what = ["--max-filesize", "200000000", "--output", &zip_name, &release.url];
    let done = curl(&[&limits[..], &what].concat(), underway)
        .and_then(|_| replace(&zip, &work, release.version, place, begin));
    if done.is_err() {
        underway.settled();
        clean_up(&work);
    }
    done.map(|()| work)
}

/// Deletes the folder of an update that failed. With the old version still inside, it is
/// the only copy left, and so it may be when macOS cannot tell.
pub fn clean_up(work: &Path) {
    if matches!(work.join(OLD).try_exists(), Ok(false)) {
        let _ = std::fs::remove_dir_all(work);
    }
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

/// Unpacks, checks and only then touches the installed app, if `begin` still agrees.
pub fn replace(
    zip: &Path,
    work: &Path,
    version: Version,
    place: &Place,
    begin: &dyn Fn() -> bool,
) -> Result<(), String> {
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
    let refused = |e: std::io::Error| {
        let why = tr().cannot_replace;
        format!("{why} ({e})")
    };
    // It can take a while, so before the checks: what they look at is what goes in place.
    settle(&unpacked).map_err(refused)?;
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

    #[cfg(feature = "self-test")]
    crate::selftest::pause_update();
    if !begin() {
        return Err("cancelled".into());
    }
    put_in_place(&new, work, place, &refused)?;
    // Before anybody deletes the old version. An error only goes to the log: the new one is
    // in its place, and an old one kept for that would stay in a hidden folder for good.
    for folder in [&unpacked, work].into_iter().chain(place.bundle.parent()) {
        if let Err(e) = flush(folder) {
            eprintln!("copylatch: cannot wait for the disk: {e}");
        }
    }
    Ok(())
}

/// Another copy of Copylatch may be updating too, or the user may have put another version
/// there. That one stays, so the app is looked at before, and again once it is out of its
/// place, where nobody can change it any more.
fn put_in_place(
    new: &Path,
    work: &Path,
    place: &Place,
    refused: &dyn Fn(std::io::Error) -> String,
) -> Result<(), String> {
    let installed = &place.bundle;
    let same = |path: &Path| place.installed.is_some() && identity(path) == place.installed;
    let changed = || refused(std::io::Error::other("the app has changed in the meantime"));
    if !same(installed) {
        return Err(changed());
    }
    let ours = identity(new);
    #[cfg(feature = "self-test")]
    crate::selftest::meanwhile();
    match swap(new, installed) {
        Ok(()) if same(new) => Ok(()),
        Ok(()) => {
            // Under this name nobody deletes the one that came out, whatever comes next.
            let kept = work.join(OLD);
            let out = if std::fs::rename(new, &kept).is_ok() { kept.as_path() } else { new };
            #[cfg(feature = "self-test")]
            crate::selftest::meanwhile();
            swap(out, installed).map_err(|e| not_back(&e, work))?;
            if identity(out) != ours {
                // One more was installed just now, and it is no more to be deleted than the other.
                return Err(not_back(&std::io::Error::other("the app keeps changing"), work));
            }
            // This is the download, and it goes away with its folder.
            let _ = std::fs::rename(out, new);
            Err(changed())
        }
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EOPNOTSUPP)) => {
            // For a moment there is no app in its place.
            let old = work.join(OLD);
            std::fs::rename(installed, &old).map_err(refused)?;
            #[cfg(feature = "self-test")]
            crate::selftest::pause_update();
            let done = if same(&old) { std::fs::rename(new, installed).map_err(refused) } else { Err(changed()) };
            done.map_err(|why| match std::fs::rename(&old, installed) {
                Ok(()) => why,
                Err(e) => not_back(&e, work),
            })
        }
        Err(e) => Err(refused(e)),
    }
}

/// An app that was installed is still in the folder of the download.
fn not_back(e: &std::io::Error, work: &Path) -> String {
    // The app may be quitting, with no window left to say it.
    eprintln!("copylatch: cannot put the old version back: {e}. It is in {}", work.display());
    (tr().old_version_kept)(&work.to_string_lossy())
}

/// Each takes the place of the other in one step. Whatever happens, also a power cut, one of
/// the two is installed, and whole.
fn swap(new: &Path, installed: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    #[cfg(feature = "self-test")]
    if crate::selftest::NO_SWAP.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(std::io::Error::from_raw_os_error(libc::ENOTSUP));
    }
    let new = std::ffi::CString::new(new.as_os_str().as_bytes())?;
    let installed = std::ffi::CString::new(installed.as_os_str().as_bytes())?;
    // SAFETY: valid C strings.
    match unsafe { libc::renamex_np(new.as_ptr(), installed.as_ptr(), libc::RENAME_SWAP) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// Waits until a folder and all that is in it are on the disk, and not only in memory:
/// after a power cut the new version would be in its place, but with empty files.
fn settle(folder: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            settle(&entry.path())?;
        } else if kind.is_file() {
            flush(&entry.path())?;
        }
    }
    flush(folder)
}

/// `sync_all` also empties the memory of the disk itself. A few disks, as some on the
/// network, cannot be asked to. Any other error is a real one.
fn flush(path: &Path) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let file = std::fs::File::open(path)?;
    let done = file.sync_all();
    #[cfg(feature = "self-test")]
    let done = crate::selftest::flushing(path).map_or(done, |e| Err(std::io::Error::from_raw_os_error(e)));
    match done {
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EOPNOTSUPP | libc::ENOTTY | libc::EINVAL)) => {
            // SAFETY: the descriptor of an open file.
            match unsafe { libc::fsync(file.as_raw_fd()) } {
                0 => Ok(()),
                _ => Err(std::io::Error::last_os_error()),
            }
        }
        done => done,
    }
}

/// The error is for the user. What `curl` printed, always in English, goes to the log.
fn curl(args: &[&str], underway: &Underway) -> Result<Vec<u8>, String> {
    // `-q` ignores the user's own curl settings.
    let fixed = ["-q", "--fail", "--silent", "--show-error", "--location", "--connect-timeout", "15"];
    let secure = ["--proto", PROTOCOLS, "--proto-redir", "=https"];
    let mut command = Command::new("/usr/bin/curl");
    command.args(fixed.iter().chain(&secure).chain(args));
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (code, why) = match fetch(command, underway) {
        Ok(Ok(answer)) => return Ok(answer),
        Ok(Err(failure)) => failure,
        Err(e) => (None, e.to_string()),
    };
    if underway.progress().step == Step::Cancelled {
        return Err("cancelled".into());
    }
    eprintln!("copylatch: curl: {why}");
    Err(match code {
        // The server did answer: an error, or far too much.
        Some(22 | 63) => tr().bad_answer,
        // No room on the disk, or `curl` did not even start. Not the connection.
        Some(23) | None => "",
        Some(_) => tr().check_connection,
    }
    .into())
}

/// A failure is the code of `curl` and what it printed.
type Fetched = Result<Vec<u8>, (Option<i32>, String)>;

/// Runs `curl` where `underway` can stop it.
fn fetch(mut command: Command, underway: &Underway) -> std::io::Result<Fetched> {
    let (out, err) = {
        let mut p = underway.progress();
        if p.step == Step::Cancelled {
            return Ok(Err((None, String::new())));
        }
        let child = p.download.insert(command.spawn()?);
        (child.stdout.take(), child.stderr.take())
    };
    let (mut answer, mut why) = (Vec::new(), Vec::new());
    // One after the other: the few words of an error always fit in a pipe.
    let read = out.map_or(Ok(0), |mut o| o.read_to_end(&mut answer));
    let read = read.and(err.map_or(Ok(0), |mut e| e.read_to_end(&mut why)));
    // From here on nobody can stop a process that may no longer be ours.
    let child = underway.progress().download.take();
    let status = child.map(|mut c| c.wait()).transpose()?;
    read?;
    Ok(match status {
        Some(s) if s.success() => Ok(answer),
        s => Err((s.and_then(|s| s.code()), String::from_utf8_lossy(&why).trim().to_string())),
    })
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
