//! The settings window, so nobody has to edit settings.json by hand.
//!
//! It runs as its own program (`hermium.exe --settings`), opened from the tray menu.
//! That way, all the memory a window needs is given back as soon as it closes.
//! It reads settings.json, lets you change it, and writes it back when you press Save.

use crate::ask_game;
use crate::clip_name::ClipName;
use crate::ding::{self, Sound};
use crate::folder_picker::{self, Choice};
use crate::icons::Icon;
use crate::mic_test::{self, MicTest};
use crate::settings::{
    AspectRatio, Codec, FrameRateMode, Look, MAX_DING, MAX_VOLUME, PcSound, QualityPreset,
    Resolution, Settings,
};
use crate::{
    games, hotkey_page, log, parts, pc, per_game_card, screens, shell, sound, style, window,
};
use eframe::egui::{
    self, Align, Align2, Button, ComboBox, CornerRadius, DragValue, Event, FontId, Frame, Image,
    Label, Layout, Margin, Rect, Response, RichText, Role, Sense, Slider, Stroke, StrokeKind,
    TextStyle, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

/// The clip lengths with their own button, in seconds.
const CLIP_LENGTHS: [(u32, &str); 4] = [(15, "15 s"), (30, "30 s"), (60, "1 min"), (120, "2 min")];

/// The looks, and what they are called.
const LOOKS: [(Look, &str); 4] = [
    (Look::Gray, "Space gray and wing green"),
    (Look::Ink, "Ink blue and wing green"),
    (Look::Pine, "Deep pine and white wing"),
    (Look::Plum, "Plum and honey"),
];

/// The qualities, what they are called, and what they mean.
const QUALITIES: [(QualityPreset, &str, &str); 4] = [
    (QualityPreset::Low, "Low", "720p, 30 fps"),
    (QualityPreset::Standard, "Standard", "1080p, 60 fps"),
    (QualityPreset::High, "High", "Your screen's size, 60 fps"),
    (
        QualityPreset::Custom,
        "Custom",
        "Choose everything yourself",
    ),
];

/// About how many kilobits the sound of a clip takes each second.
const SOUND_BITRATE: u64 = 192;

/// What the window says after saving.
const SAVED: &str = "Saved. Hermium uses this in a few seconds.";

/// How wide a list to choose from is.
const CHOICE: f32 = 230.0;

/// Opens the window and waits until it is closed.
pub fn run() -> Result<(), String> {
    let mut window = SettingsWindow::load();
    window.microphones = sound::microphones();
    window.screens = screens::labels();
    window.games = known_games();
    window.look_for_question();
    window::run("Hermium settings", [900.0, 760.0], move |ui| {
        window.show(ui);
    })
}

/// The pages of the window, in the order of the list on the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Page {
    Clips,
    Hotkeys,
    Video,
    Sound,
    Games,
    App,
}

impl Page {
    const ALL: [Page; 6] = [
        Page::Clips,
        Page::Hotkeys,
        Page::Video,
        Page::Sound,
        Page::Games,
        Page::App,
    ];

    /// Its icon, its name, and what it is for.
    fn about(self) -> (Icon, &'static str, &'static str) {
        match self {
            Page::Clips => (
                Icon::Clips,
                "Clips",
                "How long a clip is, and where your clips go.",
            ),
            Page::Hotkeys => (
                Icon::Hotkeys,
                "Hotkeys",
                "For example Alt+F8, Mouse4 on a mouse, or PadView+PadRB on a controller.",
            ),
            Page::Video => (
                Icon::Video,
                "Video",
                "How sharp your clips are, and how much space they take.",
            ),
            Page::Sound => (Icon::Sound, "Sound", "What you hear in your clips."),
            Page::Games => (
                Icon::Games,
                "Games",
                "When Hermium records, and which games it knows.",
            ),
            Page::App => (
                Icon::App,
                "App",
                "How Hermium looks, and what it does with Windows.",
            ),
        }
    }
}

/// Everything the window remembers while it is open.
struct SettingsWindow {
    /// The page you are on.
    page: Page,
    /// Hermium's icon, once it is drawn for the first time.
    logo: Option<TextureHandle>,
    settings: Settings,
    /// The settings before you changed anything, or since you last saved.
    saved: Settings,
    /// The `extra_games` list as text, one game per line.
    extra_games: String,
    /// The `output_folder` as text.
    output_folder: String,
    /// Brings the chosen folder, while the window for choosing one is open.
    choosing: Option<Receiver<Choice>>,
    /// The names of the connected microphones.
    microphones: Vec<String>,
    /// The microphone test that is running, or that ran last.
    mic_test: Option<MicTest>,
    /// Connected screens when the window was opened.
    screens: Vec<String>,
    /// The names of the games Hermium knows by itself, from A to Z.
    games: Vec<String>,
    /// A program Hermium asks about: is it a game it should record?
    question: Option<String>,
    /// The warning if settings.json could not be read, because saving would lose what is in it.
    broken: Option<String>,
    /// What to tell the person, next to the Save button.
    message: String,
}

