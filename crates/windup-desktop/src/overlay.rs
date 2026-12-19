//! The capture overlay on the viewport host (Windows and X11): the frozen
//! screen in one borderless, always-on-top viewport per monitor, each drawing
//! the shared [`CaptureView`], and what happens to the picture afterwards.
//! Also the notice card that says why a capture could not start or save,
//! or where a recording went. The recording itself is `recording.rs`.
//!
//! The same overlay is the editor on one Steps step ([`WindupApp::edit_step`]):
//! the step's picture stands in for the frozen monitor, and the edits go
//! back into its file.
//!
//! The Colour picker is the same overlay again, with a session that only
//! picks ([`Session::pick_colour`]).
//!
//! The Wayland hosts never come here: they have no eframe viewports to put
//! an overlay in. Their capture is `linux::capture`, with the overlay on the
//! Wayland thread. Both hand the outcome to `capture::finish`.
//!
//! Every overlay is an immediate viewport, drawn inside the root viewport's
//! `update`. A repaint any overlay asks for is routed by eframe to the root
//! (an immediate viewport cannot paint by itself), and the root's update
//! draws every overlay, so all of them repaint together: ants keep marching
//! on the monitor the pointer is not on.

use crate::platform::{Host, Target};
use crate::{WindupApp, capture, cursor, paste};
use capture::finish::{self, remember, remember_steps, remember_video};
use eframe::egui;
use std::path::PathBuf;
use windup_core::ToolId;
use windup_core::capture::DRect;
use windup_core::capture::session::{Action, CaptureMode, Outcome, Session};
use windup_core::placement::{self, Area};
use windup_ui::capture::CaptureView;
use windup_ui::{Palette, notice};

/// The frame by which the overlay under the pointer stops asking for the
/// keyboard if it still does not have it.
const FOCUS_FRAMES: u32 = 12;
/// The notice's window title (also how Win32 finds its window).
const NOTICE_TITLE: &str = "Windup notice";

/// Capture state the app carries between frames.
#[derive(Default)]
pub(crate) struct Overlay {
    capture: Option<Capture>,
    /// An outcome whose overlays were hidden last frame: handled this frame,
    /// once they are off the screen.
    finishing: Option<Outcome>,
    notice: Option<Notice>,
    /// The next capture's windows, kept ready and hidden.
    #[cfg(target_os = "windows")]
    ready: Vec<Ready>,
    /// When the monitors were last compared with `ready`.
    #[cfg(target_os = "windows")]
    ready_checked: Option<std::time::Instant>,
    /// The picture being taken off the UI thread, while the ready windows
    /// grow to their monitors' size: the two take about as long each.
    #[cfg(target_os = "windows")]
    pending: Option<Pending>,
    /// The ready windows are at their monitors' size, not parked.
    #[cfg(target_os = "windows")]
    grown: bool,
}

/// What an overlay opens on.
enum Opening {
    /// A capture, with each monitor's picture made ready for egui.
    Capture(Vec<egui::ColorImage>),
    /// The editor on a step's picture, this file.
    Step(PathBuf),
}

/// A capture whose picture is being taken.
#[cfg(target_os = "windows")]
struct Pending {
    grabbed: std::sync::mpsc::Receiver<Result<Grabbed, capture::CaptureError>>,
    mode: CaptureMode,
    tool: ToolId,
    target: Target,
    asked: std::time::Instant,
}

/// What a capture starts from, all made off the UI thread where it can be.
struct Grabbed {
    shot: windup_core::capture::geometry::DesktopShot,
    windows: Vec<windup_core::capture::pick::WindowRect>,
    images: Vec<egui::ColorImage>,
}

/// Takes the picture, finds the windows (not for the colour picker, which
/// picks none) and converts each monitor for egui.
fn grab(tool: ToolId) -> Result<Grabbed, capture::CaptureError> {
    let shot = capture::grab_all()?;
    if shot.monitors.is_empty() {
        return Err(capture::CaptureError::Unsupported);
    }
    let windows = if tool == ToolId::ColourPicker {
        Vec::new()
    } else {
        capture::window_rects(&shot)
    };
    let images = windup_ui::capture::monitor_images(&shot);
    Ok(Grabbed {
        shot,
        windows,
        images,
    })
}

/// A capture window made before it is needed. Making one, and its surface,
/// takes 50 ms on an idle machine and most of a second on a busy one, for each
/// monitor; showing one that exists takes neither.
///
/// While it waits it is [`parked`]: a few pixels in its monitor's corner. At
/// its monitor's size its swap chain held 45 MB of VRAM (three 2560 x 1440
/// buffers) and every pass of the settings window painted it whole. A capture
/// grows it while the picture is taken on another thread (`grab_in_background`):
/// resizing the swap chains took about as long as the picture, 30 ms.
#[cfg(target_os = "windows")]
struct Ready {
    /// Its monitor; the window itself is [`parked`] there.
    surface: Surface,
    /// Passes it has been drawn in, hidden.
    passes: u32,
}

/// Passes after which a ready window has been placed and has its size.
#[cfg(target_os = "windows")]
const READY_PASSES: u32 = 3;
/// The side of a parked window, in physical pixels.
#[cfg(any(target_os = "windows", test))]
const PARK: f32 = 8.0;

/// Where a ready window for the monitor at `layout` waits: in its top-left
/// corner, so it already has that monitor's scale when it grows.
#[cfg(any(target_os = "windows", test))]
fn parked(layout: DRect) -> DRect {
    DRect {
        x: layout.x,
        y: layout.y,
        w: PARK.min(layout.w),
        h: PARK.min(layout.h),
    }
}
/// How often the monitors are looked at for a change.
#[cfg(target_os = "windows")]
const READY_CHECK: std::time::Duration = std::time::Duration::from_secs(2);

/// `0..n` with `focus` moved to the front.
fn focus_first(n: usize, focus: usize) -> impl Iterator<Item = usize> {
    std::iter::once(focus)
        .filter(move |f| *f < n)
        .chain((0..n).filter(move |i| *i != focus))
}

