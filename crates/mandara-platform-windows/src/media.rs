//! What plays, through the System Media Transport Controls (the plan's P2.4
//! media service): the sessions
//! `GlobalSystemMediaTransportControlsSessionManager` enumerates. The
//! current session is read on demand and its changes are pushed: the
//! manager's events and the sessions' own arrive on Windows Runtime
//! threads and fan out over a channel — nothing polls.

use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use mandara_platform::media::{MediaEvent, NowPlaying, PlaybackState, from_ticks};
use mandara_platform::{MediaHost, PlatformError, Result};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, SessionsChangedEventArgs,
};
use windows::core::Interface;

use crate::ffi;

/// Who listens to the media events.
type Subscribers = Arc<Mutex<Vec<Sender<MediaEvent>>>>;

/// The manager with the sessions it lists, and who listens.
pub struct MediaState {
    manager: GlobalSystemMediaTransportControlsSessionManager,
    subscribers: Subscribers,
    /// The sessions followed so far: the objects are kept so that the
    /// event sources stay alive.
    sessions: Mutex<Vec<GlobalSystemMediaTransportControlsSession>>,
}

// SAFETY: these Windows Runtime classes are agile (their references cross
// apartments freely); the state is reached through a mutex, and its
// handlers reach the subscribers through one.
unsafe impl Send for MediaState {}
unsafe impl Sync for MediaState {}

impl MediaState {
    /// Requests the manager and starts following the sessions. The waits
    /// (`get`) are for the worker thread that calls this, never a UI thread.
    pub(crate) fn open() -> Result<Arc<Self>> {
        crate::com::ensure_com();
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .map_err(ffi::err)?
            .join()
            .map_err(ffi::err)?;
        let subscribers: Subscribers = Arc::default();
        let state = Arc::new(Self {
            manager,
            subscribers: Arc::clone(&subscribers),
            sessions: Mutex::new(Vec::new()),
        });
        let weak = Arc::downgrade(&state);
        let sessions_changed: TypedEventHandler<
            GlobalSystemMediaTransportControlsSessionManager,
            SessionsChangedEventArgs,
        > = TypedEventHandler::new(move |_, _| {
            crate::fanout::push(&subscribers, MediaEvent::Changed);
            if let Some(state) = weak.upgrade() {
                state.rescan();
            }
            Ok(())
        });
        state
            .manager
            .SessionsChanged(&sessions_changed)
            .map_err(ffi::err)?;
        let current: Subscribers = Arc::clone(&state.subscribers);
        let current_changed: TypedEventHandler<
            GlobalSystemMediaTransportControlsSessionManager,
            CurrentSessionChangedEventArgs,
        > = TypedEventHandler::new(move |_, _| {
            crate::fanout::push(&current, MediaEvent::Changed);
            Ok(())
        });
        state
            .manager
            .CurrentSessionChanged(&current_changed)
            .map_err(ffi::err)?;
        state.rescan();
        Ok(state)
    }

    /// Follows the sessions the manager lists now; those that ended are
    /// let go (their handlers go with them).
    fn rescan(&self) {
        let Ok(sessions) = self.manager.GetSessions() else {
            return;
        };
        let Ok(count) = sessions.Size() else { return };
        let mut followed = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut fresh = Vec::with_capacity(count as usize);
        for index in 0..count {
            let Ok(session) = sessions.GetAt(index) else {
                continue;
            };
            if followed
                .iter()
                .any(|known| known.as_raw() == session.as_raw())
            {
                fresh.push(session);
                continue;
            }
            // A failure to follow one is not fatal: the state is read on
            // demand anyway.
            let _ = session.MediaPropertiesChanged(&Self::properties_changed(&self.subscribers));
            let _ = session.PlaybackInfoChanged(&Self::playback_changed(&self.subscribers));
            fresh.push(session);
        }
        *followed = fresh;
    }

    /// A session's track or artist changed.
    fn properties_changed(
        subscribers: &Subscribers,
    ) -> TypedEventHandler<GlobalSystemMediaTransportControlsSession, MediaPropertiesChangedEventArgs>
    {
        let subscribers = Arc::clone(subscribers);
        let handler: TypedEventHandler<
            GlobalSystemMediaTransportControlsSession,
            MediaPropertiesChangedEventArgs,
        > = TypedEventHandler::new(move |_, _| {
            crate::fanout::push(&subscribers, MediaEvent::Changed);
            Ok(())
        });
        handler
    }

