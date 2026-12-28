//! COM for this crate's hosts: the audio and media services initialize it
//! on the threads that call into it.

/// Makes this thread a COM apartment if it is none yet (the one Windows
/// Runtime calls need as well). A thread that initialized COM already
/// (`S_FALSE`) or as something else (`RPC_E_CHANGED_MODE`, a UI thread's
/// single-threaded apartment) is fine: COM and WinRT work on it either
/// way, so the status goes unread.
pub(crate) fn ensure_com() {
    // SAFETY: no reserved parameter; the multi-threaded apartment is what
    // the callbacks and the calls of the audio and media hosts are
    // written for.
    let _ = unsafe {
        windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        )
    };
}
