//! The page with all hotkeys in the settings window.

use crate::hotkey::Hotkey;
use crate::icons::Icon;
use crate::parts;
use crate::settings::{ExtraHotkey, Settings};
use eframe::egui::{DragValue, RichText, Ui};

/// How wide the field for a hotkey is.
const FIELD: f32 = 180.0;
/// How wide the number of seconds of an extra clip hotkey is.
const SECONDS: f32 = 112.0;
/// The space between two things next to each other.
const GAP: f32 = 8.0;
/// Why a hotkey for games is gray.
const NO_GAMES: &str = "Turn on \"Record only while a game is open\" to use this";

/// Why the hotkey for the microphone is gray.
const NO_MICROPHONE: &str = "Choose a microphone first, under Sound.";

const SAVE: &str = "Save a clip";
const ANOTHER: &str = "Save another length";
const COPY: &str = "Copy the last clip for Discord";
const SCREENSHOT: &str = "Take a screenshot";
const SWITCH: &str = "Record the game in front";
const PAUSE: &str = "Pause Hermium";
const MICROPHONE: &str = "Turn your microphone off and on";
const LONG: &str = "Start or stop a long recording";
const BOOKMARK: &str = "Set a bookmark";

pub fn show(ui: &mut Ui, settings: &mut Settings) {
    let keys = keys(settings);
    let extras = settings.extra_hotkeys.len();
    let about = |at: usize, text: &str| About {
        text: text.to_string(),
        warning: warning(&keys, at),
        hint: hint(&keys[at].text),
    };

    parts::header(ui, "Clips");
    parts::card(ui, |ui| {
        let text = format!("Saves the last {} seconds.", settings.clip_seconds);
        KeyRow::new(SAVE, about(0, &text)).show(ui, &mut settings.hotkey);

        // One row per extra clip hotkey, each with its own length.
        let mut remove = None;
        for (at, extra) in settings.extra_hotkeys.iter_mut().enumerate() {
            let text = format!("Saves the last {} seconds.", extra.seconds);
            let row = KeyRow {
                seconds: Some(&mut extra.seconds),
                remove: Some("Remove this hotkey"),
                ..KeyRow::new(ANOTHER, about(at + 1, &text))
            };
            if row.show(ui, &mut extra.hotkey) {
                remove = Some(at);
            }
        }
        if let Some(at) = remove {
            settings.extra_hotkeys.remove(at);
        }
        let text = "Shrinks it first if it is too big. Then press Ctrl+V in a chat.";
        KeyRow::optional(COPY, about(extras + 1, text)).show(ui, &mut settings.copy_hotkey);
        let text = "NVIDIA's overlay uses Alt+F9 and Alt+F10.";
        if parts::button_row(ui, "More clip hotkeys", text, 150.0, "Add a clip hotkey") {
            settings.extra_hotkeys.push(ExtraHotkey {
                hotkey: String::new(),
                seconds: 15,
            });
        }
    });

    parts::header(ui, "While you play");
    parts::card(ui, |ui| {
        let text = "Saves a picture next to your clips.";
        KeyRow::optional(SCREENSHOT, about(extras + 2, text))
            .show(ui, &mut settings.screenshot_hotkey);
        let text = "For when two games are open. Without it, Hermium waits until a game is in \
                    front for 20 seconds.";
        KeyRow {
            off_because: (!settings.game_detection).then_some(NO_GAMES),
            ..KeyRow::optional(SWITCH, about(extras + 3, text))
        }
        .show(ui, &mut settings.switch_hotkey);
        let text = "Press it again to go on. A long recording ends when you pause.";
        KeyRow::optional(PAUSE, about(extras + 4, text)).show(ui, &mut settings.pause_hotkey);
        let off = settings.microphone.is_empty().then_some(NO_MICROPHONE);
        let text = "Only for your clips. In Discord and in the game, your friends still hear you.";
        let text = off.unwrap_or(text);
        KeyRow {
            off_because: off,
            ..KeyRow::optional(MICROPHONE, about(extras + 5, text))
        }
        .show(ui, &mut settings.microphone_hotkey);
    });

    parts::header(ui, "Long recordings");
    parts::card(ui, |ui| {
        let text = "For a whole match. You can still save clips in between.";
        KeyRow::optional(LONG, about(extras + 6, text)).show(ui, &mut settings.record_hotkey);
        let text = "Marks a moment in a long recording, so you can jump to it later.";
        KeyRow::optional(BOOKMARK, about(extras + 7, text)).show(ui, &mut settings.bookmark_hotkey);
    });
}

