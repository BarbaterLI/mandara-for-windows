//! Idle-time contract (the port plan's P2.4 first service batch).
//!
//! Linux asks the compositor over the idle-notify protocol; Windows has
//! one call (`GetLastInputInfo`) that answers from the session itself.
//! The shell queries it on demand for break reminders and presence
//! ("afk") — it is a query, never a resident timer, so the contract stays
//! a single method.

use std::time::Duration;

/// Answers how long since the last user input (keyboard, mouse, touch)
/// on this session.
pub trait IdleHost {
    fn idle_for(&self) -> crate::Result<Duration>;
}
