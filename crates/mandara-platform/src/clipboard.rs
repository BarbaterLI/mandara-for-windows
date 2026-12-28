//! Clipboard contracts (the port plan's P2.4 clipboard service).
//!
//! Linux's clipboard is the Wayland data-control protocols
//! (`mandara-services`' clipboard watcher reads every new selection, and
//! `wl-clipboard-rs` restores entries); Windows' is the system clipboard,
//! whose changes arrive on the events window
//! ([`crate::system::SystemEvents::subscribe_clipboard`]). This is the
//! plain transfer both hosts offer the services: reading text and an
//! image, writing text. The history itself — classification, storage,
//! restore — stays in `mandara-services` on top of it.

use crate::Result;

/// A decoded clipboard image: RGBA8, top-down rows, alpha straight (not
/// premultiplied).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageBytes {
    /// Pixel columns.
    pub width: u32,
    /// Pixel rows.
    pub height: u32,
    /// `width * height * 4` bytes, four per pixel in R, G, B, A order.
    pub rgba: Vec<u8>,
}

/// Reading and writing the system clipboard.
pub trait ClipboardHost {
    /// The clipboard's text, when it holds text or a format the host
    /// reads as text.
    fn read_text(&self) -> Result<Option<String>>;

    /// Replaces the clipboard's contents with `text`.
    fn write_text(&self, text: &str) -> Result<()>;

    /// The clipboard's image, when it holds one, decoded.
    fn read_image(&self) -> Result<Option<ImageBytes>>;
}

/// Bytes of the `BITMAPINFOHEADER` every DIB starts with.
const DIB_HEADER_BYTES: usize = 40;
/// Bytes of the three channel masks that follow a 40-byte header whose
/// image compresses with `BI_BITFIELDS`.
const DIB_MASKS_BYTES: usize = 12;
/// Rows and pixels are padded to this many bytes.
const DIB_ROW_ALIGNMENT: usize = 4;
/// Bits per pixel a plain DIB's rows may carry.
const DIB_BITS_24: u16 = 24;
const DIB_BITS_32: u16 = 32;
/// `BI_RGB`: uncompressed, no masks.
const BI_RGB: u32 = 0;
/// `BI_BITFIELDS`: uncompressed, with channel masks.
const BI_BITFIELDS: u32 = 3;
/// The standard channel layout of a clipboard DIB: blue in the low byte,
/// then green, then red.
const MASK_RED: u32 = 0x00FF_0000;
const MASK_GREEN: u32 = 0x0000_FF00;
const MASK_BLUE: u32 = 0x0000_00FF;
/// Where the masks sit in a DIB: inside the header of every longer one,
/// right after a 40-byte one that uses them.
const MASKS_AT: usize = 40;

