//! Audio contracts (the port plan's P2.4 audio service).
//!
//! Linux mixes through PipeWire or PulseAudio (`mandara-services`' volume
//! actors); Windows through the MMDevice API, where the default output's
//! `IAudioEndpointVolume` is the master volume and mute and the sessions
//! its `IAudioSessionManager2` enumerates are the per-application volumes.
//! The contract names both levels and the pushed changes: the system
//! announces volume, mute and default-device changes itself, so no host
//! polls.

use std::sync::mpsc::Receiver;

use crate::Result;

/// A volume: its level (0 is silent, 1 is full) and whether it is muted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    pub level: f32,
    pub muted: bool,
}

/// What the audio host pushes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioEvent {
    /// The default output's level or mute changed — whoever did it.
    Output(Volume),
    /// The default device changed, or a session appeared or vanished:
    /// the session list is stale.
    Sessions,
}

/// One application's stream on the default output.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioSession {
    /// The process the sound comes from: how the host tells sessions
    /// apart.
    pub process_id: u32,
    /// What the system calls it: the application's own name for its
    /// session when it set one, else its executable's name.
    pub display_name: String,
    pub volume: Volume,
}

/// The default output's volume, its sessions, and their changes.
pub trait AudioHost {
    /// The default output's volume and mute.
    fn output_volume(&self) -> Result<Volume>;

    /// Sets the default output's level, 0 to 1.
    fn set_output_level(&self, level: f32) -> Result<()>;

    /// Mutes or unmutes the default output.
    fn set_output_muted(&self, muted: bool) -> Result<()>;

    /// The applications with a session on the default output.
    fn sessions(&self) -> Result<Vec<AudioSession>>;

    /// Sets one session's level, 0 to 1.
    fn set_session_level(&self, session: &AudioSession, level: f32) -> Result<()>;

    /// Mutes or unmutes one session.
    fn set_session_muted(&self, session: &AudioSession, muted: bool) -> Result<()>;

    /// Volume, mute and session changes. Dropping the receiver ends the
    /// subscription.
    fn subscribe(&self) -> Result<Receiver<AudioEvent>>;
}

/// Brings a level into 0 to 1 (one that is not a number counts as
/// silent).
pub fn clamp_level(level: f32) -> f32 {
    if level.is_nan() {
        0.0
    } else {
        level.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_inside_the_range_stays() {
        assert_eq!(clamp_level(0.25), 0.25);
        assert_eq!(clamp_level(0.0), 0.0);
        assert_eq!(clamp_level(1.0), 1.0);
    }

    #[test]
    fn a_level_outside_is_brought_back() {
        assert_eq!(clamp_level(-0.5), 0.0);
        assert_eq!(clamp_level(1.5), 1.0);
        assert_eq!(clamp_level(f32::NEG_INFINITY), 0.0);
        assert_eq!(clamp_level(f32::INFINITY), 1.0);
    }

    #[test]
    fn a_level_that_is_not_a_number_is_silent() {
        assert_eq!(clamp_level(f32::NAN), 0.0);
    }
}
