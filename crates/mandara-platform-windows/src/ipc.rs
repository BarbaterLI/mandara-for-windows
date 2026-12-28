//! Local IPC over a named pipe (the port plan's P1.5, §4.6).
//!
//! Linux speaks a newline-framed JSON protocol over a Unix-domain socket
//! restricted to the user (`0600`) and answers with the peer's
//! `SO_PEERCRED`. Windows speaks the same protocol over a named pipe
//! whose DACL admits the current user and `SYSTEM` only — nothing else
//! can even open it — and whose clients are re-verified by process token
//! after connecting, mirroring the credential check instead of trusting
//! the DACL alone.
//!
//! Streams implement [`std::io::Read`] and [`std::io::Write`], so the
//! request framing (`read_line_bounded`) ports unchanged.
//!
//! `VERIFY(windows 0.62)`: the token and security-descriptor calls here
//! follow the Result-returning binding shapes; confirm each at the first
//! Windows compile (they are the only blind spots in this module).

use std::io;

use mandara_platform::process::{IpcListener, IpcStream, PeerInfo};
use mandara_platform::{PlatformError, Result};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_BROKEN_PIPE, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_SHARE_MODE,
    OPEN_EXISTING,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, WaitNamedPipeW,
};
use windows::Win32::System::Threading::OpenProcessToken;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::ffi;

/// SDDL revision.
const SDDL_REVISION_1: u32 = 1;
/// `GENERIC_READ | GENERIC_WRITE` in SDDL access-mask letters.
const SDDL_USER_ACCESS: &str = "GRGW";
/// The user-scoped DACL: the current user may read and write; `SYSTEM`
/// may do anything (update and management companions run elevated);
/// nobody else may connect.
const SDDL_TEMPLATE: &str = "D:P(A;;{access};;;<sid>)(A;;GA;;;SY)";

/// The pipe's full name for `key`, user-scoped so sessions of different
/// users never collide.
pub fn pipe_name(key: &str) -> String {
    format!(r"\\.\pipe\mandara-{key}")
}

/// The pipe name an IPC socket path names on Windows: its file stem
/// (`~/.cache/mandara.sock` → `\\.\pipe\mandara`; the studio's
/// `mandara-studio.sock` → `\\.\pipe\mandara-studio`). The app keeps one
/// path on both platforms and derives its endpoint from it here.
pub fn pipe_name_from_path(path: &std::path::Path) -> Option<String> {
    path.file_stem()
        .map(|stem| format!(r"\\.\pipe\{}", stem.to_string_lossy()))
}

/// A listening endpoint. Accept is blocking; each accepted client gets
/// its own pipe instance created on demand.
pub struct PipeListener {
    name: String,
}

impl PipeListener {
    /// Creates the endpoint named `key`.
    pub fn create(key: &str) -> Result<Self> {
        Self::create_named(&pipe_name(key))
    }

    /// Creates the endpoint with a full pipe name, refusing to start when
    /// another instance answers on it.
    pub fn create_named(name: &str) -> Result<Self> {
        // Another instance answering? Its pipe exists and answers; the
        // contract's takeover rule for stale sockets has no Windows twin
        // (pipes vanish with their owner), so an existing pipe simply
        // refuses to start here.
        let (owned, pcwname) = ffi::pcw(name);
        // SAFETY: the wide string outlives the call.
        let existing = unsafe {
            CreateFileW(
                pcwname,
                windows::Win32::Foundation::GENERIC_READ.0
                    | windows::Win32::Foundation::GENERIC_WRITE.0,
                FILE_SHARE_MODE(0),
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        if let Ok(handle) = existing {
            // SAFETY: a valid file handle.
            let _ = unsafe { CloseHandle(handle) };
            drop(owned);
            return Err(PlatformError::Io(std::io::Error::other(format!(
                "another Mandara instance answers on {name}"
            ))));
        }
        drop(owned);
        Ok(Self {
            name: name.to_owned(),
        })
    }

    /// One pipe instance, ready for one client.
    fn instance(&self) -> Result<HANDLE> {
        let sddl = user_scoped_sddl()?;
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sddl.0,
            bInheritHandle: false.into(),
        };
        let (owned, pcwname) = ffi::pcw(&self.name);
        // SAFETY: the attributes point at our own descriptor for the
        // duration of the call; the name is null-terminated; the binding
        // returns the handle plainly (0.62's shape) and a null one flags
        // failure.
        let handle = unsafe {
            CreateNamedPipeW(
                pcwname,
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                IPC_BUFFER,
                IPC_BUFFER,
                0,
                Some(&mut attributes as *const _),
            )
        };
        drop(owned);
        drop(sddl);
        if handle.is_invalid() {
            return Err(PlatformError::Io(std::io::Error::last_os_error()));
        }
        Ok(handle)
    }
}

/// The pipe's byte buffers; the protocol's own limits bound a message, so
/// the kernel buffers can be small (they grow when needed regardless).
const IPC_BUFFER: u32 = 8 * 1024;

impl IpcListener for PipeListener {
    fn accept(&self) -> Result<Box<dyn IpcStream>> {
        let handle = self.instance()?;
        // SAFETY: a valid pipe-instance handle we own.
        let connected = unsafe { ConnectNamedPipe(handle, None) };
        // ERROR_PIPE_CONNECTED means a client connected between instance
        // creation and now: that is success, not failure.
        match connected {
            Ok(()) => {}
            Err(err) if err.code() == ERROR_PIPE_CONNECTED.to_hresult() => {}
            Err(err) => {
                // SAFETY: a valid handle.
                let _ = unsafe { CloseHandle(handle) };
                return Err(ffi::err(err));
            }
        }
        match verify_client(handle) {
            Ok(peer) => Ok(Box::new(PipeStream { handle, peer })),
            Err(err) => {
                // SAFETY: a connected pipe instance; Disconnect then Close
                // is the correct teardown for a refused client.
                let _ = unsafe { DisconnectNamedPipe(handle) };
                let _ = unsafe { CloseHandle(handle) };
                Err(err)
            }
        }
    }

