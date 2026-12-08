//! Renders the README's pictures headlessly from the real views and writes
//! them to `docs/images/`. Not a pass/fail test: run it, then look at them.
//!   cargo test -p windup-ui --test shots -- --ignored --nocapture
//!
//! Offscreen, because the MSI Afterburner / RTSS overlay draws itself into
//! every on-screen swapchain and spoils a real capture. Everything shown is
//! made up here: the desktop, the text on it and the steps. Never a real
//! screen or real clipboard contents. The clipboard popup picture
//! (`clipboard.png`) is the owner's and is not drawn here.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use egui::{Rect, UiBuilder, pos2, vec2};
use egui_kittest::Harness;
use image::{Rgba, RgbaImage};
use std::path::PathBuf;
use windup_core::Config;
use windup_core::capture::annotate::Tool;
use windup_core::capture::session::{Action, CaptureMode, ModeAvailability, Mods, Session};
use windup_core::capture::{DRect, DesktopShot, MonitorShot, WindowRect};
use windup_core::colour::ColourFormat;
use windup_core::config::{EditorKeys, ScreenshotConfig, VideoConfig};
use windup_core::steps::model::{Button, Step, StepCause, StepsDoc};
use windup_core::steps::options::{ExportFormat, MarkerStyle};
use windup_core::steps::render::thumbnail;
use windup_ui::capture::CaptureView;
use windup_ui::settings::SettingsPane;
use windup_ui::steps::review::{ReviewModel, ReviewView};
use windup_ui::{Mode, Palette, SettingsView, apply_theme, install_fonts, metrics};

const REGULAR: &[u8] = include_bytes!("../../../assets/Archivo-Regular.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../../../assets/Archivo-SemiBold.ttf");

/// The settings window's width (`main.rs`), a little taller than it opens
/// so every tool on the overview shows.
const WINDOW: [f32; 2] = [960.0, 690.0];

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/images");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn palette() -> Palette {
    Palette::dark(Config::default().accent_hue)
}

/// A harness at 100 % scale, dark, with Windup's fonts and theme.
fn harness<'a, S: 'a>(
    size: [f32; 2],
    state: S,
    mut draw: impl FnMut(&mut egui::Ui, &mut S) + 'a,
) -> Harness<'a, S> {
    // The harness draws once as it is built, before the fonts could be
    // given: that frame only installs them.
    let mut fonts = false;
    let mut h = Harness::builder()
        .with_size(vec2(size[0], size[1]))
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Dark)
        .wgpu()
        .build_state(
            move |ctx, state| {
                if !fonts {
                    install_fonts(ctx);
                    fonts = true;
                    return;
                }
                let p = palette();
                apply_theme(ctx, p, Mode::Dark);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(p.window))
                    .show(ctx, |ui| draw(ui, state));
            },
            state,
        );
    h.run_steps(4);
    h
}

/// Renders `h` and writes it, cropped to `crop` (points = pixels) if given.
fn save<S>(h: &mut Harness<'_, S>, name: &str, crop: Option<Rect>) {
    let img = h.render().expect("render");
    let img = match crop {
        Some(r) => image::imageops::crop_imm(
            &img,
            r.min.x as u32,
            r.min.y as u32,
            r.width() as u32,
            r.height() as u32,
        )
        .to_image(),
        None => img,
    };
    let path = out_dir().join(name);
    img.save(&path).unwrap();
    println!(
        "wrote {} ({}x{})",
        path.display(),
        img.width(),
        img.height()
    );
}

fn crop(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
}

// --- made-up pictures ------------------------------------------------------

/// A canvas to paint the made-up desktop on: rectangles and Archivo text.
struct Canvas {
    img: RgbaImage,
    regular: FontRef<'static>,
    semibold: FontRef<'static>,
}

