//! The settings window, so nobody has to edit settings.json by hand.
//!
//! It runs as its own program (`hermium.exe --settings`), opened from the tray menu.
//! That way, all the memory a window needs is given back as soon as it closes.
//! It reads settings.json, lets you change it, and writes it back when you press Save.

use crate::folder_picker::{self, Choice};
use crate::hotkey::Hotkey;
use crate::settings::{
    AspectRatio, Codec, ExtraHotkey, FrameRateMode, Look, MAX_VOLUME, PcSound, QualityPreset,
    Resolution, Settings,
};
use crate::{log, parts, screens, shell, sound, style, window};
use eframe::egui::{self, Align, Button, ComboBox, DragValue, Layout, Slider, TextEdit, Ui};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

/// The clip lengths with their own button, in seconds.
const CLIP_LENGTHS: [(u32, &str); 4] = [(15, "15 s"), (30, "30 s"), (60, "1 min"), (120, "2 min")];

/// How wide a list to choose from is.
const CHOICE: f32 = 230.0;

/// Opens the window and waits until it is closed.
pub fn run() -> Result<(), String> {
    let mut window = SettingsWindow::load();
    window.microphones = sound::microphones();
    window.screens = screens::labels();
    window::run("Hermium settings", [680.0, 790.0], move |ui| {
        window.show(ui);
    })
}

/// Everything the window remembers while it is open.
struct SettingsWindow {
    settings: Settings,
    /// The `extra_games` list as text, one game per line.
    extra_games: String,
    /// The `output_folder` as text.
    output_folder: String,
    /// Brings the chosen folder, while the window for choosing one is open.
    choosing: Option<Receiver<Choice>>,
    /// The names of the connected microphones.
    microphones: Vec<String>,
    /// Connected screens when the window was opened.
    screens: Vec<String>,
    /// True if settings.json could not be read, so saving would lose what is in it.
    broken: bool,
    /// What to tell the person, next to the Save button.
    message: String,
}

impl SettingsWindow {
    /// Starts with what is in settings.json, or the defaults if that can't be read.
    fn load() -> SettingsWindow {
        match Settings::load() {
            Ok(settings) => SettingsWindow::new(settings, String::new()),
            Err(error) => SettingsWindow {
                broken: true,
                ..SettingsWindow::new(
                    Settings::default(),
                    format!(
                        "These are the default settings, because of a problem: {error}. \
                         If you press Save, your old file is kept as settings.json.bak."
                    ),
                )
            },
        }
    }

    fn new(settings: Settings, message: String) -> SettingsWindow {
        SettingsWindow {
            extra_games: settings.extra_games.join("\n"),
            output_folder: settings.output_folder.display().to_string(),
            choosing: None,
            settings,
            microphones: Vec::new(),
            screens: Vec::new(),
            broken: false,
            message,
        }
    }

    /// Draws the window. Runs again every time something changes.
    fn show(&mut self, ui: &mut Ui) {
        self.use_chosen_folder();
        style::apply(ui, self.settings.look); // right away, so you see what you choose
        egui::Panel::bottom("save").show(ui, |ui| self.save_row(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            parts::page(ui, |ui| {
                self.clips(ui);
                self.video(ui);
                self.sound(ui);
                self.games(ui);
                self.app(ui);
                self.help(ui);
            });
        });
    }

    fn app(&mut self, ui: &mut Ui) {
        parts::header(ui, "App");
        let settings = &mut self.settings;
        parts::card(ui, |ui| {
            choice(
                ui,
                "Look",
                "The colors of Hermium's windows and popups.",
                &mut settings.look,
                &[
                    (Look::Gray, "Space gray and wing green"),
                    (Look::Ink, "Ink blue and wing green"),
                    (Look::Pine, "Deep pine and white wing"),
                    (Look::Plum, "Plum and honey"),
                ],
            );
            parts::switch_row(
                ui,
                "Show small popups",
                "Like \"Clip saved\", on the recorded screen. They are never in your clips.",
                &mut settings.show_popups,
                None,
            );
            // The ding comes with the popup, so it can't play when popups are off.
            let no_ding = (!settings.show_popups).then_some("Turn on popups to use this");
            parts::switch_row(
                ui,
                "Play a ding in fullscreen games",
                "Some fullscreen games can't show the popup that a clip is saved.",
                &mut settings.clip_sound,
                no_ding,
            );
            parts::switch_row(
                ui,
                "Start with Windows",
                "Hermium is ready as soon as you sign in.",
                &mut settings.start_with_windows,
                None,
            );
        });
    }

