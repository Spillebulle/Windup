//! `windup --helper`: the elevated process. It serves one Windup and only
//! with input: runs the key hook with the tables Windup sends, watches the
//! mouse while a paste may come or Steps runs, and presses Ctrl+V into an
//! elevated window when `may_paste` allows it. It shows nothing, opens no
//! file, starts no program and exits when Windup goes.

use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GA_ROOT, GetAncestor, GetMessageW, HHOOK, LLMHF_INJECTED,
    MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_APP, WM_LBUTTONUP, WM_MBUTTONUP,
    WM_RBUTTONUP, WM_XBUTTONUP, WindowFromPoint,
};
use windup_core::helper::{
    Note, PRESS_VALID_MS, Press, Request, may_paste, pipe_names, pipe_sddl, starts_paste,
};
use windup_core::steps::clicks::windows_button;

use super::LAST_INPUT;
use super::pipe::{Way, accept, create, runs_our_exe};
use super::win::{self_elevated, session, ticks, user_sid, window_elevated};
use crate::hotkey;
use crate::platform::Target;

/// How long the helper waits for Windup to connect.
const CONNECT_WAIT: Duration = Duration::from_secs(60);

/// The paste shortcut's press a paste may still use.
static PRESS: Mutex<Option<Press>> = Mutex::new(None);
/// Until when (`GetTickCount`) the mouse is watched for a paste's click.
static ARMED_UNTIL: AtomicU32 = AtomicU32::new(0);
/// Whether Steps wants clicks.
static STEPS: AtomicBool = AtomicBool::new(false);
/// The mouse thread, told to look again whether its hook is wanted.
static MOUSE_THREAD: AtomicU32 = AtomicU32::new(0);
const WM_RECHECK: u32 = WM_APP + 7;
/// Steps' presses, from the mouse hook to the thread that checks the window.
static CLICKS: Mutex<Option<Sender<(u32, i32, i32)>>> = Mutex::new(None);

/// Runs the helper; the process exit code.
pub fn run() -> i32 {
    if !self_elevated() {
        // A standard account: the task gives no more rights than Windup has.
        return 2;
    }
    let Some(sid) = user_sid() else {
        return 3;
    };
    let (in_name, out_name) = pipe_names(&sid, session());
    let sddl = pipe_sddl(&sid);
    let (Some(input), Some(mut output)) = (
        create(&in_name, &sddl, Way::In),
        create(&out_name, &sddl, Way::Out),
    ) else {
        // Another helper runs (or the names are taken).
        return 4;
    };

    let connected = Arc::new(AtomicBool::new(false));
    {
        let connected = Arc::clone(&connected);
        std::thread::spawn(move || {
            std::thread::sleep(CONNECT_WAIT);
            if !connected.load(Ordering::SeqCst) {
                std::process::exit(5);
            }
        });
    }
    let Some(client) = accept(&input) else {
        return 6;
    };
    if !runs_our_exe(client) || accept(&output) != Some(client) {
        log::warn!("helper: a client that is not Windup");
        return 7;
    }
    connected.store(true, Ordering::SeqCst);

    // Notes to Windup, one line each. A write that fails means it is gone.
    let (notes_tx, notes_rx) = channel::<Note>();
    std::thread::spawn(move || {
        for note in notes_rx {
            let line = format!("{}\n", note.encode());
            if output
                .write_all(line.as_bytes())
                .and_then(|_| output.flush())
                .is_err()
            {
                std::process::exit(0);
            }
        }
    });

    // The key hook, Windup's own, with no registered hotkeys of its own
    // (Windup keeps those) and Windup allowed to take the foreground.
    hotkey::helper_mode(client);
    let (keys_tx, keys_rx) = channel();
    hotkey::start_windows_hook(keys_tx, Arc::new(AtomicBool::new(true)));
    {
        let notes = notes_tx.clone();
        std::thread::spawn(move || {
            for event in keys_rx {
                let Some((action, hwnd)) = event.action_and_hwnd() else {
                    continue;
                };
                if starts_paste(action) {
                    let now = ticks();
                    if let Ok(mut p) = PRESS.lock() {
                        *p = Some(Press { hwnd, at: now });
                    }
                    ARMED_UNTIL.store(now.wrapping_add(PRESS_VALID_MS), Ordering::SeqCst);
                    recheck_mouse();
                }
                let _ = notes.send(Note::Key { action, hwnd });
            }
        });
    }

    // Steps' clicks: the window under the point is looked at here, off the
    // hook, and only those over elevated windows go to Windup (its own hook
    // sees the rest).
    let (clicks_tx, clicks_rx) = channel::<(u32, i32, i32)>();
    *CLICKS.lock().unwrap_or_else(|e| e.into_inner()) = Some(clicks_tx);
    {
        let notes = notes_tx.clone();
        std::thread::spawn(move || {
            for (msg, x, y) in clicks_rx {
                // SAFETY: plain calls on whatever window is there.
                let root = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
                if window_elevated(root as isize) {
                    let _ = notes.send(Note::Click { msg, x, y });
                }
            }
        });
    }
    std::thread::spawn(mouse_thread);

    // Requests until Windup closes its end.
    for line in BufReader::new(input).lines() {
        let Ok(line) = line else {
            break;
        };
        match Request::decode(&line) {
            Some(Request::Table(kind, rows)) => hotkey::set_helper_table(kind, rows),
            Some(Request::Live(code)) => hotkey::set_live_code(code),
            Some(Request::Clicks(on)) => {
                STEPS.store(on, Ordering::SeqCst);
                recheck_mouse();
            }
            Some(Request::Paste { hwnd, trigger_vk }) => paste(hwnd, trigger_vk),
            Some(Request::Focus { hwnd }) => focus(hwnd, client),
            None => log::warn!("helper: unknown request {line:?}"),
        }
    }
    0
}