impl Canvas {
    fn new(w: u32, h: u32, ground: [u8; 3]) -> Self {
        let [r, g, b] = ground;
        Canvas {
            img: RgbaImage::from_pixel(w, h, Rgba([r, g, b, 255])),
            regular: FontRef::try_from_slice(REGULAR).unwrap(),
            semibold: FontRef::try_from_slice(SEMIBOLD).unwrap(),
        }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 3]) {
        for py in y.max(0)..(y + h).min(self.img.height() as i32) {
            for px in x.max(0)..(x + w).min(self.img.width() as i32) {
                self.img
                    .put_pixel(px as u32, py as u32, Rgba([c[0], c[1], c[2], 255]));
            }
        }
    }

    /// Text with its top-left at (x, y), `size` pixels high.
    fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, c: [u8; 3], s: &str) {
        let font = if bold {
            self.semibold.clone()
        } else {
            self.regular.clone()
        };
        let scaled = font.as_scaled(PxScale::from(size));
        let mut pen = x;
        let base = y + scaled.ascent();
        let mut prev = None;
        for ch in s.chars() {
            let id = font.glyph_id(ch);
            if let Some(p) = prev {
                pen += scaled.kern(p, id);
            }
            let glyph = id.with_scale_and_position(size, point(pen, base));
            pen += scaled.h_advance(id);
            prev = Some(id);
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            let img = &mut self.img;
            outline.draw(|gx, gy, cov| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= img.width() as i32 || py >= img.height() as i32 {
                    return;
                }
                let d = img.get_pixel_mut(px as u32, py as u32);
                for i in 0..3 {
                    d.0[i] = (d.0[i] as f32 * (1.0 - cov) + c[i] as f32 * cov) as u8;
                }
            });
        }
    }
}

const PAPER: [u8; 3] = [246, 244, 240];
const INK: [u8; 3] = [40, 42, 48];
const MUTED: [u8; 3] = [112, 114, 122];
const CHROME: [u8; 3] = [226, 222, 216];

/// A made-up notes app window, as on somebody's screen, at (x, y).
fn notes_window(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32) {
    c.rect(x - 1, y - 1, w + 2, h + 2, [150, 146, 140]);
    c.rect(x, y, w, h, PAPER);
    c.rect(x, y, w, 34, CHROME);
    c.text(
        x as f32 + 14.0,
        y as f32 + 9.0,
        15.0,
        true,
        INK,
        "Trip planning",
    );
    let fx = x as f32 + 28.0;
    let mut fy = y as f32 + 58.0;
    c.text(fx, fy, 24.0, true, INK, "Lofoten, first week of June");
    fy += 42.0;
    for line in [
        "Ferry from Bodø to Moskenes on Monday morning, then the bus",
        "to Reine. Two nights in the red cabin by the harbour, and a day",
        "on Reinebringen if the weather holds.",
    ] {
        c.text(fx, fy, 16.0, false, INK, line);
        fy += 25.0;
    }
    fy += 16.0;
    c.text(fx, fy, 17.0, true, INK, "Booking");
    fy += 30.0;
    for line in [
        "Reference  RNB-48213-K",
        "Card  4929 1830 5521 7740",
        "Contact  ola.hansen@example.com",
    ] {
        c.text(fx, fy, 16.0, false, MUTED, line);
        fy += 25.0;
    }
    fy += 16.0;
    c.text(fx, fy, 17.0, true, INK, "Packing");
    fy += 30.0;
    for line in [
        "Rain jacket, wool layers, hiking boots",
        "Camera, the wide lens, spare batteries",
    ] {
        c.text(fx, fy, 16.0, false, INK, line);
        fy += 25.0;
    }
}

/// A gradient desktop with the notes window and a second window behind it.
fn desktop(w: u32, h: u32) -> (RgbaImage, Vec<WindowRect>) {
    let mut c = Canvas::new(w, h, [0, 0, 0]);
    for py in 0..h {
        for px in 0..w {
            let t = px as f32 / w as f32;
            let s = py as f32 / h as f32;
            let mix = |a: f32, b: f32, k: f32| (a + (b - a) * k) as u8;
            c.img.put_pixel(
                px,
                py,
                Rgba([
                    mix(52.0, 84.0, t),
                    mix(70.0, 62.0, s),
                    mix(92.0, 70.0, t),
                    255,
                ]),
            );
        }
    }
    // A palette tool behind, for the colour picker to land on.
    let (bx, by, bw, bh) = (w as i32 - 320, 70, 300, 330);
    c.rect(bx - 1, by - 1, bw + 2, bh + 2, [150, 146, 140]);
    c.rect(bx, by, bw, bh, PAPER);
    c.rect(bx, by, bw, 34, CHROME);
    c.text(
        bx as f32 + 14.0,
        by as f32 + 9.0,
        15.0,
        true,
        INK,
        "Swatches",
    );
    let swatches = [
        [214, 94, 60],
        [232, 170, 66],
        [92, 156, 108],
        [64, 128, 186],
        [126, 92, 170],
        [196, 82, 128],
    ];
    for (i, s) in swatches.iter().enumerate() {
        let col = (i % 3) as i32;
        let row = (i / 3) as i32;
        c.rect(bx + 24 + col * 88, by + 56 + row * 88, 76, 76, *s);
    }
    c.text(
        bx as f32 + 24.0,
        by as f32 + 240.0,
        15.0,
        false,
        MUTED,
        "Autumn palette",
    );
    notes_window(&mut c, 90, 60, 620, 560);
    let windows = vec![
        WindowRect {
            rect: DRect {
                x: 90.0,
                y: 60.0,
                w: 620.0,
                h: 560.0,
            },
            title: "Trip planning".into(),
        },
        WindowRect {
            rect: DRect {
                x: bx as f32,
                y: by as f32,
                w: bw as f32,
                h: bh as f32,
            },
            title: "Swatches".into(),
        },
    ];
    (c.img, windows)
}

