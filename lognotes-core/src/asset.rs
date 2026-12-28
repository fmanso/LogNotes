//! Image assets: what the core accepts, and how an image names itself.
//!
//! Validation is by magic bytes, never by file extension or a caller's claim, and pixel dimensions
//! come from the header — the core never decodes an image. Identity is the SHA-256 of the bytes, so
//! the same screenshot pasted twice is one stored asset and a reference can never point at different
//! bytes than it meant.

use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

/// The largest image the store accepts: 20 MiB.
pub const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
/// The most pixels an accepted image may declare: 50 megapixels, against decompression bombs whose
/// header promises a canvas no note needs.
pub const MAX_IMAGE_PIXELS: u64 = 50_000_000;

/// A stored image: its identity, its shape, and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub hash: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

impl Asset {
    /// The file extension an export writes this asset under, from its MIME type.
    pub fn extension(&self) -> &'static str {
        extension_of(&self.mime)
    }
}

/// One image a block carries, in the order the block's text names it. A reference whose bytes are not
/// stored — typed by hand, or imported without its file — has `stored: false` and no shape; the view
/// shows its alt text with a missing-image note instead of a picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockImage {
    pub alt: String,
    pub hash: String,
    pub stored: bool,
    pub mime: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl BlockImage {
    /// The name wherever a name is needed: the alt text, or "Image" when there is none.
    pub fn name(&self) -> &str {
        if self.alt.trim().is_empty() {
            "Image"
        } else {
            &self.alt
        }
    }
}

/// What validation learned about a byte string, before anything is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub hash: String,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
}

impl ImageInfo {
    pub fn extension(&self) -> &'static str {
        extension_of(self.mime)
    }
}

/// The extension for a stored MIME type. The CHECK constraint keeps the set closed, so the fallback
/// is unreachable for a row the store wrote.
pub fn extension_of(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "bin",
    }
}

