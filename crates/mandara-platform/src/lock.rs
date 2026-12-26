//! Session lock contract.
//!
//! Linux locks through the `ext-session-lock-v1` protocol: the shell draws
//! its own lock surfaces over everything (`mandara-core/src/session_lock.rs`,
//! the `LockApp` views in `mandara-ui`). Windows' lock screen cannot be
//! replaced by a third party, so the port's behaviour is the plan's §5.4
//! form: Mandara plays its lock transition on its overlay surfaces, then
//! delegates to the system lock (`LockWorkStation`), and the lock guard
//! returns when the system owns the screen. The trait is the common shape;
//! both hosts land with their window layers (stage 1, P1.3+).

/// An owned session lock. Dropping it ends the lock the platform granted:
/// on Linux the `ext-session-lock` driver unlocks; on Windows the system
/// screen already owns the lock, so dropping only retires Mandara's
/// transition surfaces.
pub trait LockGuard: Send {
    /// Ends the lock, when the platform allows ending it programmatically.
    fn unlock(&self) -> crate::Result<()>;
}

/// Locks the session.
///
/// `background` is the lock background the caller wants shown; on Linux it
/// becomes the lock surfaces' wallpaper, on Windows the system lock screen
/// cannot be skinned, so the host shows it only during the transition
/// (Enterprise editions can set a static lock-screen image through policy,
/// which the Windows host may set when the user asks).
pub trait SessionLockHost {
    fn begin_lock(&self, background: Option<&str>) -> crate::Result<Box<dyn LockGuard>>;
}
