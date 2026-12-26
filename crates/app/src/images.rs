//! Image work through ImageIO. It decodes only as many pixels as needed, so a
//! 4K screenshot never sits in memory at full size just to show a thumbnail.

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{ClassType, msg_send};
use objc2_foundation::{NSData, NSDictionary, NSMutableData, NSNumber, NSPoint, NSRect, NSSize, NSString};
use std::ffi::c_void;

/// Pixels of the largest TIFF that is decoded. ImageIO may need all of them at once even
/// for a thumbnail, and a file of 0.2 MB can hold enough to fill the memory.
const MOST_TIFF_PIXELS: u64 = 50_000_000;

type Ref = *mut c_void;

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceShouldCache: &'static NSString;
    static kCGImageSourceCreateThumbnailFromImageAlways: &'static NSString;
    static kCGImageSourceCreateThumbnailWithTransform: &'static NSString;
    static kCGImageSourceThumbnailMaxPixelSize: &'static NSString;
    static kCGImagePropertyPixelWidth: &'static NSString;
    static kCGImagePropertyPixelHeight: &'static NSString;
    static kCGImagePropertyOrientation: &'static NSString;

    fn CGImageSourceCreateWithData(data: &NSData, options: *const AnyObject) -> Ref;
    fn CGImageSourceCopyPropertiesAtIndex(source: Ref, index: usize, options: *const AnyObject) -> *mut NSDictionary;
    fn CGImageSourceCreateImageAtIndex(source: Ref, index: usize, options: &NSDictionary<NSString, NSNumber>) -> Ref;
    fn CGImageSourceCreateThumbnailAtIndex(
        source: Ref,
        index: usize,
        options: &NSDictionary<NSString, NSNumber>,
    ) -> Ref;
    fn CGImageDestinationCreateWithData(
        data: &NSMutableData,
        uti: &NSString,
        count: usize,
        options: *const AnyObject,
    ) -> Ref;
    fn CGImageDestinationAddImage(destination: Ref, image: Ref, properties: *const AnyObject);
    fn CGImageDestinationAddImageFromSource(destination: Ref, source: Ref, index: usize, properties: *const AnyObject);
    fn CGImageDestinationFinalize(destination: Ref) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetWidth(image: Ref) -> usize;
    fn CGImageGetHeight(image: Ref) -> usize;
    fn CGColorSpaceCreateDeviceRGB() -> Ref;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        row: usize,
        space: Ref,
        info: u32,
    ) -> Ref;
    fn CGBitmapContextCreateImage(context: Ref) -> Ref;
    fn CGContextSetRGBFillColor(context: Ref, red: f64, green: f64, blue: f64, alpha: f64);
    fn CGContextFillRect(context: Ref, rect: NSRect);
    fn CGContextScaleCTM(context: Ref, x: f64, y: f64);
    fn CGContextSetInterpolationQuality(context: Ref, quality: i32);
    fn CGContextDrawImage(context: Ref, rect: NSRect, image: Ref);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: Ref);
}

/// Only gives the pointer the type Objective-C expects.
#[repr(C)]
pub struct CgImage {
    _opaque: [u8; 0],
}

// SAFETY: matches the encoding of CGImageRef.
unsafe impl objc2::RefEncode for CgImage {
    const ENCODING_REF: objc2::Encoding = objc2::Encoding::Pointer(&objc2::Encoding::Struct("CGImage", &[]));
}

/// Releases a Core Foundation object on drop.
struct Owned(Ref);

impl Owned {
    fn new(r: Ref) -> Option<Owned> {
        // Not `then_some`: it would make one of nothing, and releasing nothing ends the app.
        (!r.is_null()).then(|| Owned(r))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: created only from non-null "Create" results, released once.
        unsafe { CFRelease(self.0) }
    }
}

pub struct Scaled {
    pub png: Vec<u8>,
    /// Size of the original, in pixels.
    pub width: u32,
    pub height: u32,
}

/// A PNG no larger than `max` pixels per side. `None` if this is not an image.
///
/// PNG matters. When an image holds plain pixels, Core Graphics caches a copy of
/// them that stays in memory after the image is gone.
pub fn scaled(data: &[u8], max: u32) -> Option<Scaled> {
    autoreleasepool(|_| shrink(source(data)?, max))
}

