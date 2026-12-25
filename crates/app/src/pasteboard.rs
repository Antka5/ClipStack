//! Reading and writing the system pasteboard.

use crate::queue::Promise;
use copylatch_core::classify::is_image;
use copylatch_core::{Capture, Representation, uti};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSAttributedStringAppKitDocumentFormats, NSPasteboard, NSPasteboardContentsOptions, NSPasteboardItem,
    NSPasteboardType, NSPasteboardWriting, NSWorkspace,
};
use objc2_foundation::{NSArray, NSAttributedString, NSData, NSString, NSURL};
use std::borrow::Cow;
use std::path::{Path, PathBuf};

/// Larger copies are left alone: they would only fill the disk. Several clips together
/// have the same limit.
pub const MAX_BYTES: usize = 100_000_000;
/// Chromium has none longer.
pub const MAX_ADDRESS: usize = 2 * 1024 * 1024;
/// Set by macOS on content that arrived from another Apple device.
const REMOTE: &str = "com.apple.is-remote-clipboard";
/// Set on what is there only for a moment, so that no history keeps it.
const TRANSIENT: &str = "org.nspasteboard.TransientType";

/// Where a copy came from.
#[derive(Clone, Debug, Default)]
pub struct Origin {
    pub id: Option<String>,
    pub name: Option<String>,
}

impl Origin {
    /// The app in front is the one the user just copied from.
    pub fn frontmost() -> Origin {
        match NSWorkspace::sharedWorkspace().frontmostApplication() {
            Some(a) => Origin {
                id: a.bundleIdentifier().map(|s| s.to_string()),
                name: a.localizedName().map(|s| s.to_string()),
            },
            None => Origin::default(),
        }
    }
}

/// What the pasteboard offers, in every item.
pub fn types(board: &NSPasteboard) -> Vec<String> {
    board.types().map(|all| all.iter().map(|t| t.to_string()).collect()).unwrap_or_default()
}

/// Whether a marker says to leave it alone.
pub fn marked(types: &[String]) -> bool {
    types.iter().any(|t| uti::PRIVATE.contains(&t.as_str()))
}

/// Whether the user copied this, saved or not. Programs also use the pasteboard for
/// themselves, and some empty it by writing a text with nothing in it: with only a text
/// nobody knows without reading it, which takes time.
pub fn is_a_copy(types: &[String]) -> Option<bool> {
    let offers = |t: &str| types.iter().any(|o| o == t);
    if marked(types) {
        return Some(uti::PASSWORD.into_iter().any(offers));
    }
    let only_text = offers(uti::TEXT) && !uti::STORED.into_iter().any(|t| t != uti::TEXT && offers(t));
    (!only_text).then_some(true)
}

/// Screenshot tools delete their files after a while. Apps look at the file
/// first, so one that is gone would hide the picture, which is still here.
pub fn without_lost_file(reps: Vec<Representation>) -> Vec<Representation> {
    let mut capture = Capture { reps, ..Default::default() };
    // Checking that a file exists needs no permission, unlike opening it.
    if capture.is_picture_file() && capture.files().iter().any(|f| !Path::new(f).exists()) {
        capture.reps.retain(|r| is_image(&r.uti));
    }
    capture.reps
}

/// Where the copied files are now. Finder may give a number instead of a path, which
/// also finds a file that was moved.
pub fn files(reps: &[Representation]) -> Vec<PathBuf> {
    let urls = reps.iter().filter(|r| r.uti == uti::FILE_URL).filter_map(|r| std::str::from_utf8(&r.data).ok());
    let path = |u: &str| NSURL::URLWithString(&NSString::from_str(u))?.to_file_path();
    urls.filter_map(path).collect()
}

/// Another device had it on its pasteboard.
pub fn is_remote(types: &[String]) -> bool {
    types.iter().any(|t| t == REMOTE)
}

