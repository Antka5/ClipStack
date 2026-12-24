//! The share menu of macOS, in a short process of its own.
//!
//! What it loads would stay in the memory of the app for good. So the app starts this
//! same program with `--share` and hands it what to share: it shows the menu, waits
//! for AirDrop, Messages or whatever was chosen to be done, and quits.

use crate::app::{app, come_forward};
use crate::{system, views};
use copylatch_core::Theme;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
    NSApplicationDidBecomeActiveNotification, NSBackingStoreType, NSColor, NSPopUpMenuWindowLevel,
    NSRunningApplication, NSSharingService, NSSharingServiceDelegate, NSSharingServicePicker,
    NSSharingServicePickerDelegate, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSError, NSNotificationCenter, NSObject, NSObjectNSDelayedPerforming, NSObjectProtocol, NSPoint,
    NSRectEdge, NSString, NSURL,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::{OsStr, OsString, c_void};
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

/// The first argument of the process that shows the menu.
pub const FLAG: &str = "--share";

/// Seconds to wait for the keyboard before showing the menu without it.
const FRONT_WITHIN: f64 = 0.4;
/// Seconds before giving the keyboard back once the menu has gone, in case macOS says
/// that nothing was chosen just before it says what was. Someone may be about to type.
const CHANGE_OF_MIND: f64 = 0.1;
/// Seconds that the app behind may take to come back in front.
const LETTING_GO: f64 = 0.5;
/// Seconds between a look at the windows and the next.
const LOOK_EVERY: f64 = 0.25;
/// AirDrop has a window here. Messages opens the app instead, and may never say that it
/// is done. After this many seconds without windows it is, or it was handed over.
const HANDED_OVER: f64 = 30.0;
/// The same, when it does say so. The other app may still be reading a file.
const DONE: f64 = 10.0;
/// Whatever happens, seconds to quit after that.
const AT_LAST: f64 = 3600.0;

/// What the other apps receive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents {
    Text(String),
    Link(String),
    Files(Vec<PathBuf>),
}

impl Contents {
    /// Goes through a pipe and not among the arguments, which every user of the Mac
    /// can read: a letter, how many parts, and each one after its length.
    fn write(&self, to: &mut impl Write) -> io::Result<()> {
        let (kind, parts): (u8, Vec<&[u8]>) = match self {
            Contents::Text(t) => (b't', vec![t.as_bytes()]),
            Contents::Link(l) => (b'l', vec![l.as_bytes()]),
            Contents::Files(all) => (b'f', all.iter().map(|f| f.as_os_str().as_bytes()).collect()),
        };
        to.write_all(&[kind])?;
        to.write_all(&(parts.len() as u64).to_le_bytes())?;
        for p in parts {
            to.write_all(&(p.len() as u64).to_le_bytes())?;
            to.write_all(p)?;
        }
        to.flush()
    }

    fn read(from: &mut impl Read) -> io::Result<Contents> {
        fn number(from: &mut impl Read) -> io::Result<u64> {
            let mut bytes = [0; 8];
            from.read_exact(&mut bytes)?;
            Ok(u64::from_le_bytes(bytes))
        }
        let wrong = || io::Error::from(io::ErrorKind::InvalidData);
        let mut kind = [0];
        from.read_exact(&mut kind)?;
        let mut parts = Vec::new();
        for _ in 0..number(from)? {
            let length = number(from)?;
            let mut part = Vec::new();
            if from.take(length).read_to_end(&mut part)? as u64 != length {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            parts.push(part);
        }
        let text = |parts: Vec<Vec<u8>>| {
            let one = parts.into_iter().next().ok_or_else(wrong)?;
            String::from_utf8(one).map_err(|_| wrong())
        };
        match kind[0] {
            b't' => Ok(Contents::Text(text(parts)?)),
            b'l' => Ok(Contents::Link(text(parts)?)),
            b'f' => Ok(Contents::Files(parts.into_iter().map(|p| OsString::from_vec(p).into()).collect())),
            _ => Err(wrong()),
        }
    }

    fn items(&self) -> Vec<Retained<AnyObject>> {
        let text = |s: &str| Retained::into_super(Retained::into_super(NSString::from_str(s)));
        let url = |u: Retained<NSURL>| Retained::into_super(Retained::into_super(u));
        match self {
            Contents::Text(t) => vec![text(t)],
            Contents::Link(l) => vec![NSURL::URLWithString(&NSString::from_str(l)).map_or_else(|| text(l), url)],
            Contents::Files(all) => all.iter().filter_map(NSURL::from_file_path).map(url).collect(),
        }
    }
}

// MARK: In the app

/// Clips being shared, until the process of each one ends.
pub struct Shares {
    open: RefCell<Vec<i64>>,
    ended: (Sender<i64>, Receiver<i64>),
}

impl Shares {
    pub fn new() -> Shares {
        Shares { open: RefCell::default(), ended: channel() }
    }