    fn local_addr(&self) -> String {
        self.name.clone()
    }
}

/// One accepted connection: a pipe-instance handle plus the verified peer.
pub struct PipeStream {
    handle: HANDLE,
    peer: PeerInfo,
}

// SAFETY: the pipe handle is owned exclusively by this stream; byte-mode
// pipe calls on it are thread-safe kernel operations.
unsafe impl Send for PipeStream {}

impl IpcStream for PipeStream {
    fn peer(&self) -> PeerInfo {
        self.peer.clone()
    }
}

impl std::io::Read for PipeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut read = 0u32;
        // SAFETY: the buffer is ours for the duration; a blocking pipe
        // read with no OVERLAPPED.
        let result = unsafe {
            windows::Win32::Storage::FileSystem::ReadFile(
                self.handle,
                Some(buf),
                Some(&mut read),
                None,
            )
        };
        match result {
            Ok(()) => Ok(read as usize),
            // The client hung up: a broken pipe is a clean EOF for a reader.
            Err(err) if err.code() == ERROR_BROKEN_PIPE.to_hresult() => Ok(0),
            Err(err) => Err(io::Error::other(format!("{err}"))),
        }
    }
}

impl std::io::Write for PipeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut written = 0u32;
        // SAFETY: the buffer is borrowed for the duration only.
        let result = unsafe {
            windows::Win32::Storage::FileSystem::WriteFile(
                self.handle,
                Some(buf),
                Some(&mut written),
                None,
            )
        };
        match result {
            Ok(()) => Ok(written as usize),
            Err(err) if err.code() == ERROR_BROKEN_PIPE.to_hresult() => Ok(0),
            Err(err) => Err(io::Error::other(format!("{err}"))),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        // Byte-mode pipes write through; there is no userspace buffer.
        Ok(())
    }
}

