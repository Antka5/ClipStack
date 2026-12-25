//! Reads the text inside images, with the text recognition of macOS.
//!
//! It takes more than 100 MB and does not give them all back, so it happens in another
//! process: this same program, called with an argument nobody else uses. It gets one
//! image, writes the text and ends. The app itself never uses that framework.
//!
//! There is no list of what to do in memory: the history knows which images have not
//! been read. Those just copied are read at once, the others while nobody uses the Mac.

use crate::app::app;
use crate::images::{self, CgImage};
use crate::system;
use copylatch_core::reading::{self, Area, Line, Piece};
use objc2::msg_send;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSProcessInfo, NSRect, NSString};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

pub const ARGUMENT: &str = "--read-image";

/// Seconds after which macOS ends a reading that never does. The first one
/// prepares the model and has taken 37 on a fast Mac: nothing waits for it, but cutting
/// it short would make it start over every time.
const LONGEST: u32 = 600;
/// More text than an image can hold, in bytes.
const MOST_TEXT: u64 = 1_000_000;
/// Pixels to look at, more than the largest screens have. Beyond, the image is made
/// smaller first.
const MOST_PIXELS: f64 = 24_000_000.0;

/// Seconds without keys or mouse after which nobody is using the Mac.
const IDLE: f64 = 60.0;
const SECOND: i64 = 1000;
/// Between an old image and the next.
const PAUSE: i64 = 5 * SECOND;
/// After a failure, which may come from the Mac and not from the image.
const REST: i64 = 10 * 60 * SECOND;

type Answer = (i64, Result<String, String>);

pub struct Reader {
    answers: (Sender<Answer>, Receiver<Answer>),
    /// One image at a time.
    busy: Cell<bool>,
    /// Just copied. After a restart they are like all the others.
    fresh: RefCell<VecDeque<i64>>,
    /// Whether there may be others to read.
    others: Cell<bool>,
    /// The others wait until then.
    not_before: Cell<i64>,
    /// Self-tests read only when they say so, or the work would disturb the others.
    #[cfg(feature = "self-test")]
    held: Cell<bool>,
}

extern "C" fn answers_ready(_: *mut c_void) {
    app().reader().receive();
}

impl Reader {
    pub fn new() -> Reader {
        Reader {
            answers: channel(),
            busy: Cell::new(false),
            fresh: RefCell::default(),
            others: Cell::new(true),
            // Leaves the Mac alone while it starts up.
            not_before: Cell::new(system::now() + 60 * SECOND),
            #[cfg(feature = "self-test")]
            held: Cell::new(true),
        }
    }

    fn wanted(&self) -> bool {
        #[cfg(feature = "self-test")]
        if self.held.get() && !app().live() {
            return false;
        }
        app().settings().read_images
    }

    /// An image has just been stored.
    pub fn copied(&self, id: i64) {
        if self.wanted() {
            self.fresh.borrow_mut().push_back(id);
            self.read_fresh();
        }
    }

    /// The user turned this on or off. What was already read stays.
    pub fn switched(&self) {
        self.fresh.borrow_mut().clear();
        self.others.set(true);
    }

    /// Images have come that nobody copied.
    pub fn look_again(&self) {
        self.others.set(true);
    }

    /// Called all the time: must cost nothing when there is nothing to do.
    pub fn read_others_if_idle(&self) {
        let ready = self.others.get() && !self.busy.get() && system::now() >= self.not_before.get();
        if ready && system::idle_seconds() >= IDLE && !NSProcessInfo::processInfo().isLowPowerModeEnabled() {
            self.read_others();
        }
    }

    /// Reads one of the images that were there before.
    pub fn read_others(&self) {
        if self.busy.get() || !self.wanted() {
            return;
        }
        match app().store().unread_image() {
            Ok(Some(id)) => self.read(id),
            Ok(None) => self.others.set(false),
            Err(e) => {
                eprintln!("copylatch: cannot look for images to read: {e}");
                self.others.set(false);
            }
        }
    }

