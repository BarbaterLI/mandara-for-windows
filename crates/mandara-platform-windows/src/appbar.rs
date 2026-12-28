//! Edge reservation through an Application Desktop Toolbar (the plan's
//! §4.4, capability 3; the standard AppBar flow from the Shell
//! documentation: `ABM_NEW` to register, `ABM_QUERYPOS` and `ABM_SETPOS`
//! to claim the strip, `ABM_REMOVE` on exit, `ABM_SETAUTOHIDEBAR` for
//! auto-hide — one auto-hide bar per edge system-wide).
//!
//! Linux reserves the bar's strip through the layer surface's exclusive
//! zone at creation; Windows maximized windows read the AppBar list, so
//! the reservation is a live registration with the shell instead. The
//! system posts `ABN_*` notifications to the callback message the
//! registration names; [`crate::events::MessageWindow`] owns that window
//! (and its pump — a callback window without a pumping thread never hears
//! anything, which is why the AppBar takes the events window as a
//! parameter rather than creating one of its own).
//!
//! Rectangles are physical screen pixels, as the AppBar API works in
//! them; the window layer converts (DPI factor) when it wires per-monitor
//! strips in (P1.3).
//!
//! `VERIFY(windows 0.62)`: `CreateWindowExW`'s parameter options
//! (`Option` vs raw `HWND`) and the `RegisterClassW` idiom follow
//! `gpui_windows`' own calls; the `SetWindowLongPtrW` return is an
//! `isize` there.

use std::sync::mpsc::Receiver;

use mandara_platform::surface::Edge;
use mandara_platform::{PlatformError, Result};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE,
    ABM_SETAUTOHIDEBAR, ABM_SETPOS, ABN_FULLSCREENAPP, ABN_STATECHANGE, ABN_WINDOWARRANGE,
    APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, WM_APP};

/// An AppBar change the system reports; respond by re-querying and
/// re-setting the position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppBarNotification {
    /// The taskbar or another bar changed.
    State,
    /// A full-screen app appeared or left: hide or show.
    FullScreenApp,
    /// The display arrangement changed.
    Arrange,
}

/// Maps an AppBar callback's wParam to its notification.
pub fn notification_from(code: u32) -> Option<AppBarNotification> {
    Some(match code {
        ABN_STATECHANGE => AppBarNotification::State,
        ABN_FULLSCREENAPP => AppBarNotification::FullScreenApp,
        ABN_WINDOWARRANGE => AppBarNotification::Arrange,
        _ => return None,
    })
}

/// A live AppBar registration. Dropping it removes the reservation.
pub struct AppBar {
    data: APPBARDATA,
}

impl AppBar {
    /// Reserves `thickness` pixels along `edge` of `monitor` (a physical
    /// rect), auto-hiding when asked (falling back to a plain reservation
    /// when the edge's auto-hide slot is taken — the system allows one
    /// auto-hide AppBar per edge). `notify` is the events window that
    /// receives the `ABN_*` callbacks on `callback` (see
    /// [`crate::events::MessageWindow`]); the notifications arrive on the
    /// channel it hands back through `subscribe_appbar`.
    pub fn reserve(
        monitor: RECT,
        edge: Edge,
        thickness: i32,
        autohide: bool,
        notify: HWND,
        callback: u32,
    ) -> Result<Self> {
        let mut data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: notify,
            uCallbackMessage: callback,
            uEdge: abe(edge),
            rc: strip(monitor, edge, thickness),
            lParam: LPARAM(0),
        };
        // SAFETY: the APPBARDATA is fully initialized and outlives the call.
        if unsafe { SHAppBarMessage(ABM_NEW, &mut data) } == 0 {
            return Err(PlatformError::Io(std::io::Error::other(
                "the desktop did not accept a new AppBar registration",
            )));
        }
        if autohide {
            data.lParam = LPARAM(1);
            // SAFETY: as above; failure leaves a plain reservation.
            let _ = unsafe { SHAppBarMessage(ABM_SETAUTOHIDEBAR, &mut data) };
            data.lParam = LPARAM(0);
        }
        // SAFETY: as above.
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
            SHAppBarMessage(ABM_SETPOS, &mut data);
        }
        Ok(Self { data })
    }

    /// Re-applies the position after the system moved something (another
    /// bar appeared, the display changed): the `ABN_*` notifications'
    /// answer.
    pub fn refresh(&mut self) -> Result<()> {
        // SAFETY: the registration is live and the data is ours.
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut self.data);
            SHAppBarMessage(ABM_SETPOS, &mut self.data);
        }
        Ok(())
    }
}

impl Drop for AppBar {
    fn drop(&mut self) {
        // SAFETY: the registration belongs to this process. The callback
        // window is the events window's, not ours: it stays.
        let mut data = unsafe { std::ptr::read(&self.data) };
        let _ = unsafe { SHAppBarMessage(ABM_REMOVE, &mut data) };
    }
}

/// The primary monitor's rect, in physical pixels (a stand-in until the
/// window layer passes the per-monitor rect; P1.3 wires that in).
pub fn primary_monitor_rect() -> Result<RECT> {
    // SAFETY: metrics take no pointers.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    Ok(RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    })
}

fn abe(edge: Edge) -> u32 {
    match edge {
        Edge::Top => ABE_TOP,
        Edge::Bottom => ABE_BOTTOM,
        Edge::Left => ABE_LEFT,
        Edge::Right => ABE_RIGHT,
    }
}

fn strip(monitor: RECT, edge: Edge, thickness: i32) -> RECT {
    match edge {
        Edge::Top => RECT {
            top: monitor.top,
            bottom: monitor.top + thickness,
            ..monitor
        },
        Edge::Bottom => RECT {
            bottom: monitor.bottom,
            top: monitor.bottom - thickness,
            ..monitor
        },
        Edge::Left => RECT {
            left: monitor.left,
            right: monitor.left + thickness,
            ..monitor
        },
        Edge::Right => RECT {
            right: monitor.right,
            left: monitor.right - thickness,
            ..monitor
        },
    }
}

/// The callback message id this module registers AppBars with; the events
/// window's own `appbar_callback_id` is the one to pass, so this is only
/// the fallback a bare (events-less) caller would name.
pub const FALLBACK_CALLBACK: u32 = WM_APP;

/// A registration's notifications, through the events window's channel.
pub fn notifications_of(
    window: &crate::events::MessageWindow,
) -> Result<Receiver<AppBarNotification>> {
    window.subscribe_appbar()
}