/// The words of a clip that came with no plain text, from its formatted one.
pub fn unformatted(reps: &[Representation]) -> Option<String> {
    let formatted = reps.iter().filter(|r| [uti::HTML, uti::RTF].contains(&r.uti.as_str())).cloned().collect();
    let capture = Capture { reps: formatted, ..Default::default() };
    capture.markup_text().or_else(|| {
        let rtf = NSData::with_bytes(&capture.first(uti::RTF)?.data);
        // SAFETY: nobody asks for the attributes of the document.
        let text =
            unsafe { NSAttributedString::initWithRTF_documentAttributes(NSAttributedString::alloc(), &rtf, None) };
        Some(text?.string().to_string())
    })
}

/// What is used of a clip. With `plain` only its text, if it has any, also when that is
/// only inside the formatted one.
fn wanted(reps: &[Representation], plain: bool) -> Cow<'_, [Representation]> {
    if !plain {
        return Cow::Borrowed(reps);
    }
    let texts: Vec<_> = reps.iter().filter(|r| r.uti == uti::TEXT).cloned().collect();
    if !texts.is_empty() {
        return Cow::Owned(texts);
    }
    // The words around a picture or a file are not what was copied.
    if reps.iter().any(|r| r.uti == uti::FILE_URL || is_image(&r.uti)) {
        return Cow::Borrowed(reps);
    }
    match unformatted(reps).filter(|t| !t.is_empty()) {
        Some(text) => Cow::Owned(vec![Representation { item: 0, uti: uti::TEXT.into(), data: text.into_bytes() }]),
        None => Cow::Borrowed(reps),
    }
}

/// Replaces the pasteboard contents. False if macOS did not take the new ones.
pub fn write(board: &NSPasteboard, reps: &[Representation], plain: bool) -> bool {
    let mut items: Vec<(u32, Retained<NSPasteboardItem>)> = Vec::new();
    for r in wanted(reps, plain).iter() {
        if items.last().is_none_or(|(n, _)| *n != r.item) {
            items.push((r.item, NSPasteboardItem::new()));
        }
        if let Some((_, item)) = items.last() {
            item.setData_forType(&NSData::with_bytes(&r.data), &NSString::from_str(&r.uti));
        }
    }
    board.clearContents();
    put(board, items.into_iter().map(|(_, i)| i))
}

fn put(board: &NSPasteboard, items: impl Iterator<Item = Retained<NSPasteboardItem>>) -> bool {
    #[cfg(feature = "self-test")]
    if crate::selftest::refuses() {
        return false;
    }
    let objects: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> =
        items.map(ProtocolObject::from_retained).collect();
    board.writeObjects(&NSArray::from_retained_slice(&objects))
}

/// The same, but it only says what there is. Who wants it has to ask, and gets it from
/// the promise that `make` gives for each item. They have to live as long as the contents.
/// None if macOS did not take them.
pub fn promise(
    board: &NSPasteboard,
    reps: &[Representation],
    plain: bool,
    make: impl Fn(u32) -> Retained<Promise>,
) -> Option<(isize, Vec<Retained<Promise>>)> {
    let mut items: Vec<(u32, Vec<Retained<NSPasteboardType>>)> = Vec::new();
    for r in wanted(reps, plain).iter() {
        let kind = NSString::from_str(&r.uti);
        match items.last_mut() {
            Some((n, kinds)) if *n == r.item => kinds.push(kind),
            _ => items.push((r.item, vec![kind])),
        }
    }
    let (items, promises): (Vec<_>, Vec<_>) = items
        .into_iter()
        .map(|(n, kinds)| {
            let (item, promise) = (NSPasteboardItem::new(), make(n));
            item.setDataProvider_forTypes(ProtocolObject::from_ref(&*promise), &NSArray::from_retained_slice(&kinds));
            item.setData_forType(&NSData::new(), &NSString::from_str(TRANSIENT));
            (item, promise)
        })
        .unzip();
    // Another device that asked for it would not be pasting.
    board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
    put(board, items.into_iter()).then(|| (board.changeCount(), promises))
}

/// Keeps the promise made for an item.
pub fn fill(item: &NSPasteboardItem, reps: &[Representation], plain: bool, nth: u32) {
    for r in wanted(reps, plain).iter().filter(|r| r.item == nth) {
        item.setData_forType(&NSData::with_bytes(&r.data), &NSString::from_str(&r.uti));
    }
}
