//! Process model contract (the port plan's stage 1, P1.5).
//!
//! Linux runs one shell per user, held by a process file lock, spoken to
//! over a Unix-domain socket in the runtime dir with the peer's `SO_PEERCRED`
//! (pid, uid) checked. Windows holds the instance with a named mutex,
//! speaks over a named pipe whose DACL admits the current user and
//! `SYSTEM` only, and verifies the connecting client's process id (and
//! token) through `GetNamedPipeClientProcessId`; both sides answer with the
//! same newline-framed JSON protocol, so the stream is plain
//! `std::io::Read` + `std::io::Write`. Autostart is the user's registry
//! Run key (a systemd user unit or desktop autostart on Linux), and crash
//! restart is `RegisterApplicationRestart` (`catch_unwind` already keeps
//! the process alive on Linux; Windows restarts it if it still dies).

use std::io::{Read, Write};

/// Who is on the other end of an IPC connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerInfo {
    /// The peer's process id, when the platform can read it.
    pub pid: Option<u32>,
    /// The peer's user id (a Windows SID string or a Linux uid); `None`
    /// when the platform cannot read it (but then its transport already
    /// restricted who may connect).
    pub uid: Option<String>,
}

/// An owned single-instance hold. Dropping it releases the instance.
pub trait InstanceGuard: Send {
    /// Whether this is still the primary instance (the hold can be
    /// challenged on Windows by an abandoned mutex being recovered).
    fn is_primary(&self) -> bool;
}

/// One accepted, verified IPC connection.
///
/// Implements [`Read`] and [`Write`] so the newline-framed request
/// protocol (`mandara-app`'s `read_line_bounded`) runs on it unchanged.
pub trait IpcStream: Read + Write + Send {
    /// The peer's identity, for logging and authorization beyond the
    /// transport's own restriction.
    fn peer(&self) -> PeerInfo;
}

/// A listening endpoint for local IPC.
pub trait IpcListener: Send {
    /// Blocks for the next connection, verifying its caller; the error
    /// carries why a connection was refused.
    fn accept(&self) -> crate::Result<Box<dyn IpcStream>>;

    /// The endpoint's platform address, for logs (a socket path or a pipe
    /// name).
    fn local_addr(&self) -> String;

    /// True when the endpoint exists because a previous instance died
    /// without cleanup, so opening it now is safe (a stale socket file is
    /// removed on Linux; named pipes vanish with their owner on Windows,
    /// so this is always false there).
    fn stale(&self) -> bool {
        false
    }
}

/// Autostart on this platform: the user's registry Run value on Windows,
/// a desktop autostart entry or systemd user unit on Linux.
pub trait AutostartControl {
    /// The command the platform will run at login (the binary plus its
    /// arguments), as autostart currently records it, if enabled.
    fn current(&self) -> Option<String>;

    /// Enables or disables autostart. Writes only the current user's
    /// autostart: never a machine-wide setting, never another user's.
    fn set_enabled(&self, enabled: bool) -> crate::Result<()>;

    fn is_enabled(&self) -> bool {
        self.current().is_some()
    }
}

/// The process model: instance holding, local IPC, autostart, restart.
pub trait ProcessModel {
    /// Takes the single-instance hold named `key` (the user-scoped
    /// instance identity). `Err` means another live instance holds it.
    fn single_instance(&self, key: &str) -> crate::Result<Box<dyn InstanceGuard>>;

    /// Creates the listening endpoint named `key`, refusing to start when
    /// another instance answers on it (the same takeover rule the Linux
    /// socket has).
    fn ipc_endpoint(&self, key: &str) -> crate::Result<Box<dyn IpcListener>>;

    /// This platform's autostart control.
    fn autostart(&self) -> crate::Result<Box<dyn AutostartControl>>;

    /// Asks the platform to restart this process with `args` if it dies
    /// unexpectedly (Windows' Restart Manager; a no-op on Linux, where the
    /// supervisor and `catch_unwind` already cover it).
    fn register_restart(&self, args: &str) -> crate::Result<()> {
        let _ = args;
        Err(crate::PlatformError::Unsupported(
            "crash restart registration is Windows-only".into(),
        ))
    }
}
