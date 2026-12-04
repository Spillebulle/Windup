//! The view driven through a real egui context with synthetic input: the
//! pointer and key plumbing the pure tests in `mod.rs` cannot reach.

use super::*;

use egui::epaint::ClippedShape;
use egui::{LayerId, Modifiers, PointerButton, RawInput, Shape};
use image::RgbaImage;
use windup_core::capture::session::{CaptureMode, ModeAvailability, Outcome};
use windup_core::capture::{DesktopShot, MonitorShot};
use windup_core::colour::ColourFormat;
use windup_core::config::{ScreenshotConfig, VideoConfig};
use windup_core::steps::avail::NO_STEPS_SOURCE;
use windup_core::steps::options::StepTrigger;

/// Two monitors side by side in one 400 x 200 point window, one point to
/// one desktop unit: monitor 0 at x = -200 at 1x, monitor 1 at x = 0 at
/// 2x. The same arrangement the example has, small.
struct Rig {
    ctx: egui::Context,
    session: Session,
    view: CaptureView,
    keys: EditorKeys,
    t: f64,
    /// Each monitor's width in points and units.
    w: f32,
    /// And their height.
    h: f32,
    /// What the last frame painted.
    shapes: Vec<ClippedShape>,
}

impl Rig {
    fn new() -> Self {
        Self::with(200.0, VideoConfig::default(), ModeAvailability::ALL)
    }

    /// Monitors `w` wide (the launcher bar is wider than 200), with this
    /// video setup.
    fn with(w: f32, video: VideoConfig, availability: ModeAvailability) -> Self {
        let monitor = |x: f32, ppu: u32| MonitorShot {
            layout: DRect {
                x,
                y: 0.0,
                w,
                h: 200.0,
            },
            image: RgbaImage::from_pixel(w as u32 * ppu, 200 * ppu, image::Rgba([90, 90, 90, 255])),
            name: String::new(),
            scale: 1.0,
            refresh_hz: None,
        };
        let shot = DesktopShot {
            monitors: vec![monitor(-w, 1), monitor(0.0, 2)],
        };
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let session = Session::new(
            shot,
            Vec::new(),
            &ScreenshotConfig::default(),
            &video,
            availability,
        );
        Rig {
            ctx,
            session,
            view: CaptureView::new(),
            keys: EditorKeys::default(),
            t: 0.0,
            w,
            h: 200.0,
            shapes: Vec::new(),
        }
    }

    fn surface(&self, i: usize) -> Rect {
        Rect::from_min_size(pos2(self.w * i as f32, 0.0), vec2(self.w, self.h))
    }

    fn raw(&mut self, events: Vec<Event>) -> RawInput {
        self.t += 0.016;
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(2.0 * self.w, self.h))),
            time: Some(self.t),
            events,
            ..Default::default()
        }
    }

    /// One frame with these events; the outcome if any surface ended it.
    fn frame(&mut self, events: Vec<Event>) -> Option<Outcome> {
        let raw = self.raw(events);
        let p = Palette::dark(28.0);
        let surfaces = [self.surface(0), self.surface(1)];
        let mut out = None;
        let full = self.ctx.run(raw, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    for (i, surface) in surfaces.into_iter().enumerate() {
                        let o = ui
                            .scope_builder(egui::UiBuilder::new().max_rect(surface), |ui| {
                                self.view
                                    .monitor_ui(ui, &mut self.session, i, &p, &self.keys)
                            })
                            .inner;
                        if out.is_none() {
                            out = o;
                        }
                    }
                });
        });
        self.shapes = full.shapes;
        out
    }

    /// Where the bar is on monitor 1's surface, measured as the view lays it
    /// out.
    fn bar_rect(&mut self) -> Rect {
        let raw = self.raw(vec![]);
        let surface = self.surface(1);
        let mut rect = Rect::NOTHING;
        let _ = self.ctx.run(raw, |ctx| {
            let painter = ctx.layer_painter(LayerId::background());
            let state = bar_state(&self.session, &self.keys);
            rect = self.view.bar.rect(&painter, surface, &state);
        });
        rect
    }

    /// The centre of mode button `k` in the launcher (Screenshot, Video,
    /// Steps): the first item, a segmented box.
    fn mode_button(&mut self, k: usize) -> Pos2 {
        let bar = self.bar_rect();
        let x = bar.left()
            + metrics::S2
            + metrics::HAIRLINE
            + metrics::SEG_PAD
            + k as f32 * (metrics::SEG_ICON_W + metrics::SEG_PAD)
            + metrics::SEG_ICON_W / 2.0;
        pos2(x, bar.center().y)
    }

    fn click(&mut self, at: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
    }

    /// Whether the last frame painted this text.
    fn painted(&self, text: &str) -> bool {
        fn has(shape: &Shape, text: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.text() == text,
                Shape::Vec(v) => v.iter().any(|s| has(s, text)),
                _ => false,
            }
        }
        self.shapes.iter().any(|c| has(&c.shape, text))
    }

    /// Rests the pointer at `at` until `text` is painted (a tooltip's delay),
    /// for at most two seconds.
    fn hover_until(&mut self, at: Pos2, text: &str) -> bool {
        for _ in 0..125 {
            self.frame(vec![Event::PointerMoved(at)]);
            if self.painted(text) {
                return true;
            }
        }
        false
    }

    /// A primary-button drag from `a` to `b`, in window points, over
    /// several frames.
    fn drag(&mut self, a: Pos2, b: Pos2) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(a)]);
        self.frame(vec![button(a, true)]);
        for k in 1..=4 {
            let at = a + (b - a) * (k as f32 / 4.0);
            self.frame(vec![Event::PointerMoved(at)]);
        }
        self.frame(vec![button(b, false)]);
    }

    fn key(&mut self, key: egui::Key, modifiers: Modifiers) -> Option<Outcome> {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }])
    }
}