/// The same, for a file that nobody needs any more: it is never in memory twice.
pub fn scaled_from(data: Vec<u8>, max: u32) -> Option<Scaled> {
    autoreleasepool(|_| {
        let tiff = is_tiff(&data);
        let source = is_known(&data).then(|| source_of(NSData::from_vec(data), tiff))??;
        shrink(source, max)
    })
}

/// The size of a picture on the screen, as large as `limit` allows but never blown up.
pub fn fit((width, height): (u32, u32), limit: NSSize) -> NSSize {
    let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let fit = (limit.width / width).min(limit.height / height).min(1.0);
    NSSize::new((width * fit).round().max(1.0), (height * fit).round().max(1.0))
}

/// The pixels of a square with this side in points, two for each, where `place` says that a
/// file goes, from its size. Four bytes each, with the opacity at the end. On any thread.
pub fn square(data: &[u8], side: f64, place: impl FnOnce(NSSize) -> NSRect) -> Option<Vec<u8>> {
    const PREMULTIPLIED_LAST: u32 = 1;
    const HIGH: i32 = 3;
    autoreleasepool(|_| {
        let source = source(data)?;
        let no = NSNumber::new_bool(false);
        let count = (side * 2.0) as usize;
        let mut all = vec![0u8; count * count * 4];
        // SAFETY: ImageIO and Core Graphics calls follow the documented signatures, and
        // `all` has room for every row and outlives the context.
        unsafe {
            let options = NSDictionary::from_slices(&[kCGImageSourceShouldCache], &[&*no]);
            let image = Owned::new(CGImageSourceCreateImageAtIndex(source.0, 0, &options))?;
            let (width, height) = pixels(&image);
            let space = Owned::new(CGColorSpaceCreateDeviceRGB())?;
            let bytes = all.as_mut_ptr().cast();
            let info = PREMULTIPLIED_LAST;
            let context = Owned::new(CGBitmapContextCreate(bytes, count, count, 8, count * 4, space.0, info))?;
            CGContextScaleCTM(context.0, 2.0, 2.0);
            CGContextSetInterpolationQuality(context.0, HIGH);
            CGContextDrawImage(context.0, place(NSSize::new(width as f64, height as f64)), image.0);
        }
        Some(all)
    })
}

/// The picture upright, as a PNG with at most `max` pixels per side.
fn shrink(source: Owned, max: u32) -> Option<Scaled> {
    let (width, height) = size(&source)?;
    let image = decode(&source, max)?;
    // The file is not needed to write the small one.
    drop(source);
    // SAFETY: the image is valid until the end of this call.
    let png = encode(|d| unsafe { CGImageDestinationAddImage(d, image.0, std::ptr::null()) })?;
    Some(Scaled { png, width, height })
}

/// The same, as plain pixels.
fn decode(source: &Owned, max: u32) -> Option<Owned> {
    let yes = NSNumber::new_bool(true);
    let no = NSNumber::new_bool(false);
    let max = NSNumber::new_u32(max);
    // SAFETY: ImageIO constants and calls follow the documented signatures.
    unsafe {
        let options = NSDictionary::from_slices(
            &[
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceShouldCache,
                kCGImageSourceThumbnailMaxPixelSize,
            ],
            &[&*yes, &*yes, &*no, &*max],
        );
        Owned::new(CGImageSourceCreateThumbnailAtIndex(source.0, 0, &options))
    }
}

/// Calls `f` with all the pixels of a picture, upright, and its size. One with more
/// than `most` is made smaller. They take a lot of memory: only for a process that is
/// about to end.
pub fn with_pixels<R>(data: &[u8], most: f64, f: impl FnOnce(*const CgImage, (u32, u32)) -> R) -> Option<R> {
    let source = source(data)?;
    let (width, height) = size(&source)?;
    let less = (most / (f64::from(width) * f64::from(height))).sqrt().min(1.0);
    let mut image = decode(&source, (f64::from(width.max(height)) * less).ceil() as u32)?;
    // A small copy is enough to tell.
    if let Some(paper) = decode(&source, 64).and_then(|small| paper(&small)) {
        image = on_paper(&image, paper)?;
    }
    let (width, height) = pixels(&image);
    Some(f(image.0.cast(), (width as u32, height as u32)))
}

