//! The default output through the MMDevice API (the plan's P2.4 audio
//! service): `IAudioEndpointVolume` is the master volume and mute, and
//! the sessions `IAudioSessionManager2` enumerates are the per-application
//! volumes. Changes are pushed: the endpoint's volume callback and the
//! enumerator's default-device notification arrive on COM threads and
//! fan out over channels — nothing polls.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use mandara_platform::audio::{AudioEvent, AudioSession, Volume, clamp_level};
use mandara_platform::{AudioHost, PlatformError, Result};
use windows::Win32::Foundation::{CloseHandle, HANDLE, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IAudioSessionControl,
    IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, ISimpleAudioVolume, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{GUID, Interface, PCWSTR, implement};

use crate::ffi;

/// `MMDeviceEnumerator`'s class id: the one device enumerator.
const CLSID_MMDEVICEENUMERATOR: GUID = GUID::from_u128(0xBCDE_0395_E52F_467C_8E3D_C457_9291_692E);
/// Room for a process image path, characters.
const IMAGE_PATH_CHARS: usize = 1_024;
/// Path separators an image path may use.
const SEPARATORS: [char; 2] = ['\\', '/'];

/// Who listens to the audio events.
type Subscribers = Arc<Mutex<Vec<Sender<AudioEvent>>>>;

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    subscribers: Subscribers,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, notify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        // SAFETY: the system hands a valid notification for the call.
        let data = unsafe { &*notify };
        crate::fanout::push(
            &self.subscribers,
            AudioEvent::Output(Volume {
                level: clamp_level(data.fMasterVolume),
                muted: data.bMuted.as_bool(),
            }),
        );
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceNotification {
    subscribers: Subscribers,
    /// Set when the default output changed: the device is reopened on the
    /// next call.
    stale: Arc<AtomicBool>,
}

impl IMMNotificationClient_Impl for DeviceNotification_Impl {
    fn OnDeviceStateChanged(
        &self,
        _device_id: &PCWSTR,
        _new_state: DEVICE_STATE,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _device_id: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _device_id: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _device_id: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && role == eMultimedia {
            self.stale.store(true, Ordering::Release);
            crate::fanout::push(&self.subscribers, AudioEvent::Sessions);
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _device_id: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

/// The default output device and what listens to it. Created on the first
/// call and again whenever the default device changes.
pub struct AudioState {
    enumerator: IMMDeviceEnumerator,
    endpoint: IAudioEndpointVolume,
    sessions: IAudioSessionManager2,
    subscribers: Subscribers,
    /// Registered against the endpoint: the registration lives with this
    /// object.
    volume_callback: IAudioEndpointVolumeCallback,
    /// Registered against the enumerator.
    notification: IMMNotificationClient,
    stale: Arc<AtomicBool>,
}

// SAFETY: the MMDevice API's objects are free-threaded, so its pointers may
// be used from any thread that initialized COM; the state is only reached
// through a mutex, and its callbacks reach the subscribers through one.
unsafe impl Send for AudioState {}
unsafe impl Sync for AudioState {}

impl AudioState {
    /// Opens the default multimedia output and starts listening to it.
    fn open() -> Result<Self> {
        crate::com::ensure_com();
        // SAFETY: the class id is the device enumerator's; no outer
        // unknown, any server.
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&CLSID_MMDEVICEENUMERATOR, None, CLSCTX_ALL) }
                .map_err(ffi::err)?;
        let subscribers: Subscribers = Arc::default();
        let stale = Arc::new(AtomicBool::new(false));
        let notification: IMMNotificationClient = DeviceNotification {
            subscribers: Arc::clone(&subscribers),
            stale: Arc::clone(&stale),
        }
        .into();
        // SAFETY: the callback implements the notification interface; the
        // registration ends with this object.
        unsafe { enumerator.RegisterEndpointNotificationCallback(&notification) }
            .map_err(ffi::err)?;
        let (endpoint, sessions, volume_callback) = match default_output(&enumerator, &subscribers)
        {
            Ok(opened) => opened,
            Err(err) => {
                // SAFETY: the registration made above, undone.
                let _ = unsafe { enumerator.UnregisterEndpointNotificationCallback(&notification) };
                return Err(err);
            }
        };
        Ok(Self {
            enumerator,
            endpoint,
            sessions,
            subscribers,
            volume_callback,
            notification,
            stale,
        })
    }

    /// Whether the default device changed since the state was opened.
    fn is_stale(&self) -> bool {
        self.stale.load(Ordering::Acquire)
    }

    fn output_volume(&self) -> Result<Volume> {
        // SAFETY: the default output's endpoint volume, by the handle
        // this state owns.
        unsafe {
            let level = self
                .endpoint
                .GetMasterVolumeLevelScalar()
                .map_err(ffi::err)?;
            let muted = self.endpoint.GetMute().map_err(ffi::err)?.as_bool();
            Ok(Volume {
                level: clamp_level(level),
                muted,
            })
        }
    }

    fn set_output_level(&self, level: f32) -> Result<()> {
        // SAFETY: as above; no event context (the caller is told apart
        // by nothing).
        unsafe {
            self.endpoint
                .SetMasterVolumeLevelScalar(clamp_level(level), std::ptr::null())
        }
        .map_err(ffi::err)
    }

    fn set_output_muted(&self, muted: bool) -> Result<()> {
        // SAFETY: as above.
        unsafe { self.endpoint.SetMute(muted, std::ptr::null()) }.map_err(ffi::err)
    }

    fn sessions(&self) -> Result<Vec<AudioSession>> {
        // SAFETY: the session enumerator of the default output; every
        // interface below is queried from what it hands back.
        unsafe {
            let enumerator = self.sessions.GetSessionEnumerator().map_err(ffi::err)?;
            let count = enumerator.GetCount().map_err(ffi::err)?;
            let mut sessions = Vec::with_capacity(count.max(0) as usize);
            for index in 0..count {
                let Ok(control) = enumerator.GetSession(index) else {
                    continue;
                };
                sessions.extend(session_info(&control));
            }
            Ok(sessions)
        }
    }

    /// Finds one application's session and runs `set` on its volume.
    fn set_session(
        &self,
        session: &AudioSession,
        set: impl FnOnce(&ISimpleAudioVolume) -> Result<()>,
    ) -> Result<()> {
        // SAFETY: the session enumerator of the default output; every
        // interface is queried from what it hands back.
        unsafe {
            let enumerator = self.sessions.GetSessionEnumerator().map_err(ffi::err)?;
            let count = enumerator.GetCount().map_err(ffi::err)?;
            for index in 0..count {
                let Ok(control) = enumerator.GetSession(index) else {
                    continue;
                };
                let Ok(detailed) = control.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let Ok(process_id) = detailed.GetProcessId() else {
                    continue;
                };
                if process_id == session.process_id {
                    let volume: ISimpleAudioVolume = control.cast().map_err(ffi::err)?;
                    return set(&volume);
                }
            }
        }
        Err(PlatformError::Unsupported(
            "no session of that process is on the default output".into(),
        ))
    }
}

impl Drop for AudioState {
    fn drop(&mut self) {
        crate::com::ensure_com();
        // SAFETY: both callbacks were registered by the constructor and
        // outlive it.
        unsafe {
            let _ = self
                .endpoint
                .UnregisterControlChangeNotify(&self.volume_callback);
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.notification);
        }
    }
}

/// Opens the default multimedia output and registers the volume callback
/// on it.
fn default_output(
    enumerator: &IMMDeviceEnumerator,
    subscribers: &Subscribers,
) -> Result<(
    IAudioEndpointVolume,
    IAudioSessionManager2,
    IAudioEndpointVolumeCallback,
)> {
    // SAFETY: the default render device, when there is one; both
    // interfaces come from activating it in-process, with no parameters;
    // the callback implements the volume callback interface.
    unsafe {
        let device: IMMDevice = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .map_err(ffi::err)?;
        let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).map_err(ffi::err)?;
        let sessions: IAudioSessionManager2 =
            device.Activate(CLSCTX_ALL, None).map_err(ffi::err)?;
        let callback: IAudioEndpointVolumeCallback = VolumeCallback {
            subscribers: Arc::clone(subscribers),
        }
        .into();
        endpoint
            .RegisterControlChangeNotify(&callback)
            .map_err(ffi::err)?;
        Ok((endpoint, sessions, callback))
    }
}

