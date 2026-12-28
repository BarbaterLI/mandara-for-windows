//! Display geometry over the monitor APIs (the port plan's P2.4): the
//! Windows host of [`mandara_platform::DisplayHost`].
//!
//! The enumeration, `MONITORINFOEXW` reading, DPI and refresh-rate idioms
//! follow `vendor/gpui_windows`' display module (same `windows` crate,
//! same binding shapes). Logical geometry is the physical rect divided by
//! the monitor's effective-DPI scale, which is the quantity Mandara sizes
//! its surfaces in; the pairing with GPUI display ids stays with the
//! window layer (P1.3), as on Linux.

use mandara_platform::display::{DisplayHost, DisplayInfo};
use mandara_platform::surface::Rect;
use mandara_platform::{PlatformError, Result};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW,
    HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::USER_DEFAULT_SCREEN_DPI;

/// The DPI Windows treats as 100% scale (96).
const REFERENCE_DPI: u32 = USER_DEFAULT_SCREEN_DPI;

impl DisplayHost for crate::WindowsPlatform {
    fn displays(&self) -> Result<Vec<DisplayInfo>> {
        displays()
    }
    // subscribe() keeps the default: Linux re-queries per call, and the
    // Windows host does the same — `WM_DISPLAYCHANGE` joins the events
    // window when the window layer wants pushed updates.
}

/// Every display's logical geometry, in the order the system numbers them.
pub fn displays() -> Result<Vec<DisplayInfo>> {
    let mut monitors: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only pushes into the LPARAM's Vec.
    let enumerated = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(monitor_enum_proc),
            LPARAM(&mut monitors as *mut _ as isize),
        )
    };
    if !enumerated.as_bool() {
        return Err(PlatformError::Io(std::io::Error::last_os_error()));
    }
    let mut out = Vec::with_capacity(monitors.len());
    for hmonitor in monitors {
        let info = monitor_info(hmonitor)?;
        let device = info.szDevice;
        let physical = info.monitorInfo.rcMonitor;
        let scale = scale_for(hmonitor)?;
        out.push(DisplayInfo {
            name: wide_array_to_string(&device),
            logical: logical_rect(physical, scale),
            scale,
            refresh_hz: refresh_hz(&device),
        });
    }
    Ok(out)
}

/// The enumeration callback: pushes each monitor handle.
unsafe extern "system" fn monitor_enum_proc(
    hmonitor: HMONITOR,
    _dc: HDC,
    _place: *mut RECT,
    data: LPARAM,
) -> windows::core::BOOL {
    // SAFETY: the LPARAM carries the Vec the enumeration call owns.
    let monitors = data.0 as *mut Vec<HMONITOR>;
    unsafe { (*monitors).push(hmonitor) };
    windows::core::BOOL(1)
}

/// One monitor's `MONITORINFOEXW`, the vendored idiom.
fn monitor_info(hmonitor: HMONITOR) -> Result<MONITORINFOEXW> {
    let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: cbSize is initialized; the cast is the API's documented shape.
    let got = unsafe {
        GetMonitorInfoW(
            hmonitor,
            &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
        )
    };
    if got.as_bool() {
        Ok(info)
    } else {
        Err(PlatformError::Io(std::io::Error::last_os_error()))
    }
}

/// The monitor's effective scale (its DPI over the reference DPI).
fn scale_for(hmonitor: HMONITOR) -> Result<f32> {
    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    // SAFETY: the out pointers are ours. VERIFY(windows 0.62): the
    // binding returns Result (shcore's HRESULT).
    unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }
        .map_err(crate::ffi::err)?;
    Ok(dpi_x as f32 / REFERENCE_DPI as f32)
}

/// The current mode's refresh rate in hertz, when it is reported (0 and 1
/// are the hardware's default rate, not a rate).
fn refresh_hz(device: &[u16; 32]) -> Option<u32> {
    let mut mode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: the device name is the null-terminated `szDevice` from
    // `GetMonitorInfoW`, and `mode.dmSize` is initialized.
    let found =
        unsafe { EnumDisplaySettingsW(pcwstr_of(device), ENUM_CURRENT_SETTINGS, &mut mode) };
    if !found.as_bool() || mode.dmDisplayFrequency <= 1 {
        return None;
    }
    Some(mode.dmDisplayFrequency)
}

/// A `[u16; 32]` wide array read as a string, to its null.
fn wide_array_to_string(chars: &[u16]) -> String {
    let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
    String::from_utf16_lossy(&chars[..end])
}

/// The physical rect divided by the scale: logical desktop coordinates.
fn logical_rect(physical: RECT, scale: f32) -> Rect {
    let scaled = |value: i32| (f64::from(value) / f64::from(scale)).round() as i32;
    Rect::new(
        scaled(physical.left),
        scaled(physical.top),
        scaled(physical.right - physical.left),
        scaled(physical.bottom - physical.top),
    )
}

/// PCWSTR of a fixed wide array that always carries its own null.
fn pcwstr_of(device: &[u16; 32]) -> windows::core::PCWSTR {
    windows::core::PCWSTR(device.as_ptr())
}