/// Why these hotkeys can't be saved, if there is something wrong with one of them.
pub fn problem(settings: &Settings) -> Option<String> {
    let keys = keys(settings);
    let first = (0..keys.len()).find_map(|at| Some((at, warning(&keys, at)?)));
    first.map(|(at, warning)| format!("Hotkeys, \"{}\": {warning}", keys[at].name))
}

/// One hotkey of the settings.
struct Key {
    name: &'static str,
    text: String,
    /// Whether it can be empty, which turns it off.
    optional: bool,
}

/// All hotkeys, in the order of the page.
fn keys(settings: &Settings) -> Vec<Key> {
    let needed = |name, text: &String| Key {
        name,
        text: text.clone(),
        optional: false,
    };
    let optional = |name, text: &String| Key {
        optional: true,
        ..needed(name, text)
    };
    let extras = settings.extra_hotkeys.iter();
    let mut keys = vec![needed(SAVE, &settings.hotkey)];
    keys.extend(extras.map(|extra| needed(ANOTHER, &extra.hotkey)));
    keys.extend([
        optional(COPY, &settings.copy_hotkey),
        optional(SCREENSHOT, &settings.screenshot_hotkey),
        optional(SWITCH, &settings.switch_hotkey),
        optional(PAUSE, &settings.pause_hotkey),
        optional(MICROPHONE, &settings.microphone_hotkey),
        optional(LONG, &settings.record_hotkey),
        optional(BOOKMARK, &settings.bookmark_hotkey),
    ]);
    keys
}

/// What is wrong with hotkey number `at`. Every key can do only one thing.
fn warning(keys: &[Key], at: usize) -> Option<String> {
    let key = &keys[at];
    if key.text.is_empty() {
        return (!key.optional).then(|| "It needs a key, like Alt+F8.".to_string());
    }
    let Ok(hotkey) = Hotkey::parse(&key.text) else {
        let text = "Hermium doesn't know this key. Use one like Alt+F8, Ctrl+Shift+S or Mouse4.";
        return Some(text.to_string());
    };
    let same = |other: &Key| Hotkey::parse(&other.text).is_ok_and(|other| other == hotkey);
    let other = keys.iter().enumerate().find(|(i, k)| *i != at && same(k));
    other.map(|(_, other)| format!("\"{}\" has this key too.", other.name))
}

/// What to say about a key that works, but isn't the best one.
fn hint(hotkey: &str) -> Option<String> {
    let parsed = Hotkey::parse(hotkey).ok()?;
    let key = hotkey.trim();
    let nvidia = ["Alt+F9", "Alt+F10"].map(Hotkey::parse);
    if nvidia.into_iter().flatten().any(|taken| taken == parsed) {
        return Some(format!(
            "NVIDIA's overlay uses {key} too. Better pick another key."
        ));
    }
    // Windows gives it only to Hermium then.
    let stops_typing = parsed.stops_typing();
    stops_typing
        .then(|| format!("You can't type {key} anywhere while Hermium runs. Add Ctrl or Alt."))
}

/// The line under the name of a hotkey. Only the first one that is there shows.
struct About {
    warning: Option<String>,
    hint: Option<String>,
    text: String,
}

/// A row with a field for a hotkey.
struct KeyRow<'a> {
    name: &'a str,
    about: About,
    /// For an extra clip hotkey: how many seconds it saves.
    seconds: Option<&'a mut u32>,
    /// What the button with the cross does, if there is one.
    remove: Option<&'a str>,
    /// Whether the hotkey can be empty.
    optional: bool,
    /// Why you can't change it now.
    off_because: Option<&'a str>,
}

