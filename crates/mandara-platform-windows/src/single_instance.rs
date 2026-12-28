//! Single-instance hold over a named mutex (the port plan's P1.5).
//!
//! Linux holds the single instance with a process file lock; Windows
//! holds it with a mutex in the session's object namespace, named after
//! the user so two sessions of different users never collide (the `Local\`
//! prefix scopes to the login session; a `Global\` mutex would fight every
//! other session of the same user).
//!
//! `VERIFY(windows 0.62)`: `CreateMutexW` reports "already exists" only
//! through `GetLastError`, which the bindings do not surface, so this
//! probes with `OpenMutexW` first — the race window between probe and
//! create is harmless: both processes end up holding a mutex, and the
//! loser is the one whose probe found the other's.

use mandara_platform::process::InstanceGuard;
use mandara_platform::{PlatformError, Result};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenMutexW, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
};

use crate::ffi;

/// The mutex name, scoped to this login session.
fn name(key: &str) -> String {
    format!(r"Local\mandara-{key}")
}

pub struct SingleInstance {
    handle: HANDLE,
}

// SAFETY: the mutex handle is owned exclusively by this guard; all
// operations on it are thread-safe kernel calls.
unsafe impl Send for SingleInstance {}

impl SingleInstance {
    /// Takes the instance named `key`; `Err` means a live instance holds it.
    pub fn acquire(key: &str) -> Result<Self> {
        let (owned, mutex) = ffi::pcw(&name(key));
        // SAFETY: the wide string outlives the call; a null name terminator
        // is part of HSTRING's invariants.
        let existing = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, mutex) };
        if let Ok(other) = existing {
            // SAFETY: a valid handle from OpenMutexW.
            let _ = unsafe { CloseHandle(other) };
            return Err(PlatformError::Io(std::io::Error::other(format!(
                "another Mandara instance already runs ({})",
                name(key)
            ))));
        }
        // SAFETY: null security attributes, no initial ownership, a
        // null-terminated name.
        let handle = unsafe { CreateMutexW(None, false, mutex) }.map_err(ffi::err)?;
        drop(owned);
        Ok(Self { handle })
    }
}

impl InstanceGuard for SingleInstance {
    fn is_primary(&self) -> bool {
        // An abandoned mutex (a crashed previous instance) surfaces as
        // WAIT_ABANDONED, which is still ownership: the shell takes over.
        // The binding returns a WAIT_EVENT (0.62's shape), comparable to
        // the WAIT_* constants of the same type.
        // SAFETY: a valid mutex handle we own.
        let waited = unsafe { WaitForSingleObject(self.handle, 0) };
        waited == WAIT_OBJECT_0 || waited == WAIT_ABANDONED
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: both calls take a valid handle owned by us.
        let _ = unsafe { ReleaseMutex(self.handle) };
        let _ = unsafe { CloseHandle(self.handle) };
    }
}
