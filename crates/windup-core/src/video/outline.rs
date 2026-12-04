//! The outline that stays round the recorded area while it is recorded: thin
//! strips just outside it, so it can never be in the recording. Each host puts
//! one small click-through window per strip.

use crate::capture::geometry::DRect;

/// The outline's measures in desktop units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measures {
    /// Kept clear between the area and the line. Never zero: at a fractional
    /// scale the compositor rounds both edges to whole pixels.
    pub gap: u32,
    pub width: u32,
    /// Length of a dash, and of the darker or lighter one after it.
    pub dash: u32,
}

impl Measures {
    /// For a monitor with `scale` desktop units to a screen point.
    pub fn at(scale: f32) -> Self {
        let s = if scale.is_finite() {
            scale.max(1.0)
        } else {
            1.0
        };
        Self {
            gap: s.ceil() as u32,
            width: (2.0 * s).round() as u32,
            dash: (4.0 * s).round() as u32,
        }
    }
}

/// The strips round `area`, in whole desktop units, each wholly on one
/// monitor. A side with no room between the area and the monitor's edge has
/// none, so an area that is a whole monitor has no outline; and nothing is
/// put on a monitor the area is not on.
pub fn strips(area: DRect, monitors: &[DRect], m: Measures) -> Vec<DRect> {
    let (gap, width) = (m.gap as f32, m.width as f32);
    let (l, t) = (area.x.floor() - gap, area.y.floor() - gap);
    let (r, b) = (area.right().ceil() + gap, area.bottom().ceil() + gap);
    let side = |x: f32, y: f32, w: f32, h: f32| DRect { x, y, w, h };
    let sides = [
        side(l - width, t - width, r - l + 2.0 * width, width),
        side(l - width, b, r - l + 2.0 * width, width),
        side(l - width, t, width, b - t),
        side(r, t, width, b - t),
    ];
    monitors
        .iter()
        .filter(|mon| mon.intersect(&area).is_some())
        .flat_map(|mon| sides.iter().filter_map(|s| s.intersect(mon)))
        .filter(|s| s.w >= 1.0 && s.h >= 1.0)
        .collect()
}

/// A strip's pixels, opaque BGRA from the top-left: dashes of `accent` with
/// `under` between them, so one of the two reads on whatever is behind. The
/// dashes are counted from the desktop's origin, so they carry on from one
/// strip to the next.
pub fn pixels(strip: DRect, dash: u32, accent: [u8; 3], under: [u8; 3]) -> Vec<u8> {
    let dash = dash.max(1) as i64;
    let (x0, y0) = (strip.x as i64, strip.y as i64);
    let (w, h) = (strip.w as i64, strip.h as i64);
    let mut out = Vec::with_capacity((w * h * 4).max(0) as usize);
    for y in 0..h {
        for x in 0..w {
            let along = if w >= h { x0 + x } else { y0 + y };
            let [r, g, b] = if along.div_euclid(dash) % 2 == 0 {
                accent
            } else {
                under
            };
            out.extend_from_slice(&[b, g, r, 255]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> DRect {
        DRect { x, y, w, h }
    }
    const M: DRect = DRect {
        x: 0.0,
        y: 0.0,
        w: 1920.0,
        h: 1080.0,
    };

    #[test]
    fn four_strips_go_round_an_area_and_never_into_it() {
        // A fractional area, as a fractional scale gives.
        for area in [r(100.0, 50.0, 400.0, 300.0), r(100.4, 50.6, 399.2, 300.3)] {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let m = Measures::at(scale);
                let s = strips(area, &[M], m);
                assert_eq!(s.len(), 4);
                let clear = r(
                    area.x - m.gap as f32,
                    area.y - m.gap as f32,
                    area.w + 2.0 * m.gap as f32,
                    area.h + 2.0 * m.gap as f32,
                );
                for strip in &s {
                    assert_eq!(strip.intersect(&clear), None, "{strip:?}");
                    assert_eq!(strip.x.fract() + strip.y.fract(), 0.0);
                    assert_eq!(strip.w.fract() + strip.h.fract(), 0.0);
                }
                for (i, a) in s.iter().enumerate() {
                    for b in &s[i + 1..] {
                        assert_eq!(a.intersect(b), None, "the corners are drawn once");
                    }
                }
            }
        }
    }

    #[test]
    fn a_side_at_the_monitors_edge_has_no_strip() {
        let left_half = r(0.0, 0.0, 960.0, 1080.0);
        let s = strips(left_half, &[M], Measures::at(1.0));
        assert_eq!(s, vec![r(961.0, 0.0, 2.0, 1080.0)]);
        assert!(strips(M, &[M], Measures::at(1.0)).is_empty());
    }

    #[test]
    fn nothing_goes_on_a_monitor_the_area_is_not_on() {
        let right = r(1920.0, 0.0, 1920.0, 1080.0);
        assert!(strips(M, &[M, right], Measures::at(1.0)).is_empty());
        // Across both: each strip is cut where the monitors meet.
        let s = strips(
            r(1800.0, 100.0, 240.0, 200.0),
            &[M, right],
            Measures::at(1.0),
        );
        assert_eq!(s.len(), 6);
        for strip in s {
            assert!(
                [M, right]
                    .iter()
                    .any(|m| m.intersect(&strip) == Some(strip))
            );
        }
    }

    #[test]
    fn the_dashes_alternate_along_the_strip_in_bgra() {
        let (accent, under) = ([1, 2, 3], [9, 9, 9]);
        let across = pixels(r(-2.0, 7.0, 8.0, 2.0), 2, accent, under);
        assert_eq!(across.len(), 8 * 2 * 4);
        let px = |i: usize| &across[i * 4..i * 4 + 4];
        assert_eq!(px(0), [9, 9, 9, 255], "a monitor left of the origin");
        assert_eq!(px(2), [3, 2, 1, 255]);
        assert_eq!(px(4), [9, 9, 9, 255]);
        assert_eq!(px(8), px(0), "every row is the same");
        let down = pixels(r(0.0, 0.0, 2.0, 8.0), 2, accent, under);
        assert_eq!(down[0..8], [3, 2, 1, 255, 3, 2, 1, 255]);
        assert_eq!(down[2 * 2 * 4..2 * 2 * 4 + 4], [9, 9, 9, 255]);
    }
}