    /// For when something doesn't work.
    fn help(&mut self, ui: &mut Ui) {
        parts::header(ui, "Help");
        let (mut open_log, mut reset) = (false, false);
        parts::card(ui, |ui| {
            let about = "Add the file hermium.log to your bug report. It tells what Hermium did.";
            open_log = parts::button_row(
                ui,
                "Something doesn't work?",
                about,
                130.0,
                "Open log folder",
            );
            let about = "Fills in the default settings everywhere. Nothing changes until you save.";
            reset = parts::button_row(ui, "Start over", about, 130.0, "Reset settings");
        });
        if open_log && !shell::open(&log::folder()) {
            self.message = "Could not open the folder.".to_string();
        }
        if reset {
            self.reset();
        }
    }

    /// Fills in the defaults everywhere. Like any other change, they only count after Save.
    fn reset(&mut self) {
        let settings = Settings::default();
        self.extra_games = String::new();
        self.output_folder = settings.output_folder.display().to_string();
        self.choosing = None; // a folder you are still choosing would change it again
        self.settings = settings;
        self.message = "These are the defaults, also for the clips folder and your own games. \
                        Press Save to use them, or close the window to keep yours."
            .to_string();
    }

    /// Puts the folder you chose in the text field, once you are done choosing.
    fn use_chosen_folder(&mut self) {
        let Some(choosing) = &self.choosing else {
            return;
        };
        match choosing.try_recv() {
            Err(TryRecvError::Empty) => return, // still choosing
            Ok(Ok(Some(folder))) => {
                self.output_folder = folder.display().to_string();
                self.message = "Press Save to use the new folder.".to_string();
            }
            Ok(Err(error)) => self.message = format!("Could not choose a folder: {error}"),
            // Canceled, or the folder window crashed. Nothing changes.
            Ok(Ok(None)) | Err(TryRecvError::Disconnected) => {}
        }
        self.choosing = None;
    }

    fn clips(&mut self, ui: &mut Ui) {
        parts::header(ui, "Clips");
        let settings = &mut self.settings;
        parts::card(ui, |ui| {
            let about = "What a tap on the clip hotkey saves.";
            parts::tall_row(ui, "Clip length", about, |ui| {
                for (seconds, text) in CLIP_LENGTHS {
                    ui.selectable_value(&mut settings.clip_seconds, seconds, text);
                }
                let seconds = DragValue::new(&mut settings.clip_seconds);
                ui.add(seconds.range(1..=3600).suffix(" seconds"))
            });
            let about = "For example Alt+F8, or Mouse4 (a side button of your mouse).";
            hotkey(ui, "Clip hotkey", about, &mut settings.hotkey);
            let about = if settings.hold_seconds == 0 {
                "Hold the clip hotkey for half a second to save more. 0 turns this off."
            } else {
                "Holding the clip hotkey for half a second saves this much."
            };
            parts::row(ui, "Length when held", about, 110.0, |ui| {
                let seconds = DragValue::new(&mut settings.hold_seconds);
                ui.add(seconds.range(0..=3600).suffix(" seconds"))
            });
            let about = "Leave it empty to turn screenshots off.";
            let screenshot = &mut settings.screenshot_hotkey;
            hotkey(ui, "Screenshot hotkey", about, screenshot);

            // One row per extra clip hotkey, each with its own length.
            let mut remove = None;
            for (at, extra) in settings.extra_hotkeys.iter_mut().enumerate() {
                let about = typing_hint(&extra.hotkey).unwrap_or_else(|| {
                    "For example Alt+F6. NVIDIA's overlay uses Alt+F9 and Alt+F10.".to_string()
                });
                parts::tall_row(ui, "Extra clip hotkey", &about, |ui| {
                    let field = parts::field(&mut extra.hotkey, 180.0);
                    let field = ui.add(field);
                    let seconds = DragValue::new(&mut extra.seconds);
                    ui.add(seconds.range(1..=3600).suffix(" seconds"));
                    if ui.button("Remove").clicked() {
                        remove = Some(at);
                    }
                    field
                });
            }
            if let Some(at) = remove {
                settings.extra_hotkeys.remove(at);
            }
            let about = "Save another length with a key of its own.";
            let add = parts::button_row(ui, "More clip hotkeys", about, 150.0, "Add a clip hotkey");
            if add {
                settings.extra_hotkeys.push(ExtraHotkey {
                    hotkey: String::new(),
                    seconds: 15,
                });
            }
        });
        ui.add_space(8.0);
        self.files(ui);
    }