    fn read_fresh(&self) {
        while !self.busy.get() {
            let Some(id) = self.fresh.borrow_mut().pop_front() else { return };
            // Copied again, it has nothing new to say.
            if !app().store().is_read(id).unwrap_or(true) {
                self.read(id);
            }
        }
    }

    fn read(&self, id: i64) {
        let images = match app().store().images(id) {
            Ok(all) => all,
            Err(e) => return eprintln!("copylatch: cannot read a clip: {e}"),
        };
        self.busy.set(true);
        let send = self.answers.0.clone();
        std::thread::spawn(move || {
            let texts: Result<Vec<String>, String> = images.into_iter().map(ask).collect();
            let texts = texts.map(|t| t.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n"));
            let _ = send.send((id, texts));
            system::trim_memory();
            system::on_main(answers_ready);
        });
    }

    fn receive(&self) {
        while let Ok((id, found)) = self.answers.1.try_recv() {
            self.busy.set(false);
            self.not_before.set(system::now() + if found.is_ok() { PAUSE } else { REST });
            // Turned off in the meantime: it is as if it had not started.
            if !self.wanted() {
                continue;
            }
            if let Err(why) = &found {
                eprintln!("copylatch: cannot read an image: {why}");
                // It gets other chances, when nobody uses the Mac.
                self.others.set(true);
            }
            let text = found.as_deref().ok();
            if let Err(e) = app().store().set_image_text(id, text) {
                eprintln!("copylatch: cannot keep the text of an image: {e}");
                self.others.set(false);
            } else if text.is_some_and(|t| !t.is_empty()) {
                app().with_panel(|p| p.text_found(id));
            }
        }
        self.read_fresh();
    }

    #[cfg(feature = "self-test")]
    pub fn hold(&self, held: bool) {
        self.held.set(held);
    }

    #[cfg(feature = "self-test")]
    pub fn is_busy(&self) -> bool {
        self.busy.get()
    }
}

// MARK: Off the main thread

/// Has another process read an image and waits for the answer. The image goes through a
/// pipe: it is never in a file, where others could find it.
fn ask(image: Vec<u8>) -> Result<String, String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = Command::new(program)
        .arg(ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let (input, output) = (child.stdin.take(), child.stdout.take());
    let (Some(mut input), Some(output)) = (input, output) else { return Err("no pipes".into()) };
    let sent = input.write_all(&(image.len() as u64).to_le_bytes()).and_then(|()| input.write_all(&image));
    // It may take a while, and the other process has its own copy now.
    drop(image);
    let mut text = Vec::new();
    let read = output.take(MOST_TEXT).read_to_end(&mut text);
    // Open until now, because the other process ends with it: if the app quits, or is
    // killed, the reading does not go on without it.
    drop(input);
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(status.to_string());
    }
    sent.and(read).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

// MARK: In the other process

/// All that the other process does: an image comes in, its text goes out.
pub fn read_and_exit() -> ! {
    // SAFETY: plain C calls about this very process. Closing files is left to macOS.
    let (mut input, mut output) = unsafe {
        // In the background: slow cores, and everything else goes first.
        libc::setpriority(libc::PRIO_DARWIN_PROCESS, 0, libc::PRIO_DARWIN_BG);
        libc::alarm(LONGEST);
        (File::from_raw_fd(0), File::from_raw_fd(1))
    };
    let mut length = [0; 8];
    let mut image = Vec::new();
    let whole = input.read_exact(&mut length).is_ok() && {
        let length = u64::from_le_bytes(length);
        (&input).take(length).read_to_end(&mut image).is_ok_and(|n| n as u64 == length)
    };
    if !whole {
        exit(1);
    }
    std::thread::spawn(move || {
        // Nothing else ever comes: this returns when the app is no longer there.
        let _ = input.read(&mut [0]);
        exit(1);
    });
    let done = match recognize(&image) {
        Ok(text) => output.write_all(text.as_bytes()).is_ok(),
        Err(why) => {
            eprintln!("copylatch: {why}");
            false
        }
    };
    exit(i32::from(!done))
}

/// Right away, without the farewells of the frameworks.
fn exit(code: i32) -> ! {
    // SAFETY: ends this process.
    unsafe { libc::_exit(code) }
}

/// The text in an image. Empty for one without text, and for one that is damaged: it
/// will not get better.
fn recognize(image: &[u8]) -> Result<String, String> {
    autoreleasepool(|_| {
        images::with_pixels(image, MOST_PIXELS, |image, (width, height)| {
            let parts = reading::pieces(width, height);
            let whole = Area { left: 0.0, top: 0.0, right: f64::from(width), bottom: f64::from(height) };
            let areas: Vec<Area> = [whole].into_iter().chain(parts.iter().map(|p| p.area)).collect();
            let mut found = lines(image, whole, &areas)?.into_iter();
            let all = found.next().unwrap_or_default();
            let parts: Vec<(Piece, Vec<Line>)> = parts.into_iter().zip(found).collect();
            let lines = reading::merge(all, parts);
            // A mark on a picture is not a text.
            let texts = lines.iter().map(|l| l.text.trim()).filter(|t| t.contains(char::is_alphanumeric));
            Ok(texts.collect::<Vec<_>>().join("\n"))
        })
        .unwrap_or(Ok(String::new()))
    })
}

/// What Vision reads in each area of an image.
fn lines(image: *const CgImage, whole: Area, areas: &[Area]) -> Result<Vec<Vec<Line>>, String> {
    // Not linked, so that the app never asks for it.
    // SAFETY: a framework that comes with macOS.
    let loaded = unsafe {
        libc::dlopen(c"/System/Library/Frameworks/Vision.framework/Vision".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL)
    };
    let request = AnyClass::get(c"VNRecognizeTextRequest");
    let handler = AnyClass::get(c"VNImageRequestHandler");
    let (false, Some(request), Some(handler)) = (loaded.is_null(), request, handler) else {
        return Err("no text recognition".into());
    };
    // SAFETY: the documented methods of these classes, there since macOS 13.
    unsafe {
        let requests: Vec<Retained<AnyObject>> = areas
            .iter()
            .map(|a| {
                const ACCURATE: isize = 0;
                let r: Retained<AnyObject> = msg_send![request, new];
                let _: () = msg_send![&*r, setRecognitionLevel: ACCURATE];
                let _: () = msg_send![&*r, setAutomaticallyDetectsLanguage: true];
                let _: () = msg_send![&*r, setRegionOfInterest: within(a, &whole)];
                r
            })
            .collect();
        let options: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
        let handler: Retained<AnyObject> =
            msg_send![msg_send![handler, alloc], initWithCGImage: image, options: &*options];
        let done: Result<(), Retained<NSError>> =
            msg_send![&*handler, performRequests: &*NSArray::from_retained_slice(&requests), error: _];
        done.map_err(|e| e.localizedDescription().to_string())?;
        Ok(requests.iter().zip(areas).map(|(r, area)| results(r, area)).collect())
    }
}

/// # Safety
/// `request` must be a text request that was performed.
unsafe fn results(request: &AnyObject, area: &Area) -> Vec<Line> {
    // SAFETY: the documented types of the results of a text request.
    unsafe {
        let found: Option<Retained<NSArray<AnyObject>>> = msg_send![request, results];
        let line = |o: Retained<AnyObject>| {
            let best: Retained<NSArray<AnyObject>> = msg_send![&*o, topCandidates: 1usize];
            let text: Retained<NSString> = msg_send![&*best.firstObject()?, string];
            // From 0 to 1, starting at the bottom left of the area.
            let place: NSRect = msg_send![&*o, boundingBox];
            let (left, top) = (area.left + place.min().x * area.width(), area.bottom - place.max().y * area.height());
            let (width, height) = (place.size.width * area.width(), place.size.height * area.height());
            Some(Line { text: text.to_string(), area: Area { left, top, right: left + width, bottom: top + height } })
        };
        found.map(|f| f.iter().filter_map(line).collect()).unwrap_or_default()
    }
}

/// Where an area is, the way Vision wants it.
fn within(a: &Area, whole: &Area) -> NSRect {
    let (width, height) = (whole.width(), whole.height());
    crate::views::rect(a.left / width, 1.0 - a.bottom / height, a.width() / width, a.height() / height)
}