/// What every frame of a capture window is built with. `active` must not
/// change while the window lives: egui makes a new one if it does.
fn capture_builder(
    surface: &Surface,
    icon: std::sync::Arc<egui::IconData>,
    active: bool,
    visible: bool,
) -> egui::ViewportBuilder {
    let rect = points_rect(surface.layout, surface.ppp);
    egui::ViewportBuilder::default()
        .with_title(surface.title.clone())
        .with_icon(icon)
        .with_decorations(false)
        .with_resizable(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_active(active)
        .with_visible(visible)
        .with_position(rect.min)
        .with_inner_size(rect.size())
}

/// Forgets the pointer and the keys a hidden window last saw, or the next
/// capture would start where the last one ended.
pub(crate) fn forget_input(ctx: &egui::Context) {
    ctx.input_mut(|i| {
        i.pointer = Default::default();
        i.keys_down.clear();
    });
}

/// The notice when a step cannot be edited because a capture is open.
pub(crate) const EDIT_CAPTURE_OPEN: &str = "Close the capture before editing a step.";
/// The notice when a step cannot be edited because Steps is recording.
pub(crate) const EDIT_STEPS_BUSY: &str = "Stop recording steps before editing a step.";

/// Why the editor cannot open on a step now, as the notice says it.
pub(crate) fn edit_refusal(overlay_open: bool, steps_busy: bool) -> Option<&'static str> {
    if overlay_open {
        Some(EDIT_CAPTURE_OPEN)
    } else if steps_busy {
        Some(EDIT_STEPS_BUSY)
    } else {
        None
    }
}

impl Overlay {
    /// Whether a capture overlay (or the step editor) is open, or its
    /// outcome is still to be handled.
    pub(crate) fn open(&self) -> bool {
        self.capture.is_some() || self.finishing.is_some() || self.pending()
    }

    /// Whether a picture is being taken for a capture.
    fn pending(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            self.pending.is_some()
        }
        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }

    /// Whether a capture or its notice is on the screen.
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    pub(crate) fn busy(&self) -> bool {
        self.open() || self.notice.is_some()
    }
}

struct Capture {
    session: Session,
    view: CaptureView,
    surfaces: Vec<Surface>,
    /// The overlay that takes the keyboard: the one under the pointer.
    focus: usize,
    /// Frames drawn; the first is drawn invisible.
    frames: u32,
    /// The window that had focus at the hotkey, given it back at the end.
    target: Target,
    /// The step's file, when this is the editor on a step.
    step: Option<PathBuf>,
    /// When it was asked for, to log how long it took to come up.
    asked: std::time::Instant,
}

#[derive(Clone)]
struct Surface {
    /// The monitor's layout: physical pixels (Windows virtual screen, X11 root).
    layout: DRect,
    /// The viewport's pixels per point: the monitor's scale times egui's zoom.
    ppp: f32,
    title: String,
}

struct Notice {
    message: String,
    /// A saved recording, which "Open folder" shows.
    action: Option<std::path::PathBuf>,
    rect: egui::Rect,
    frames: u32,
    had_focus: bool,
}

/// What a capture overlay does on its `frame`th frame.
///
/// Frame 0 is laid out at the scale the window was created with, and the
/// placement then moves it, maybe onto another DPI, whose resize winit only
/// delivers after that frame. So frame 0 stays hidden: it only places the
/// window. Frame 1 is laid out at the right scale and asks to be shown and
/// focused; egui carries out both after that frame is painted. From frame 2
/// the window is on the screen, and Win32 may push it to the foreground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Steps {
    /// Set the window up while it is hidden (kept out of Alt+Tab).
    pub setup: bool,
    /// The builder's visibility.
    pub visible: bool,
    /// Send `Visible(true)` and `Focus`.
    pub show: bool,
    /// May take the foreground with Win32 (only while it lacks focus).
    pub force_focus: bool,
}

pub(crate) fn steps(frame: u32) -> Steps {
    Steps {
        setup: frame == 0,
        visible: frame >= 1,
        show: frame == 1,
        force_focus: (2..FOCUS_FRAMES).contains(&frame),
    }
}

/// A monitor's layout in egui points, at `ppp` pixels per point.
pub(crate) fn points_rect(layout: DRect, ppp: f32) -> egui::Rect {
    let ppp = if ppp > 0.0 { ppp } else { 1.0 };
    egui::Rect::from_min_size(
        egui::pos2(layout.x / ppp, layout.y / ppp),
        egui::vec2(layout.w / ppp, layout.h / ppp),
    )
}

impl WindupApp {
    /// A capture hotkey. Takes the picture first, while nothing of Windup's
    /// is on the screen but what was already there, then opens the overlays.
    /// Ignored while a capture is open or a recording runs.
    pub(crate) fn start_capture(
        &mut self,
        ctx: &egui::Context,
        mode: CaptureMode,
        tool: ToolId,
        target: Target,
    ) {
        if self.overlay.open() {
            log::debug!("capture: already open");
            return;
        }
        if self.rec.live.busy() || self.rec.steps_busy() {
            log::debug!("capture: a recording or Steps session is under way");
            return;
        }
        if !self.config.is_tool_enabled(tool) {
            return;
        }
        if self.host != Host::Viewport {
            // The Wayland hosts capture in `linux::capture`.
            log::debug!("capture: no overlay on this host");
            return;
        }
        // A notice still up would be in the picture.
        if self.overlay.notice.take().is_some() {
            crate::hide_popup_window(NOTICE_TITLE);
            crate::reset_popup_clipping_cache();
        }

        let asked = std::time::Instant::now();
        #[cfg(target_os = "windows")]
        if self.grab_in_background(ctx, mode, tool, target, asked) {
            return;
        }
        let grabbed = grab(tool);
        self.begin_capture(ctx, grabbed, mode, tool, target, asked);
    }

