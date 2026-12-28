//! Small shared FFI helpers: wide strings, error conversion and the
//! window-long pointer-width dance (the same one `gpui_windows`' util
//! module does).

use mandara_platform::PlatformError;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::WINDOW_LONG_PTR_INDEX;
use windows::core::{Error, HSTRING, PCWSTR};

/// Converts a `windows` crate error into the platform error type.
pub(crate) fn err(error: Error) -> PlatformError {
    PlatformError::Io(std::io::Error::other(format!("{error}")))
}

/// Owns a wide string for the duration of a call taking `PCWSTR`.
pub(crate) fn wide(text: &str) -> HSTRING {
    HSTRING::from(text)
}

/// The wide null-terminated pointer of an owned string.
pub(crate) fn pcw(text: &str) -> (HSTRING, PCWSTR) {
    let owned = wide(text);
    let ptr = PCWSTR(owned.as_ptr());
    (owned, ptr)
}

// The pointer-width dance from gpui_windows' util.rs: 64-bit uses the
// *PtrW pair, 32-bit falls back to the plain W pair (windows-rs has no
// SetWindowLongPtrW on 32-bit).
#[cfg(target_pointer_width = "64")]
pub(crate) use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW as get_window_long_ptr, SetWindowLongPtrW as set_window_long_ptr,
};

#[cfg(target_pointer_width = "32")]
pub(crate) use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW as get_window_long_ptr, SetWindowLongW as set_window_long_ptr,
};

/// Reads a window's long value (styles, user data).
///
/// `VERIFY(windows 0.62)`: the 32-bit fallback returns `i32`, cast to the
/// pointer-sized return here like `gpui_windows`' helper does.
pub(crate) unsafe fn get_window_long(hwnd: HWND, index: WINDOW_LONG_PTR_INDEX) -> isize {
    unsafe { get_window_long_ptr(hwnd, index) }
}

/// Writes a window's long value.
#[cfg(target_pointer_width = "64")]
pub(crate) unsafe fn set_window_long(
    hwnd: HWND,
    index: WINDOW_LONG_PTR_INDEX,
    value: isize,
) -> isize {
    unsafe { set_window_long_ptr(hwnd, index, value) }
}

#[cfg(target_pointer_width = "32")]
pub(crate) unsafe fn set_window_long(
    hwnd: HWND,
    index: WINDOW_LONG_PTR_INDEX,
    value: isize,
) -> isize {
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::SetWindowLongW(hwnd, index, value as i32) as isize
    }
}
