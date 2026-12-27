//! Power and battery contracts (the port plan's P2.4 first service batch).
//!
//! Linux reads UPower over D-Bus and sleeps through logind; Windows has one
//! call for the whole status (`GetSystemPowerStatus`) plus notifications
//! (`WM_POWERBROADCAST`) that arrive through the events window
//! ([`crate::system::SystemEvents`]'s host carries them when it gains
//! power events). The contract states the query both platforms answer.

use std::time::Duration;

/// One system battery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryState {
    /// Charge in percent (0–100).
    pub percent: u8,
    /// Whether the battery is being charged.
    pub charging: bool,
    /// Seconds the battery still lasts at the current drain, when the
    /// platform knows it.
    pub time_left: Option<Duration>,
}

/// The machine's power situation, as the shell's battery and power plugins
/// present it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerStatus {
    /// Whether the machine is drawing from an outlet.
    pub on_ac: bool,
    /// The system battery, when there is one (a desktop has none).
    pub battery: Option<BatteryState>,
}

/// Reads the power status. Called on demand — the resident updates come
/// through events, never a poll.
pub trait PowerHost {
    fn power_status(&self) -> crate::Result<PowerStatus>;
}