fn pixels(image: &Owned) -> (usize, usize) {
    // SAFETY: a valid image, which only answers.
    unsafe { (CGImageGetWidth(image.0), CGImageGetHeight(image.0)) }
}

/// What to put behind a picture that is transparent somewhere, from 0, black, to 1,
/// white: the opposite of what is drawn on it, or a text could not be told from it.
fn paper(image: &Owned) -> Option<f64> {
    let (width, height) = pixels(image);
    let mut data = vec![0u8; width * height * 4];
    draw(image, data.as_mut_ptr().cast(), None)?;
    let sum = |i: usize| data.iter().skip(i).step_by(4).map(|b| f64::from(*b)).sum::<f64>();
    let (color, opaque) = ((sum(0) + sum(1) + sum(2)) / 3.0, sum(3));
    let full = (width * height * 255) as f64;
    // The colors are already less where they are less opaque.
    (opaque < full).then_some(if color < opaque / 2.0 { 1.0 } else { 0.0 })
}

fn on_paper(image: &Owned, paper: f64) -> Option<Owned> {
    let context = draw(image, std::ptr::null_mut(), Some(paper))?;
    // SAFETY: a valid bitmap context.
    Owned::new(unsafe { CGBitmapContextCreateImage(context.0) })
}

/// Draws a picture on `data`, four bytes per pixel with the opacity at the end, or on
/// memory of its own if that is null.
fn draw(image: &Owned, data: *mut c_void, paper: Option<f64>) -> Option<Owned> {
    const PREMULTIPLIED_LAST: u32 = 1;
    let (width, height) = pixels(image);
    let all = NSRect::new(NSPoint::ZERO, NSSize::new(width as f64, height as f64));
    // SAFETY: `data` is null or has room for all the rows, and is only written here.
    unsafe {
        let space = Owned::new(CGColorSpaceCreateDeviceRGB())?;
        let context =
            Owned::new(CGBitmapContextCreate(data, width, height, 8, width * 4, space.0, PREMULTIPLIED_LAST))?;
        if let Some(paper) = paper {
            CGContextSetRGBFillColor(context.0, paper, paper, paper, 1.0);
            CGContextFillRect(context.0, all);
        }
        CGContextDrawImage(context.0, all, image.0);
        Some(context)
    }
}

/// Lossless PNG copy of an image.
pub fn to_png(data: &[u8]) -> Option<Vec<u8>> {
    autoreleasepool(|_| {
        let source = source(data)?;
        size(&source)?;
        // SAFETY: the source is valid and has at least one image.
        encode(|d| unsafe { CGImageDestinationAddImageFromSource(d, source.0, 0, std::ptr::null()) })
    })
}

fn is_tiff(data: &[u8]) -> bool {
    data.starts_with(b"II*\0") || data.starts_with(b"MM\0*")
}

