//! Per-user font installation (the plan's P2.4 fonts service): the file
//! goes under the user's font directory and is recorded in the current
//! user's `Fonts` key — the Settings app's own "install for me" path,
//! which needs no administrator — then it is loaded for the session with
//! `AddFontResourceExW` and announced to running applications.

use std::path::{Path, PathBuf};

use mandara_platform::fonts::{InstalledFont, font_full_name};
use mandara_platform::{FontHost, PlatformError, Result};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, LPARAM, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AddFontResourceExW, FONT_RESOURCE_CHARACTERISTICS, RemoveFontResourceExW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegSetValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, WM_FONTCHANGE};

use crate::ffi;

/// The current user's font records, keyed by full name.
const USER_FONT_KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";
/// The user's font directory, under `%LOCALAPPDATA%`.
const USER_FONT_DIR: &str = r"Microsoft\Windows\Fonts";
/// Where a portable install keeps its fonts.
const PORTABLE_FONT_DIR: &str = "fonts";
/// What Windows' own records of TrueType and OpenType files end with.
const RECORD_SUFFIX: &str = " (TrueType)";

impl FontHost for crate::WindowsPlatform {
    fn install_for_user(&self, font: &[u8], file_name: &str) -> Result<InstalledFont> {
        let full_name = font_full_name(font).unwrap_or_else(|| stem_of(file_name));
        let path = font_dir().join(file_name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(PlatformError::Io)?;
        }
        // The same file again (the font already in place is locked against
        // rewriting; there is nothing to do for it).
        let unchanged = std::fs::read(&path).is_ok_and(|existing| existing == font);
        if !unchanged {
            std::fs::write(&path, font).map_err(PlatformError::Io)?;
        }
        record(&full_name, &path)?;
        load(&path)?;
        announce_change();
        Ok(InstalledFont {
            full_name,
            file_name: file_name.to_string(),
        })
    }

    fn uninstall_for_user(&self, font: &InstalledFont) -> Result<()> {
        let path = font_dir().join(&font.file_name);
        // A font nothing loaded any more is not an error to take out.
        let _ = unload(&path);
        announce_change();
        forget(&font.full_name)?;
        // A file an application still holds stays locked until it lets go:
        // the error says so rather than leaving a silent half-removal.
        std::fs::remove_file(&path).map_err(PlatformError::Io)
    }
}

/// The directory fonts are kept in: the user's font directory, or the
/// portable install's own folder.
fn font_dir() -> PathBuf {
    let dirs = crate::paths::app_dirs();
    if dirs.portable {
        return dirs.data.join(PORTABLE_FONT_DIR);
    }
    // `data` is `%LOCALAPPDATA%\mandara`: the font directory is its
    // sibling.
    dirs.data
        .parent()
        .map(|parent| parent.join(USER_FONT_DIR))
        .unwrap_or_else(|| dirs.data.join(PORTABLE_FONT_DIR))
}

/// The full name to record when the file has none: the file's stem.
fn stem_of(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(file_name)
        .to_string()
}

/// Loads the font file for this session (the system adds none of its
/// faces: a failure).
fn load(path: &Path) -> Result<()> {
    let (owned, name) = ffi::pcw(&path.display().to_string());
    // SAFETY: the path is ours and null-terminated; no private scope is
    // asked for.
    let added = unsafe { AddFontResourceExW(name, FONT_RESOURCE_CHARACTERISTICS(0), None) };
    drop(owned);
    if added == 0 {
        return Err(PlatformError::Io(std::io::Error::last_os_error()));
    }
    Ok(())
}

/// Takes the font file out of this session.
fn unload(path: &Path) -> bool {
    let (owned, name) = ffi::pcw(&path.display().to_string());
    // SAFETY: as above.
    let removed = unsafe { RemoveFontResourceExW(name, 0, None) }.as_bool();
    drop(owned);
    removed
}

/// Tells running applications that the font list changed.
fn announce_change() {
    // SAFETY: a broadcast of a message that carries no pointers.
    let _ = unsafe { PostMessageW(Some(HWND_BROADCAST), WM_FONTCHANGE, WPARAM(0), LPARAM(0)) };
}

/// Records the installed font under its full name.
fn record(full_name: &str, path: &Path) -> Result<()> {
    let key = open_font_key()?;
    let (owned, name) = ffi::pcw(&format!("{full_name}{RECORD_SUFFIX}"));
    // `REG_SZ`: the path, wide, with its terminator.
    let bytes: Vec<u8> = path
        .display()
        .to_string()
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    // SAFETY: the value name and the data are ours; the key is open.
    let written = unsafe { RegSetValueExW(key, name, None, REG_SZ, Some(&bytes)) };
    drop(owned);
    close(key);
    win32(written)
}

/// Removes the font's record; a missing record is already forgotten.
fn forget(full_name: &str) -> Result<()> {
    let key = open_font_key()?;
    let (owned, name) = ffi::pcw(&format!("{full_name}{RECORD_SUFFIX}"));
    // SAFETY: the value name is ours; the key is open.
    let deleted = unsafe { RegDeleteValueW(key, name) };
    drop(owned);
    close(key);
    if deleted == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        win32(deleted)
    }
}

/// Opens (or creates) the current user's font key for writing.
fn open_font_key() -> Result<HKEY> {
    let (owned, subkey) = ffi::pcw(USER_FONT_KEY);
    let mut opened = HKEY::default();
    // SAFETY: the subkey string is null-terminated; the out handle is
    // ours.
    let opened_by = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut opened,
            None,
        )
    };
    drop(owned);
    win32(opened_by)?;
    Ok(opened)
}

/// Closes a registry key this module opened.
fn close(key: HKEY) {
    // SAFETY: the key handle is this module's own.
    let _ = unsafe { RegCloseKey(key) };
}

/// A registry call's status as the crate's result (the bindings return
/// the status code itself).
fn win32(code: WIN32_ERROR) -> Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(PlatformError::Io(std::io::Error::from_raw_os_error(
            code.0 as i32,
        )))
    }
}