impl SettingsWindow {
    /// Starts with what is in settings.json, or the defaults if that can't be read.
    fn load() -> SettingsWindow {
        match Settings::load() {
            Ok(settings) => SettingsWindow::new(settings, String::new()),
            Err(error) => SettingsWindow::broken(format!(
                "These are the default settings, because of a problem: {error}. \
                 If you press Save, your old file is kept as settings.json.bak."
            )),
        }
    }

    /// The defaults, with a warning that stays until you save.
    fn broken(warning: String) -> SettingsWindow {
        SettingsWindow {
            broken: Some(warning.clone()),
            ..SettingsWindow::new(Settings::default(), warning)
        }
    }

    fn new(settings: Settings, message: String) -> SettingsWindow {
        SettingsWindow {
            extra_games: settings.extra_games.join("\n"),
            output_folder: settings.output_folder.display().to_string(),
            choosing: None,
            page: Page::Clips,
            logo: None,
            saved: settings.clone(),
            settings,
            microphones: Vec::new(),
            mic_test: None,
            screens: Vec::new(),
            games: Vec::new(),
            question: None,
            broken: None,
            message,
        }
    }

    /// Draws the window. Runs again every time something changes.
    fn show(&mut self, ui: &mut Ui) {
        self.use_chosen_folder();
        // The popup with a question brings this window to the front if it is open already.
        if ui.input(|input| input.events.contains(&Event::WindowFocused(true))) {
            self.look_for_question();
        }
        if self.page != Page::Sound {
            self.mic_test = None; // the microphone is only open while you see it
        }
        style::apply(ui, self.settings.look); // right away, so you see what you choose
        let visuals = ui.visuals();
        let (page, card) = (visuals.panel_fill, visuals.window_fill);
        let bar = Frame::new()
            .fill(card)
            .inner_margin(Margin::symmetric(24, 12));
        egui::Panel::bottom("save")
            .frame(bar)
            .show_separator_line(false)
            .show(ui, |ui| self.save_row(ui));

        let room_for_list = ui.available_width() >= 640.0;
        if room_for_list {
            let list = Frame::new()
                .fill(page)
                .inner_margin(Margin::symmetric(12, 20));
            egui::Panel::left("pages")
                .exact_size(188.0)
                .resizable(false)
                .frame(list)
                .show_separator_line(false)
                .show(ui, |ui| self.list(ui));
        }
        let side = if room_for_list { 28 } else { 4 };
        let content = Frame::new().fill(page).inner_margin(Margin {
            left: side,
            top: 12,
            ..Margin::ZERO
        });
        egui::CentralPanel::default().frame(content).show(ui, |ui| {
            // Every page remembers how far you scrolled it.
            ui.push_id(self.page, |ui| {
                parts::page(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(720.0)); // longer lines are hard to read
                    if !room_for_list {
                        self.small_list(ui);
                    }
                    let (icon, name, about) = self.page.about();
                    parts::title(ui, icon, name, about);
                    match self.page {
                        Page::Clips => self.clips(ui),
                        Page::Hotkeys => hotkey_page::show(ui, &mut self.settings),
                        Page::Video => self.video(ui),
                        Page::Sound => self.sound(ui),
                        Page::Games => self.games(ui),
                        Page::App => self.app(ui),
                    }
                });
            });
        });
    }

    /// The list of pages on the left.
    fn list(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let logo = self.logo.get_or_insert_with(|| {
                ui.ctx()
                    .load_texture("logo", window::icon_picture(), TextureOptions::LINEAR)
            });
            let logo = Image::new((logo.id(), Vec2::splat(28.0)));
            ui.add(logo.corner_radius(CornerRadius::same(6)));
            ui.label(style::thick("Hermium").size(16.0));
        });
        ui.add_space(12.0);
        for page in Page::ALL {
            let (icon, name, _) = page.about();
            if parts::list_item(ui, icon, name, page == self.page).clicked() {
                self.page = page;
            }
        }
    }

    /// The same as a menu, for a window without room for the list.
    fn small_list(&mut self, ui: &mut Ui) {
        ComboBox::from_id_salt("pages")
            .width(ui.available_width())
            .height(300.0) // so all pages fit
            .selected_text(self.page.about().1)
            .show_ui(ui, |ui| {
                for page in Page::ALL {
                    ui.selectable_value(&mut self.page, page, page.about().1);
                }
            })
            .response
            .widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, "Page"));
        ui.add_space(12.0);
    }

    fn app(&mut self, ui: &mut Ui) {
        parts::header(ui, "Look");
        looks(ui, &mut self.settings.look);
        parts::header(ui, "Windows");
        let settings = &mut self.settings;
        parts::card(ui, |ui| {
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
            ding_volume(ui, &mut settings.ding_volume, no_ding);
            parts::switch_row(
                ui,
                "Start with Windows",
                "Hermium is ready as soon as you sign in.",
                &mut settings.start_with_windows,
                None,
            );
            parts::switch_row(
                ui,
                "Tell me about new versions",
                "Hermium looks on GitHub once a day. It never installs anything by itself.",
                &mut settings.tell_new_version,
                None,
            );
        });
        self.help(ui);
    }

    /// For when something doesn't work.
    fn help(&mut self, ui: &mut Ui) {
        parts::header(ui, "Help");
        let (mut open_log, mut copy, mut reset) = (false, false, false);
        parts::card(ui, |ui| {
            let about = "Add the file hermium.log to your bug report. It tells what Hermium did.";
            open_log = parts::button_row(
                ui,
                "Something doesn't work?",
                about,
                130.0,
                "Open log folder",
            );
            let about = "Your versions of Windows, Hermium and FFmpeg, your graphics card and your \
                         screens. Paste it in your bug report.";
            copy = parts::button_row(ui, "About your PC", about, 130.0, "Copy for a report");
            let about = "Fills in the default settings everywhere. Nothing changes until you save.";
            reset = parts::button_row(ui, "Start over", about, 130.0, "Reset settings");
        });
        if open_log && !shell::open(&log::folder()) {
            self.message = "Could not open the folder.".to_string();
        }
        if copy {
            self.message = if shell::copy_text(&pc::details()) {
                "Copied. Paste it in your bug report with Ctrl+V."
            } else {
                "Not copied, please try again."
            }
            .to_string();
        }
        if reset {
            self.reset();
        }
    }

    /// Fills in the defaults everywhere. Like any other change, they only count after Save.
    fn reset(&mut self) {
        let before = (
            self.settings.clone(),
            lines(&self.extra_games),
            self.output_folder.clone(),
        );
        let settings = Settings::default();
        self.extra_games = String::new();
        self.output_folder = settings.output_folder.display().to_string();
        self.choosing = None; // a folder you are still choosing would change it again
        self.settings = settings;
        self.message = if self.changed() {
            "These are the defaults, also for the clips folder and your own games. Press Save to \
             use them, or Undo changes to keep yours."
        } else if let Some(warning) = &self.broken {
            warning
        } else if before
            == (
                self.settings.clone(),
                Vec::new(),
                self.output_folder.clone(),
            )
        {
            "These already are the defaults."
        } else {
            "These are the defaults again. They are saved already."
        }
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
        ui.add_space(8.0);
        parts::card(ui, |ui| {
            let about = "What a tap on the clip hotkey saves.";
            parts::tall_row(ui, "Clip length", about, |ui| {
                for (seconds, text) in CLIP_LENGTHS {
                    ui.selectable_value(&mut settings.clip_seconds, seconds, text);
                }
                let seconds = DragValue::new(&mut settings.clip_seconds);
                ui.add(seconds.range(1..=3600).suffix(" seconds"))
            });
            let about = if settings.hold_seconds == 0 {
                "Hold the clip hotkey for half a second to save more. 0 turns this off."
            } else {
                "Holding the clip hotkey for half a second saves this much."
            };
            parts::row(ui, "Hold for a longer clip", about, 110.0, |ui| {
                let seconds = DragValue::new(&mut settings.hold_seconds);
                ui.add(seconds.range(0..=3600).suffix(" seconds"))
            });
        });

        parts::header(ui, "Your files");
        parts::card(ui, |ui| {
            let about = "Every game gets its own folder in it.";
            parts::tall_row(ui, "Save clips in", about, |ui| {
                let button = Button::new("Choose...").min_size(vec2(86.0, 0.0));
                let width = ui.available_width() - 86.0 - ui.spacing().item_spacing.x;
                let field = ui.add(parts::field(&mut self.output_folder, width));
                if ui.add_enabled(self.choosing.is_none(), button).clicked() {
                    let window = ui.ctx().clone();
                    let folder = Path::new(self.output_folder.trim());
                    let choice = folder_picker::open(folder, move || window.request_repaint());
                    self.choosing = Some(choice);
                }
                field
            });
            let about = "Write what you like around the game, the date and the time.";
            parts::tall_row(ui, "Clip names", about, |ui| {
                ui.vertical(|ui| {
                    let name = &mut self.settings.clip_name;
                    let field = ui.add(parts::field(name, f32::INFINITY));
                    ui.add_space(2.0);
                    let example = if let Ok(name) = ClipName::parse(name) {
                        let example = name.fill("VALORANT", &log::now_for_file_name());
                        RichText::new(format!("For example: {example}")).weak()
                    } else {
                        let problem = clip_name_problem(name).unwrap_or_default();
                        RichText::new(problem).color(ui.visuals().error_fg_color)
                    };
                    ui.label(example.small());
                    field
                })
                .inner
            });
        });

        parts::header(ui, "Space");
        let settings = &mut self.settings;
        parts::card(ui, |ui| {
            let about = "Discord allows 20 MB for free and 50 MB with Nitro Basic.";
            parts::row(ui, "Shrink for Discord to", about, 110.0, |ui| {
                let limit = DragValue::new(&mut settings.upload_limit_mb);
                ui.add(limit.range(1..=1000).suffix(" MB"))
            });
            let about = if settings.storage_limit_gb == 0 {
                "Deletes your oldest clips for good when they take more than this. 0 keeps all."
            } else {
                "Deletes your oldest clips for good when they take more than this, not even the \
                 Recycle Bin has them. Favorites and clips you renamed always stay."
            };
            parts::row(ui, "Storage limit", about, 110.0, |ui| {
                let limit = DragValue::new(&mut settings.storage_limit_gb);
                ui.add(limit.range(0..=10_000).suffix(" GB"))
            });
        });
    }

    fn video(&mut self, ui: &mut Ui) {
        let settings = &mut self.settings;
        parts::header(ui, "Quality");
        qualities(ui, settings);
        // These three only count for "Custom", so only show them then.
        if settings.quality_preset == QualityPreset::Custom {
            parts::card(ui, |ui| {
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
            });
        }

        parts::header(ui, "Picture");
        parts::card(ui, |ui| {
            screen(ui, &self.screens, &mut settings.monitor);
            choice(
                ui,
                "Shape",
                "16:9 and 4:3 cut off the edges. Stretched is for games you play stretched, like in 4:3.",
                &mut settings.aspect_ratio,
                &[
                    (AspectRatio::Match, "Your screen's shape"),
                    (AspectRatio::Wide, "16:9"),
                    (AspectRatio::Classic, "4:3"),
                    (AspectRatio::Stretched, "Stretched to 16:9"),
                ],
            );
            parts::switch_row(
                ui,
                "Show the mouse pointer",
                "Turn it off if your game draws its own.",
                &mut settings.show_cursor,
                None,
            );
        });

        parts::header(ui, "For editing and sharing");
        parts::card(ui, |ui| {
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
        let settings = &mut self.settings;
        ui.add_space(8.0);
        parts::card(ui, |ui| {
            parts::switch_row(
                ui,
                "Record your PC's sound",
                "What you hear while you play.",
                &mut settings.game_sound,
                None,
            );
            let about = if settings.game_sound {
                match settings.pc_sound {
                    PcSound::Everything => "The game, and also music and voice chat.",
                    PcSound::NoDiscord => {
                        "Your friends are not in your clips. Discord in a browser stays in."
                    }
                    PcSound::OnlyGame => {
                        "No music and no Discord. Without a game, it is everything you hear."
                    }
                }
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
                    (PcSound::OnlyGame, "Only the game"),
                ],
            );
        });

        parts::header(ui, "Your voice");
        parts::card(ui, |ui| {
            microphone(ui, &self.microphones, &mut settings.microphone);
            // Without a microphone there is nothing to make louder.
            let on = !settings.microphone.is_empty();
            let about = if on {
                "Make it higher if the game drowns out your voice. The next clip after Save uses it."
            } else {
                "Choose a microphone first."
            };
            parts::row(ui, "Microphone volume", about, CHOICE, |ui| {
                volume(ui, &mut settings.microphone_volume, MAX_VOLUME, on)
            });
            let (name, volume) = (&settings.microphone, settings.microphone_volume);
            mic_test::row(ui, &mut self.mic_test, name, volume, CHOICE);
        });
    }

    /// Shows the page with the question if there is a new one.
    fn look_for_question(&mut self) {
        let question = ask_game::question().filter(|program| self.should_ask(program));
        if question.is_some() && question != self.question {
            self.page = Page::Games;
        }
        self.question = question;
    }

    /// Not if you turned the questions off, or if you added the game yourself in the meantime.
    fn should_ask(&self, program: &str) -> bool {
        let games = games::list(&self.saved.extra_games).unwrap_or_default();
        let known = games.iter().any(|game| game.is_called(program));
        self.broken.is_none() && self.saved.ask_about_games && !known
    }

    /// Asks about a game that Hermium doesn't know.
    fn ask(&mut self, ui: &mut Ui, program: &str) {
        parts::header(ui, "Is this a game?");
        let mut answer: Option<fn(&mut Settings, &str)> = None;
        parts::card(ui, |ui| {
            let about = "It filled your screen for a while, and Hermium doesn't know it yet. Record it \
                         from now on?";
            parts::tall_row(ui, program, about, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.add(style::main_button(ui, "Yes")).clicked() {
                        answer = Some(|settings, program| {
                            settings.extra_games.push(program.to_string());
                        });
                    }
                    if ui.button("No").clicked() {
                        answer = Some(|_, _| ());
                    }
                    if ui.button("Never ask again").clicked() {
                        answer = Some(|settings, _| settings.ask_about_games = false);
                    }
                })
                .response // not a button, or a screen reader would call it like the program
            });
        });
        if let Some(answer) = answer
            && self.answer(|settings| answer(settings, program), &Settings::file_path())
        {
            ask_game::answered();
        }
    }

    /// Saves the answer right away. Other things you changed still wait for the Save button. Returns
    /// whether it worked.
    fn answer(&mut self, change: impl Fn(&mut Settings), file: &Path) -> bool {
        let mut saved = self.saved.clone();
        change(&mut saved);
        if let Err(error) = save(&saved, file, false) {
            self.message = format!("Not saved: {error}");
            return false;
        }
        let mut games = lines(&self.extra_games);
        let new = saved.extra_games.iter().skip(self.saved.extra_games.len());
        games.extend(new.cloned());
        self.extra_games = games.join("\n");
        change(&mut self.settings);
        self.message = if saved == self.saved {
            String::new()
        } else {
            SAVED.to_string()
        };
        self.saved = saved;
        self.question = None;
        true
    }

    fn games(&mut self, ui: &mut Ui) {
        if let Some(program) = self.question.clone() {
            self.ask(ui, &program);
        }
        parts::header(ui, "When to record");
        let settings = &mut self.settings;
        // Without game detection, Hermium doesn't look for games. So everything about games is off.
        let hour = size_of(settings.video().bitrate_mbps, 3600);
        parts::card(ui, |ui| {
            parts::switch_row(
                ui,
                "Record only while a game is open",
                "When this is off, Hermium records all the time.",
                &mut settings.game_detection,
                None,
            );
            let off = "Turn on \"Record only while a game is open\" to use this";
            let off = (!settings.game_detection).then_some(off);
            parts::switch_row(
                ui,
                "Record your screen when no game is open",
                "It switches to the game when one starts. That begins a new recording, so save \
                 your clip first.",
                &mut settings.desktop_mode,
                off,
            );
            let about = format!(
                "A long recording each time you play. About {hour} an hour, and nothing deletes it \
                 for you."
            );
            parts::switch_row(
                ui,
                "Record every game from start to end",
                about,
                &mut settings.record_session,
                off,
            );
        });

        let on = settings.game_detection;
        parts::header(ui, "Your own games");
        parts::card(ui, |ui| {
            let about = "One per line, like MyGame.exe. Task Manager shows the name under Details.";
            parts::tall_row(ui, "Games that Hermium doesn't know", about, |ui| {
                ui.add_enabled(on, parts::big_field(&mut self.extra_games, 3))
            });
            let off = (!on).then_some("Turn on \"Record only while a game is open\" to use this");
            parts::switch_row(
                ui,
                "Ask about other games",
                "Once for a program that filled your screen for 3 minutes, and never while you play.",
                &mut settings.ask_about_games,
                off,
            );
        });

        parts::header(ui, "Games with their own length or quality");
        let mut games = lines(&self.extra_games);
        games.extend_from_slice(&self.games);
        per_game_card::show(ui, &mut settings.per_game, &games, on);
    }

    /// True if something is different from what is saved.
    fn changed(&self) -> bool {
        self.settings != self.saved
            || lines(&self.extra_games) != self.saved.extra_games
            || self.output_folder != self.saved.output_folder.display().to_string()
    }

    /// Goes back to what is saved.
    fn undo(&mut self) {
        let saved =
            SettingsWindow::new(self.saved.clone(), self.broken.clone().unwrap_or_default());
        self.settings = saved.settings;
        self.extra_games = saved.extra_games;
        self.output_folder = saved.output_folder;
        self.choosing = None; // a folder you are still choosing would change it again
        self.message = saved.message;
    }

    /// Why this can't be saved, if something has to be fixed first.
    fn problem(&self) -> Option<String> {
        let name = clip_name_problem(&self.settings.clip_name);
        let name = name.map(|problem| format!("Clips, \"Clip names\": {problem}"));
        name.or_else(|| hotkey_page::problem(&self.settings))
    }

    fn save(&mut self) {
        let saved = full_path(&self.output_folder).and_then(|folder| {
            let settings = Settings {
                extra_games: lines(&self.extra_games),
                output_folder: folder,
                ..self.settings.clone()
            };
            save(&settings, &Settings::file_path(), self.broken.is_some())?;
            Ok(settings)
        });
        match saved {
            Ok(settings) => {
                self.output_folder = settings.output_folder.display().to_string();
                self.saved = settings.clone();
                self.settings = settings;
                self.broken = None;
                self.message = SAVED.to_string();
            }
            Err(error) => self.message = format!("Not saved: {error}"),
        }
    }

    /// The bar at the bottom: what happened on the left, and the buttons on the right.
    fn save_row(&mut self, ui: &mut Ui) {
        let changed = self.changed();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_height(ui.spacing().interact_size.y);
            let problem = self.problem().filter(|_| changed);
            // A broken file can be replaced without changing anything first.
            let can_save = (changed || self.broken.is_some()) && problem.is_none();
            let save = if can_save {
                style::main_button(ui, "Save")
            } else {
                Button::new("Save")
            };
            let save = ui.add_enabled(can_save, save.min_size(vec2(88.0, 0.0)));
            let why = problem.as_deref().unwrap_or("Nothing to save");
            if save.on_disabled_hover_text(why).clicked() {
                self.save();
            }
            if changed && ui.button("Undo changes").clicked() {
                self.undo();
            }
            let message = if let Some(problem) = &problem {
                RichText::new(problem).color(ui.visuals().error_fg_color)
            } else if changed && (self.message.is_empty() || self.message == SAVED) {
                "Not saved yet.".into()
            } else {
                RichText::new(&self.message)
            };
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(message).wrap());
            });
        });
    }
}

