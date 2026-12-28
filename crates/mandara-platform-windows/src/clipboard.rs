//! The system clipboard behind the Win32 clipboard API (the plan's P2.4
//! clipboard service). Its changes are reported by [`crate::events`] as
//! [`ClipboardEvent`]s; this module is the transfer itself.
//!
//! The clipboard is a shared, briefly locked resource: another process
//! may hold it for a moment (a password manager, a screenshot tool), so
//! every transfer retries the lock for a short while before reporting the
//! failure — it never spins: ten-millisecond retries for at most half a
//! second is the whole cost of a busy clipboard.

use std::time::{Duration, Instant};

use mandara_platform::clipboard::{ImageBytes, dib_to_image};
use mandara_platform::{ClipboardHost, PlatformError, Result};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT, CLIPBOARD_FORMAT};

use crate::ffi;

/// How long to keep retrying a busy clipboard, in total.
const LOCK_WAIT: Duration = Duration::from_millis(500);
/// How long between the retries.
const LOCK_RETRY: Duration = Duration::from_millis(10);

impl ClipboardHost for crate::WindowsPlatform {
    fn read_text(&self) -> Result<Option<String>> {
        let _open = ClipboardLock::acquire()?;
        let Some(bytes) = clipboard_bytes(CF_UNICODETEXT)? else {
            return Ok(None);
        };
        // The text is a null-terminated UTF-16 string; the terminator (and
        // whatever the block pads it with) stops the string.
        let (units, _odd) = bytes.as_chunks::<2>();
        let end = units
            .iter()
            .position(|pair| *pair == [0, 0])
            .unwrap_or(units.len());
        let words: Vec<u16> = units[..end]
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        Ok(Some(String::from_utf16_lossy(&words)))
    }

    fn write_text(&self, text: &str) -> Result<()> {
        // The lock comes first: the block is ours to free until the system
        // takes it, and an empty-handed open leaves nothing to free.
        let _open = ClipboardLock::acquire()?;
        // The string with its terminator, as UTF-16 bytes.
        let bytes: Vec<u8> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }.map_err(ffi::err)?;
        // SAFETY: the block was just allocated with that many bytes.
        let target = unsafe { GlobalLock(memory) } as *mut u8;
        if target.is_null() {
            let _ = unsafe { GlobalFree(Some(memory)) };
            return Err(PlatformError::Io(std::io::Error::last_os_error()));
        }
        // SAFETY: the block holds `bytes.len()` bytes and is locked here.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len()) };
        // `GlobalUnlock` reports FALSE when the lock count reaches zero —
        // its success — which the binding turns into an `Err`: the result
        // is not a failure signal, so it goes unread.
        // SAFETY: the block is the one locked above.
        let _ = unsafe { GlobalUnlock(memory) };
        // SAFETY: the clipboard is open (the guard above).
        if let Err(err) = unsafe { EmptyClipboard() } {
            let _ = unsafe { GlobalFree(Some(memory)) };
            return Err(ffi::err(err));
        }
        // SAFETY: the clipboard is open; the block is unlocked and sized.
        // From here the system owns the memory.
        unsafe { SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0))) }
            .map_err(ffi::err)?;
        Ok(())
    }

    fn read_image(&self) -> Result<Option<ImageBytes>> {
        let _open = ClipboardLock::acquire()?;
        let Some(bytes) = clipboard_bytes(CF_DIB)? else {
            return Ok(None);
        };
        Ok(dib_to_image(&bytes))
    }
}

/// The clipboard's data in `format`, copied out while the clipboard is
/// open; `None` when it does not hold that format.
fn clipboard_bytes(format: CLIPBOARD_FORMAT) -> Result<Option<Vec<u8>>> {
    // SAFETY: the clipboard is open (the caller's guard).
    if unsafe { IsClipboardFormatAvailable(format.0 as u32) }.is_err() {
        return Ok(None);
    }
    // SAFETY: as above; the handle is the clipboard's own memory.
    let data = unsafe { GetClipboardData(format.0 as u32) }.map_err(ffi::err)?;
    let memory = HGLOBAL(data.0);
    // SAFETY: the memory is the clipboard's, valid while the clipboard
    // is open; the lock count is decremented right after the copy.
    let pointer = unsafe { GlobalLock(memory) } as *const u8;
    if pointer.is_null() {
        return Err(PlatformError::Io(std::io::Error::last_os_error()));
    }
    // SAFETY: as above.
    let size = unsafe { GlobalSize(memory) };
    // SAFETY: `size` bytes are readable behind the locked pointer.
    // SAFETY: as above; `size` bytes are readable behind the locked pointer.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, size) }.to_vec();
    // SAFETY: the memory is the one locked above.
    let _ = unsafe { GlobalUnlock(memory) };
    Ok(Some(bytes))
}

/// The clipboard opened, and closed when the guard goes out of scope.
struct ClipboardLock;

impl ClipboardLock {
    /// Opens the clipboard, retrying while another process holds it.
    fn acquire() -> Result<Self> {
        let began = Instant::now();
        loop {
            // SAFETY: no owner window: the clipboard associates with this
            // task for the guard's lifetime.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            if began.elapsed() >= LOCK_WAIT {
                return Err(PlatformError::Io(std::io::Error::last_os_error()));
            }
            std::thread::sleep(LOCK_RETRY);
        }
    }
}

impl Drop for ClipboardLock {
    fn drop(&mut self) {
        // SAFETY: the clipboard is open, by construction.
        let _ = unsafe { CloseClipboard() };
    }
}