    /// A session started, paused or stopped.
    fn playback_changed(
        subscribers: &Subscribers,
    ) -> TypedEventHandler<GlobalSystemMediaTransportControlsSession, PlaybackInfoChangedEventArgs>
    {
        let subscribers = Arc::clone(subscribers);
        let handler: TypedEventHandler<
            GlobalSystemMediaTransportControlsSession,
            PlaybackInfoChangedEventArgs,
        > = TypedEventHandler::new(move |_, _| {
            crate::fanout::push(&subscribers, MediaEvent::Changed);
            Ok(())
        });
        handler
    }

    /// The session the system calls current, when there is one.
    fn current(&self) -> Result<GlobalSystemMediaTransportControlsSession> {
        self.manager.GetCurrentSession().map_err(ffi::err)
    }

    /// One session's track and timeline, as the contract describes them.
    fn read(session: &GlobalSystemMediaTransportControlsSession) -> Result<NowPlaying> {
        let info = session.GetPlaybackInfo().map_err(ffi::err)?;
        let properties = session
            .TryGetMediaPropertiesAsync()
            .map_err(ffi::err)?
            .join()
            .map_err(ffi::err)?;
        let timeline = session.GetTimelineProperties().map_err(ffi::err)?;
        let status = info.PlaybackStatus().map_err(ffi::err)?;
        // Closed, opened, changing and stopped all read as nothing playing.
        let state = if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
            PlaybackState::Playing
        } else if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused {
            PlaybackState::Paused
        } else {
            PlaybackState::Stopped
        };
        let start = timeline.StartTime().map_err(ffi::err)?.Duration;
        let end = timeline.EndTime().map_err(ffi::err)?.Duration;
        let position = timeline.Position().map_err(ffi::err)?.Duration;
        Ok(NowPlaying {
            title: properties.Title().map_err(ffi::err)?.to_string_lossy(),
            artist: properties.Artist().map_err(ffi::err)?.to_string_lossy(),
            album: properties.AlbumTitle().map_err(ffi::err)?.to_string_lossy(),
            album_artist: properties
                .AlbumArtist()
                .map_err(ffi::err)?
                .to_string_lossy(),
            state,
            position: from_ticks(position.saturating_sub(start)),
            length: from_ticks(end.saturating_sub(start)).filter(|length| !length.is_zero()),
        })
    }
}

impl crate::WindowsPlatform {
    /// The media sessions' state, opened on the first media call.
    pub(crate) fn media(&self) -> Result<Arc<MediaState>> {
        let mut slot = self.media.lock().map_err(|_| {
            PlatformError::Io(std::io::Error::other("the media state's lock is poisoned"))
        })?;
        if let Some(state) = slot.as_ref() {
            return Ok(Arc::clone(state));
        }
        let state = MediaState::open()?;
        *slot = Some(Arc::clone(&state));
        Ok(state)
    }
}

impl MediaHost for crate::WindowsPlatform {
    fn now_playing(&self) -> Result<Option<NowPlaying>> {
        let state = self.media()?;
        let sessions = state.manager.GetSessions().map_err(ffi::err)?;
        // No session at all is nothing playing; anything else is an error.
        if sessions.Size().map_err(ffi::err)? == 0 {
            return Ok(None);
        }
        MediaState::read(&state.current()?).map(Some)
    }

    fn toggle_play_pause(&self) -> Result<bool> {
        self.media()?
            .current()?
            .TryTogglePlayPauseAsync()
            .map_err(ffi::err)?
            .join()
            .map_err(ffi::err)
    }

    fn next(&self) -> Result<bool> {
        self.media()?
            .current()?
            .TrySkipNextAsync()
            .map_err(ffi::err)?
            .join()
            .map_err(ffi::err)
    }

    fn previous(&self) -> Result<bool> {
        self.media()?
            .current()?
            .TrySkipPreviousAsync()
            .map_err(ffi::err)?
            .join()
            .map_err(ffi::err)
    }

    fn subscribe(&self) -> Result<Receiver<MediaEvent>> {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.media()?
            .subscribers
            .lock()
            .map_err(|_| {
                PlatformError::Io(std::io::Error::other(
                    "the media subscribers' lock is poisoned",
                ))
            })?
            .push(sender);
        Ok(receiver)
    }
}
