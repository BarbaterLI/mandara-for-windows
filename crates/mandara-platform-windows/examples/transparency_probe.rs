//! Stage 0 probe S2 (the plan's go/no-go gate), software route: a
//! top-most, borderless, layered window the size of the primary monitor —
//! the shape every Mandara shell surface has on Windows (plan §4.4) — whose
//! pixels come through `UpdateLayeredWindow`, drawn with per-pixel
//! premultiplied alpha, and whose click-through toggles. The two
//! capabilities the shell's surfaces need; the DirectComposition route is
//! the other S2 arm and lands in vendor/gpui_windows.
//!
//! Run on Windows (from a console: its Ctrl+C stops the probe at any time):
//! ```text
//! cargo run -p mandara-platform-windows --release --example transparency_probe
//! ```
//! An argument `WIDTHxHEIGHT` (say `480x360`) shrinks the window for a
//! smaller measurement; without one the window covers the whole primary
//! monitor, so the frame times are the monitor's.
//!
//! What to see (the probe prints the checklist itself):
//! - for twenty seconds the window is a translucent amber-to-sky gradient
//!   with a soft-edged, fully transparent hole wandering through it. The
//!   hole shows the desktop beneath it untouched: pixel-perfect alpha. A
//!   dark ring around the hole means the premultiplication is off;
//! - every five seconds the click-through flips and the console says which
//!   state is on. OFF: clicks land on the probe, and the icons under it do
//!   not react. ON: clicks reach the desktop beneath it;
//! - then the console prints the window and monitor sizes and the frame
//!   report — the paint time, the `UpdateLayeredWindow` time and the
//!   interval between frames, each as p50 / p95 / max.
//!
//! The pass bar from the plan: stable on Windows 10 and 11, frame time
//! inside Mandara's performance budget at the tested resolution, alpha
//! correct (no dark fringes around the hole), click-through verifiable by
//! hand. A present that costs most of a frame interval means the readback
//! route is the problem and the DirectComposition arm decides instead.
//!
//! Exit codes: 0 when every frame was presented; 1 when the window or its
//! canvas could not be made, or the argument is not a size; 2 when a
//! present failed.

#![windows_subsystem = "console"]

fn main() {
    #[cfg(windows)]
    probe::run();
    #[cfg(not(windows))]
    eprintln!("transparency_probe runs on Windows only");
}

#[cfg(windows)]
mod probe {
    use std::time::{Duration, Instant};

    use mandara_platform::canvas::{BgraRect, CanvasHandle as _};
    use mandara_platform_windows::appbar;
    use mandara_platform_windows::click_through;
    use mandara_platform_windows::layered_window::{SoftwareLayeredCanvas, keep_on_top};
    use mandara_platform_windows::probe_picture::{S2_BODY_ALPHA, percentiles, s2_paint};
    use mandara_platform_windows::probe_window::{ProbeWindow, see_physical_pixels};
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    /// How long the probe runs, then reports.
    const RUN: Duration = Duration::from_secs(20);
    /// How often click-through flips.
    const TOGGLE_EVERY: Duration = Duration::from_secs(5);
    /// One orbit of the hole, in seconds: about a thousand pixels a second
    /// on a 1080p monitor, sixteen a frame at 60 Hz — motion, not a blur.
    const HOLE_ORBIT: f64 = 4.0;
    /// The frame timer's period, milliseconds — one frame at ~60 Hz.
    const FRAME_MS: u32 = 16;
    /// How long to wait for a frame timer tick before going on.
    const FRAME_WAIT: Duration = Duration::from_millis(20);
    /// Presents allowed to fail before the probe gives up.
    const PRESENT_FAILURES: u32 = 10;
    /// Windows' reference DPI, at which a scale is 100 %.
    const REFERENCE_DPI: u32 = 96;

    /// One frame's timings.
    #[derive(Clone, Copy)]
    struct Frame {
        paint: Duration,
        present: Duration,
        interval: Duration,
    }

