//! Platform-neutral surface capabilities.
//!
//! Mandara's Linux window layer is the `zwlr_layer_shell_v1` surface family
//! in `mandara-core/src/layer.rs`: every surface is described by a role, a
//! stack level, an anchor and an exclusive zone, and the compositor honours
//! per-frame input regions (see `mandara-core/src/input_mask.rs`). Windows
//! has no layer shell, so the port rebuilds each capability from Win32
//! pieces (the plan's §4.4): top-most layered windows with
//! `WS_EX_TRANSPARENT` toggling for click-through, AppBar edge reservations
//! for the bar and dock, and a desktop layer attached behind the desktop
//! icons. This module states that contract so callers can address either
//! platform through it.

use crate::Result;

/// Integer surface-local rectangle, in logical pixels. Compositors work in
/// integer surface-local coordinates, and so does Windows hit-testing
/// (physical pixels scaled by the DPI factor at the window).
///
/// Defined here because both the surface (input regions) and display
/// (logical geometry) contracts use it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// A rect with non-negative area; degenerate ones are dropped by
    /// [`crate::input::RegionModel::register`] instead.
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
}

/// Which of the shell's surfaces this is; determines its stacking and input
/// behaviour on every platform. Mirrors `mandara-core`'s `SurfaceRole`, whose
/// namespace list is the compositor-facing identity on Linux.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SurfaceRole {
    Bar,
    Wallpaper,
    /// A copy of the wallpaper shown between workspaces (no pointer input).
    WallpaperBackdrop,
    /// A wallpaper transition played over the software wallpaper.
    WallpaperTransition,
    Osd,
    Notifications,
    Launcher,
    Lock,
    /// An invisible strip that only reserves the bar's exclusive zone.
    Exclusion,
    Dock,
    Switcher,
    Installer,
    /// An interactive desktop card or GPU visualizer.
    Desktop,
    DesktopMenu,
    DesktopEdit,
    /// Plugin panels popped out of the bar.
    Floating,
    /// Stash's floating shelves and their quick look.
    Stash,
}

impl SurfaceRole {
    /// Stack level the surface opens at, matching the layer each role uses
    /// on Linux (`mandara-core/src/layer.rs`'s constructors).
    pub fn stack_level(self) -> StackLevel {
        match self {
            Self::Wallpaper | Self::WallpaperBackdrop => StackLevel::Background,
            Self::WallpaperTransition
            | Self::Osd
            | Self::Notifications
            | Self::DesktopMenu
            | Self::Stash => StackLevel::Overlay,
            _ => StackLevel::Top,
        }
    }

    /// Whether the surface ever takes keyboard focus (launcher, lock and the
    /// bar do; wallpaper and strips never do).
    pub fn wants_keyboard(self) -> bool {
        matches!(
            self,
            Self::Bar | Self::Launcher | Self::Lock | Self::Floating | Self::Switcher
        )
    }
}

/// Where a surface sits relative to other windows. Linux maps these to the
/// four `zwlr_layer_shell_v1` layers; Windows maps them to top-most
/// banding plus z-order management.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StackLevel {
    Background,
    Default,
    Top,
    Overlay,
}

/// Keyboard interactivity, from `zlayer_shell`'s three grades.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum KeyboardFocus {
    #[default]
    None,
    /// Only while the surface is directly interacted with (the bar, panels).
    OnDemand,
    /// Takes exclusive keyboard focus (the lock screen, the launcher).
    Exclusive,
}

/// The edges a surface anchors to (a `zwlr_layer_shell_v1` anchor set on
/// Linux; position + top-most banding on Windows).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Edges(pub u8);

impl Edges {
    pub const TOP: Self = Self(0b0001);
    pub const BOTTOM: Self = Self(0b0010);
    pub const LEFT: Self = Self(0b0100);
    pub const RIGHT: Self = Self(0b1000);
    pub const ALL: Self = Self(0b1111);

    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The single edge this set names, when it names exactly one.
    pub fn single(self) -> Option<Edge> {
        match self {
            Self(0b0001) => Some(Edge::Top),
            Self(0b0010) => Some(Edge::Bottom),
            Self(0b0100) => Some(Edge::Left),
            Self(0b1000) => Some(Edge::Right),
            _ => None,
        }
    }
}

