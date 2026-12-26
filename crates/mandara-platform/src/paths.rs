//! Directory layout contract.
//!
//! Linux resolves through XDG (`mandara-config/src/paths.rs`):
//! `~/.config/mandara`, `~/.local/share/mandara`, `~/.cache/mandara`. The
//! Windows layout follows the plan's §4.6: `%APPDATA%\mandara` (Roaming,
//! config), `%LOCALAPPDATA%\mandara` (data and cache), plus a portable
//! mode — a marker file beside the binary that moves all of it into the
//! program folder, for installs that must leave no traces elsewhere.
pub trait PathsHost {
    /// This platform's directory roots. `state` and `runtime` may be
    /// `None` where the platform has no such concept (Windows has no XDG
    /// state or runtime dir; its IPC moves to a named pipe, so nothing
    /// needs a socket directory).
    fn dirs(&self) -> AppDirs;
}

/// The shell's directory roots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppDirs {
    /// Configuration (`config.toml`, themes, generated drop-ins).
    pub config: std::path::PathBuf,
    /// Persistent data (plugins, wallpapers, caches of profiles).
    pub data: std::path::PathBuf,
    /// Regenerable caches.
    pub cache: std::path::PathBuf,
    /// State that survives a reboot but is not data (Linux XDG state).
    pub state: Option<std::path::PathBuf>,
    /// Per-login runtime files (sockets; Windows has none).
    pub runtime: Option<std::path::PathBuf>,
    /// Whether all roots were redirected into the program folder
    /// (portable mode on Windows).
    pub portable: bool,
}
