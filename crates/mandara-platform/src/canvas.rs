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

/// Creates software canvases.
pub trait SoftwareCanvasHost {
    /// A canvas of the given pixel size. The host keeps it attached to the
    /// surface it serves (a subsurface on Linux, the layered window's DIB
    /// on Windows).
    fn create_canvas(&self, width: u32, height: u32) -> crate::Result<Box<dyn CanvasHandle>>;
}
