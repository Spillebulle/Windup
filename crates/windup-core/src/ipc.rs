//! The commands one Windup process sends another.
//!
//! On Linux a desktop shortcut runs `windup --popup`, which connects to the
//! running Windup's socket, writes one line and exits. The same socket makes
//! Windup single-instance: a second plain `windup` sends `show` instead of
//! starting over. This module is the protocol and the argument parsing; the
//! socket itself is in `windup-desktop`.

use crate::hotkeys::Action;
use crate::steps::options::ExportFormat;
use crate::video::Container;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Open the clipboard history popup.
    Popup,
    /// Paste the clipboard as plain text into the focused window.
    PastePlain,
    /// Open the capture launcher.
    Capture,
    /// Take a screenshot.
    Screenshot,
    /// Start or stop a screen recording.
    Record,
    /// Pause the screen recording, or resume it, if one runs.
    RecordPause,
    /// Stop the screen recording, if one runs.
    RecordStop,
    /// Cancel the screen recording and throw it away, if one runs.
    RecordCancel,
    /// Start a Steps session, or stop the one that runs.
    Steps,
    /// Add a step by hand to the Steps session, if one runs.
    Step,
    /// Stop the Steps session and export it, if one runs.
    StepsStop,
    /// Open the colour picker.
    PickColour,
    /// Bring up the settings window.
    Show,
    /// Re-read `config.json`; sent by the settings window after it saves.
    Reload,
}

impl Command {
    pub const ALL: [Command; 14] = [
        Command::Popup,
        Command::PastePlain,
        Command::Capture,
        Command::Screenshot,
        Command::Record,
        Command::RecordPause,
        Command::RecordStop,
        Command::RecordCancel,
        Command::Steps,
        Command::Step,
        Command::StepsStop,
        Command::PickColour,
        Command::Show,
        Command::Reload,
    ];

    /// The word on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            Command::Popup => "popup",
            Command::PastePlain => "paste-plain",
            Command::Capture => "capture",
            Command::Screenshot => "screenshot",
            Command::Record => "record",
            Command::RecordPause => "record-pause",
            Command::RecordStop => "record-stop",
            Command::RecordCancel => "record-cancel",
            Command::Steps => "steps",
            Command::Step => "step",
            Command::StepsStop => "steps-stop",
            Command::PickColour => "pick-colour",
            Command::Show => "show",
            Command::Reload => "reload",
        }
    }

    /// The command that runs a hotkey action.
    pub fn for_action(action: Action) -> Command {
        match action {
            Action::ClipboardPopup => Command::Popup,
            Action::PastePlain => Command::PastePlain,
            Action::CaptureLauncher => Command::Capture,
            Action::Screenshot => Command::Screenshot,
            Action::Video => Command::Record,
            Action::Steps => Command::Steps,
            Action::ColourPicker => Command::PickColour,
            // The key that is live only while a Steps session runs.
            Action::Step => Command::Step,
            // The keys that are live only while a recording runs.
            Action::RecordPause => Command::RecordPause,
            Action::RecordStop => Command::RecordStop,
            Action::RecordCancel => Command::RecordCancel,
        }
    }

    /// One line of the protocol, surrounding whitespace ignored.
    pub fn parse(line: &str) -> Option<Command> {
        let word = line.trim();
        Self::ALL.into_iter().find(|c| c.as_str() == word)
    }

    /// The line written to the socket.
    pub fn encode(self) -> String {
        format!("{}\n", self.as_str())
    }
}

/// One line on the socket: a command, or a request only Windup's own
/// processes send (the Steps review asking the host to open the editor).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Do(Command),
    /// Open the capture editor on this step's picture, and write the edits
    /// back to it.
    EditStep(PathBuf),
}

/// The word before an `EditStep`'s path.
const EDIT_STEP: &str = "edit-step ";

