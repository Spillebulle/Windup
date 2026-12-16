//! Windows: the elevated helper's pure parts. Windows keeps an elevated
//! window's input from programs that are not elevated (UIPI), so Windup's
//! shortcuts, Steps' clicks and its Ctrl+V would not reach Task Manager or
//! an admin terminal. The helper is `windup --helper`, started elevated by a
//! scheduled task, that only watches input and pastes for Windup. Here: the
//! lines Windup and the helper exchange, the check before the helper types
//! anything, and the names and the task they share. The plumbing is in
//! `windup-desktop/src/helper/`; the design in
//! `docs/superpowers/specs/2026-12-16-admin-windows-helper-design.md`.

use crate::hotkeys::Action;
use crate::shortcut::ShortcutModifiers;

/// One row of a key table, as the hook matches it.
pub type Row = (u16, ShortcutModifiers, Action);

/// Which table a [`Request::Table`] replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableKind {
    /// The tools' keys, always live.
    Tools,
    /// The recording's keys, live while a recording runs.
    Video,
    /// Steps' keys, live while Steps runs.
    Steps,
}

/// What Windup asks of the helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Replace one key table.
    Table(TableKind, Vec<Row>),
    /// Which session runs: the hook's `LIVE` code (0 none, 1 Video, 2 Steps).
    Live(u8),
    /// Send Steps' clicks over elevated windows, or stop.
    Clicks(bool),
    /// Paste into this window, the shortcut's key being `trigger_vk`.
    Paste { hwnd: isize, trigger_vk: u16 },
    /// Give this window of Windup's the keyboard: Windows will not let
    /// Windup take it from an elevated window.
    Focus { hwnd: isize },
}

/// What the helper tells Windup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// A shortcut fired, with the window that was in front.
    Key { action: Action, hwnd: isize },
    /// A mouse button went down over an elevated window: the hook's message
    /// (`WM_LBUTTONDOWN` and the like) and the point, in physical pixels.
    Click { msg: u32, x: i32, y: i32 },
}

const ACTIONS: [Action; 11] = [
    Action::ClipboardPopup,
    Action::PastePlain,
    Action::CaptureLauncher,
    Action::Screenshot,
    Action::Video,
    Action::Steps,
    Action::ColourPicker,
    Action::Step,
    Action::RecordPause,
    Action::RecordStop,
    Action::RecordCancel,
];

fn action_code(a: Action) -> usize {
    ACTIONS.iter().position(|x| *x == a).unwrap_or(0)
}

fn action_from(code: &str) -> Option<Action> {
    ACTIONS.get(code.parse::<usize>().ok()?).copied()
}

fn mods_code(m: ShortcutModifiers) -> u8 {
    u8::from(m.super_key) | u8::from(m.ctrl) << 1 | u8::from(m.alt) << 2 | u8::from(m.shift) << 3
}

fn mods_from(code: u8) -> ShortcutModifiers {
    ShortcutModifiers {
        super_key: code & 1 != 0,
        ctrl: code & 2 != 0,
        alt: code & 4 != 0,
        shift: code & 8 != 0,
    }
}

fn kind_word(k: TableKind) -> &'static str {
    match k {
        TableKind::Tools => "tools",
        TableKind::Video => "video",
        TableKind::Steps => "steps",
    }
}

impl Request {
    /// One line, without its newline.
    pub fn encode(&self) -> String {
        match self {
            Request::Table(kind, rows) => {
                let mut s = format!("table {}", kind_word(*kind));
                for (vk, m, a) in rows {
                    s.push_str(&format!(" {vk}:{}:{}", mods_code(*m), action_code(*a)));
                }
                s
            }
            Request::Live(code) => format!("live {code}"),
            Request::Clicks(on) => format!("clicks {}", u8::from(*on)),
            Request::Paste { hwnd, trigger_vk } => format!("paste {hwnd} {trigger_vk}"),
            Request::Focus { hwnd } => format!("focus {hwnd}"),
        }
    }

