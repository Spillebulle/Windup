//! Updates in the settings window: the question asked once, the strip that
//! offers a new version on every pane, and the section in General.

use super::SettingsAction;
use crate::theme::{Palette, metrics, text};
use crate::widgets::{button, eyebrow, row, toggle};
use egui::{Align, Layout, RichText, Stroke, Ui, vec2};
use windup_core::Config;
use windup_core::update::UpdateState;

/// What checking sends, said wherever it is switched on.
const WHAT_IT_DOES: &str =
    "Windup asks GitHub for the newest version a few times a day. It sends nothing about you.";

#[derive(Clone, Debug, Default)]
pub struct UpdateFacts {
    pub state: UpdateState,
    /// Whether the installer put this copy here, so it can replace it.
    pub installed: bool,
    /// "Later" was chosen; the strip stays away until Windup starts again.
    pub later: bool,
}

/// What can be done about the state, as a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Offer {
    Check,
    Install,
    Cancel,
    /// The release has nothing this copy can install itself from.
    Page,
    Nothing,
}

fn offer(facts: &UpdateFacts) -> Offer {
    match &facts.state {
        UpdateState::Checking | UpdateState::Ready(_) | UpdateState::Installing(_) => {
            Offer::Nothing
        }
        UpdateState::Downloading { .. } => Offer::Cancel,
        state => match state.release() {
            None => Offer::Check,
            Some(r) if facts.installed && r.setup.is_some() => Offer::Install,
            Some(_) => Offer::Page,
        },
    }
}

fn offer_button(ui: &mut Ui, p: &Palette, facts: &UpdateFacts) -> Option<SettingsAction> {
    let (label, emphasis, action) = match offer(facts) {
        Offer::Nothing => return None,
        Offer::Check => ("Check now", false, SettingsAction::CheckForUpdate),
        Offer::Install => ("Update now", true, SettingsAction::InstallUpdate),
        Offer::Cancel => ("Cancel", false, SettingsAction::CancelUpdate),
        Offer::Page => {
            if button(ui, p, "Open download page", true).clicked() {
                open_page(ui, facts);
            }
            return None;
        }
    };
    button(ui, p, label, emphasis).clicked().then_some(action)
}

fn open_page(ui: &Ui, facts: &UpdateFacts) {
    if let Some(r) = facts.state.release() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(&r.page));
    }
}

/// The strip above the page: the question until it is answered, then a new
/// version while there is one.
pub fn banner(
    ui: &mut Ui,
    config: &mut Config,
    p: &Palette,
    facts: &mut UpdateFacts,
) -> Option<SettingsAction> {
    let mut action = None;
    if config.updates.check.is_none() {
        strip(ui, p, "Check for updates?", WHAT_IT_DOES, |ui| {
            let yes = button(ui, p, "Check for updates", true).clicked();
            let no = button(ui, p, "No thanks", false).clicked();
            if yes || no {
                config.updates.check = Some(yes);
                config.save();
            }
        });
    } else if facts.state.release().is_some() && (!facts.later || facts.state.busy()) {
        let title = if facts.state.busy() {
            "Updating"
        } else {
            "Update available"
        };
        let line = facts.state.line().unwrap_or_default();
        let busy = facts.state.busy();
        let mut later = false;
        strip(ui, p, title, &line, |ui| {
            action = offer_button(ui, p, facts);
            if !busy {
                if offer(facts) == Offer::Install && button(ui, p, "What's new", false).clicked() {
                    open_page(ui, facts);
                }
                later = button(ui, p, "Later", false).clicked();
            }
        });
        facts.later |= later;
    }
    action
}

/// The section at the end of General.
pub fn section(
    ui: &mut Ui,
    config: &mut Config,
    p: &Palette,
    facts: &UpdateFacts,
) -> Option<SettingsAction> {
    let mut action = None;
    ui.add_space(metrics::S4);
    eyebrow(ui, *p, "UPDATES");
    row(ui, *p, "Check for updates", Some(WHAT_IT_DOES), |ui| {
        let mut on = config.updates.check == Some(true);
        if toggle(ui, *p, &mut on) {
            config.updates.check = Some(on);
            config.save();
        }
    });
    ui.add_space(metrics::S2);
    let version = format!("Windup {}", env!("CARGO_PKG_VERSION"));
    let line = facts.state.line();
    row(ui, *p, &version, line.as_deref(), |ui| {
        action = offer_button(ui, p, facts);
    });
    action
}

fn strip(ui: &mut Ui, p: &Palette, title: &str, line: &str, buttons: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .outer_margin(egui::Margin::symmetric(
            (metrics::PAD_PANEL * 2.0) as i8,
            metrics::S3 as i8,
        ))
        .inner_margin(metrics::PAD_PANEL)
        .fill(p.control)
        .corner_radius(metrics::RADIUS_CARD)
        .stroke(Stroke::new(metrics::HAIRLINE, p.line))
        .show(ui, |ui| {
            // The buttons take their room first, so a long line wraps beside
            // them instead of running under them.
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), metrics::ROW),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = metrics::S2;
                    buttons(ui);
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.label(
                            RichText::new(title)
                                .font(crate::theme::strong(text::CONTROL))
                                .color(p.text_strong),
                        );
                        ui.label(RichText::new(line).size(text::SMALL).color(p.text_muted));
                    });
                },
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use windup_core::update::{Asset, Release, Version};

    fn facts(installed: bool, setup: bool) -> UpdateFacts {
        UpdateFacts {
            state: UpdateState::Available(Release {
                version: Version::parse("9.0.0").unwrap(),
                page: "https://example.com".into(),
                setup: setup.then(|| Asset {
                    name: "x".into(),
                    size: 1,
                    url: "https://example.com/x".into(),
                }),
            }),
            installed,
            later: false,
        }
    }

    #[test]
    fn only_an_installed_copy_with_a_setup_file_is_offered_the_install() {
        assert_eq!(offer(&facts(true, true)), Offer::Install);
        assert_eq!(offer(&facts(false, true)), Offer::Page);
        assert_eq!(offer(&facts(true, false)), Offer::Page);
        assert_eq!(offer(&UpdateFacts::default()), Offer::Check);
    }

    #[test]
    fn a_failed_download_can_be_tried_again_and_a_failed_check_checked_again() {
        let mut f = facts(true, true);
        let release = f.state.release().cloned();
        f.state = UpdateState::Failed {
            why: "x".into(),
            release,
        };
        assert_eq!(offer(&f), Offer::Install);
        f.state = UpdateState::Failed {
            why: "x".into(),
            release: None,
        };
        assert_eq!(offer(&f), Offer::Check);
    }
}