// Below the bar, which sits at the top of the monitor under the pointer.
const Y0: f32 = 80.0;

#[test]
fn an_area_drag_on_the_2x_monitor_selects_in_desktop_units_and_enter_copies_once() {
    let mut rig = Rig::new();
    rig.drag(pos2(260.0, Y0), pos2(340.0, Y0 + 80.0));
    assert_eq!(rig.session.stage, Stage::Editing);
    let r = rig.session.selection.rect.expect("a selection");
    assert_eq!((r.x, r.y, r.w, r.h), (60.0, Y0, 80.0, 80.0));

    match rig.key(egui::Key::Enter, Modifiers::NONE) {
        // 80 units at 2 pixels a unit.
        Some(Outcome::Copy(img)) => assert_eq!(img.dimensions(), (160, 160)),
        other => panic!("expected a copy, got {other:?}"),
    }
    assert!(rig.key(egui::Key::Enter, Modifiers::NONE).is_none(), "once");
    assert!(rig.frame(vec![]).is_none(), "and never again");
}

#[test]
fn a_drag_across_the_seam_is_one_selection() {
    let mut rig = Rig::new();
    rig.drag(pos2(150.0, Y0), pos2(250.0, Y0 + 50.0));
    let r = rig.session.selection.rect.expect("a selection");
    assert_eq!((r.x, r.y, r.w, r.h), (-50.0, Y0, 100.0, 50.0));
    match rig.key(egui::Key::S, Modifiers::COMMAND) {
        // At the higher of the two scales.
        Some(Outcome::Save(img)) => assert_eq!(img.dimensions(), (200, 100)),
        other => panic!("expected a save, got {other:?}"),
    }
}

#[test]
fn a_key_acts_once_however_many_surfaces_share_the_viewport() {
    let mut rig = Rig::new();
    rig.drag(pos2(260.0, Y0), pos2(340.0, Y0 + 80.0));
    let before = rig.session.selection.rect.expect("a selection").x;
    rig.key(egui::Key::ArrowRight, Modifiers::NONE);
    let after = rig.session.selection.rect.expect("a selection").x;
    assert_eq!(after - before, 1.0);
}

#[test]
fn escape_cancels_from_the_launcher() {
    let mut rig = Rig::new();
    rig.frame(vec![Event::PointerMoved(pos2(100.0, Y0))]);
    assert!(matches!(
        rig.key(egui::Key::Escape, Modifiers::NONE),
        Some(Outcome::Cancel)
    ));
}

#[test]
fn the_wheel_sizes_the_active_tool() {
    let mut rig = Rig::new();
    rig.drag(pos2(260.0, Y0), pos2(340.0, Y0 + 80.0));
    rig.session.act(Action::SetTool(Tool::Pen));
    let before = rig.session.sizes.pen;
    rig.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, 1.0),
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(rig.session.sizes.pen, before + 1.0);
    assert!(rig.session.size_flash.is_some());
}

#[test]
fn a_press_on_the_bar_does_not_start_a_selection() {
    let mut rig = Rig::new();
    // The bar is centred at the top of the monitor under the pointer.
    let on_bar = pos2(300.0, metrics::S4 + 10.0);
    rig.drag(on_bar, pos2(340.0, Y0 + 80.0));
    assert_eq!(rig.session.stage, Stage::Choosing);
    assert!(rig.session.selection.rect.is_none());
}

