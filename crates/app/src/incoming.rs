//! Reads what was just copied, on a thread of its own.
//!
//! Many apps only promise what is copied and hand it over when asked. One that is busy
//! keeps whoever asks waiting, up to two minutes. And what `NSPasteboard` has read stays in
//! our memory for as long as it is on the pasteboard. So the contents are asked to the
//! Pasteboard Manager, which is older and lies under it: what it gives is only ours.

use crate::pasteboard::{MAX_ADDRESS, MAX_BYTES, Origin, marked};
use crate::{images, system};
use copylatch_core::classify::{is_image, keeps_passwords};
use copylatch_core::store::Thumbnail;
use copylatch_core::{Capture, Kind, Representation, uti};
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::{NSPasteboard, NSPasteboardNameGeneral};
use objc2_foundation::{NSArray, NSData, NSString};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// Pixels per side of the pictures shown in the list, enough for Retina.
const THUMBNAIL_PIXELS: u32 = 128;
/// Smaller blocks of memory are used again soon enough.
const LARGE: usize = 1_000_000;

/// The same text in other two forms, which older apps give without the usual one. macOS
/// also makes them from RTF.
const UTF16: [&str; 2] = ["public.utf16-external-plain-text", "public.utf16-plain-text"];

type Ref = *mut c_void;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn PasteboardCreate(name: *const NSString, out: *mut Ref) -> i32;
    fn PasteboardSynchronize(board: Ref) -> u32;
    fn PasteboardGetItemCount(board: Ref, out: *mut usize) -> i32;
    fn PasteboardGetItemIdentifier(board: Ref, index: isize, out: *mut Ref) -> i32;
    fn PasteboardCopyItemFlavors(board: Ref, item: Ref, out: *mut *mut NSArray<NSString>) -> i32;
    fn PasteboardGetItemFlavorFlags(board: Ref, item: Ref, kind: *const NSString, out: *mut u32) -> i32;
    fn PasteboardCopyItemFlavorData(board: Ref, item: Ref, kind: *const NSString, out: *mut *mut NSData) -> i32;
    fn CFRelease(object: Ref);
}

/// How far a reading has got, for the main thread.
#[derive(Clone, Default)]
pub struct Progress(Arc<AtomicU8>);

impl Progress {
    /// The page is known, so what is missing is not a password as far as anybody can tell.
    const PUBLIC: u8 = 1;
    /// Nothing more is asked to the other app.
    const READ: u8 = 2;

    fn reach(&self, step: u8) {
        self.0.store(step, Relaxed);
    }

    /// Still waiting for the other app.
    pub fn waits(&self) -> bool {
        self.0.load(Relaxed) < Progress::READ
    }

    /// The same, for something that may be told to the user.
    pub fn waits_for_contents(&self) -> bool {
        self.0.load(Relaxed) == Progress::PUBLIC
    }
}

/// What the main thread knows of a copy, without having read it.
pub struct Request {
    /// The name of the pasteboard.
    pub board: String,
    /// Its change count for this copy.
    pub count: isize,
    pub origin: Origin,
    pub pictures: bool,
    pub files: bool,
    pub progress: Progress,
}

/// A copy ready to be stored.
pub struct Copy {
    pub capture: Capture,
    pub kind: Kind,
    pub thumb: Option<Thumbnail>,
    /// The items that came with the address of their page. A browser may write it last.
    pub paged: Vec<usize>,
}

impl Copy {
    /// Frees it, and gives the memory back to macOS.
    pub fn free(self) {
        let large: Vec<usize> = self.capture.reps.iter().map(|r| r.data.len()).filter(|n| *n >= LARGE).collect();
        drop(self);
        large.into_iter().for_each(system::give_back);
    }
}

/// What the other app gives of a format.
enum Data {
    Bytes(Vec<u8>),
    TooLarge,
    Missing,
}

/// What a thread says of the copy with this change count.
pub type Reply = (isize, Answer);

pub enum Answer {
    Copy(Box<Copy>),
    /// It is private, of a kind the user does not want, or something else took its place.
    OnPurpose,
    TooLarge,
    /// There was nothing to store. The app may not have given what it had promised.
    Nothing,
    /// To `ask`.
    IsACopy(bool),
}

