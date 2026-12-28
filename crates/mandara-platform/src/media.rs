//! Media playback contracts (the port plan's P2.4 media service).
//!
//! Linux follows players over MPRIS (`mandara-services`' player actor);
//! Windows through the System Media Transport Controls, the
//! `GlobalSystemMediaTransportControlsSessionManager` that the players in
//! the volume flyout report to (which is not every player). The contract
//! names what both read and command: the current track and where it is,
//! play and pause, next and previous — and pushes the changes, so nothing
//! polls.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::Result;

/// Where a player is in its track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
}

/// What the current player plays.
#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub state: PlaybackState,
    /// How far in the track is, when the player reports a timeline.
    pub position: Option<Duration>,
    /// How long the track runs, when the player reports a timeline.
    pub length: Option<Duration>,
}

/// Something changed (another track, play or pause, another player took
/// over): read [`MediaHost::now_playing`] again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaEvent {
    Changed,
}

/// Following and commanding the current player.
pub trait MediaHost {
    /// The current player's track, when something plays.
    fn now_playing(&self) -> Result<Option<NowPlaying>>;

    /// Toggles play and pause; `Ok(false)` when the player did not take
    /// the command (not every player accepts remote control).
    fn toggle_play_pause(&self) -> Result<bool>;

    /// The next track; `Ok(false)` when there was none to go to.
    fn next(&self) -> Result<bool>;

    /// The previous track; `Ok(false)` when there was none to go to.
    fn previous(&self) -> Result<bool>;

    /// Changes of the current track or its playback. Dropping the
    /// receiver ends the subscription.
    fn subscribe(&self) -> Result<Receiver<MediaEvent>>;
}

/// The tick Windows' timelines count in: a tenth of a microsecond.
pub const TICKS_PER_SECOND: u64 = 10_000_000;

/// A span of timeline ticks as a duration; a negative one (a player
/// reporting nothing) is `None`.
pub fn from_ticks(ticks: i64) -> Option<Duration> {
    let ticks = u64::try_from(ticks).ok()?;
    Some(Duration::from_nanos(ticks.checked_mul(100)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_of_ticks_is_a_second() {
        assert_eq!(
            from_ticks(i64::try_from(TICKS_PER_SECOND).expect("fits")),
            Some(Duration::from_secs(1))
        );
        assert_eq!(from_ticks(0), Some(Duration::ZERO));
        assert_eq!(from_ticks(-1), None);
    }

    #[test]
    fn a_span_no_duration_could_hold_is_none() {
        assert_eq!(from_ticks(i64::MAX), None);
    }
}
