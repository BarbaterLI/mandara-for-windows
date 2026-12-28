//! Stage 0 probe S2 (the plan's go/no-go gate), software route: a
//! top-most layered window whose pixels come through
//! `UpdateLayeredWindow`, drawn with per-pixel premultiplied alpha, and
//! whose click-through toggles — the exact two capabilities Mandara's
//! shell surfaces need on Windows (plan §4.4). The DirectComposition
//! route is the other S2 arm and lands in vendor/gpui_windows.
//!
//! Run on Windows:
//! ```text
//! cargo run -p mandara-platform-windows --release --example transparency_probe
//! ```
//!
//! What to see (the probe prints the checklist itself):
//! - a translucent diagonal gradient floating over the desktop, with a
//!   moving fully-transparent hole: the hole's region shows what is
//!   beneath it *through* the window, which is pixel-perfect alpha;
//! - every 5 seconds the probe toggles `WS_EX_TRANSPARENT` and prints
//!   which state is active: while click-through is ON, clicks under the
//!   gradient reach the window beneath it (try the desktop);
//! - after the animation ends (600 frames ≈ 10 s at 60 Hz) it prints the
//!   present's p50 / p95 / max frame time and exits.
//!
//! The pass bar from the plan: stable on Windows 10 and 11, frame time
//! inside Mandara's performance budget at the tested resolution, alpha
//! correct (no black fringes: premultiplied blending), click-through
//! verifiable by hand. Failures point at their own arm: a wrong blend
//! (dark fringes around the hole) means the premultiplication contract
//! is off; a present that stalls means the readback route's cost is the
//! problem and the DirectComposition arm decides instead.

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

    use mandara_platform::canvas::CanvasHandle as _;
    use mandara_platform_windows::click_through;
    use mandara_platform_windows::layered_window::{SoftwareLayeredCanvas, keep_on_top};
    use mandara_platform_windows::probe_window::ProbeWindow;

    /// The probe window's size, physical pixels.
    const WIDTH: i32 = 480;
    const HEIGHT: i32 = 360;
    /// The animated hole's radius, pixels.
    const HOLE_RADIUS: i32 = 56;
    /// Frames the animation runs for, then the report prints.
    const FRAMES: usize = 600;
    /// How often click-through flips, in frames.
    const TOGGLE_EVERY: usize = 300;
    /// The timer's period, milliseconds — one frame at ~60 Hz.
    const FRAME_MS: u32 = 16;

    pub fn run() {
        println!("S2 transparency probe — software layered route (UpdateLayeredWindow)");
        println!(
            "watch for: a translucent gradient with a moving hole; click-through flips every ~5 s; a frame-time report at the end"
        );
        let window = match ProbeWindow::open("Mandara S2 probe", WIDTH, HEIGHT, FRAME_MS) {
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
        let mut canvas = match SoftwareLayeredCanvas::new(window.hwnd(), WIDTH, HEIGHT) {
            Ok(canvas) => canvas,
            Err(err) => {
                eprintln!("could not create the software canvas: {err}");
                std::process::exit(1);
            }
        };
        let mut frames = Vec::with_capacity(FRAMES);
        let mut click_through_on = false;
        println!("click-through: OFF (the window takes your clicks)");
        for frame in 0..FRAMES {
            let began = Instant::now();
            let phase = f64::from(frame as u32);
            render(&mut canvas, phase);
            canvas.present().expect("presenting the layered window");
            frames.push(began.elapsed());
            if frame % TOGGLE_EVERY == TOGGLE_EVERY - 1 {
                click_through_on = !click_through_on;
                let _ = click_through::set(window.hwnd(), click_through_on);
                println!(
                    "click-through: {} ({} the window beneath)",
                    if click_through_on { "ON" } else { "OFF" },
                    if click_through_on {
                        "clicks reach"
                    } else {
                        "this window takes"
                    }
                );
            }
            // The pump: the timer's WM_TIMER messages drive the frames.
            window.pump_one_frame(Duration::from_millis(u64::from(FRAME_MS) + 4));
        }
        report(&frames);
        let _ = click_through::set(window.hwnd(), false);
    }

    /// The gradient with the hole, straight into the DIB's BGRA pixels.
    fn render(canvas: &mut SoftwareLayeredCanvas, phase: f64) {
        let (width, height) = canvas.size();
        let hole_x = (width as f64 / 2.0 + (width as f64 / 3.0) * phase.sin()) as i32;
        let hole_y = (height as f64 / 2.0 + (height as f64 / 4.0) * phase.cos()) as i32;
        // One row at a time: the canvas takes (x, y, w, h, pixels) writes,
        // and a row is one write.
        let mut row = vec![0u8; width as usize * 4];
        for y in 0..height as i32 {
            for x in 0..width as i32 {
                let offset = (y as usize * width as usize + x as usize) * 4;
                let in_hole = (x - hole_x) * (x - hole_x) + (y - hole_y) * (y - hole_y)
                    < HOLE_RADIUS * HOLE_RADIUS;
                let alpha = if in_hole { 0 } else { 200 };
                // Premultiplied BGRA: the colour channels carry their own
                // alpha already scaled — what AC_SRC_ALPHA expects.
                let tint = |channel: u8| u32::from(channel) * u32::from(alpha) / 255;
                row[offset] = tint(90) as u8; // B
                row[offset + 1] = tint(170) as u8; // G
                row[offset + 2] = tint(255) as u8; // R
                row[offset + 3] = alpha;
            }
            canvas
                .write_bgra(0, y as u32, width, 1, &row)
                .expect("the row write is inside the canvas");
        }
    }

    /// p50 / p95 / max of the presents, as the plan's honest-numbers rule
    /// wants them reported.
    fn report(frames: &[Duration]) {
        let mut sorted: Vec<Duration> = frames.to_vec();
        sorted.sort();
        let pick = |quantile: usize| sorted[quantile.min(sorted.len() - 1)];
        println!(
            "{} frames: p50 {:.2?}  p95 {:.2?}  max {:.2?}",
            frames.len(),
            pick(frames.len() / 2),
            pick(frames.len() * 95 / 100),
            sorted[sorted.len() - 1]
        );
    }
}
