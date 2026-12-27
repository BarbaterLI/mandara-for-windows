//! The probes' window — the seed of the port's window layer (P1.3): a
//! plain top-level Win32 window with a frame timer and a message pump the
//! caller drives frame by frame. Stage 0's S2 transparency probe opens
//! one, styles it layered and presents into it; S3's desktop/AppBar probe
//! will attach one under the desktop icons. Every Win32 call stays here,
//! like everywhere else in this crate.

use std::time::{Duration, Instant};

use mandara_platform::Result;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, PeekMessageW, PostQuitMessage, RegisterClassW, SetTimer, ShowWindow, MSG, PM_REMOVE,
    SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

/// The probe window class's name.
const CLASS_NAME: PCWSTR = w!("Mandara::Probe");
/// The frame timer's id.
const PROBE_TIMER: usize = 1;

/// A plain window whose frames arrive on a timer. Not shell-grade: the
/// window layer (P1.3) builds the real surfaces in `vendor/gpui_windows`;
/// this is the honest, minimal probe vehicle for the stage 0 checks.
pub struct ProbeWindow {
    hwnd: HWND,
}

impl ProbeWindow {
    /// Opens the window with its frame timer ticking every `frame_ms`.
    pub fn open(title: &str, width: i32, height: i32, frame_ms: u32) -> Result<Self> {
        let class = WNDCLASSW { lpfnWndProc: Some(probe_wnd_proc), lpszClassName: CLASS_NAME, ..Default::default() };
        // SAFETY: the class description is initialized; registering twice
        // fails harmlessly.
        unsafe { RegisterClassW(&class) };
        let (owned, name) = crate::ffi::pcw(title);
        // SAFETY: this process's module handle.
        let module = unsafe { GetModuleHandleW(None) }.map_err(crate::ffi::err)?;
        // SAFETY: a plain top-level window at a fixed spot, titled as
        // asked; nothing carried in the creation data.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS_NAME,
                name,
                WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0),
                60,
                60,
                width,
                height,
                None,
                None,
                Some(module.into()),
                None,
            )
        }
        .map_err(crate::ffi::err)?;
        drop(owned);
        // SAFETY: the window handle is valid; the timer posts WM_TIMER to
        // this thread. VERIFY(windows 0.62): SetTimer takes the id and
        // returns it.
        unsafe { SetTimer(Some(hwnd), PROBE_TIMER, frame_ms, None) };
        // SAFETY: the window is shown.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
        Ok(Self { hwnd })
    }

    /// The window's handle.
    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Pumps messages until the next `WM_TIMER` (the next frame) or
    /// `timeout`, whichever comes first. WM_TIMER is the queue's lowest
    /// priority message: peeking drains everything ahead of it first,
    /// which is exactly what a frame's pump should do.
    pub fn pump_one_frame(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut msg = MSG::default();
        loop {
            // SAFETY: the message slot is ours; peeking removes what it
            // returns.
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                let is_timer = msg.message == WM_TIMER;
                // SAFETY: the message was retrieved, not posted to us.
                unsafe { DispatchMessageW(&msg) };
                if is_timer {
                    return;
                }
            }
            if Instant::now() >= deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// The probe's procedure: closes cleanly, passes everything on.
unsafe extern "system" fn probe_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            // SAFETY: the window is ours.
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: the pump ends with the window.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            // SAFETY: the default procedure handles it.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
