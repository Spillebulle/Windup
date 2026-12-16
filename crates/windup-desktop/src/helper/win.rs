//! Win32 facts both sides of the helper need: who the user is, which
//! session, which executable a process runs, and whether it is elevated.

use std::path::PathBuf;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, HWND, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

/// A handle closed on drop.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a handle this module opened and nobody else closes.
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn process(pid: u32) -> Option<Owned> {
    // SAFETY: plain FFI; a null result is checked.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    (!h.is_null()).then_some(Owned(h))
}

fn token(process: HANDLE) -> Option<Owned> {
    let mut t: HANDLE = std::ptr::null_mut();
    // SAFETY: `t` outlives the call; failure is checked.
    let ok = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut t) };
    (ok != 0).then_some(Owned(t))
}

fn elevated_token(token: HANDLE) -> bool {
    let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut len = 0u32;
    // SAFETY: the buffer is a TOKEN_ELEVATION of the size given.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            (&mut e as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
    };
    ok != 0 && e.TokenIsElevated != 0
}

/// Whether this process runs elevated.
pub fn self_elevated() -> bool {
    // SAFETY: the pseudo handle needs no closing.
    let me = unsafe { GetCurrentProcess() };
    token(me).is_some_and(|t| elevated_token(t.0))
}

/// Whether the process `pid` runs elevated. Seen from a process that is
/// not, an elevated process's token cannot be opened: that counts as yes.
/// A process that cannot be opened at all (protected) counts too: only the
/// helper can reach it, if anything can.
pub fn process_elevated(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let Some(p) = process(pid) else {
        return true;
    };
    match token(p.0) {
        Some(t) => elevated_token(t.0),
        None => true,
    }
}

/// The process a window belongs to.
pub fn window_pid(hwnd: isize) -> u32 {
    let mut pid = 0u32;
    // SAFETY: any handle is allowed; `pid` outlives the call.
    unsafe { GetWindowThreadProcessId(hwnd as HWND, &mut pid) };
    pid
}

/// Whether input for this window is out of a non-elevated process's reach.
pub fn window_elevated(hwnd: isize) -> bool {
    hwnd != 0 && process_elevated(window_pid(hwnd))
}

/// The executable a process runs.
pub fn process_exe(pid: u32) -> Option<PathBuf> {
    let p = process(pid)?;
    let mut buf = vec![0u16; 32_768];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` u16s.
    let ok =
        unsafe { QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) };
    (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

/// Whether two paths name the same file, as Windows compares names.
pub fn same_exe(a: &std::path::Path, b: &std::path::Path) -> bool {
    let norm = |p: &std::path::Path| {
        std::fs::canonicalize(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .to_lowercase()
    };
    norm(a) == norm(b)
}

/// This process's Windows session.
pub fn session() -> u32 {
    let mut s = 0u32;
    // SAFETY: `s` outlives the call.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut s) };
    s
}

/// The SID of the user this process runs as, as `S-1-5-…`.
pub fn user_sid() -> Option<String> {
    // SAFETY: the pseudo handle needs no closing.
    let t = token(unsafe { GetCurrentProcess() })?;
    let mut len = 0u32;
    // SAFETY: a size query: no buffer.
    unsafe { GetTokenInformation(t.0, TokenUser, std::ptr::null_mut(), 0, &mut len) };
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: `buf` is at least `len` bytes, 8-aligned.
    let ok = unsafe { GetTokenInformation(t.0, TokenUser, buf.as_mut_ptr().cast(), len, &mut len) };
    if ok == 0 {
        return None;
    }
    // SAFETY: GetTokenInformation wrote a TOKEN_USER at the start.
    let user = unsafe { &*(buf.as_ptr() as *const TOKEN_USER) };
    let mut s: *mut u16 = std::ptr::null_mut();
    // SAFETY: the SID points into `buf`, which is alive; `s` is freed below.
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut s) } == 0 || s.is_null() {
        return None;
    }
    // SAFETY: a NUL-terminated string Windows allocated.
    let text = unsafe {
        let mut n = 0;
        while *s.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(s, n))
    };
    // SAFETY: allocated by ConvertSidToStringSidW with LocalAlloc.
    unsafe { LocalFree(s as HLOCAL) };
    Some(text)
}

/// `GetTickCount`: the clock of hook events.
pub fn ticks() -> u32 {
    // SAFETY: plain call.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
