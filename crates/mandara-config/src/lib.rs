//! Mandara configuration: the TOML schema, the reactive [`ConfigStore`] with
//! its file watcher, and XDG [`paths`].

use std::path::Path;

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod admin;
pub mod alerts;
pub mod app_themes;
pub mod apps;
pub mod auth_design;
pub mod bar_display;
pub mod bar_items;
pub mod bar_menu;
pub mod bar_styles;
pub mod bars;
pub mod components;
pub mod compositor;
pub mod compositor_theme;
pub mod conflicts;
pub mod connectivity;
pub mod desktop;
pub mod desktop_cards;
pub mod desktop_menu;
pub mod desktop_widgets;
pub mod dock;
pub mod doctor;
pub mod equalizer;
pub mod floating;
pub mod grain;
pub mod input;
pub mod jay;
pub mod keybinds;
pub mod kwin;
pub mod login_layout;
pub mod looks;
pub mod mango_keys;
pub mod migration;
pub mod motion;
pub mod open;
pub mod outputs;
pub mod patch;
pub mod paths;
pub mod pinnacle;
mod plugin_grants;
pub mod plugin_switches;
pub mod power;
pub mod preauth;
pub mod profiles;
pub mod recorder;
mod regular;
pub mod salvage;
pub mod schema;
pub mod side_bars;
pub mod side_edges;
pub mod sidebar;
pub mod stash;
pub mod store;
pub mod studio;
pub mod surfaces;
pub mod taskbar;
pub mod upgrade;
pub mod user_looks;
pub mod wallgen;
pub mod widget_kinds;
pub mod widget_settings;
pub mod widget_style;
pub mod widget_text;
pub mod window_motion;
pub mod workflow;

#[cfg(all(test, any(target_os = "linux", target_os = "freebsd")))]
mod river_check;
#[cfg(test)]
mod validator_tests;

pub use motion::MotionConfig;
pub use schema::*;
pub use store::{ConfigStore, ConfigWatcher, ReloadOutcome, Repaired, write_atomic};
pub mod agent;

/// Makes the rename or removal into `dir` durable where a folder can be
/// opened and synced (Linux and FreeBSD); Windows opens neither, and
/// its rename is durable as it is.
pub(crate) fn sync_folder(dir: &Path) -> std::io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    { std::fs::File::open(dir)?.sync_all() }
    #[cfg(windows)]
    { let _ = dir; Ok(()) }
}

/// A link at `link` to `target`, made the way the platform makes links:
/// one kind of link on Linux and FreeBSD; a file's or a folder's on
/// Windows (which takes the right to make them, and an error without it).
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(crate) fn make_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
pub(crate) fn make_link(target: &Path, link: &Path) -> std::io::Result<()> {
    if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}