impl Request {
    /// One line of the protocol. For `edit-step` the rest of the line, up
    /// to its newline, is the path, spaces and all.
    pub fn parse(line: &str) -> Option<Request> {
        if let Some(rest) = line.strip_prefix(EDIT_STEP) {
            let path = rest.strip_suffix('\n').unwrap_or(rest);
            let path = path.strip_suffix('\r').unwrap_or(path);
            return (!path.is_empty()).then(|| Request::EditStep(PathBuf::from(path)));
        }
        Command::parse(line).map(Request::Do)
    }

    /// The line written to the socket; `None` for a path that cannot go on
    /// one line (a newline in it, or not UTF-8).
    pub fn encode(&self) -> Option<String> {
        match self {
            Request::Do(c) => Some(c.encode()),
            Request::EditStep(path) => {
                let path = path
                    .to_str()
                    .filter(|p| !p.is_empty() && !p.contains('\n'))?;
                Some(format!("{EDIT_STEP}{path}\n"))
            }
        }
    }
}

/// What this launch of the program was asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// The normal app: run, or hand `show` to the copy already running.
    App,
    /// Started at sign-in: run without opening the settings window.
    Background,
    /// Only the settings window, as a child of the running app.
    Settings,
    /// Deliver a command to the running app, starting it if there is none.
    Send(Command),
    /// `--capture-test <file.png>`: grab every monitor, write the picture,
    /// exit. A development aid, so it is not in `USAGE`.
    CaptureTest(PathBuf),
    /// `--window-rects-test`: print how many window rectangles the desktop
    /// reports, one line each, and exit. A test aid, so not in `USAGE`.
    WindowRectsTest,
    /// `--encoders-test`: probe the bundled ffmpeg's encoders, print one line
    /// each, exit. A test aid, so not in `USAGE`.
    EncodersTest,
    /// `--record-test <file> --seconds N [--area x,y,w,h] [--container ext]
    /// [--pattern] [--system-audio] [--mic]`: record the screen (or a test
    /// pattern), with sound if asked, for N seconds, write the file, exit. A
    /// test aid, so not in `USAGE`.
    RecordTest(RecordTest),
    /// `--steps-export <dir> <html|pdf|md|images> <out>`: export a session
    /// folder, exit. A test aid, so not in `USAGE`.
    StepsExport(StepsExport),
    /// `--step-shot-test <file.png>`: take one step's picture as a Steps
    /// session would, write it, print where the pointer is in it, exit. A
    /// test aid, so not in `USAGE`.
    StepShotTest(PathBuf),
    /// `--steps-review <dir>`: the Steps review of the session in `dir`,
    /// as a child of the background process on Wayland. Internal, so not in
    /// `USAGE`.
    StepsReview(PathBuf),
    /// `--help`.
    Help,
    /// Something we do not understand; the text says what.
    Unknown(String),
}

pub const USAGE: &str = "\
Usage: windup [OPTION]

  (none)          Open Windup, or its window if it is already running
  --popup         Open the clipboard history at the cursor
  --paste-plain   Paste the clipboard as plain text
  --capture       Open the capture launcher
  --screenshot    Take a screenshot
  --record        Start or stop a screen recording
  --record-pause  Pause or resume the screen recording
  --record-stop   Stop the screen recording
  --record-cancel Cancel the screen recording and discard it
  --steps         Start or stop recording steps
  --step          Add a step by hand while recording steps
  --steps-stop    Stop recording steps and review them
  --pick-colour   Pick a colour from the screen and copy it
  --background    Start without opening the window
  --help          Show this text

Bind --popup, --paste-plain, --capture, --screenshot, --record, --steps and --pick-colour to keys in your desktop's
keyboard settings where Windup cannot grab them itself (most Wayland desktops).";

/// What `--record-test` was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordTest {
    pub out: PathBuf,
    pub seconds: u32,
    /// Desktop units: x, y, width, height.
    pub area: Option<(i32, i32, u32, u32)>,
    pub container: Option<Container>,
    /// Record a generated pattern instead of the screen.
    pub pattern: bool,
    /// Record the computer's sound (the default output device).
    pub system_audio: bool,
    /// Record the microphone (the default input device).
    pub mic: bool,
}

