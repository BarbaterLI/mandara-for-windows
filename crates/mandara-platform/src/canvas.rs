//! Software canvas contract.
//!
//! The Linux wallpaper is painted in software into `wl_shm` subsurface
//! planes on the desktop's own Wayland connection
//! (`mandara-core/src/shm_canvas.rs`) — GPU windows are reserved for the
//! shell itself, which is also why invisible strips are 1 px. The Windows
//! port's desktop layer hangs behind the desktop icons and can be drawn the
//! same way: a DIB-section-backed layered window presented through
//! `UpdateLayeredWindow` (the Rainmeter path, the plan's stage 0 fallback
//! if the DirectComposition route fails pixel-perfect transparency). This
//! contract is the shape both take; the hosts land with their window layers.

/// A BGRA canvas the caller writes into and presents.
///
/// `write_bgra` gets rows of 4-byte BGRA pixels (the Windows DIB and the
/// `wl_shm` format both order channels this way), premultiplied by alpha:
/// the pixels come from Mandara's composited frame, so `present` never
/// touches the alpha channel itself.
pub trait CanvasHandle: Send {
    /// Writes a rect of BGRA pixels (`w * h * 4` bytes, row stride `w * 4`).
    fn write_bgra(&mut self, x: u32, y: u32, w: u32, h: u32, pixels: &[u8]) -> crate::Result<()>;

    /// Publishes everything written since the last present. Implementations
    /// batch the damage themselves; a present with no writes is a no-op.
    fn present(&mut self) -> crate::Result<()>;

    /// The canvas's size in pixels.
    fn size(&self) -> (u32, u32);
}

/// Bytes per pixel of every [`CanvasHandle`]: blue, green, red, alpha.
pub const BGRA_BYTES: usize = 4;

/// A rectangle of premultiplied BGRA pixels for one [`CanvasHandle::write_bgra`]
/// call: `width × height` pixels, rows packed at `width * 4` bytes.
///
/// Rows are handed out one at a time ([`Self::row_mut`]), so a painter can
/// only index within a row. The flat offset of a whole canvas
/// (`(y * width + x) * 4`) has nowhere to be written by mistake: the stage 0
/// transparency probe's first run on real hardware stopped at its second row
/// that way — a one-row buffer indexed as if it held the whole canvas —
/// before it had drawn a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BgraRect {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl BgraRect {
    /// A fully transparent rectangle (every byte zero, the only premultiplied
    /// pixel with alpha 0). A zero-sized rectangle holds no bytes.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; Self::byte_len(width, height)],
        }
    }

    /// The rectangle's width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The rectangle's height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The rectangle's size in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Row `y`: exactly `width * 4` bytes, or `None` when `y` is outside.
    pub fn row_mut(&mut self, y: u32) -> Option<&mut [u8]> {
        if y >= self.height {
            return None;
        }
        let stride = Self::stride(self.width);
        Some(&mut self.pixels[y as usize * stride..][..stride])
    }

    /// The pixel at (`x`, `y`) as `[blue, green, red, alpha]`, or `None`
    /// outside the rectangle.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; BGRA_BYTES]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let at = (y as usize * Self::stride(self.width)) + x as usize * BGRA_BYTES;
        Some([
            self.pixels[at],
            self.pixels[at + 1],
            self.pixels[at + 2],
            self.pixels[at + 3],
        ])
    }

    /// Every pixel in the order [`CanvasHandle::write_bgra`] takes them.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Writes the whole rectangle to `canvas` with its top-left corner at
    /// (`x`, `y`). Whether that fits is the canvas's to say.
    pub fn write_to(&self, canvas: &mut dyn CanvasHandle, x: u32, y: u32) -> crate::Result<()> {
        canvas.write_bgra(x, y, self.width, self.height, &self.pixels)
    }

    /// Bytes in one row of a rectangle `width` pixels wide.
    pub fn stride(width: u32) -> usize {
        width as usize * BGRA_BYTES
    }

    fn byte_len(width: u32, height: u32) -> usize {
        (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(BGRA_BYTES))
            .expect("a pixel rectangle's byte count fits in memory")
    }
}

/// Creates software canvases.
pub trait SoftwareCanvasHost {
    /// A canvas of the given pixel size. The host keeps it attached to the
    /// surface it serves (a subsurface on Linux, the layered window's DIB
    /// on Windows).
    fn create_canvas(&self, width: u32, height: u32) -> crate::Result<Box<dyn CanvasHandle>>;
}

