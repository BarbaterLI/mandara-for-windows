//! The Linux host of the platform contracts (the Windows port's P1.1).
//!
//! `mandara-platform` states the shell's platform capabilities; this module
//! is the Linux side of the [`DisplayHost`] contract, delegating to the
//! `zxdg_output_manager_v1` query in [`crate::outputs`] that already serves
//! every surface (GPUI's own display bounds are wrong under fractional
//! scaling, so logical geometry comes from the compositor).
//!
//! The other Linux hosts fold into code that already exists and moves only
//! with compiler feedback, so they are not duplicated here: the input
//! region's union model is [`crate::input_mask::InputMaskRegistry`] (the
//! neutral algorithm lives in `mandara-platform::input::RegionModel`),
//! surface opening is `WindowKind::LayerShell` in [`crate::layer`], and
//! the software canvas is [`crate::shm_canvas`].

use mandara_platform::display::{DisplayEvent, DisplayHost, DisplayInfo};
use mandara_platform::surface::{EdgeReservation, Rect, SurfaceHost, SurfaceKey};

/// Answers [`DisplayHost`] with the compositor's own logical geometry.
pub struct LinuxDisplayHost;

impl DisplayHost for LinuxDisplayHost {
    fn displays(&self) -> mandara_platform::Result<Vec<DisplayInfo>> {
        let outputs = crate::query_outputs().map_err(|err| {
            mandara_platform::PlatformError::Io(std::io::Error::other(err.to_string()))
        })?;
        Ok(outputs
            .into_iter()
            .map(|geo| DisplayInfo {
                name: geo.name,
                logical: Rect::new(geo.x, geo.y, geo.width, geo.height),
                // The xdg-output protocol carries no scale; the shell pairs
                // the logical size with GPUI's scale-aware displays where
                // it needs the factor.
                scale: 1.0,
                refresh_hz: None,
            })
            .collect())
    }

    fn subscribe(&self) -> mandara_platform::Result<std::sync::mpsc::Receiver<DisplayEvent>> {
        // The query's connection is kept warm between calls and sees
        // outputs plugged and unplugged on the next round trip, so Linux
        // re-queries per call rather than holding a subscription.
        Err(mandara_platform::PlatformError::Unsupported(
            "Linux reads the display layout by re-querying the warm xdg-output connection".into(),
        ))
    }
}

/// The Linux host of the surface contract: everything here already happens
/// in the surface's creation parameters and per-frame calls, so the
/// method bodies state where each capability lives today.
///
/// Constructed only to satisfy the contract's object-safety; the shell's
/// Linux code paths keep calling [`crate::layer`] and
/// [`crate::input_mask`] directly until the Windows port migrates callers
/// onto the trait (which lands with compiler feedback, not blind).
pub struct LinuxSurfaceHost;

impl SurfaceHost for LinuxSurfaceHost {
    fn set_input_region(
        &self,
        _surface: SurfaceKey,
        region: &[Rect],
    ) -> mandara_platform::Result<()> {
        // On Linux the input region is set per frame through GPUI's
        // Window::set_input_region by InputMaskRegistry::flush; the rects
        // arriving here are that region, but the GPUI window handle
        // travels with the registry, not this host.
        let _ = region;
        Err(mandara_platform::PlatformError::Unsupported(
            "set the input region through InputMaskRegistry::flush, which owns the GPUI window"
                .into(),
        ))
    }

    fn set_click_through(
        &self,
        _surface: SurfaceKey,
        _through: bool,
    ) -> mandara_platform::Result<()> {
        Err(mandara_platform::PlatformError::Unsupported(
            "click-through on Linux is the empty input region; register no bounds".into(),
        ))
    }

    fn reserve_edge(
        &self,
        edge: mandara_platform::surface::Edge,
        thickness: f32,
        _autohide: bool,
    ) -> mandara_platform::Result<EdgeReservation> {
        // The exclusive zone of the LayerSurfaceSpec reserves edges at
        // surface creation (an invisible Exclusion strip when the shell
        // surface ignores zones); there is no post-creation reservation to
        // make, so this reports what the caller's own spec already did.
        Err(mandara_platform::PlatformError::Unsupported(format!(
            "reserve {} px of the {} edge through the surface spec's exclusive zone at creation",
            thickness,
            edge_name(edge)
        )))
    }

    fn release_edge(&self, _reservation: EdgeReservation) -> mandara_platform::Result<()> {
        Err(mandara_platform::PlatformError::Unsupported(
            "edge reservations end when their exclusion surface closes".into(),
        ))
    }

    fn attach_desktop_layer(&self, _surface: SurfaceKey) -> mandara_platform::Result<()> {
        // The wallpaper's Background layer already sits behind the desktop
        // icons on Linux; there is nothing to re-parent.
        Ok(())
    }
}

fn edge_name(edge: mandara_platform::surface::Edge) -> &'static str {
    match edge {
        mandara_platform::surface::Edge::Top => "top",
        mandara_platform::surface::Edge::Bottom => "bottom",
        mandara_platform::surface::Edge::Left => "left",
        mandara_platform::surface::Edge::Right => "right",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_info_carries_the_compositor_geometry() {
        let host = LinuxDisplayHost;
        // The sandbox has no compositor: a failed query must surface as an
        // error, never a panic; on a session the returned list is the
        // compositor's own geometry (covered by outputs.rs's tests).
        match host.displays() {
            Ok(list) => assert!(list.iter().all(DisplayInfo::has_size)),
            Err(mandara_platform::PlatformError::Unsupported(reason)) => {
                panic!("display query is not an unsupported capability: {reason}")
            }
            Err(mandara_platform::PlatformError::Io(_)) => {}
        }
    }

    #[test]
    fn the_desktop_layer_needs_no_reparenting_on_linux() {
        let host = LinuxSurfaceHost;
        assert!(host.attach_desktop_layer(SurfaceKey(0)).is_ok());
    }
}