/// What `--steps-export` was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepsExport {
    /// The session folder, holding `steps.json`.
    pub dir: PathBuf,
    pub format: ExportFormat,
    /// The file (HTML, PDF) or folder (Markdown, images) to write.
    pub out: PathBuf,
}

fn parse_steps_export(rest: &[String]) -> Launch {
    let [dir, format, out] = rest else {
        return Launch::Unknown("--steps-export needs a folder, a format and an output".into());
    };
    match ExportFormat::from_arg(format) {
        Some(format) => Launch::StepsExport(StepsExport {
            dir: PathBuf::from(dir),
            format,
            out: PathBuf::from(out),
        }),
        None => Launch::Unknown(format!("unknown export format '{format}'")),
    }
}

fn parse_record_test(rest: &[String]) -> Launch {
    let Some((out, mut opts)) = rest.split_first() else {
        return Launch::Unknown("--record-test needs a file name".into());
    };
    let mut test = RecordTest {
        out: PathBuf::from(out),
        seconds: 0,
        area: None,
        container: None,
        pattern: false,
        system_audio: false,
        mic: false,
    };
    let mut seconds = None;
    loop {
        // The flags that take no value.
        if let [flag, more @ ..] = opts {
            let set = match flag.as_str() {
                "--pattern" => Some(&mut test.pattern),
                "--system-audio" => Some(&mut test.system_audio),
                "--mic" => Some(&mut test.mic),
                _ => None,
            };
            if let Some(set) = set {
                *set = true;
                opts = more;
                continue;
            }
        }
        let [flag, value, more @ ..] = opts else {
            break;
        };
        match flag.as_str() {
            "--seconds" => match value.parse::<u32>() {
                Ok(n) if n > 0 => seconds = Some(n),
                _ => return Launch::Unknown(format!("bad --seconds '{value}'")),
            },
            "--area" => {
                let parts: Vec<&str> = value.split(',').collect();
                let area = match parts.as_slice() {
                    [x, y, w, h] => (|| {
                        Some((
                            x.parse().ok()?,
                            y.parse().ok()?,
                            w.parse().ok()?,
                            h.parse().ok()?,
                        ))
                    })(),
                    _ => None,
                };
                match area {
                    Some(a) => test.area = Some(a),
                    None => return Launch::Unknown(format!("bad --area '{value}'")),
                }
            }
            "--container" => match Container::ALL.into_iter().find(|c| c.ext() == value) {
                Some(c) => test.container = Some(c),
                None => return Launch::Unknown(format!("unknown container '{value}'")),
            },
            other => return Launch::Unknown(format!("unknown option '{other}'")),
        }
        opts = more;
    }
    if let [extra, ..] = opts {
        return Launch::Unknown(format!("'{extra}' needs a value"));
    }
    match seconds {
        Some(n) => {
            test.seconds = n;
            Launch::RecordTest(test)
        }
        None => Launch::Unknown("--record-test needs --seconds".into()),
    }
}