    /// Where the clips go, and how much room they get.
    fn files(&mut self, ui: &mut Ui) {
        parts::card(ui, |ui| {
            let about = "Every game gets its own folder in it.";
            parts::tall_row(ui, "Save clips in", about, |ui| {
                let button = Button::new("Choose...");
                let width = ui.available_width() - 90.0;
                let field = parts::field(&mut self.output_folder, width);
                let field = ui.add(field);
                if ui.add_enabled(self.choosing.is_none(), button).clicked() {
                    let window = ui.ctx().clone();
                    let folder = Path::new(self.output_folder.trim());
                    let choice = folder_picker::open(folder, move || window.request_repaint());
                    self.choosing = Some(choice);
                }
                field
            });
            let settings = &mut self.settings;
            let about = "Discord allows 20 MB for free and 50 MB with Nitro Basic.";
            parts::row(ui, "Shrink for Discord to", about, 110.0, |ui| {
                let limit = DragValue::new(&mut settings.upload_limit_mb);
                ui.add(limit.range(1..=1000).suffix(" MB"))
            });
            let about = if settings.storage_limit_gb == 0 {
                "Deletes your oldest clips when they take more than this. 0 keeps every clip."
            } else {
                "Deletes your oldest clips for good when they take more than this, not even the \
                 Recycle Bin has them. Clips you renamed always stay."
            };
            parts::row(ui, "Storage limit", about, 110.0, |ui| {
                let limit = DragValue::new(&mut settings.storage_limit_gb);
                ui.add(limit.range(0..=10_000).suffix(" GB"))
            });
        });
    }

    fn video(&mut self, ui: &mut Ui) {
        parts::header(ui, "Video");
        let settings = &mut self.settings;
        parts::card(ui, |ui| {
            choice(
                ui,
                "Quality",
                "How sharp your clips are, and how much space they take.",
                &mut settings.quality_preset,
                &[
                    (QualityPreset::Low, "Low (720p, 30 fps)"),
                    (QualityPreset::Standard, "Standard (1080p, 60 fps)"),
                    (QualityPreset::High, "High (your screen's size, 60 fps)"),
                    (QualityPreset::Custom, "Custom"),
                ],
            );
            // These three only count for "Custom", so only show them then.
            if settings.quality_preset == QualityPreset::Custom {
                choice(
                    ui,
                    "Picture size",
                    "How many pixels high the video is.",
                    &mut settings.resolution,
                    &[
                        (Resolution::Native, "Your screen's size"),
                        (Resolution::P720, "720p"),
                        (Resolution::P1080, "1080p"),
                        (Resolution::P1440, "1440p"),
                        (Resolution::P2160, "2160p (4K)"),
                    ],
                );
                let about = "60 looks smooth. More makes bigger files.";
                parts::row(ui, "Frames per second", about, 110.0, |ui| {
                    ui.add(DragValue::new(&mut settings.fps).range(1..=240))
                });
                parts::row(ui, "Bitrate", "More is sharper and bigger.", 110.0, |ui| {
                    let bitrate = DragValue::new(&mut settings.bitrate_mbps);
                    ui.add(bitrate.range(1..=200).suffix(" Mbps"))
                });
            }
            screen(ui, &self.screens, &mut settings.monitor);
            choice(
                ui,
                "Shape",
                "Another shape than your screen's cuts off the edges.",
                &mut settings.aspect_ratio,
                &[
                    (AspectRatio::Match, "Your screen's shape"),
                    (AspectRatio::Wide, "16:9"),
                    (AspectRatio::Classic, "4:3"),
                ],
            );
            parts::switch_row(
                ui,
                "Show the mouse pointer",
                "Turn it off if your game draws its own.",
                &mut settings.show_cursor,
                None,
            );
            choice(
                ui,
                "Format",
                "H.264 plays everywhere. AV1 needs an RTX 40 card or newer.",
                &mut settings.codec,
                &[
                    (Codec::H264, "H.264"),
                    (Codec::H265, "H.265 (often smaller files)"),
                    (Codec::Av1, "AV1 (newest)"),
                ],
            );
            choice(
                ui,
                "Frame rate",
                "Constant is best for editing. Variable can make smaller files.",
                &mut settings.frame_rate_mode,
                &[
                    (FrameRateMode::Constant, "Constant"),
                    (FrameRateMode::Variable, "Variable"),
                ],
            );
        });
    }

