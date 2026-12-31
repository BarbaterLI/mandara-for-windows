//! Mounting a window behind the desktop icons (the plan's §4.4,
//! capability 4) — the Lively Wallpaper technique: ask the desktop to
//! build its wallpaper stack (message `0x052C` to `Progman`), which
//! spawns a `WorkerW` between `Progman` and the icons' host
//! (`SHELLDLL_DefView`); a window parented onto that `WorkerW` sits
//! behind the icons and in front of the wallpaper, exactly where
//! Mandara's desktop layer belongs.
//!
//! The icons' host is a *child* of a top-level `WorkerW` (of `Progman`
//! before the stack is built), so the walk looks for the `DefView` among
//! each desktop window's children, never among top-level windows. Windows
//! 11 24H2 changed the desktop window structure; when the walk finds no
//! layer, the error carries the desktop's windows as they are, so one run
//! on the real machine says what is there instead of a guess.
//!
//! `VERIFY(windows 0.62)`: the `FindWindow`-family calls are written
//! against the Result-returning binding shapes.

use mandara_platform::{PlatformError, Result};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GW_CHILD, GW_HWNDNEXT, GetClassNameW, GetWindow,
    GetWindowRect, IsWindowVisible, SMTO_NORMAL, SendMessageTimeoutW, SetParent,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::ffi;

/// The desktop's private "build your wallpaper stack" message (undocumented,
/// stable since Windows 7, used by every wallpaper engine).
const DESKTOP_WALLPAPER_ARRANGE: u32 = 0x052C;
/// How long the desktop gets to answer, in milliseconds — long enough for
/// the stack to settle, short enough that a busy desktop cannot stall the
/// shell's startup.
const PROGMAN_TIMEOUT_MS: u32 = 2_000;
/// Room for a window class name, characters.
const CLASS_NAME_CHARS: usize = 128;
/// The desktop's two top-level window classes, between them everything the
/// mount walks.
const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];

/// Parents `surface` to the layer behind the desktop icons: the `WorkerW`
/// below the icons' host in the z-order, or — on a desktop without one
/// (Windows 11 24H2) — `Progman`, which is behind the host all the same.
/// The window keeps its size; its origin becomes the desktop's.
pub fn attach(surface: HWND) -> Result<()> {
    // SAFETY: the class name is a null-terminated literal; the window
    // name is a null pointer, the Param-PCWSTR idiom of the bindings.
    let progman = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }.map_err(|_| {
        no_desktop("there is no Progman window: this session's desktop is not Explorer's")
    })?;
    // Ask the desktop to build its wallpaper stack. Best-effort: the
    // message is undocumented and Progman's answer to it is not a status;
    // whether a layer behind the icons exists is the walk's to say.
    let mut answer = 0usize;
    // SAFETY: a window found by class; the out pointer is ours.
    unsafe {
        SendMessageTimeoutW(
            progman,
            DESKTOP_WALLPAPER_ARRANGE,
            WPARAM(0),
            LPARAM(0),
            SMTO_NORMAL,
            PROGMAN_TIMEOUT_MS,
            Some(&mut answer),
        )
    };
    let Some(icons) = icons_host() else {
        return Err(no_desktop(
            "no desktop window holds the icons (a SHELLDLL_DefView): the desktop is not Explorer's, or this is Windows 11 24H2's new desktop structure",
        ));
    };
    // SAFETY: as above; the WorkerW after the icons' host is the layer
    // behind them. A desktop without it still has Progman behind the host.
    let behind = unsafe { FindWindowExW(None, Some(icons), w!("WorkerW"), PCWSTR::null()) }
        .unwrap_or(progman);
    // SAFETY: both handles are windows the walk just found.
    unsafe { SetParent(surface, Some(behind)) }.map_err(ffi::err)?;
    Ok(())
}

/// A mount failure that says what the desktop looks like.
fn no_desktop(what: &str) -> PlatformError {
    PlatformError::Unsupported(format!(
        "{what}. The desktop's windows, top of the z-order first:\n{}",
        describe_desktop()
    ))
}

