//! The card in the settings window for games that have their own clip length or quality.

use crate::icons::Icon;
use crate::parts;
use crate::settings::{GameSettings, QualityPreset};
use eframe::egui::{ComboBox, Response, Role, Ui, WidgetInfo};

/// The lengths to choose from, in seconds.
const LENGTHS: [(u32, &str); 5] = [
    (15, "15 seconds"),
    (30, "30 seconds"),
    (60, "1 minute"),
    (120, "2 minutes"),
    (300, "5 minutes"),
];
const QUALITIES: [(Option<QualityPreset>, &str); 5] = [
    (None, NORMAL_QUALITY),
    (Some(QualityPreset::Low), "Low quality"),
    (Some(QualityPreset::Standard), "Standard quality"),
    (Some(QualityPreset::High), "High quality"),
    (Some(QualityPreset::Custom), "Custom quality"),
];
const NORMAL_LENGTH: &str = "Normal length";
const NORMAL_QUALITY: &str = "Normal quality";

/// How wide the lists for the length and the quality are.
const LIST: f32 = 150.0;
/// The space between two things next to each other.
const GAP: f32 = 8.0;

/// Draws the card. `games` are the names of all games Hermium knows, also your own.
pub fn show(ui: &mut Ui, per_game: &mut Vec<GameSettings>, games: &[String], on: bool) {
    let off = "Turn on \"Record only while a game is open\" to use this";
    parts::card(ui, |ui| {
        let mut remove = None;
        for (at, own) in per_game.iter_mut().enumerate() {
            let known = games.iter().any(|game| own.is_for(game));
            // It stays in the list, or saving would lose it without a word.
            let about = if known {
                ""
            } else {
                "Hermium doesn't know this game. Is the name right?"
            };
            let name = own.game.clone();
            let cross = ui.spacing().interact_size.y;
            let width = 2.0 * (LIST + GAP) + cross;
            parts::row(ui, &name, about, width, |ui| {
                parts::left_to_right(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    let lists = ui.add_enabled_ui(on, |ui| {
                        ui.horizontal(|ui| {
                            length(ui, &name, &mut own.clip_seconds);
                            quality(ui, &name, &mut own.quality_preset);
                        })
                    });
                    if parts::icon_button(ui, Icon::Cross, "Remove this game").clicked() {
                        remove = Some(at);
                    }
                    lists.response.on_disabled_hover_text(off)
                })
            });
        }
        if let Some(at) = remove {
            per_game.remove(at);
        }

        let about = "With a length or quality of its own.";
        parts::row(ui, "Add a game", about, 2.0 * LIST + GAP, |ui| {
            let list = ui.add_enabled_ui(on, |ui| {
                let list = ComboBox::from_id_salt("add a game").width(2.0 * LIST + GAP);
                list.selected_text("Choose a game...")
                    .show_ui(ui, |ui| {
                        let new = |game: &&String| !per_game.iter().any(|own| own.is_for(game));
                        let chosen = games.iter().filter(new).fold(None, |chosen, game| {
                            let clicked = ui.selectable_label(false, game).clicked();
                            chosen.or(clicked.then_some(game))
                        });
                        if let Some(game) = chosen {
                            per_game.push(GameSettings {
                                game: game.clone(),
                                clip_seconds: None,
                                quality_preset: None,
                            });
                        }
                    })
                    .response
            });
            list.inner.on_disabled_hover_text(off)
        });
    });
}

/// The list for the clip length of a game.
fn length(ui: &mut Ui, game: &str, seconds: &mut Option<u32>) {
    let name = |seconds: Option<u32>| match seconds {
        None => NORMAL_LENGTH.to_string(),
        Some(seconds) => {
            let known = LENGTHS.iter().find(|(length, _)| *length == seconds);
            // Any other length can be in settings.json.
            known.map_or_else(
                || format!("{seconds} seconds"),
                |(_, name)| name.to_string(),
            )
        }
    };
    let list = ComboBox::from_id_salt((game, "length"))
        .width(LIST)
        .selected_text(name(*seconds))
        .show_ui(ui, |ui| {
            let usual = LENGTHS.map(|(length, _)| Some(length));
            let special = Some(*seconds).filter(|now| now.is_some() && !usual.contains(now));
            for option in [None].into_iter().chain(usual).chain(special) {
                ui.selectable_value(seconds, option, name(option));
            }
        });
    describe(&list.response, &format!("Clip length for {game}"));
}

/// The list for the quality of a game.
fn quality(ui: &mut Ui, game: &str, quality: &mut Option<QualityPreset>) {
    let now = QUALITIES.iter().find(|(option, _)| option == quality);
    let list = ComboBox::from_id_salt((game, "quality"))
        .width(LIST)
        .selected_text(now.map_or("", |(_, name)| name))
        .show_ui(ui, |ui| {
            for (option, name) in QUALITIES {
                ui.selectable_value(quality, option, name);
            }
        });
    describe(&list.response, &format!("Quality for {game}"));
}

/// Tells a screen reader what a list is for.
fn describe(list: &Response, name: &str) {
    list.widget_info(|| WidgetInfo::labeled(Role::ComboBox, list.enabled(), name));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_reader_can_tell_the_lists_apart() {
        let window = eframe::egui::Context::default();
        window.enable_accesskit();
        let mut output = window.run_ui(eframe::egui::RawInput::default(), |ui| {
            length(ui, "Aimlabs", &mut Some(60));
            quality(ui, "Aimlabs", &mut None);
        });
        output.textures_delta.clear();
        let nodes = output.platform_output.accesskit_update.unwrap().nodes;
        let named = |name| {
            let node = nodes.iter().find(|(_, node)| node.label() == Some(name));
            node.and_then(|(_, node)| node.value()).unwrap()
        };
        assert_eq!(named("Clip length for Aimlabs"), "1 minute");
        assert_eq!(named("Quality for Aimlabs"), QUALITIES[0].1);
    }
}