/// The qualities to choose from, each with how much space it takes.
fn qualities(ui: &mut Ui, settings: &mut Settings) {
    ui.spacing_mut().item_spacing.y = 8.0;
    for (quality, name, about) in QUALITIES {
        let chosen = quality == settings.quality_preset;
        // Your own numbers only count once you choose them, so until then there is no size.
        let sizes = (chosen || quality != QualityPreset::Custom).then(|| {
            let like_this = Settings {
                quality_preset: quality,
                ..settings.clone()
            };
            let bitrate = like_this.video().bitrate_mbps;
            [
                format!("A 30-second clip: about {}", size_of(bitrate, 30)),
                format!("An hour: about {}", size_of(bitrate, 3600)),
            ]
        });
        if quality_card(ui, name, about, sizes.as_ref(), chosen).clicked() {
            settings.quality_preset = quality;
        }
    }
}

/// How much space a video of this many seconds takes, in words. The sound is a small part of it.
fn size_of(bitrate_mbps: u32, seconds: u32) -> String {
    let kilobits = u64::from(bitrate_mbps) * 1000 + SOUND_BITRATE;
    let megabytes = (kilobits * u64::from(seconds)).div_ceil(8000);
    if megabytes < 1000 {
        return format!("{megabytes} MB");
    }
    let tenths = (megabytes + 50) / 100;
    if tenths < 100 {
        format!("{}.{} GB", tenths / 10, tenths % 10)
    } else {
        format!("{} GB", (tenths + 5) / 10)
    }
}