    /// A line as [`Request::encode`] writes it; anything else is `None`.
    pub fn decode(line: &str) -> Option<Request> {
        let mut words = line.split_ascii_whitespace();
        match words.next()? {
            "table" => {
                let kind = match words.next()? {
                    "tools" => TableKind::Tools,
                    "video" => TableKind::Video,
                    "steps" => TableKind::Steps,
                    _ => return None,
                };
                let rows = words
                    .map(|w| {
                        let mut p = w.split(':');
                        let vk = p.next()?.parse().ok()?;
                        let m = mods_from(p.next()?.parse().ok()?);
                        let a = action_from(p.next()?)?;
                        p.next().is_none().then_some((vk, m, a))
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(Request::Table(kind, rows))
            }
            "live" => {
                let code: u8 = words.next()?.parse().ok()?;
                (code <= 2 && words.next().is_none()).then_some(Request::Live(code))
            }
            "clicks" => match (words.next()?, words.next()) {
                ("1", None) => Some(Request::Clicks(true)),
                ("0", None) => Some(Request::Clicks(false)),
                _ => None,
            },
            "paste" => {
                let hwnd = words.next()?.parse().ok()?;
                let trigger_vk = words.next()?.parse().ok()?;
                words
                    .next()
                    .is_none()
                    .then_some(Request::Paste { hwnd, trigger_vk })
            }
            "focus" => {
                let hwnd = words.next()?.parse().ok()?;
                words.next().is_none().then_some(Request::Focus { hwnd })
            }
            _ => None,
        }
    }
}

impl Note {
    /// One line, without its newline.
    pub fn encode(&self) -> String {
        match self {
            Note::Key { action, hwnd } => format!("key {} {hwnd}", action_code(*action)),
            Note::Click { msg, x, y } => format!("click {msg} {x} {y}"),
        }
    }

    /// A line as [`Note::encode`] writes it; anything else is `None`.
    pub fn decode(line: &str) -> Option<Note> {
        let w: Vec<&str> = line.split_ascii_whitespace().collect();
        match w.as_slice() {
            ["key", a, h] => Some(Note::Key {
                action: action_from(a)?,
                hwnd: h.parse().ok()?,
            }),
            ["click", m, x, y] => Some(Note::Click {
                msg: m.parse().ok()?,
                x: x.parse().ok()?,
                y: y.parse().ok()?,
            }),
            _ => None,
        }
    }
}

/// How long after the shortcut a paste may still come: the popup can stay
/// open while the user looks for the entry.
pub const PRESS_VALID_MS: u32 = 120_000;
/// How long before the paste request the user's own input must have come.
pub const INPUT_VALID_MS: u32 = 3_000;

/// The press of Win+V or Win+Shift+V the helper itself fired, which a
/// paste may use once. Times are `GetTickCount` milliseconds, which wrap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub hwnd: isize,
    pub at: u32,
}

/// Whether the helper may press Ctrl+V into `hwnd` at `now`: it fired a
/// paste shortcut over that same window at most [`PRESS_VALID_MS`] ago, and
/// it saw input that was not injected (`last_input`) since that press and
/// at most [`INPUT_VALID_MS`] ago. A program can ask, but it cannot make
/// such input, so a request alone never types.
pub fn may_paste(press: Option<Press>, last_input: u32, hwnd: isize, now: u32) -> bool {
    let Some(press) = press else {
        return false;
    };
    let since_press = now.wrapping_sub(press.at);
    let since_input = now.wrapping_sub(last_input);
    press.hwnd == hwnd
        && hwnd != 0
        && since_press <= PRESS_VALID_MS
        && since_input <= INPUT_VALID_MS
        && since_input <= since_press
}

/// Whether an action is one whose press a paste may follow.
pub fn starts_paste(action: Action) -> bool {
    matches!(action, Action::ClipboardPopup | Action::PastePlain)
}

/// The scheduled task's name, one per user.
pub fn task_name(sid: &str) -> String {
    format!("Windup helper {sid}")
}

/// The pipes' names, per user and Windows session: Windup writes requests
/// into `-in` and reads notes from `-out`.
pub fn pipe_names(sid: &str, session: u32) -> (String, String) {
    let base = format!(r"\\.\pipe\windup-helper-{sid}-{session}");
    (format!("{base}-in"), format!("{base}-out"))
}

/// Whether `s` looks like a SID (`S-1-5-21-…`): it goes into XML, SDDL and
/// a command line, so nothing else is let through.
pub fn is_sid(s: &str) -> bool {
    let mut parts = s.split('-');
    parts.next() == Some("S")
        && s.len() <= 184
        && s.split('-').count() >= 3
        && parts.all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The pipes' security: SYSTEM, Administrators and the user; a medium
/// mandatory label, or a process that is not elevated could not write to
/// a pipe an elevated one made.
pub fn pipe_sddl(sid: &str) -> String {
    format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})S:(ML;;NW;;;ME)")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The task: no trigger (Windup starts it with `schtasks /run`), run as the
/// user with their full rights, no time limit, never a second copy, and
/// readable and runnable by the user, who is not elevated when they run it.
pub fn task_xml(sid: &str, exe: &str) -> String {
    let sid = xml_escape(sid);
    let exe = xml_escape(exe);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>Windup</Author>
    <Description>Lets Windup's shortcuts, Steps and paste work in windows that run as administrator.</Description>
    <SecurityDescriptor>D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FRFX;;;{sid})</SecurityDescriptor>
  </RegistrationInfo>
  <Triggers />
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>true</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>--helper</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: ShortcutModifiers = ShortcutModifiers {
        super_key: true,
        ctrl: false,
        alt: false,
        shift: false,
    };