/// Presses Ctrl+V into `hwnd` if the user's own input asked for it.
fn paste(hwnd: isize, trigger_vk: u16) {
    let now = ticks();
    let allowed = {
        let mut press = PRESS.lock().unwrap_or_else(|e| e.into_inner());
        let ok = may_paste(*press, LAST_INPUT.load(Ordering::SeqCst), hwnd, now);
        if ok {
            // One paste per press.
            *press = None;
        }
        ok
    };
    if !allowed {
        log::warn!("helper: a paste without the user's input, refused");
        return;
    }
    ARMED_UNTIL.store(now, Ordering::SeqCst);
    recheck_mouse();
    crate::paste::set_trigger_vk(Some(trigger_vk));
    crate::paste::dispatch_paste_to_target(Target::Hwnd(hwnd));
}

/// Gives one of Windup's own windows the keyboard. The elevated window in
/// front lets an elevated process attach to its input; Windup cannot.
fn focus(hwnd: isize, windup: u32) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };
    if super::win::window_pid(hwnd) != windup {
        return;
    }
    // SAFETY: plain calls on a live window of Windup's; the attachment is
    // undone before returning.
    unsafe {
        let me = GetCurrentThreadId();
        let theirs = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        let attach = theirs != 0 && theirs != me;
        if attach {
            AttachThreadInput(me, theirs, 1);
        }
        BringWindowToTop(hwnd as HWND);
        SetForegroundWindow(hwnd as HWND);
        SetFocus(hwnd as HWND);
        if attach {
            AttachThreadInput(me, theirs, 0);
        }
    }
}

fn recheck_mouse() {
    let t = MOUSE_THREAD.load(Ordering::SeqCst);
    if t != 0 {
        // SAFETY: a plain thread message.
        unsafe { PostThreadMessageW(t, WM_RECHECK, 0, 0) };
    }
}

fn mouse_wanted() -> bool {
    let until = ARMED_UNTIL.load(Ordering::SeqCst);
    // Before `until`, allowing for the clock's wrap.
    STEPS.load(Ordering::SeqCst) || (until.wrapping_sub(ticks()) as i32) > 0
}

/// The mouse hook, installed only while it is wanted, on a thread with a
/// message loop; a timer looks again once a second.
fn mouse_thread() {
    // SAFETY: the hook is installed, served and removed on this thread.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        MOUSE_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        SetTimer(std::ptr::null_mut(), 0, 1000, None);
        let mut hook: HHOOK = std::ptr::null_mut();
        loop {
            let wanted = mouse_wanted();
            if wanted && hook.is_null() {
                hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), std::ptr::null_mut(), 0);
            } else if !wanted && !hook.is_null() {
                UnhookWindowsHookEx(hook);
                hook = std::ptr::null_mut();
            }
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                break;
            }
            if msg.message != WM_RECHECK {
                DispatchMessageW(&msg);
            }
        }
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam as u32;
        // SAFETY: for a non-negative code, `lparam` is an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        if info.flags & LLMHF_INJECTED == 0
            && matches!(
                msg,
                WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP
            )
        {
            LAST_INPUT.store(info.time, Ordering::SeqCst);
        }
        if STEPS.load(Ordering::Relaxed)
            && windows_button(msg).is_some()
            && let Ok(guard) = CLICKS.try_lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.send((msg, info.pt.x, info.pt.y));
        }
    }
    // SAFETY: the arguments this hook was called with.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}