    /// Takes the picture on a thread of its own and grows the ready windows
    /// meanwhile (`keep_ready`, this same frame): resizing their swap chains
    /// took 30 ms after the picture's 25. False when no thread could start.
    #[cfg(target_os = "windows")]
    fn grab_in_background(
        &mut self,
        ctx: &egui::Context,
        mode: CaptureMode,
        tool: ToolId,
        target: Target,
        asked: std::time::Instant,
    ) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        let wake = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("windup-grab".into())
            .spawn(move || {
                let _ = tx.send(grab(tool));
                wake.request_repaint();
            });
        if spawned.is_err() {
            return false;
        }
        self.overlay.grown = true;
        self.overlay.pending = Some(Pending {
            grabbed: rx,
            mode,
            tool,
            target,
            asked,
        });
        ctx.request_repaint();
        true
    }

    /// The capture once its picture is there, or the notice why there is none.
    fn begin_capture(
        &mut self,
        ctx: &egui::Context,
        grabbed: Result<Grabbed, capture::CaptureError>,
        mode: CaptureMode,
        tool: ToolId,
        target: Target,
        asked: std::time::Instant,
    ) {
        log::debug!(
            "capture: picture taken in {} ms",
            asked.elapsed().as_millis()
        );
        let Grabbed {
            shot,
            windows,
            images,
        } = match grabbed {
            Ok(g) => g,
            Err(e) => {
                // Parked again over the next passes.
                #[cfg(target_os = "windows")]
                {
                    self.overlay.grown = false;
                    for r in &mut self.overlay.ready {
                        r.passes = r.passes.min(1);
                    }
                }
                if let capture::CaptureError::Failed(why) = &e {
                    log::warn!("capture: {why}");
                }
                self.open_notice(ctx, e.message(), None);
                return;
            }
        };
        let mut session = if tool == ToolId::ColourPicker {
            Session::pick_colour(shot, self.config.colour_picker.format)
        } else {
            // The UI thread: the sound devices as last listed, never listed here.
            let availability = crate::video::availability::cached(&self.config.video);
            let mut session = Session::new(
                shot,
                windows,
                &self.config.screenshot,
                &self.config.video,
                availability,
            );
            session.set_steps(&self.config.steps);
            // Refused, and left on Screenshot, when Video or Steps cannot work here.
            session.act(Action::SetMode(mode));
            session
        };

        // Desktop units are the cursor's own: physical pixels on Windows,
        // root pixels on X11. Seeding the pointer puts the bar on its monitor
        // from the first frame.
        let (cx, cy) = cursor::get_cursor_position();
        session.pointer = Some([cx, cy]);
        let focus = session.shot.monitor_at(cx, cy).unwrap_or(0);

        self.open_overlay(ctx, session, focus, target, Opening::Capture(images), asked);
    }

    /// The overlays for `session`, one per monitor, from the next frame.
    fn open_overlay(
        &mut self,
        ctx: &egui::Context,
        session: Session,
        focus: usize,
        target: Target,
        opening: Opening,
        asked: std::time::Instant,
    ) {
        let (step, images) = match opening {
            Opening::Capture(images) => (None, Some(images)),
            Opening::Step(path) => (Some(path), None),
        };
        let fallback = ctx.native_pixels_per_point().unwrap_or(1.0);
        let zoom = ctx.zoom_factor();
        let surfaces: Vec<Surface> = session
            .shot
            .monitors
            .iter()
            .enumerate()
            .map(|(i, m)| Surface {
                layout: m.layout,
                ppp: monitor_scale(m.layout).unwrap_or(fallback) * zoom,
                // The editor on a step has a window of its own: its picture
                // need not fill the monitor, as the ready ones do.
                title: match step {
                    Some(_) => "Windup step editor".to_owned(),
                    None => format!("Windup capture {}", i + 1),
                },
            })
            .collect();
        // From the hidden frame: it places the windows (and grows parked
        // ones), and paints the picture before they show. Shown in the frame
        // that first painted it, a window now and then came up black.
        #[cfg(target_os = "windows")]
        {
            self.overlay.grown = false;
        }
        let frames = 0;
        let mut view = CaptureView::new();
        view.reduced_motion = reduced_motion();
        match images {
            Some(images) => view.set_images(ctx, images),
            None => view.preload(ctx, &session),
        }
        self.overlay.capture = Some(Capture {
            session,
            view,
            surfaces,
            focus,
            frames,
            target,
            step,
            asked,
        });
        ctx.request_repaint();
    }

    /// Keeps the next capture's windows ready: hidden, placed, with nothing
    /// in them. Every pass no capture uses them, or egui drops them. One is
    /// made per pass, so a start or a change of monitors stalls nothing long.
    #[cfg(target_os = "windows")]
    fn keep_ready(&mut self, ctx: &egui::Context) {
        let wanted = self.host == Host::Viewport
            && !self.settings_only
            && [
                ToolId::CaptureLauncher,
                ToolId::Screenshot,
                ToolId::Video,
                ToolId::ColourPicker,
            ]
            .into_iter()
            .any(|t| self.config.is_tool_enabled(t));
        if !wanted {
            self.overlay.ready.clear();
            self.overlay.ready_checked = None;
            if !self.config.is_tool_enabled(ToolId::Steps) {
                capture::dxgi::release();
            }
            return;
        }
        capture::dxgi::warm();
        if self
            .overlay
            .ready_checked
            .is_none_or(|t| t.elapsed() >= READY_CHECK)
        {
            self.overlay.ready_checked = Some(std::time::Instant::now());
            let zoom = ctx.zoom_factor();
            let now: Vec<(DRect, f32)> = capture::windows::monitor_list()
                .into_iter()
                .map(|(l, _)| (l, monitor_scale(l).unwrap_or(1.0) * zoom))
                .collect();
            let same = now.len() == self.overlay.ready.len()
                && now
                    .iter()
                    .zip(&self.overlay.ready)
                    .all(|((l, ppp), r)| *l == r.surface.layout && *ppp == r.surface.ppp);
            if !same {
                self.overlay.ready = now
                    .into_iter()
                    .enumerate()
                    .map(|(i, (layout, ppp))| Ready {
                        surface: Surface {
                            layout,
                            ppp,
                            title: format!("Windup capture {}", i + 1),
                        },
                        passes: 0,
                    })
                    .collect();
            }
        }
        let layouts: Vec<DRect> = self
            .overlay
            .ready
            .iter()
            .map(|r| r.surface.layout)
            .collect();
        for (i, r) in self.overlay.ready.iter_mut().enumerate() {
            let first = r.passes == 0;
            let grown = self.overlay.grown;
            let park = if grown {
                r.surface.clone()
            } else {
                Surface {
                    layout: parked(r.surface.layout),
                    ..r.surface.clone()
                }
            };
            let builder = capture_builder(&park, self.app_icon.clone(), false, false);
            let id = egui::ViewportId::from_hash_of(("capture", i));
            ctx.show_viewport_immediate(id, builder, |vctx, _| {
                if first {
                    make_tool_window(&park.title);
                    no_transitions(&park.title);
                    not_full_screen(&park.title);
                }
                if grown {
                    place_capture(&park.title, park.layout, &layouts, false);
                } else if r.passes < READY_PASSES {
                    place_overlay(&park.title, park.layout, false);
                }
                forget_input(vctx);
            });
            r.passes = r.passes.saturating_add(1);
            if first {
                break;
            }
        }
        if self.overlay.ready.iter().any(|r| r.passes < READY_PASSES) {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    /// The editor on a step's picture, `path`, over the monitor the step
    /// was taken on (`monitor`, by name), else the pointer's. Enter or
    /// Ctrl+S writes the edits back into the file; Esc leaves it alone.
    /// Refused while a capture is open: one overlay at a time.
    pub(crate) fn edit_step(&mut self, ctx: &egui::Context, path: PathBuf, monitor: &str) {
        if self.host != Host::Viewport {
            log::debug!("steps: no editor on this host");
            return;
        }
        if let Some(why) = edit_refusal(self.overlay.open(), self.rec.steps_busy()) {
            self.open_notice(ctx, why, None);
            return;
        }
        let image = match image::open(&path) {
            Ok(img) => img.to_rgba8(),
            Err(e) => {
                log::warn!("steps: cannot read {}: {e}", path.display());
                self.open_notice(ctx, "The step's picture could not be read.", None);
                return;
            }
        };
        // Only the layouts and their names are wanted from it.
        let monitors: Vec<(DRect, String)> = capture::grab_all()
            .map(|s| s.monitors.into_iter().map(|m| (m.layout, m.name)).collect())
            .unwrap_or_default();
        let (cx, cy) = cursor::get_cursor_position();
        let layouts: Vec<DRect> = monitors.iter().map(|(l, _)| *l).collect();
        let named = monitors
            .iter()
            .find(|(_, name)| !monitor.is_empty() && name == monitor)
            .map(|(l, _)| *l);
        let Some(screen) = named.or_else(|| {
            layouts
                .get(capture::monitor_index_at(&layouts, cx, cy))
                .copied()
        }) else {
            self.open_notice(ctx, capture::CaptureError::Unsupported.message(), None);
            return;
        };
        let layout = fit_image(screen, image.dimensions());
        log::info!("steps: editing {} on {layout:?}", path.display());
        let session = Session::edit_image(image, layout, &self.config.screenshot);
        self.open_overlay(
            ctx,
            session,
            0,
            Target::None,
            Opening::Step(path),
            std::time::Instant::now(),
        );
    }

    /// Draws the overlays and the notice, and acts on an outcome. Every
    /// frame, from `update`.
    pub(crate) fn drive_capture(&mut self, ctx: &egui::Context, p: &Palette) {
        self.drive_notice(ctx, p);

        if let Some(outcome) = self.overlay.finishing.take() {
            self.finish(ctx, outcome);
        }

        #[cfg(target_os = "windows")]
        if let Some(p) = &self.overlay.pending {
            use std::sync::mpsc::TryRecvError;
            let done = match p.grabbed.try_recv() {
                Ok(grabbed) => Some(grabbed),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(capture::CaptureError::Failed(
                    "the picture's thread ended without one".into(),
                ))),
            };
            if let Some(grabbed) = done
                && let Some(p) = self.overlay.pending.take()
            {
                self.begin_capture(ctx, grabbed, p.mode, p.tool, p.target, p.asked);
            }
        }

        // The editor on a step has its own window, and the ready ones stay.
        #[cfg(target_os = "windows")]
        if self
            .overlay
            .capture
            .as_ref()
            .is_none_or(|c| c.step.is_some())
        {
            self.keep_ready(ctx);
        }

        let Some(cap) = self.overlay.capture.as_mut() else {
            return;
        };
        let keys = self.config.screenshot.keys.clone();
        let Capture {
            session,
            view,
            surfaces,
            focus,
            frames,
            step: editing,
            asked,
            ..
        } = cap;
        let window = if editing.is_some() {
            "capture step"
        } else {
            "capture"
        };
        let step = steps(*frames);
        let mut outcome = None;
        let layouts: Vec<DRect> = surfaces.iter().map(|s| s.layout).collect();
        // The one under the pointer first: each is painted and shown before
        // the next, and that is the one being waited for.
        for i in focus_first(surfaces.len(), *focus) {
            let surface = &mut surfaces[i];
            // On Windows the window may be a ready one, made before it was
            // known which would be active; it is focused once shown.
            let active = !cfg!(target_os = "windows") && i == *focus;
            let builder = capture_builder(surface, self.app_icon.clone(), active, step.visible);
            let id = egui::ViewportId::from_hash_of((window, i));
            ctx.show_viewport_immediate(id, builder, |vctx, class| {
                if class != egui::ViewportClass::Immediate {
                    return;
                }
                let mine = i == *focus;
                let unfocused = vctx.input(|inp| inp.viewport().focused) != Some(true);
                if step.setup {
                    make_tool_window(&surface.title);
                    no_transitions(&surface.title);
                    not_full_screen(&surface.title);
                }
                if fullscreen_now(step) {
                    fullscreen_overlay(&surface.title);
                }
                place_capture(
                    &surface.title,
                    surface.layout,
                    &layouts,
                    mine && unfocused && step.force_focus,
                );
                if step.show {
                    // Both are carried out after this frame is painted.
                    vctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    if mine {
                        vctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                }
                // Windows is placed by `place_capture`. Elsewhere the
                // window may land at another scale than guessed: re-derive the
                // points from the scale it got, and egui moves it.
                #[cfg(not(target_os = "windows"))]
                {
                    let actual = vctx.pixels_per_point();
                    if (actual - surface.ppp).abs() > 1e-3 {
                        surface.ppp = actual;
                    }
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(vctx, |ui| {
                        if let Some(o) = view.monitor_ui(ui, session, i, p, &keys) {
                            outcome = Some(o);
                        }
                    });
            });
        }
        if step.show {
            log::debug!(
                "capture: shown {} ms after it was asked for",
                asked.elapsed().as_millis()
            );
        }
        *frames += 1;
        if *frames < FOCUS_FRAMES {
            ctx.request_repaint();
        }

        let settings = view.take_open_settings();
        if outcome.is_none() && !settings {
            return;
        }
        let Some(cap) = self.overlay.capture.take() else {
            return;
        };
        // Parked again over the next passes (not set up again: not 0).
        #[cfg(target_os = "windows")]
        for r in &mut self.overlay.ready {
            r.passes = r.passes.min(1);
        }
        // Close first: hide every overlay now, and handle the picture next
        // frame, when they are off the screen.
        if !settings {
            give_focus_back(cap.target);
        }
        for (i, s) in cap.surfaces.iter().enumerate() {
            hide_overlay(&s.title);
            ctx.send_viewport_cmd_to(
                egui::ViewportId::from_hash_of((window, i)),
                egui::ViewportCommand::Visible(false),
            );
        }
        remember(&mut self.config.screenshot, &cap.session);
        if let Some(Outcome::Record { rect, choice }) = &outcome {
            remember_video(&mut self.config.video, &cap.session);
            // Started next frame, once the overlays are off the screen.
            self.record_from(*rect, *choice, &cap.session);
            outcome = None;
        }
        if let Some(Outcome::Steps { choice }) = &outcome {
            remember_steps(&mut self.config.steps, &cap.session);
            // Started next frame, once the overlays are off the screen.
            self.steps_from(*choice);
            outcome = None;
        }
        if let Some(Outcome::StepDone(img)) = &outcome {
            if let Some(path) = &cap.step {
                self.step_edited(ctx, img, path);
            }
            outcome = None;
        }
        // The editor on a step never copies or saves a screenshot.
        if cap.step.is_some() {
            outcome = None;
        }
        self.config.save();
        if settings {
            self.show_window(ctx);
        } else {
            self.overlay.finishing = outcome;
        }
        ctx.request_repaint();
    }

    /// Writes an edited step over its file and has the review draw its
    /// thumbnail again.
    fn step_edited(&mut self, ctx: &egui::Context, img: &image::RgbaImage, path: &std::path::Path) {
        if let Err(why) = finish::write_step(img, path) {
            self.open_notice(ctx, &why, None);
            return;
        }
        log::info!("steps: step {} edited", path.display());
        self.reload_step(ctx, path);
    }

    /// Copies and saves the picture, or copies the picked colour. A failure
    /// is shown in the notice.
    fn finish(&mut self, ctx: &egui::Context, outcome: Outcome) {
        // Windup's own clipboard monitor records the copy in the history.
        if let Some(error) = finish::hand_over(
            outcome,
            &self.config,
            paste::set_clipboard_image,
            paste::set_clipboard_text,
        ) {
            self.open_notice(ctx, &error, None);
        }
    }

    /// Opens the notice card at the cursor, the way the clipboard popup opens,
    /// with "Open folder" when there is a saved file to show.
    pub(crate) fn open_notice(
        &mut self,
        ctx: &egui::Context,
        message: &str,
        action: Option<std::path::PathBuf>,
    ) {
        let palette = self.resolved_palette(self.resolved_mode(ctx));
        let size = notice::size(ctx, message, &palette);
        let ((cx, cy), mon) = cursor::get_cursor_and_monitor();
        let ppp = ctx.pixels_per_point().max(1.0);
        let area = Area {
            left: mon.left / ppp,
            top: mon.top / ppp,
            right: mon.right / ppp,
            bottom: mon.bottom / ppp,
        };
        let (x, y) = placement::place((cx / ppp, cy / ppp), area, (size.x, size.y));
        self.overlay.notice = Some(Notice {
            message: message.to_owned(),
            action,
            rect: egui::Rect::from_min_size(egui::pos2(x, y), size),
            frames: 0,
            had_focus: false,
        });
        ctx.request_repaint();
    }

    fn drive_notice(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(n) = self.overlay.notice.as_mut() else {
            return;
        };
        let builder = egui::ViewportBuilder::default()
            .with_title(NOTICE_TITLE)
            .with_icon(self.app_icon.clone())
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(true)
            .with_visible(n.frames >= 2)
            .with_inner_size(n.rect.size())
            .with_position(n.rect.min);
        let mut close = false;
        let mut act = false;
        let label = n
            .action
            .as_ref()
            .map(|_| crate::video::outcome::OPEN_FOLDER);
        let id = egui::ViewportId::from_hash_of("capture_notice");
        ctx.show_viewport_immediate(id, builder, |vctx, class| {
            if class != egui::ViewportClass::Immediate {
                return;
            }
            // As the overlays, one frame later: frames 0 and 1 are painted
            // hidden, so the first one shown is laid out at the window's own
            // scale. The popup's clip-and-focus shows the window (after
            // setting its region), so it waits for frame 2.
            if n.frames == 0 {
                make_tool_window(NOTICE_TITLE);
            }
            if n.frames >= 2 && !n.had_focus {
                let size = n.rect.size();
                crate::focus_and_clip_popup_window(
                    NOTICE_TITLE,
                    egui::Vec2::ZERO,
                    size.x,
                    size.y,
                    vctx.pixels_per_point(),
                    true,
                );
            }
            if n.frames == 2 {
                vctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                vctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(egui::Color32::TRANSPARENT))
                .show(vctx, |ui| match notice::show(ui, p, &n.message, label) {
                    Some(notice::NoticeReply::Action) => act = true,
                    Some(notice::NoticeReply::Dismissed) => close = true,
                    None => {}
                });
            // Clicking elsewhere puts it away, as it does the popup.
            match vctx.input(|i| i.viewport().focused) {
                Some(true) => n.had_focus = true,
                Some(false) if n.had_focus => close = true,
                _ => {}
            }
        });
        n.frames += 1;
        if n.frames < FOCUS_FRAMES {
            ctx.request_repaint();
        }
        if act && let Some(file) = n.action.as_deref() {
            crate::video::outcome::open_folder(file);
        }
        if close || act {
            self.overlay.notice = None;
            crate::hide_popup_window(NOTICE_TITLE);
            crate::reset_popup_clipping_cache();
        }
    }
}

/// Where a picture of `size` pixels is shown on `screen` (desktop units):
/// the whole monitor when it has the picture's shape (it was taken there),
/// else the largest rectangle of that shape, centred.
pub(crate) fn fit_image(screen: DRect, (w, h): (u32, u32)) -> DRect {
    if w == 0 || h == 0 || screen.w <= 0.0 || screen.h <= 0.0 {
        return screen;
    }
    let (w, h) = (w as f32, h as f32);
    if ((w / h) / (screen.w / screen.h) - 1.0).abs() < 0.005 {
        return screen;
    }
    let f = (screen.w / w).min(screen.h / h);
    let (fw, fh) = ((w * f).round(), (h * f).round());
    DRect {
        x: (screen.x + (screen.w - fw) / 2.0).round(),
        y: (screen.y + (screen.h - fh) / 2.0).round(),
        w: fw,
        h: fh,
    }
}

/// Physical pixels: `x, y, width, height`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn physical(layout: DRect) -> (i32, i32, i32, i32) {
    let (x, y) = (layout.x.round() as i32, layout.y.round() as i32);
    (
        x,
        y,
        layout.right().round() as i32 - x,
        layout.bottom().round() as i32 - y,
    )
}

/// The monitor's scale (its DPI over 96) on Windows. Elsewhere `None`: the
/// window's own scale corrects the guess once it exists.
#[cfg(target_os = "windows")]
pub(crate) fn monitor_scale(layout: DRect) -> Option<f32> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (x, y, w, h) = physical(layout);
    let centre = POINT {
        x: x + w / 2,
        y: y + h / 2,
    };
    // SAFETY: plain queries; the out-parameters are locals.
    unsafe {
        let monitor = MonitorFromPoint(centre, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (0u32, 0u32);
        (GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) == 0 && dx > 0)
            .then(|| dx as f32 / 96.0)
    }
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn monitor_scale(_layout: DRect) -> Option<f32> {
    None
}

/// Whether the OS asks for less motion. Windows' closest switch is "Show
/// animations in Windows" (client-area animation). X11 has no standard one.
#[cfg(target_os = "windows")]
pub(crate) fn reduced_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut on: windows_sys::core::BOOL = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut on as *mut windows_sys::core::BOOL).cast(),
            0,
        )
    };
    ok != 0 && on == 0
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn reduced_motion() -> bool {
    false
}