const DESK: [f32; 2] = [1280.0, 720.0];

fn shot() -> (DesktopShot, Vec<WindowRect>) {
    let (image, windows) = desktop(DESK[0] as u32, DESK[1] as u32);
    let shot = DesktopShot {
        monitors: vec![MonitorShot {
            layout: DRect {
                x: 0.0,
                y: 0.0,
                w: DESK[0],
                h: DESK[1],
            },
            image,
            name: "Display 1".into(),
            scale: 1.0,
            refresh_hz: None,
        }],
    };
    (shot, windows)
}

struct Capture {
    session: Session,
    view: CaptureView,
    keys: EditorKeys,
}

fn capture_harness<'a>(session: Session) -> Harness<'a, Capture> {
    let state = Capture {
        session,
        view: CaptureView::new(),
        keys: EditorKeys::default(),
    };
    harness(DESK, state, |ui, s| {
        let p = palette();
        let surface = ui.max_rect();
        ui.scope_builder(UiBuilder::new().max_rect(surface), |ui| {
            ui.set_clip_rect(surface);
            s.view.monitor_ui(ui, &mut s.session, 0, &p, &s.keys);
        });
    })
}

fn drag(s: &mut Session, from: [f32; 2], to: [f32; 2]) {
    s.press(from, Mods::default());
    for k in 1..=8 {
        let t = k as f32 / 8.0;
        s.drag(
            [
                from[0] + (to[0] - from[0]) * t,
                from[1] + (to[1] - from[1]) * t,
            ],
            Mods::default(),
        );
    }
    s.release(to, Mods::default());
}

fn hover<S>(h: &mut Harness<'_, S>, at: [f32; 2]) {
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(pos2(at[0], at[1])));
    h.run_steps(6);
}

// --- the pictures ----------------------------------------------------------

fn settings(pane: SettingsPane, size: [f32; 2]) -> Harness<'static, (SettingsView, Config)> {
    let view = SettingsView {
        active_pane: pane,
        ..SettingsView::default()
    };
    harness(size, (view, Config::default()), |ui, (view, config)| {
        view.ui(ui, config, &palette(), Mode::Dark);
    })
}

fn window() {
    let mut h = settings(SettingsPane::Overview, WINDOW);
    save(&mut h, "window.png", None);
}

fn paste_plain() {
    let mut h = settings(SettingsPane::PastePlainText, WINDOW);
    // The pane alone, without the rail and the empty space under it.
    save(
        &mut h,
        "paste-plain.png",
        Some(crop(241.0, 0.0, 960.0, 280.0)),
    );
}

fn editor() {
    let (shot, windows) = shot();
    let mut s = Session::new(
        shot,
        windows,
        &ScreenshotConfig::default(),
        &VideoConfig::default(),
        ModeAvailability::ALL,
    );
    s.act(Action::SetTarget(windup_core::config::TargetKind::Area));
    drag(&mut s, [70.0, 100.0], [720.0, 470.0]);
    s.act(Action::SetTool(Tool::Rect));
    drag(&mut s, [108.0, 112.0], [400.0, 150.0]);
    s.act(Action::SetTool(Tool::Blur));
    drag(&mut s, [112.0, 300.0], [420.0, 354.0]);
    let mut h = capture_harness(s);
    hover(&mut h, [600.0, 500.0]);
    save(&mut h, "editor.png", Some(crop(56.0, 10.0, 948.0, 484.0)));
}

fn recording() {
    let (shot, windows) = shot();
    let mut s = Session::new(
        shot,
        windows,
        &ScreenshotConfig::default(),
        &VideoConfig::default(),
        ModeAvailability::ALL,
    );
    s.act(Action::SetMode(CaptureMode::Video));
    s.act(Action::SetTarget(windup_core::config::TargetKind::Area));
    drag(&mut s, [70.0, 100.0], [720.0, 470.0]);
    let mut h = capture_harness(s);
    hover(&mut h, [900.0, 600.0]);
    save(
        &mut h,
        "recording.png",
        Some(crop(56.0, 10.0, 948.0, 484.0)),
    );
}

