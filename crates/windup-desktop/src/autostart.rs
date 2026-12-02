//! Windows: "Launch at login", a value under the user's `Run` key, which
//! Explorer starts at sign-in. `--background` keeps the window in the tray.
//! (Linux has `linux::autostart`.)

use std::path::Path;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager's and Settings' "Startup apps" keep what the user
/// turned off. No value means on.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "Windup";

/// What the `Run` value holds. Quoted: it is normally under "Program Files".
fn command(exe: &Path) -> String {
    format!("\"{}\" --background", exe.display())
}

/// At start: makes the `Run` value match the setting, so it also follows a
/// program that moved. An entry turned off in Task Manager stays off.
pub fn sync(enabled: bool) {
    // A development build must not become what starts at sign-in.
    if cfg!(debug_assertions) {
        return;
    }
    if !enabled {
        delete(RUN, NAME);
        return;
    }
    match std::env::current_exe() {
        Ok(exe) => set(RUN, NAME, &command(&exe)),
        Err(e) => log::warn!("launch at login: {e}"),
    }
}

/// The setting was just changed. Turning it on also undoes a "Disabled" in
/// Task Manager, or the switch would appear to do nothing.
pub fn changed(enabled: bool) {
    sync(enabled);
    if enabled && !cfg!(debug_assertions) {
        delete(APPROVED, NAME);
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn set(key: &str, name: &str, value: &str) {
    let data = wide(value);
    // SAFETY: NUL-terminated strings, and the size of `data` in bytes.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            size_of_val(data.as_slice()) as u32,
        )
    };
    if status != ERROR_SUCCESS {
        log::warn!("launch at login: could not write {key} (error {status})");
    }
}

fn delete(key: &str, name: &str) {
    // SAFETY: NUL-terminated strings.
    let status =
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
    if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
        log::warn!("launch at login: could not clear {key} (error {status})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_is_quoted_and_starts_in_the_background() {
        assert_eq!(
            command(Path::new(r"C:\Program Files\Windup\windup.exe")),
            r#""C:\Program Files\Windup\windup.exe" --background"#
        );
    }
}