/// One of the qualities: a round mark, its name, and on the right how much space it takes.
fn quality_card(
    ui: &mut Ui,
    name: &str,
    about: &str,
    sizes: Option<&[String; 2]>,
    chosen: bool,
) -> Response {
    // In a narrow window, the sizes go under the name.
    let narrow = ui.available_width() < 480.0;
    let height = if narrow && sizes.is_some() {
        96.0
    } else {
        58.0
    };
    let (place, card) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let words = match sizes {
        Some([clip, hour]) => format!("{name}, {about}. {clip}. {hour}."),
        None => format!("{name}, {about}"),
    };
    card.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, &words));

    let visuals = ui.visuals();
    let accent = visuals.selection;
    let painter = ui.painter();
    let fill = if chosen {
        visuals.widgets.hovered.bg_fill
    } else {
        visuals.window_fill
    };
    let border = card_border(ui, &card, chosen);
    painter.rect(place, 8.0, fill, border, StrokeKind::Inside);

    let mark = pos2(place.left() + 26.0, place.top() + 29.0);
    if chosen {
        painter.circle_filled(mark, 10.0, accent.bg_fill);
        let check = [(-3.5, 0.5), (-1.0, 3.0), (3.5, -2.5)].map(|(x, y)| mark + vec2(x, y));
        painter.line(check.to_vec(), Stroke::new(2.0, accent.stroke.color));
    } else {
        painter.circle_stroke(mark, 9.5, visuals.window_stroke);
    }

    let small = TextStyle::Small.resolve(ui.style());
    let (text, quiet) = (visuals.text_color(), visuals.weak_text_color());
    let line = |x: f32, y: f32, text: &str, font: &FontId, color| {
        painter.text(pos2(x, y), Align2::LEFT_CENTER, text, font.clone(), color);
    };
    let left = place.left() + 50.0;
    line(
        left,
        place.top() + 20.0,
        name,
        &style::thick_font(14.0),
        text,
    );
    line(left, place.top() + 39.0, about, &small, quiet);
    if let Some([clip, hour]) = sizes {
        let (x, y) = if narrow {
            (left, place.top() + 58.0)
        } else {
            (place.right() - 226.0, place.top() + 20.0)
        };
        line(x, y, clip, &small, quiet);
        line(x, y + 19.0, hour, &small, quiet);
    }
    card
}

