//! Idle time over `GetLastInputInfo` (the port plan's P2.4).
//!
//! Linux asks the compositor's idle protocol; Windows answers from the
//! session's own input state. A query, not a poll: the shell asks when it
//! needs the number.

use std::time::Duration;

use mandara_platform::{PlatformError, Result};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// How long since the last user input in this session.
pub fn idle_for() -> Result<Duration> {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: the struct is fully initialized and ours.
    // VERIFY(windows 0.62): the binding returns BOOL.
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return Err(PlatformError::Io(std::io::Error::last_os_error()));
    }
    // SAFETY: no pointers; the 64-bit tick's low word is the 32-bit tick
    // space dwTime lives in, and the wrapping subtraction survives the
    // 49-day tick wraparound.
    let now = unsafe { GetTickCount64() } as u32;
    Ok(Duration::from_millis(u64::from(
        now.wrapping_sub(info.dwTime),
    )))
}
