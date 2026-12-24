//! Looks for the text in the pictures, so that they can be found by what they say.
//!
//! macOS reads it, on this Mac, with Vision. That takes a hundred MB and more, and what
//! Vision loads stays until the end: so it works in a process of its own, which is this
//! same program started with `FLAG`, reads one picture and ends.

use copylatch_core::Store;
use objc2::msg_send;
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSString};
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;

const FLAG: &str = "--read-text";
const VISION: &std::ffi::CStr = c"/System/Library/Frameworks/Vision.framework/Vision";
/// Seconds, then macOS ends the process. A picture takes less than one, but the first
/// after an update of macOS can take a minute: Vision prepares itself for this Mac.
const PATIENCE: u32 = 300;
/// How sure Vision has to be, from 0 to 1. What it sees in leaves and clouds is under it.
const LEAST_CONFIDENCE: f32 = 0.4;

// MARK: In the app

/// The text in the pictures of a clip, empty if there is none. Waits for the other
/// process, so not for the main thread. `None` if it could not look.
pub fn read(history: &Path, id: i64) -> Option<String> {
    let run = |me| Command::new(me).arg(FLAG).arg(history).arg(id.to_string()).output();
    let failed = match std::env::current_exe().and_then(run) {
        Ok(out) if out.status.success() => return Some(String::from_utf8_lossy(&out.stdout).trim().to_string()),
        Ok(out) => format!("{}, {}", out.status, String::from_utf8_lossy(&out.stderr).trim()),
        Err(e) => e.to_string(),
    };
    eprintln!("copylatch: cannot read the text of a picture: {failed}");
    None
}

// MARK: In the other process

/// Does the work, if this is the other process. Gives its exit code.
pub fn answer() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().collect();
    let [_, flag, history, id] = &args[..] else { return None };
    if flag != FLAG {
        return None;
    }
    match read_here(history, &id.to_string_lossy()) {
        Ok(text) => println!("{text}"),
        Err(e) => {
            eprintln!("{e}");
            return Some(1);
        }
    }
    Some(0)
}

fn read_here(history: &OsStr, id: &str) -> Result<String, String> {
    // SAFETY: only sets a timer, which nothing here uses.
    unsafe { libc::alarm(PATIENCE) };
    let id = id.parse().map_err(|_| "no such clip")?;
    let pictures = Store::pictures(Path::new(history), id).map_err(|e| e.to_string())?;
    // Now that the history is closed, whoever is using the Mac comes first.
    // SAFETY: plain calls with constants, on this very process.
    let vision = unsafe {
        libc::setpriority(libc::PRIO_DARWIN_PROCESS, 0, libc::PRIO_DARWIN_BG);
        libc::dlopen(VISION.as_ptr(), libc::RTLD_LAZY)
    };
    if vision.is_null() {
        return Err("no Vision".into());
    }
    let texts: Result<Vec<String>, String> = pictures.iter().map(|p| autoreleasepool(|_| look(p))).collect();
    Ok(texts?.join("\n"))
}

/// The lines of text in a picture, whatever their language.
fn look(picture: &[u8]) -> Result<String, String> {
    let class = |name| AnyClass::get(name).ok_or("Vision has changed");
    let (handler, request) = (class(c"VNImageRequestHandler")?, class(c"VNRecognizeTextRequest")?);
    let data = NSData::with_bytes(picture);
    let options = NSDictionary::<NSString, AnyObject>::new();
    // SAFETY: documented classes and methods, with the types of their headers.
    unsafe {
        let handler: Allocated<AnyObject> = msg_send![handler, alloc];
        let handler: Option<Retained<AnyObject>> = msg_send![handler, initWithData: &*data, options: &*options];
        let request: Retained<AnyObject> = msg_send![request, new];
        let _: () = msg_send![&*request, setUsesLanguageCorrection: true];
        let _: () = msg_send![&*request, setAutomaticallyDetectsLanguage: true];
        let requests = NSArray::from_slice(&[&*request]);
        let done: Result<(), Retained<NSError>> =
            msg_send![&*handler.ok_or("not a picture")?, performRequests: &*requests, error: _];
        done.map_err(|e| e.localizedDescription().to_string())?;
        let found: Option<Retained<NSArray<AnyObject>>> = msg_send![&*request, results];
        let lines = found.iter().flat_map(|f| f.iter()).filter_map(|line| {
            let best: Retained<NSArray<AnyObject>> = msg_send![&*line, topCandidates: 1usize];
            let best = best.firstObject()?;
            let sure: f32 = msg_send![&*best, confidence];
            let text: Retained<NSString> = msg_send![&*best, string];
            (sure >= LEAST_CONFIDENCE).then(|| text.to_string())
        });
        Ok(lines.collect::<Vec<_>>().join("\n"))
    }
}
