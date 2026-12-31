//! The stage 0 probes' pictures and geometry, with no Windows call among
//! them: their arithmetic runs as unit tests on any Windows machine — CI's
//! runner included — instead of only on the desktop the probes are shown on.
//! The transparency probe's first run on real hardware stopped at its second
//! row (a one-row buffer indexed with a whole-canvas offset) before it had
//! drawn a frame; these tests are what should have caught that.
//!
//! Every pixel is premultiplied BGRA, what `UpdateLayeredWindow` blends with
//! `AC_SRC_ALPHA`: each colour channel already carries its alpha, and the
//! only fully transparent pixel is all zeroes. A pixel whose colour exceeded
//! its alpha would draw as a bright fringe; the tests refuse them.

use std::time::Duration;

use mandara_platform::Result;
use mandara_platform::canvas::{BGRA_BYTES, BgraRect, CanvasHandle};

// ---- S2: the transparency picture ----

/// The picture's two colours, RGB: amber at the top-left corner, sky at the
/// bottom-right, blended along the diagonal.
pub const S2_FROM_RGB: [u8; 3] = [255, 170, 90];
/// The other end of the diagonal, RGB.
pub const S2_TO_RGB: [u8; 3] = [90, 170, 255];
/// Alpha of the picture outside the hole, out of 255: translucent enough
/// for the console's own lines to stay readable underneath the full-monitor
/// window, opaque enough to show that the blend is even.
pub const S2_BODY_ALPHA: u8 = 160;
/// The hole's radius as a fraction of the picture's short side: it scales
/// with the monitor, so a 4K screen shows the hole a 1080p one does.
const S2_HOLE_SHARE: f64 = 1.0 / 12.0;
/// The smallest hole, pixels, so that a small window still shows one.
pub const S2_MIN_HOLE_RADIUS: i32 = 40;
/// Width of the hole's soft rim, pixels: alpha ramps from the body's down
/// to zero across it — where a wrong premultiplication shows as a dark ring.
pub const S2_RIM_PX: i32 = 8;

/// The hole's radius, pixels, in a picture of `size`.
pub fn s2_hole_radius(size: (u32, u32)) -> i32 {
    let short = f64::from(size.0.min(size.1));
    ((short * S2_HOLE_SHARE).round() as i32).max(S2_MIN_HOLE_RADIUS)
}

/// The hole's centre at `phase` (radians): it travels an ellipse inside the
/// picture — from a third to two thirds of the way across, three eighths to
/// five eighths of the way down — so a picture at least a dozen hole radii
/// wide shows the whole hole throughout.
pub fn s2_hole_centre(size: (u32, u32), phase: f64) -> (i32, i32) {
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    (
        (width / 2.0 + (width / 6.0) * phase.sin()).round() as i32,
        (height / 2.0 + (height / 8.0) * phase.cos()).round() as i32,
    )
}

/// Alpha, out of 255, at `distance` pixels from the hole's centre in a hole
/// of `radius`: zero up to the rim, the body's alpha at and beyond the
/// radius, a linear ramp across the rim between.
pub fn s2_hole_alpha(distance: i64, radius: i32) -> u8 {
    let inner = i64::from((radius - S2_RIM_PX).max(0));
    if distance <= inner {
        return 0;
    }
    let outer = i64::from(radius.max(0));
    if distance >= outer {
        return S2_BODY_ALPHA;
    }
    u8::try_from(u32::from(S2_BODY_ALPHA) * (distance - inner) as u32 / S2_RIM_PX as u32)
        .expect("the ramp stays below the body's alpha")
}

/// Alpha, out of 255, of the pixel at (`dx`, `dy`) from a hole's centre.
pub fn s2_alpha_at(dx: i64, dy: i64, radius: i32) -> u8 {
    let squared = dx * dx + dy * dy;
    let outer = i64::from(radius.max(0));
    if squared >= outer * outer {
        return S2_BODY_ALPHA;
    }
    let inner = i64::from((radius - S2_RIM_PX).max(0));
    if squared <= inner * inner {
        return 0;
    }
    s2_hole_alpha((squared as f64).sqrt().round() as i64, radius)
}