/// One enumerated session, as the contract describes it; `None` for a
/// session the system hands back without the interfaces it needs.
fn session_info(control: &IAudioSessionControl) -> Option<AudioSession> {
    // SAFETY: the control was enumerated from the default output; the
    // interfaces are its own, and the name is copied out before it is
    // given back to the system.
    let (process_id, level, muted, named) = unsafe {
        let detailed: IAudioSessionControl2 = control.cast().ok()?;
        let process_id = detailed.GetProcessId().ok()?;
        let volume: ISimpleAudioVolume = control.cast().ok()?;
        let level = volume.GetMasterVolume().ok()?;
        let muted = volume.GetMute().ok()?.as_bool();
        let name = detailed.GetDisplayName().ok()?;
        let named = name.display().to_string();
        CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
        (process_id, level, muted, named)
    };
    let display_name = if named.is_empty() {
        process_name(process_id).unwrap_or(format!("process {process_id}"))
    } else {
        named
    };
    Some(AudioSession {
        process_id,
        display_name,
        volume: Volume {
            level: clamp_level(level),
            muted,
        },
    })
}

/// The process's executable name, for a session that set no name.
fn process_name(process_id: u32) -> Option<String> {
    let mut path = vec![0u16; IMAGE_PATH_CHARS];
    let mut length = path.len() as u32;
    // SAFETY: a read-only query on the process; the handle is closed
    // below, and the buffer is sized by its own length.
    unsafe {
        let process: HANDLE =
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).ok()?;
        let named = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(path.as_mut_ptr()),
            &mut length,
        )
        .is_ok();
        let _ = CloseHandle(process);
        if !named {
            return None;
        }
        let image = String::from_utf16_lossy(&path[..length as usize]);
        Some(
            image
                .rsplit(SEPARATORS)
                .next()
                .unwrap_or(&image)
                .to_string(),
        )
    }
}

