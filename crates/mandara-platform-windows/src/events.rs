//! The shell's system-events window (the port plan's P2.4 first batch).
//!
//! Windows pushes session changes, clipboard changes and theme switches as
//! *messages* to a window — there is no D-Bus to subscribe to. So the
//! platform host owns one hidden top-level window on its own thread whose
//! only job is to exist, pump messages and fan each notification out to
//! whoever subscribed. Nothing polls; every event is pushed.
//!
//! The same window is the AppBar callback target (`SHAppBarMessage` posts
//! `ABN_*` notifications to the `uCallbackMessage` an AppBar registers),
//! which is why [`crate::appbar`] no longer creates a window of its own: a
//! window without a pumping thread never hears its notifications — the
//! latent bug this module fixes.
//!
//! `VERIFY(windows 0.62)`: the message constants not in the vendored
//! `gpui_windows` source are defined locally and marked; the WTS and
//! clipboard registration calls' return shapes (BOOL vs Result) are the
//! other notes to settle at the first Windows compile.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;

use mandara_platform::system::{AppearanceEvent, ClipboardEvent, SessionEvent};
use mandara_platform::{PlatformError, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, MSG, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_SETTINGCHANGE,
    WNDCLASSW,
};
use windows::core::{PCWSTR, w};

/// Session-change details (`WM_WTS_SESSION_CHANGE`'s wParam values).
/// VERIFY(windows 0.62): defined from the documented constants; the crate
/// may carry them under `Win32::System::RemoteDesktop`.
const WTS_CONSOLE_CONNECT: usize = 1;
const WTS_CONSOLE_DISCONNECT: usize = 2;
const WTS_REMOTE_CONNECT: usize = 3;
const WTS_REMOTE_DISCONNECT: usize = 4;
const WTS_SESSION_LOGON: usize = 5;
const WTS_SESSION_LOGOFF: usize = 6;
const WTS_SESSION_LOCK: usize = 7;
const WTS_SESSION_UNLOCK: usize = 8;
const WTS_SESSION_REMOTE_CONTROL: usize = 9;

/// Clipboard contents changed. VERIFY(windows 0.62): the documented
/// constant value; the crate carries it under `WindowsAndMessaging`.
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
/// Session change notification. VERIFY(windows 0.62): same.
const WM_WTS_SESSION_CHANGE: u32 = 0x02A1;

/// The AppBar callbacks' registered message id, set at window creation.
static APPBAR_CALLBACK: AtomicU32 = AtomicU32::new(0);

/// The fan-out registry behind the window's user data.
struct Inner {
    session: Mutex<Vec<std::sync::mpsc::Sender<SessionEvent>>>,
    clipboard: Mutex<Vec<std::sync::mpsc::Sender<ClipboardEvent>>>,
    appearance: Mutex<Vec<std::sync::mpsc::Sender<AppearanceEvent>>>,
    appbar: Mutex<Vec<std::sync::mpsc::Sender<crate::appbar::AppBarNotification>>>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            session: Mutex::new(Vec::new()),
            clipboard: Mutex::new(Vec::new()),
            appearance: Mutex::new(Vec::new()),
            appbar: Mutex::new(Vec::new()),
        }
    }
}

/// The hidden window that receives the system's notifications, with its
/// pumping thread. Dropping it closes the window and joins the thread.
pub struct MessageWindow {
    hwnd: HWND,
    /// The `Inner` behind the window's user data; freed in [`Self::drop`]
    /// after the pumping thread has ended (the window zeroes its user data
    /// at `WM_DESTROY` first, so nothing touches it after).
    inner: *mut Inner,
    thread: Option<JoinHandle<()>>,
    session_registered: bool,
    clipboard_registered: bool,
}

// The window and its registry are used from the owning thread only after
// construction; `Inner`'s state is behind mutexes.
unsafe impl Send for MessageWindow {}
unsafe impl Sync for MessageWindow {}

