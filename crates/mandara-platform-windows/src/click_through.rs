//! Click-through via the `WS_EX_TRANSPARENT` extended style (the plan's
//! §4.4, capability 2).
//!
//! Wayland sets per-rect input regions; Windows has no such API for
//! arbitrary regions, so the port toggles the whole window's
//! `WS_EX_TRANSPARENT` bit as the cursor crosses the registered input
//! region's union — visible but not clickable wherever the union does
//! not reach. The window itself must also be layered (`WS_EX_LAYERED`)
//! for its per-pixel alpha to reach the screen; see
//! [`crate::layered_window`].

use mandara_platform::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowPos, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

use crate::ffi::{get_window_long, set_window_long};

/// Turns click-through on or off for a whole window. Takes effect at once;
/// the window keeps its position, size, place in the z-order and focus.
pub fn set(hwnd: HWND, through: bool) -> Result<()> {
    let bit = WS_EX_TRANSPARENT.0;
    let wanted = |style: u32| if through { style | bit } else { style & !bit };
    restyle(hwnd, wanted)
}

/// Whether the window currently passes clicks through.
pub fn is_set(hwnd: HWND) -> bool {
    // SAFETY: the window handle belongs to the caller's process.
    unsafe { (get_window_long(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0) != 0 }
}

/// Makes the window layered (its alpha reaches the screen) and excludes
/// it from the Alt-Tab list and the taskbar — the two extended styles
/// every Mandara surface carries on Windows.
pub fn make_shell_window(hwnd: HWND) -> Result<()> {
    let bits = WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0;
    restyle(hwnd, |style| style | bits)
}

/// Sets the extended style to what `change` makes of the current one, and
/// has the window take notice when that differs. Windows caches a window's
/// styles: a change made with `SetWindowLongPtr` is only guaranteed to
/// apply after a position call that changes nothing but passes
/// `SWP_FRAMECHANGED` — and a call per change, never per frame, keeps a
/// still surface free of work.
fn restyle(hwnd: HWND, change: impl FnOnce(u32) -> u32) -> Result<()> {
    // SAFETY: the window handle belongs to the caller's process.
    let (style, changed) = unsafe {
        let style = get_window_long(hwnd, GWL_EXSTYLE) as u32;
        let changed = change(style);
        if changed != style {
            set_window_long(hwnd, GWL_EXSTYLE, changed as isize);
        }
        (style, changed)
    };
    if changed == style {
        return Ok(());
    }
    // SAFETY: the handle is a window of this process; no move, no size, no
    // z-order change, no activation — only the style cache is refreshed.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
    }
    .map_err(crate::ffi::err)
}