#[test]
fn the_loupe_shows_while_choosing_and_editing_only_to_aim() {
    let mut rig = Rig::new();
    rig.session.loupe = true;
    assert!(loupe_wanted(&rig.session), "choosing");
    rig.drag(pos2(260.0, Y0), pos2(340.0, Y0 + 80.0));
    assert!(!loupe_wanted(&rig.session), "editing with the select tool");
    rig.session.act(Action::SetTool(Tool::Pen));
    assert!(!loupe_wanted(&rig.session), "drawing");
    rig.session.act(Action::SetTool(Tool::Pipette));
    assert!(loupe_wanted(&rig.session), "the pipette");
    rig.session.act(Action::SetTool(Tool::Select));
    // The selection's right edge, at desktop x = 140.
    rig.session.press([140.0, Y0 + 40.0], Mods::default());
    assert!(loupe_wanted(&rig.session), "dragging an edge");
    rig.session.release([140.0, Y0 + 40.0], Mods::default());
    assert!(!loupe_wanted(&rig.session));
    rig.session.loupe = false;
    rig.session.act(Action::SetTool(Tool::Pipette));
    assert!(!loupe_wanted(&rig.session), "off is off");
}

#[test]
fn the_highlight_glides_for_one_tween_and_not_with_reduced_motion() {
    let mut rig = Rig::new();
    rig.session.act(Action::SetTarget(TargetKind::FullScreen));
    rig.session.pointer_moved([-100.0, 100.0], 0.0);
    rig.session.pointer_moved([100.0, 100.0], 1.0);
    assert!(gliding(&rig.session, 1.05, false), "on its way");
    assert!(!gliding(&rig.session, 1.05, true), "reduced motion");
    assert!(
        !gliding(&rig.session, 1.0 + TWEEN_SECS + 0.01, false),
        "arrived"
    );
}

const NO_FFMPEG: &str = "Video needs FFmpeg, which is missing from this installation.";

#[test]
fn the_disabled_video_button_shows_its_reason() {
    let avail = ModeAvailability {
        video: Err(NO_FFMPEG),
        ..ModeAvailability::ALL
    };
    let mut rig = Rig::with(400.0, VideoConfig::default(), avail);
    // The pointer on monitor 1, so the bar is there.
    rig.frame(vec![Event::PointerMoved(pos2(600.0, Y0))]);
    let video = rig.mode_button(1);
    assert!(rig.surface(1).contains(video), "{video:?}");
    assert!(
        rig.hover_until(video, NO_FFMPEG),
        "the tooltip is the reason"
    );
    rig.click(video);
    assert_eq!(
        rig.session.mode,
        CaptureMode::Screenshot,
        "and it does nothing"
    );
}

#[test]
fn steps_says_steps_and_video_says_video() {
    let mut rig = Rig::with(400.0, VideoConfig::default(), ModeAvailability::ALL);
    rig.frame(vec![Event::PointerMoved(pos2(600.0, Y0))]);
    let steps = rig.mode_button(2);
    assert!(rig.hover_until(steps, "Steps"));
    let video = rig.mode_button(1);
    assert!(rig.hover_until(video, "Video"));
}

#[test]
fn the_disabled_steps_button_shows_its_reason() {
    let avail = ModeAvailability {
        steps: Err(NO_STEPS_SOURCE),
        ..ModeAvailability::ALL
    };
    let mut rig = Rig::with(400.0, VideoConfig::default(), avail);
    rig.frame(vec![Event::PointerMoved(pos2(600.0, Y0))]);
    let steps = rig.mode_button(2);
    assert!(rig.hover_until(steps, NO_STEPS_SOURCE));
    rig.click(steps);
    assert_eq!(rig.session.mode, CaptureMode::Screenshot);
}

/// A rig in Steps mode with the pointer on monitor 1.
fn steps_rig(avail: ModeAvailability) -> Rig {
    let mut rig = Rig::with(400.0, VideoConfig::default(), avail);
    rig.frame(vec![Event::PointerMoved(pos2(600.0, Y0))]);
    let steps = rig.mode_button(2);
    rig.click(steps);
    assert_eq!(rig.session.mode, CaptureMode::Steps);
    rig.frame(vec![Event::PointerMoved(pos2(600.0, Y0))]);
    rig
}

