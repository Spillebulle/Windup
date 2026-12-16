//! The scheduled task that starts the helper elevated with no prompt. The
//! installer registers it (`windup --register-helper <SID>`, run as SYSTEM
//! by the MSI), Windup runs it at start, an uninstall removes it.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

use windup_core::helper::{is_sid, task_name, task_xml};

/// No console window for schtasks.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn schtasks(args: &[&str]) -> Result<(), String> {
    let out = Command::new("schtasks")
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("schtasks: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "schtasks {}: {}{}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stdout).trim(),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// The user to act for: the SID given, else the one this process runs as.
fn sid_or_self(sid: Option<&str>) -> Result<String, String> {
    let sid = match sid {
        Some(s) => s.to_string(),
        None => super::win::user_sid().ok_or("no user SID")?,
    };
    if is_sid(&sid) {
        Ok(sid)
    } else {
        Err(format!("not a SID: {sid}"))
    }
}

/// Registers (or replaces) the task for `sid`, running this executable.
/// Needs an elevated process.
pub fn register(sid: Option<&str>) -> Result<(), String> {
    let sid = sid_or_self(sid)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let xml = task_xml(&sid, &exe.to_string_lossy());
    // schtasks reads the file in the encoding its first line names: UTF-16.
    let mut bytes = vec![0xFF, 0xFE];
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    let file = std::env::temp_dir().join(format!("windup-helper-{}.xml", std::process::id()));
    std::fs::write(&file, bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    let name = task_name(&sid);
    let result = schtasks(&[
        "/Create",
        "/TN",
        &name,
        "/XML",
        &file.to_string_lossy(),
        "/F",
    ]);
    let _ = std::fs::remove_file(&file);
    result
}

/// Removes the task for `sid`, if there is one. Needs an elevated process.
pub fn unregister(sid: Option<&str>) -> Result<(), String> {
    let sid = sid_or_self(sid)?;
    schtasks(&["/Delete", "/TN", &task_name(&sid), "/F"])
}

/// Starts the helper through the task. Runs as the user, not elevated: the
/// task carries the rights.
pub fn start() -> Result<(), String> {
    let sid = sid_or_self(None)?;
    schtasks(&["/Run", "/TN", &task_name(&sid)])
}

/// `--register-helper [SID]` and `--unregister-helper [SID]`: exit codes
/// for the installer's log; it ignores failures.
pub fn command_line(args: &[String]) -> Option<i32> {
    let (flag, sid) = (args.first()?.as_str(), args.get(1).map(String::as_str));
    let result = match flag {
        "--register-helper" => register(sid),
        "--unregister-helper" => unregister(sid),
        _ => return None,
    };
    Some(match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    })
}
