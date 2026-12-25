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

/// Set on a password. Other histories leave it alone, and so do we.
const CONCEALED: &str = "org.nspasteboard.ConcealedType";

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

/// Whether a browser says which page it comes from.
pub fn has_page(types: &[String]) -> bool {
    types.iter().any(|t| t == uti::CHROMIUM_SOURCE)
}

/// The words of an item that came with no plain text, from its formatted one.
fn unformatted(item: &[&Representation]) -> Option<String> {
    let formatted = item.iter().filter(|r| [uti::HTML, uti::RTF].contains(&r.uti.as_str()));
    let capture = Capture { reps: formatted.map(|r| (*r).clone()).collect(), ..Default::default() };
    capture.markup_text().or_else(|| {
        let rtf = NSData::with_bytes(&capture.first(uti::RTF)?.data);
        // SAFETY: nobody asks for the attributes of the document.
        let text =
            unsafe { NSAttributedString::initWithRTF_documentAttributes(NSAttributedString::alloc(), &rtf, None) };
        Some(text?.string().to_string())
    })
}

/// The plain text of each item that has one, also when it is only inside the formatted
/// one. The words around a picture or a file are not what was copied.
pub fn texts(reps: &[Representation]) -> Vec<(u32, String)> {
    let text = |item: &[Representation]| {
        let all: Vec<&Representation> = item.iter().collect();
        let plain = all.iter().find(|r| r.uti == uti::TEXT).map(|r| String::from_utf8_lossy(&r.data).into_owned());
        let other = || all.iter().any(|r| r.uti == uti::FILE_URL || is_image(&r.uti));
        Some((item[0].item, plain.or_else(|| if other() { None } else { unformatted(&all) })?))
    };
    reps.chunk_by(|a, b| a.item == b.item).filter_map(text).collect()
}

/// The same, one under the other.
pub fn plain_text(reps: &[Representation]) -> String {
    texts(reps).into_iter().map(|(_, text)| text).collect::<Vec<_>>().join("\n")
}

/// What is used of a clip. With `plain` only its texts, if there are any. A file or a
/// picture without one would be lost, so then everything stays.
fn wanted(reps: &[Representation], plain: bool) -> Cow<'_, [Representation]> {
    if !plain {
        return Cow::Borrowed(reps);
    }
    let texts = texts(reps);
    let mut others = reps.iter().filter(|r| r.uti == uti::FILE_URL || is_image(&r.uti));
    if others.any(|r| texts.iter().all(|(item, _)| *item != r.item)) {
        return Cow::Borrowed(reps);
    }
    if texts.iter().all(|(_, text)| text.is_empty()) {
        return Cow::Borrowed(reps);
    }
    let text = |(item, text): (u32, String)| Representation { item, uti: uti::TEXT.into(), data: text.into_bytes() };
    Cow::Owned(texts.into_iter().map(text).collect())
}

/// Replaces the pasteboard contents. False if macOS did not take the new ones. What is
/// `secret` stays on this Mac, with a marker for the other histories.
pub fn write(board: &NSPasteboard, reps: &[Representation], plain: bool, secret: bool) -> bool {
    let mut items: Vec<(u32, Retained<NSPasteboardItem>)> = Vec::new();
    for r in wanted(reps, plain).iter() {
        if items.last().is_none_or(|(n, _)| *n != r.item) {
            items.push((r.item, NSPasteboardItem::new()));
        }
        if let Some((_, item)) = items.last() {
            item.setData_forType(&NSData::with_bytes(&r.data), &NSString::from_str(&r.uti));
        }
    }
    if secret {
        board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
        items.iter().for_each(|(_, i)| _ = i.setData_forType(&NSData::new(), &NSString::from_str(CONCEALED)));
    } else {
        board.clearContents();
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_item_gives_its_own_plain_text() {
        let rep = |item, uti: &str, data: &[u8]| Representation { item, uti: uti.into(), data: data.into() };
        let plain = |reps: &[Representation]| -> Vec<(u32, String, String)> {
            let text = |r: &Representation| String::from_utf8_lossy(&r.data).into_owned();
            wanted(reps, true).iter().map(|r| (r.item, r.uti.clone(), text(r))).collect()
        };
        let text = |item, text: &str| (item, uti::TEXT.to_string(), text.to_string());
        let (html, rtf) = (rep(0, uti::HTML, b"<b>uno</b>"), rep(1, uti::RTF, br"{\rtf1\ansi {\b due}}"));
        let both = [rep(2, uti::TEXT, b"tre"), rep(2, uti::HTML, b"<i>tre</i>")];
        let all = [&[html.clone(), rtf.clone()][..], &both].concat();
        assert_eq!(plain(&all[..2]), [text(0, "uno"), text(1, "due")]);
        assert_eq!((plain_text(&all[..1]), plain_text(&all[1..2])), ("uno".into(), "due".into()));
        assert_eq!(plain_text(&all), "uno\ndue\ntre");
        assert_eq!(plain(&all), [text(0, "uno"), text(1, "due"), text(2, "tre")]);
        // The page around a picture is not a text that was copied.
        let picture = [html, rep(0, uti::PNG, b"png")];
        assert_eq!(*wanted(&picture, true), picture);
        assert_eq!(wanted(&all, false).len(), 4);
        // Nor is a file lost for the text next to it, unless it has one of its own.
        let file = [rep(0, uti::FILE_URL, b"file:///uno.txt"), rep(1, uti::HTML, b"<b>due</b>")];
        assert_eq!(*wanted(&file, true), file);
        let image = [rep(0, uti::PNG, b"png"), rep(1, uti::TEXT, b"due")];
        assert_eq!(*wanted(&image, true), image);
        let named = [&[file[0].clone(), rep(0, uti::TEXT, b"uno.txt")][..], &file[1..]].concat();
        assert_eq!(plain(&named), [text(0, "uno.txt"), text(1, "due")]);
    }
}