    #[test]
    fn requests_survive_the_line() {
        let all = [
            Request::Table(
                TableKind::Tools,
                vec![
                    (0x56, WIN, Action::ClipboardPopup),
                    (0x2C, ShortcutModifiers::NONE, Action::CaptureLauncher),
                ],
            ),
            Request::Table(TableKind::Steps, vec![]),
            Request::Live(2),
            Request::Clicks(true),
            Request::Clicks(false),
            Request::Paste {
                hwnd: -12345,
                trigger_vk: 0x56,
            },
            Request::Focus { hwnd: 4242 },
        ];
        for r in all {
            assert_eq!(Request::decode(&r.encode()), Some(r.clone()), "{r:?}");
        }
        for a in ACTIONS {
            let r = Request::Table(TableKind::Video, vec![(1, ShortcutModifiers::NONE, a)]);
            assert_eq!(Request::decode(&r.encode()), Some(r));
        }
    }

    #[test]
    fn notes_survive_the_line() {
        for n in [
            Note::Key {
                action: Action::RecordCancel,
                hwnd: 987654,
            },
            Note::Click {
                msg: 0x201,
                x: -1920,
                y: 40,
            },
        ] {
            assert_eq!(Note::decode(&n.encode()), Some(n));
        }
    }

    #[test]
    fn broken_lines_are_dropped() {
        for line in [
            "",
            "paste",
            "paste 1",
            "paste 1 2 3",
            "focus",
            "focus 1 2",
            "live 9",
            "clicks 2",
            "table nope",
            "table tools 1:2",
            "table tools 1:2:99",
            "hello",
        ] {
            assert_eq!(Request::decode(line), None, "{line}");
        }
        for line in ["key 99 1", "key 1", "click 1 2", "click a b c"] {
            assert_eq!(Note::decode(line), None, "{line}");
        }
    }

    #[test]
    fn a_paste_needs_the_press_and_fresh_real_input() {
        let press = Some(Press { hwnd: 7, at: 1_000 });
        // Pressed Enter in the popup a moment ago.
        assert!(may_paste(press, 5_000, 7, 5_100));
        // Win+Shift+V: the press is itself the input.
        assert!(may_paste(press, 1_000, 7, 1_200));
        // No press, another window, or a request alone.
        assert!(!may_paste(None, 5_000, 7, 5_100));
        assert!(!may_paste(press, 5_000, 8, 5_100));
        assert!(!may_paste(press, 900, 7, 1_200), "input before the press");
        assert!(!may_paste(press, 5_000, 7, 5_000 + INPUT_VALID_MS + 1));
        assert!(!may_paste(
            press,
            1_000 + PRESS_VALID_MS + 100,
            7,
            1_000 + PRESS_VALID_MS + 200
        ));
        assert!(!may_paste(
            Some(Press { hwnd: 0, at: 1_000 }),
            1_000,
            0,
            1_100
        ));
    }

    #[test]
    fn the_clock_may_wrap() {
        let press = Some(Press {
            hwnd: 7,
            at: u32::MAX - 100,
        });
        assert!(may_paste(press, 50, 7, 200));
    }

    #[test]
    fn only_paste_shortcuts_start_one() {
        assert!(starts_paste(Action::ClipboardPopup));
        assert!(starts_paste(Action::PastePlain));
        assert!(!starts_paste(Action::CaptureLauncher));
    }

    #[test]
    fn only_sids_get_through() {
        assert!(is_sid("S-1-5-21-3623811015-3361044348-30300820-1013"));
        assert!(is_sid("S-1-5-18"));
        for bad in [
            "",
            "S-1",
            "S-1-5-",
            "x-1-5",
            "S-1-5-21\"",
            "S-1-5-21 & calc",
        ] {
            assert!(!is_sid(bad), "{bad}");
        }
    }

    #[test]
    fn the_task_runs_the_helper_as_the_user_with_full_rights() {
        let xml = task_xml("S-1-5-21-1-2-3-1001", r"C:\Program Files\Windup\windup.exe");
        assert!(xml.contains("<UserId>S-1-5-21-1-2-3-1001</UserId>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains(r"<Command>C:\Program Files\Windup\windup.exe</Command>"));
        assert!(xml.contains("<Arguments>--helper</Arguments>"));
        assert!(xml.contains("(A;;FRFX;;;S-1-5-21-1-2-3-1001)"));
        assert!(task_xml("S-1-5", "a&b").contains("a&amp;b"));
    }

    #[test]
    fn names_carry_user_and_session() {
        let (i, o) = pipe_names("S-1-5-21-9", 3);
        assert_eq!(i, r"\\.\pipe\windup-helper-S-1-5-21-9-3-in");
        assert_eq!(o, r"\\.\pipe\windup-helper-S-1-5-21-9-3-out");
        assert_eq!(task_name("S-1-5-21-9"), "Windup helper S-1-5-21-9");
    }
}