/// Our own top-level window with this title.
#[cfg(target_os = "windows")]
pub(crate) fn own_window(title: &str) -> Option<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is NUL-terminated and outlives the call.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        (pid == GetCurrentProcessId()).then_some(hwnd)
    }
}

/// Puts the overlay exactly on its monitor in physical pixels, whatever
/// winit made of the points, and takes the foreground for it when asked.
/// Never shows it: see [`steps`].
#[cfg(target_os = "windows")]
pub(crate) fn place_overlay(title: &str, layout: DRect, focus: bool) {
    place_physical(title, physical(layout), focus);
}

/// [`place_overlay`] for a capture overlay, one pixel past its monitor
/// where no other monitor is (see [`overhang`]); `all` is every monitor.
#[cfg(target_os = "windows")]
fn place_capture(title: &str, layout: DRect, all: &[DRect], focus: bool) {
    let others: Vec<_> = all
        .iter()
        .filter(|l| **l != layout)
        .map(|l| physical(*l))
        .collect();
    place_physical(title, overhang(physical(layout), &others), focus);
}

#[cfg(not(target_os = "windows"))]
fn place_capture(title: &str, layout: DRect, _all: &[DRect], focus: bool) {
    place_overlay(title, layout, focus);
}

/// Moving a window onto a monitor of another scale makes winit resize it
/// for the new DPI, so the move is repeated until it holds.
#[cfg(target_os = "windows")]
fn place_physical(title: &str, (x, y, w, h): (i32, i32, i32, i32), focus: bool) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, HWND_TOPMOST, SWP_NOACTIVATE, SetWindowPos,
    };
    let Some(hwnd) = own_window(title) else {
        return;
    };
    // SAFETY: `hwnd` is one of this process's windows, found just now on
    // this (its own) thread.
    unsafe {
        for _ in 0..3 {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut r);
            if (r.left, r.top, r.right - r.left, r.bottom - r.top) == (x, y, w, h) {
                break;
            }
            SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        }
        if focus {
            force_foreground(hwnd);
        }
    }
}