#[test]
fn the_steps_row_shows_start_not_a_target() {
    let mut rig = steps_rig(ModeAvailability::ALL);
    for label in ["Start", "Clicks and hotkey", "Numbered badge"] {
        assert!(rig.painted(label), "{label}");
    }
    assert!(!rig.painted("Area"), "no target menu");
    // A drag makes no selection.
    rig.drag(pos2(460.0, Y0), pos2(540.0, Y0 + 80.0));
    assert_eq!(rig.session.stage, Stage::Choosing);
    assert!(rig.session.selection.rect.is_none());
}

#[test]
fn enter_in_steps_mode_starts() {
    let mut rig = steps_rig(ModeAvailability::ALL);
    match rig.key(egui::Key::Enter, Modifiers::NONE) {
        Some(Outcome::Steps { choice }) => {
            assert_eq!(choice, rig.session.steps);
        }
        other => panic!("expected steps, got {other:?}"),
    }
}

#[test]
fn a_disabled_trigger_entry_says_why() {
    const NO_CLICKS: &str = "Windup cannot read the mouse.";
    let avail = ModeAvailability {
        clicks: Err(NO_CLICKS),
        ..ModeAvailability::ALL
    };
    let mut rig = steps_rig(avail);
    rig.session.steps.trigger = StepTrigger::HotkeyOnly;
    // The trigger dropdown follows the mode segment and a divider.
    let bar = rig.bar_rect();
    let seg_w = 3.0 * metrics::SEG_ICON_W + 4.0 * metrics::SEG_PAD + 2.0 * metrics::HAIRLINE;
    let left = bar.left() + metrics::S2 + seg_w + metrics::S2 + metrics::HAIRLINE + metrics::S2;
    let trigger = pos2(left + metrics::S2 + 4.0, bar.center().y);
    rig.click(trigger);
    // The first entry, Clicks and hotkey, in the list under it.
    let top = bar.center().y + metrics::BUTTON / 2.0 + metrics::POPOVER_GAP + metrics::MENU_PAD;
    let item_h = metrics::ICON + 2.0 * metrics::MENU_ITEM_PAD_Y;
    let first = pos2(left + metrics::S2 + 4.0, top + item_h / 2.0);
    assert!(
        rig.hover_until(first, NO_CLICKS),
        "the reason as its tooltip"
    );
    rig.click(first);
    assert_eq!(rig.session.steps.trigger, StepTrigger::HotkeyOnly);
}

/// A rig editing one step picture: 400 x 200 units, 800 x 400 pixels.
fn step_edit_rig() -> Rig {
    let mut rig = Rig::new();
    rig.w = 400.0;
    let layout = DRect {
        x: 0.0,
        y: 0.0,
        w: 400.0,
        h: 200.0,
    };
    let img = RgbaImage::from_pixel(800, 400, image::Rgba([90, 90, 90, 255]));
    rig.session = Session::edit_image(img, layout, &ScreenshotConfig::default());
    rig.frame(vec![Event::PointerMoved(pos2(200.0, Y0))]);
    rig
}

#[test]
fn the_step_edit_bar_has_done_and_no_save() {
    let mut rig = step_edit_rig();
    assert!(rig.painted("Done"));
    assert!(!rig.painted("Copy"));
    assert!(!rig.painted("Area"), "no target menu");
    match rig.key(egui::Key::Enter, Modifiers::NONE) {
        Some(Outcome::StepDone(img)) => assert_eq!(img.dimensions(), (800, 400)),
        other => panic!("expected the step, got {other:?}"),
    }
}

#[test]
fn enter_finishes_a_step_edit_even_with_copy_bound_elsewhere() {
    let mut rig = step_edit_rig();
    rig.keys.copy = Shortcut::new(ShortcutModifiers::CTRL, "C");
    assert!(matches!(
        rig.key(egui::Key::Enter, Modifiers::NONE),
        Some(Outcome::StepDone(_))
    ));
}

#[test]
fn video_shows_the_options_and_enter_records() {
    let mut rig = Rig::with(400.0, VideoConfig::default(), ModeAvailability::ALL);
    rig.frame(vec![Event::PointerMoved(pos2(600.0, Y0))]);
    let video = rig.mode_button(1);
    rig.click(video);
    assert_eq!(rig.session.mode, CaptureMode::Video);
    rig.drag(pos2(460.0, Y0), pos2(540.0, Y0 + 80.0));
    assert_eq!(rig.session.stage, Stage::Ready);
    rig.frame(vec![]);
    for label in ["30 fps", "Auto", "Record"] {
        assert!(rig.painted(label), "{label}");
    }
    assert!(!rig.painted("Copy"));
    match rig.key(egui::Key::Enter, Modifiers::NONE) {
        Some(Outcome::Record { rect, choice }) => {
            assert_eq!((rect.x, rect.y, rect.w, rect.h), (60.0, Y0, 80.0, 80.0));
            assert_eq!(choice.fps, 30);
        }
        other => panic!("expected a recording, got {other:?}"),
    }
}

