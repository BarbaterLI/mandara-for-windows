//! Mandara service actors. Actors run as tasks on one shared runtime
//! ([`runtime`]) over shared D-Bus connections (dedicated threads remain
//! only for blocking client libraries: PulseAudio, Wayland clipboard, audio
//! output), and talk to the UI exclusively through channels. Commands may
//! carry a reply channel so CLI callers receive structured results.

#[cfg(test)]
#[cfg(all(test, any(target_os = "linux", target_os = "freebsd")))]
mod test_process;

/// The archive path rules, on every platform (the plugin runtime checks
/// entries with them); the installer that reads archives is below.
pub mod archive_paths;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod accounts;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod actor;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod adhan;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod app_install;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod app_permissions;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod app_scope;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod app_themes;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod app_uninstall;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod appearance;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod audio;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod authenticator;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod backlight;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod backups;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod bluetooth;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod boot;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod breaks;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod bt_agent;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod calendar;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod ci;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod clipboard;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod color_picker;
pub mod command_agent;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod commons;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod companion_run;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod compositor_config;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod config_save;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod containers;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod crashes;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod credentials;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod cursors;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod ddc;
pub mod depth_model;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod desktop_feeds;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod desktop_notify;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod drives;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod editor;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod equalizer;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod fd_limit;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod feeds;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod file_chooser;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod file_claim;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod file_engine;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod file_manager;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod font_library;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod font_sync;
#[cfg(any(test, target_os = "freebsd"))]
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod freebsd;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod gamma;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod git_repos;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod hadith;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod home_assistant;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod hooks;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod icons;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod idle;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod jannah;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod keepassxc;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod keybinds;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod keyring_prompt;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod leds;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod local_ai;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod location;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod logind;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod lyrics;
pub mod marketplace;
pub mod memory;
pub mod models;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod mountinfo;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod mpris;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod net_speed;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod network;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod night_light;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod nm_admin;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod nm_agent;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod notifications;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod notify_policy;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod ocr;
pub mod offline;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod outputs;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod phone_connect;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod plasma_lock;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod plugin_files;
pub mod plugin_net;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod polkit;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod ports;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod power;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod prayer;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod presentation;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod privacy;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod private_fs;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod processes;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod progress;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod quran;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod radio;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod reaper;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod recording;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod reddit;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod renderer_worker;
pub mod runtime;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod screencopy;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod screenshot;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod self_update;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod session;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod share;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod shortcuts;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod sleep;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod sound_themes;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod sounds;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod soundscapes;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod spectrum;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod stash_fetch;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod steam_libraries;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod studio_feed;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod system_events;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod system_fonts;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod system_theme;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod systemd;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod sysupdate;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod tailscale;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod theme_pkg;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod timedate;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod toplevels;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod translator;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod tray;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod updates;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod video_convert;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod uptime;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod vpointer;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod vt;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod wallgen;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod wallhaven;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod weather;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod web_api;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod window_capture;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod world_clock;

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use actor::ServiceHandle;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use audio::{AudioCommand, AudioService, AudioState, spawn_audio_service};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use bluetooth::{BluetoothCommand, BluetoothService, BluetoothState, spawn_bluetooth_service};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use clipboard::{
    ClipEntry, ClipboardCommand, ClipboardService, ClipboardState, spawn_clipboard_service,
};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use mpris::{MediaCommand, MediaService, MediaState, PlaybackStatus, spawn_media_service};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use network::{NetworkCommand, NetworkService, NetworkState, spawn_network_service};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use notifications::{
    Notification, NotificationCommand, NotificationService, NotificationsState, Urgency,
    spawn_notification_service,
};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use session::SessionAction;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use weather::{
    Condition, WeatherCommand, WeatherQuery, WeatherService, WeatherState, spawn_weather_service,
};