/// The border of a card you can choose. The chosen one stands out.
fn card_border(ui: &Ui, card: &Response, chosen: bool) -> Stroke {
    let visuals = ui.visuals();
    if chosen {
        Stroke::new(2.0, visuals.selection.bg_fill)
    } else if card.has_focus() || card.hovered() {
        visuals.widgets.hovered.bg_stroke
    } else {
        Stroke::NONE
    }
}

/// The four looks to choose from, each with a small picture of its colors.
fn looks(ui: &mut Ui, chosen: &mut Look) {
    let gap = 8.0;
    let columns = if ui.available_width() < 520.0 { 2 } else { 4 };
    let all_gaps = if columns == 2 { gap } else { 3.0 * gap };
    let width = (ui.available_width() - all_gaps) / if columns == 2 { 2.0 } else { 4.0 };
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    for looks in LOOKS.chunks(columns) {
        ui.horizontal(|ui| {
            for &(look, name) in looks {
                if look_card(ui, width, look, name, look == *chosen).clicked() {
                    *chosen = look;
                }
            }
        });
    }
}

/// One of the looks: a page with two lines of text and a button, and its name.
fn look_card(ui: &mut Ui, width: f32, look: Look, name: &str, chosen: bool) -> Response {
    let (place, card) = ui.allocate_exact_size(vec2(width, 124.0), Sense::click());
    card.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, name));
    let visuals = ui.visuals();
    let border = card_border(ui, &card, chosen);
    let painter = ui.painter();
    painter.rect(place, 8.0, visuals.window_fill, border, StrokeKind::Inside);

    let colors = style::colors(look);
    let page = Rect::from_min_size(place.min + vec2(9.0, 9.0), vec2(width - 18.0, 62.0));
    let line = Stroke::new(1.0, colors.line);
    painter.rect(page, 5.0, colors.background, line, StrokeKind::Inside);
    for (top, length, height, color) in [
        (11.0, 0.52, 7.0, colors.text),
        (24.0, 0.67, 5.0, colors.quiet_text),
        (38.0, 0.25, 13.0, colors.accent),
    ] {
        let corner = page.min + vec2(11.0, top);
        let bar = Rect::from_min_size(corner, vec2(page.width() * length, height));
        painter.rect_filled(bar, 3.0, color);
    }
    let font = style::thick_font(14.0);
    let name = painter.layout(name.to_string(), font, visuals.text_color(), width - 22.0);
    let corner = pos2(place.left() + 11.0, page.bottom() + 7.0);
    painter.galley(corner, name, visuals.text_color());
    card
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

