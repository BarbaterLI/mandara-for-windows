//! Power and battery over `GetSystemPowerStatus` (the port plan's P2.4).
//!
//! Linux reads UPower over D-Bus and its change signals; Windows answers
//! the whole status in one call, and the shell queries it on demand (break
//! reminders, the battery widget) — a resident poll would break the
//! resource-discipline rule. Power *events* (going on battery, the
//! battery-low warning) arrive as `WM_POWERBROADCAST` on the events window
//! and join [`crate::events`] when the power plugin needs them.

use std::time::Duration;

use mandara_platform::power::{BatteryState, PowerStatus};
use mandara_platform::{PlatformError, Result};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// `BatteryFlag`: no system battery (a desktop).
const BATTERY_FLAG_NO_BATTERY: u8 = 128;
/// `BatteryFlag`: charging.
const BATTERY_FLAG_CHARGING: u8 = 8;
/// `BatteryLifePercent` / `BatteryLifeTime`'s "unknown" value.
const UNKNOWN: u8 = 255;

/// The machine's power status in one call.
pub fn status() -> Result<PowerStatus> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: the struct is ours and fully out; the binding returns a
    // Result (0.62's shape for the BOOL-returning status calls).
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return Err(PlatformError::Io(std::io::Error::last_os_error()));
    }
    let battery = if status.BatteryFlag & BATTERY_FLAG_NO_BATTERY != 0 {
        None
    } else {
        Some(BatteryState {
            // 255 means unknown: the battery exists but its charge is not
            // reported; show full rather than a nonsense 255%.
            percent: if status.BatteryLifePercent == UNKNOWN {
                100
            } else {
                status.BatteryLifePercent.min(100)
            },
            charging: status.BatteryFlag & BATTERY_FLAG_CHARGING != 0,
            time_left: if status.BatteryLifeTime == u32::MAX {
                None
            } else {
                Some(Duration::from_secs(u64::from(status.BatteryLifeTime)))
            },
        })
    };
    Ok(PowerStatus {
        on_ac: status.ACLineStatus == 1,
        battery,
    })
}
