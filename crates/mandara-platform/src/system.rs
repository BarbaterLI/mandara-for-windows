//! System event and appearance contracts (the port plan's P2.4 first
//! service batch).
//!
//! Linux hears session changes as logind D-Bus signals, clipboard changes
//! through the clipboard library's events and dark/light through the
//! settings portal. Windows has one mechanism for all of them: broadcast
//! messages a window receives — `WM_WTS_SESSION_CHANGE`,
//! `WM_CLIPBOARDUPDATE`, and `WM_SETTINGCHANGE` — so the Windows host runs
//! one hidden window pumping messages and fans each notification out to
//! its subscribers ([`SystemEvents`]). No platform polls: every event here
//! is pushed.

use std::sync::mpsc::Receiver;

/// A session lifecycle change. On Windows these are the `WM_WTS_SESSION_CHANGE`
/// details; on Linux the logind signals map onto the same set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    ConsoleConnect,
    ConsoleDisconnect,
    RemoteConnect,
    RemoteDisconnect,
    Logon,
    Logoff,
    Lock,
    Unlock,
    /// A session is being shadowed or controlled (Windows-specific).
    RemoteControl,
}

/// The clipboard's contents changed (any application, not only Mandara).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipboardEvent {
    /// Whether the change was made by this process.
    pub by_self: bool,
}

/// The system's light/dark mode changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppearanceEvent {
    pub dark: bool,
}

/// The system's current light/dark mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

/// Subscriptions to the system's pushed events. Every method opens its own
/// channel; dropping the receiver ends the subscription. A platform that
/// cannot offer one returns `Unsupported` with the reason (never a silent
/// no-op).
pub trait SystemEvents {
    /// Lock and unlock, connect and disconnect, logon and logoff.
    fn subscribe_session(&self) -> crate::Result<Receiver<SessionEvent>>;

    /// Clipboard changes (the clipboard-history plugin's trigger).
    fn subscribe_clipboard(&self) -> crate::Result<Receiver<ClipboardEvent>>;

    /// Light/dark mode changes (the theme engine follows them live).
    fn subscribe_appearance(&self) -> crate::Result<Receiver<AppearanceEvent>>;
}

/// Reads the current system appearance (light or dark).
pub trait AppearanceHost {
    fn appearance(&self) -> crate::Result<Appearance>;
}