impl<'a> KeyRow<'a> {
    fn new(name: &'a str, about: About) -> KeyRow<'a> {
        KeyRow {
            name,
            about,
            seconds: None,
            remove: None,
            optional: false,
            off_because: None,
        }
    }

    /// A hotkey you can turn off.
    fn optional(name: &'a str, about: About) -> KeyRow<'a> {
        KeyRow {
            optional: true,
            ..KeyRow::new(name, about)
        }
    }

    /// Draws the row. `true` if someone wants to remove an extra clip hotkey.
    fn show(self, ui: &mut Ui, keys: &mut String) -> bool {
        let about = match (self.about.warning, self.about.hint) {
            (Some(warning), _) => RichText::new(warning).color(ui.visuals().error_fg_color),
            (None, Some(hint)) => RichText::new(hint),
            (None, None) => RichText::new(self.about.text),
        };
        let cross = ui.spacing().interact_size.y;
        let mut width = FIELD + GAP + cross;
        if self.seconds.is_some() {
            width += SECONDS + GAP;
        }
        let enabled = self.off_because.is_none();
        let mut removed = false;
        parts::row(ui, self.name, about, width, |ui| {
            parts::left_to_right(ui, |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                if let Some(seconds) = self.seconds {
                    let number = DragValue::new(seconds).range(1..=3600).suffix(" seconds");
                    ui.add_sized([SECONDS, cross], number);
                }
                let hint = if self.optional { "Off" } else { "" };
                let field = parts::field(keys, FIELD).hint_text(hint);
                let field = ui.add_enabled(enabled, field);
                // Also while the row is gray, or no other hotkey could have this key.
                let can_turn_off = self.optional && !keys.is_empty();
                let turn_off = can_turn_off.then_some("Turn off this hotkey");
                if let Some(name) = self.remove.or(turn_off) {
                    if parts::icon_button(ui, Icon::Cross, name).clicked() {
                        keys.clear();
                        removed = true;
                    }
                } else {
                    ui.add_space(cross); // so all fields are below each other
                }
                field.on_disabled_hover_text(self.off_because.unwrap_or_default())
            })
        });
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_that_are_not_the_best_get_a_hint() {
        let hint = |key| hint(key).unwrap_or_default();
        assert!(hint("alt + f9").contains("NVIDIA"));
        assert!(hint("Alt+F10").contains("NVIDIA"));
        assert!(hint("S").contains("You can't type S"));
        for fine in ["Alt+F8", "F9", "Mouse4", "", "nonsense"] {
            assert_eq!(hint(fine), "", "{fine}");
        }
    }

    #[test]
    fn a_hotkey_that_does_two_things_is_found() {
        let mut settings = Settings::default();
        assert_eq!(problem(&settings), None);

        settings.pause_hotkey = "alt + f8".to_string(); // the same as Alt+F8
        settings.hotkey = "Alt+F8".to_string();
        let found = problem(&settings).unwrap();
        assert_eq!(
            found,
            "Hotkeys, \"Save a clip\": \"Pause Hermium\" has this key too."
        );
        let keys = keys(&settings);
        let pause = keys.iter().position(|key| key.name == PAUSE).unwrap();
        assert_eq!(
            warning(&keys, pause).unwrap(),
            "\"Save a clip\" has this key too."
        );
    }

    #[test]
    fn only_some_hotkeys_can_be_empty() {
        let mut settings = Settings {
            screenshot_hotkey: String::new(),
            ..Settings::default()
        };
        assert_eq!(problem(&settings), None);
        settings.extra_hotkeys.push(ExtraHotkey {
            hotkey: String::new(),
            seconds: 15,
        });
        assert!(problem(&settings).unwrap().contains("needs a key"));
        settings.extra_hotkeys[0].hotkey = "Alt+".to_string();
        assert!(
            problem(&settings)
                .unwrap()
                .contains("doesn't know this key")
        );
    }

    #[test]
    fn what_the_page_accepts_can_be_saved() {
        // The page must find everything that `Settings` doesn't accept, or Save gives an error.
        for key in [
            "", " ", "Alt+F6", "F6", "Alt+F8", "Alt+", "S", "Mouse4", "nonsense",
        ] {
            let settings = Settings {
                pause_hotkey: key.to_string(),
                ..Settings::default()
            };
            let text = serde_json::to_string(&settings).unwrap();
            let accepted = Settings::from_json(&text).is_ok();
            assert_eq!(problem(&settings).is_none(), accepted, "{key:?}");
        }
    }
}
