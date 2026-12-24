//! Image work through ImageIO. It decodes only as many pixels as needed, so a
//! 4K screenshot never sits in memory at full size just to show a thumbnail.

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{ClassType, msg_send};
use objc2_foundation::{NSData, NSDictionary, NSMutableData, NSNumber, NSPoint, NSRect, NSSize, NSString};
use std::ffi::c_void;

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
        (!r.is_null()).then_some(Owned(r))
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
pub fn scaled(data: &[u8], max: u32) -> Option<Scaled> {
    autoreleasepool(|_| {
        let source = source(data)?;
        let (width, height) = size(&source)?;
        Some(Scaled { png: shrink(&source, max)?, width, height })
    })
}

/// The size of a picture on the screen, as large as `limit` allows but never blown up.
pub fn fit((width, height): (u32, u32), limit: NSSize) -> NSSize {
    let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let fit = (limit.width / width).min(limit.height / height).min(1.0);
    NSSize::new((width * fit).round().max(1.0), (height * fit).round().max(1.0))
}

/// A PNG for the screen and its size there. It has `scale` pixels per point: more
/// would only take memory.
///
/// PNG matters. When an image holds plain pixels, Core Graphics caches a copy of
/// them that stays in memory after the image is gone.
pub fn shown(data: &[u8], limit: NSSize, scale: f64) -> Option<(Vec<u8>, NSSize)> {
    autoreleasepool(|_| {
        let source = source(data)?;
        let size = fit(size(&source)?, limit);
        let png = shrink(&source, (size.width.max(size.height) * scale).ceil() as u32)?;
        Some((png, size))
    })
}

/// The picture upright, as a PNG with at most `max` pixels per side.
fn shrink(source: &Owned, max: u32) -> Option<Vec<u8>> {
    let image = decode(source, max)?;
    // SAFETY: the image is valid until the end of this call.
    encode(|d| unsafe { CGImageDestinationAddImage(d, image.0, std::ptr::null()) })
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

/// Lossless PNG copy of any image ImageIO can read.
pub fn to_png(data: &[u8]) -> Option<Vec<u8>> {
    autoreleasepool(|_| {
        let source = source(data)?;
        size(&source)?;
        // SAFETY: the source is valid and has at least one image.
        encode(|d| unsafe { CGImageDestinationAddImageFromSource(d, source.0, 0, std::ptr::null()) })
    })
}

fn source(data: &[u8]) -> Option<Owned> {
    let data = NSData::with_bytes(data);
    // SAFETY: NSData is toll-free bridged to CFData and retained by the source.
    Owned::new(unsafe { CGImageSourceCreateWithData(&data, std::ptr::null()) })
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
        let (_, size) = shown(&turned_tiff(6), NSSize::new(100.0, 100.0), 2.0).unwrap();
        assert_eq!((size.width, size.height), (1.0, 2.0));
    }

    #[test]
    fn rubbish_is_refused() {
        assert!(shown(b"not an image", NSSize::new(100.0, 100.0), 2.0).is_none());
        assert!(scaled(b"not an image", 64).is_none());
        assert!(to_png(b"").is_none());
        assert!(scaled(&tiff()[..20], 64).is_none());
    }
}
