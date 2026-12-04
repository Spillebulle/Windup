//! Colour picker settings: its shortcut and what a picked colour is copied as.

use super::HotkeyHint;
use super::capture_cfg::shortcut_row;
use crate::theme::{Mode, Palette, metrics, text};
use crate::widgets::{dropdown, eyebrow, row, toggle};
use egui::{RichText, Ui};
use windup_core::Config;
use windup_core::colour::ColourFormat;
use windup_core::tool::ToolId;

/// The colour the examples are written in.
const EXAMPLE: [u8; 3] = [212, 43, 72];

/// The list's entries: each notation's name and an example of it.
fn entries() -> Vec<String> {
    ColourFormat::ALL
        .iter()
        .map(|f| format!("{}  {}", f.label(), f.text(EXAMPLE)))
        .collect()
}

/// What the row says under its label about the notation chosen.
fn format_note(format: ColourFormat) -> String {
    format!("A click copies the colour like {}.", format.text(EXAMPLE))
}

/// The line under the row, for a notation that promises less than it seems.
fn caveat(format: ColourFormat) -> Option<&'static str> {
    (format == ColourFormat::Cmyk).then_some(
        "CMYK is a plain conversion without a print profile, so a printer may want other figures.",
    )
}

pub fn render(ui: &mut Ui, config: &mut Config, p: &Palette, mode: Mode, hint: HotkeyHint) {
    eyebrow(ui, *p, "TOOL STATUS");

    row(
        ui,
        *p,
        "Enable Colour picker",
        Some("Magnify the screen at the pointer and copy the colour you click."),
        |ui| {
            let mut enabled = config.colour_picker.enabled;
            if toggle(ui, *p, &mut enabled) {
                config.colour_picker.enabled = enabled;
                config.save();
            }
        },
    );

    ui.add_space(metrics::S4);

    eyebrow(ui, *p, "SHORTCUT");

    let mut shortcut = config.colour_picker.shortcut.clone();
    if shortcut_row(
        ui,
        config,
        p,
        ToolId::ColourPicker,
        "Colour picker shortcut",
        "Global shortcut that opens the colour picker. Esc closes it.",
        &mut shortcut,
    ) {
        config.colour_picker.shortcut = shortcut;
        config.save();
    }
    let note = match hint {
        HotkeyHint::None => None,
        HotkeyHint::Command => {
            Some("Bind windup --pick-colour in your desktop's keyboard settings.")
        }
        HotkeyHint::Cosmic => {
            Some("On COSMIC, change it in COSMIC Settings, Keyboard, Custom shortcuts too.")
        }
    };
    if let Some(note) = note {
        ui.label(RichText::new(note).size(text::SMALL).color(p.text_dim));
    }

    ui.add_space(metrics::S4);

    eyebrow(ui, *p, "COPYING");

    let format = config.colour_picker.format;
    row(ui, *p, "Copy as", Some(&format_note(format)), |ui| {
        let current = ColourFormat::ALL.iter().position(|f| *f == format);
        if let Some(i) = dropdown(
            ui,
            p,
            mode,
            "colour_picker_format",
            &entries(),
            current,
            format.label(),
        ) {
            config.colour_picker.format = ColourFormat::ALL[i];
            config.save();
        }
    });
    if let Some(line) = caveat(format) {
        ui.label(RichText::new(line).size(text::SMALL).color(p.text_dim));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_notation_is_offered_with_an_example() {
        let e = entries();
        assert_eq!(e.len(), ColourFormat::ALL.len());
        assert_eq!(e[0], "Hex  #D42B48");
        assert!(e.contains(&"CMYK  cmyk(0%, 80%, 66%, 17%)".to_owned()));
    }

    #[test]
    fn only_cmyk_says_it_has_no_print_profile() {
        for f in ColourFormat::ALL {
            assert!(format_note(f).contains(&f.text(EXAMPLE)));
            assert_eq!(caveat(f).is_some(), f == ColourFormat::Cmyk);
        }
    }
}