    pub fn run() {
        println!("S2 transparency probe — software layered route (UpdateLayeredWindow)");
        println!("Ctrl+C in this console stops it at any time.");
        let dpi = match see_physical_pixels() {
            Ok(awareness) => awareness,
            Err(err) => {
                eprintln!("could not set the process's DPI awareness: {err}");
                std::process::exit(1);
            }
        };
        let system_dpi = unsafe { GetDpiForSystem() };
        println!(
            "DPI awareness: {dpi}; the system's DPI is {system_dpi} ({:.0} %)",
            f64::from(system_dpi) / f64::from(REFERENCE_DPI) * 100.0
        );

        let (width, height) = match window_size() {
            Ok(size) => size,
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        };
        println!(
            "window: {width}x{height} pixels, for {RUN:?}; the hole orbits every {HOLE_ORBIT} s; click-through flips every {TOGGLE_EVERY:?}"
        );
        println!(
            "watch for: a translucent gradient with a clear hole; a dark ring around the hole is a wrong blend; beneath the gradient the desktop takes your clicks only while click-through is ON"
        );

        let window = match ProbeWindow::open_popup("Mandara S2 probe", width, height, FRAME_MS) {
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
        if let Err(err) = keep_on_top(window.hwnd()) {
            eprintln!("could not raise the window: {err}");
            std::process::exit(1);
        }
        let mut canvas = match SoftwareLayeredCanvas::new(window.hwnd(), width, height) {
            Ok(canvas) => canvas,
            Err(err) => {
                eprintln!("could not create the software canvas: {err}");
                std::process::exit(1);
            }
        };
        let mut picture = BgraRect::new(width as u32, height as u32);
        // Styled and with its canvas behind it: now it may reach the screen.
        window.show();

        let mut frames: Vec<Frame> = Vec::new();
        let mut click_through_on = false;
        let mut present_failures = 0u32;
        let began = Instant::now();
        let mut previous_frame = began;
        println!(
            "click-through: OFF (the window takes your clicks); the body's alpha is {S2_BODY_ALPHA} of 255"
        );
        while began.elapsed() < RUN {
            let frame_began = Instant::now();
            let elapsed = frame_began - began;
            let phase = elapsed.as_secs_f64() * (std::f64::consts::TAU / HOLE_ORBIT);

            s2_paint(&mut picture, phase);
            let painted = frame_began.elapsed();
            if let Err(err) = picture.write_to(&mut canvas, 0, 0) {
                eprintln!("could not write the frame into the canvas: {err}");
                std::process::exit(2);
            }
            if let Err(err) = canvas.present() {
                present_failures += 1;
                if present_failures == 1 {
                    eprintln!("a present failed: {err}");
                }
                if present_failures >= PRESENT_FAILURES {
                    eprintln!("{PRESENT_FAILURES} presents failed: stopping");
                    std::process::exit(2);
                }
            }
            let presented = frame_began.elapsed() - painted;
            if frames.is_empty() {
                report_window_rect(window.hwnd(), width, height);
            }
            frames.push(Frame {
                paint: painted,
                present: presented,
                interval: frame_began - previous_frame,
            });

            let through = (elapsed.as_secs_f64() / TOGGLE_EVERY.as_secs_f64()) as u64 % 2 == 1;
            if through != click_through_on {
                click_through_on = through;
                match click_through::set(window.hwnd(), through) {
                    Ok(()) => println!(
                        "[{elapsed:.1?}] click-through: {} ({} the window beneath)",
                        if through { "ON" } else { "OFF" },
                        if through {
                            "clicks reach"
                        } else {
                            "this window takes"
                        }
                    ),
                    Err(err) => eprintln!("could not turn click-through {through}: {err}"),
                }
            }

            // The pump: the timer's WM_TIMER messages drive the frames.
            previous_frame = frame_began;
            window.pump_one_frame(FRAME_WAIT);
        }

        report(&frames, began.elapsed(), present_failures);
        std::process::exit(if present_failures == 0 { 0 } else { 2 });
    }

    /// The window's size: the argument's `WIDTHxHEIGHT`, or the primary
    /// monitor's.
    fn window_size() -> Result<(i32, i32), String> {
        let Some(argument) = std::env::args().nth(1) else {
            let monitor = appbar::primary_monitor_rect()
                .map_err(|err| format!("could not read the primary monitor: {err}"))?;
            return Ok((monitor.right - monitor.left, monitor.bottom - monitor.top));
        };
        let (width, height) = argument.split_once(['x', 'X']).ok_or_else(|| {
            format!("{argument:?} is not a size: write it as WIDTHxHEIGHT, say 480x360")
        })?;
        let size = (width.parse::<i32>(), height.parse::<i32>());
        match size {
            (Ok(width), Ok(height)) if width > 0 && height > 0 => Ok((width, height)),
            _ => Err(format!(
                "{argument:?} is not a size: two positive numbers as WIDTHxHEIGHT, say 480x360"
            )),
        }
    }

    /// Whether the window ended up exactly the monitor's size and place,
    /// which no one can tell by eye to the pixel.
    fn report_window_rect(hwnd: HWND, width: i32, height: i32) {
        let monitor = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        // SAFETY: the handle is this process's own window; the rect is ours.
        let mut rect = RECT::default();
        let read = unsafe { GetWindowRect(hwnd, &mut rect) };
        let (left, top, right, bottom) = (rect.left, rect.top, rect.right, rect.bottom);
        match read {
            Ok(())
                if (left, top, right, bottom)
                    == (monitor.left, monitor.top, monitor.right, monitor.bottom) =>
            {
                println!("the window covers the primary monitor exactly ({width}x{height})")
            }
            Ok(()) => println!(
                "the window is {}x{} at ({left}, {top}), the monitor {width}x{height} at its origin: the frame times below are the window's",
                right - left,
                bottom - top
            ),
            Err(err) => println!("could not read the window's rectangle: {err}"),
        }
    }

    /// p50 / p95 / max of each timing, as the plan's honest-numbers rule
    /// wants them reported.
    fn report(frames: &[Frame], ran: Duration, present_failures: u32) {
        let of = |pick: fn(&Frame) -> Duration| -> Vec<Duration> {
            frames.iter().map(pick).skip(1).collect()
        };
        // The first frame's interval is the run's start, not a frame's.
        let [paint, present, interval] = [
            of(|frame| frame.paint),
            of(|frame| frame.present),
            of(|frame| frame.interval),
        ];
        let per_second =
            f64::from(u32::try_from(frames.len()).unwrap_or(u32::MAX)) / ran.as_secs_f64();
        println!(
            "\n{} frames in {ran:.1?} ({per_second:.0} a second); presents failed: {present_failures}",
            frames.len()
        );
        for (name, samples) in [
            ("paint (this probe's fill)", paint),
            ("UpdateLayeredWindow", present),
            ("interval between frames", interval),
        ] {
            let [p50, p95, max] = percentiles(&samples);
            println!("  {name:<26} p50 {p50:.2?}   p95 {p95:.2?}   max {max:.2?}");
        }
        println!(
            "check by hand: the desktop shows through the hole untouched, with no dark ring? the gradient is even? clicks reached the desktop exactly while click-through was ON?"
        );
    }
}
