//! Stage 0 probe S3 (the plan's desktop-layer check): the two window
//! primitives behind the wallpaper and the bar — a surface mounted on the
//! layer behind the desktop icons (Progman, the 0x052C message, the
//! `WorkerW` behind them) and an AppBar edge reservation — exercised
//! together with the events window that answers the AppBar's notifications.
//!
//! Run on Windows:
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
//! reported as such), the layer stays live after the mount, the icons
//! remain in front and clickable, and the AppBar reservation is honoured
//! by maximized windows. The probe also watches the mount while it runs:
//! when the desktop is rebuilt (Explorer restarted) the parent goes away,
//! and the probe reports whether a re-mount brought the layer back.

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
    use mandara_platform_windows::desktop_layer;
    use mandara_platform_windows::events::MessageWindow;
    use mandara_platform_windows::layered_window::SoftwareLayeredCanvas;
    use mandara_platform_windows::probe_window::ProbeWindow;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetParent, IsWindow};

    /// The frame timer's period, milliseconds (about 60 Hz).
    const FRAME_MS: u32 = 16;
    /// How long the desktop-layer phase runs before the AppBar phase starts.
    const DESKTOP_PHASE: Duration = Duration::from_secs(15);
    /// How long the AppBar reservation holds before it is released.
    const APPBAR_PHASE: Duration = Duration::from_secs(15);
    /// The AppBar strip's thickness, physical pixels.
    const APPBAR_THICKNESS: i32 = 40;
    /// The backdrop's stripe width, in pixels along the diagonal sum.
    const STRIPE_PX: i32 = 96;
    /// The moving marker's side, pixels.
    const MARKER_PX: i32 = 40;
    /// Margin around the marker's redraw, pixels (the move never exceeds it
    /// at 60 Hz: the marker travels under a screen quarter per phase).
    const MARKER_MARGIN: i32 = 8;
    /// Room for a window class name, characters.
    const CLASS_NAME_CHARS: usize = 64;

    /// The stripes' two shades, premultiplied BGRA at full alpha.
    const STRIPE_DARK: [u8; 4] = [96, 64, 24, 255];
    const STRIPE_LIGHT: [u8; 4] = [120, 84, 32, 255];
    /// The marker, amber at full alpha.
    const MARKER: [u8; 4] = [64, 196, 255, 255];

    pub fn run() {
        println!(
            "S3 desktop-layer probe: mount behind the desktop icons, then an AppBar edge reservation"
        );
        println!(
            "phase 1 ({} s): the stripes replace the wallpaper, behind the icons; try Win+D and click an icon",
            DESKTOP_PHASE.as_secs()
        );
        println!(
            "phase 2 ({} s): the top {APPBAR_THICKNESS} px are reserved; maximize a window, it stops under the strip",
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
        draw_region(&mut canvas, 0, 0, width, height, None);
        canvas.present().expect("presenting the layered window");

        if let Err(err) = desktop_layer::attach(window.hwnd()) {
            eprintln!("mount FAILED: {err}");
            eprintln!(
                "-> no layer behind the desktop icons: the Windows 11 24H2 case the plan carries as its own check, or a session without Explorer"
            );
            std::process::exit(2);
        }
        println!(
            "mounted: the probe window's parent class is {}",
            parent_class(window.hwnd()).unwrap_or_else(|| "(none)".into())
        );

        let began = Instant::now();
        let (centre_x, centre_y) = (f64::from(width / 2), f64::from(height / 2));
        let mut marker = (centre_x as i32, centre_y as i32);
        let mut appbar: Option<AppBar> = None;
        let mut lost_mounts = 0usize;
        let mut failed_remounts = 0usize;
        let mut notifications_seen = 0usize;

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
                            "[{elapsed:.1?}] AppBar reserved: the top {APPBAR_THICKNESS} px of the primary monitor; maximize a window"
                        );
                        appbar = Some(bar);
                    }
                    Err(err) => {
                        eprintln!("AppBar registration FAILED: {err}");
                        std::process::exit(3);
                    }
                }
            }

            // The marker: its old spot is repainted (stripes) and the new
            // one drawn, two small writes instead of a full-screen frame.
            let seconds = elapsed.as_secs_f64();
            let next = (
                centre_x + centre_x / 2.0 * seconds.sin(),
                centre_y + centre_y / 3.0 * (seconds * 1.3).cos(),
            );
            let (next_x, next_y) = (next.0 as i32, next.1 as i32);
            let redraw = MARKER_PX + 2 * MARKER_MARGIN;
            let spot = |x: i32| x - MARKER_PX / 2 - MARKER_MARGIN;
            draw_region(
                &mut canvas,
                spot(marker.0),
                spot(marker.1),
                redraw,
                redraw,
                Some((next_x, next_y)),
            );
            draw_region(
                &mut canvas,
                spot(next_x),
                spot(next_y),
                redraw,
                redraw,
                Some((next_x, next_y)),
            );
            canvas.present().expect("presenting the layered window");
            marker = (next_x, next_y);

            if !mounted(window.hwnd()) {
                lost_mounts += 1;
                print!(
                    "[{elapsed:.1?}] the mount went away (the desktop was rebuilt): re-mounting... "
                );
                match desktop_layer::attach(window.hwnd()) {
                    Ok(()) => println!(
                        "ok, parent class {}",
                        parent_class(window.hwnd()).unwrap_or_else(|| "(none)".into())
                    ),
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
            window.pump_one_frame(Duration::from_millis(u64::from(FRAME_MS) + 4));
        }

        if appbar.take().is_some() {
            println!(
                "AppBar reservation released: maximize a window again, it covers the whole screen"
            );
        }
        println!(
            "\nsummary: mount lost {lost_mounts} time(s), re-mount failures {failed_remounts}, AppBar notifications {notifications_seen}"
        );
        println!(
            "final parent class: {}",
            parent_class(window.hwnd()).unwrap_or_else(|| "(none)".into())
        );
        println!(
            "check by hand: icons in front of the stripes and clickable? stripes behind them, live? Win+D left them visible? a maximized window stopped under the strip, and covers the screen now?"
        );
        if failed_remounts == 0 {
            std::process::exit(0);
        }
        std::process::exit(5);
    }

    /// Whether the probe window still has a live parent (the desktop
    /// layer it was mounted on).
    fn mounted(hwnd: HWND) -> bool {
        // SAFETY: the handle is this process's own window; a parent that
        // no longer exists is an error result.
        let parent = unsafe { GetParent(hwnd) }.ok();
        parent.is_some_and(|parent| {
            // SAFETY: the handle came from the window itself a moment ago.
            unsafe { IsWindow(Some(parent)) }.as_bool()
        })
    }

    /// The class of the window's parent, for the log.
    fn parent_class(hwnd: HWND) -> Option<String> {
        // SAFETY: the handle is this process's own window.
        let parent = unsafe { GetParent(hwnd) }.ok()?;
        let mut name = [0u16; CLASS_NAME_CHARS];
        // SAFETY: the buffer is ours; the binding takes it by slice.
        let got = unsafe { GetClassNameW(parent, &mut name) };
        (got > 0).then(|| String::from_utf16_lossy(&name[..got as usize]))
    }

    /// Paints a clipped rectangle of the stripe pattern, with the marker
    /// when its centre falls inside.
    fn draw_region(
        canvas: &mut SoftwareLayeredCanvas,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        marker: Option<(i32, i32)>,
    ) {
        let (canvas_w, canvas_h) = canvas.size();
        let x = x.max(0);
        let y = y.max(0);
        let w = w.min(i32::try_from(canvas_w).unwrap_or(0) - x);
        let h = h.min(i32::try_from(canvas_h).unwrap_or(0) - y);
        if w <= 0 || h <= 0 {
            return;
        }
        let mut row = vec![0u8; w as usize * 4];
        for row_y in y..y + h {
            for column in 0..w {
                let px = x + column;
                let in_marker = marker.is_some_and(|(mx, my)| {
                    (px - mx).abs() < MARKER_PX / 2 && (row_y - my).abs() < MARKER_PX / 2
                });
                let shade = if in_marker {
                    MARKER
                } else if ((px + row_y) / STRIPE_PX) % 2 == 0 {
                    STRIPE_DARK
                } else {
                    STRIPE_LIGHT
                };
                row[column as usize * 4..column as usize * 4 + 4].copy_from_slice(&shade);
            }
            canvas
                .write_bgra(x as u32, row_y as u32, w as u32, 1, &row)
                .expect("the row write is inside the canvas");
        }
    }
}
