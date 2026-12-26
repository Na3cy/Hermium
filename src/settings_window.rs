//! The settings window, so nobody has to edit settings.json by hand.
//!
//! It runs as its own program (`hermium.exe --settings`), opened from the tray menu.
//! That way, all the memory a window needs is given back as soon as it closes.
//! It reads settings.json, lets you change it, and writes it back when you press Save.

use crate::folder_picker::{self, Choice};
use crate::hotkey::Hotkey;
use crate::settings::{
    AspectRatio, Codec, ExtraHotkey, FrameRateMode, Look, MAX_VOLUME, QualityPreset, Resolution,
    Settings,
};
use crate::{log, screens, shell, sound, style, window};
use eframe::egui::{
    self, Button, Checkbox, ComboBox, DragValue, Grid, ScrollArea, Slider, TextEdit, Ui,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

/// The clip lengths with their own button, in seconds.
const CLIP_LENGTHS: [(u32, &str); 4] = [(15, "15 s"), (30, "30 s"), (60, "1 min"), (120, "2 min")];

/// Opens the window and waits until it is closed.
pub fn run() -> Result<(), String> {
    let mut window = SettingsWindow::load();
    window.microphones = sound::microphones();
    window.screens = screens::labels();
    window::run("Hermium settings", [500.0, 790.0], move |ui| {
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
            ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Clips");
                self.clips(ui);
                ui.separator();
                ui.heading("Video");
                self.video(ui);
                ui.separator();
                ui.heading("Sound");
                self.sound(ui);
                ui.separator();
                ui.heading("Games");
                self.games(ui);
                ui.separator();
                ui.heading("App");
                let settings = &mut self.settings;
                Grid::new("app").num_columns(2).show(ui, |ui| {
                    choice(
                        ui,
                        "Look",
                        &mut settings.look,
                        &[
                            (Look::Ink, "Ink blue and wing green"),
                            (Look::Pine, "Deep pine and white wing"),
                            (Look::Black, "Deep black and wing green"),
                            (Look::Plum, "Plum and honey"),
                        ],
                    );
                });
                ui.checkbox(&mut settings.show_popups, "Show small popups");
                // The ding comes with the popup, so it can't play when popups are off.
                let ding = Checkbox::new(
                    &mut settings.clip_sound,
                    "Ding in fullscreen games when a clip or screenshot is saved",
                );
                ui.add_enabled(settings.show_popups, ding)
                    .on_disabled_hover_text("Turn on popups to use this");
                ui.checkbox(&mut settings.start_with_windows, "Start with Windows");
                ui.horizontal(|ui| self.help(ui));
            });
        });
    }

    /// For when something doesn't work.
    fn help(&mut self, ui: &mut Ui) {
        let log = ui.button("Open log folder");
        if log
            .on_hover_text("Add hermium.log to your bug report. It tells what Hermium did.")
            .clicked()
            && !shell::open(&log::folder())
        {
            self.message = "Could not open the folder.".to_string();
        }
        if ui.button("Reset settings").clicked() {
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
        let settings = &mut self.settings;
        Grid::new("clips").num_columns(2).show(ui, |ui| {
            ui.label("Clip length");
            ui.horizontal(|ui| {
                for (seconds, text) in CLIP_LENGTHS {
                    ui.selectable_value(&mut settings.clip_seconds, seconds, text);
                }
                let seconds = DragValue::new(&mut settings.clip_seconds);
                ui.add(seconds.range(1..=3600).suffix(" seconds"));
            });
            ui.end_row();

            let name = ui.label("Clip hotkey").id;
            ui.text_edit_singleline(&mut settings.hotkey)
                .labelled_by(name)
                .on_hover_text("For example Alt+F8, Ctrl+Shift+S, Mouse4 (a side button of your mouse) or PadView+PadRB (on a controller)");
            ui.end_row();
            typing_hint(ui, &settings.hotkey);

            let name = ui.label("Length when held").id;
            ui.horizontal(|ui| {
                let seconds = DragValue::new(&mut settings.hold_seconds);
                ui.add(seconds.range(0..=3600).suffix(" seconds"))
                    .labelled_by(name);
                ui.label(if settings.hold_seconds == 0 {
                    "0 turns holding off"
                } else {
                    "For holding the clip hotkey"
                });
            })
            .response
            .on_hover_text("Hold the clip hotkey for half a second to save this much. Tapping it saves the normal length");
            ui.end_row();

            let name = ui.label("Screenshot hotkey").id;
            ui.text_edit_singleline(&mut settings.screenshot_hotkey)
                .labelled_by(name)
                .on_hover_text("Leave empty to turn screenshots off");
            ui.end_row();
            typing_hint(ui, &settings.screenshot_hotkey);

            // One row per extra clip hotkey, each with its own length.
            let mut remove = None;
            for (at, extra) in settings.extra_hotkeys.iter_mut().enumerate() {
                let name = ui.label("Extra clip hotkey").id;
                ui.horizontal(|ui| {
                    // Smaller than the others, so the Remove button fits next to it.
                    ui.add(TextEdit::singleline(&mut extra.hotkey).desired_width(180.0))
                        .labelled_by(name)
                        .on_hover_text("For example Alt+F6. NVIDIA's overlay uses Alt+F9 and Alt+F10");
                    let seconds = DragValue::new(&mut extra.seconds);
                    ui.add(seconds.range(1..=3600).suffix(" seconds"));
                    if ui.button("Remove").clicked() {
                        remove = Some(at);
                    }
                });
                ui.end_row();
                typing_hint(ui, &extra.hotkey);
            }
            if let Some(at) = remove {
                settings.extra_hotkeys.remove(at);
            }
            ui.label("");
            if ui.button("Add a clip hotkey").clicked() {
                settings.extra_hotkeys.push(ExtraHotkey {
                    hotkey: String::new(),
                    seconds: 15,
                });
            }
            ui.end_row();

            let name = ui.label("Save clips in").id;
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut self.output_folder)
                    .labelled_by(name);
                let button = Button::new("Choose...");
                if ui.add_enabled(self.choosing.is_none(), button).clicked() {
                    let window = ui.ctx().clone();
                    let folder = Path::new(self.output_folder.trim());
                    let choice = folder_picker::open(folder, move || window.request_repaint());
                    self.choosing = Some(choice);
                }
            });
            ui.end_row();

            ui.label("Shrink clips to");
            let limit = DragValue::new(&mut settings.upload_limit_mb);
            ui.add(limit.range(1..=1000).suffix(" MB"))
                .on_hover_text("Discord allows 20 MB for free, 50 MB with Nitro Basic");
            ui.end_row();

            ui.label("Storage limit");
            ui.horizontal(|ui| {
                let limit = DragValue::new(&mut settings.storage_limit_gb);
                ui.add(limit.range(0..=10_000).suffix(" GB"));
                ui.label(if settings.storage_limit_gb == 0 {
                    "0 keeps every clip"
                } else {
                    "Deletes the oldest clips for good"
                });
            })
            .response
            .on_hover_text(
                "Checked when you save a clip. Deleted clips can't be brought back, not even from the \
                 Recycle Bin. Clips you renamed don't count and always stay.",
            );
            ui.end_row();
        });
    }

    fn video(&mut self, ui: &mut Ui) {
        let settings = &mut self.settings;
        Grid::new("video").num_columns(2).show(ui, |ui| {
            choice(
                ui,
                "Quality",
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
                    &mut settings.resolution,
                    &[
                        (Resolution::Native, "Your screen's size"),
                        (Resolution::P720, "720p"),
                        (Resolution::P1080, "1080p"),
                        (Resolution::P1440, "1440p"),
                        (Resolution::P2160, "2160p (4K)"),
                    ],
                );
                ui.label("Frames per second");
                ui.add(DragValue::new(&mut settings.fps).range(1..=240));
                ui.end_row();
                ui.label("Bitrate (more is sharper and bigger)");
                let bitrate = DragValue::new(&mut settings.bitrate_mbps);
                ui.add(bitrate.range(1..=200).suffix(" Mbps"));
                ui.end_row();
            }
            choice(
                ui,
                "Shape",
                &mut settings.aspect_ratio,
                &[
                    (AspectRatio::Match, "Your screen's shape (no black bars)"),
                    (AspectRatio::Wide, "16:9 (cuts the sides of a wider screen)"),
                    (AspectRatio::Classic, "4:3 (cuts the sides)"),
                ],
            );
            choice(
                ui,
                "Format",
                &mut settings.codec,
                &[
                    (Codec::H264, "H.264 (plays everywhere)"),
                    (Codec::H265, "H.265 (often smaller files)"),
                    (Codec::Av1, "AV1 (newest, needs RTX 40 or newer)"),
                ],
            );
            choice(
                ui,
                "Frame rate",
                &mut settings.frame_rate_mode,
                &[
                    (FrameRateMode::Constant, "Constant (best for editing)"),
                    (FrameRateMode::Variable, "Variable (can be smaller)"),
                ],
            );
            let label = ui.label("Screen").id;
            let selected = usize::try_from(settings.monitor)
                .ok()
                .and_then(|index| self.screens.get(index))
                .map_or_else(
                    || {
                        format!(
                            "Screen {} disconnected (using main screen)",
                            settings.monitor
                        )
                    },
                    String::clone,
                );
            ComboBox::from_id_salt("screen")
                .width(260.0)
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (index, name) in (0u32..).zip(&self.screens) {
                        ui.selectable_value(&mut settings.monitor, index, name);
                    }
                })
                .response
                .labelled_by(label);
            ui.end_row();
        });
        ui.checkbox(&mut settings.show_cursor, "Show the mouse pointer");
    }

    fn sound(&mut self, ui: &mut Ui) {
        ui.checkbox(
            &mut self.settings.game_sound,
            "Record the PC's sound (the game and all else you hear)",
        );
        let volume = &mut self.settings.microphone_volume;
        let chosen = &mut self.settings.microphone;
        // The chosen one stays in the list when it is not connected.
        let special = ["", sound::DEFAULT_MICROPHONE, sound::CALLS_MICROPHONE];
        let gone = !special.contains(&chosen.as_str()) && !self.microphones.contains(chosen);
        let names = gone.then(|| chosen.clone());
        let names = names.iter().chain(&self.microphones).map(String::as_str);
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
        Grid::new("sound").num_columns(2).show(ui, |ui| {
            let label = ui.label("Microphone").id;
            ComboBox::from_id_salt("microphone")
                .width(260.0)
                .selected_text(text(chosen))
                .truncate()
                .show_ui(ui, |ui| {
                    for option in &options {
                        ui.selectable_value(chosen, option.clone(), text(option));
                    }
                })
                .response
                .labelled_by(label)
                .on_hover_text(
                    "Your voice gets its own track. Windows can use another microphone for calls. \
                     If your voice is missing in clips, try that one, or choose yours by name.\n\n\
                     With some Bluetooth headsets, everything sounds worse while the microphone \
                     is on.",
                );
            ui.end_row();

            let label = ui.label("Microphone volume").id;
            // Without a microphone there is nothing to make louder.
            ui.add_enabled_ui(!chosen.is_empty(), |ui| {
                ui.spacing_mut().slider_width = 200.0;
                let volume = Slider::new(volume, 0..=MAX_VOLUME).suffix("%");
                ui.add(volume).labelled_by(label).on_hover_text(
                    "Make it higher if the game drowns out your voice. After you press Save, \
                     the next clip uses it.",
                );
            });
            ui.end_row();
        });
    }

    fn games(&mut self, ui: &mut Ui) {
        ui.checkbox(
            &mut self.settings.game_detection,
            "Record only while a game is open",
        );
        // Without game detection the list is not used, so it can't be edited either.
        ui.add_enabled_ui(self.settings.game_detection, |ui| {
            let name = ui
                .label("Your own games, one per line, like MyGame.exe (see Task Manager, Details)")
                .id;
            let games = TextEdit::multiline(&mut self.extra_games).desired_rows(3);
            ui.add(games).labelled_by(name);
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

/// One row with a name and a list to choose from.
fn choice<T: Copy + PartialEq>(ui: &mut Ui, name: &str, value: &mut T, options: &[(T, &str)]) {
    let label = ui.label(name).id;
    let current = options.iter().find(|(option, _)| option == value);
    ComboBox::from_id_salt(name)
        .width(260.0)
        .selected_text(current.map_or("", |(_, text)| text))
        .show_ui(ui, |ui| {
            for (option, text) in options {
                ui.selectable_value(value, *option, *text);
            }
        })
        .response
        .labelled_by(label);
    ui.end_row();
}

/// The lines of `text`, without empty ones and without spaces around them.
fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToString::to_string)
        .collect()
}

/// A line under a hotkey that is a key you type with, because that key stops working elsewhere.
fn typing_hint(ui: &mut Ui, hotkey: &str) {
    if Hotkey::parse(hotkey).is_ok_and(Hotkey::stops_typing) {
        ui.label("");
        ui.label(format!(
            "You can't type {} anywhere while Hermium runs. Add Ctrl or Alt.",
            hotkey.trim()
        ));
        ui.end_row();
    }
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
