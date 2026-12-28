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
use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, WS_EX_LAYERED, WS_EX_TRANSPARENT};

use crate::ffi::{get_window_long, set_window_long};

/// Turns click-through on or off for a whole window.
pub fn set(hwnd: HWND, through: bool) -> Result<()> {
    // SAFETY: the window handle belongs to the caller's process.
    unsafe {
        let style = get_window_long(hwnd, GWL_EXSTYLE) as u32;
        let changed = if through {
            style | WS_EX_TRANSPARENT.0
        } else {
            style & !WS_EX_TRANSPARENT.0
        };
        if changed != style {
            set_window_long(hwnd, GWL_EXSTYLE, changed as isize);
        }
    }
    Ok(())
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
    // SAFETY: the window handle belongs to the caller's process.
    unsafe {
        let style = get_window_long(hwnd, GWL_EXSTYLE) as u32;
        let wanted =
            style | WS_EX_LAYERED.0 | windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW.0;
        if wanted != style {
            set_window_long(hwnd, GWL_EXSTYLE, wanted as isize);
        }
    }
    Ok(())
}