/// Whether the user copied a text, or a program has emptied the pasteboard by writing one
/// with nothing in it. When something else has taken its place nobody knows any more: then
/// the answer is no, because the next copy may be the one that was not to be saved.
pub fn ask(r: &Request) -> Answer {
    Answer::IsACopy(autoreleasepool(|_| {
        let Some(board) = Board::of(&NSString::from_str(&r.board), r.count) else { return false };
        let Some(items) = board.items() else { return false };
        let is = if items.iter().any(Item::is_private) {
            items.iter().any(Item::is_password)
        } else {
            board.page(&items).is_none()
                || items.iter().any(|i| !matches!(board.data(i, uti::TEXT, MAX_BYTES), Data::Bytes(d) if d.is_empty()))
        };
        // A program may say only now that it is there for a moment.
        let Some(items) = board.look_again() else { return false };
        let is = if items.iter().any(Item::is_private) { items.iter().any(Item::is_password) } else { is };
        is && board.is_the_same()
    }))
}

/// Reads a copy and makes it ready. The page is checked first, so what is already known as
/// private is never even read.
pub fn read(r: &Request) -> Answer {
    let read = autoreleasepool(|_| contents(r));
    r.progress.reach(Progress::READ);
    #[cfg(feature = "self-test")]
    crate::selftest::hold_back(r.count);
    let (capture, paged) = match read {
        Ok(read) => read,
        Err(why) => return why,
    };
    let Some((capture, kind)) = capture.normalize() else { return Answer::Nothing };
    let copy = if kind == Kind::Image { prepare(capture, paged) } else { Copy { capture, kind, thumb: None, paged } };
    Answer::Copy(Box::new(copy))
}

