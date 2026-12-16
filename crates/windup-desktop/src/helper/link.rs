//! Windup's side of the helper: starts it through the task, connects,
//! keeps it told of the key tables and the session, turns its notes into
//! hotkey events and Steps clicks, and hands it the pastes into elevated
//! windows. Without a helper everything here is a no-op.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use windup_core::helper::{Note, Request, pipe_names};
use windup_core::steps::clicks::{Press, windows_button};

use super::pipe::{runs_our_exe, server_pid};
use super::win::{session, user_sid, window_elevated};
use crate::hotkey::{self, HotkeyEvent};
use crate::platform::Target;
use crate::steps::live::Trigger;

/// Requests to the connected helper; `None` while there is none.
static LINK: Mutex<Option<Sender<Request>>> = Mutex::new(None);
/// Where Steps' clicks from the helper go, while a session watches.
static CLICK_SINK: Mutex<Option<Sender<Trigger>>> = Mutex::new(None);
/// The last click Windup's own hook saw: message, point, `GetTickCount`.
static LAST_LOCAL_CLICK: Mutex<(u32, i32, i32, u32)> = Mutex::new((0, 0, 0, 0));

/// Starts the helper and keeps it connected, on a thread of its own. Gives
/// up quietly when there is no task (not installed, a standard account).
pub fn start() {
    std::thread::Builder::new()
        .name("windup-helper-link".into())
        .spawn(|| {
            let Some(sid) = user_sid() else {
                return;
            };
            let (in_name, out_name) = pipe_names(&sid, session());
            let mut failures = 0u32;
            loop {
                match connect(&in_name, &out_name) {
                    Some((input, output)) => {
                        failures = 0;
                        log::info!("helper: connected");
                        serve(input, output);
                        log::info!("helper: gone");
                    }
                    None => failures += 1,
                }
                if failures >= 5 {
                    log::info!("helper: not available; admin windows are out of reach");
                    return;
                }
                std::thread::sleep(Duration::from_secs(2u64 << failures.min(5)));
            }
        })
        .ok();
}

/// Starts the task and opens both pipes, checking the helper runs
/// Windup's own executable. Never opens a pipe just to look: the helper
/// takes one client, and that would be it.
fn connect(in_name: &str, out_name: &str) -> Option<(File, File)> {
    if let Err(e) = super::task::start() {
        log::info!("helper: {e}");
        return None;
    }
    for _ in 0..40 {
        if let Ok(input) = OpenOptions::new().write(true).open(in_name) {
            let pid = server_pid(&input)?;
            if !runs_our_exe(pid) {
                log::warn!("helper: the pipe is not Windup's");
                return None;
            }
            // The helper makes `-out` before it waits on `-in`.
            let output = OpenOptions::new().read(true).open(out_name).ok()?;
            if server_pid(&output) != Some(pid) {
                return None;
            }
            return Some((input, output));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    None
}

fn serve(mut input: File, output: File) {
    let (tx, rx) = channel::<Request>();
    // What the helper must know first.
    for r in hotkey::helper_state() {
        let _ = tx.send(r);
    }
    if CLICK_SINK.lock().map(|s| s.is_some()).unwrap_or(false) {
        let _ = tx.send(Request::Clicks(true));
    }
    *LINK.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    let writer = std::thread::spawn(move || {
        for r in rx {
            let line = format!("{}\n", r.encode());
            if input
                .write_all(line.as_bytes())
                .and_then(|_| input.flush())
                .is_err()
            {
                break;
            }
        }
    });
    for line in BufReader::new(output).lines() {
        let Ok(line) = line else {
            break;
        };
        match Note::decode(&line) {
            Some(Note::Key { action, hwnd }) => {
                hotkey::send_event(HotkeyEvent::from_action(action, Target::Hwnd(hwnd)));
            }
            Some(Note::Click { msg, x, y }) => click(msg, x, y),
            None => log::warn!("helper: unknown note {line:?}"),
        }
    }
    // Dropping the sender ends the writer.
    *LINK.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = writer.join();
}

/// Sends a request, if a helper is connected.
pub fn send(r: Request) {
    if let Ok(guard) = LINK.lock()
        && let Some(tx) = guard.as_ref()
    {
        let _ = tx.send(r);
    }
}

fn connected() -> bool {
    LINK.lock().map(|l| l.is_some()).unwrap_or(false)
}

/// Pastes through the helper when `target` is out of Windup's reach and a
/// helper is there; `false` means Windup pastes itself.
pub fn paste(target: Target, trigger_vk: u16) -> bool {
    let Target::Hwnd(hwnd) = target else {
        return false;
    };
    if !connected() || !window_elevated(hwnd) {
        return false;
    }
    send(Request::Paste { hwnd, trigger_vk });
    true
}

/// After Windup tried to give `hwnd` the keyboard: if an elevated window
/// kept it, the helper hands it over. At most every 300 ms per window, as
/// the popup tries every frame until it has it.
pub fn focus_if_refused(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    static LAST: Mutex<(isize, u32)> = Mutex::new((0, 0));
    // SAFETY: plain call.
    let fg = unsafe { GetForegroundWindow() } as isize;
    if fg == hwnd || !connected() || !window_elevated(fg) {
        return;
    }
    let now = super::win::ticks();
    if let Ok(mut last) = LAST.lock() {
        if last.0 == hwnd && now.wrapping_sub(last.1) < 300 {
            return;
        }
        *last = (hwnd, now);
    }
    send(Request::Focus { hwnd });
}

/// Steps watches clicks (`Some`) or stops (`None`).
pub fn set_click_sink(sink: Option<Sender<Trigger>>) {
    let on = sink.is_some();
    *CLICK_SINK.lock().unwrap_or_else(|e| e.into_inner()) = sink;
    send(Request::Clicks(on));
}

/// Windup's own mouse hook saw this press (`GetTickCount` time).
pub fn local_click(msg: u32, x: i32, y: i32, time: u32) {
    if let Ok(mut last) = LAST_LOCAL_CLICK.try_lock() {
        *last = (msg, x, y, time);
    }
}

fn click(msg: u32, x: i32, y: i32) {
    // Windup's own hook may have seen it too.
    let (m, lx, ly, t) = *LAST_LOCAL_CLICK.lock().unwrap_or_else(|e| e.into_inner());
    if m == msg && lx == x && ly == y && super::win::ticks().wrapping_sub(t) < 300 {
        return;
    }
    let Some(button) = windows_button(msg) else {
        return;
    };
    let press = Press {
        button,
        at: Some([x as f32, y as f32]),
        t: crate::steps::clicks::now(),
    };
    if let Ok(guard) = CLICK_SINK.lock()
        && let Some(tx) = guard.as_ref()
    {
        let _ = tx.send(Trigger::Click(press));
    }
}
