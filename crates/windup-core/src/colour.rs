//! A picked colour as text: the notations the Colour picker can copy, and
//! the conversions behind them.
//!
//! Everything starts from sRGB bytes as the screen showed them. Numbers are
//! rounded as people write them, so a notation other than hex and RGB may be
//! a level off when read back.

use serde::{Deserialize, Serialize};

/// How a picked colour is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColourFormat {
    #[default]
    Hex,
    Rgb,
    Hsl,
    Hsv,
    Cmyk,
    Oklch,
}

impl ColourFormat {
    pub const ALL: [ColourFormat; 6] = [
        ColourFormat::Hex,
        ColourFormat::Rgb,
        ColourFormat::Hsl,
        ColourFormat::Hsv,
        ColourFormat::Cmyk,
        ColourFormat::Oklch,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColourFormat::Hex => "Hex",
            ColourFormat::Rgb => "RGB",
            ColourFormat::Hsl => "HSL",
            ColourFormat::Hsv => "HSV",
            ColourFormat::Cmyk => "CMYK",
            ColourFormat::Oklch => "OKLCH",
        }
    }

    /// `rgb` in this notation: what is copied, and what the picker shows.
    pub fn text(self, rgb: [u8; 3]) -> String {
        let [r, g, b] = rgb;
        match self {
            ColourFormat::Hex => format!("#{r:02X}{g:02X}{b:02X}"),
            ColourFormat::Rgb => format!("rgb({r}, {g}, {b})"),
            ColourFormat::Hsl => {
                let (h, s, l) = hsl(rgb);
                format!("hsl({}, {}%, {}%)", degrees(h), percent(s), percent(l))
            }
            ColourFormat::Hsv => {
                let (h, s, v) = hsv(rgb);
                format!("hsv({}, {}%, {}%)", degrees(h), percent(s), percent(v))
            }
            ColourFormat::Cmyk => {
                let [c, m, y, k] = cmyk(rgb).map(percent);
                format!("cmyk({c}%, {m}%, {y}%, {k}%)")
            }
            ColourFormat::Oklch => {
                let (l, c, h) = oklch(rgb);
                let c = decimals(c, 3);
                // A grey has no hue, only rounding noise.
                let h = if c == "0" { 0.0 } else { h };
                // Rounded before the wrap: 359.96 is a whole turn, which is none.
                let h = ((h * 10.0).round() / 10.0).rem_euclid(360.0);
                format!("oklch({}% {c} {})", decimals(l * 100.0, 1), decimals(h, 1))
            }
        }
    }
}

fn percent(v: f64) -> u32 {
    (v * 100.0).round() as u32
}

/// Whole degrees in `0..360`: a hue that rounds to 360 is 0.
fn degrees(h: f64) -> u32 {
    h.round() as u32 % 360
}