/// Paints the S2 picture — the diagonal gradient with the hole at `phase` —
/// into `picture`, whatever its size.
pub fn s2_paint(picture: &mut BgraRect, phase: f64) {
    let size = picture.size();
    let (centre_x, centre_y) = s2_hole_centre(size, phase);
    let radius = s2_hole_radius(size);
    // One colour per diagonal: x + y takes width + height values.
    let diagonals = (i64::from(size.0) + i64::from(size.1) - 1).max(1);
    let span = f64::from((diagonals - 1) as u32).max(1.0);
    let shades: Vec<[u8; 3]> = (0..diagonals)
        .map(|diagonal| s2_mix(diagonal as f64 / span))
        .collect();
    let shade = |diagonal: i64| {
        shades
            .get(diagonal as usize)
            .copied()
            .unwrap_or(S2_FROM_RGB)
    };
    for y in 0..size.1 {
        let Some(row) = picture.row_mut(y) else {
            continue;
        };
        for x in 0..size.0 {
            let alpha = s2_alpha_at(
                i64::from(x) - i64::from(centre_x),
                i64::from(y) - i64::from(centre_y),
                radius,
            );
            let [red, green, blue] = shade(i64::from(x) + i64::from(y));
            let at = x as usize * BGRA_BYTES;
            row[at] = s2_premultiply(blue, alpha);
            row[at + 1] = s2_premultiply(green, alpha);
            row[at + 2] = s2_premultiply(red, alpha);
            row[at + 3] = alpha;
        }
    }
}

/// `from` blended into `to` by `t` (0 to 1), RGB.
fn s2_mix(t: f64) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let mut mixed = [0u8; 3];
    for channel in 0..3 {
        mixed[channel] = (f64::from(S2_FROM_RGB[channel]) * (1.0 - t)
            + f64::from(S2_TO_RGB[channel]) * t)
            .round() as u8;
    }
    mixed
}

/// A straight-alpha channel scaled by `alpha`: the premultiplied value.
fn s2_premultiply(channel: u8, alpha: u8) -> u8 {
    (u32::from(channel) * u32::from(alpha) / 255) as u8
}

// ---- S3: the desktop-layer picture ----

/// The stripes' two shades and the marker, premultiplied BGRA at full alpha.
pub const S3_STRIPE_DARK: [u8; 4] = [96, 64, 24, 255];
/// The lighter stripe, premultiplied BGRA.
pub const S3_STRIPE_LIGHT: [u8; 4] = [120, 84, 32, 255];
/// The moving amber marker, premultiplied BGRA.
pub const S3_MARKER: [u8; 4] = [64, 196, 255, 255];
/// The stripes' width, in pixels along the diagonal sum.
pub const S3_STRIPE_PX: i32 = 96;
/// The marker's side, pixels.
pub const S3_MARKER_PX: i32 = 40;
/// Margin around the marker's redraw, pixels: the move between two frames
/// never exceeds it (the marker crosses a sixth of the picture in a few
/// seconds, some ten pixels a frame), so repainting its old spot and its
/// new one, both with this margin, leaves no trail.
pub const S3_MARKER_MARGIN: i32 = 8;

/// The stripe at (`x`, `y`), canvas coordinates.
pub fn s3_stripe_shade(x: i32, y: i32) -> [u8; 4] {
    if ((x + y) / S3_STRIPE_PX) % 2 == 0 {
        S3_STRIPE_DARK
    } else {
        S3_STRIPE_LIGHT
    }
}

/// Whether (`x`, `y`) lies on the marker centred at `marker`.
pub fn s3_marker_hit(x: i32, y: i32, marker: Option<(i32, i32)>) -> bool {
    marker.is_some_and(|(marker_x, marker_y)| {
        // [centre - side/2, centre + side/2): exactly `side` pixels.
        let (dx, dy) = (x - marker_x, y - marker_y);
        let half = S3_MARKER_PX / 2;
        (-half..half).contains(&dx) && (-half..half).contains(&dy)
    })
}

