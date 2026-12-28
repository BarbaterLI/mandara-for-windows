//! The system's light/dark mode (the port plan's P2.4).
//!
//! The mode lives under the Personalize key (a DWORD: 0 is dark, 1 is
//! light) and changes announce themselves as `WM_SETTINGCHANGE` with
//! "ImmersiveColorSet" — which [`crate::events`] already forwards as
//! [`mandara_platform::system::AppearanceEvent`]s. This module is the
//! current-value read those events carry.

use mandara_platform::Result;
use mandara_platform::system::Appearance;
use windows::Win32::Foundation::ERROR_SUCCESS;

/// The Personalize key's path under the current user.
const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
/// Which mode apps follow: 0 dark, 1 light.
const APPS_USE_LIGHT_THEME: &str = "AppsUseLightTheme";

/// Reads the current light/dark mode.
pub fn appearance() -> Result<Appearance> {
    Ok(if light_mode() {
        Appearance::Light
    } else {
        Appearance::Dark
    })
}

/// Whether apps follow the light theme. A machine without the value (a
/// fresh profile predating the setting) follows light: that was the
/// default before the setting existed.
pub fn light_mode() -> bool {
    personalize_dword(APPS_USE_LIGHT_THEME).unwrap_or(1) != 0
}

/// Reads one DWORD from the Personalize key.
fn personalize_dword(name: &str) -> Option<u32> {
    // SAFETY: every call below takes our own strings, handles and buffers.
    unsafe {
        let (owned, subkey) = crate::ffi::pcw(PERSONALIZE_KEY);
        let mut opened = windows::Win32::System::Registry::HKEY::default();
        let result = windows::Win32::System::Registry::RegCreateKeyExW(
            windows::Win32::System::Registry::HKEY_CURRENT_USER,
            subkey,
            None,
            None,
            windows::Win32::System::Registry::REG_OPTION_NON_VOLATILE,
            windows::Win32::System::Registry::KEY_READ,
            None,
            &mut opened,
            None,
        );
        drop(owned);
        if result != ERROR_SUCCESS {
            return None;
        }
        let (owned_value, value) = crate::ffi::pcw(name);
        let mut data = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let read = windows::Win32::System::Registry::RegQueryValueExW(
            opened,
            value,
            None,
            None,
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut size),
        );
        drop(owned_value);
        let _ = windows::Win32::System::Registry::RegCloseKey(opened);
        // The binding returns WIN32_ERROR itself (0.62's shape for this
        // one); success is the zero code.
        if read == ERROR_SUCCESS {
            Some(data)
        } else {
            None
        }
    }
}