impl crate::WindowsPlatform {
    /// The default output's state: opened now if this is the first call,
    /// and reopened when the default device changed since.
    pub(crate) fn audio(&self) -> Result<Arc<AudioState>> {
        let mut slot = self.audio.lock().map_err(|_| {
            PlatformError::Io(std::io::Error::other("the audio state's lock is poisoned"))
        })?;
        if let Some(current) = slot.as_ref().filter(|state| !state.is_stale()) {
            return Ok(Arc::clone(current));
        }
        let state = Arc::new(AudioState::open()?);
        *slot = Some(Arc::clone(&state));
        Ok(state)
    }
}

impl AudioHost for crate::WindowsPlatform {
    fn output_volume(&self) -> Result<Volume> {
        self.audio()?.output_volume()
    }

    fn set_output_level(&self, level: f32) -> Result<()> {
        self.audio()?.set_output_level(level)
    }

    fn set_output_muted(&self, muted: bool) -> Result<()> {
        self.audio()?.set_output_muted(muted)
    }

    fn sessions(&self) -> Result<Vec<AudioSession>> {
        self.audio()?.sessions()
    }

    fn set_session_level(&self, session: &AudioSession, level: f32) -> Result<()> {
        self.audio()?.set_session(session, |volume| {
            // SAFETY: `volume` is the session's own volume interface; no event context.
            unsafe { volume.SetMasterVolume(clamp_level(level), std::ptr::null()) }
                .map_err(ffi::err)
        })
    }

    fn set_session_muted(&self, session: &AudioSession, muted: bool) -> Result<()> {
        self.audio()?.set_session(session, |volume| {
            // SAFETY: as above.
            unsafe { volume.SetMute(muted, std::ptr::null()) }.map_err(ffi::err)
        })
    }

    fn subscribe(&self) -> Result<Receiver<AudioEvent>> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let state = self.audio()?;
        state
            .subscribers
            .lock()
            .map_err(|_| {
                PlatformError::Io(std::io::Error::other(
                    "the audio subscribers' lock is poisoned",
                ))
            })?
            .push(sender);
        Ok(receiver)
    }
}