/// Decodes a Windows DIB (`CF_DIB`: a `BITMAPINFOHEADER`, the masks when
/// there are any, then the rows) into [`ImageBytes`]. Reads 24- and
/// 32-bit pixels, bottom-up and top-down rows and the standard
/// blue-green-red layout; anything else (palettes, run-length
/// compression, a swizzled layout) is refused with `None` rather than
/// mis-decoded. A 32-bit image whose alpha bytes are all zero carries no
/// alpha (GDI leaves the fourth byte unused) and comes back opaque. The
/// function is pure, so the decoding is tested on every platform.
pub fn dib_to_image(dib: &[u8]) -> Option<ImageBytes> {
    let header = dib.get(..DIB_HEADER_BYTES)?;
    let u32_at = |bytes: &[u8], offset: usize| -> Option<u32> {
        Some(u32::from_le_bytes(
            bytes.get(offset..offset + 4)?.try_into().ok()?,
        ))
    };
    let u16_at = |bytes: &[u8], offset: usize| -> Option<u16> {
        Some(u16::from_le_bytes(
            bytes.get(offset..offset + 2)?.try_into().ok()?,
        ))
    };
    let header_bytes = u32_at(header, 0)? as usize;
    let signed_height = i32::from_le_bytes(header.get(8..12)?.try_into().ok()?);
    let width = u32::try_from(i32::from_le_bytes(header.get(4..8)?.try_into().ok()?)).ok()?;
    let height = signed_height.unsigned_abs();
    let planes = u16_at(header, 12)?;
    let bits = u16_at(header, 14)?;
    let compression = u32_at(header, 16)?;
    if width == 0 || height == 0 || planes != 1 || header_bytes < DIB_HEADER_BYTES {
        return None;
    }
    // (bytes per pixel, whether channel masks precede the pixels).
    let (bytes_per_pixel, masked) = match (compression, bits) {
        (BI_RGB, DIB_BITS_24) => (3, false),
        (BI_RGB, DIB_BITS_32) => (4, false),
        (BI_BITFIELDS, DIB_BITS_32) => (4, true),
        _ => return None,
    };
    let pixels_at = if header_bytes >= DIB_HEADER_BYTES + DIB_MASKS_BYTES {
        // The longer headers carry the masks themselves; the pixels
        // follow the header.
        header_bytes
    } else if masked {
        DIB_HEADER_BYTES + DIB_MASKS_BYTES
    } else {
        DIB_HEADER_BYTES
    };
    if masked {
        // Only the standard layout is read; another order of channels is
        // refused rather than guessed.
        let masks = dib.get(MASKS_AT..MASKS_AT + DIB_MASKS_BYTES)?;
        if u32_at(masks, 0)? != MASK_RED
            || u32_at(masks, 4)? != MASK_GREEN
            || u32_at(masks, 8)? != MASK_BLUE
        {
            return None;
        }
    }
    let pixels = dib.get(pixels_at..)?;
    let row_bytes = (width as usize * bits as usize).div_ceil(32) * DIB_ROW_ALIGNMENT;
    let rows = height as usize;
    if pixels.len() < row_bytes.checked_mul(rows)? {
        return None;
    }
    let top_down = signed_height < 0;
    let mut rgba = Vec::with_capacity(width as usize * rows * 4);
    let mut any_alpha = false;
    for row in 0..rows {
        // A negative height reads top-down; the positive (usual) DIB
        // stores its rows bottom-up.
        let source = if top_down { row } else { rows - 1 - row };
        let line_at = source * row_bytes;
        let line = &pixels[line_at..line_at + width as usize * bytes_per_pixel];
        for pixel in line.chunks_exact(bytes_per_pixel) {
            let alpha = if masked { pixel[3] } else { u8::MAX };
            any_alpha |= alpha != 0;
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], alpha]);
        }
    }
    if !any_alpha {
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel[3] = u8::MAX;
        }
    }
    Some(ImageBytes {
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `BITMAPINFOHEADER` with the fields the decoder reads.
    fn header(height: i32, bits: u16, compression: u32) -> [u8; DIB_HEADER_BYTES] {
        let mut header = [0u8; DIB_HEADER_BYTES];
        header[0..4].copy_from_slice(&(DIB_HEADER_BYTES as u32).to_le_bytes());
        header[4..8].copy_from_slice(&2i32.to_le_bytes());
        header[8..12].copy_from_slice(&height.to_le_bytes());
        header[12..14].copy_from_slice(&1u16.to_le_bytes());
        header[14..16].copy_from_slice(&bits.to_le_bytes());
        header[16..20].copy_from_slice(&compression.to_le_bytes());
        header
    }

    /// The standard masks, in the order a DIB stores them.
    const MASKS: [u8; DIB_MASKS_BYTES] = [0, 0, 0xFF, 0, 0, 0xFF, 0, 0, 0xFF, 0, 0, 0];

    /// Two rows of two pixels, each padded to four bytes: the bottom
    /// row first, as a positive-height DIB stores them.
    const ROWS_24: [u8; 16] = [
        30, 20, 10, 60, 50, 40, 0,
        0, // bottom: (B, G, R) = (30, 20, 10), (60, 50, 40), then the row's padding
        90, 80, 70, 120, 110, 100, 0, 0, // top
    ];

    fn rgba(pixels: &[[u8; 4]]) -> Vec<u8> {
        pixels
            .iter()
            .flat_map(|pixel| pixel.iter().copied())
            .collect()
    }

    #[test]
    fn a_bottom_up_24_bit_dib_reads_top_down_in_rgb() {
        let mut dib = header(2, DIB_BITS_24, BI_RGB).to_vec();
        dib.extend_from_slice(&ROWS_24);
        let image = dib_to_image(&dib).expect("a plain DIB decodes");
        assert_eq!((image.width, image.height), (2, 2));
        assert_eq!(
            image.rgba,
            rgba(&[
                [70, 80, 90, 255],
                [100, 110, 120, 255],
                [10, 20, 30, 255],
                [40, 50, 60, 255]
            ])
        );
    }

    #[test]
    fn a_negative_height_stores_rows_top_down() {
        let mut dib = header(-2, DIB_BITS_24, BI_RGB).to_vec();
        dib.extend_from_slice(&ROWS_24);
        let image = dib_to_image(&dib).expect("a plain DIB decodes");
        // The same bytes in the same order: with the negative height they
        // are already top-down, so the first row comes first.
        assert_eq!(
            image.rgba,
            rgba(&[
                [10, 20, 30, 255],
                [40, 50, 60, 255],
                [70, 80, 90, 255],
                [100, 110, 120, 255]
            ])
        );
    }

    #[test]
    fn a_32_bit_dib_without_masks_is_opaque() {
        let mut dib = header(1, DIB_BITS_32, BI_RGB).to_vec();
        dib.extend_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0]);
        let image = dib_to_image(&dib).expect("a plain 32-bit DIB decodes");
        assert_eq!(image.rgba, rgba(&[[3, 2, 1, 255], [6, 5, 4, 255]]));
    }

    #[test]
    fn masks_after_the_header_carry_the_alpha() {
        let mut dib = header(1, DIB_BITS_32, BI_BITFIELDS).to_vec();
        dib.extend_from_slice(&MASKS);
        dib.extend_from_slice(&[1, 2, 3, 128, 4, 5, 6, 255]);
        let image = dib_to_image(&dib).expect("a masked 32-bit DIB decodes");
        assert_eq!(image.rgba, rgba(&[[3, 2, 1, 128], [6, 5, 4, 255]]));
    }

    #[test]
    fn all_zero_alpha_is_no_alpha() {
        // GDI leaves the fourth byte of a 32-bit pixel at zero: the image
        // is opaque, not invisible.
        let mut dib = header(1, DIB_BITS_32, BI_BITFIELDS).to_vec();
        dib.extend_from_slice(&MASKS);
        dib.extend_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0]);
        let image = dib_to_image(&dib).expect("a masked 32-bit DIB decodes");
        assert_eq!(image.rgba, rgba(&[[3, 2, 1, 255], [6, 5, 4, 255]]));
    }

    #[test]
    fn a_longer_header_holds_its_own_masks() {
        // A version 4 header (108 bytes) carries the masks at the same
        // place; the pixels follow the header.
        let mut dib = header(1, DIB_BITS_32, BI_BITFIELDS).to_vec();
        dib[0..4].copy_from_slice(&108u32.to_le_bytes());
        dib.extend_from_slice(&[0u8; 68]);
        dib[40..52].copy_from_slice(&MASKS);
        dib.extend_from_slice(&[1, 2, 3, 7, 4, 5, 6, 9]);
        let image = dib_to_image(&dib).expect("a version 4 DIB decodes");
        assert_eq!(image.rgba, rgba(&[[3, 2, 1, 7], [6, 5, 4, 9]]));
    }

    #[test]
    fn what_the_decoder_does_not_read_is_refused() {
        // A palette image.
        let palette = header(1, 8, BI_RGB).to_vec();
        assert!(dib_to_image(&palette).is_none());
        // A swizzled layout.
        let mut swizzled = header(1, DIB_BITS_32, BI_BITFIELDS).to_vec();
        swizzled.extend_from_slice(&[0, 0xFF, 0, 0, 0xFF, 0, 0, 0, 0, 0, 0xFF, 0]);
        swizzled.extend_from_slice(&[0; 8]);
        assert!(dib_to_image(&swizzled).is_none());
        // Rows that were cut short.
        let mut short = header(2, DIB_BITS_24, BI_RGB).to_vec();
        short.extend_from_slice(&ROWS_24[..8]);
        assert!(dib_to_image(&short).is_none());
        // No header at all.
        assert!(dib_to_image(&[0; 8]).is_none());
    }
}
