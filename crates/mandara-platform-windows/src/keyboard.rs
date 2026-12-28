//! Keyboard layouts (the port plan's P2.4): the Windows host of
//! [`mandara_platform::KeyboardLayoutsHost`].
//!
//! Windows carries the layouts itself: `GetKeyboardLayoutList` enumerates
//! the `HKL`s, their low word is the language id whose localized name
//! `GetLocaleInfoW` spells, and `ActivateKeyboardLayout` makes one active.
//! The contract's `id` is the `HKL` as an integer, handed out only by this
//! module.
//!
//! `VERIFY(windows 0.62)`: the `GetKeyboardLayoutList` /
//! `ActivateKeyboardLayout` / `GetLocaleInfoW` parameter shapes (Option
//! slots, i32 counts, and the returned handle) are the notes to settle at
//! the first Windows compile; none of them appears in the vendored
//! gpui_windows source to copy from.

use crate::ffi;
use mandara_platform::keyboard::KeyboardLayout;
use mandara_platform::{PlatformError, Result};
use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SLANGUAGE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ACTIVATE_KEYBOARD_LAYOUT_FLAGS, ActivateKeyboardLayout, GetKeyboardLayoutList, HKL,
};

impl mandara_platform::KeyboardLayoutsHost for crate::WindowsPlatform {
    fn keyboard_layouts(&self) -> Result<Vec<KeyboardLayout>> {
        layouts()
    }

    fn activate_keyboard_layout(&self, layout: &KeyboardLayout) -> Result<()> {
        activate(layout)
    }
}

/// Every installed layout, in the system's order.
pub fn layouts() -> Result<Vec<KeyboardLayout>> {
    // SAFETY: the sizing call takes no buffer.
    let count = unsafe { GetKeyboardLayoutList(None) };
    if count <= 0 {
        return Ok(Vec::new());
    }
    let mut handles: Vec<HKL> = vec![HKL(std::ptr::null_mut()); count as usize];
    // SAFETY: the slice is sized by the count above.
    let got = unsafe { GetKeyboardLayoutList(Some(&mut handles)) };
    if got <= 0 {
        return Err(PlatformError::Io(std::io::Error::last_os_error()));
    }
    Ok(handles
        .into_iter()
        .take(got as usize)
        .map(|hkl| KeyboardLayout {
            id: hkl.0 as usize,
            name: layout_name(hkl),
        })
        .collect())
}

/// Makes `layout` the active one.
pub fn activate(layout: &KeyboardLayout) -> Result<()> {
    // SAFETY: the id came from a layout this module handed out; the
    // binding takes the HKL pointer newtype and the no-flag constants
    // value.
    let hkl = HKL(layout.id as *mut _);
    unsafe { ActivateKeyboardLayout(hkl, ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0)) }.map_err(ffi::err)?;
    Ok(())
}

/// A layout's display name ("العربية", "English (United States)"): the
/// language id's localized name.
fn layout_name(hkl: HKL) -> String {
    // The HKL's low word is the language id (SORT_DEFAULT is 0, so the
    // LANGID is the LCID).
    let lcid = u32::from(hkl.0 as u16);
    // SAFETY: the sizing call takes a null buffer.
    let needed = unsafe { GetLocaleInfoW(lcid, LOCALE_SLANGUAGE, None) };
    if needed <= 0 {
        return format!("layout {lcid:04x}");
    }
    let mut buffer = vec![0u16; needed as usize];
    // SAFETY: the buffer is sized by the probe; the binding takes the
    // slice (its length is the count) and writes its null inside it.
    let got = unsafe { GetLocaleInfoW(lcid, LOCALE_SLANGUAGE, Some(&mut buffer)) };
    if got <= 0 {
        return format!("layout {lcid:04x}");
    }
    String::from_utf16_lossy(&buffer[..got as usize - 1])
}