#[cfg(test)]
mod tests {
    use super::{BGRA_BYTES, BgraRect, CanvasHandle};

    /// A canvas that only remembers what it was asked to write.
    #[derive(Default)]
    struct Recording {
        size: (u32, u32),
        writes: Vec<(u32, u32, u32, u32, Vec<u8>)>,
    }

    impl CanvasHandle for Recording {
        fn write_bgra(
            &mut self,
            x: u32,
            y: u32,
            w: u32,
            h: u32,
            pixels: &[u8],
        ) -> crate::Result<()> {
            if x + w > self.size.0 || y + h > self.size.1 {
                return Err(crate::PlatformError::Unsupported("outside".into()));
            }
            self.writes.push((x, y, w, h, pixels.to_vec()));
            Ok(())
        }

        fn present(&mut self) -> crate::Result<()> {
            Ok(())
        }

        fn size(&self) -> (u32, u32) {
            self.size
        }
    }

    #[test]
    fn every_row_is_exactly_one_stride_and_nothing_lies_beyond_the_last() {
        for (width, height) in [(0, 0), (1, 1), (3, 2), (480, 1), (1, 480)] {
            let mut rect = BgraRect::new(width, height);
            assert_eq!(
                rect.pixels().len(),
                width as usize * height as usize * BGRA_BYTES,
                "{width}x{height}: the pixel store"
            );
            for y in 0..height {
                assert_eq!(
                    rect.row_mut(y).as_deref().map(<[u8]>::len),
                    Some(BgraRect::stride(width)),
                    "{width}x{height}: row {y}"
                );
            }
            assert!(
                rect.row_mut(height).is_none(),
                "{width}x{height}: no row {height}"
            );
        }
    }

    /// The shape of the S2 probe's crash: a painter that fills row by row,
    /// indexing each row by its own columns, lands every pixel where it
    /// says — with a one-row stride there is no canvas-wide offset to get
    /// wrong.
    #[test]
    fn a_row_by_row_painter_lands_every_pixel_where_it_names_it() {
        let (width, height) = (7u32, 5u32);
        let mut rect = BgraRect::new(width, height);
        for y in 0..height {
            let row = rect.row_mut(y).expect("a row inside the rectangle");
            for x in 0..width {
                let at = x as usize * BGRA_BYTES;
                row[at..at + BGRA_BYTES].copy_from_slice(&[x as u8, y as u8, 0, 255]);
            }
        }
        for y in 0..height {
            for x in 0..width {
                assert_eq!(rect.pixel(x, y), Some([x as u8, y as u8, 0, 255]));
            }
        }
        assert_eq!(rect.pixel(width, 0), None);
        assert_eq!(rect.pixel(0, height), None);
    }

    #[test]
    fn a_new_rectangle_is_transparent_black() {
        let rect = BgraRect::new(4, 3);
        for y in 0..3 {
            for x in 0..4 {
                assert_eq!(rect.pixel(x, y), Some([0, 0, 0, 0]));
            }
        }
    }

    #[test]
    fn write_to_hands_the_canvas_the_rectangle_at_the_asked_corner() {
        let mut rect = BgraRect::new(3, 2);
        rect.row_mut(1).expect("row 1")[0] = 0xEE;
        let mut canvas = Recording {
            size: (10, 10),
            ..Default::default()
        };
        rect.write_to(&mut canvas, 3, 4)
            .expect("the rectangle fits the canvas");
        let [(x, y, w, h, pixels)] = <[_; 1]>::try_from(canvas.writes).expect("one write");
        assert_eq!((x, y, w, h), (3, 4, 3, 2));
        assert_eq!(pixels.len(), 3 * 2 * BGRA_BYTES);
        // Row 1 starts one stride in.
        assert_eq!(pixels[BgraRect::stride(3)], 0xEE);
    }

    #[test]
    fn write_to_leaves_the_bounds_to_the_canvas() {
        let rect = BgraRect::new(6, 6);
        let mut canvas = Recording {
            size: (5, 5),
            ..Default::default()
        };
        assert!(rect.write_to(&mut canvas, 0, 0).is_err());
        assert!(canvas.writes.is_empty(), "a refused write stores nothing");
    }
}
