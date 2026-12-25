//! Reading and writing the system pasteboard.

use crate::images;
use crate::queue::Promise;
use crate::strings::tr;
use copylatch_core::classify::{is_image, keeps_passwords};
use copylatch_core::{Capture, Representation, Settings, uti};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSAttributedStringAppKitDocumentFormats, NSPasteboard, NSPasteboardContentsOptions, NSPasteboardItem,
    NSPasteboardType, NSPasteboardWriting, NSWorkspace,
};
use objc2_foundation::{NSArray, NSAttributedString, NSData, NSString, NSURL};
use std::path::{Path, PathBuf};

/// Larger copies are left alone: they would only fill the disk. Several clips together
/// have the same limit.
pub const MAX_BYTES: usize = 100_000_000;
/// Chromium has none longer.
const MAX_ADDRESS: usize = 2 * 1024 * 1024;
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

fn marked(types: &[String]) -> bool {
    types.iter().any(|t| uti::PRIVATE.contains(&t.as_str()))
}

/// The address of the page that copied this, empty if no item offers one. It reads
/// nothing else. `None` when the copy has to stay private: the page is of an extension
/// that keeps passwords, or it may be, because the address does not come or is too long.
fn page(board: &NSPasteboard, types: &[String]) -> Option<Vec<u8>> {
    let mut first = Vec::new();
    if !types.iter().any(|t| t == uti::CHROMIUM_SOURCE) {
        return Some(first);
    }
    let source = NSString::from_str(uti::CHROMIUM_SOURCE);
    for item in board.pasteboardItems()?.iter().filter(|i| i.types().containsObject(&source)) {
        let page = item.dataForType(&source).filter(|d| d.length() <= MAX_ADDRESS)?.to_vec();
        if keeps_passwords(&page) {
            return None;
        }
        if first.is_empty() {
            first = page;
        }
    }
    Some(first)
}

/// Whether the user copied this, saved or not. Programs also use the pasteboard for
/// themselves, and some empty it by writing a text with nothing in it.
pub fn is_a_copy(board: &NSPasteboard, types: &[String]) -> bool {
    let offers = |t: &str| types.iter().any(|o| o == t);
    if marked(types) {
        return uti::PASSWORD.into_iter().any(offers);
    }
    let only_text = offers(uti::TEXT) && !uti::STORED.into_iter().any(|t| t != uti::TEXT && offers(t));
    // Asking takes time, and only here can it change the answer.
    !only_text
        || page(board, types).is_none()
        || board.dataForType(&NSString::from_str(uti::TEXT)).is_none_or(|d| !d.is_empty())
}

/// Why a copy is left alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skipped {
    /// It is private, of an app or of a kind the user does not want, or there is nothing.
    OnPurpose,
    TooLarge,
}

/// Reads the pasteboard, unless its contents are private, ignored or empty.
/// Types and page are checked first, so data already known as private is never even read.
pub fn read(board: &NSPasteboard, settings: &Settings, origin: Origin) -> Result<Capture, Skipped> {
    if origin.id.as_ref().is_some_and(|id| settings.ignored_apps.contains(id)) {
        return Err(Skipped::OnPurpose);
    }
    let count = board.changeCount();
    let all = types(board);
    if marked(&all) {
        return Err(Skipped::OnPurpose);
    }
    let source = page(board, &all).ok_or(Skipped::OnPurpose)?;
    // An app may add the marker right after the contents, as browsers do with the page:
    // a password must not get through because we were quicker. And something else may take
    // its place: those looks would be at that one.
    let still_ours = || {
        let all = types(board);
        !marked(&all) && page(board, &all).is_some() && board.changeCount() == count
    };
    let items = board.pasteboardItems().ok_or(Skipped::OnPurpose)?;
    let files = items.iter().filter(|i| i.types().iter().any(|t| t.to_string() == uti::FILE_URL)).count();
    // A single file is read anyway: it may be a screenshot, which is a picture.
    if files > 1 && !settings.save_files {
        return Err(Skipped::OnPurpose);
    }
    let origin = if all.iter().any(|t| t == REMOTE) {
        Origin { id: None, name: Some(tr().another_device.into()) }
    } else {
        origin
    };

    let mut capture = Capture { app_id: origin.id, app_name: origin.name, ..Default::default() };
    capture.reps.push(Representation { item: 0, uti: uti::CHROMIUM_SOURCE.into(), data: source });
    let mut total = 0;
    for (index, item) in items.iter().enumerate() {
        let types: Vec<String> = item.types().iter().map(|t| t.to_string()).collect();
        let offers = |t: &str| types.iter().any(|o| o == t);
        // One image format is enough, and asking for more makes apps render them.
        // The one that Finder adds to a file is its icon, not its contents.
        let icon = |t: &str| t == uti::TIFF && offers("com.apple.icns");
        let useful = |t: &&str| settings.save_images && files < 2 && !icon(t);
        let mut has_image = false;
        for t in uti::STORED.into_iter().filter(|t| offers(t) && (!is_image(t) || useful(t))) {
            if is_image(t) && has_image {
                continue;
            }
            let Some(data) = item.dataForType(&NSString::from_str(t)) else { continue };
            if total + data.length() > MAX_BYTES {
                // Only a copy that would have been saved is worth a word.
                return Err(if still_ours() { Skipped::TooLarge } else { Skipped::OnPurpose });
            }
            let data = data.to_vec();
            if is_image(t) {
                has_image = images::is_known(&data);
                if !has_image {
                    continue;
                }
            }
            total += data.len();
            capture.reps.push(Representation { item: index as u32, uti: t.into(), data });
        }
    }
    if !still_ours() {
        return Err(Skipped::OnPurpose);
    }
    (files == 0 || settings.save_files || capture.is_picture_file()).then_some(capture).ok_or(Skipped::OnPurpose)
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

/// The words of a clip that came with no plain text, from its formatted one.
pub fn unformatted(reps: Vec<Representation>) -> Option<String> {
    let capture = Capture { reps, ..Default::default() };
    capture.markup_text().or_else(|| {
        let rtf = NSData::with_bytes(&capture.first(uti::RTF)?.data);
        // SAFETY: nobody asks for the attributes of the document.
        let text =
            unsafe { NSAttributedString::initWithRTF_documentAttributes(NSAttributedString::alloc(), &rtf, None) };
        Some(text?.string().to_string())
    })
}

/// What is used of a clip. With `plain` only its text, if it has any.
fn wanted(reps: &[Representation], plain: bool) -> impl Iterator<Item = &Representation> {
    let has_text = reps.iter().any(|r| r.uti == uti::TEXT);
    reps.iter().filter(move |r| !(plain && has_text) || r.uti == uti::TEXT)
}

/// Replaces the pasteboard contents. False if macOS did not take the new ones.
pub fn write(board: &NSPasteboard, reps: &[Representation], plain: bool) -> bool {
    let mut items: Vec<(u32, Retained<NSPasteboardItem>)> = Vec::new();
    for r in wanted(reps, plain) {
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
    for r in wanted(reps, plain) {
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
    for r in wanted(reps, plain).filter(|r| r.item == nth) {
        item.setData_forType(&NSData::with_bytes(&r.data), &NSString::from_str(&r.uti));
    }
}