    /// Shows the share menu at a point of the screen.
    pub fn open(&self, clip: i64, contents: Contents, at: NSPoint, theme: Theme) {
        let program = std::env::current_exe();
        let place = [at.x.to_string(), at.y.to_string(), (theme as u8).to_string()];
        #[cfg(feature = "self-test")]
        let rehearsal = crate::selftest::rehearsal();
        let ended = self.ended.0.clone();
        self.open.borrow_mut().push(clip);
        std::thread::spawn(move || {
            let run = || -> io::Result<()> {
                let mut command = Command::new(program?);
                command.arg(FLAG).args(place).stdin(Stdio::piped()).stdout(Stdio::null());
                #[cfg(feature = "self-test")]
                command.args(rehearsal);
                let mut child = command.spawn()?;
                #[cfg(feature = "self-test")]
                crate::selftest::HELPER.store(child.id(), std::sync::atomic::Ordering::Relaxed);
                // Open for as long as it runs: when we quit, it closes and the other
                // process quits too.
                let mut pipe = child.stdin.take();
                let sent = pipe.as_mut().map_or(Ok(()), |p| contents.write(p));
                drop(contents);
                child.wait()?;
                sent
            };
            if let Err(e) = run() {
                eprintln!("copylatch: cannot share: {e}");
            }
            let _ = ended.send(clip);
            system::on_main(share_ended);
        });
    }

    /// Whether the files of this clip, in a folder with its number, are in use.
    pub fn need(&self, folder: &OsStr) -> bool {
        self.open.borrow().iter().any(|id| folder.to_str() == Some(&id.to_string()))
    }

    /// The clips that are not shared any more.
    pub fn take_ended(&self) -> Vec<i64> {
        let ended: Vec<i64> = self.ended.1.try_iter().collect();
        let mut open = self.open.borrow_mut();
        for id in &ended {
            if let Some(i) = open.iter().position(|o| o == id) {
                open.swap_remove(i);
            }
        }
        ended
    }

    #[cfg(feature = "self-test")]
    pub fn count(&self) -> usize {
        self.open.borrow().len()
    }
}

extern "C" fn share_ended(_: *mut c_void) {
    app().share_ended();
}

/// The app in front, to give the keyboard back to. Nothing if it is this one.
pub fn in_front() -> Option<Retained<NSRunningApplication>> {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    (front.processIdentifier() != std::process::id() as i32).then_some(front)
}

/// Gives the keyboard back, unless the user has already taken it somewhere else.
pub fn give_back(mtm: MainThreadMarker, to: Option<&NSRunningApplication>) {
    let ns = NSApplication::sharedApplication(mtm);
    if let Some(app) = to.filter(|_| ns.isActive()) {
        ns.yieldActivationToApplication(app);
        app.activateWithOptions(NSApplicationActivationOptions::empty());
    }
}

// MARK: In the other process

/// Shows the menu for the app that started this process, and never returns.
pub fn run(mtm: MainThreadMarker) {
    let mut input = io::stdin();
    let Ok(contents) = Contents::read(&mut input) else { return };
    std::thread::spawn(move || {
        // The end comes when the app quits.
        let _ = io::copy(&mut input, &mut io::sink());
        // SAFETY: ends the process without the cleaning up that belongs to the main thread.
        unsafe { libc::_exit(0) };
    });
    let number = |n| std::env::args().nth(n).and_then(|a| a.parse::<f64>().ok()).unwrap_or_default();
    let (at, theme) = (NSPoint::new(number(2), number(3)), number(4) as usize);
    let ns = NSApplication::sharedApplication(mtm);
    ns.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    #[cfg(feature = "self-test")]
    if rehearsing("--hidden").or(rehearsing("--handed-over")).is_some() {
        ns.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    }
    views::dress(mtm, Theme::ALL.get(theme).copied().unwrap_or_default());
    views::install_main_menu(mtm);
    let sharer = Sharer::alloc(mtm).set_ivars(Ivars {
        contents,
        at,
        behind: OnceCell::new(),
        anchor: OnceCell::new(),
        picker: OnceCell::new(),
        shown: Cell::new(false),
        chosen: Cell::new(false),
        done: Cell::new(false),
        alone: Cell::new(None),
    });
    // SAFETY: NSObject's designated initializer.
    let sharer: Retained<Sharer> = unsafe { msg_send![super(sharer), init] };
    sharer.soon(sel!(begin:), 0.0);
    ns.run();
}

/// The time given after a flag of the self-tests, in seconds.
#[cfg(feature = "self-test")]
fn rehearsing(flag: &str) -> Option<f64> {
    let mut args = std::env::args().skip_while(|a| a != flag);
    args.next()?;
    args.next()?.parse().ok()
}

struct Ivars {
    contents: Contents,
    at: NSPoint,
    /// The app in use before the menu.
    behind: OnceCell<Option<Retained<NSRunningApplication>>>,
    /// What the menu hangs from. Nobody sees it.
    anchor: OnceCell<Retained<NSWindow>>,
    picker: OnceCell<Retained<NSSharingServicePicker>>,
    shown: Cell<bool>,
    chosen: Cell<bool>,
    done: Cell<bool>,
    /// Since when there are no windows.
    alone: Cell<Option<Instant>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Sharer has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchSharer"]
    #[ivars = Ivars]
    struct Sharer;