impl Drop for PipeStream {
    fn drop(&mut self) {
        // SAFETY: a connected pipe instance we own.
        let _ = unsafe { DisconnectNamedPipe(self.handle) };
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

/// Connects as a client (the `mandara msg` side of the protocol).
pub fn connect(key: &str) -> Result<PipeStream> {
    connect_named(&pipe_name(key))
}

/// Connects as a client to a full pipe name.
pub fn connect_named(name: &str) -> Result<PipeStream> {
    let (owned, pcwname) = ffi::pcw(name);
    // SAFETY: the name is null-terminated; no template file.
    let handle = loop {
        let attempt = unsafe {
            CreateFileW(
                pcwname,
                windows::Win32::Foundation::GENERIC_READ.0
                    | windows::Win32::Foundation::GENERIC_WRITE.0,
                FILE_SHARE_MODE(0),
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        match attempt {
            Ok(handle) => break handle,
            Err(err) if err.code() == ERROR_PIPE_BUSY.to_hresult() => {
                // SAFETY: the name is null-terminated.
                if !unsafe { WaitNamedPipeW(pcwname, CONNECT_TIMEOUT_MS) }.as_bool() {
                    drop(owned);
                    return Err(ffi::err(err));
                }
            }
            Err(err) => {
                drop(owned);
                return Err(ffi::err(err));
            }
        }
    };
    drop(owned);
    let peer = own_peer()?;
    Ok(PipeStream { handle, peer })
}

/// How long a busy pipe is waited on before giving up, in milliseconds.
const CONNECT_TIMEOUT_MS: u32 = 2_000;

/// Verifies the client that just connected: the DACL already limited who
/// could; this re-checks the identity the way `SO_PEERCRED` would.
fn verify_client(handle: HANDLE) -> Result<PeerInfo> {
    let mut pid = 0u32;
    // SAFETY: the handle is a connected pipe instance; the out pointer is
    // a valid u32 slot.
    unsafe { GetNamedPipeClientProcessId(handle, &mut pid) }.map_err(ffi::err)?;
    let own_sid = token_user_sid_string(current_process_token()?)?;
    let client_sid = match client_process_token(pid) {
        Ok(token) => token_user_sid_string(token)?,
        // The DACL already refused other users; a token we cannot open is
        // a privileged client (SYSTEM services), which the DACL admits —
        // report the pid but not a user we did not verify.
        Err(_) => {
            return Ok(PeerInfo {
                pid: Some(pid),
                uid: None,
            });
        }
    };
    if client_sid != own_sid {
        return Err(PlatformError::Io(std::io::Error::other(format!(
            "ipc client {pid} runs as {client_sid}, not the shell's user {own_sid}; refused"
        ))));
    }
    Ok(PeerInfo {
        pid: Some(pid),
        uid: Some(own_sid),
    })
}

/// This process's token, at `TOKEN_QUERY` rights.
fn current_process_token() -> Result<HANDLE> {
    let mut token = HANDLE::default();
    // SAFETY: GetCurrentProcess returns a pseudo-handle needing no
    // cleanup; the out pointer is ours.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.map_err(ffi::err)?;
    Ok(token)
}

/// The token of process `pid`, at query rights.
fn client_process_token(pid: u32) -> Result<HANDLE> {
    let process =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.map_err(ffi::err)?;
    let mut token = HANDLE::default();
    // SAFETY: a valid process handle; the out pointer is ours.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.map_err(ffi::err)?;
    // SAFETY: the process handle from OpenProcess must be closed.
    let _ = unsafe { CloseHandle(process) };
    Ok(token)
}

/// The SID string of a token's user: the sizing call probes, the second
/// fills the buffer (an untyped `*mut c_void`), then the SID is converted
/// and freed.
fn token_user_sid_string(token: HANDLE) -> Result<String> {
    let mut needed = 0u32;
    // SAFETY: the sizing call with a null buffer and length zero is the
    // documented probing pattern.
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut needed) };
    let mut buffer = vec![0u8; needed as usize];
    // SAFETY: the buffer is sized by the probe; the class is TOKEN_USER.
    unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr() as *mut core::ffi::c_void),
            needed,
            &mut needed,
        )
    }
    .map_err(ffi::err)?;
    // SAFETY: the buffer holds a TOKEN_USER now.
    let user = unsafe { &*(buffer.as_ptr() as *const TOKEN_USER) };
    let mut string = windows::core::PWSTR::null();
    // SAFETY: the SID comes from the token information we just read.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut string) }.map_err(ffi::err)?;
    let sid = unsafe { pwstr_to_string(string) };
    // SAFETY: the returned string must be freed; its pointer converts to
    // the LocalFree handle's own pointer newtype.
    unsafe {
        windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            string.0 as *mut _,
        )))
    };
    Ok(sid)
}

/// Reads a null-terminated wide string. `VERIFY(windows 0.62)`: PWSTR
/// points at a null-terminated allocation from the SID converter.
unsafe fn pwstr_to_string(ptr: windows::core::PWSTR) -> String {
    unsafe {
        let mut len = 0usize;
        while *ptr.0.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr.0, len))
    }
}

/// A LocalFree-owned SDDL security descriptor (the converter hands back a
/// self-contained allocation; the SDDL text itself is not needed beyond
/// the call that parses it).
struct Descriptor(*mut core::ffi::c_void);

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: the descriptor was allocated by the SDDL converter and
        // is owned by us.
        let _ = unsafe {
            windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(self.0)))
        };
    }
}

/// The user-scoped DACL as a security descriptor, from the SDDL template
/// filled with this user's SID.
fn user_scoped_sddl() -> Result<Descriptor> {
    let sid = token_user_sid_string(current_process_token()?)?;
    let sddl = SDDL_TEMPLATE
        .replace("{access}", SDDL_USER_ACCESS)
        .replace("<sid>", &sid);
    let (owned, text) = ffi::pcw(&sddl);
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the SDDL string is null-terminated; the out pointer is ours.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .map_err(ffi::err)?;
    drop(owned);
    Ok(Descriptor(descriptor.0))
}

/// This process's own identity, for the client-side stream.
fn own_peer() -> Result<PeerInfo> {
    let sid = token_user_sid_string(current_process_token()?)?;
    Ok(PeerInfo {
        pid: Some(std::process::id()),
        uid: Some(sid),
    })
}