/// A slider for a volume, and the number to the right of it. Together they are `CHOICE` wide.
fn volume(ui: &mut Ui, percent: &mut u32, most: u32, on: bool) -> Response {
    parts::left_to_right(ui, |ui| {
        ui.spacing_mut().slider_width = 160.0;
        ui.spacing_mut().interact_size.x = 62.0;
        ui.add_enabled(on, Slider::new(percent, 0..=most).suffix("%"))
    })
}

/// `true` once after a change: when you let go of the mouse, or for each press of a key.
fn is_set(slider: &Response) -> bool {
    slider.drag_stopped() || (slider.changed() && !slider.dragged())
}

/// The row for how loud the ding is. You hear it when you let go of the slider.
fn ding_volume(ui: &mut Ui, percent: &mut u32, off: Option<&str>) {
    let about =
        off.unwrap_or("You hear it when you change this. 100% is as loud as Windows plays it.");
    let slider = parts::row(ui, "Ding volume", about, CHOICE, |ui| {
        volume(ui, percent, MAX_DING, off.is_none())
    });
    if is_set(&slider) {
        ding::use_volume(*percent);
        ding::play(Sound::Saved);
    }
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

/// The names of the games Hermium knows by itself, from A to Z.
fn known_games() -> Vec<String> {
    let games = games::list(&[]).unwrap_or_default();
    let mut names: Vec<String> = games.into_iter().map(|game| game.name).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Why clips can't have this name, in the words of the window.
fn clip_name_problem(name: &str) -> Option<String> {
    let problem = ClipName::parse(name).err()?.to_string();
    Some(format!("{}.", problem.replace("clip_name", "The name")))
}

/// The lines of `text`, without empty ones and without spaces around them.
fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToString::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{ExtraHotkey, GameSettings};

    #[test]
    fn the_ding_plays_once_when_you_let_go() {
        use egui::Event;
        let window = egui::Context::default();
        let mut percent = 100;
        let mut frame = |events: Vec<Event>| {
            let (mut set, mut place) = (false, Rect::NOTHING);
            let input = egui::RawInput {
                events,
                ..egui::RawInput::default()
            };
            window
                .run_ui(input, |ui| {
                    let slider = volume(ui, &mut percent, MAX_DING, true);
                    (set, place) = (set || is_set(&slider), slider.rect);
                })
                .drop_without_applying_deltas();
            (set, place, percent)
        };
        let (set, place, _) = frame(Vec::new());
        assert!(!set);
        let button = |at, pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let at = |x| pos2(place.left() + x, place.center().y);

        // Drag it: nothing yet, and then once.
        frame(vec![Event::PointerMoved(at(40.0))]);
        let (set, _, pressed) = frame(vec![button(at(40.0), true)]);
        assert!(!set && pressed < 100, "{pressed}");
        let (set, _, dragged) = frame(vec![Event::PointerMoved(at(60.0))]);
        assert!(!set && dragged > pressed, "{dragged}");
        assert!(frame(vec![button(at(60.0), false)]).0);
        assert!(!frame(Vec::new()).0);

        // One quick click does the same.
        assert!(!frame(vec![button(at(20.0), true)]).0);
        let (set, _, clicked) = frame(vec![button(at(20.0), false)]);
        assert!(set && clicked < pressed, "{clicked}");
        assert!(!frame(Vec::new()).0);
    }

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
    fn sizes_are_easy_to_read() {
        assert_eq!(size_of(12, 30), "46 MB");
        assert_eq!(size_of(12, 3600), "5.5 GB");
        assert_eq!(size_of(5, 3600), "2.3 GB");
        assert_eq!(size_of(30, 3600), "14 GB");
        assert_eq!(size_of(1, 1), "1 MB"); // never nothing
        assert_eq!(size_of(200, 3600), "90 GB");
    }

    #[test]
    fn a_problem_has_to_be_fixed_before_saving() {
        let mut window = SettingsWindow::new(Settings::default(), String::new());
        assert_eq!(window.problem(), None);
        window.settings.clip_name = "{game} {date}".to_string();
        let problem = window.problem().unwrap();
        assert!(
            problem.contains("The name needs {date} and {time}"),
            "{problem}"
        );
        window.undo();
        window.settings.hotkey = String::new();
        assert!(window.problem().unwrap().contains("Save a clip"));
    }

    #[test]
    fn all_known_games_have_a_name() {
        let games = known_games();
        assert!(games.len() > 100);
        assert!(games.iter().any(|game| game == "VALORANT"));
    }

    #[test]
    fn undo_goes_back_to_what_is_saved() {
        let settings = Settings {
            extra_games: vec!["A.exe".to_string()],
            ..Settings::default()
        };
        let changes: [fn(&mut SettingsWindow); 4] = [
            |window| window.settings.clip_seconds = 99,
            |window| window.extra_games.push_str("\nB.exe"),
            |window| window.output_folder = "Clips".to_string(),
            SettingsWindow::reset,
        ];
        for change in changes {
            let mut window = SettingsWindow::new(settings.clone(), String::new());
            window.page = Page::Games;
            assert!(!window.changed());
            change(&mut window);
            assert!(window.changed());
            window.undo();
            assert!(!window.changed());
            assert_eq!(window.settings, settings);
            assert_eq!(window.extra_games, "A.exe");
            assert_eq!(window.page, Page::Games); // you stay where you are
        }
    }

    #[test]
    fn undo_keeps_the_warning_about_a_broken_file() {
        let mut window = SettingsWindow::broken("Careful!".to_string());
        window.settings.clip_seconds = 99;
        window.message = "Something else".to_string();
        window.undo();
        assert_eq!(window.message, "Careful!");
        assert_eq!(window.broken.as_deref(), Some("Careful!"));
    }

    #[test]
    fn reset_says_what_it_did() {
        let mut window = SettingsWindow::new(Settings::default(), String::new());
        window.reset();
        assert_eq!(window.message, "These already are the defaults.");
        window.settings.clip_seconds = 99; // a change that isn't saved
        window.reset();
        assert!(window.message.contains("the defaults again"));

        let mut window = SettingsWindow::broken("Careful!".to_string());
        window.reset(); // Save would still replace the damaged file
        assert_eq!(window.message, "Careful!");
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
        // Every page, in a window with and without room for the list on the left.
        let sizes = [vec2(900.0, 760.0), vec2(420.0, 320.0)];
        let all = sizes
            .iter()
            .flat_map(|&size| Page::ALL.map(|page| (size, page)));
        for ((size, page), (on, preset)) in all.flat_map(|one| {
            [
                (true, QualityPreset::Standard),
                (false, QualityPreset::Custom),
            ]
            .map(|two| (one, two))
        }) {
            let settings = Settings {
                quality_preset: preset,
                // Also when this is off: what is gray then must stay what it was.
                game_detection: on,
                desktop_mode: true,
                record_session: true,
                switch_hotkey: "Alt+F5".to_string(),
                extra_hotkeys: vec![
                    ExtraHotkey {
                        hotkey: "Alt+F6".to_string(),
                        seconds: 15,
                    },
                    ExtraHotkey {
                        hotkey: "Alt+F3".to_string(),
                        seconds: 90,
                    },
                ],
                extra_games: vec!["A.exe".to_string()],
                per_game: vec![
                    GameSettings {
                        game: "A.exe".to_string(),
                        clip_seconds: Some(60),
                        quality_preset: None,
                    },
                    // A game that Hermium doesn't know, with a length that isn't in the list.
                    GameSettings {
                        game: "Old game".to_string(),
                        clip_seconds: Some(77),
                        quality_preset: Some(QualityPreset::High),
                    },
                ],
                microphone: "Not connected".to_string(),
                microphone_volume: 123,
                ..Settings::default()
            };
            let mut window = SettingsWindow::new(settings.clone(), String::new());
            window.page = page;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
                ..egui::RawInput::default()
            };
            egui::Context::default()
                .run_ui(input, |ui| window.show(ui))
                .drop_without_applying_deltas();
            assert_eq!(window.settings, settings);
            assert_eq!(window.extra_games, "A.exe");
            assert!(!window.changed());
        }
    }

    #[test]
    fn an_old_question_goes_away() {
        let ask = |settings| SettingsWindow::new(settings, String::new()).should_ask("New.exe");
        assert!(ask(Settings::default()));
        assert!(!ask(Settings {
            extra_games: vec!["new".to_string()],
            ..Settings::default()
        }));
        assert!(!ask(Settings {
            ask_about_games: false,
            ..Settings::default()
        }));
        assert!(!SettingsWindow::new(Settings::default(), String::new()).should_ask("cs2.exe"));
        assert!(!SettingsWindow::broken("Careful!".to_string()).should_ask("New.exe"));
    }

    #[test]
    fn an_answer_is_saved_without_your_other_changes() {
        let folder = std::env::temp_dir().join(format!("hermium-answer-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("settings.json");
        let settings = Settings {
            extra_games: vec!["A.exe".to_string()],
            ..Settings::default()
        };
        let mut window = SettingsWindow::new(settings, String::new());
        window.question = Some("B.exe".to_string());
        window.settings.clip_seconds = 77; // not saved yet
        window.extra_games.push_str("\nMine.exe"); // the same

        let yes = |settings: &mut Settings| settings.extra_games.push("B.exe".to_string());
        assert!(window.answer(yes, &file));
        let text = std::fs::read_to_string(&file).unwrap();
        let on_disk = Settings::from_json(&text).unwrap();
        assert_eq!(on_disk.extra_games, ["A.exe", "B.exe"]);
        assert_ne!(on_disk.clip_seconds, 77);
        assert_eq!(window.extra_games, "A.exe\nMine.exe\nB.exe");
        assert_eq!(window.settings.clip_seconds, 77);
        assert!(window.changed());
        assert_eq!(window.question, None);
        window.undo();
        assert_eq!(window.extra_games, "A.exe\nB.exe");
        assert!(!window.changed());

        // "No" changes nothing, so there is nothing to tell.
        window.question = Some("C.exe".to_string());
        assert!(window.answer(|_| (), &file));
        assert!(!window.changed() && window.message.is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
