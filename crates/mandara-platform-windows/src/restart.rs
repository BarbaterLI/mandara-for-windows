//! Crash restart through the Restart Manager (the plan's P1.5).
//!
//! Linux keeps the process alive itself (panics unwind behind the plugin
//! guard and the PAM conversation) with a supervisor for the rest; Windows
//! restarts a registered process when it dies or the machine reboots
//! after installing an update — the platform's own mechanism, so nothing
//! of Mandara's watches for its own death.
//!
//! The binding lives in `Win32::System::Recovery` (the RestartManager
//! module holds only the Rm* session calls).

use mandara_platform::Result;

use crate::ffi;

/// Flags: restart neither after a patch-induced reboot (the updater
/// handles those itself) nor on a hang (the resource budget watches for
/// hangs; a restart would hide them).
use windows::Win32::System::Recovery::{RESTART_NO_HANG, RESTART_NO_PATCH};

/// Registers this process for restart by the Restart Manager. `args` is
/// the command line to restart with; an empty one restarts with no
/// arguments.
pub fn register_restart(args: &str) -> Result<()> {
    let (owned, command) = ffi::pcw(args);
    // SAFETY: the command string is null-terminated for the duration of
    // the call; the flags are plain values.
    let registered = unsafe {
        windows::Win32::System::Recovery::RegisterApplicationRestart(
            command,
            RESTART_NO_PATCH | RESTART_NO_HANG,
        )
    };
    drop(owned);
    registered.map_err(ffi::err)
}