/// `v` (never negative) with at most `places` decimals, no trailing zeros.
fn decimals(v: f64, places: usize) -> String {
    let s = format!("{v:.places$}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn unit(rgb: [u8; 3]) -> [f64; 3] {
    rgb.map(|c| f64::from(c) / 255.0)
}

/// The largest and smallest channel, and the hue in `0..360`; 0 for a grey.
fn hue(rgb: [u8; 3]) -> (f64, f64, f64) {
    let [r, g, b] = unit(rgb);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        (g - b) / d
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (max, min, (h * 60.0).rem_euclid(360.0))
}

/// Hue in degrees, saturation and lightness in `0..=1`.
pub fn hsl(rgb: [u8; 3]) -> (f64, f64, f64) {
    let (max, min, h) = hue(rgb);
    let l = (max + min) / 2.0;
    let s = if max == min {
        0.0
    } else {
        (max - min) / (1.0 - (2.0 * l - 1.0).abs())
    };
    (h, s, l)
}

/// Hue in degrees, saturation and value in `0..=1`.
pub fn hsv(rgb: [u8; 3]) -> (f64, f64, f64) {
    let (max, min, h) = hue(rgb);
    let s = if max == 0.0 { 0.0 } else { (max - min) / max };
    (h, s, max)
}

/// The plain conversion, each in `0..=1`: no ink or paper is known, so there
/// is no print profile in it.
pub fn cmyk(rgb: [u8; 3]) -> [f64; 4] {
    let [r, g, b] = unit(rgb);
    let max = r.max(g).max(b);
    if max == 0.0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let ink = |c: f64| (max - c) / max;
    [ink(r), ink(g), ink(b), 1.0 - max]
}

/// Lightness in `0..=1`, chroma, and hue in degrees (Ottosson's Oklab).
pub fn oklch(rgb: [u8; 3]) -> (f64, f64, f64) {
    let [r, g, b] = unit(rgb).map(|c| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let lightness = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
    (lightness, a.hypot(b), hue)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ColourFormat::*;

    #[test]
    fn a_colour_in_every_notation() {
        let c = [212, 43, 72];
        assert_eq!(Hex.text(c), "#D42B48");
        assert_eq!(Rgb.text(c), "rgb(212, 43, 72)");
        assert_eq!(Hsl.text(c), "hsl(350, 66%, 50%)");
        assert_eq!(Hsv.text(c), "hsv(350, 80%, 83%)");
        assert_eq!(Cmyk.text(c), "cmyk(0%, 80%, 66%, 17%)");
    }

    #[test]
    fn hex_keeps_its_leading_zeros() {
        assert_eq!(Hex.text([0, 10, 5]), "#000A05");
    }

    #[test]
    fn black_is_all_black_ink_and_no_nan() {
        let c = [0, 0, 0];
        assert_eq!(Cmyk.text(c), "cmyk(0%, 0%, 0%, 100%)");
        assert_eq!(Hsl.text(c), "hsl(0, 0%, 0%)");
        assert_eq!(Hsv.text(c), "hsv(0, 0%, 0%)");
        assert_eq!(Oklch.text(c), "oklch(0% 0 0)");
    }

    #[test]
    fn white_and_greys_have_no_hue() {
        let c = [255, 255, 255];
        assert_eq!(Cmyk.text(c), "cmyk(0%, 0%, 0%, 0%)");
        assert_eq!(Hsl.text(c), "hsl(0, 0%, 100%)");
        assert_eq!(Hsv.text(c), "hsv(0, 0%, 100%)");
        assert_eq!(Oklch.text(c), "oklch(100% 0 0)");
        for v in 0..=255u8 {
            let c = [v, v, v];
            assert!(Hsl.text(c).starts_with("hsl(0, 0%, "), "{v}");
            assert!(Hsv.text(c).starts_with("hsv(0, 0%, "), "{v}");
            assert!(Oklch.text(c).ends_with("% 0 0)"), "{v}: {}", Oklch.text(c));
        }
    }

    #[test]
    fn the_primaries() {
        assert_eq!(Hsl.text([0, 255, 0]), "hsl(120, 100%, 50%)");
        assert_eq!(Hsv.text([0, 0, 255]), "hsv(240, 100%, 100%)");
        assert_eq!(Cmyk.text([255, 255, 0]), "cmyk(0%, 0%, 100%, 0%)");
        // As CSS Color 4 gives them.
        assert_eq!(Oklch.text([255, 0, 0]), "oklch(62.8% 0.258 29.2)");
        assert_eq!(Oklch.text([0, 255, 0]), "oklch(86.6% 0.295 142.5)");
        assert_eq!(Oklch.text([0, 0, 255]), "oklch(45.2% 0.313 264.1)");
    }

    #[test]
    fn a_hue_that_rounds_to_a_whole_turn_is_none() {
        // 359.76 degrees.
        assert_eq!(Hsl.text([255, 0, 1]), "hsl(0, 100%, 50%)");
        assert_eq!(Hsv.text([255, 0, 1]), "hsv(0, 100%, 100%)");
        // Swept: no notation ever says 360, or anything not a number.
        for r in (0..=255u8).step_by(5) {
            for g in (0..=255u8).step_by(5) {
                for b in (0..=255u8).step_by(3) {
                    for f in [Hsl, Hsv, Cmyk, Oklch] {
                        let t = f.text([r, g, b]);
                        assert!(!t.contains("(360") && !t.contains(" 360"), "{t}");
                        assert!(!t.contains("NaN") && !t.contains('-'), "{t}");
                    }
                }
            }
        }
    }

    #[test]
    fn hex_is_the_default_and_every_format_has_a_name() {
        assert_eq!(ColourFormat::default(), Hex);
        let names: std::collections::HashSet<_> =
            ColourFormat::ALL.iter().map(|f| f.label()).collect();
        assert_eq!(names.len(), ColourFormat::ALL.len());
    }
}