/// The capture overlay's window (`x, y, width, height`, physical pixels)
/// on monitor `own`, given the `others`. An opaque window exactly the size
/// of its monitor is taken for a fullscreen game: the display switches
/// over to it, a black flash, and back when it closes. So the window
/// reaches one pixel below the monitor, or past its right edge when another
/// monitor is below; never above or to the left, which would move the
/// picture. Exactly the monitor when both have a neighbour.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn overhang(
    own: (i32, i32, i32, i32),
    others: &[(i32, i32, i32, i32)],
) -> (i32, i32, i32, i32) {
    let (x, y, w, h) = own;
    let free = |strip: (i32, i32, i32, i32)| {
        others.iter().all(|&(ox, oy, ow, oh)| {
            strip.0 >= ox + ow
                || ox >= strip.0 + strip.2
                || strip.1 >= oy + oh
                || oy >= strip.1 + strip.3
        })
    };
    if free((x, y + h, w, 1)) {
        (x, y, w, h + 1)
    } else if free((x + w, y, 1, h)) {
        (x, y, w + 1, h)
    } else {
        own
    }
}

/// X11: egui's focus request is an application's, which window managers may
/// refuse; ask again as a pager does.
#[cfg(target_os = "linux")]
pub(crate) fn place_overlay(title: &str, _layout: DRect, focus: bool) {
    if focus && let Some(w) = crate::linux::x11::window_named(title) {
        crate::linux::x11::activate(w);
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub(crate) fn place_overlay(_title: &str, _layout: DRect, _focus: bool) {}

/// How an X11 overlay asks to be fullscreen and above the panels (EWMH
/// `_NET_WM_STATE`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NetWmState {
    /// Still unmapped: the window states it in its own property, which the
    /// window manager reads when it maps it.
    Property([u32; 2]),
    /// Mapped: the window manager owns the property; ask it with a client
    /// message to the root (`_NET_WM_STATE_ADD`, the two atoms, source 1).
    Message([u32; 5]),
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn fullscreen_request(mapped: bool, fullscreen: u32, above: u32) -> NetWmState {
    const ADD: u32 = 1;
    const SOURCE_APPLICATION: u32 = 1;
    if mapped {
        NetWmState::Message([ADD, fullscreen, above, SOURCE_APPLICATION, 0])
    } else {
        NetWmState::Property([fullscreen, above])
    }
}

/// The frames on which an X11 overlay asks for fullscreen: once while
/// hidden (the property is in place before the map), then on each frame
/// after it is shown while focus is still being settled (the window manager
/// may map it a frame or two late; the request is idempotent).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn fullscreen_now(step: Steps) -> bool {
    step.setup || step.force_focus
}

/// X11: makes the overlay cover its monitor, panels included. Mutter (GNOME
/// on Xorg), Xfwm, Cinnamon and KWin keep an ordinary window, however it is
/// sized, inside the work area, which would shift or squeeze the frozen
/// picture against the live screen.
///
/// EWMH fullscreen rather than the alternatives: winit's borderless
/// fullscreen picks its monitor before the window is mapped and is deferred
/// until it is visible, so it fights the hidden-first-frame dance; and
/// override-redirect cannot be set through eframe's viewport builder and
/// gets no keyboard focus from the window manager. Every window manager puts
/// a fullscreen window on the monitor that holds it, which the position
/// already chose, so `_NET_WM_FULLSCREEN_MONITORS` (by Xinerama index, an
/// order RandR's list need not share) is not needed.
#[cfg(target_os = "linux")]
fn fullscreen_overlay(title: &str) {
    crate::linux::x11::fullscreen_above(title);
}

#[cfg(not(target_os = "linux"))]
fn fullscreen_overlay(_title: &str) {}

/// Keeps the window out of Alt+Tab. winit's `with_taskbar(false)` only takes
/// the taskbar button away (through `ITaskbarList`).
#[cfg(target_os = "windows")]
pub(crate) fn make_tool_window(title: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };
    if let Some(hwnd) = own_window(title) {
        // SAFETY: one of this process's windows; its other ex-styles are kept.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let tool = (ex | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
            if tool != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, tool);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn make_tool_window(_title: &str) {}

/// Tells the shell the overlay is not a full-screen app. It covers its
/// monitor and has the keyboard, which is what the shell looks for, and
/// Windows then turned on "do not disturb" while it was open: the bell came
/// and went by the clock.
#[cfg(target_os = "windows")]
fn not_full_screen(title: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetPropW;
    if let Some(hwnd) = own_window(title) {
        let name: Vec<u16> = "NonRudeHWND\0".encode_utf16().collect();
        // SAFETY: one of this process's windows; `name` outlives the call.
        unsafe { SetPropW(hwnd, name.as_ptr(), 1 as _) };
    }
}

#[cfg(not(target_os = "windows"))]
fn not_full_screen(_title: &str) {}

/// Turns off the shell's open and close animation (the window zooming in
/// and out), which plays on any window that is not fullscreen.
#[cfg(target_os = "windows")]
fn no_transitions(title: &str) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute,
    };
    if let Some(hwnd) = own_window(title) {
        let on: i32 = 1;
        // SAFETY: one of this process's windows; `on` outlives the call.
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                &on as *const i32 as *const _,
                4,
            )
        };
    }
}