/// Parses the arguments after the program name.
pub fn parse_args<I, S>(args: I) -> Launch
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = args.into_iter().map(|s| s.as_ref().to_owned()).collect();
    if let [flag, rest @ ..] = args.as_slice()
        && flag == "--record-test"
    {
        return parse_record_test(rest);
    }
    if let [flag, rest @ ..] = args.as_slice()
        && flag == "--steps-export"
    {
        return parse_steps_export(rest);
    }
    match args.as_slice() {
        [] => Launch::App,
        [one] => match one.as_str() {
            "--popup" => Launch::Send(Command::Popup),
            "--paste-plain" => Launch::Send(Command::PastePlain),
            "--capture" => Launch::Send(Command::Capture),
            "--screenshot" => Launch::Send(Command::Screenshot),
            "--record" => Launch::Send(Command::Record),
            "--record-pause" => Launch::Send(Command::RecordPause),
            "--record-stop" => Launch::Send(Command::RecordStop),
            "--record-cancel" => Launch::Send(Command::RecordCancel),
            "--steps" => Launch::Send(Command::Steps),
            "--step" => Launch::Send(Command::Step),
            "--steps-stop" => Launch::Send(Command::StepsStop),
            "--pick-colour" => Launch::Send(Command::PickColour),
            "--show" => Launch::Send(Command::Show),
            "--background" => Launch::Background,
            "--settings" => Launch::Settings,
            "--window-rects-test" => Launch::WindowRectsTest,
            "--encoders-test" => Launch::EncodersTest,
            "--capture-test" => Launch::Unknown("--capture-test needs a file name".into()),
            "--step-shot-test" => Launch::Unknown("--step-shot-test needs a file name".into()),
            "--steps-review" => Launch::Unknown("--steps-review needs a folder".into()),
            "--help" | "-h" => Launch::Help,
            other => Launch::Unknown(format!("unknown option '{other}'")),
        },
        [flag, path] if flag == "--capture-test" => Launch::CaptureTest(PathBuf::from(path)),
        [flag, path] if flag == "--step-shot-test" => Launch::StepShotTest(PathBuf::from(path)),
        [flag, dir] if flag == "--steps-review" => Launch::StepsReview(PathBuf::from(dir)),
        _ => Launch::Unknown("expected at most one option".into()),
    }
}

/// Where the socket lives. `$XDG_RUNTIME_DIR` is per user, private and
/// cleared at logout, which is everything a socket wants; without it (a bare
/// X session, a container) a per-user directory under the temp dir.
pub fn socket_path(runtime_dir: Option<&str>, uid: u32, display: Option<&str>) -> PathBuf {
    // One Windup per display: two sessions of the same user (a nested
    // compositor, a second seat) must not answer for each other.
    let name = match display.filter(|d| !d.is_empty()) {
        Some(d) => format!("windup-{}.sock", sanitise(d)),
        None => "windup.sock".to_owned(),
    };
    match runtime_dir.filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir).join(name),
        None => std::env::temp_dir()
            .join(format!("windup-{uid}"))
            .join(name),
    }
}