/// The copy, and the items that came with the address of their page.
fn contents(r: &Request) -> Result<(Capture, Vec<usize>), Answer> {
    let board = Board::of(&NSString::from_str(&r.board), r.count).ok_or(Answer::OnPurpose)?;
    let items = board.items().ok_or(Answer::OnPurpose)?;
    if items.iter().any(Item::is_private) {
        return Err(Answer::OnPurpose);
    }
    let source = board.page(&items).ok_or(Answer::OnPurpose)?;
    let files = items.iter().filter(|i| i.offers(uti::FILE_URL)).count();
    // A single file is read anyway: it may be a screenshot, which is a picture.
    if files > 1 && !r.files {
        return Err(Answer::OnPurpose);
    }
    r.progress.reach(Progress::PUBLIC);

    let mut capture = Capture { app_id: r.origin.id.clone(), app_name: r.origin.name.clone(), ..Default::default() };
    capture.reps.push(Representation { item: 0, uti: uti::CHROMIUM_SOURCE.into(), data: source });
    let mut total = 0;
    for (index, item) in items.iter().enumerate() {
        // One image format is enough, and asking for more makes apps render them.
        // The one that Finder adds to a file is its icon, not its contents.
        let icon = |t: &str| t == uti::TIFF && item.offers("com.apple.icns");
        let useful = |t: &&str| r.pictures && files < 2 && !icon(t);
        let mut has_image = false;
        for t in uti::STORED.into_iter().filter(|t| item.offers(t) && (!is_image(t) || useful(t))) {
            if is_image(t) && has_image {
                continue;
            }
            let data = match board.data(item, t, MAX_BYTES - total) {
                Data::Bytes(data) => data,
                Data::Missing => continue,
                Data::TooLarge => {
                    capture.reps.into_iter().for_each(|r| free(r.data));
                    // Only a copy that would have been saved is worth a word.
                    return Err(if board.still_public().is_some() { Answer::TooLarge } else { Answer::OnPurpose });
                }
            };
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
    // An app may add the marker right after the contents, as browsers do with the page: a
    // password must not get through because we were quicker.
    let (page, paged) = board.still_public().ok_or(Answer::OnPurpose)?;
    if !(files == 0 || r.files || capture.is_picture_file()) {
        return Err(Answer::OnPurpose);
    }
    if !paged.is_empty() {
        capture.reps[0].data = page;
    }
    Ok((capture, paged))
}

/// Which items offer the address of their page.
fn paged(items: &[Item]) -> Vec<usize> {
    let offers = |(n, i): (usize, &Item)| i.offers(uti::CHROMIUM_SOURCE).then_some(n);
    items.iter().enumerate().filter_map(offers).collect()
}

/// The same, now. It only looks at the names of the formats, so no app is kept waiting.
/// `None` if another copy has come, or if macOS cannot say it.
pub fn paged_now(board: &NSPasteboard, count: isize) -> Option<Vec<usize>> {
    let board = Board::of(&board.name(), count)?;
    let items = board.items()?;
    board.is_the_same().then(|| paged(&items))
}

pub fn free(data: Vec<u8>) {
    let size = data.len();
    drop(data);
    if size >= LARGE {
        system::give_back(size);
    }
}

/// Converts to PNG when needed and makes the thumbnail.
pub fn prepare(mut capture: Capture, paged: Vec<usize>) -> Copy {
    for r in capture.reps.iter_mut().filter(|r| r.uti == uti::TIFF) {
        if let Some(png) = images::to_png(&r.data) {
            r.uti = uti::PNG.into();
            free(std::mem::replace(&mut r.data, png));
        }
    }
    let thumb = capture.image().and_then(|r| images::scaled(&r.data, THUMBNAIL_PIXELS)).map(|s| Thumbnail {
        png: s.png,
        width: s.width,
        height: s.height,
    });
    system::trim_memory();
    Copy { capture, kind: Kind::Image, thumb, paged }
}

/// One of the things copied together, and the formats it has.
struct Item {
    id: Ref,
    kinds: Vec<String>,
}

impl Item {
    fn has(&self, kind: &str) -> bool {
        self.kinds.iter().any(|k| k == kind)
    }

    fn offers(&self, kind: &str) -> bool {
        self.has(kind) || kind == uti::TEXT && UTF16.into_iter().any(|t| self.has(t))
    }

    fn is_private(&self) -> bool {
        marked(&self.kinds)
    }

    fn is_password(&self) -> bool {
        uti::PASSWORD.into_iter().any(|t| self.has(t))
    }
}

/// The pasteboard as it was for one copy. After another one it gives nothing.
struct Board {
    raw: Ref,
    /// The Pasteboard Manager does not say the change count.
    named: Retained<NSPasteboard>,
    count: isize,
}

impl Drop for Board {
    fn drop(&mut self) {
        // SAFETY: created in `of`, and released only here.
        unsafe { CFRelease(self.raw) };
    }
}

impl Board {
    /// `None` if another copy has already taken the place of this one.
    fn of(name: &NSString, count: isize) -> Option<Board> {
        let named = NSPasteboard::pasteboardWithName(name);
        // SAFETY: a constant of AppKit.
        let general = name.isEqualToString(unsafe { NSPasteboardNameGeneral });
        let clipboard = NSString::from_str("com.apple.pasteboard.clipboard");
        let mut raw = std::ptr::null_mut();
        // SAFETY: a string is also a CFString, and it fills `raw` with an object of ours.
        let error = unsafe { PasteboardCreate(if general { &*clipboard } else { name }, &mut raw) };
        if error != 0 || raw.is_null() {
            eprintln!("copylatch: cannot open the pasteboard: {error}");
            return None;
        }
        let board = Board { raw, named, count };
        // From here on it is about one copy. The count says which one.
        // SAFETY: a valid pasteboard.
        unsafe { PasteboardSynchronize(board.raw) };
        board.is_the_same().then_some(board)
    }

    /// Everything that is there, or nothing: what cannot be looked at may be the part that
    /// says that the copy is private.
    fn items(&self) -> Option<Vec<Item>> {
        let mut count = 0;
        // SAFETY: fills a number.
        let error = unsafe { PasteboardGetItemCount(self.raw, &mut count) };
        let items = if fails("count", 0, error) { None } else { (1..=count as isize).map(|n| self.item(n)).collect() };
        if items.is_none() && self.is_the_same() {
            eprintln!("copylatch: cannot look at a copy, which is not saved");
        }
        items
    }

    fn item(&self, nth: isize) -> Option<Item> {
        /// The sender does not have it: macOS would make it from another one, as a TIFF
        /// from any picture.
        const TRANSLATED: u32 = 1 << 8;
        let (mut id, mut kinds) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: the first fills an identifier, which is not an object. The second gives a
        // list to be released, or an error.
        let kinds = unsafe {
            if fails("item", nth, PasteboardGetItemIdentifier(self.raw, nth, &mut id))
                || fails("formats", nth, PasteboardCopyItemFlavors(self.raw, id, &mut kinds))
            {
                return None;
            }
            Retained::from_raw(kinds)?
        };
        let mut given = Vec::new();
        for kind in kinds.iter() {
            let mut flags = 0;
            // SAFETY: fills a number, and asks nothing to the other app.
            let error = unsafe { PasteboardGetItemFlavorFlags(self.raw, id, &*kind, &mut flags) };
            if fails("flags", nth, error) {
                return None;
            }
            if flags & TRANSLATED == 0 {
                given.push(kind.to_string());
            }
        }
        Some(Item { id, kinds: given })
    }

    /// The contents in a format, up to `most` bytes. The other app may take its time.
    fn data(&self, item: &Item, kind: &str, most: usize) -> Data {
        if kind == uti::TEXT && !item.has(kind) {
            let Some(other) = UTF16.into_iter().find(|t| item.has(t)) else { return Data::Missing };
            // It takes up to twice the room.
            let Data::Bytes(data) = self.data(item, other, most.saturating_mul(2)) else { return Data::Missing };
            let text = from_utf16(&data, other == UTF16[0]);
            free(data);
            return if text.len() > most { Data::TooLarge } else { Data::Bytes(text) };
        }
        let mut data = std::ptr::null_mut();
        // SAFETY: the item is of this pasteboard. It gives an object to be released, or an error.
        let error = unsafe { PasteboardCopyItemFlavorData(self.raw, item.id, &*NSString::from_str(kind), &mut data) };
        // SAFETY: as above.
        let Some(data) = unsafe { Retained::from_raw(data) }.filter(|_| error == 0) else { return Data::Missing };
        let size = data.length();
        // To read it macOS needed as much memory again, and malloc keeps that ready. So a
        // copy takes no more than there was, and what macOS gave can go at once.
        let bytes = (size <= most).then(|| data.to_vec());
        drop(data);
        if size >= LARGE && bytes.is_none() {
            system::give_back(size);
        }
        bytes.map_or(Data::TooLarge, Data::Bytes)
    }

    /// The address of the page that copied this, empty if no item offers one. It reads
    /// nothing else. `None` when the copy has to stay private: the page is of an extension
    /// that keeps passwords, or it may be, because the address does not come or is too long.
    fn page(&self, items: &[Item]) -> Option<Vec<u8>> {
        let mut first = Vec::new();
        for item in items.iter().filter(|i| i.offers(uti::CHROMIUM_SOURCE)) {
            let Data::Bytes(page) = self.data(item, uti::CHROMIUM_SOURCE, MAX_ADDRESS) else { return None };
            if keeps_passwords(&page) {
                return None;
            }
            if first.is_empty() {
                first = page;
            }
        }
        Some(first)
    }

    /// No other copy has taken its place.
    fn is_the_same(&self) -> bool {
        self.named.changeCount() == self.count
    }

    fn look_again(&self) -> Option<Vec<Item>> {
        // SAFETY: a valid pasteboard.
        unsafe { PasteboardSynchronize(self.raw) };
        self.items()
    }

    /// The address of the page and the items that offer one, as long as the copy is the same and nothing
    /// says that it is private. The count comes last: a marker added late does not change
    /// it, and what was seen before is of this copy.
    fn still_public(&self) -> Option<(Vec<u8>, Vec<usize>)> {
        let items = self.look_again()?;
        if items.iter().any(Item::is_private) {
            return None;
        }
        let page = self.page(&items)?;
        self.is_the_same().then(|| (page, paged(&items)))
    }
}

/// Whether macOS gave an error about this item.
fn fails(what: &str, nth: isize, error: i32) -> bool {
    #[cfg(feature = "self-test")]
    if crate::selftest::fails_to_look(what, nth) {
        return true;
    }
    let _ = (what, nth);
    error != 0
}

/// `external` is as it travels between computers: its first two bytes may say the order of
/// the others, and otherwise the high one comes first.
fn from_utf16(data: &[u8], external: bool) -> Vec<u8> {
    let (big, data) = match data {
        [0xfe, 0xff, rest @ ..] => (true, rest),
        [0xff, 0xfe, rest @ ..] => (false, rest),
        _ => (external, data),
    };
    let units =
        data.as_chunks().0.iter().map(|two| if big { u16::from_be_bytes(*two) } else { u16::from_le_bytes(*two) });
    char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect::<String>().into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_in_utf16_is_read_in_both_orders() {
        let text = "città 😀";
        let little: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let big: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let with = |mark: [u8; 2], data: &[u8]| [&mark[..], data].concat();
        for (data, external) in [
            (little.clone(), false),
            (big.clone(), true),
            (with([0xff, 0xfe], &little), true),
            (with([0xfe, 0xff], &big), false),
        ] {
            assert_eq!(from_utf16(&data, external), text.as_bytes());
        }
        assert_eq!(from_utf16(&[0, 0xd8, b'a', 0], false), "\u{fffd}a".as_bytes());
    }
}
