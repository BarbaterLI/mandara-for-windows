//! Autostart through the user's registry Run key (the plan's P1.5).
//!
//! Linux autostarts through a systemd user unit or a desktop autostart
//! entry; Windows' per-user idiom is the Run value under `HKCU`, which
//! needs no elevation and leaves the machine's settings alone — matching
//! the rule that the shell never writes beyond the current user.
//!
//! `VERIFY(windows 0.62)`: the registry bindings here are written against
//! the Result-returning shapes (`RegCreateKeyExW`, `RegQueryValueExW`,
//! `RegSetValueExW`, `RegDeleteValueW`); if any returns a raw `WIN32_ERROR`
//! instead, adapt the one call site at the first Windows compile.

use mandara_platform::process::AutostartControl;
use mandara_platform::{PlatformError, Result};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegQueryValueExW,
    RegSetValueExW,
};

use crate::ffi;

/// The Run subkey every user's autostart reads.
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Mandara's value name in it.
const VALUE_NAME: &str = "Mandara";

pub struct RunKeyAutostart {
    /// The command currently recorded, if any.
    current: Option<String>,
}

impl RunKeyAutostart {
    pub fn new() -> Self {
        Self { current: read_run_value() }
    }
}

impl Default for RunKeyAutostart {
    fn default() -> Self {
        Self::new()
    }
}

impl AutostartControl for RunKeyAutostart {
    fn current(&self) -> Option<String> {
        self.current.clone()
    }

    fn set_enabled(&self, enabled: bool) -> Result<()> {
        if enabled {
            let command = run_command()?;
            write_run_value(&command)
        } else {
            delete_run_value()
        }
    }
}

/// What the Run value should hold: this binary, quoted, plus nothing —
/// the shell's own arguments are its defaults.
fn run_command() -> Result<String> {
    let exe = std::env::current_exe().map_err(PlatformError::Io)?;
    Ok(format!("\"{}\"", exe.display()))
}

/// Opens (or creates) the Run key with write rights.
fn open_run_key(write: bool) -> Result<HKEY> {
    let (owned, subkey) = ffi::pcw(RUN_KEY);
    let mut opened = HKEY::default();
    // SAFETY: the subkey string is null-terminated; the out handle is ours.
    // SAFETY: the subkey string is null-terminated; the out handle is ours.
    let result = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            if write { KEY_WRITE } else { KEY_READ },
            None,
            &mut opened,
            None,
        )
    };
    drop(owned);
    if result != ERROR_SUCCESS {
        // The registry bindings return WIN32_ERROR itself.
        return Err(PlatformError::Io(std::io::Error::from_raw_os_error(result.0 as i32)));
    }
    Ok(opened)
}

/// Reads Mandara's Run value, when enabled.
fn read_run_value() -> Option<String> {
    let key = open_run_key(false).ok()?;
    let (owned, name) = ffi::pcw(VALUE_NAME);
    let mut size = 0u32;
    // SAFETY: the value name is null-terminated; the sizing call probes
    // with a null buffer.
    let probed = unsafe {
        RegQueryValueExW(
            key,
            name,
            None,
            None,
            None,
            Some(&mut size),
        )
    };
    // The registry bindings return WIN32_ERROR itself; a successful probe
    // with a size is the value present.
    if probed == ERROR_SUCCESS && size > 0 {
        let mut buffer = vec![0u16; (size as usize / 2) + 1];
        // SAFETY: the buffer is sized by the probe.
        let read = unsafe {
            RegQueryValueExW(
                key,
                name,
                None,
                None,
                Some(buffer.as_mut_ptr() as *mut _),
                Some(&mut size),
            )
        };
        drop(owned);
        // SAFETY: the key handle is owned by this function.
        let _ = unsafe { RegCloseKey(key) };
        if read == ERROR_SUCCESS {
            let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            Some(String::from_utf16_lossy(&buffer[..len]))
        } else {
            None
        }
    } else {
        drop(owned);
        // SAFETY: the key handle is owned by this function.
        let _ = unsafe { RegCloseKey(key) };
        None
    }
}

/// Writes the Run value as `REG_SZ` (a null-terminated wide string).
fn write_run_value(command: &str) -> Result<()> {
    let key = open_run_key(true)?;
    let (owned, name) = ffi::pcw(VALUE_NAME);
    let data: Vec<u16> = command.encode_utf16().collect();
    // The value's bytes, little-endian, null included — the binding takes
    // the slice and derives its length.
    let bytes: Vec<u8> = data.iter().flat_map(|&word| word.to_le_bytes()).collect();
    // SAFETY: the value name is null-terminated; the data slice is the
    // null-terminated wide string's bytes.
    let result = unsafe { RegSetValueExW(key, name, None, REG_SZ, Some(&bytes)) };
    if result != ERROR_SUCCESS {
        return Err(PlatformError::Io(std::io::Error::from_raw_os_error(result.0 as i32)));
    }
    drop(owned);
    // SAFETY: the key handle is owned by this function.
    let _ = unsafe { RegCloseKey(key) };
    Ok(())
}

/// Removes the Run value; a missing value is already disabled.
fn delete_run_value() -> Result<()> {
    let key = open_run_key(true)?;
    let (owned, name) = ffi::pcw(VALUE_NAME);
    // SAFETY: the value name is null-terminated.
    let removed = unsafe { RegDeleteValueW(key, name) };
    drop(owned);
    // SAFETY: the key handle is owned by this function.
    let _ = unsafe { RegCloseKey(key) };
    // The registry bindings return WIN32_ERROR itself; already-gone is
    // the state asked for.
    if removed == ERROR_SUCCESS || removed == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(PlatformError::Io(std::io::Error::from_raw_os_error(removed.0 as i32)))
    }
}