#[test]
fn a_gif_offers_colours_instead_of_a_bitrate() {
    let video = VideoConfig {
        container: windup_core::video::Container::Gif,
        ..VideoConfig::default()
    };
    let mut rig = Rig::with(400.0, video, ModeAvailability::ALL);
    rig.session.act(Action::SetMode(CaptureMode::Video));
    rig.drag(pos2(460.0, Y0), pos2(540.0, Y0 + 80.0));
    rig.frame(vec![]);
    assert!(rig.painted("256 colours"));
    assert!(!rig.painted("Auto"));
}

/// The colour picker over two monitors, 400 x 400 points each so there is
/// room for its loupe, with one red pixel on the 2x one.
fn pick_rig(format: ColourFormat) -> Rig {
    let mut rig = Rig::new();
    (rig.w, rig.h) = (400.0, 400.0);
    let monitor = |x: f32, ppu: u32| MonitorShot {
        layout: DRect {
            x,
            y: 0.0,
            w: 400.0,
            h: 400.0,
        },
        image: RgbaImage::from_pixel(400 * ppu, 400 * ppu, image::Rgba([90, 90, 90, 255])),
        name: String::new(),
        scale: 1.0,
        refresh_hz: None,
    };
    let mut right = monitor(0.0, 2);
    right
        .image
        .put_pixel(21, 240, image::Rgba([212, 43, 72, 255]));
    let shot = DesktopShot {
        monitors: vec![monitor(-400.0, 1), right],
    };
    rig.session = Session::pick_colour(shot, format);
    rig
}

/// Window points of the red pixel: desktop (10.5, 120).
const RED: Pos2 = Pos2::new(410.5, 120.0);

fn primary(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn the_picker_shows_its_loupe_on_the_first_frame_and_nothing_else() {
    let mut rig = pick_rig(ColourFormat::Hex);
    // As the host seeds it; no pointer event yet.
    rig.session.pointer = Some([10.5, 120.0]);
    rig.frame(vec![]);
    assert!(rig.painted("#D42B48"));
    assert!(rig.painted("rgb(212, 43, 72)"));
    // No bar, and no dim: nothing the size of a monitor but its picture.
    assert!(!rig.painted("Area"));
    let p = Palette::dark(28.0);
    let dim = p.backdrop.gamma_multiply(metrics::DIM_ALPHA);
    let dimmed = rig
        .shapes
        .iter()
        .any(|c| matches!(&c.shape, Shape::Rect(r) if r.fill == dim));
    assert!(!dimmed);
}

#[test]
fn the_picker_shows_the_notation_a_click_copies() {
    let mut rig = pick_rig(ColourFormat::Cmyk);
    rig.frame(vec![Event::PointerMoved(RED)]);
    assert!(rig.painted("#D42B48"));
    assert!(rig.painted("cmyk(0%, 80%, 66%, 17%)"));
    // It follows the pointer, onto the other monitor too.
    rig.frame(vec![Event::PointerMoved(pos2(200.0, 100.0))]);
    assert!(rig.painted("#5A5A5A"));
    assert!(!rig.painted("#D42B48"));
}

#[test]
fn a_click_picks_the_colour_shown() {
    let mut rig = pick_rig(ColourFormat::Hex);
    rig.frame(vec![Event::PointerMoved(RED)]);
    assert!(rig.frame(vec![primary(RED, true)]).is_none());
    match rig.frame(vec![primary(RED, false)]) {
        Some(Outcome::Colour(c)) => assert_eq!(c, [212, 43, 72]),
        other => panic!("expected a colour, got {other:?}"),
    }
}

#[test]
fn esc_is_the_pickers_only_key() {
    let mut rig = pick_rig(ColourFormat::Hex);
    rig.frame(vec![Event::PointerMoved(RED)]);
    for key in [egui::Key::Z, egui::Key::Enter, egui::Key::ArrowLeft] {
        assert!(rig.key(key, Modifiers::NONE).is_none());
    }
    rig.frame(vec![]);
    assert!(rig.painted("#D42B48"), "Z does not take the loupe away");
    assert!(matches!(
        rig.key(egui::Key::Escape, Modifiers::NONE),
        Some(Outcome::Cancel)
    ));
}