/// The top-level window holding the desktop icons, when the desktop has
/// them: the `WorkerW` (or `Progman`) with a `SHELLDLL_DefView` child.
fn icons_host() -> Option<HWND> {
    let mut found: Option<HWND> = None;
    // SAFETY: `found` outlives the enumeration; the callback reads a
    // window's class and looks for one child of it.
    let _ = unsafe {
        EnumWindows(
            Some(record_icons_host),
            LPARAM(std::ptr::from_mut(&mut found) as isize),
        )
    };
    found
}

/// `EnumWindows`'s visitor for [`icons_host`]: stops at the first desktop
/// window with the icons' view among its children.
unsafe extern "system" fn record_icons_host(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: the pointer is `icons_host`'s `found`, alive for the
    // enumeration.
    let found = unsafe { &mut *(lparam.0 as *mut Option<HWND>) };
    if !is_desktop_window(hwnd) {
        return BOOL(1);
    }
    // SAFETY: the class name is a null-terminated literal; the search
    // looks at this window's children only.
    let icons = unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), PCWSTR::null()) };
    if icons.is_ok() {
        *found = Some(hwnd);
        return BOOL(0);
    }
    BOOL(1)
}

/// Whether the window is one of the desktop's own (`Progman`, `WorkerW`).
fn is_desktop_window(hwnd: HWND) -> bool {
    DESKTOP_CLASSES.contains(&class_name(hwnd).as_str())
}

/// A window's class name; empty when there is none left to read.
pub fn class_name(hwnd: HWND) -> String {
    let mut name = [0u16; CLASS_NAME_CHARS];
    // SAFETY: the buffer is ours; the binding takes it by slice.
    let got = unsafe { GetClassNameW(hwnd, &mut name) };
    if got > 0 {
        String::from_utf16_lossy(&name[..got as usize])
    } else {
        String::new()
    }
}

/// The desktop's windows as the mount sees them — every top-level
/// `Progman` and `WorkerW`, top of the z-order first, each with its
/// visibility, rectangle and its children's classes — for the log when a
/// mount fails and the question is what the desktop offered instead.
pub fn describe_desktop() -> String {
    let mut lines = Vec::new();
    // SAFETY: `lines` outlives the enumeration.
    let _ = unsafe {
        EnumWindows(
            Some(describe_desktop_window),
            LPARAM(std::ptr::from_mut(&mut lines) as isize),
        )
    };
    if lines.is_empty() {
        lines.push(String::from("(no Progman or WorkerW window at all)"));
    }
    lines.join("\n")
}

/// `EnumWindows`'s visitor for [`describe_desktop`].
unsafe extern "system" fn describe_desktop_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: the pointer is `describe_desktop`'s `lines`, alive for the
    // enumeration.
    let lines = unsafe { &mut *(lparam.0 as *mut Vec<String>) };
    if !is_desktop_window(hwnd) {
        return BOOL(1);
    }
    // SAFETY: the handle came from the enumeration a moment ago; the
    // rectangle is ours.
    let mut frame = RECT::default();
    let rect = if unsafe { GetWindowRect(hwnd, &mut frame) }.is_ok() {
        format!(
            "{}x{} at ({}, {})",
            frame.right - frame.left,
            frame.bottom - frame.top,
            frame.left,
            frame.top
        )
    } else {
        String::from("no rectangle")
    };
    // SAFETY: the handle is a window; its first child and each next
    // sibling come back plainly, an error when there is none.
    let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
    let mut children = Vec::new();
    let mut child = unsafe { GetWindow(hwnd, GW_CHILD) };
    while let Ok(handle) = child {
        children.push(class_name(handle));
        child = unsafe { GetWindow(handle, GW_HWNDNEXT) };
    }
    lines.push(format!(
        "{} visible={visible} {rect} children=[{}]",
        class_name(hwnd),
        children.join(", ")
    ));
    BOOL(1)
}
