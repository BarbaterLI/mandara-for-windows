//! Stage 0 probe S3 (the plan's desktop-layer check): the two window
//! primitives behind the wallpaper and the bar — a surface mounted on the
//! layer behind the desktop icons (Progman, the 0x052C message, the
//! `WorkerW` behind them) and an AppBar edge reservation — exercised
//! together with the events window that answers the AppBar's notifications.
//!
//! Run on Windows (from a console: its Ctrl+C stops the probe at any time):
//! ```text
//! cargo run -p mandara-platform-windows --release --example desktop_layer_probe
//! ```
//!
//! What to see (the probe prints the checklist itself):
//! - for the first phase the wallpaper is replaced by dark diagonal
//!   stripes with a moving amber square (the square proves the mounted
//!   layer is live), *behind* the desktop icons: the icons stay in front
//!   and still take their clicks, and `Win+D` (show the desktop) leaves
//!   the stripes visible;
//! - then the probe reserves the top edge as an AppBar for the second
//!   phase: a maximized window stops under the strip, and the system's
//!   own notifications (`ABN_*`) print as they arrive;
//! - when the reservation is released, a maximized window covers the
//!   whole screen again.
//!
//! The pass bar from the plan: the mount holds on Windows 10 and 11 (no
//! `WorkerW` behind the icons is Windows 11 24H2's new desktop structure,
//! reported as such with the desktop's windows), the layer stays live
//! after the mount, the icons remain in front and clickable, and the AppBar
//! reservation is honoured by maximized windows. The probe also watches the
//! mount while it runs: when the desktop is rebuilt (Explorer restarted)
//! the parent goes away, and the probe reports whether a re-mount brought
//! the layer back.
//!
//! Exit codes: 0 when the run completed and every re-mount (if any)
//! succeeded; 1 when a window or the canvas could not be made; 2 when the
//! mount failed; 3 when the AppBar registration failed; 4 when the desktop
//! was rebuilt and took the probe's window with it; 5 when a re-mount
//! failed.

#![windows_subsystem = "console"]

fn main() {
    #[cfg(windows)]
    probe::run();
    #[cfg(not(windows))]
    eprintln!("desktop_layer_probe runs on Windows only");
}

#[cfg(windows)]
mod probe {
    use std::time::{Duration, Instant};