#[cfg(not(target_os = "windows"))]
fn no_transitions(_title: &str) {}

/// Foreground and keyboard focus for `hwnd`, with the input of the current
/// foreground thread attached so Windows allows it (as the popup does).
#[cfg(target_os = "windows")]
unsafe fn force_foreground(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };
    // SAFETY: the caller passes a live window of this thread.
    unsafe {
        let fg = GetForegroundWindow();
        let me = GetCurrentThreadId();
        let theirs = GetWindowThreadProcessId(fg, std::ptr::null_mut());
        let attach = theirs != 0 && theirs != me;
        if attach {
            AttachThreadInput(me, theirs, 1);
        }
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        if attach {
            AttachThreadInput(me, theirs, 0);
        }
    }
    crate::helper::link::focus_if_refused(hwnd as isize);
}

/// Hides the overlay now rather than when egui drops its viewport at the
/// end of the next frame.
#[cfg(target_os = "windows")]
pub(crate) fn hide_overlay(title: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
    if let Some(hwnd) = own_window(title) {
        // SAFETY: one of this process's windows.
        unsafe { ShowWindow(hwnd, SW_HIDE) };
    }
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn hide_overlay(_title: &str) {}

/// Focus back to the window the hotkey was pressed in, before the overlay
/// that has it goes away (Windows lets the foreground window hand it on).
fn give_focus_back(target: Target) {
    match target {
        #[cfg(target_os = "windows")]
        Target::Hwnd(h) if h != 0 => {
            use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
            // SAFETY: a stale handle only makes the call fail.
            unsafe { SetForegroundWindow(h as windows_sys::Win32::Foundation::HWND) };
        }
        #[cfg(target_os = "linux")]
        Target::X11(w) => crate::linux::x11::activate(w),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointers_monitor_is_drawn_first_and_each_one_once() {
        assert_eq!(focus_first(3, 1).collect::<Vec<_>>(), [1, 0, 2]);
        assert_eq!(focus_first(1, 0).collect::<Vec<_>>(), [0]);
        assert_eq!(focus_first(2, 5).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn a_ready_window_waits_small_in_its_monitors_corner() {
        let left = rect(-2560.0, -200.0, 2560.0, 1440.0);
        assert_eq!(parked(left), rect(-2560.0, -200.0, PARK, PARK));
        let tiny = rect(0.0, 0.0, 4.0, 100.0);
        assert_eq!(parked(tiny), rect(0.0, 0.0, 4.0, PARK), "never past it");
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> DRect {
        DRect { x, y, w, h }
    }

    #[test]
    fn a_monitor_left_of_the_primary_at_2x_is_half_as_many_points() {
        let r = points_rect(rect(-2560.0, -200.0, 2560.0, 1440.0), 2.0);
        assert_eq!(r.min, egui::pos2(-1280.0, -100.0));
        assert_eq!(r.size(), egui::vec2(1280.0, 720.0));
    }

    #[test]
    fn points_times_the_scale_give_back_the_physical_rect() {
        for ppp in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let l = rect(1920.0, 0.0, 3840.0, 2160.0);
            let r = points_rect(l, ppp);
            assert!((r.min.x * ppp - l.x).abs() < 1e-3, "{ppp}");
            assert!((r.width() * ppp - l.w).abs() < 1e-3, "{ppp}");
            assert!((r.height() * ppp - l.h).abs() < 1e-3, "{ppp}");
        }
    }

    #[test]
    fn a_zero_scale_is_taken_as_one() {
        let r = points_rect(rect(10.0, 20.0, 30.0, 40.0), 0.0);
        assert_eq!(
            r,
            egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(30.0, 40.0))
        );
    }

    #[test]
    fn a_hidden_overlay_states_fullscreen_and_above_in_its_property() {
        let (full, above) = (301, 302);
        assert_eq!(
            fullscreen_request(false, full, above),
            NetWmState::Property([full, above])
        );
    }

    #[test]
    fn a_mapped_overlay_asks_the_window_manager_to_add_both() {
        let (full, above) = (301, 302);
        // _NET_WM_STATE_ADD, both atoms, source 1 (an application).
        assert_eq!(
            fullscreen_request(true, full, above),
            NetWmState::Message([1, full, above, 1, 0])
        );
    }

    #[test]
    fn x11_fullscreen_is_set_up_hidden_and_asked_again_once_mapped() {
        assert!(fullscreen_now(steps(0)), "hidden: the property");
        assert!(!fullscreen_now(steps(1)));
        assert!(fullscreen_now(steps(2)), "mapped: the message");
        assert!(fullscreen_now(steps(FOCUS_FRAMES - 1)));
        assert!(!fullscreen_now(steps(FOCUS_FRAMES)), "not every frame");
    }

    #[test]
    fn a_step_is_not_edited_under_a_capture_or_while_steps_record() {
        assert_eq!(edit_refusal(false, false), None);
        assert_eq!(edit_refusal(true, false), Some(EDIT_CAPTURE_OPEN));
        assert_eq!(edit_refusal(false, true), Some(EDIT_STEPS_BUSY));
        assert_eq!(edit_refusal(true, true), Some(EDIT_CAPTURE_OPEN));
    }

    #[test]
    fn a_step_fills_the_monitor_it_was_taken_on() {
        let m = rect(1920.0, 0.0, 2560.0, 1440.0);
        assert_eq!(fit_image(m, (2560, 1440)), m);
        // At another scale, the same shape still fills it.
        assert_eq!(fit_image(m, (1280, 720)), m);
    }

    #[test]
    fn a_step_of_another_shape_is_fitted_and_centred() {
        let m = rect(0.0, 0.0, 1920.0, 1080.0);
        // 4:3 on 16:9: full height, bars left and right.
        assert_eq!(fit_image(m, (1024, 768)), rect(240.0, 0.0, 1440.0, 1080.0));
        // Taller than wide: full height.
        let r = fit_image(m, (500, 1000));
        assert_eq!((r.h, r.w), (1080.0, 540.0));
        assert_eq!(fit_image(m, (0, 10)), m);
    }

    #[test]
    fn a_lone_monitor_reaches_one_pixel_below() {
        assert_eq!(overhang((0, 0, 2560, 1440), &[]), (0, 0, 2560, 1441));
    }

    #[test]
    fn a_monitor_beside_others_reaches_below_them_not_into_them() {
        // Three side by side: below each is free.
        let row = [(-1920, 0, 1920, 1080), (2560, 0, 1920, 1080)];
        assert_eq!(overhang((0, 0, 2560, 1440), &row), (0, 0, 2560, 1441));
    }

    #[test]
    fn a_monitor_above_another_reaches_right_instead() {
        let below = [(0, 1440, 2560, 1440)];
        assert_eq!(overhang((0, 0, 2560, 1440), &below), (0, 0, 2561, 1440));
    }

    #[test]
    fn a_monitor_hemmed_in_below_and_right_stays_exact() {
        let around = [(0, 1440, 2560, 1440), (2560, 0, 1920, 1080)];
        assert_eq!(overhang((0, 0, 2560, 1440), &around), (0, 0, 2560, 1440));
    }

    #[test]
    fn physical_rounds_edges_not_sizes() {
        assert_eq!(physical(rect(-0.4, 0.6, 100.4, 50.0)), (0, 1, 100, 50));
    }

    #[test]
    fn frame_0_is_hidden_frame_1_shows_and_win32_focus_waits_for_frame_2() {
        assert_eq!(
            steps(0),
            Steps {
                setup: true,
                visible: false,
                show: false,
                force_focus: false,
            }
        );
        let f1 = steps(1);
        assert!(f1.visible && f1.show && !f1.setup && !f1.force_focus);
        let f2 = steps(2);
        assert!(f2.visible && !f2.show && f2.force_focus);
        assert!(steps(FOCUS_FRAMES - 1).force_focus);
        assert!(!steps(FOCUS_FRAMES).force_focus);
        assert!(steps(FOCUS_FRAMES).visible);
    }
}