/// The marker's centre `seconds` into the run: an ellipse inside the
/// picture, from a third to two thirds of the way across and down, so the
/// marker — and the repaint around it — stays whole on any picture at least
/// a hundred pixels on a side.
pub fn s3_marker_centre(seconds: f64, size: (u32, u32)) -> (i32, i32) {
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    (
        (width / 2.0 + (width / 6.0) * seconds.sin()).round() as i32,
        (height / 2.0 + (height / 6.0) * (seconds * 1.3).cos()).round() as i32,
    )
}

/// The rectangle to repaint around a marker centred at `centre`: the marker
/// plus its margin on every side, as (`x`, `y`, `width`, `height`).
pub fn s3_marker_redraw(centre: (i32, i32)) -> (i32, i32, i32, i32) {
    let half = S3_MARKER_PX / 2 + S3_MARKER_MARGIN;
    (centre.0 - half, centre.1 - half, half * 2, half * 2)
}

/// The part of the rectangle (`x`, `y`, `width`, `height`) that lies inside a
/// canvas of `size`, as (`x`, `y`, `width`, `height`) in canvas coordinates;
/// `None` when nothing does.
pub fn s3_clip(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    size: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let (x, y, width, height) = (
        i64::from(x),
        i64::from(y),
        i64::from(width),
        i64::from(height),
    );
    let (left, top) = (x.max(0), y.max(0));
    let (right, bottom) = (
        (x + width).min(i64::from(size.0)),
        (y + height).min(i64::from(size.1)),
    );
    if right <= left || bottom <= top {
        return None;
    }
    let fit = |value: i64| u32::try_from(value).expect("inside the canvas, so inside u32");
    Some((fit(left), fit(top), fit(right - left), fit(bottom - top)))
}

/// Paints a rectangle of the stripe pattern — the marker where it falls
/// inside — onto `canvas`, clipped to it. A rectangle entirely outside
/// writes nothing.
pub fn s3_paint(
    canvas: &mut dyn CanvasHandle,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    marker: Option<(i32, i32)>,
) -> Result<()> {
    let Some((left, top, width, height)) = s3_clip(x, y, width, height, canvas.size()) else {
        return Ok(());
    };
    let mut rect = BgraRect::new(width, height);
    for row in 0..height {
        let y = top as i32 + row as i32;
        let line = rect.row_mut(row).expect("a row inside the rectangle");
        for column in 0..width {
            let x = left as i32 + column as i32;
            let shade = if s3_marker_hit(x, y, marker) {
                S3_MARKER
            } else {
                s3_stripe_shade(x, y)
            };
            let at = column as usize * BGRA_BYTES;
            line[at..at + BGRA_BYTES].copy_from_slice(&shade);
        }
    }
    rect.write_to(canvas, left, top)
}

// ---- the report ----