    fn sound(&mut self, ui: &mut Ui) {
        parts::header(ui, "Sound");
        let settings = &mut self.settings;
        parts::card(ui, |ui| {
            parts::switch_row(
                ui,
                "Record your PC's sound",
                "The game, and also music and voice chat.",
                &mut settings.game_sound,
                None,
            );
            let about = if settings.game_sound {
                "Without Discord, your friends are not in your clips. Discord in a browser stays in."
            } else {
                "Turn on your PC's sound first."
            };
            choice_if(
                settings.game_sound,
                ui,
                "Which sound",
                about,
                &mut settings.pc_sound,
                &[
                    (PcSound::Everything, "Everything you hear"),
                    (PcSound::NoDiscord, "Everything except Discord"),
                ],
            );
            microphone(ui, &self.microphones, &mut settings.microphone);
            // Without a microphone there is nothing to make louder.
            let on = !settings.microphone.is_empty();
            let about = if on {
                "Make it higher if the game drowns out your voice. The next clip after Save uses it."
            } else {
                "Choose a microphone first."
            };
            parts::row(ui, "Microphone volume", about, CHOICE, |ui| {
                // The slider, and the number to the right of it. Together they are `CHOICE` wide.
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().slider_width = 160.0;
                    ui.spacing_mut().interact_size.x = 62.0;
                    let volume = &mut settings.microphone_volume;
                    ui.add_enabled(on, Slider::new(volume, 0..=MAX_VOLUME).suffix("%"))
                })
                .inner
            });
        });
    }

    fn games(&mut self, ui: &mut Ui) {
        parts::header(ui, "Games");
        parts::card(ui, |ui| {
            parts::switch_row(
                ui,
                "Record only while a game is open",
                "When this is off, Hermium records all the time.",
                &mut self.settings.game_detection,
                None,
            );
            // Without game detection the list is not used, so it can't be edited either.
            let on = self.settings.game_detection;
            let about = "One per line, like MyGame.exe. Task Manager shows the name under Details.";
            parts::tall_row(ui, "Your own games", about, |ui| {
                let games = TextEdit::multiline(&mut self.extra_games).desired_rows(3);
                ui.add_enabled(on, games.desired_width(f32::INFINITY))
            });
        });
    }

    fn save_row(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.add(style::main_button(ui, "Save")).clicked() {
                self.settings.extra_games = lines(&self.extra_games);
                let saved = full_path(&self.output_folder).and_then(|folder| {
                    self.output_folder = folder.display().to_string();
                    self.settings.output_folder = folder;
                    save(&self.settings, &Settings::file_path(), self.broken)
                });
                self.message = match saved {
                    Ok(()) => {
                        self.broken = false;
                        "Saved. Hermium uses this in a few seconds.".to_string()
                    }
                    Err(error) => format!("Not saved: {error}"),
                };
            }
            ui.label(&self.message);
        });
    }
}

/// The clips folder that someone typed or pasted. File Explorer copies a path with quotes, so
/// those are taken off. It must be a full path, or clips would end up next to `hermium.exe` or in
/// a folder of Windows. The folder doesn't have to be there yet.
fn full_path(text: &str) -> Result<PathBuf, String> {
    let text = text.trim_matches(|letter: char| letter == '"' || letter.is_whitespace());
    let folder = PathBuf::from(text);
    if folder.is_absolute() {
        Ok(folder)
    } else {
        let help =
            "\"Save clips in\" needs a full path, like D:\\Clips. Press Choose... to pick a folder";
        Err(help.to_string())
    }
}