    use mandara_platform::canvas::CanvasHandle as _;
    use mandara_platform::surface::Edge;
    use mandara_platform_windows::appbar::{self, AppBar};
    use mandara_platform_windows::click_through;
    use mandara_platform_windows::desktop_layer::{self, class_name};
    use mandara_platform_windows::events::MessageWindow;
    use mandara_platform_windows::layered_window::SoftwareLayeredCanvas;
    use mandara_platform_windows::probe_picture::{s3_marker_centre, s3_marker_redraw, s3_paint};
    use mandara_platform_windows::probe_window::{ProbeWindow, see_physical_pixels};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetParent, IsWindow};

    /// The frame timer's period, milliseconds (about 60 Hz).
    const FRAME_MS: u32 = 16;
    /// How long to wait for a frame timer tick before going on.
    const FRAME_WAIT: Duration = Duration::from_millis(20);
    /// How long the desktop-layer phase runs before the AppBar phase starts:
    /// time to click an icon and to press Win+D.
    const DESKTOP_PHASE: Duration = Duration::from_secs(20);
    /// How long the AppBar reservation holds before it is released: time
    /// to maximize a window (`Win+Up`) and see where it stops.
    const APPBAR_PHASE: Duration = Duration::from_secs(20);
    /// The AppBar strip's thickness, physical pixels.
    const APPBAR_THICKNESS: i32 = 40;

    pub fn run() {
        println!(
            "S3 desktop-layer probe: mount behind the desktop icons, then an AppBar edge reservation"
        );
        println!("Ctrl+C in this console stops it at any time.");
        if let Err(err) = see_physical_pixels() {
            eprintln!("could not set the process's DPI awareness: {err}");
            std::process::exit(1);
        }
        println!(
            "phase 1 ({} s): the stripes replace the wallpaper, behind the icons; click an icon, then press Win+D",
            DESKTOP_PHASE.as_secs()
        );
        println!(
            "phase 2 ({} s): the top {APPBAR_THICKNESS} px are reserved; maximize a window (Win+Up), it stops under the strip",
            APPBAR_PHASE.as_secs()
        );
        println!(
            "then the reservation is released: maximize again, the window covers the whole screen"
        );

        let events = match MessageWindow::new() {
            Ok(events) => events,
            Err(err) => {
                eprintln!("could not create the events window: {err}");
                std::process::exit(1);
            }
        };
        let notifications = match appbar::notifications_of(&events) {
            Ok(notifications) => notifications,
            Err(err) => {
                eprintln!("could not subscribe to the AppBar notifications: {err}");
                std::process::exit(1);
            }
        };
        let monitor = match appbar::primary_monitor_rect() {
            Ok(monitor) => monitor,
            Err(err) => {
                eprintln!("could not read the primary monitor: {err}");
                std::process::exit(1);
            }
        };
        let (width, height) = (monitor.right - monitor.left, monitor.bottom - monitor.top);
        let window = match ProbeWindow::open_popup("Mandara S3 probe", width, height, FRAME_MS) {
            Ok(window) => window,
            Err(err) => {
                eprintln!("could not open the probe window: {err}");
                std::process::exit(1);
            }
        };
        // The two styles every Mandara surface carries: layered (alpha
        // reaches the screen) and excluded from Alt-Tab and the taskbar.
        if let Err(err) = click_through::make_shell_window(window.hwnd()) {
            eprintln!("could not style the window: {err}");
            std::process::exit(1);
        }
        let mut canvas = match SoftwareLayeredCanvas::new(window.hwnd(), width, height) {
            Ok(canvas) => canvas,
            Err(err) => {
                eprintln!("could not create the software canvas: {err}");
                std::process::exit(1);
            }
        };
        // Styled and with its canvas behind it: now it may reach the screen.
        window.show();
        if let Err(err) = s3_paint(&mut canvas, 0, 0, width, height, None) {
            eprintln!("could not paint the first frame: {err}");
            std::process::exit(1);
        }
        if let Err(err) = canvas.present() {
            eprintln!("could not present the first frame: {err}");
            std::process::exit(1);
        }

        println!("the desktop's windows before the mount, top of the z-order first:");
        println!("{}", desktop_layer::describe_desktop());
        match desktop_layer::attach(window.hwnd()) {
            Ok(()) => println!(
                "mounted: the probe window's parent class is {}",
                parent_class(window.hwnd())
            ),
            Err(err) => {
                eprintln!("mount FAILED: {err}");
                eprintln!(
                    "-> no layer behind the desktop icons: the Windows 11 24H2 case the plan carries as its own check, or a session without Explorer"
                );
                std::process::exit(2);
            }
        }

        let began = Instant::now();
        let size = (width as u32, height as u32);
        let mut marker = s3_marker_centre(0.0, size);
        let mut appbar: Option<AppBar> = None;
        let mut lost_mounts = 0usize;
        let mut failed_remounts = 0usize;
        let mut notifications_seen = 0usize;
        let mut present_failures = 0usize;

        loop {
            // SAFETY: the handle is this process's own window.
            if !unsafe { IsWindow(Some(window.hwnd())) }.as_bool() {
                eprintln!(
                    "the probe window was destroyed with its parent: the desktop was rebuilt under it"
                );
                std::process::exit(4);
            }
            let elapsed = began.elapsed();
            if elapsed >= DESKTOP_PHASE + APPBAR_PHASE {
                break;
            }
            if appbar.is_none() && elapsed >= DESKTOP_PHASE {
                match AppBar::reserve(
                    monitor,
                    Edge::Top,
                    APPBAR_THICKNESS,
                    false,
                    events.hwnd(),
                    events.appbar_callback_id(),
                ) {
                    Ok(bar) => {
                        println!(
                            "[{elapsed:.1?}] AppBar reserved: the top {APPBAR_THICKNESS} px of the primary monitor; maximize a window (Win+Up)"
                        );
                        appbar = Some(bar);
                    }
                    Err(err) => {
                        eprintln!("AppBar registration FAILED: {err}");
                        std::process::exit(3);
                    }
                }
            }

            // The marker: its old spot is repainted (stripes, with the new
            // marker where it already falls inside) and the new one drawn —
            // two small writes instead of a full-screen frame.
            let next = s3_marker_centre(elapsed.as_secs_f64(), size);
            let (old_x, old_y, old_w, old_h) = s3_marker_redraw(marker);
            let (new_x, new_y, new_w, new_h) = s3_marker_redraw(next);
            for (x, y, w, h) in [(old_x, old_y, old_w, old_h), (new_x, new_y, new_w, new_h)] {
                if let Err(err) = s3_paint(&mut canvas, x, y, w, h, Some(next)) {
                    eprintln!("could not paint the marker's spot: {err}");
                    std::process::exit(1);
                }
            }
            // A present that fails once the window is a child of the
            // desktop's WorkerW is a finding, not the end: the mount is
            // what this probe checks, and its first frame stays up.
            if let Err(err) = canvas.present() {
                present_failures += 1;
                if present_failures == 1 {
                    eprintln!("[{elapsed:.1?}] a present failed after the mount: {err}");
                    eprintln!("-> the first frame stays; the mount and the AppBar checks go on");
                }
            }
            marker = next;

            if !mounted(window.hwnd()) {
                lost_mounts += 1;
                print!(
                    "[{elapsed:.1?}] the mount went away (the desktop was rebuilt): re-mounting... "
                );
                match desktop_layer::attach(window.hwnd()) {
                    Ok(()) => println!("ok, parent class {}", parent_class(window.hwnd())),
                    Err(err) => {
                        failed_remounts += 1;
                        println!("FAILED: {err}");
                    }
                }
            }

            while let Ok(note) = notifications.try_recv() {
                notifications_seen += 1;
                println!("[{elapsed:.1?}] AppBar notification: {note:?}");
                if let Some(bar) = appbar.as_mut() {
                    // The registration's answer to a change: re-query, re-set.
                    if let Err(err) = bar.refresh() {
                        eprintln!("could not refresh the AppBar: {err}");
                    }
                }
            }

            // The pump: the timer's WM_TIMER messages drive the frames.
            window.pump_one_frame(FRAME_WAIT);
        }

        if appbar.take().is_some() {
            println!(
                "AppBar reservation released: maximize a window again, it covers the whole screen"
            );
        }
        println!(
            "\nsummary: mount lost {lost_mounts} time(s), re-mount failures {failed_remounts}, AppBar notifications {notifications_seen}, presents failed after the mount {present_failures}"
        );
        println!("final parent class: {}", parent_class(window.hwnd()));
        println!(
            "check by hand: icons in front of the stripes and clickable? stripes behind them, live? Win+D left them visible? a maximized window stopped under the strip, and covers the screen now?"
        );
        std::process::exit(if failed_remounts == 0 { 0 } else { 5 });
    }

    /// The window's parent, when it has a live one.
    fn parent_of(hwnd: HWND) -> Option<HWND> {
        // SAFETY: the handle is this process's own window; no parent is an
        // error result.
        let parent = unsafe { GetParent(hwnd) }.ok()?;
        // SAFETY: the handle came from the window itself a moment ago.
        unsafe { IsWindow(Some(parent)) }
            .as_bool()
            .then_some(parent)
    }

    /// The class of the window's parent, for the log; `(none)` without a
    /// live one.
    fn parent_class(hwnd: HWND) -> String {
        parent_of(hwnd)
            .map(class_name)
            .unwrap_or_else(|| "(none)".into())
    }

    /// Whether the probe window still has a live parent (the desktop
    /// layer it was mounted on).
    fn mounted(hwnd: HWND) -> bool {
        parent_of(hwnd).is_some()
    }
}
