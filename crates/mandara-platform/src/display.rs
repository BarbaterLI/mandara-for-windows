//! Display geometry contracts.
//!
//! On Linux GPUI derives display bounds from the `wl_output` integer scale,
//! which is wrong under fractional scaling, so `mandara-core` asks the
//! compositor over `zxdg_output_manager_v1` (`mandara-core/src/outputs.rs`)
//! and the Linux host of [`DisplayHost`] delegates to that query. Windows
//! reports logical geometry correctly through its DPI virtualization, so its
//! host will read `QueryDisplayConfig` / the GPUI display list once the
//! window layer integration lands (stage 1, P1.3+); until then it answers
//! [`crate::PlatformError::Unsupported`] with this reason.

use std::sync::mpsc::Receiver;

use crate::surface::Rect;

/// One display's logical geometry and scale.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayInfo {
    /// The display's name, as the platform calls it (`eDP-1` on Linux, the
    /// monitor's device name on Windows); may be empty.
    pub name: String,
    /// Logical desktop position (top-left) and size.
    pub logical: Rect,
    /// UI scale factor (1.5 means 2560 physical px are 1707 logical px).
    pub scale: f32,
    /// Refresh rate in hertz when the platform reports it.
    pub refresh_hz: Option<u32>,
}

impl DisplayInfo {
    /// Both logical dimensions must arrive before a surface can be sized.
    pub fn has_size(&self) -> bool {
        self.logical.w > 0 && self.logical.h > 0
    }
}

/// A change in the display layout.
#[derive(Clone, Debug, PartialEq)]
pub enum DisplayEvent {
    Added(DisplayInfo),
    Changed { name: String, now: DisplayInfo },
    Removed { name: String },
}

/// Reads and watches the display layout. The list is ordered as the
/// platform numbers displays; pairing a display with a GPUI id stays with
/// the caller (Linux: `mandara-core::pair_displays`).
pub trait DisplayHost {
    /// Every display's logical geometry, in the order they appeared.
    fn displays(&self) -> crate::Result<Vec<DisplayInfo>>;

    /// Subscribes to display changes. The default is a no-subscription:
    /// Linux re-queries per call (the `zxdg_output` connection stays warm),
    /// and Windows gains the subscription when its host lands, from
    /// `WM_DISPLAYCHANGE` on the message window the AppBar registers.
    fn subscribe(&self) -> crate::Result<Receiver<DisplayEvent>> {
        Err(crate::PlatformError::Unsupported(
            "display change notifications: this platform re-queries instead".into(),
        ))
    }
}
