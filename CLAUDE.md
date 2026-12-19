# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

Windup is a desktop utility for Windows and Linux (Rust + egui/eframe/wgpu) that runs a settings window plus a set of global-hotkey "tools". Seven tools exist today: **Clipboard history** (Win+V → floating popup at the cursor), **Paste plain text** (Win+Shift+V → strips formatting and pastes), **Capture launcher** (Print Screen → capture bar over a frozen screen), **Screenshot** (Ctrl+Shift+S → straight to the editor), **Video** (Win+Shift+R → capture bar in Video mode, records to a file; pressed again it stops), **Steps** (Win+Shift+G → a click-by-click recorder: a picture of the pointer's monitor at each click or Win+Shift+X, with a marker; pressed again it stops and opens a review that exports HTML, PDF, Markdown or images) and **Colour picker** (Win+Shift+C → a magnifier with the colour under it; a click copies it).

## Commands

```bash
cargo run                    # runs windup-desktop (workspace default-member)
cargo run --release
cargo build --release        # -> target/release/windup.exe
cargo test --workspace
cargo test -p windup-core capacity_limit_truncates_oldest_items   # single test
cargo clippy --workspace --all-targets
cargo fmt
cargo run -p windup-ui --example make-art          # regenerate windup.ico, Linux hicolor PNGs + WiX bitmaps, then commit them
cargo test -p windup-ui --test shots -- --ignored --nocapture   # re-render the README pictures into docs/images (see "README pictures")
sh packaging/windows/package.sh 0.1.0 x64 target/release dist   # MSI + setup exe (needs WiX 5)
sh packaging/linux/package.sh 0.1.0 amd64 target/release dist   # deb, rpm, Arch, AppImage (Linux)
sh packaging/check.sh                              # Linux app id consistency
bash tools/linux-e2e.sh target/debug/windup all    # real end-to-end on headless Sway + Xvfb (Linux)
windup --capture-test out.png                      # hidden: grab the whole desktop to one PNG, exit code says why it failed
windup --window-rects-test                         # hidden: print the window rectangles the capture overlay would offer
windup --step-shot-test out.png                    # hidden: one Steps picture of the pointer's monitor; prints the pointer in it
windup --steps-export <dir> <html|pdf|md|images> <out>   # hidden: export a Steps session folder
pwsh tools/release.ps1 X.Y.Z                       # cut a release (see docs/packaging.md)
```

CI (`.github/workflows/ci.yml`) runs fmt, clippy and tests with `RUSTFLAGS=-D warnings` on Windows x64 and Linux, and builds Windows ARM64. Keep all three warning-free; Linux-only unused variables from `cfg(windows)` blocks are the usual way to break it.

Debug builds keep a console window (`windows_subsystem = "windows"` is release-only), so `RUST_LOG=debug cargo run` is the way to see logs. Default filter is `warn,wgpu_hal=error,wgpu_core=error`.

Rust edition 2024, MSRV 1.90. `let`-chains (`if let Some(x) = a && let Some(y) = b`) are used throughout — that is edition-2024 syntax, not a mistake.

## Crate layout

- **`windup-core`** — no UI, no windowing. Clipboard capture/history/persistence, `Config`, `Shortcut`, `ToolId`, and `install` (the Windows setup model and payload format).
- **`windup-ui`** — all egui drawing. Depends on core, never on desktop. Knows nothing about Win32.
- **`windup-desktop`** — the binary. Owns the eframe app, Win32 hooks, window focus/paste plumbing, and wires core ↔ ui together.

Win32 code (`windows-sys`) lives in `windup-desktop` (plus a small amount in core's Cargo manifest). Every Win32 block is `#[cfg(target_os = "windows")]` with a no-op `#[cfg(not(...))]` twin — keep that pairing when adding platform code; the crates are expected to still compile on macOS (fallbacks use `global-hotkey`, `enigo`, `clipboard-rs`). Linux code is all under `windup-desktop/src/linux/` (`#[cfg(target_os = "linux")] mod linux`).

To type-check or clippy the Linux build from Windows: `cargo clippy --target x86_64-unknown-linux-gnu --no-default-features` works once `PKG_CONFIG` points at a script that prints `-lxkbcommon` (a `.cmd` containing `@echo -lxkbcommon`; a `.sh` cannot be run by the build script) and `PKG_CONFIG_ALLOW_CROSS=1` is set (sctk's build script insists on pkg-config). `--no-default-features` leaves out the `pipewire` feature (ScreenCast recording on KDE and GNOME), whose bindings need libclang and the PipeWire headers; CI and releases build it. Tests still need Linux: CI, or WSL.

## Architecture notes worth knowing before editing

**Single event loop, two viewports.** `WindupApp::update` (`crates/windup-desktop/src/main.rs`) draws the settings window in a `CentralPanel`, and when `popup_open` is set it also drives the clipboard popup as an `egui::show_viewport_immediate` secondary viewport. The popup is a real borderless OS window: its position is computed from the cursor and monitor work area (`cursor.rs`), flipping left/up when it would overflow, and it is rounded + focused by `focus_and_clip_popup_window` via DWM + `SetWindowRgn` + `AttachThreadInput`. The first frame is created invisible and shown only after the region/DWM setup, to avoid a white flash. Don't "simplify" the visibility dance without testing the flash. On Windows, while it is open, the window is the whole room its card can be resized into (`placement::resize_room`, fixed until it closes), the card is drawn inside it and the region cut to the card: resizing the OS window had Windows stretch the last frame (`DXGI_SCALING_STRETCH`) and the text wobbled. So the view sends no `InnerSize` there (`resizes_window`), DWM's own border and corners are off (Windows 11 drew its border round the whole room), and the window shrinks back to the card only after the fade-out (`POPUP_FADE`), or the fading picture jumped.

**Windows presents without vsync and `update` paces itself** (`pace.rs`). Every window is painted on the one UI thread, so with vsync each overlay's full queue blocked them all (20 to 35 ms stalls with three monitors, the loupe far behind the pointer). `Pacer::frame_done` sleeps once, at the end of `update`, to the fastest monitor's rate. Keep it last, and never add a second wait. X11 and Wayland keep vsync.

**On Windows nothing is made after the key press.** Creating a window and its surface takes 50 ms idle and most of a second on a busy machine, per monitor. So the capture windows (`keep_ready` in `overlay.rs`) and the clipboard popup exist all the time, hidden and empty, drawn every pass because egui drops a viewport that is not. The capture windows wait `parked` (8 px in their monitor's corner: at full size each held 45 MB of VRAM and was repainted with every settings frame). A capture grows them while the picture is taken on a thread of its own (`grab_in_background`; both take about 30 ms), paints the picture into them hidden, and shows them on the next frame, the pointer's monitor first: shown in the frame that first painted it, a window could come up black. In the frame that ends a capture, every window still paints the picture (an empty one flashed black), and the picture is mapped to the monitor's size, not the window's, which reaches a pixel past it (`monitor_surface`). The windows carry `NonRudeHWND`, or Windows takes them for a full-screen app and turns on "do not disturb". Their `active` flag must never change (egui makes a new window), and `forget_input` clears what they last saw. The hook wakes the UI through a thread, so the idle look is once a second in the tray (`asleep`): anything new that must act sooner has to call `request_repaint`. The process runs above normal priority, or a build on every core delays it by seconds.

**Closing to the tray on Windows cloaks, never hides** (`tray.rs`). A hidden window gets no `WM_PAINT`, eframe runs `update` only on one, and `update` is what polls the hotkeys and drives the popup, so `Visible(false)` would leave Windup running but deaf. "Run in background" (`close_to_tray`) instead DWM-cloaks the window and gives it `WS_EX_TOOLWINDOW` (out of the taskbar and Alt+Tab). The notification-area icon lives on its own thread with its own hidden window class; a second `windup` finds that class and posts it a show message. Anything that brings the window up must go through `show_window`, which uncloaks it. A minimised window gets no `WM_PAINT` either, so `tray::minimise_to_tray` subclasses the main window: `SC_MINIMIZE` conceals it instead, and a minimise that skips it (Win+D, `ShowWindow`) is undone out of sight and concealed. "Launch at login" (`autostart.rs`) is an HKCU `Run` value with `--background`, never written by debug builds; that start cloaks the window before eframe shows it, and restyles it only afterwards because winit rewrites the styles as it shows it.

**Updating is Windows only** (Linux packages update through the Spillebulle archive). `windup_core::update` has the pure decisions: no request before `UpdateConfig::check` is answered, one automatic check per six hours, the whole asset name matched, and only the copy under Program Files replaced. `windup-desktop/src/update.rs` is the worker (ureq over SChannel, because rustls needs a C compiler for the cross-compiled ARM64 build) and `windup-ui/src/settings/updates.rs` the strip and the General section. The download is the setup exe, run as `--update <pid>`: it waits for that process, installs, starts the new version, and starts the old one again if it failed. So the *new* version's setup runs, and `--update` must keep working for older ones. Windows resets `ProgramFiles` for every new process, so a test copy cannot fake it through the environment.

**Hotkeys are an interception, not a registration.** On Windows a `WH_KEYBOARD_LL` hook thread (`hotkey.rs`) watches for V with Win held (state read via `GetAsyncKeyState`, not the hook's own modifier state) and returns `1` to swallow the key, which is what stops the Start menu and the OS clipboard from appearing. It injects a dummy keyup (`0xFF`) so the shell doesn't treat Win as a bare press, and ignores injected keystrokes so simulated pastes don't re-trigger it — that is `LLKHF_INJECTED` (0x10), not bit 0, which is `LLKHF_EXTENDED` (arrows, Print Screen, Win). Windows sometimes skips the hook for a release, so a held key that is pressed again after the keyboard delay counts as a new press (`stale_hold`). While an elevated window (Task Manager, an admin terminal) is in front, Windows shows neither this hook nor `RegisterHotKey` the keys (UIPI; the hook sees some keys but `GetAsyncKeyState` reports no modifiers), so the elevated helper does (below). Events reach the UI thread through an `mpsc` channel polled in `update`; the foreground HWND at press time is captured as `target_hwnd` so paste can restore focus later.

**Admin windows go through an elevated helper** (`windup-desktop/src/helper/`, pure parts in `windup_core::helper`, design in `docs/superpowers/specs/2026-12-16-admin-windows-helper-design.md`). `windup --helper` is started elevated by the scheduled task `Windup helper <SID>` (`schtasks /Run`, no prompt), which the MSI registers as SYSTEM with `--register-helper [UserSID]` and removes with `--unregister-helper`; for a debug build run `target\debug\windup --register-helper` once elevated. It runs the same hook with the tables Windup sends over two named pipes (each side checks the other runs the same exe), is installed after Windup's hook so it fires and swallows first, and exits when Windup goes. It also forwards Steps' clicks over elevated windows, gives Windup's own windows the keyboard when an elevated window keeps it (`focus_if_refused`), and pastes into elevated windows only when `may_paste` sees its own Win+V/Win+Shift+V press over that window and real (not injected) input since: a request alone must never type into an admin window. No task or helper: Windup works as before, without admin windows.

**Video memory is asked for sparingly** (`frugal.rs`): every wgpu device is made with `MemoryHints::MemoryUsage`, since the default reserves 256 MB blocks (an idle Windup held 445 MB of VRAM with three 1440p monitors; with this and the parked windows, 72 MB idle and about 85 MB after a capture). Measure with `(Get-Counter '\GPU Process Memory(*)\Dedicated Usage').CounterSamples` filtered on `pid_<pid>_`.

**Windows draws with DirectX 12 only** (`pace::dx12_only`). egui-wgpu's default adds Vulkan and OpenGL; on NVIDIA both are `nvoglv64.dll`, which crashed Windup by calling into an unloaded DLL.

**Pasting is a simulated Ctrl+V** (`paste.rs`), on a spawned thread: restore foreground to `target_hwnd`, wait for Enter/Win/V to be physically released (300 ms cap), sleep 60 ms for the target's message loop, then `SendInput`. Timing constants here are load-bearing.

**A copied picture is also a file on Windows** (`paste::set_clipboard_image`): a PNG in `<cache>/clipboard-files/` (kept a day) is added as `CF_HDROP` beside clipboard-rs's PNG and bitmap, as Win+Shift+S does. Windows Terminal's Ctrl+V pastes only text or file paths, so without it a screenshot never reached a terminal app such as Claude Code. `cargo test -p windup-desktop copied_picture_is_also_a_file -- --ignored` checks it on the real clipboard.

**Clipboard capture** is a 250 ms polling thread (`core/clipboard/monitor.rs`) — images take priority over text, deduped by a `DefaultHasher` hash / last-text comparison. History semantics are deliberate and covered by tests: re-copying an existing value **inserts a new entry at the front and never reorders** existing ones. Live settings reach that thread via `Arc<AtomicUsize>` / `Arc<AtomicBool>` mirrored from config every frame.

**Persistence** goes through `directories::ProjectDirs("com", "spillebulle", "windup")`: `config.json`, `clipboard_history.json` (text, image thumbnails, and file names: each picture is `clipboard_images/<id>.png`, written once; the pictures kept in memory are capped at `IMAGE_BUDGET`, and a pre-0.4.2 file over `LEGACY_LIMIT` is renamed aside unread), and `themes/`. `Config::save()` is called eagerly by the setters, so settings changes persist immediately; history is written when `(len, newest_id)` changes.

## Linux

Design: `docs/superpowers/specs/2026-10-12-linux-support-design.md`; user-facing: `docs/linux.md`.

- **The backend is chosen at runtime** by `platform::detect(env, globals)`, a pure tested function of `WAYLAND_DISPLAY`/`DISPLAY` and the Wayland globals a registry roundtrip reports. The result is a `Plan { host, watch, paste, hotkeys }`.
- **Layer host** (layer-shell + data-control: COSMIC, KDE, wlroots): `linux::run_background` runs with **no winit at all**, because Wayland cannot hide a window. A single Wayland thread (`linux/wayland/`) owns data-control (watch + serve the selection), the virtual keyboard (Ctrl+V) and the popup, a full-output transparent overlay layer surface drawing `PopupView` through egui-wgpu; the card is placed where the pointer *enters* that surface (Wayland gives no global cursor position), centred after 150 ms otherwise. The settings window is a child process `windup --settings` (settings-only `WindupApp`, never writes history); the host reloads `config.json` when its mtime changes.
- **Window host** (Wayland without layer-shell: GNOME, Weston): the same windowless background process (`linux::run_background`), with the polling monitor reading the clipboard through XWayland and the popup as a window of its own per use (`linux/window.rs`, eframe `run_and_return`). Not a hidden eframe app: Wayland cannot hide a window, and one never shown never draws, so `update` would never run.
- **Viewport host** (X11): the eframe app as on Windows; pointer, work area and focus via `linux/x11.rs` (EWMH/RandR over x11rb). Closing the window hides it instead of quitting.
- **Hotkeys on Wayland are commands**: `windup --popup` / `--paste-plain` / `--show` connect to `$XDG_RUNTIME_DIR/windup-<display>.sock` (protocol in `windup_core::ipc`, plumbing in `linux/ipc.rs`), starting Windup in the background if needed. The same socket makes Windup single-instance. Portals (`linux/portal.rs`, ashpd on async-std, already in the tree via rfd) add GlobalShortcuts and RemoteDesktop paste where the compositor lacks the protocols.
- Clipboard ingest is shared: `windup_core::clipboard::capture::{Ingest, pick}`; offers carrying `x-kde-passwordManagerHint` are never recorded. Our own selection is tagged with `application/x-windup-owned` so its echo is recognised without reading our own pipe (which would deadlock the thread).
- `cosmic-protocols` is deliberately not used: it is GPL-3.0-only.
- Tested end to end by `tools/linux-e2e.sh` (CI job `e2e`): headless Sway exercises the wlr data-control, virtual-keyboard and layer-shell paths; headless Weston the window host; Xvfb + openbox X11. COSMIC uses ext-data-control, which only the owner's machine exercises. Sway re-sends keyboard focus to the focused window whenever a keyboard device appears, so keys for the popup come from a `wtype` started before it opens.
- sctk calls `new_seat` only for seats announced after startup; `adopt_seat` handles the ones already there. The virtual keyboard is created with the seat, not at the first paste.

## UI conventions

The UI is **painted, not composed from egui widgets** — nearly everything in `windup-ui/src/widgets/` allocates a rect and draws with `Painter`. Follow that style rather than reaching for stock `egui` widgets.

- `theme.rs` holds all design tokens: `metrics::*` (sizes/spacing), `text::*` (font sizes), and `Palette` (colors, built from OKLCH with a configurable accent hue). Never hardcode a size or color; add a token.
- UI follows `../Design-Principles/STYLE-GUIDE.md` (a private sibling repo, Spillebulle/Design-Principles); accent hue is `28`. Source comments cite its sections. The README, banner and repo settings follow its §17; redraw the banner with `python ../Design-Principles/banner.py --mark assets/icons/windup-256.png --name WINDUP --out docs/images`.
- Icons are Lucide path data transcribed verbatim into `icons.rs` and flattened to polylines by `lucide.rs`. To add an icon: paste Lucide's elements as `Node::Path`/`Circle`/`Rect` in the same order as lucide.dev, add the variant to `Icon::ALL`. No font, no SVG rasterizer. Lucide is ISC; the notice in `lucide.rs` must stay.
- The mark as pixels is `windup_ui::art::mark`. The window icon uses it at runtime and is regenerated whenever the palette accent changes; `examples/make-art.rs` uses it with the default dark palette to write `assets/icons/windup.ico` (compiled into the exe by `windup-desktop/build.rs`) and `packaging/windows/{banner,dialog}.bmp`. Change the mark → re-run make-art and commit.
- `themelib.rs` reads/writes `.umbertheme` files: first line `Umber theme`, then `name`, `base` (`paper` = light, else dark), then 27 `token = #rrggbb` lines. Adding a `Palette` field does not automatically add a theme token — `Token::ALL` and its `get`/`set` arms must be updated too.

## Adding a tool

A tool is a `ToolId` variant + a config struct + a settings pane + a hotkey branch. Touch points: `core/tool.rs` (`ALL`, `as_str`, `display_name`, `description`, `default_shortcut`), `core/config.rs` (config struct, `Config` field, `is_tool_enabled`/`set_tool_enabled`/`tool_shortcut`/`set_tool_shortcut`), `ui/settings/mod.rs` (`SettingsPane` variant + `ALL`/`label`/`icon`/`blurb` + `render_content` arm) plus a new pane module, and `desktop/hotkey.rs` + the `HotkeyEvent` match in `main.rs`.

Configured shortcuts are honoured: `core/hotkeys.rs` is the one table (`bindings(config)` -> `(Shortcut, Action)`, first enabled tool wins; `clashes` lists the losers, which the settings show as a caution keycap; plus the per-backend key names `windows_vk`, `xkb_keysym_name`, `portal_trigger`). The Windows hook reads its bindings from it, X11 rebinds when they change, and the settings window sets `hotkey_hint` so a Wayland desktop's shortcut rows say how to bind the keys. So a tool also needs an `Action` there. Put a new tool last in `ToolId::ALL`, so a key the user already gave another tool stays with it. On Wayland it needs an `ipc::Command` and a `windup --flag`. Two caveats: portal shortcuts (KDE/GNOME) are registered once at start, and COSMIC gets Windup's defaults written once into its custom shortcuts, never moved, so a changed key must be changed in COSMIC Settings too.

## Capture (screenshots and video)

Capture launcher (Print Screen, bar over a frozen desktop) and Screenshot (Ctrl+Shift+S, straight to the editor) share one session. Windup photographs the desktop first and the overlay draws over the photo.

- **core `capture/`**: `geometry` (desktop units, monitors), `selection` (drag/resize/nudge), `annotate` (tools, shapes), `raster` (draws them, blur, mosaic), `pick` (window choice, `edge_rect` fallback), `output` (file names, PNG/JPEG, default folder), `backend` (pure `detect` of which mechanism takes the still and finds windows, like `platform::detect`), `session` (pure state machine from freeze to copy/save/cancel).
- **ui `capture/`**: `CaptureView`, the overlay drawn per monitor: bar, loupe, marching ants, annotations. Painted, no platform knowledge.
- **desktop**: `capture/` picks and runs the stills (`grab_all` tries `still_order` in turn; `windows` takes each monitor by Desktop Duplication (`dxgi`: 3 to 8 ms a monitor against GDI's 30 to 120; its D3D11 device takes 300 to 500 ms to make, so `warm` makes it ahead and keeps it, about 10 MB; the first duplicated frame is black, so it waits for one with a present time) and falls back to GDI per monitor, `x11`, `ipcrects` Sway/Hyprland, `kwin_rects`, `pixels`/`surfaces`/`split` for Wayland geometry, `gate` ignores a hotkey while one capture is open, `finish` copies/saves). `overlay.rs` is the overlay and notice on Windows and X11. On Wayland: `linux/capture.rs` drives it and `linux/wayland/{overlay,pane,gpu,notice}.rs` draw it with egui-wgpu on layer surfaces (or toplevels on the window host); `linux/kde.rs` is KWin ScreenShot2 (needs the installed package, the AppImage falls back to the portal) plus a KWin script for window rects; `linux/portal.rs` has the GNOME screenshot portal.

**Colour picker** is the same overlay with `Purpose::PickColour` (`Session::pick_colour`): the frozen screen undimmed, no bar, Esc as the only key, and the loupe always shown, bigger and with a tile (`loupe::Tile`, `pick_size`). The click's release ends it with `Outcome::Colour`, and `finish::hand_over` copies it in `config.colour_picker.format` (`windup_core::colour` has the notations). `finish::remember` takes nothing from it. Which pixel the pointer is on is `MonitorShot::pixel_at`, for the click, the tile and the loupe's middle texel alike.

**Video** starts from the same launcher (Video mode) and records with a bundled ffmpeg (`tools/fetch-ffmpeg.sh`; `ffmpeg::locate`: `WINDUP_FFMPEG`, `../lib/windup/`, then beside the exe, which in a Linux package is the system's own, `PATH` in debug builds). Core `video/`: `format` (containers, `codecs_for`, `job_rate`), `probe` (encoder candidates, `pick_encoder`), `avail` (why Video or sound is off; `ProbeState`, `AudioDevices` as the settings pane gets them), `command` (ffmpeg arguments per segment), `recorder` (pause/stop state, segments joined at the end), `compose`/`pacing`/`pcm` (frames and sound for the pipe), `place` (the recording bar outside the recorded area), `outline` (the strips just outside it that stay while recording; drawn once by `linux/wayland/outline.rs` or, on Windows/X11, `outline.rs`), `screencast` (ScreenCast portal decisions). Desktop: `video/ffmpeg.rs` probes once per ffmpeg (cached in `encoders.json`), `video/live.rs` runs one recording for every host and picks the frame source, `recording.rs` is the bar and notice on Windows/X11, `linux/video/` the Wayland sources (screencopy, ScreenCast portal) and PipeWire sound. Esc cancels globally where `platform::recording_keys` finds a way; elsewhere the Video pane says so (`EscCaution`).

**Steps** starts from the launcher (Steps mode, no selection) or its own key, and shares the recording bar (a step count instead of the timer), the temporary session keys and Esc with Video. A session keeps `NN.png` + `steps.json` under `<cache>/steps/<stamp>/`; stop opens the review, export writes elsewhere and removes the folder. Core `steps/`: `options` (trigger, marker style, export format), `model` (`steps.json`), `clicks` (which presses count, double clicks, taps, `ClickRoute`), `place` (the bar on another monitor, `must_conceal`), `pointer`, `avail` (why Steps or markers are off), `marker`/`glyphs`/`render` (markers and the stroke-font badge digits, burned in with tiny-skia), `export` (HTML, Markdown, images, and its own PDF writer: no dependency). UI: `steps/` (`review`, `paint` draws the same markers with egui) and `settings/steps_cfg.rs` (facts arrive as `StepsFacts`; **Capture clicks too** returns `SettingsAction::JoinInputGroup`). Desktop: `steps/` (`live` runs a session, `camera` picks the still per `steps_order`, `clicks` with `windows` (`WH_MOUSE_LL`) and `x11` (XInput2), `review`/`review_app`), `review_host.rs` (the review as a viewport on Windows/X11), and `linux/steps/` (`evdev` reads mice and touchpads only, never keys; `setup` is the pkexec `usermod -aG input`; `screencopy`, `kwin`, `screencast` are the Wayland stills). On Wayland the review is a child, `windup --steps-review <dir>` (hidden, internal), which asks the host over IPC to open a step in the capture editor. Commands: `--steps`, `--step`, `--steps-stop`; `--record-pause/--record-stop/--record-cancel` act on whichever session runs.

## Packaging and releases

Full write-up, including how to add an OS: `docs/packaging.md`. The short version:

- Linux: `.deb`/`.rpm`/Arch/AppImage from `packaging/linux/package.sh`, x86-64 only, built on Ubuntu 22.04; the app id `io.github.spillebulle.windup` must match across desktop entry, metainfo, icons, `main.rs` and `autostart.rs` (`packaging/check.sh`). The deb, rpm and Arch package also install `packaging/linux/70-windup-pointer.rules` (udev, `uaccess` on mice and touchpads, never a keyboard; must sort before `73-seat-late`) so Steps can read clicks on Wayland; `check.sh` refuses a rule that could reach a keyboard. The AppImage cannot, and offers the `input` group instead.
- A tag `vX.Y.Z` triggers `release.yml`. Each matrix row builds `--target <triple>` then calls `packaging/<package>/package.sh <version> <arch> <bin-dir> dist`; adding an OS is a row in both workflows plus that script. Platform logic stays in the script, not the YAML.
- Release notes are the `## X.Y.Z` section of `CHANGELOG.md` verbatim; the title is the bare version. `windup-desktop/tests/release.rs` fails if the changelog or the README download table does not match `Cargo.toml`'s version.
- **The setup exe is `windup.exe` with the MSI appended** (`windup_core::install::payload`). `main` checks the payload before anything else and runs `setup::run()` instead of the app, because a double-clicked file has no arguments. Setup runs `msiexec /qn` elevated via `ShellExecuteExW("runas")`, then starts the installed exe un-elevated. Pure decisions (`Step`, `Command`, paths) are in `windup_core::install`, the window in `windup_ui::setup`, Win32 in `windup-desktop/src/setup.rs`.
- `packaging/windows/windup.wxs`: the `UpgradeCode` and component GUIDs are Windup's own and pinned by tests in `windup_core::install`; never copy them from a sibling app. XML comments may not contain `--`.
- ARM64 Windows is cross-compiled on the x64 runner (private repo: no free ARM runners), so it is built but never tested.
- `*.sh` files are LF via `.gitattributes`; CI runs them with Git Bash on Windows.

## Tests and the real settings

Every file Windup keeps is found through `Config::config_dir()` and `Config::cache_dir()`. In tests and examples both are a temporary folder: through `cfg(test)` in core, and through core's `test-dirs` feature in the other crates, which only their dev-dependencies turn on. Before that, `cargo test` replaced the settings of whoever ran it. A new crate that depends on core needs the same dev-dependency, and a new file must go through those two functions. `cargo test` also leaves such a `target/debug/windup`; `cargo run` and `cargo build` link a real one again.

## License

GPL-3.0-or-later.

## README pictures

`docs/images/{window,paste-plain,editor,recording,steps,colour-picker}.png` are rendered offscreen from the real
views by `crates/windup-ui/tests/shots.rs` (egui_kittest on wgpu, 100 % scale, dark), cropped, and written straight
into `docs/images/`:

```bash
cargo test -p windup-ui --test shots -- --ignored --nocapture
```

Look at every picture before committing. Everything in them is made up in the test (the desktop, its text, the
steps); never a real screen or real clipboard history. `clipboard.png` is the owner's own capture of the popup and
is not rendered. Offscreen because the MSI Afterburner / RTSS overlay draws itself into every on-screen swapchain,
so real window captures on the owner's machine are spoiled.