/// Where the new executable is when the one this process runs from has been
/// replaced, from the target of `/proc/self/exe`. The kernel adds
/// " (deleted)" once that file is gone, which is what a package update does:
/// it puts a new file in its place and unlinks the old one.
pub fn replaced_exe(link: &str) -> Option<PathBuf> {
    link.strip_suffix(" (deleted)")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

fn sanitise(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_round_trips() {
        for c in Command::ALL {
            assert_eq!(Command::parse(&c.encode()), Some(c));
        }
    }

    #[test]
    fn steps_flags_parse() {
        assert_eq!(parse_args(["--steps"]), Launch::Send(Command::Steps));
        assert_eq!(parse_args(["--step"]), Launch::Send(Command::Step));
        assert_eq!(
            parse_args(["--steps-stop"]),
            Launch::Send(Command::StepsStop)
        );
        assert_eq!(Command::for_action(Action::Steps), Command::Steps);
        assert_eq!(Command::for_action(Action::Step), Command::Step);
        assert_eq!(Command::ALL.len(), 14);
        for flag in ["--steps", "--step", "--steps-stop"] {
            assert!(USAGE.contains(flag), "{flag}");
        }
    }

    #[test]
    fn the_colour_picker_has_a_flag() {
        assert_eq!(
            parse_args(["--pick-colour"]),
            Launch::Send(Command::PickColour)
        );
        assert_eq!(
            Command::for_action(Action::ColourPicker),
            Command::PickColour
        );
        assert!(USAGE.contains("--pick-colour"));
    }

    #[test]
    fn edit_step_requests_round_trip() {
        assert_eq!(
            Request::parse("edit-step /tmp/a b/01.png\n"),
            Some(Request::EditStep(PathBuf::from("/tmp/a b/01.png")))
        );
        assert_eq!(Request::parse("edit-step "), None);
        assert_eq!(Request::parse("edit-step"), None);
        assert_eq!(Request::parse("popup"), Some(Request::Do(Command::Popup)));
        assert_eq!(Request::parse("nonsense"), None);
        for r in [
            Request::EditStep(PathBuf::from("/home/a/.cache/windup/steps/x y/02.png")),
            Request::Do(Command::Step),
            Request::Do(Command::Popup),
        ] {
            let line = r.encode().expect("encodable");
            assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
            assert_eq!(Request::parse(&line), Some(r));
        }
        // A newline in the path would end the line early.
        assert_eq!(
            Request::EditStep(PathBuf::from("/tmp/a\nb.png")).encode(),
            None
        );
    }

    #[test]
    fn steps_review_is_hidden() {
        assert_eq!(
            parse_args(["--steps-review", "/c/steps/2026-10-30 142501"]),
            Launch::StepsReview(PathBuf::from("/c/steps/2026-10-30 142501"))
        );
        assert!(matches!(parse_args(["--steps-review"]), Launch::Unknown(_)));
        assert!(!USAGE.contains("steps-review"));
    }

    #[test]
    fn steps_export_flag_parses() {
        assert_eq!(
            parse_args(["--steps-export", "/d", "html", "/o.html"]),
            Launch::StepsExport(StepsExport {
                dir: PathBuf::from("/d"),
                format: ExportFormat::Html,
                out: PathBuf::from("/o.html"),
            })
        );
        assert_eq!(
            parse_args(["--steps-export", "/d", "images", "/o"]),
            Launch::StepsExport(StepsExport {
                dir: PathBuf::from("/d"),
                format: ExportFormat::Images,
                out: PathBuf::from("/o"),
            })
        );
        assert!(matches!(
            parse_args(["--steps-export", "/d", "doc", "/o.doc"]),
            Launch::Unknown(_)
        ));
        for bad in [
            &["--steps-export"][..],
            &["--steps-export", "/d", "html"],
            &["--steps-export", "/d", "html", "/o", "x"],
        ] {
            assert!(matches!(parse_args(bad), Launch::Unknown(_)), "{bad:?}");
        }
        assert!(!USAGE.contains("steps-export"));
    }

    #[test]
    fn a_replaced_executable_is_recognised_by_its_link() {
        assert_eq!(
            replaced_exe("/usr/bin/windup (deleted)"),
            Some(PathBuf::from("/usr/bin/windup"))
        );
        assert_eq!(replaced_exe("/usr/bin/windup"), None);
        assert_eq!(replaced_exe(" (deleted)"), None);
    }

    #[test]
    fn junk_is_not_a_command() {
        assert_eq!(Command::parse(""), None);
        assert_eq!(Command::parse("POPUP"), None);
        assert_eq!(Command::parse("popup extra"), None);
    }

    #[test]
    fn arguments() {
        let none: [&str; 0] = [];
        assert_eq!(parse_args(none), Launch::App);
        assert_eq!(parse_args(["--popup"]), Launch::Send(Command::Popup));
        assert_eq!(
            parse_args(["--paste-plain"]),
            Launch::Send(Command::PastePlain)
        );
        assert_eq!(parse_args(["--show"]), Launch::Send(Command::Show));
        assert_eq!(parse_args(["--background"]), Launch::Background);
        assert_eq!(parse_args(["--settings"]), Launch::Settings);
        assert_eq!(parse_args(["-h"]), Launch::Help);
        assert!(matches!(parse_args(["--nope"]), Launch::Unknown(_)));
        assert!(matches!(
            parse_args(["--popup", "--show"]),
            Launch::Unknown(_)
        ));
    }

    #[test]
    fn capture_flags_parse() {
        assert_eq!(parse_args(["--capture"]), Launch::Send(Command::Capture));
        assert_eq!(
            parse_args(["--screenshot"]),
            Launch::Send(Command::Screenshot)
        );
        assert!(USAGE.contains("--capture") && USAGE.contains("--screenshot"));
        assert_eq!(parse_args(["--record"]), Launch::Send(Command::Record));
        assert!(USAGE.contains("--record"));
    }

    #[test]
    fn encoders_test_is_a_hidden_flag() {
        assert_eq!(parse_args(["--encoders-test"]), Launch::EncodersTest);
        assert!(!USAGE.contains("encoders-test"));
    }

    #[test]
    fn record_test_is_a_hidden_flag_with_options() {
        assert_eq!(
            parse_args(["--record-test", "o.mp4", "--seconds", "3"]),
            Launch::RecordTest(RecordTest {
                out: PathBuf::from("o.mp4"),
                seconds: 3,
                area: None,
                container: None,
                pattern: false,
                system_audio: false,
                mic: false,
            })
        );
        assert_eq!(
            parse_args([
                "--record-test",
                "o.webm",
                "--area",
                "-10,20,320,240",
                "--seconds",
                "2",
                "--container",
                "webm",
            ]),
            Launch::RecordTest(RecordTest {
                out: PathBuf::from("o.webm"),
                seconds: 2,
                area: Some((-10, 20, 320, 240)),
                container: Some(Container::WebM),
                pattern: false,
                system_audio: false,
                mic: false,
            })
        );
        // `--pattern` takes no value, and may come anywhere among the options.
        assert_eq!(
            parse_args(["--record-test", "o.mp4", "--pattern", "--seconds", "2"]),
            Launch::RecordTest(RecordTest {
                out: PathBuf::from("o.mp4"),
                seconds: 2,
                area: None,
                container: None,
                pattern: true,
                system_audio: false,
                mic: false,
            })
        );
        assert!(matches!(
            parse_args(["--record-test", "o.mp4", "--seconds", "2", "--pattern", "x"]),
            Launch::Unknown(_)
        ));
        // The sound flags take no value either.
        assert_eq!(
            parse_args([
                "--record-test",
                "o.mp4",
                "--system-audio",
                "--seconds",
                "2",
                "--mic",
            ]),
            Launch::RecordTest(RecordTest {
                out: PathBuf::from("o.mp4"),
                seconds: 2,
                area: None,
                container: None,
                pattern: false,
                system_audio: true,
                mic: true,
            })
        );
        for bad in [
            &["--record-test", "o.mp4", "--seconds", "2", "--mic", "x"][..],
            &[
                "--record-test",
                "o.mp4",
                "--seconds",
                "2",
                "--system-audio=1",
            ],
            &["--record-test", "o.mp4", "--seconds", "2", "--audio"],
        ] {
            assert!(matches!(parse_args(bad), Launch::Unknown(_)), "{bad:?}");
        }
        for bad in [
            &["--record-test"][..],
            &["--record-test", "o.mp4"],
            &["--record-test", "o.mp4", "--seconds"],
            &["--record-test", "o.mp4", "--seconds", "0"],
            &[
                "--record-test",
                "o.mp4",
                "--seconds",
                "2",
                "--area",
                "1,2,3",
            ],
            &[
                "--record-test",
                "o.mp4",
                "--seconds",
                "2",
                "--container",
                "avi",
            ],
            &["--record-test", "o.mp4", "--seconds", "2", "--fps", "30"],
        ] {
            assert!(matches!(parse_args(bad), Launch::Unknown(_)), "{bad:?}");
        }
        assert!(!USAGE.contains("record-test"));
    }

    #[test]
    fn window_rects_test_is_a_hidden_flag() {
        assert_eq!(parse_args(["--window-rects-test"]), Launch::WindowRectsTest);
        assert!(matches!(
            parse_args(["--window-rects-test", "x"]),
            Launch::Unknown(_)
        ));
        assert!(!USAGE.contains("window-rects-test"));
    }

    #[test]
    fn capture_test_takes_a_path_and_is_hidden() {
        assert_eq!(
            parse_args(["--capture-test", "out.png"]),
            Launch::CaptureTest(PathBuf::from("out.png"))
        );
        assert!(matches!(parse_args(["--capture-test"]), Launch::Unknown(_)));
        assert!(!USAGE.contains("capture-test"));
    }

    #[test]
    fn step_shot_test_is_a_hidden_flag() {
        assert_eq!(
            parse_args(["--step-shot-test", "s.png"]),
            Launch::StepShotTest(PathBuf::from("s.png"))
        );
        assert!(matches!(
            parse_args(["--step-shot-test"]),
            Launch::Unknown(_)
        ));
        assert!(!USAGE.contains("step-shot-test"));
    }

    #[test]
    fn actions_map_to_commands() {
        assert_eq!(Command::for_action(Action::ClipboardPopup), Command::Popup);
        assert_eq!(Command::for_action(Action::PastePlain), Command::PastePlain);
        assert_eq!(
            Command::for_action(Action::CaptureLauncher),
            Command::Capture
        );
        assert_eq!(Command::for_action(Action::Screenshot), Command::Screenshot);
        assert_eq!(Command::for_action(Action::Video), Command::Record);
        // The Video shortcut pressed again while recording.
        assert_eq!(Command::for_action(Action::RecordStop), Command::RecordStop);
    }

    #[test]
    fn record_stop_is_a_command_with_its_own_flag() {
        assert_eq!(
            parse_args(["--record-stop"]),
            Launch::Send(Command::RecordStop)
        );
        assert_eq!(
            Command::parse(
                "record-stop
"
            ),
            Some(Command::RecordStop)
        );
        assert!(USAGE.contains("--record-stop"));
    }

    #[test]
    fn the_recording_commands_round_trip_with_their_flags() {
        for (flag, command, word) in [
            ("--record", Command::Record, "record"),
            ("--record-pause", Command::RecordPause, "record-pause"),
            ("--record-stop", Command::RecordStop, "record-stop"),
            ("--record-cancel", Command::RecordCancel, "record-cancel"),
        ] {
            assert_eq!(parse_args([flag]), Launch::Send(command), "{flag}");
            assert_eq!(command.as_str(), word);
            assert_eq!(command.encode(), format!("{word}\n"));
            assert_eq!(Command::parse(&command.encode()), Some(command));
            assert!(Command::ALL.contains(&command), "{word}");
            assert!(USAGE.contains(flag), "{flag}");
        }
        // Each recording key reaches the recording as its own command.
        assert_eq!(
            Command::for_action(Action::RecordPause),
            Command::RecordPause
        );
        assert_eq!(
            Command::for_action(Action::RecordCancel),
            Command::RecordCancel
        );
    }

    #[test]
    fn socket_in_runtime_dir_named_for_the_display() {
        assert_eq!(
            socket_path(Some("/run/user/1000"), 1000, Some("wayland-1")),
            PathBuf::from("/run/user/1000/windup-wayland_1.sock")
        );
        assert_eq!(
            socket_path(Some("/run/user/1000"), 1000, Some(":0")),
            PathBuf::from("/run/user/1000/windup-_0.sock")
        );
        assert_eq!(
            socket_path(Some("/run/user/1000"), 1000, None),
            PathBuf::from("/run/user/1000/windup.sock")
        );
    }

    #[test]
    fn socket_without_runtime_dir_is_per_user() {
        let p = socket_path(None, 1234, None);
        assert!(p.ends_with("windup-1234/windup.sock"));
        assert_eq!(socket_path(Some(""), 1234, None), p);
    }

    #[test]
    fn display_cannot_escape_the_directory() {
        let p = socket_path(Some("/run/user/1"), 1, Some("../../etc/x"));
        assert_eq!(p.parent().unwrap(), std::path::Path::new("/run/user/1"));
    }
}