/// Saves the settings to `path`. If the file there is `broken`, it is kept as a copy first
/// (settings.json.bak), so nobody loses their old settings over a typo.
fn save(settings: &Settings, path: &Path, broken: bool) -> Result<(), String> {
    if broken && path.exists() {
        std::fs::copy(path, path.with_extension("json.bak"))
            .map_err(|e| format!("could not keep a copy of the old file: {e}"))?;
    }
    settings.save(path).map_err(|e| e.to_string())
}

/// One row with a list to choose from.
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    about: &str,
    value: &mut T,
    options: &[(T, &str)],
) {
    choice_if(true, ui, name, about, value, options);
}

/// The same, but gray and not to change if it is not `on`.
fn choice_if<T: Copy + PartialEq>(
    on: bool,
    ui: &mut Ui,
    name: &str,
    about: &str,
    value: &mut T,
    options: &[(T, &str)],
) {
    let current = options.iter().find(|(option, _)| option == value);
    parts::row(ui, name, about, CHOICE, |ui| {
        let list = |ui: &mut Ui| {
            ComboBox::from_id_salt(name)
                .width(CHOICE)
                .selected_text(current.map_or("", |(_, text)| text))
                .show_ui(ui, |ui| {
                    for (option, text) in options {
                        ui.selectable_value(value, *option, *text);
                    }
                })
                .response
        };
        ui.add_enabled_ui(on, list).inner
    });
}

/// The row for the screen that Hermium records.
fn screen(ui: &mut Ui, screens: &[String], monitor: &mut u32) {
    let chosen = usize::try_from(*monitor).ok();
    let chosen = chosen.and_then(|at| screens.get(at)).map_or_else(
        || format!("Screen {monitor} disconnected (using main screen)"),
        String::clone,
    );
    parts::row(
        ui,
        "Screen",
        "Which screen Hermium records.",
        CHOICE,
        |ui| {
            ComboBox::from_id_salt("screen")
                .width(CHOICE)
                .selected_text(chosen)
                .truncate()
                .show_ui(ui, |ui| {
                    for (index, name) in (0u32..).zip(screens) {
                        ui.selectable_value(monitor, index, name);
                    }
                })
                .response
        },
    );
}

/// The row for the microphone. The chosen one stays in the list when it is not connected.
fn microphone(ui: &mut Ui, connected: &[String], chosen: &mut String) {
    let special = ["", sound::DEFAULT_MICROPHONE, sound::CALLS_MICROPHONE];
    let gone = !special.contains(&chosen.as_str()) && !connected.contains(chosen);
    let names = gone.then(|| chosen.clone());
    let names = names.iter().chain(connected).map(String::as_str);
    let options: Vec<String> = special
        .into_iter()
        .chain(names)
        .map(ToString::to_string)
        .collect();
    let text = |name: &str| match name {
        "" => "Off".to_string(),
        sound::DEFAULT_MICROPHONE => "The one Windows uses".to_string(),
        sound::CALLS_MICROPHONE => "The one Windows uses for calls".to_string(),
        name if gone && name == options[special.len()] => format!("{name} (not connected)"),
        name => name.to_string(),
    };
    let about = "Your voice also gets its own track. If it is missing in clips, try the one for \
                 calls, or choose yours by name.";
    parts::row(ui, "Microphone", about, CHOICE, |ui| {
        ComboBox::from_id_salt("microphone")
            .width(CHOICE)
            .selected_text(text(chosen))
            .truncate()
            .show_ui(ui, |ui| {
                for option in &options {
                    ui.selectable_value(chosen, option.clone(), text(option));
                }
            })
            .response
            .on_hover_text(
                "With some Bluetooth headsets, everything sounds worse while the microphone is on.",
            )
    });
}

/// One row with a hotkey to type. A hotkey that is a key you type with says so.
fn hotkey(ui: &mut Ui, name: &str, about: &str, keys: &mut String) {
    let hint = typing_hint(keys);
    let about = hint.as_deref().unwrap_or(about);
    parts::row(ui, name, about, 180.0, |ui| {
        ui.add(parts::field(keys, 180.0))
    });
}