    unsafe impl NSObjectProtocol for Sharer {}

    impl Sharer {
        #[unsafe(method(begin:))]
        fn begin_action(&self, _: Option<&AnyObject>) { self.begin() }

        #[unsafe(method(show:))]
        fn show_action(&self, _: Option<&AnyObject>) { self.show() }

        /// The menu has gone, and nothing was chosen.
        #[unsafe(method(giveUp:))]
        fn give_up(&self, _: Option<&AnyObject>) {
            if !self.ivars().chosen.get() {
                self.give_back();
                self.soon(sel!(quitUnused:), LETTING_GO);
            }
        }

        #[unsafe(method(quitUnused:))]
        fn quit_unused(&self, _: Option<&AnyObject>) {
            if !self.ivars().chosen.get() {
                quit();
            }
        }

        #[unsafe(method(look:))]
        fn look_action(&self, _: Option<&AnyObject>) { self.look() }

        #[unsafe(method(quit:))]
        fn quit_action(&self, _: Option<&AnyObject>) { quit() }

        #[cfg(feature = "self-test")]
        #[unsafe(method(closeMenu:))]
        fn close_menu(&self, _: Option<&AnyObject>) {
            if let Some(p) = self.ivars().picker.get() {
                p.close();
            }
        }
    }

    unsafe impl NSSharingServicePickerDelegate for Sharer {
        #[unsafe(method_id(sharingServicePicker:delegateForSharingService:))]
        fn delegate_for(
            &self,
            _: &NSSharingServicePicker,
            _: &NSSharingService,
        ) -> Option<Retained<ProtocolObject<dyn NSSharingServiceDelegate>>> {
            Some(ProtocolObject::from_retained(self.retain()))
        }

        #[unsafe(method(sharingServicePicker:didChooseSharingService:))]
        fn did_choose(&self, _: &NSSharingServicePicker, service: Option<&NSSharingService>) {
            if service.is_some() {
                self.follow();
            } else {
                self.soon(sel!(giveUp:), CHANGE_OF_MIND);
            }
        }
    }

    unsafe impl NSSharingServiceDelegate for Sharer {
        #[unsafe(method(sharingService:didShareItems:))]
        fn did_share(&self, _: &NSSharingService, _: &NSArray) { self.done() }

        /// Also when the user cancels. AirDrop and the others say in their own windows
        /// what went wrong.
        #[unsafe(method(sharingService:didFailToShareItems:error:))]
        fn did_fail(&self, _: &NSSharingService, _: &NSArray, _: &NSError) { self.done() }
    }
);

/// There is nothing to save, and `terminate` could stop to ask.
fn quit() {
    std::process::exit(0);
}

impl Sharer {
    fn soon(&self, action: Sel, delay: f64) {
        // SAFETY: callers pass an action this class implements.
        unsafe { self.performSelector_withObject_afterDelay(action, None, delay) };
    }