impl std::ops::BitOr for Edges {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// One screen edge, for edge reservations.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

/// Identifies an open surface within this process. Opaque per platform
/// (the GPUI window id on Linux, the `HWND` as a pointer-sized integer on
/// Windows); only the host that handed it out may interpret it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceKey(pub usize);

/// Platform-neutral counterpart of `mandara-core`'s `LayerSurfaceSpec`:
/// what to open, not how. Logical magnitudes in f32 (the exclusions
/// strips are 1 px, fractions of a pixel are real under fractional
/// scaling).
#[derive(Clone, Debug)]
pub struct SurfaceSpec {
    pub role: SurfaceRole,
    pub stack: StackLevel,
    pub anchor: Edges,
    /// Surface size in logical pixels; `None` in a dimension stretches to
    /// the edge being anchored to (GPUI's zero-stretch is the Linux idiom;
    /// Windows sizes the window explicitly).
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// Reserves this many logical pixels of exclusive zone along the
    /// anchored edge, or ignores every other surface's zone
    /// (see [`Self::ignore_zones`]).
    pub exclusive: Option<f32>,
    pub keyboard: KeyboardFocus,
    /// The display to open on, by host-assigned id; `None` = the primary.
    pub display: Option<u64>,
}

impl SurfaceSpec {
    /// Ignores other surfaces' exclusive zones (the shell surface does).
    pub fn ignore_zones(mut self) -> Self {
        self.exclusive = None;
        self
    }
}

/// An edge reservation handed out by [`SurfaceHost::reserve_edge`]; release
/// it with [`SurfaceHost::release_edge`]. Opaque per platform (an AppBar id
/// on Windows).
#[derive(Clone, Debug)]
pub struct EdgeReservation {
    /// Free-form platform identifier the host recognizes on release.
    pub token: String,
    /// The edge and thickness it reserved, for diagnostics.
    pub edge: Edge,
    pub thickness: f32,
}

/// Post-creation surface services. Opening a surface stays with the window
/// framework (GPUI on both platforms); what the platform host adds is the
/// per-frame and lifecycle behaviour the framework does not abstract:
/// input regions, click-through, edge reservations and the desktop layer.
///
/// On Linux all of this lives in the surface's creation parameters
/// (`WindowKind::LayerShell` options) plus `wl_surface.set_input_region`
/// per frame, so the Linux host forwards to what `mandara-core` already
/// does. On Windows these are the Win32 primitives in
/// `mandara-platform-windows`: `WS_EX_TRANSPARENT` toggling driven by
/// cursor containment in the input region, `SHAppBarMessage` AppBar
/// registration, and `SetParent` onto the `WorkerW` behind the desktop
/// icons.
pub trait SurfaceHost {
    /// Applies this frame's input region: only these rects receive pointer
    /// input; the rest of the surface passes clicks through to whatever is
    /// underneath. The Linux host calls `wl_surface.set_input_region`; the
    /// Windows host stores the region and switches `WS_EX_TRANSPARENT` on
    /// and off as the cursor enters and leaves it (nothing may poll: the
    /// caller re-applies each frame it changes, from its existing
    /// per-frame commit).
    fn set_input_region(&self, surface: SurfaceKey, region: &[Rect]) -> Result<()>;

    /// Directly toggles click-through for the whole surface, regardless of
    /// any input region. On Linux this is the input region being empty; on
    /// Windows it is the `WS_EX_TRANSPARENT` style bit.
    fn set_click_through(&self, surface: SurfaceKey, through: bool) -> Result<()>;

    /// Asks the system to reserve `thickness` logical pixels along `edge`
    /// for this shell, so maximized windows avoid it. On Windows this
    /// registers an AppBar (`SHAppBarMessage`: `ABM_NEW`, `ABM_QUERYPOS`,
    /// `ABM_SETPOS`, and `ABM_SETAUTOHIDEBAR` when `autohide`); on Linux the
    /// exclusive zone does this at surface creation, so a reservation may
    /// already be implied by the surface spec and the host can fold this
    /// into it. The system notifies later changes (a taskbar appearing,
    /// resolution changes) through the host's event surface; respond by
    /// re-querying and re-setting the position.
    fn reserve_edge(&self, edge: Edge, thickness: f32, autohide: bool) -> Result<EdgeReservation>;

    /// Gives an edge reservation back (`ABM_REMOVE` on Windows).
    fn release_edge(&self, reservation: EdgeReservation) -> Result<()>;

    /// Parents the surface to the layer behind the desktop icons, for the
    /// wallpaper and desktop widgets. On Windows this finds the `WorkerW`
    /// behind `SHELLDLL_DefView` and `SetParent`s onto it (the Lively
    /// Wallpaper mount); on Linux the Background layer already sits there,
    /// so the host accepts and does nothing.
    fn attach_desktop_layer(&self, surface: SurfaceKey) -> Result<()>;
}