/// The p50, p95 and maximum of `samples`, in that order; an empty sample
/// reports zeroes.
pub fn percentiles(samples: &[Duration]) -> [Duration; 3] {
    let mut sorted = samples.to_vec();
    sorted.sort();
    let at = |rank: usize| sorted.get(rank).copied().unwrap_or_default();
    let last = samples.len().saturating_sub(1);
    [
        at(samples.len() / 2),
        at(samples.len() * 95 / 100),
        at(last),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A canvas that only remembers what it was asked to write.
    #[derive(Default)]
    struct Recording {
        size: (u32, u32),
        writes: Vec<(u32, u32, u32, u32, Vec<u8>)>,
    }

    impl CanvasHandle for Recording {
        fn write_bgra(&mut self, x: u32, y: u32, w: u32, h: u32, pixels: &[u8]) -> Result<()> {
            if x + w > self.size.0 || y + h > self.size.1 || pixels.len() != (w * h * 4) as usize {
                return Err(mandara_platform::PlatformError::Unsupported(format!(
                    "a {w}x{h} write at ({x}, {y}) of {} bytes on a {}x{} canvas",
                    pixels.len(),
                    self.size.0,
                    self.size.1
                )));
            }
            self.writes.push((x, y, w, h, pixels.to_vec()));
            Ok(())
        }

        fn present(&mut self) -> Result<()> {
            Ok(())
        }

        fn size(&self) -> (u32, u32) {
            self.size
        }
    }

    const SWEEP: [f64; 13] = [
        0.0,
        0.5,
        1.0,
        1.5,
        2.0,
        std::f64::consts::PI / 2.0,
        std::f64::consts::PI,
        4.0,
        5.0,
        std::f64::consts::TAU,
        9.0,
        100.75,
        -2.25,
    ];

    fn painted(size: (u32, u32), phase: f64) -> BgraRect {
        let mut picture = BgraRect::new(size.0, size.1);
        s2_paint(&mut picture, phase);
        picture
    }

    #[test]
    fn s2_paints_every_size_and_phase_without_leaving_its_rows() {
        for size in [(0, 0), (0, 5), (5, 0), (1, 1), (3, 3), (64, 48), (320, 240)] {
            for phase in SWEEP {
                let picture = painted(size, phase);
                assert_eq!(picture.pixels().len(), (size.0 * size.1 * 4) as usize);
            }
        }
    }

    #[test]
    fn s2_every_pixel_is_premultiplied() {
        for size in [(2, 3), (64, 48), (320, 240)] {
            for phase in SWEEP {
                let picture = painted(size, phase);
                for y in 0..size.1 {
                    for x in 0..size.0 {
                        let [blue, green, red, alpha] = picture.pixel(x, y).expect("inside");
                        assert!(alpha <= S2_BODY_ALPHA, "{size:?} @{phase}: alpha {alpha}");
                        for channel in [blue, green, red] {
                            assert!(
                                channel <= alpha,
                                "{size:?} @{phase} ({x}, {y}): channel {channel} over alpha {alpha}"
                            );
                        }
                        if alpha == 0 {
                            assert_eq!([blue, green, red], [0, 0, 0], "transparent is all zeroes");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn s2_the_hole_is_clear_and_the_body_is_the_gradient_at_its_alpha() {
        let size = (320u32, 240u32);
        let picture = painted(size, 0.0);
        let (centre_x, centre_y) = s2_hole_centre(size, 0.0);
        let radius = s2_hole_radius(size);
        assert_eq!(
            radius, S2_MIN_HOLE_RADIUS,
            "240 / 12 is 20, rounded up to the minimum"
        );
        // Inside the hole, beyond the rim: nothing.
        assert_eq!(
            picture.pixel(centre_x as u32, centre_y as u32),
            Some([0, 0, 0, 0])
        );
        assert_eq!(
            picture.pixel((centre_x + radius - S2_RIM_PX - 1) as u32, centre_y as u32),
            Some([0, 0, 0, 0]),
            "just inside the rim's inner edge"
        );
        // The corners: the body's alpha, amber top-left and sky bottom-right.
        let scale = |channel: u8| u32::from(channel) * u32::from(S2_BODY_ALPHA) / 255;
        let amber: [u8; 4] = [
            scale(S2_FROM_RGB[2]) as u8,
            scale(S2_FROM_RGB[1]) as u8,
            scale(S2_FROM_RGB[0]) as u8,
            S2_BODY_ALPHA,
        ];
        let sky: [u8; 4] = [
            scale(S2_TO_RGB[2]) as u8,
            scale(S2_TO_RGB[1]) as u8,
            scale(S2_TO_RGB[0]) as u8,
            S2_BODY_ALPHA,
        ];
        assert_eq!(picture.pixel(0, 0), Some(amber));
        let (last_x, last_y) = (size.0 - 1, size.1 - 1);
        assert_eq!(picture.pixel(last_x, last_y), Some(sky));
    }

    #[test]
    fn s2_the_rim_is_a_soft_ramp() {
        let radius = S2_MIN_HOLE_RADIUS;
        let inner = i64::from(radius - S2_RIM_PX);
        let (low, high) = (
            s2_hole_alpha(inner + 1, radius),
            s2_hole_alpha(i64::from(radius) - 1, radius),
        );
        assert_eq!(s2_hole_alpha(0, radius), 0);
        assert_eq!(s2_hole_alpha(inner, radius), 0, "the rim starts clear");
        assert_eq!(s2_hole_alpha(i64::from(radius), radius), S2_BODY_ALPHA);
        assert!(
            low < high && low > 0 && high < S2_BODY_ALPHA,
            "rim alphas {low}..{high}"
        );
        let mut previous = 0;
        for distance in 0..=i64::from(radius) {
            let alpha = s2_hole_alpha(distance, radius);
            assert!(alpha >= previous, "alpha must not fall along the radius");
            previous = alpha;
        }
        assert_eq!(previous, S2_BODY_ALPHA);
    }

    #[test]
    fn s2_the_hole_stays_whole_inside_a_picture_a_dozen_radii_wide() {
        for size in [
            (320u32, 240u32),
            (480, 360),
            (1920, 1080),
            (3840, 2160),
            (1080, 1920),
        ] {
            let radius = s2_hole_radius(size);
            for step in 0..2_000 {
                let phase = f64::from(step) * 0.037;
                let (centre_x, centre_y) = s2_hole_centre(size, phase);
                assert!(
                    centre_x - radius >= 0
                        && (centre_x + radius) as u32 <= size.0
                        && centre_y - radius >= 0
                        && (centre_y + radius) as u32 <= size.1,
                    "{size:?} @{phase}: centre ({centre_x}, {centre_y}), radius {radius}"
                );
            }
        }
    }

    #[test]
    fn s2_the_same_phase_paints_the_same_picture_and_another_phase_moves_the_hole() {
        let first = painted((320, 240), 1.25);
        let again = painted((320, 240), 1.25);
        assert_eq!(first, again);
        assert_ne!(first, painted((320, 240), std::f64::consts::PI / 2.0));
    }

    #[test]
    fn s3_clip_keeps_the_intersection_and_refuses_the_rest() {
        let size = (100u32, 80u32);
        assert_eq!(s3_clip(0, 0, 100, 80, size), Some((0, 0, 100, 80)));
        assert_eq!(s3_clip(10, 20, 30, 40, size), Some((10, 20, 30, 40)));
        // Straddling every edge: only the inside part survives.
        assert_eq!(s3_clip(-10, -10, 30, 30, size), Some((0, 0, 20, 20)));
        assert_eq!(s3_clip(90, 70, 30, 30, size), Some((90, 70, 10, 10)));
        assert_eq!(s3_clip(-50, 30, 100, 10, size), Some((0, 30, 50, 10)));
        assert_eq!(s3_clip(30, 75, 10, 100, size), Some((30, 75, 10, 5)));
        // Entirely outside, each side, and empty.
        assert_eq!(s3_clip(-50, -50, 10, 10, size), None);
        assert_eq!(s3_clip(200, 0, 10, 10, size), None);
        assert_eq!(s3_clip(0, 200, 10, 10, size), None);
        assert_eq!(s3_clip(0, 0, 0, 10, size), None);
        assert_eq!(s3_clip(0, 0, 10, 0, size), None);
        assert_eq!(s3_clip(0, 0, 10, 10, (0, 0)), None);
        // Beyond i32's range on the far side: no overflow, the canvas's edge wins.
        assert_eq!(
            s3_clip(10, 10, i32::MAX, i32::MAX, size),
            Some((10, 10, 90, 70))
        );
    }

    #[test]
    fn s3_the_redraw_encloses_the_marker_with_its_margin() {
        for centre in [(0, 0), (123, 456), (-9, 7)] {
            let (x, y, width, height) = s3_marker_redraw(centre);
            assert_eq!(
                (x, y, width, height),
                (centre.0 - 28, centre.1 - 28, 56, 56)
            );
            let inside = |px: i32, py: i32| px >= x && px < x + width && py >= y && py < y + height;
            let half = S3_MARKER_PX / 2;
            // Every pixel of the marker, and the margin's worth beyond it.
            for dy in -half..half {
                assert!(inside(centre.0 - half, centre.1 + dy));
                assert!(inside(centre.0 + half - 1, centre.1 + dy));
            }
            assert!(inside(centre.0 - half - S3_MARKER_MARGIN, centre.1));
            assert!(!inside(centre.0 - half - S3_MARKER_MARGIN - 1, centre.1));
        }
    }

    #[test]
    fn s3_the_marker_stays_whole_on_any_picture_a_hundred_pixels_wide() {
        for size in [(100u32, 100u32), (320, 240), (1920, 1080), (3840, 2160)] {
            for step in 0..4_000 {
                let seconds = f64::from(step) * 0.013;
                let redraw = s3_marker_redraw(s3_marker_centre(seconds, size));
                let (x, y, width, height) = redraw;
                assert_eq!(
                    s3_clip(x, y, width, height, size),
                    Some((x as u32, y as u32, width as u32, height as u32)),
                    "{size:?} at {seconds} s: the redraw leaves the canvas"
                );
            }
        }
    }

    #[test]
    fn s3_paint_writes_one_clipped_rectangle_of_stripes_and_marker() {
        let mut canvas = Recording {
            size: (100, 80),
            ..Default::default()
        };
        s3_paint(&mut canvas, -10, -10, 30, 30, None).expect("the write fits");
        assert_eq!(canvas.writes.len(), 1);
        let (x, y, width, height, pixels) = canvas.writes.pop().expect("one write");
        assert_eq!((x, y, width, height), (0, 0, 20, 20));
        assert_eq!(pixels.len(), 20 * 20 * 4);
        for row in 0..20usize {
            for column in 0..20usize {
                let at = (row * 20 + column) * 4;
                let pixel = [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]];
                assert_eq!(
                    pixel,
                    s3_stripe_shade(column as i32, row as i32),
                    "({column}, {row}) of the clipped corner"
                );
            }
        }
        // A region around the marker: exactly its square is amber.
        s3_paint(&mut canvas, 20, 20, 60, 60, Some((50, 50))).expect("the write fits");
        let (_, _, width, _, pixels) = canvas.writes.pop().expect("one write");
        let mut marker_pixels = 0;
        for row in 0..60u32 {
            for column in 0..width {
                let at = ((row * width + column) * 4) as usize;
                let (dx, dy) = (column as i32 + 20 - 50, row as i32 + 20 - 50);
                let on_marker = (-20..20).contains(&dx) && (-20..20).contains(&dy);
                let pixel = [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]];
                if on_marker {
                    assert_eq!(pixel, S3_MARKER);
                    marker_pixels += 1;
                } else {
                    assert_ne!(pixel, S3_MARKER);
                }
            }
        }
        assert_eq!(marker_pixels, S3_MARKER_PX * S3_MARKER_PX);
    }

    #[test]
    fn s3_paint_outside_the_canvas_writes_nothing() {
        let mut canvas = Recording {
            size: (10, 10),
            ..Default::default()
        };
        s3_paint(&mut canvas, 50, 50, 8, 8, Some((60, 60))).expect("nothing to write");
        s3_paint(&mut canvas, -40, 0, 8, 8, None).expect("nothing to write");
        assert!(canvas.writes.is_empty());
    }

    #[test]
    fn s3_the_stripes_alternate_every_stripe() {
        assert_eq!(s3_stripe_shade(0, 0), S3_STRIPE_DARK);
        assert_eq!(s3_stripe_shade(S3_STRIPE_PX, 0), S3_STRIPE_LIGHT);
        assert_eq!(s3_stripe_shade(0, S3_STRIPE_PX * 3), S3_STRIPE_LIGHT);
        assert_eq!(s3_stripe_shade(S3_STRIPE_PX * 4 - 1, 0), S3_STRIPE_LIGHT);
        assert_eq!(s3_stripe_shade(S3_STRIPE_PX * 4, 0), S3_STRIPE_DARK);
    }

    #[test]
    fn percentiles_read_the_middle_the_tail_and_the_maximum() {
        let samples: Vec<Duration> = (1..=10).map(Duration::from_millis).collect();
        let [p50, p95, max] = percentiles(&samples);
        assert_eq!(
            (p50, p95, max),
            (
                Duration::from_millis(6),
                Duration::from_millis(10),
                Duration::from_millis(10)
            )
        );
        assert_eq!(percentiles(&[]), [Duration::ZERO; 3]);
        assert_eq!(
            percentiles(&[Duration::from_millis(4)]),
            [Duration::from_millis(4); 3]
        );
    }
}
