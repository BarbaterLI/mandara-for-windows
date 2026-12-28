//! Mounting a window behind the desktop icons (the plan's §4.4,
//! capability 4) — the Lively Wallpaper technique: ask the desktop to
//! build its wallpaper stack (message `0x052C` to `Progman`), which
//! spawns a `WorkerW` between `Progman` and the icons' host
//! (`SHELLDLL_DefView`); a window parented onto that `WorkerW` sits
//! behind the icons and in front of the wallpaper, exactly where
//! Mandara's desktop layer belongs.
//!
//! Windows 11 24H2 changed the desktop window structure; if the walk
//! below finds nothing, this reports that plainly instead of guessing —
//! the port plan carries the 24H2 case as its own stage 0 check.
//!
//! `VERIFY(windows 0.62)`: the `FindWindow`-family calls are written
//! against the Result-returning binding shapes.

use mandara_platform::{PlatformError, Result};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, SMTO_NORMAL, SendMessageTimeoutW, SetParent,
};
use windows::core::{PCWSTR, w};

use crate::ffi;

/// The desktop's private "build your wallpaper stack" message (undocumented,
/// stable since Windows 7, used by every wallpaper engine).
const DESKTOP_WALLPAPER_ARRANGE: u32 = 0x052C;
/// How long the desktop gets to answer, in milliseconds — long enough for
/// the stack to settle, short enough that a busy desktop cannot stall the
/// shell's startup.
const PROGMAN_TIMEOUT_MS: u32 = 2_000;

/// Parents `surface` to the `WorkerW` behind the desktop icons.
pub fn attach(surface: HWND) -> Result<()> {
    // SAFETY: the class name is a null-terminated literal; the window
    // name is a null pointer, the Param-PCWSTR idiom of the bindings.
    let progman = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }.map_err(ffi::err)?;
    let mut arranged = 0usize;
    // SAFETY: a window found by class; the out pointer is ours.
    let sent = unsafe {
        SendMessageTimeoutW(
            progman,
            DESKTOP_WALLPAPER_ARRANGE,
            WPARAM(0),
            LPARAM(0),
            SMTO_NORMAL,
            PROGMAN_TIMEOUT_MS,
            Some(&mut arranged as *mut usize),
        )
    };
    // SendMessageTimeoutW returns an LRESULT; zero means it could not be
    // delivered.
    if sent.0 == 0 {
        return Err(PlatformError::Io(std::io::Error::other(
            "the desktop did not answer the wallpaper-stack message",
        )));
    }
    // SAFETY: as above.
    let icons = unsafe { FindWindowExW(None, None, w!("SHELLDLL_DefView"), PCWSTR::null()) }
        .map_err(ffi::err)?;
    // SAFETY: as above; the WorkerW after the icons' host is the layer
    // behind them.
    let behind_icons = unsafe { FindWindowExW(None, Some(icons), w!("WorkerW"), PCWSTR::null()) }
        .map_err(ffi::err)?;
    if behind_icons.is_invalid() {
        return Err(PlatformError::Unsupported(
            "no WorkerW behind the desktop icons — Windows 11 24H2's new desktop structure; see the port plan's stage 0 check".into(),
        ));
    }
    // SAFETY: both handles are the windows the walk just found.
    unsafe { SetParent(surface, Some(behind_icons)) }.map_err(ffi::err)?;
    Ok(())
}
