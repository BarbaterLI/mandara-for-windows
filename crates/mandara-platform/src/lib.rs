//! Platform contracts for Mandara Shell.
//!
//! This crate is the seam of the Windows port (the plan's stage 1, P1.1): the
//! platform-neutral description of the system capabilities the shell needs,
//! with no dependency on GPUI, Wayland, D-Bus or Win32. Each capability is a
//! trait; implementations live per platform:
//!
//! - **Linux** keeps today's code and answers through it: display geometry
//!   via `mandara_core`'s `zxdg_output_manager_v1` query
//!   ([`crate::display::DisplayHost`]), the input-region union model
//!   ([`crate::input::RegionModel`], the algorithm `mandara-core`'s
//!   `InputMaskRegistry` runs), and everything else where it already is.
//! - **Windows** implements them in `mandara-platform-windows`: the process
//!   model (single instance, named-pipe IPC with caller verification,
//!   autostart, restart registration, directory layout) in full, and the
//!   Win32 surface primitives (click-through, AppBar edge reservation,
//!   desktop-layer attach, software layered windows) the window layer will
//!   call.
//!
//! The rule the port follows: Windows API calls appear only in
//! `mandara-platform-windows`, Linux-only calls stay behind explicit
//! `cfg(target_os = "linux")` gates, and neither platform inherits the
//! other's code paths by default.
//!
//! Traits are object-safe and synchronous: surfaces communicate per frame
//! through their host, and events (display changes) arrive over a plain
//! `std::sync::mpsc` channel so no async runtime leaks into the contract.

use std::fmt;

/// A capability this platform does not offer (or does not offer yet, while
/// the port lands). The string is the reason shown in logs and Studio.
#[derive(Debug)]
pub enum PlatformError {
    Unsupported(String),
    Io(std::io::Error),
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(reason) => write!(f, "unsupported on this platform: {reason}"),
            Self::Io(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for PlatformError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unsupported(_) => None,
            Self::Io(err) => Some(err),
        }
    }
}

impl From<std::io::Error> for PlatformError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

pub type Result<T> = std::result::Result<T, PlatformError>;

pub mod audio;
pub mod canvas;
pub mod clipboard;
pub mod display;
pub mod fonts;
pub mod idle;
pub mod input;
pub mod keyboard;
pub mod media;
pub mod lock;
pub mod paths;
pub mod power;
pub mod process;
pub mod surface;
pub mod system;

pub use audio::{AudioEvent, AudioHost, AudioSession, Volume};
pub use clipboard::{ClipboardHost, ImageBytes};
pub use display::{DisplayEvent, DisplayHost, DisplayInfo};
pub use fonts::{FontHost, InstalledFont};
pub use idle::IdleHost;
pub use keyboard::{KeyboardLayout, KeyboardLayoutsHost};
pub use media::{MediaEvent, MediaHost, NowPlaying, PlaybackState};
pub use lock::{LockGuard, SessionLockHost};
pub use paths::{AppDirs, PathsHost};
pub use power::{BatteryState, PowerHost, PowerStatus};
pub use process::{
    AutostartControl, InstanceGuard, IpcListener, IpcStream, PeerInfo, ProcessModel,
};
pub use surface::{
    EdgeReservation, Edges, KeyboardFocus, StackLevel, SurfaceHost, SurfaceKey, SurfaceRole,
    SurfaceSpec,
};
pub use system::{
    Appearance, AppearanceEvent, AppearanceHost, ClipboardEvent, SessionEvent, SystemEvents,
};
