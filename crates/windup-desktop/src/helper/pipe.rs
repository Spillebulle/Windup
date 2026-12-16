//! The two one-way pipes between Windup and the helper, and the check each
//! side makes of the other: the same executable.

use std::fs::File;
use std::os::windows::io::{AsRawHandle, FromRawHandle};

use windows_sys::Win32::Foundation::{
    ERROR_PIPE_CONNECTED, GetLastError, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};

use super::win::{process_exe, same_exe, wide};

/// Which way the server's end of a pipe goes.
#[derive(Clone, Copy)]
pub enum Way {
    /// The server reads.
    In,
    /// The server writes.
    Out,
}

/// Makes the one instance of a pipe, open to `sddl`. `None` if it exists
/// already: another helper, or something squatting the name.
pub fn create(name: &str, sddl: &str, way: Way) -> Option<File> {
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let sddl_w = wide(sddl);
    // SAFETY: `sd` is freed below with LocalFree.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_w.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        log::warn!("helper: bad pipe security");
        return None;
    }
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };
    let access = match way {
        Way::In => PIPE_ACCESS_INBOUND,
        Way::Out => PIPE_ACCESS_OUTBOUND,
    };
    let name_w = wide(name);
    // SAFETY: plain FFI; `sa` and the strings outlive the call.
    let h = unsafe {
        CreateNamedPipeW(
            name_w.as_ptr(),
            access | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            &sa,
        )
    };
    // SAFETY: allocated by the conversion above; the pipe keeps its own copy.
    unsafe { LocalFree(sd as HLOCAL) };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return None;
    }
    // SAFETY: a fresh handle this File now owns.
    Some(unsafe { File::from_raw_handle(h as _) })
}

/// Waits for the client, and returns its process id.
pub fn accept(pipe: &File) -> Option<u32> {
    let h = pipe.as_raw_handle() as HANDLE;
    // SAFETY: a pipe handle this process made; synchronous.
    let ok = unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) };
    // SAFETY: plain call.
    if ok == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` outlives the call.
    (unsafe { GetNamedPipeClientProcessId(h, &mut pid) } != 0).then_some(pid)
}

/// The process at the server end of a pipe this process opened.
pub fn server_pid(pipe: &File) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: `pid` outlives the call.
    let ok = unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle() as HANDLE, &mut pid) };
    (ok != 0).then_some(pid)
}

/// Whether `pid` runs this very executable.
pub fn runs_our_exe(pid: u32) -> bool {
    match (process_exe(pid), std::env::current_exe()) {
        (Some(theirs), Ok(ours)) => same_exe(&theirs, &ours),
        _ => false,
    }
}