fn colour_picker() {
    let (shot, _) = shot();
    let s = Session::pick_colour(shot, ColourFormat::default());
    let mut h = capture_harness(s);
    hover(&mut h, [1040.0, 170.0]);
    save(
        &mut h,
        "colour-picker.png",
        Some(crop(930.0, 54.0, 1280.0, 440.0)),
    );
}

/// A made-up dialog for one step, as a 200 % screen takes it: a title and
/// a few buttons. Returns the picture and the middle of button `click`.
fn step_picture(title: &str, buttons: &[&str], click: usize) -> (RgbaImage, [f32; 2]) {
    let (w, h) = (1280, 720);
    let mut c = Canvas::new(w, h, [58, 74, 96]);
    let (x, y, dw, dh) = (200, 90, 880, 540);
    c.rect(x - 2, y - 2, dw + 4, dh + 4, [150, 146, 140]);
    c.rect(x, y, dw, dh, PAPER);
    c.rect(x, y, dw, 60, CHROME);
    c.text(
        x as f32 + 24.0,
        y as f32 + 16.0,
        28.0,
        true,
        INK,
        "Photo export",
    );
    c.text(x as f32 + 48.0, y as f32 + 96.0, 48.0, true, INK, title);
    let mut at = [0.0, 0.0];
    for (i, b) in buttons.iter().enumerate() {
        let by = y + 200 + i as i32 * 104;
        c.rect(x + 48, by, 520, 80, CHROME);
        c.text(x as f32 + 76.0, by as f32 + 22.0, 32.0, false, INK, b);
        if i == click {
            at = [x as f32 + 360.0, by as f32 + 44.0];
        }
    }
    (c.img, at)
}

fn steps() {
    let pictures = [
        (
            step_picture(
                "Choose a size",
                &["Original", "Large, 2048 px", "Small, 1024 px"],
                1,
            ),
            "Choose Large, 2048 px.",
        ),
        (
            step_picture("Choose a format", &["JPEG", "PNG", "WebP"], 0),
            "Pick JPEG for the smallest files.",
        ),
        (
            step_picture("Ready to export", &["Export 24 photos", "Back"], 0),
            "Click Export 24 photos.",
        ),
    ];
    let style = MarkerStyle::default();
    let mut doc = StepsDoc {
        version: 1,
        started: "2026-12-08T10:15:00".into(),
        next: 1,
        steps: Vec::new(),
    };
    let mut images = Vec::new();
    for (i, ((img, at), caption)) in pictures.into_iter().enumerate() {
        let file = doc.next_file();
        doc.push(Step {
            file,
            cause: StepCause::Click(Button::Left),
            pointer: Some(at),
            scale: 2.0,
            monitor: "Display 1".into(),
            caption: caption.into(),
            at_ms: 4000 * i as u64,
        });
        images.push(img);
    }
    let thumbs: Vec<RgbaImage> = images
        .iter()
        .zip(&doc.steps)
        .enumerate()
        .map(|(i, (img, step))| thumbnail(img, step, i + 1, &style, metrics::REVIEW_THUMB_W as u32))
        .collect();
    let model = ReviewModel::new(doc, style, ExportFormat::default());
    struct Review {
        model: ReviewModel,
        view: ReviewView,
        thumbs: Vec<RgbaImage>,
        textures: Vec<Option<egui::TextureHandle>>,
    }
    let state = Review {
        model,
        view: ReviewView::new(),
        thumbs,
        textures: Vec::new(),
    };
    let mut h = harness([metrics::REVIEW_W, metrics::REVIEW_H], state, |ui, r| {
        if r.textures.is_empty() {
            r.textures = r
                .thumbs
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let size = [t.width() as usize, t.height() as usize];
                    Some(ui.ctx().load_texture(
                        format!("thumb-{i}"),
                        egui::ColorImage::from_rgba_unmultiplied(size, t.as_raw()),
                        egui::TextureOptions::LINEAR,
                    ))
                })
                .collect();
        }
        r.view
            .show(ui, &palette(), Mode::Dark, &r.model, &r.textures);
    });
    h.run_steps(4);
    save(&mut h, "steps.png", Some(crop(0.0, 0.0, 760.0, 532.0)));
}

#[test]
#[ignore]
fn shots() {
    window();
    paste_plain();
    editor();
    recording();
    colour_picker();
    steps();
}
