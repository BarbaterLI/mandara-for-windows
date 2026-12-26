//! Edge reservation through an Application Desktop Toolbar (the plan's
//! §4.4, capability 3; the standard AppBar flow from the Shell
//! documentation: `ABM_NEW` to register, `ABM_QUERYPOS` and `ABM_SETPOS`
//! to claim the strip, `ABM_REMOVE` on exit, `ABM_SETAUTOHIDEBAR` for
//! auto-hide — one auto-hide bar per edge system-wide).
//!
//! Linux reserves the bar's strip through the layer surface's exclusive
//! zone at creation; Windows maximized windows read the AppBar list, so
//! the reservation is a live registration with the shell instead. The
//! system notifies the AppBar of changes (another bar appeared, the
//! resolution changed) by posting its callback message; the
//! message-only window here forwards those to a channel the caller
//! re-reserves from.
//!
//! Rectangles are physical screen pixels, as the AppBar API works in
//! them; the window layer converts (DPI factor) when it wires per-monitor
//! strips in (P1.3).
//!
//! `VERIFY(windows 0.62)`: `CreateWindowExW`'s parameter options
//! (`Option` vs raw `HWND`) and the `RegisterClassW` idiom follow
//! `gpui_windows`' own calls; the `SetWindowLongPtrW` return is an
//! `isize` there.

use std::sync::mpsc::{Receiver, Sender};

use mandara_platform::surface::Edge;
use mandara_platform::{PlatformError, Result};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETAUTOHIDEBAR, ABM_SETPOS, ABN_FULLSCREENAPP, ABN_STATECHANGE, ABN_WINDOWARRANGE, ABE_BOTTOM, ABE_LEFT,
    ABE_RIGHT, ABE_TOP, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, GetWindowLongPtrW, RegisterClassW, SetWindowLongPtrW, GWLP_USERDATA, SM_CXSCREEN,
    SM_CYSCREEN, WM_APP, WNDCLASSW, WINDOW_EX_STYLE, WINDOW_STYLE,
};

/// An AppBar change the system reports; respond by re-querying and
/// re-setting the position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppBarNotification {
    /// The taskbar or another bar changed.
    State,
    /// A full-screen app appeared or left: hide or show.
    FullScreenApp,
    /// The display arrangement changed.
    Arrange,
}

/// A live AppBar registration. Dropping it removes the reservation. The
/// notification sender lives in the message window's user data and is
/// taken back on drop.
pub struct AppBar {
    data: APPBARDATA,
}

impl AppBar {
    /// Reserves `thickness` pixels along `edge` of `monitor` (a physical
    /// rect), auto-hiding when asked (falling back to a plain reservation
    /// when the edge's auto-hide slot is taken — the system allows one
    /// auto-hide AppBar per edge). Returns the live registration and its
    /// notification channel.
    pub fn reserve(monitor: RECT, edge: Edge, thickness: i32, autohide: bool) -> Result<(Self, Receiver<AppBarNotification>)> {
        let (tx, rx) = std::sync::mpsc::channel();
        let notifications = Box::into_raw(Box::new(tx));
        let hwnd = match create_message_window(notifications) {
            Ok(hwnd) => hwnd,
            Err(err) => {
                // SAFETY: the box was created for the window and is ours.
                drop(unsafe { Box::from_raw(notifications) });
                return Err(err);
            }
        };
        let mut data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hwnd,
            uCallbackMessage: WM_APP,
            uEdge: abe(edge),
            rc: strip(monitor, edge, thickness),
            lParam: 0,
        };
        // SAFETY: the APPBARDATA is fully initialized and outlives the call.
        if unsafe { SHAppBarMessage(ABM_NEW, &mut data) } == 0 {
            // SAFETY: the window was created by this function; the
            // notification box goes with it.
            unsafe {
                let sender = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                if sender != 0 {
                    drop(Box::from_raw(sender as *mut Sender<AppBarNotification>));
                }
                DestroyWindow(hwnd);
            }
            return Err(PlatformError::Io(std::io::Error::other("the desktop did not accept a new AppBar registration")));
        }
        if autohide {
            data.lParam = 1;
            // SAFETY: as above; failure leaves a plain reservation.
            let _ = unsafe { SHAppBarMessage(ABM_SETAUTOHIDEBAR, &mut data) };
            data.lParam = 0;
        }
        // SAFETY: as above.
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
            SHAppBarMessage(ABM_SETPOS, &mut data);
        }
        Ok((Self { data }, rx))
    }
}

