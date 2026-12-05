//! Bounded raster decoding (PNG/JPEG/GIF/WebP) with decompression-bomb guards.

use std::io::Cursor;

/// Largest encoded image accepted (threat model T-09).
pub const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
/// Largest decoded image accepted, in pixels (64 MP, threat model T-09).
pub const MAX_IMAGE_PIXELS: u64 = 64 * 1024 * 1024;
/// Largest single dimension accepted.
pub const MAX_IMAGE_SIDE: u32 = 32 * 1024;

/// Preview decoding errors.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PreviewError {
    /// The encoded input exceeds the byte limit.
    #[error("input too large ({size} bytes, limit {limit})")]
    TooLarge {
        /// Input size in bytes.
        size: u64,
        /// The applicable limit.
        limit: u64,
    },
    /// The decoded image would exceed the pixel limit (decompression bomb guard).
    #[error("image dimensions {width}x{height} exceed the limit")]
    TooManyPixels {
        /// Declared width.
        width: u32,
        /// Declared height.
        height: u32,
    },
    /// Not a supported image format.
    #[error("unsupported image format")]
    Unsupported,
    /// The data is malformed.
    #[error("decode failed: {0}")]
    Decode(String),
}

/// A decoded image: straight (non-premultiplied) 8-bit RGBA, row-major,
/// `rgba.len() == width * height * 4`.
#[derive(Clone, PartialEq, Eq)]
pub struct RasterImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel data.
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for RasterImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RasterImage")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rgba_len", &self.rgba.len())
            .finish()
    }
}

fn supported_format(bytes: &[u8]) -> Option<image::ImageFormat> {
    use image::ImageFormat as F;
    match image::guess_format(bytes).ok()? {
        f @ (F::Png | F::Jpeg | F::Gif | F::WebP) => Some(f),
        _ => None,
    }
}

/// Check the declared dimensions of an encoded image without decoding pixels.
pub(crate) fn check_dimensions(bytes: &[u8], max_pixels: u64) -> Result<(u32, u32), PreviewError> {
    let format = supported_format(bytes).ok_or(PreviewError::Unsupported)?;
    let reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|e| PreviewError::Decode(e.to_string()))?;
    if width == 0 || height == 0 {
        return Err(PreviewError::Decode("empty image".into()));
    }
    if width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE || u64::from(width) * u64::from(height) > max_pixels
    {
        return Err(PreviewError::TooManyPixels { width, height });
    }
    Ok((width, height))
}

/// Decode a PNG, JPEG, GIF (first frame) or WebP image.
///
/// Refuses inputs over [`MAX_IMAGE_BYTES`] and images whose header declares
/// more than [`MAX_IMAGE_PIXELS`] *before* allocating pixel memory; the decoder
/// additionally runs under `image::Limits` so a lying header cannot exceed the
/// allocation budget either.
pub fn decode_image(bytes: &[u8]) -> Result<RasterImage, PreviewError> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(PreviewError::TooLarge {
            size: bytes.len() as u64,
            limit: MAX_IMAGE_BYTES as u64,
        });
    }
    check_dimensions(bytes, MAX_IMAGE_PIXELS)?;
    let format = supported_format(bytes).ok_or(PreviewError::Unsupported)?;
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    // 16-bit RGBA intermediate plus the RGBA8 result.
    limits.max_alloc = Some(MAX_IMAGE_PIXELS * 12);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| PreviewError::Decode(e.to_string()))?;
    let rgba = img.into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(RasterImage {
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Encode a solid-colour PNG for tests.
    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn decodes_png() {
        let img = decode_image(&png(3, 2)).unwrap();
        assert_eq!((img.width, img.height), (3, 2));
        assert_eq!(img.rgba.len(), 24);
        assert_eq!(&img.rgba[..4], &[10, 20, 30, 255]);
    }

    #[test]
    fn rejects_garbage_and_unsupported() {
        assert_eq!(decode_image(b"not an image"), Err(PreviewError::Unsupported));
        assert!(matches!(
            decode_image(b"\x89PNG\r\n\x1a\n\0\0"),
            Err(PreviewError::Decode(_))
        ));
    }

    #[test]
    fn bomb_header_is_refused_before_decode() {
        // A PNG whose IHDR claims 30000x30000 (900 MP) but carries no data.
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(b"IHDR");
        ihdr.extend_from_slice(&30000u32.to_be_bytes());
        ihdr.extend_from_slice(&30000u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
        for chunk in [&ihdr[..], b"IDAT", b"IEND"] {
            data.extend_from_slice(&(chunk.len() as u32 - 4).to_be_bytes());
            data.extend_from_slice(chunk);
            data.extend_from_slice(&crc32(chunk).to_be_bytes());
        }
        assert_eq!(
            decode_image(&data),
            Err(PreviewError::TooManyPixels {
                width: 30000,
                height: 30000
            })
        );
    }

    #[test]
    fn oversize_input_refused() {
        let big = vec![0u8; MAX_IMAGE_BYTES + 1];
        assert!(matches!(decode_image(&big), Err(PreviewError::TooLarge { .. })));
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
}
