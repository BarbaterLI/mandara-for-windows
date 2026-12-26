//! The Windows directory layout (the plan's §4.6, P1.6).
//!
//! Config lives under `%APPDATA%` (Roaming — settings follow the user's
//! profile), data and cache under `%LOCALAPPDATA%` (machine-local), and
//! a portable mode moves everything beside the binary when a marker file
//! sits next to it: installs that must leave no trace elsewhere.

use mandara_platform::paths::AppDirs;

/// The marker file's name, next to the binary.
const PORTABLE_MARKER: &str = "mandara-portable.txt";

/// This process's directory layout, with portable mode honoured.
pub fn app_dirs() -> AppDirs {
    if is_portable() {
        let root = program_dir();
        return AppDirs {
            config: root.join("config"),
            data: root.join("data"),
            cache: root.join("cache"),
            state: None,
            runtime: None,
            portable: true,
        };
    }
    let base = |name: &str, fallback: &str| match std::env::var(name) {
        Ok(value) if !value.is_empty() => std::path::PathBuf::from(value),
        _ => program_dir().join(fallback),
    };
    let roaming = base("APPDATA", "Roaming");
    let local = base("LOCALAPPDATA", "Local");
    AppDirs {
        config: roaming.join("mandara"),
        data: local.join("mandara"),
        cache: local.join("mandara").join("cache"),
        state: None,
        runtime: None,
        portable: false,
    }
}

/// Whether a portable marker sits beside the binary.
fn is_portable() -> bool {
    program_dir().join(PORTABLE_MARKER).is_file()
}

/// The directory the running binary lives in (the portable root, and the
/// fallback when the environment has no user profile).
fn program_dir() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()))
        .unwrap_or_default()
}