/// The SHA-256 of `bytes`, lowercase hex — an asset's name everywhere it is referenced.
pub fn hash_of(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Whether `text` is spelled like an asset hash: 64 lowercase hex characters.
pub fn is_hash(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Validate image bytes by their magic and header, without decoding them. Refuses anything that is
/// not PNG, JPEG, WebP, or GIF (SVG is XML, so its magic refuses it), anything over the size cap, and
/// anything declaring more pixels than the cap allows. The magic is read first, so an oversized file
/// that is not an image at all is refused as unsupported, not as a too-big image.
pub fn validate_image(bytes: &[u8]) -> Result<ImageInfo> {
    let (mime, width, height) = sniff(bytes).ok_or(Error::UnsupportedImage)?;
    if width == 0 || height == 0 {
        return Err(Error::UnsupportedImage);
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(Error::ImageTooBig {
            bytes: bytes.len(),
            limit: MAX_IMAGE_BYTES,
        });
    }
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err(Error::ImageTooManyPixels {
            width,
            height,
            limit: MAX_IMAGE_PIXELS,
        });
    }
    Ok(ImageInfo {
        hash: hash_of(bytes),
        mime,
        width,
        height,
    })
}

/// The format and pixel size a header declares, or `None` when the bytes are none of the four
/// accepted formats — including a truncated header that cannot state its size.
fn sniff(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    png(bytes)
        .or_else(|| jpeg(bytes))
        .or_else(|| gif(bytes))
        .or_else(|| webp(bytes))
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le_u24(bytes: &[u8], at: usize) -> Option<u32> {
    let raw = bytes.get(at..at + 3)?;
    Some(u32::from(raw[0]) | u32::from(raw[1]) << 8 | u32::from(raw[2]) << 16)
}

/// PNG: the 8-byte signature, then the IHDR chunk whose first fields are width and height.
fn png(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if !bytes.starts_with(SIGNATURE) || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    Some(("image/png", be_u32(bytes, 16)?, be_u32(bytes, 20)?))
}

/// GIF: the `GIF87a`/`GIF89a` header, then the logical screen size, little-endian.
fn gif(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    if !bytes.starts_with(b"GIF87a") && !bytes.starts_with(b"GIF89a") {
        return None;
    }
    Some((
        "image/gif",
        u32::from(le_u16(bytes, 6)?),
        u32::from(le_u16(bytes, 8)?),
    ))
}

/// JPEG: `FF D8`, then marker segments until a start-of-frame states the size. Entropy-coded data is
/// never entered — the frame header precedes it in every file a camera or a screenshot writes.
fn jpeg(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    loop {
        // A marker is FF, padding FFs, then a non-zero marker byte.
        if *bytes.get(at)? != 0xFF {
            return None;
        }
        while *bytes.get(at)? == 0xFF {
            at += 1;
        }
        let marker = *bytes.get(at)?;
        at += 1;
        match marker {
            // Standalone markers carry no segment: TEM, RST0-7, SOI, EOI.
            0x01 | 0xD0..=0xD9 => continue,
            // Start of scan: the size was never stated, so this is not a header we can trust.
            0xDA => return None,
            _ => {}
        }
        let length = usize::from(be_u16(bytes, at)?);
        if length < 2 {
            return None;
        }
        // Start of frame, every flavour except the differential and arithmetic tables (C4, C8, CC).
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let height = u32::from(be_u16(bytes, at + 3)?);
            let width = u32::from(be_u16(bytes, at + 5)?);
            return Some(("image/jpeg", width, height));
        }
        at += length;
    }
}

/// WebP: a RIFF container whose first chunk is VP8X (extended), VP8L (lossless), or `VP8 ` (lossy);
/// each states the canvas differently, all within the first thirty bytes.
fn webp(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WEBP" {
        return None;
    }
    match bytes.get(12..16)? {
        b"VP8X" => Some(("image/webp", le_u24(bytes, 24)? + 1, le_u24(bytes, 27)? + 1)),
        b"VP8L" => {
            // One signature byte, then width-1 and height-1 as packed 14-bit fields.
            if *bytes.get(20)? != 0x2F {
                return None;
            }
            let packed = u32::from_le_bytes(bytes.get(21..25)?.try_into().ok()?);
            Some((
                "image/webp",
                (packed & 0x3FFF) + 1,
                ((packed >> 14) & 0x3FFF) + 1,
            ))
        }
        b"VP8 " => {
            // Frame tag (3 bytes), the 9D 01 2A start code, then 14-bit width and height, each
            // preceded by two scale bits.
            if bytes.get(23..26)? != [0x9D, 0x01, 0x2A] {
                return None;
            }
            let width = u32::from(le_u16(bytes, 26)? & 0x3FFF);
            let height = u32::from(le_u16(bytes, 28)? & 0x3FFF);
            Some(("image/webp", width, height))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 2, 0, 0, 0]);
        bytes
    }

    #[test]
    fn each_format_is_read_from_its_header() {
        let info = validate_image(&png_bytes(2560, 1440)).expect("a png");
        assert_eq!(
            (info.mime, info.width, info.height),
            ("image/png", 2560, 1440)
        );
        assert_eq!(info.hash.len(), 64);
        assert!(is_hash(&info.hash));

        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&320u16.to_le_bytes());
        gif.extend_from_slice(&200u16.to_le_bytes());
        let info = validate_image(&gif).expect("a gif");
        assert_eq!(
            (info.mime, info.width, info.height),
            ("image/gif", 320, 200)
        );

        // SOI, an APP0 segment to skip, then SOF0 stating 640x480.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00];
        jpeg.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 0x08]);
        jpeg.extend_from_slice(&480u16.to_be_bytes());
        jpeg.extend_from_slice(&640u16.to_be_bytes());
        jpeg.extend_from_slice(&[0x01, 0x01, 0x11, 0x00]);
        let info = validate_image(&jpeg).expect("a jpeg");
        assert_eq!(
            (info.mime, info.width, info.height),
            ("image/jpeg", 640, 480)
        );

        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&22u32.to_le_bytes());
        webp.extend_from_slice(b"WEBPVP8X");
        webp.extend_from_slice(&10u32.to_le_bytes());
        webp.extend_from_slice(&[0, 0, 0, 0]);
        webp.extend_from_slice(&[0xFF, 0x03, 0x00]); // width-1 = 1023
        webp.extend_from_slice(&[0xFF, 0x01, 0x00]); // height-1 = 511
        let info = validate_image(&webp).expect("a webp");
        assert_eq!(
            (info.mime, info.width, info.height),
            ("image/webp", 1024, 512)
        );
    }

    #[test]
    fn webp_lossless_and_lossy_headers_state_their_size() {
        let mut lossless = b"RIFF".to_vec();
        lossless.extend_from_slice(&17u32.to_le_bytes());
        lossless.extend_from_slice(b"WEBPVP8L");
        lossless.extend_from_slice(&5u32.to_le_bytes());
        lossless.push(0x2F);
        let packed = (99u32) | (49u32 << 14);
        lossless.extend_from_slice(&packed.to_le_bytes());
        let info = validate_image(&lossless).expect("a lossless webp");
        assert_eq!((info.width, info.height), (100, 50));

        let mut lossy = b"RIFF".to_vec();
        lossy.extend_from_slice(&22u32.to_le_bytes());
        lossy.extend_from_slice(b"WEBPVP8 ");
        lossy.extend_from_slice(&10u32.to_le_bytes());
        lossy.extend_from_slice(&[0, 0, 0]);
        lossy.extend_from_slice(&[0x9D, 0x01, 0x2A]);
        lossy.extend_from_slice(&800u16.to_le_bytes());
        lossy.extend_from_slice(&600u16.to_le_bytes());
        let info = validate_image(&lossy).expect("a lossy webp");
        assert_eq!((info.width, info.height), (800, 600));
    }

    #[test]
    fn a_renamed_file_and_an_svg_are_refused() {
        assert!(matches!(
            validate_image(b"just some text renamed to .png"),
            Err(Error::UnsupportedImage)
        ));
        assert!(matches!(
            validate_image(b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"),
            Err(Error::UnsupportedImage)
        ));
        assert!(matches!(
            validate_image(&png_bytes(0, 10)),
            Err(Error::UnsupportedImage)
        ));
        assert!(matches!(
            validate_image(b"\x89PNG\r\n\x1a\nshort"),
            Err(Error::UnsupportedImage)
        ));
    }

    #[test]
    fn the_caps_refuse_by_name() {
        // Oversized and not an image: unsupported, because the magic is read before the size cap.
        let big = vec![0u8; MAX_IMAGE_BYTES + 1];
        assert!(matches!(validate_image(&big), Err(Error::UnsupportedImage)));
        let mut big_png = png_bytes(10, 10);
        big_png.resize(MAX_IMAGE_BYTES + 1, 0);
        assert!(matches!(
            validate_image(&big_png),
            Err(Error::ImageTooBig { .. })
        ));
        assert!(matches!(
            validate_image(&png_bytes(10_000, 6_000)),
            Err(Error::ImageTooManyPixels { .. })
        ));
        assert!(
            validate_image(&png_bytes(10_000, 5_000)).is_ok(),
            "exactly 50 megapixels is allowed"
        );
    }
}