impl MessageWindow {
    /// Creates the window on its own thread and starts pumping. `Err`
    /// carries why the window could not be created (no session, a class
    /// registration failure, the like).
    pub fn new() -> Result<Self> {
        // Isizes across the channel: the raw pointers and handle are not Send,
        // but their addresses are, and the pumping thread hands ownership of
        // all three to this one on completion.
        let (ready, done) = std::sync::mpsc::channel::<Result<(isize, usize, bool, bool)>>();
        let spawned = std::thread::Builder::new()
            .name("mandara-events".into())
            .spawn(move || {
                let setup = setup_window().map(|(hwnd, inner, session, clipboard)| {
                    (hwnd.0 as isize, inner as usize, session, clipboard)
                });
                let _ = ready.send(setup);
                // SAFETY: the pump: `GetMessageW` returns false on WM_QUIT.
                let mut msg = MSG::default();
                while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
                    // SAFETY: the message was retrieved, not posted to us.
                    unsafe { DispatchMessageW(&msg) };
                }
            })
            .map_err(|err| {
                PlatformError::Io(std::io::Error::other(format!(
                    "spawning the events thread: {err}"
                )))
            })?;
        let (hwnd, inner, session_registered, clipboard_registered) = done
            .recv_timeout(std::time::Duration::from_secs(EVENTS_READY_TIMEOUT_SECS))
            .map_err(|_| {
                PlatformError::Io(std::io::Error::other("the events window never came up"))
            })??;
        let hwnd = HWND(hwnd as *mut _);
        let inner = inner as *mut Inner;
        Ok(Self {
            hwnd,
            inner,
            thread: Some(spawned),
            session_registered,
            clipboard_registered,
        })
    }

    /// The window AppBar registrations name as their callback target.
    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// The registered AppBar callback message id.
    pub fn appbar_callback_id(&self) -> u32 {
        APPBAR_CALLBACK.load(Ordering::SeqCst)
    }

    /// Subscribes to session changes. A lock the registration could not
    /// take returns `Unsupported` — never a channel that never fires.
    pub fn subscribe_session(&self) -> Result<Receiver<SessionEvent>> {
        if !self.session_registered {
            return Err(PlatformError::Unsupported(
                "the session notification could not be registered".into(),
            ));
        }
        subscribe(&self.inner, |inner| &inner.session)
    }

    /// Subscribes to clipboard changes.
    pub fn subscribe_clipboard(&self) -> Result<Receiver<ClipboardEvent>> {
        if !self.clipboard_registered {
            return Err(PlatformError::Unsupported(
                "the clipboard listener could not be registered".into(),
            ));
        }
        subscribe(&self.inner, |inner| &inner.clipboard)
    }

    /// Subscribes to light/dark mode changes.
    pub fn subscribe_appearance(&self) -> Result<Receiver<AppearanceEvent>> {
        subscribe(&self.inner, |inner| &inner.appearance)
    }

    /// Subscribes to AppBar notifications (another bar appeared, a
    /// full-screen app, display arrangement changes).
    pub fn subscribe_appbar(&self) -> Result<Receiver<crate::appbar::AppBarNotification>> {
        subscribe(&self.inner, |inner| &inner.appbar)
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        // SAFETY: the window is ours; the close is the pump thread's cue
        // to destroy it, post WM_QUIT and end.
        let _ = unsafe { PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // SAFETY: the pumping thread has ended, so nothing borrows the
        // registry any more; take the box back and free it.
        unsafe { drop(Box::from_raw(self.inner)) };
    }
}

/// How long the constructor waits for the thread's window before giving up.
const EVENTS_READY_TIMEOUT_SECS: u64 = 5;

/// Creates the window, stores the fan-out registry in its user data and
/// registers the system notifications.
fn setup_window() -> Result<(HWND, *mut Inner, bool, bool)> {
    let class = WNDCLASSW {
        lpfnWndProc: Some(events_wnd_proc),
        lpszClassName: CLASS_NAME,
        ..Default::default()
    };
    // SAFETY: the class description is initialized; registering twice (the
    // class outlives one window) fails harmlessly.
    unsafe { RegisterClassW(&class) };
    let inner = Box::into_raw(Box::new(Inner::default()));
    // SAFETY: this process's module handle.
    let module = unsafe { GetModuleHandleW(None) }.map_err(crate::ffi::err)?;
    // SAFETY: a hidden top-level window: style 0 is WS_OVERLAPPED (an
    // overlapped window never shown), parentless so it is a top-level
    // window — message-only windows do not receive the broadcasts these
    // subscriptions ride on.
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
            None,
            None,
            Some(module.into()),
            None,
        )
    }
    .map_err(crate::ffi::err)?;
    // SAFETY: the window was just created and is ours.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, inner as isize) };
    // SAFETY: the window handle is valid; the session scope is this
    // session's notifications only. VERIFY(windows 0.62): returns BOOL.
    let session_registered =
        unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) }.is_ok();
    // SAFETY: as above. VERIFY(windows 0.62): returns BOOL.
    let clipboard_registered = unsafe { AddClipboardFormatListener(hwnd) }.is_ok();
    // SAFETY: a null-terminated literal name; the id is a plain value.
    APPBAR_CALLBACK.store(
        unsafe { RegisterWindowMessageW(w!("Mandara::AppBarNotify")) },
        Ordering::SeqCst,
    );
    Ok((hwnd, inner, session_registered, clipboard_registered))
}

/// The window class's name.
const CLASS_NAME: PCWSTR = w!("Mandara::Events");

