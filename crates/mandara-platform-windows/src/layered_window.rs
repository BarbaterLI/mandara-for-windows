//! The software layered window (the plan's §4.4 capability 1, the
//! Rainmeter path): a `WS_EX_LAYERED` window whose pixels come from a
//! top-down 32-bit DIB section presented through `UpdateLayeredWindow`
//! with `ULW_ALPHA` and a premultiplied-alpha `AC_SRC_ALPHA` blend.
//!
//! This is the stage 0 fallback for pixel-perfect transparency: every
//! frame is read back from a memory bitmap, which costs a copy but is
//! the technique fifteen years of wallpaper engines and Rainmeter skins
//! have run on. The DirectComposition route (no readback) is the
//! primary plan and lands in `vendor/gpui_windows`.
//!
//! `VERIFY(windows 0.62)`: the GDI and `UpdateLayeredWindow` binding
//! shapes (which parameters are `Option<_>`, and the module of
//! `BLENDFUNCTION`) are the ones to confirm at the first Windows
//! compile.

use mandara_platform::canvas::CanvasHandle;
use mandara_platform::{PlatformError, Result};
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ULW_ALPHA,
    UpdateLayeredWindow,
};

use crate::ffi;

/// Bits per pixel of the DIB: the only format `UpdateLayeredWindow`
/// blends with `AC_SRC_ALPHA`.
const BPP: u16 = 32;

/// Puts the window always-on-top (the band Mandara's shell surfaces
/// occupy), without activating or moving it.
pub fn keep_on_top(hwnd: HWND) -> Result<()> {
    // SAFETY: the handle is a window of this process; no move, no size,
    // no activation — only the z-order.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    }
    .map_err(ffi::err)
}

/// A DIB-backed software canvas presented onto a layered window.
///
/// SAFETY for Send: GDI objects have thread affinity while borrowed, but
/// moving ownership of the whole canvas (all its handles together) between
/// threads is safe — only one thread holds it at a time.
pub struct SoftwareLayeredCanvas {
    hwnd: HWND,
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl SoftwareLayeredCanvas {
    /// Creates the canvas behind an already-layered window of `width` ×
    /// `height` pixels. A failed creation leaves no device context or
    /// bitmap behind.
    pub fn new(hwnd: HWND, width: i32, height: i32) -> Result<Self> {
        if width <= 0 || height <= 0 {
            return Err(PlatformError::Unsupported(format!(
                "a layered window's canvas needs a size, not {width}x{height}"
            )));
        }
        // SAFETY: a borrowed screen DC, returned before this returns. None
        // (no screen to lend one) is fine: a DIB section does not use it.
        let screen = unsafe { GetDC(None) };
        let borrowed = (!screen.is_invalid()).then_some(screen);
        // SAFETY: any DC can host a DIB section; the binding returns the
        // handle plainly, null when it failed.
        let dc = unsafe { CreateCompatibleDC(borrowed) };
        let made = Self::with_dc(hwnd, width, height, dc, borrowed);
        // SAFETY: the screen DC was borrowed and is returned here.
        if let Some(screen) = borrowed {
            unsafe {
                let _ = ReleaseDC(None, screen);
            }
        }
        match made {
            Ok(canvas) => Ok(canvas),
            Err(err) => {
                // SAFETY: the DC is ours and nothing is selected into it that
                // has to be restored.
                unsafe {
                    let _ = DeleteDC(dc);
                }
                Err(err)
            }
        }
    }

    /// The part of [`Self::new`] that needs the memory `dc`: the DIB section
    /// behind the pixels, selected into it.
    fn with_dc(hwnd: HWND, width: i32, height: i32, dc: HDC, screen: Option<HDC>) -> Result<Self> {
        if dc.is_invalid() {
            return Err(PlatformError::Io(std::io::Error::other(
                "could not create the layered window's memory device context",
            )));
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                // Negative height: a top-down DIB, the row order pixels
                // are written in.
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: BPP,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
        // SAFETY: the info struct is initialized; the bits pointer is ours.
        let bitmap = unsafe { CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, None, 0) }
            .map_err(ffi::err)?;
        // SAFETY: the DC and bitmap are owned by us; the binding returns
        // the replaced object plainly, and it is restored on drop.
        let previous = unsafe { SelectObject(dc, bitmap.into()) };
        Ok(Self {
            hwnd,
            dc,
            bitmap,
            previous,
            bits: bits as *mut u8,
            width,
            height,
        })
    }
}

// SAFETY: see the struct's doc comment.
unsafe impl Send for SoftwareLayeredCanvas {}

impl CanvasHandle for SoftwareLayeredCanvas {
    fn write_bgra(&mut self, x: u32, y: u32, w: u32, h: u32, pixels: &[u8]) -> Result<()> {
        let expected = w as usize * h as usize * 4;
        if pixels.len() != expected {
            return Err(PlatformError::Io(std::io::Error::other(format!(
                "canvas write of {w}x{h} expects {expected} bytes, got {}",
                pixels.len()
            ))));
        }
        let stride = self.width as usize * 4;
        let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
        if x + w > self.width as usize || y + h > self.height as usize {
            return Err(PlatformError::Io(std::io::Error::other(format!(
                "canvas write of {w}x{h} at ({x}, {y}) exceeds {}x{}",
                self.width, self.height
            ))));
        }
        // SAFETY: the DIB is `width × height` 32-bit pixels; both rects are
        // bounds-checked above, and the source slice is the checked length.
        unsafe {
            for row in 0..h {
                let source = pixels.as_ptr().add(row * w * 4);
                let target = self.bits.add((y + row) * stride + x * 4);
                std::ptr::copy_nonoverlapping(source, target, w * 4);
            }
        }
        Ok(())
    }

    fn present(&mut self) -> Result<()> {
        // The function's fields are u8; the AC_ constants are u32.
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let source = POINT { x: 0, y: 0 };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        // SAFETY: the window, DC and bitmap are owned; the blend function
        // is the documented premultiplied-alpha pair for ULW_ALPHA.
        let updated = unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                None,
                Some(&size),
                Some(self.dc),
                Some(&source),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        };
        updated.map_err(ffi::err)
    }

    fn size(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }
}

impl Drop for SoftwareLayeredCanvas {
    fn drop(&mut self) {
        // SAFETY: restore the DC's previous object, then delete the DC and
        // the bitmap — the ownership order GDI requires.
        unsafe {
            let _ = SelectObject(self.dc, self.previous);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}