    /// Takes the keyboard, which the menu needs, and so do the windows after it.
    fn begin(&self) {
        let v = self.ivars();
        let mtm = self.mtm();
        let _ = v.behind.set(in_front());
        // SAFETY: each of them can be written on a pasteboard, as the menu wants.
        let picker = unsafe {
            NSSharingServicePicker::initWithItems(
                NSSharingServicePicker::alloc(),
                &NSArray::from_retained_slice(&v.contents.items()),
            )
        };
        picker.setDelegate(Some(ProtocolObject::from_ref(self)));
        let _ = v.picker.set(picker);
        #[cfg(feature = "self-test")]
        if let Some(delay) = rehearsing("--hidden") {
            return self.soon(sel!(quit:), delay);
        }
        #[cfg(feature = "self-test")]
        if rehearsing("--handed-over").is_some() {
            return self.done();
        }

        // SAFETY: the window belongs to a Retained, which releases it.
        let anchor = unsafe {
            let w = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                views::rect(v.at.x, v.at.y, 1.0, 1.0),
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            );
            w.setReleasedWhenClosed(false);
            w
        };
        anchor.setBackgroundColor(Some(&NSColor::clearColor()));
        anchor.setOpaque(false);
        anchor.setLevel(NSPopUpMenuWindowLevel);
        // Also over an app that fills the screen, which would otherwise slide away.
        anchor.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        anchor.orderFrontRegardless();
        let _ = v.anchor.set(anchor);
        come_forward(mtm);
        // SAFETY: the action exists, takes one argument and does its work once.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                self,
                sel!(show:),
                Some(NSApplicationDidBecomeActiveNotification),
                None,
            );
        }
        self.soon(sel!(show:), FRONT_WITHIN);
    }

    fn show(&self) {
        let v = self.ivars();
        let (Some(picker), Some(anchor)) = (v.picker.get(), v.anchor.get()) else { return };
        let Some(view) = anchor.contentView().filter(|_| !v.shown.replace(true)) else { return };
        picker.showRelativeToRect_ofView_preferredEdge(view.bounds(), &view, NSRectEdge::MinY);
        #[cfg(feature = "self-test")]
        if let Some(delay) = rehearsing("--shown") {
            self.soon(sel!(closeMenu:), delay);
        }
    }

    /// Something was chosen: from here on, looks after its windows.
    fn follow(&self) {
        if !self.ivars().chosen.replace(true) {
            self.look();
        }
    }

    fn done(&self) {
        self.follow();
        if !self.ivars().done.replace(true) {
            self.soon(sel!(quit:), AT_LAST);
        }
    }

    /// Never quits while there is a window: AirDrop may still be sending.
    fn look(&self) {
        let v = self.ivars();
        let windows = NSApplication::sharedApplication(self.mtm()).windows();
        let anchor = v.anchor.get();
        if windows.iter().any(|w| w.isVisible() && Some(&w) != anchor) {
            v.alone.set(None);
            return self.soon(sel!(look:), LOOK_EVERY);
        }
        let alone = v.alone.get().unwrap_or_else(Instant::now);
        v.alone.set(Some(alone));
        if v.done.get() {
            self.give_back();
        }
        let enough = if v.done.get() { DONE } else { HANDED_OVER };
        if alone.elapsed().as_secs_f64() < enough {
            return self.soon(sel!(look:), LOOK_EVERY);
        }
        self.give_back();
        self.soon(sel!(quit:), LETTING_GO);
    }

    fn give_back(&self) {
        give_back(self.mtm(), self.ivars().behind.get().and_then(|b| b.as_deref()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contents_go_through_the_pipe_as_they_are() {
        let all = [
            Contents::Text("Caffè\n\0 e 🥐".into()),
            Contents::Text(String::new()),
            Contents::Link("https://example.com/a?b=c#d".into()),
            Contents::Files(vec!["/tmp/Relazione finale.pdf".into(), OsString::from_vec(vec![b'/', 0xE8]).into()]),
        ];
        for one in all {
            let mut pipe = Vec::new();
            one.write(&mut pipe).unwrap();
            // The pipe stays open after the end.
            pipe.push(b't');
            assert_eq!(Contents::read(&mut pipe.as_slice()).unwrap(), one);
        }
    }

    #[test]
    fn a_broken_pipe_shows_nothing() {
        let mut pipe = Vec::new();
        Contents::Files(vec!["/tmp/a".into(), "/tmp/b".into()]).write(&mut pipe).unwrap();
        for length in 0..pipe.len() {
            assert!(Contents::read(&mut &pipe[..length]).is_err(), "{length} bytes");
        }
        pipe[0] = b'?';
        assert!(Contents::read(&mut pipe.as_slice()).is_err());
    }

    #[test]
    fn links_are_addresses_and_files_are_files() {
        let kinds = |c: Contents| -> Vec<Option<bool>> {
            c.items().into_iter().map(|i| i.downcast::<NSURL>().ok().map(|u| u.isFileURL())).collect()
        };
        assert_eq!(kinds(Contents::Text("https://example.com is a link".into())), [None]);
        assert_eq!(kinds(Contents::Link("https://example.com".into())), [Some(false)]);
        assert_eq!(kinds(Contents::Files(vec!["/tmp/a b".into(), "/tmp/c".into()])), [Some(true); 2]);
    }
}