/// Whether this begins like a PNG, JPEG, GIF, TIFF or HEIC, whatever its label says.
/// ImageIO would also read dozens of rare formats, where its bugs are.
pub fn is_known(data: &[u8]) -> bool {
    const STARTS: [&[u8]; 4] = [b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff", b"GIF87a", b"GIF89a"];
    const HEIC: [&[u8]; 6] = [b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx"];
    let heic = || {
        // The length of the first box, its name, then the kinds of file this can be read as.
        // The second is not a kind, but the version of the first.
        let Some((length, rest)) = data.split_first_chunk() else { return false };
        let kinds = rest.get(..(u32::from_be_bytes(*length) as usize).saturating_sub(4));
        kinds
            .and_then(|k| k.strip_prefix(b"ftyp"))
            .is_some_and(|k| k.chunks(4).enumerate().any(|(i, k)| i != 1 && HEIC.contains(&k)))
    };
    is_tiff(data) || STARTS.iter().any(|s| data.starts_with(s)) || heic()
}

/// Every decoding starts here.
fn source(data: &[u8]) -> Option<Owned> {
    is_known(data).then(|| source_of(NSData::with_bytes(data), is_tiff(data)))?
}

fn source_of(data: Retained<NSData>, tiff: bool) -> Option<Owned> {
    // SAFETY: NSData is toll-free bridged to CFData and retained by the source.
    let source = Owned::new(unsafe { CGImageSourceCreateWithData(&data, std::ptr::null()) })?;
    let small = |(width, height)| u64::from(width) * u64::from(height) <= MOST_TIFF_PIXELS;
    (!tiff || size(&source).is_some_and(small)).then_some(source)
}

/// Width and height, as the picture is meant to be seen.
fn size(source: &Owned) -> Option<(u32, u32)> {
    // SAFETY: "Copy" returns an owned dictionary, or null when there is no image.
    unsafe {
        let p = Retained::from_raw(CGImageSourceCopyPropertiesAtIndex(source.0, 0, std::ptr::null()))?;
        let read = |key: &NSString| -> Option<u32> {
            let v: Option<Retained<AnyObject>> = msg_send![&*p, objectForKey: key];
            let n = v?;
            let is_number: bool = msg_send![&*n, isKindOfClass: NSNumber::class()];
            is_number.then(|| msg_send![&*n, unsignedIntValue])
        };
        let (width, height) = (read(kCGImagePropertyPixelWidth)?, read(kCGImagePropertyPixelHeight)?);
        // Photos taken with the phone upright are stored lying on a side.
        let turned = read(kCGImagePropertyOrientation).is_some_and(|o| o > 4);
        Some(if turned { (height, width) } else { (width, height) })
    }
}

fn encode(add: impl FnOnce(Ref)) -> Option<Vec<u8>> {
    let out = NSMutableData::new();
    let png = NSString::from_str("public.png");
    // SAFETY: `out` outlives the destination, which is finalized before reading.
    unsafe {
        let destination = Owned::new(CGImageDestinationCreateWithData(&out, &png, 1, std::ptr::null()))?;
        add(destination.0);
        if !CGImageDestinationFinalize(destination.0) {
            return None;
        }
    }
    Some(out.to_vec())
}

/// A small file with 67 million pixels, all the same.
#[cfg(any(test, feature = "self-test"))]
pub fn huge_tiff() -> Vec<u8> {
    const SIDE: u32 = 8192;
    let packed = [0x81, 80].repeat((SIDE * SIDE * 3 / 128) as usize);
    let tags: [(u16, u32); 9] = [
        (256, SIDE),
        (257, SIDE),
        (258, 8),
        // PackBits: these two bytes stand for 128.
        (259, 32773),
        (262, 2),
        (273, 8 + 2 + 9 * 12 + 4),
        (277, 3),
        (278, SIDE),
        (279, packed.len() as u32),
    ];
    let mut v = b"II*\0\x08\0\0\0\x09\0".to_vec();
    for (tag, value) in tags {
        // All as one 32-bit number.
        v.extend([tag.to_le_bytes(), 4u16.to_le_bytes()].concat());
        v.extend([1, value].map(u32::to_le_bytes).concat());
    }
    v.extend([0; 4]);
    v.extend(packed);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2 x 1 pixels, uncompressed TIFF, RGB.
    fn tiff() -> Vec<u8> {
        turned_tiff(1)
    }

    fn turned_tiff(orientation: u32) -> Vec<u8> {
        let mut v = b"II*\0\x08\0\0\0".to_vec();
        let tags: [(u16, u16, u32, u32); 10] = [
            (256, 3, 1, 2),
            (257, 3, 1, 1),
            (258, 3, 1, 8),
            (259, 3, 1, 1),
            (262, 3, 1, 2),
            (273, 4, 1, 8 + 2 + 10 * 12 + 4),
            (274, 3, 1, orientation),
            (277, 3, 1, 3),
            (278, 3, 1, 1),
            (279, 4, 1, 6),
        ];
        v.extend((tags.len() as u16).to_le_bytes());
        for (tag, ty, count, value) in tags {
            v.extend(tag.to_le_bytes());
            v.extend(ty.to_le_bytes());
            v.extend(count.to_le_bytes());
            v.extend(value.to_le_bytes());
        }
        v.extend([0; 4]);
        v.extend([255, 0, 0, 0, 0, 255]);
        v
    }

    #[test]
    fn tiff_becomes_png_and_keeps_its_size() {
        let png = to_png(&tiff()).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        let s = scaled(&png, 64).unwrap();
        assert_eq!((s.width, s.height), (2, 1));
        assert!(s.png.starts_with(b"\x89PNG"));
    }

    #[test]
    fn a_turned_photo_is_seen_upright() {
        let s = scaled(&turned_tiff(6), 64).unwrap();
        assert_eq!((s.width, s.height), (1, 2));
        // Given away or not, the file makes the same picture.
        let same = scaled_from(turned_tiff(6), 64).unwrap();
        assert!((same.width, same.height) == (1, 2) && same.png == s.png);
    }

    /// A cut file has a beginning like any other, and then macOS may have no picture for it.
    #[test]
    fn a_cut_picture_never_ends_the_app() {
        // Wide enough for more than one block, and with colors that do not repeat.
        let mut large = tiff();
        let (width, height) = (90u32, 60u32);
        for (tag, value) in [(0, width), (1, height), (8, height), (9, width * height * 3)] {
            let at = 10 + tag * 12 + 8;
            large[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        large.truncate(large.len() - 6);
        large.extend((0..width * height * 3).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8));
        let png = to_png(&large).unwrap();
        let place = |_| NSRect::new(NSPoint::ZERO, NSSize::new(28.0, 28.0));
        assert!(square(&png, 28.0, place).is_some_and(|p| p.len() == 56 * 56 * 4 && p.iter().any(|b| *b != p[0])));
        let cuts: Vec<Vec<u8>> = (0..png.len()).step_by(37).chain(0..100).map(|n| png[..n].to_vec()).collect();
        assert!(cuts.iter().any(|cut| square(cut, 28.0, place).is_none()));
        // The same from the thread, which must also get to the last one.
        let mut wanted: Vec<(i64, Vec<u8>)> = (0..).zip(cuts.iter().cloned()).collect();
        wanted.push((-1, png.clone()));
        let mut thumbs = crate::thumbs::Thumbs::start(wanted, 28.0);
        assert!(thumbs.take(-1).is_some());
        for (id, cut) in (0..).zip(&cuts) {
            assert_eq!(thumbs.take(id), crate::views::square_pixels(cut, 28.0));
        }
    }

    #[test]
    fn a_huge_tiff_is_never_decoded() {
        let huge = huge_tiff();
        assert!(to_png(&huge).is_none());
        assert!(scaled(&huge, 64).is_none());
        assert!(scaled_from(huge.clone(), 64).is_none());
        assert!(with_pixels(&huge, 1e6, |_, _| ()).is_none());
    }

    #[test]
    fn images_are_known_by_their_first_bytes() {
        let png = to_png(&tiff()).unwrap();
        for known in [&png[..], &tiff(), b"MM\0*", b"\xff\xd8\xff\xe0", b"GIF87a", b"GIF89a"] {
            assert!(is_known(known));
        }
        // As ImageIO writes them, and as phones do.
        assert!(is_known(b"\0\0\0\x24ftypheic\0\0\0\0mif1MiPrmiafMiHBheic"));
        assert!(is_known(b"\0\0\0\x18ftypmif1\0\0\0\0mif1heic"));
        assert!(!is_known(b"\0\0\0\x20ftypavif\0\0\0\0MiPravifmiafmif1"));
        // The name comes after the end of the first box, which is where the data ends too.
        assert!(!is_known(b"\0\0\0\x10ftypmp42\0\0\0\0heic"));
        assert!(!is_known(b"\xff\xff\xff\xffftypheic"));
        // Here it is the version of the kind before it.
        assert!(!is_known(b"\0\0\0\x14ftypavifheicavif"));
        for other in [&b"8BPS\0\x01"[..], b"BM", b"RIFF\0\0\0\0WEBP", b"%PDF-1.7", b"\0\0\0", b""] {
            assert!(!is_known(other));
        }
    }

    #[test]
    fn nothing_is_not_released() {
        assert!(Owned::new(std::ptr::null_mut()).is_none());
    }

    #[test]
    fn rubbish_is_refused() {
        assert!(scaled(b"not an image", 64).is_none());
        assert!(scaled_from(b"not an image".to_vec(), 64).is_none());
        assert!(to_png(b"").is_none());
        assert!(scaled(&tiff()[..20], 64).is_none());
    }
}
