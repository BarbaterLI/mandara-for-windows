//! The Windows host of Mandara's platform contracts (the port plan's
//! stage 1, P1.3 / P1.5, and the stage 2 first service batch P2.4).
//!
//! Everything Win32 the shell calls lives here — that is the port's rule:
//! Windows API calls appear only in `mandara-platform-windows` — so the
//! rest of the tree stays free of `cfg(windows)` platform code.
//!
//! Implemented now:
//!
//! - the process model (`ProcessModel`): single instance over a named
//!   mutex, IPC over a named pipe whose DACL admits the current user and
//!   `SYSTEM` only (and whose clients are re-verified by process token),
//!   autostart over the user's registry Run key, crash restart through
//!   `RegisterApplicationRestart`, and the `%APPDATA%` / `%LOCALAPPDATA%`
//!   directory layout with portable mode;
//! - the surface primitives the window layer will call (the plan's §4.4):
//!   `WS_EX_TRANSPARENT` click-through, AppBar edge reservation, the
//!   desktop-layer mount behind the desktop icons, and the software
//!   layered window (`UpdateLayeredWindow`) — the stage 0 fallback path
//!   for pixel-perfect transparency;
//! - the first service batch (the plan's P2.4): display geometry over the
//!   monitor APIs, power and battery status, idle time, the system's
//!   light/dark mode, keyboard layouts, and the pushed system events
//!   (session changes, clipboard changes, appearance changes, AppBar
//!   callbacks) through one message window on its own pumping thread.
//!
//! Not yet: the lock host, and the wiring of the surface primitives into
//! `vendor/gpui_windows` (stage 1, P1.3's window-layer integration — the
//! plan gates that on the stage 0 hardware probes S2 / S3).
//!
//! The whole crate is `cfg(windows)`: on Linux it compiles to nothing, so
//! `cargo check --workspace` on Linux carries it for free. CI compiles it
//! warning-free on a Windows runner and runs the unit tests of what is
//! pure ([`probe_picture`]); what the Win32 calls do to a real desktop is
//! what the stage 0 probes (`examples/`) establish on real hardware. Call
//! sites marked `VERIFY(windows 0.62)` note binding shapes first written
//! against the bindings' source rather than a compile.
#![cfg(windows)]

pub mod appbar;
pub mod audio;
pub mod autostart;
pub mod click_through;
pub mod clipboard;
pub mod com;
pub mod desktop_layer;
pub mod display;
pub mod events;
pub mod fanout;
pub mod ffi;
pub mod fonts;
pub mod idle;
pub mod ipc;
pub mod keyboard;
pub mod layered_window;
pub mod media;
pub mod paths;
pub mod power;
pub mod probe_picture;
pub mod probe_window;
pub mod restart;
pub mod single_instance;
pub mod theme;

use std::collections::HashMap;
use std::sync::Mutex;

use mandara_platform::idle::IdleHost;
use mandara_platform::paths::{AppDirs, PathsHost};
use mandara_platform::power::{PowerHost, PowerStatus};
use mandara_platform::process::{AutostartControl, InstanceGuard, IpcListener, ProcessModel};
use mandara_platform::surface::{Edge, EdgeReservation, Rect, SurfaceHost, SurfaceKey};
use mandara_platform::system::{Appearance, AppearanceHost, SystemEvents};
use windows::Win32::Foundation::HWND;

/// The Windows platform: everything the shell asks of Windows.
///
/// Surface keys carry an `HWND` (a pointer), handed out by the window
/// layer when it opens a GPUI window. The system-events window is created
/// once and serves every subscription; `None` only in a session without
/// a message queue (a service context), where event subscriptions then
/// report `Unsupported` instead of silently never firing.
pub struct WindowsPlatform {
    reservations: Mutex<HashMap<String, appbar::AppBar>>,
    input_regions: Mutex<HashMap<usize, Vec<Rect>>>,
    events: Option<events::MessageWindow>,
    /// The default output, opened on the first audio call.
    audio: Mutex<Option<std::sync::Arc<audio::AudioState>>>,
    /// The media sessions, followed from the first media call.
    media: Mutex<Option<std::sync::Arc<media::MediaState>>>,
}

impl WindowsPlatform {
    pub fn new() -> Self {
        Self {
            reservations: Mutex::new(HashMap::new()),
            input_regions: Mutex::new(HashMap::new()),
            events: events::MessageWindow::new().ok(),
            audio: Mutex::new(None),
            media: Mutex::new(None),
        }
    }

    /// The `HWND` a surface key names.
    pub fn hwnd(key: SurfaceKey) -> HWND {
        // VERIFY(windows 0.62): HWND is a raw-pointer newtype.
        HWND(key.0 as _)
    }

    /// The system-events window, when this session has one.
    pub fn events(&self) -> Option<&events::MessageWindow> {
        self.events.as_ref()
    }
}

impl Default for WindowsPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessModel for WindowsPlatform {
    fn single_instance(&self, key: &str) -> mandara_platform::Result<Box<dyn InstanceGuard>> {
        Ok(Box::new(single_instance::SingleInstance::acquire(key)?))
    }

    fn ipc_endpoint(&self, key: &str) -> mandara_platform::Result<Box<dyn IpcListener>> {
        Ok(Box::new(ipc::PipeListener::create(key)?))
    }

    fn autostart(&self) -> mandara_platform::Result<Box<dyn AutostartControl>> {
        Ok(Box::new(autostart::RunKeyAutostart::new()))
    }