/// The lines of `text`, without empty ones and without spaces around them.
fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToString::to_string)
        .collect()
}

/// What to say about a hotkey that is a key you type with, because that key stops working elsewhere.
fn typing_hint(hotkey: &str) -> Option<String> {
    let stops_typing = Hotkey::parse(hotkey).is_ok_and(Hotkey::stops_typing);
    stops_typing.then(|| {
        let key = hotkey.trim();
        format!("You can't type {key} anywhere while Hermium runs. Add Ctrl or Alt.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::GameSettings;

    #[test]
    fn games_are_read_one_per_line() {
        assert_eq!(lines(" A.exe \n\n B C.exe\n"), ["A.exe", "B C.exe"]);
        assert_eq!(lines("  \n"), [""; 0]);
    }

    #[test]
    fn a_chosen_folder_is_used_and_cancel_changes_nothing() {
        let mut window = SettingsWindow::new(Settings::default(), String::new());
        let before = window.output_folder.clone();
        let (sender, choice) = std::sync::mpsc::channel();
        window.choosing = Some(choice);
        window.use_chosen_folder();
        assert!(window.choosing.is_some()); // nothing chosen yet, so keep waiting

        sender.send(Ok(None)).unwrap();
        window.use_chosen_folder();
        assert!(window.choosing.is_none());
        assert_eq!(window.output_folder, before);

        let (sender, choice) = std::sync::mpsc::channel();
        window.choosing = Some(choice);
        sender
            .send(Ok(Some(PathBuf::from("D:\\My clips"))))
            .unwrap();
        window.use_chosen_folder();
        assert_eq!(window.output_folder, "D:\\My clips");
    }

    #[test]
    fn reset_fills_in_the_defaults() {
        let settings = Settings {
            clip_seconds: 99,
            extra_games: vec!["A.exe".to_string()],
            output_folder: PathBuf::from("D:\\My clips"),
            ..Settings::default()
        };
        let mut window = SettingsWindow::new(settings, String::new());
        window.reset();
        let defaults = Settings::default();
        assert_eq!(window.settings, defaults);
        assert_eq!(window.extra_games, "");
        assert_eq!(Path::new(&window.output_folder), defaults.output_folder);
        assert!(window.message.contains("Press Save"));
    }

    #[test]
    fn the_clips_folder_must_be_a_full_path() {
        let folder = PathBuf::from("D:\\My clips");
        for text in ["D:\\My clips", "  D:\\My clips ", "\"D:\\My clips\""] {
            assert_eq!(full_path(text), Ok(folder.clone()), "{text}");
        }
        assert!(full_path("\\\\server\\clips").is_ok()); // a folder on another PC
        for text in ["", "  ", "\"\"", "Clips", "..\\Clips", "\\Clips", "D:Clips"] {
            assert!(full_path(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_broken_file_is_kept_as_a_copy() {
        let folder = std::env::temp_dir().join(format!("hermium-window-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("settings.json");
        let copy = folder.join("settings.json.bak");

        std::fs::write(&path, "{ oops").unwrap();
        save(&Settings::default(), &path, true).unwrap();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "{ oops");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert_eq!(Settings::from_json(&saved).unwrap(), Settings::default());

        assert!(!path.with_extension("json.new").exists());

        // A good file is simply replaced, so the copy stays what it was.
        save(&Settings::default(), &path, false).unwrap();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "{ oops");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_window_draws_with_every_preset_and_changes_nothing_by_itself() {
        for preset in [QualityPreset::Standard, QualityPreset::Custom] {
            let settings = Settings {
                quality_preset: preset,
                extra_games: vec!["A.exe".to_string()],
                per_game: vec![GameSettings {
                    game: "A.exe".to_string(),
                    clip_seconds: Some(60),
                    quality_preset: None,
                }],
                microphone: "Not connected".to_string(),
                microphone_volume: 123,
                ..Settings::default()
            };
            let mut window = SettingsWindow::new(settings.clone(), String::new());
            egui::Context::default()
                .run_ui(egui::RawInput::default(), |ui| window.show(ui))
                .drop_without_applying_deltas();
            assert_eq!(window.settings, settings);
            assert_eq!(window.extra_games, "A.exe");
        }
    }
}