impl Drop for AppBar {
    fn drop(&mut self) {
        // SAFETY: the registration belongs to this process.
        let mut data = unsafe { std::ptr::read(&self.data) };
        let _ = unsafe { SHAppBarMessage(ABM_REMOVE, &mut data) };
        // SAFETY: the window belongs to this process; its user-data
        // pointer is taken back before the window dies.
        unsafe {
            let sender = SetWindowLongPtrW(data.hwnd, GWLP_USERDATA, 0);
            if sender != 0 {
                drop(Box::from_raw(sender as *mut Sender<AppBarNotification>));
            }
            DestroyWindow(data.hwnd);
        }
    }
}

/// The primary monitor's rect, in physical pixels (a stand-in until the
/// window layer passes the per-monitor rect; P1.3 wires that in).
pub fn primary_monitor_rect() -> Result<RECT> {
    // SAFETY: metrics take no pointers.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    Ok(RECT { left: 0, top: 0, right: width, bottom: height })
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
        Edge::Top => RECT { top: monitor.top, bottom: monitor.top + thickness, ..monitor },
        Edge::Bottom => RECT { bottom: monitor.bottom, top: monitor.bottom - thickness, ..monitor },
        Edge::Left => RECT { left: monitor.left, right: monitor.left + thickness, ..monitor },
        Edge::Right => RECT { right: monitor.right, left: monitor.right - thickness, ..monitor },
    }
}

/// The message-only window class's name.
const CLASS_NAME: PCWSTR = w!("Mandara::AppBar");

/// Creates the message-only window that receives AppBar notifications,
/// carrying the notification sender in its user data.
fn create_message_window(notifications: *mut Sender<AppBarNotification>) -> Result<HWND> {
    let class = WNDCLASSW {
        lpfnWndProc: Some(appbar_wnd_proc),
        lpszClassName: CLASS_NAME,
        ..Default::default()
    };
    // SAFETY: the class description is initialized; a duplicate
    // registration (the class outlives one AppBar) fails harmlessly.
    unsafe { RegisterClassW(&class) };
    // SAFETY: the module handle of this process; a null class-name is a
    // null-terminated literal.
    let module = unsafe { GetModuleHandleW(None) }.map_err(crate::ffi::err)?;
    // SAFETY: a message-only window (parent HWND_MESSAGE) with no style,
    // no menu and no creation data.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS_NAME,
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            windows::Win32::Foundation::HWND_MESSAGE,
            None,
            Some(module.into()),
            None,
        )
    }
    .map_err(crate::ffi::err)?;
    // SAFETY: the window was just created and is ours.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, notifications as isize) };
    Ok(hwnd)
}

/// The AppBar window's procedure: forwards callback messages, passes the
/// rest on.
unsafe extern "system" fn appbar_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_APP {
        // SAFETY: the user data was set at creation and stays valid for
        // the window's lifetime.
        let userdata = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
        if userdata != 0 {
            // SAFETY: the pointer came from a Box in `reserve`.
            let sender = unsafe { &*(userdata as *const Sender<AppBarNotification>) };
            let notification = match wparam.0 as u32 {
                ABN_STATECHANGE => AppBarNotification::State,
                ABN_FULLSCREENAPP => AppBarNotification::FullScreenApp,
                ABN_WINDOWARRANGE => AppBarNotification::Arrange,
                _ => return LRESULT(0),
            };
            let _ = sender.send(notification);
        }
        return LRESULT(0);
    }
    // SAFETY: the default procedure handles the rest.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