    fn register_restart(&self, args: &str) -> mandara_platform::Result<()> {
        restart::register_restart(args)
    }
}

impl PathsHost for WindowsPlatform {
    fn dirs(&self) -> AppDirs {
        paths::app_dirs()
    }
}

impl SurfaceHost for WindowsPlatform {
    fn set_input_region(
        &self,
        surface: SurfaceKey,
        region: &[Rect],
    ) -> mandara_platform::Result<()> {
        // Stored, not applied: on Windows the hit region is enforced by
        // switching WS_EX_TRANSPARENT on and off as the cursor crosses it
        // (there is no per-rect input region API). The window layer calls
        // [`Self::refresh_hit_testing`] each frame it re-applies the region.
        let mut regions = self
            .input_regions
            .lock()
            .expect("input-region registry poisoned");
        regions.insert(surface.0, region.to_vec());
        Ok(())
    }

    fn set_click_through(
        &self,
        surface: SurfaceKey,
        through: bool,
    ) -> mandara_platform::Result<()> {
        click_through::set(Self::hwnd(surface), through)
    }

    fn reserve_edge(
        &self,
        edge: Edge,
        thickness: f32,
        autohide: bool,
    ) -> mandara_platform::Result<EdgeReservation> {
        let Some(window) = &self.events else {
            return Err(mandara_platform::PlatformError::Unsupported(
                "edge reservations need the events window (no session message queue?)".into(),
            ));
        };
        let mut reservations = self.reservations.lock().expect("AppBar registry poisoned");
        // The monitor's work area is the AppBar's proposed rect; the caller
        // supplies nothing here because the primitive covers the monitor the
        // window layer places it on (P1.3 wires the per-monitor rect in).
        let bar = appbar::AppBar::reserve(
            appbar::primary_monitor_rect()?,
            edge,
            thickness as i32,
            autohide,
            window.hwnd(),
            window.appbar_callback_id(),
        )?;
        let token = format!("appbar-{}-{}", edge_name(edge), reservations.len());
        reservations.insert(token.clone(), bar);
        Ok(EdgeReservation {
            token,
            edge,
            thickness,
        })
    }

    fn release_edge(&self, reservation: EdgeReservation) -> mandara_platform::Result<()> {
        let mut reservations = self.reservations.lock().expect("AppBar registry poisoned");
        match reservations.remove(&reservation.token) {
            Some(_bar) => Ok(()), // Drop removes it (ABM_REMOVE).
            None => Err(mandara_platform::PlatformError::Unsupported(format!(
                "no such edge reservation: {}",
                reservation.token
            ))),
        }
    }

    fn attach_desktop_layer(&self, surface: SurfaceKey) -> mandara_platform::Result<()> {
        desktop_layer::attach(Self::hwnd(surface))
    }
}

impl PowerHost for WindowsPlatform {
    fn power_status(&self) -> mandara_platform::Result<PowerStatus> {
        power::status()
    }
}

impl IdleHost for WindowsPlatform {
    fn idle_for(&self) -> mandara_platform::Result<std::time::Duration> {
        idle::idle_for()
    }
}

impl AppearanceHost for WindowsPlatform {
    fn appearance(&self) -> mandara_platform::Result<Appearance> {
        theme::appearance()
    }
}

impl SystemEvents for WindowsPlatform {
    fn subscribe_session(
        &self,
    ) -> mandara_platform::Result<std::sync::mpsc::Receiver<mandara_platform::system::SessionEvent>>
    {
        self.events
            .as_ref()
            .ok_or_else(no_events_window)
            .and_then(|window| window.subscribe_session())
    }

    fn subscribe_clipboard(
        &self,
    ) -> mandara_platform::Result<std::sync::mpsc::Receiver<mandara_platform::system::ClipboardEvent>>
    {
        self.events
            .as_ref()
            .ok_or_else(no_events_window)
            .and_then(|window| window.subscribe_clipboard())
    }

    fn subscribe_appearance(
        &self,
    ) -> mandara_platform::Result<
        std::sync::mpsc::Receiver<mandara_platform::system::AppearanceEvent>,
    > {
        self.events
            .as_ref()
            .ok_or_else(no_events_window)
            .and_then(|window| window.subscribe_appearance())
    }
}

impl WindowsPlatform {
    /// Re-evaluates click-through for every registered surface: a window
    /// passes clicks through while the cursor is outside its input region
    /// and receives them while inside it. Call this whenever a frame
    /// re-applies regions (the plan's §4.4 input-region design).
    pub fn refresh_hit_testing(&self, cursor: (i32, i32)) {
        let Ok(regions) = self.input_regions.lock() else {
            return;
        };
        for (hwnd, region) in regions.iter() {
            let inside = region.iter().any(|r| {
                cursor.0 >= r.x && cursor.0 < r.x + r.w && cursor.1 >= r.y && cursor.1 < r.y + r.h
            });
            let _ = click_through::set(HWND(*hwnd as _), !inside);
        }
    }
}

fn edge_name(edge: Edge) -> &'static str {
    match edge {
        Edge::Top => "top",
        Edge::Bottom => "bottom",
        Edge::Left => "left",
        Edge::Right => "right",
    }
}

fn no_events_window() -> mandara_platform::PlatformError {
    mandara_platform::PlatformError::Unsupported(
        "this session has no message queue for the system-events window; pushed events are unavailable".into(),
    )
}
