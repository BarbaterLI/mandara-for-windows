//! Crash restart through the Restart Manager (the plan's P1.5).
//!
//! Linux keeps the process alive itself (panics unwind behind the plugin
//! guard and the PAM conversation) with a supervisor for the rest; Windows
//! restarts a registered process when it dies or the machine reboots
//! after installing an update — the platform's own mechanism, so nothing
//! of Mandara's watches for its own death.
//!
//! `VERIFY(windows 0.62)`: `RegisterApplicationRestart` is expected in
//! `Win32::System::RestartManager` (feature `Win32_System_RestartManager`);
//! if the module path differs at the first Windows compile, only the
//! import moves.

use mandara_platform::Result;

use crate::ffi;

/// Flags: restart neither after a patch-induced reboot (the updater
/// handles those itself) nor on a hang (the resource budget watches for
/// hangs; a restart would hide them).
const RESTART_FLAGS: u32 = 1 /* RESTART_NO_PATCH */ | 8 /* RESTART_NO_HANG */;

/// Registers this process for restart by the Restart Manager. `args` is
/// the command line to restart with; an empty one restarts with no
/// arguments.
pub fn register_restart(args: &str) -> Result<()> {
    let (owned, command) = ffi::pcw(args);
    // SAFETY: the command string is null-terminated for the duration of
    // the call; the flags are plain values.
    let registered = unsafe { windows::Win32::System::RestartManager::RegisterApplicationRestart(command, RESTART_FLAGS) };
    drop(owned);
    registered.map_err(ffi::err)
}