/// The window procedure: forwards the subscribed notifications, passes
/// everything else on.
unsafe extern "system" fn events_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            // SAFETY: the window is ours; destroying it posts WM_DESTROY.
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: nothing may touch the registry after this; WM_QUIT
            // ends the pump thread.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        WM_WTS_SESSION_CHANGE => {
            if let Some(event) = session_event(wparam.0) {
                fan_out(hwnd, |inner| &inner.session, event);
            }
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            fan_out(
                hwnd,
                |inner| &inner.clipboard,
                ClipboardEvent { by_self: false },
            );
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // SAFETY: lParam names what changed, as a null-terminated wide
            // string the system owns for the duration of the call.
            let what = unsafe { wide_string(lparam.0 as *const u16) };
            if what == "ImmersiveColorSet" {
                let dark = !crate::theme::light_mode();
                fan_out(hwnd, |inner| &inner.appearance, AppearanceEvent { dark });
            }
            // SAFETY: the default procedure handles the rest.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        m if m == APPBAR_CALLBACK.load(Ordering::SeqCst) => {
            if let Some(notification) = crate::appbar::notification_from(wparam.0 as u32) {
                fan_out(hwnd, |inner| &inner.appbar, notification);
            }
            LRESULT(0)
        }
        _ => {
            // SAFETY: the default procedure handles it.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Maps a `WM_WTS_SESSION_CHANGE` wParam to the contract's event.
fn session_event(code: usize) -> Option<SessionEvent> {
    Some(match code {
        WTS_CONSOLE_CONNECT => SessionEvent::ConsoleConnect,
        WTS_CONSOLE_DISCONNECT => SessionEvent::ConsoleDisconnect,
        WTS_REMOTE_CONNECT => SessionEvent::RemoteConnect,
        WTS_REMOTE_DISCONNECT => SessionEvent::RemoteDisconnect,
        WTS_SESSION_LOGON => SessionEvent::Logon,
        WTS_SESSION_LOGOFF => SessionEvent::Logoff,
        WTS_SESSION_LOCK => SessionEvent::Lock,
        WTS_SESSION_UNLOCK => SessionEvent::Unlock,
        WTS_SESSION_REMOTE_CONTROL => SessionEvent::RemoteControl,
        _ => return None,
    })
}

/// Reads a null-terminated wide string, bounded (it is only compared, and
/// a sender can pass a long one).
unsafe fn wide_string(ptr: *const u16) -> String {
    let mut chars = Vec::new();
    // SAFETY: the caller guaranteed the pointer's validity for the call.
    unsafe {
        for index in 0..MAX_SETTING_NAME {
            let value = *ptr.add(index);
            if value == 0 {
                break;
            }
            chars.push(value);
        }
    }
    String::from_utf16_lossy(&chars)
}

/// Longest `WM_SETTINGCHANGE` name read.
const MAX_SETTING_NAME: usize = 64;

/// The registry behind `hwnd`'s user data, or `None` (cleared, or read
/// before creation finished).
unsafe fn inner_of(hwnd: HWND) -> Option<&'static Inner> {
    // SAFETY: userdata was set at creation and zeroed at WM_DESTROY, both
    // on the pumping thread; between those the pointer is valid.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if ptr == 0 {
        return None;
    }
    // SAFETY: the invariant above.
    Some(unsafe { &*(ptr as *const Inner) })
}

/// Sends `event` to every subscriber of `slot`, dropping dead ones.
fn fan_out<T: Copy>(
    hwnd: HWND,
    slot: fn(&Inner) -> &Mutex<Vec<std::sync::mpsc::Sender<T>>>,
    event: T,
) {
    // SAFETY: called from the pump thread while the window is alive.
    let Some(inner) = (unsafe { inner_of(hwnd) }) else {
        return;
    };
    let Ok(mut subscribers) = slot(inner).lock() else {
        return;
    };
    let mut index = 0;
    while index < subscribers.len() {
        if subscribers[index].send(event).is_ok() {
            index += 1;
        } else {
            subscribers.remove(index);
        }
    }
}

/// Adds a subscriber to one of the registry's slots.
fn subscribe<T>(
    inner: &*mut Inner,
    slot: fn(&Inner) -> &Mutex<Vec<std::sync::mpsc::Sender<T>>>,
) -> Result<Receiver<T>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    // SAFETY: the pointer is valid for as long as the MessageWindow lives,
    // and subscriptions only happen through it. Two dereferences: the
    // reference, then the raw pointer.
    let inner = unsafe { &**inner };
    slot(inner)
        .lock()
        .map_err(|_| PlatformError::Io(std::io::Error::other("the events registry poisoned")))
        .map(|mut subscribers| subscribers.push(sender))
        .map(|()| receiver)
}
