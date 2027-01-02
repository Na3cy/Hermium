//! Hermium's settings, saved in a small text file you can edit.
//!
//! The file lives at `%APPDATA%\Hermium\settings.json`
//! (paste that into File Explorer's address bar to find it). Open it with
//! Notepad, change a number, save, and run Hermium again.
//!
//! If the file does not exist yet, Hermium creates it with the defaults below.

use crate::clip_name::{self, ClipName, ClipNameError};
use crate::games;
use crate::hotkey::{Hotkey, HotkeyError};
use crate::sound::Volumes;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The loudest you can make the microphone, in percent.
pub const MAX_VOLUME: u32 = 1000;
/// The same for Discord. Your friends are loud enough by themselves.
pub const MAX_DISCORD_VOLUME: u32 = 200;

/// Everything you can change. Each field becomes one entry in settings.json.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(default)] // if a line is missing from the file, use the default for it
#[allow(clippy::struct_excessive_bools)] // each one is an on/off switch in settings.json
pub struct Settings {
    /// How many seconds a saved clip contains (the last N seconds before you press the hotkey).
    pub clip_seconds: u32,
    /// The keyboard shortcut that saves a clip, for example "Alt+F8" or "Ctrl+Shift+S".
    pub hotkey: String,
    /// How many seconds a clip contains if you hold the hotkey for half a second instead of
    /// tapping it. 0 turns this off, so the hotkey always saves `clip_seconds`.
    pub hold_seconds: u32,
    /// The shortcut that saves a screenshot (a PNG picture), for example "Alt+F7".
    /// Leave it empty ("") to turn screenshots off.
    pub screenshot_hotkey: String,
    /// The shortcut that records the game in front right away, if another one is recorded. Leave it
    /// empty ("") to turn it off. Hermium also does it by itself after about 20 seconds.
    pub switch_hotkey: String,
    /// The shortcut that starts a long recording, for example of a whole match, and stops it again.
    /// Leave it empty ("") to turn it off.
    pub record_hotkey: String,
    /// Keep everything from the start of a game until it closes, as a long recording that starts by itself.
    pub record_session: bool,
    /// The shortcut that marks a moment while a long recording runs. In the video it is a chapter.
    /// Leave it empty ("") to turn it off.
    pub bookmark_hotkey: String,
    /// The shortcut that pauses the recording, and goes on with it when you press it again. Leave it
    /// empty ("") to turn it off.
    pub pause_hotkey: String,
    /// The shortcut that copies the last clip, so you can paste it in Discord. A clip that is too big
    /// is shrunk first. Leave it empty ("") to turn it off.
    pub copy_hotkey: String,
    /// The shortcut that turns the microphone off, and on again when you press it again. Leave it empty
    /// ("") to turn it off.
    pub microphone_hotkey: String,
    /// More clip hotkeys, each with its own length, for example a short one for quick moments.
    pub extra_hotkeys: Vec<ExtraHotkey>,
    /// Record only while a game from the list is running. Turn it off to record all the time.
    pub game_detection: bool,
    /// Record your screen while no listed game is running, and the game once one starts. Without
    /// `game_detection` it makes no difference, because then the screen is always recorded.
    pub desktop_mode: bool,
    /// Your own games to add to the list, by program name, for example `["MyGame.exe"]`.
    /// You can find the name in Task Manager, on the Details tab.
    pub extra_games: Vec<String>,
    /// Games that get their own clip length or quality.
    pub per_game: Vec<GameSettings>,
    /// "low", "standard", "high" or "custom". Custom uses `resolution`, `fps` and
    /// `bitrate_mbps` below; the other presets ignore those three.
    pub quality_preset: QualityPreset,
    /// Custom only: "native" (your screen's size), "720p", "1080p", "1440p" or "2160p".
    pub resolution: Resolution,
    /// The shape of clips: "match" (the shape of your screen), "16:9" or "4:3". A shape that is not
    /// the screen's cuts the same amount off both sides, or off the top and the bottom.
    pub aspect_ratio: AspectRatio,
    /// Custom only: frames per second. 30 is smooth, 60 is very smooth, 120+ for fast games.
    pub fps: u32,
    /// Custom only: how much data per second, in megabits. More means sharper and bigger files.
    pub bitrate_mbps: u32,
    /// "constant" or "variable" frame rate (see `FrameRateMode`).
    pub frame_rate_mode: FrameRateMode,
    /// Show the mouse pointer in recordings.
    pub show_cursor: bool,
    /// The colors of the windows and the popups.
    pub look: Look,
    /// Show small popups, for example when a clip is saved.
    pub show_popups: bool,
    /// Ding when a clip or screenshot is saved while a game is in real fullscreen, where the
    /// popup can't be shown.
    pub clip_sound: bool,
    /// Record the sound of the PC: the game and everything else you hear.
    pub game_sound: bool,
    /// Which sound of the PC: `everything`, `no_discord` or `only_game` (see `PcSound`).
    pub pc_sound: PcSound,
    /// Record the Discord app on a track of its own, so you can mute your friends later.
    pub discord_track: bool,
    /// How loud your friends are in clips then, in percent. Used when a clip is saved.
    pub discord_volume: u32,
    /// The microphone to record: "default" for the one Windows uses, "calls" for the one Windows
    /// uses for calls, or its name, for example "Microphone (USB Audio)". Empty ("") means your
    /// voice is not recorded.
    pub microphone: String,
    /// How loud your microphone is in clips, in percent: 100 is how it sounds by itself, 200 is
    /// twice as strong. Used when a clip is saved, so it also counts for what was just recorded.
    pub microphone_volume: u32,
    /// Video format: "h264", "h265" or "av1".
    pub codec: Codec,
    /// Which screen to record: 0 is your main screen, 1 the next one, and so on.
    pub monitor: u32,
    /// Folder where videos are saved.
    pub output_folder: PathBuf,
    /// What new clips are called. Hermium fills in `{game}`, `{date}` and `{time}`.
    pub clip_name: String,
    /// "Shrink last clip" makes a file of at most this many megabytes. Discord allows 20 for
    /// free, 50 with Nitro Basic and up to 1000 with Nitro (checked in December 2026).
    pub upload_limit_mb: u32,
    /// When a clip is saved and all clips together are over this many gigabytes, the oldest ones
    /// are deleted for good. 0 means no limit. Favorites and clips you renamed don't count and always stay.
    pub storage_limit_gb: u32,
    /// Start Hermium automatically when you sign in to Windows.
    pub start_with_windows: bool,
    /// Ask GitHub once a day if there is a new version of Hermium, and tell you about it.
    /// Off by default, because Hermium only goes online if you want it to.
    pub tell_new_version: bool,
}

/// The video formats Hermium can record in. Newer formats can look better for the same
/// file size, but older devices and apps may not play them.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")] // written as "h264", "h265", "av1" in settings.json
pub enum Codec {
    /// Plays everywhere: phones, Discord, every video app. The safe choice.
    #[default]
    H264,
    /// Often smaller files than H.264 for the same picture. Plays on most modern
    /// devices, but some older ones and some Apple apps may refuse it.
    H265,
    /// The newest format. Needs an RTX 40 series card or newer to record, and some
    /// apps cannot play it yet. File size depends on the quality setting, so it is not
    /// always smaller.
    Av1,
}

impl Codec {
    /// The name of FFmpeg's encoder that makes this format on an NVIDIA graphics card.
    pub fn nvidia_encoder(self) -> &'static str {
        match self {
            Codec::H264 => "h264_nvenc",
            Codec::H265 => "hevc_nvenc",
            Codec::Av1 => "av1_nvenc",
        }
    }

    /// How people write it.
    pub fn name(self) -> &'static str {
        match self {
            Codec::H264 => "H.264",
            Codec::H265 => "H.265",
            Codec::Av1 => "AV1",
        }
    }

    /// The label to put on the video inside an MP4, if the default one is a problem.
    /// Apple players only accept H.265 labelled "hvc1", not FFmpeg's default "hev1".
    pub fn mp4_tag(self) -> Option<&'static str> {
        match self {
            Codec::H265 => Some("hvc1"),
            Codec::H264 | Codec::Av1 => None,
        }
    }
}

/// Ready-made quality levels, so you don't have to pick numbers yourself.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")] // written as "low", "standard", "high", "custom"
pub enum QualityPreset {
    /// 720p, 30 fps, 5 Mbps: small files, fine for sharing.
    Low,
    /// 1080p, 60 fps, 12 Mbps: a good balance. The default.
    #[default]
    Standard,
    /// Your screen's own size, 60 fps, 30 Mbps: the sharpest, biggest files.
    High,
    /// Use the `resolution`, `fps` and `bitrate_mbps` settings.
    Custom,
}

/// One more clip hotkey, and how many seconds it saves.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ExtraHotkey {
    /// The keyboard shortcut, for example "Alt+F9".
    pub hotkey: String,
    /// How many seconds the clip contains.
    pub seconds: u32,
}

/// What is different while one game is recorded. What is left out stays as in the other settings.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GameSettings {
    /// The game, by the name Hermium shows for it, for example "VALORANT" or "MyGame.exe".
    pub game: String,
    /// How many seconds a saved clip contains.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality_preset: Option<QualityPreset>,
}

impl GameSettings {
    /// Whether this is about `game`. Its folder name counts too, so `MyGame` is the same as
    /// `MyGame.exe`. Capital letters don't matter.
    pub fn is_for(&self, game: &str) -> bool {
        games::folder_name(&self.game).eq_ignore_ascii_case(&games::folder_name(game))
    }
}

/// How many pixels high a recording is. The width comes from `AspectRatio`.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Resolution {
    /// The size of your screen, unchanged.
    #[default]
    #[serde(rename = "native")]
    Native,
    #[serde(rename = "720p")]
    P720,
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "1440p")]
    P1440,
    #[serde(rename = "2160p")]
    P2160,
}

impl Resolution {
    /// Height in pixels, or `None` for "keep the screen's size".
    pub fn height(self) -> Option<u32> {
        match self {
            Resolution::Native => None,
            Resolution::P720 => Some(720),
            Resolution::P1080 => Some(1080),
            Resolution::P1440 => Some(1440),
            Resolution::P2160 => Some(2160),
        }
    }
}

/// The shape of a recording.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AspectRatio {
    /// The shape of the screen, so there are never black bars.
    #[default]
    #[serde(rename = "match")]
    Match,
    /// 16:9, the shape of most screens.
    #[serde(rename = "16:9")]
    Wide,
    /// 4:3, the shape of old TVs.
    #[serde(rename = "4:3")]
    Classic,
}

impl AspectRatio {
    /// Width and height of the shape, or `None` for the shape of the screen.
    pub fn ratio(self) -> Option<(u64, u64)> {
        match self {
            AspectRatio::Match => None,
            AspectRatio::Wide => Some((16, 9)),
            AspectRatio::Classic => Some((4, 3)),
        }
    }
}

/// The video numbers a recording actually uses, after applying the preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Video {
    pub resolution: Resolution,
    pub fps: u32,
    pub bitrate_mbps: u32,
}

/// The colors of Hermium's windows and popups, see `style.rs`.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")] // written as "gray", "ink" and so on in settings.json
pub enum Look {
    /// Space gray and wing green. It took the place of "black", which old files can still have.
    #[default]
    #[serde(alias = "black")]
    Gray,
    /// Ink blue and wing green.
    Ink,
    /// Deep pine and white wing.
    Pine,
    /// Plum and honey.
    Plum,
}

/// How frames are timed in a recording.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")] // written as "constant" or "variable" in settings.json
pub enum FrameRateMode {
    /// Always exactly `fps` frames per second. Best for video editors. The safe choice.
    #[default]
    Constant,
    /// A new frame only when something on screen changes. Smaller files when little
    /// moves, but some video editors handle it badly.
    Variable,
}

/// Which sound of the PC is in your clips.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")] // written as "everything", "no_discord" or "only_game"
pub enum PcSound {
    /// All you hear: the game, music and voice chat.
    #[default]
    Everything,
    /// All you hear, except the Discord app.
    NoDiscord,
    /// Only the game that is recorded. Without a game, all you hear.
    OnlyGame,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            clip_seconds: 30,
            hotkey: "Alt+F8".to_string(),
            hold_seconds: 0,
            screenshot_hotkey: "Alt+F7".to_string(),
            switch_hotkey: String::new(),
            record_hotkey: String::new(),
            record_session: false,
            bookmark_hotkey: String::new(),
            pause_hotkey: String::new(),
            copy_hotkey: String::new(),
            microphone_hotkey: String::new(),
            extra_hotkeys: Vec::new(),
            game_detection: true,
            desktop_mode: false,
            extra_games: Vec::new(),
            per_game: Vec::new(),
            quality_preset: QualityPreset::default(),
            resolution: Resolution::default(),
            aspect_ratio: AspectRatio::default(),
            fps: 60,
            bitrate_mbps: 20,
            frame_rate_mode: FrameRateMode::default(),
            show_cursor: true,
            look: Look::default(),
            show_popups: true,
            clip_sound: true,
            game_sound: true,
            pc_sound: PcSound::default(),
            discord_track: false,
            discord_volume: 100,
            microphone: String::new(), // nobody is recorded without choosing it
            microphone_volume: 100,
            codec: Codec::default(),
            monitor: 0,
            output_folder: home_folder().join("Videos").join("Hermium"),
            clip_name: clip_name::DEFAULT.to_string(),
            upload_limit_mb: 20,
            storage_limit_gb: 0,
            start_with_windows: false,
            tell_new_version: false,
        }
    }
}

/// What can go wrong with the settings file.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// The file or its folder could not be read or written.
    #[error("could not access {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The file is not valid JSON, or a value has the wrong type.
    #[error("settings.json has a typo ({0}). Fix it, or delete the file to get the defaults back")]
    Parse(#[from] serde_json::Error),
    /// The hotkey text is not valid.
    #[error(transparent)]
    Hotkey(#[from] HotkeyError),
    /// Clips can't have a name like this.
    #[error(transparent)]
    ClipName(#[from] ClipNameError),
    /// Two hotkeys are the same key.
    #[error("every hotkey must be a different key")]
    SameHotkey,
    /// A game has no name, or is there twice.
    #[error("every entry in per_game needs a different game")]
    SameGame,
    /// A number is outside the allowed range.
    #[error("{name} must be between {min} and {max}")]
    OutOfRange {
        name: &'static str,
        min: u32,
        max: u32,
    },
    /// The clips folder is not a full path.
    #[error("output_folder must be a full path, like D:\\Clips")]
    RelativeFolder,
}

impl Settings {
    /// Where settings.json lives.
    pub fn file_path() -> PathBuf {
        std::env::var("APPDATA")
            .map_or_else(|_| home_folder(), PathBuf::from)
            .join("Hermium")
            .join("settings.json")
    }

    /// Reads settings.json. Creates it with defaults the first time.
    pub fn load() -> Result<Settings, SettingsError> {
        let path = Settings::file_path();

        if !path.exists() {
            let defaults = Settings::default();
            defaults.save(&path)?;
            return Ok(defaults);
        }

        let text = std::fs::read_to_string(&path).map_err(|source| SettingsError::Io {
            path: path.clone(),
            source,
        })?;
        Settings::from_json(&text)
    }

    /// Turns the text of settings.json into `Settings`, and checks the numbers make sense.
    pub fn from_json(text: &str) -> Result<Settings, SettingsError> {
        // Some editors add an invisible marker (a "BOM") at the start of the file. Skip it.
        let text = text.trim_start_matches('\u{feff}');
        let settings: Settings = serde_json::from_str(text)?;
        settings.check()?;
        Ok(settings)
    }

    /// Checks the settings and writes them to `path`, nicely spaced out so it is easy to read.
    /// Writes a new file first and then swaps the two, so a power cut can't leave half a file.
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        self.check()?;
        let io_error = |source| SettingsError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(io_error)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        let new = path.with_extension("json.new");
        let mut file = File::create(&new).map_err(io_error)?;
        file.write_all(text.as_bytes()).map_err(io_error)?;
        file.sync_all().map_err(io_error)?; // wait until it is really on the disk
        drop(file);
        std::fs::rename(&new, path).map_err(io_error)
    }

    /// The resolution, fps and bitrate to record with: from the preset, or your own for "custom".
    pub fn video(&self) -> Video {
        let (resolution, fps, bitrate_mbps) = match self.quality_preset {
            QualityPreset::Low => (Resolution::P720, 30, 5),
            QualityPreset::Standard => (Resolution::P1080, 60, 12),
            QualityPreset::High => (Resolution::Native, 60, 30),
            QualityPreset::Custom => (self.resolution, self.fps, self.bitrate_mbps),
        };
        Video {
            resolution,
            fps,
            bitrate_mbps,
        }
    }

    /// Whether Discord gets a track of its own. Not if you left it out.
    pub fn has_discord_track(&self) -> bool {
        self.game_sound && self.discord_track && self.pc_sound != PcSound::NoDiscord
    }

    /// How loud the sounds are in clips.
    pub fn volumes(&self) -> Volumes {
        Volumes {
            discord: self.discord_volume,
            microphone: self.microphone_volume,
        }
    }

    /// What new clips are called. `check` made sure that `clip_name` can be used.
    pub fn names(&self) -> ClipName {
        ClipName::parse(&self.clip_name).unwrap_or_default()
    }

    /// These settings with what is different for `game`, which can also be the name of its folder.
    pub fn for_game(&self, game: &str) -> Settings {
        let mut settings = self.clone();
        let own = self.per_game.iter().find(|own| own.is_for(game));
        // It is empty if no game was looked for.
        if let Some(own) = own.filter(|_| !game.is_empty()) {
            settings.clip_seconds = own.clip_seconds.unwrap_or(self.clip_seconds);
            settings.quality_preset = own.quality_preset.unwrap_or(self.quality_preset);
        }
        settings
    }

    /// The longest clip any hotkey saves, so the recording keeps at least that much.
    pub fn longest_clip(&self) -> u32 {
        let extras = self.extra_hotkeys.iter().map(|extra| extra.seconds);
        extras.fold(self.clip_seconds.max(self.hold_seconds), u32::max)
    }

    /// Catches numbers that make no sense, with a friendly message.
    fn check(&self) -> Result<(), SettingsError> {
        let ranges = [
            ("clip_seconds", self.clip_seconds, 1, 3600),
            ("hold_seconds", self.hold_seconds, 0, 3600),
            ("fps", self.fps, 1, 240),
            ("bitrate_mbps", self.bitrate_mbps, 1, 200),
            ("discord_volume", self.discord_volume, 0, MAX_DISCORD_VOLUME),
            ("microphone_volume", self.microphone_volume, 0, MAX_VOLUME),
            ("upload_limit_mb", self.upload_limit_mb, 1, 1000),
            ("storage_limit_gb", self.storage_limit_gb, 0, 10_000),
        ];
        for (name, value, min, max) in ranges {
            if !(min..=max).contains(&value) {
                return Err(SettingsError::OutOfRange { name, min, max });
            }
        }
        ClipName::parse(&self.clip_name)?;
        // Every key may do only one thing.
        let mut keys = vec![Hotkey::parse(&self.hotkey)?];
        for key in [
            &self.screenshot_hotkey,
            &self.switch_hotkey,
            &self.record_hotkey,
            &self.bookmark_hotkey,
            &self.pause_hotkey,
            &self.copy_hotkey,
            &self.microphone_hotkey,
        ] {
            if !key.is_empty() {
                keys.push(Hotkey::parse(key)?);
            }
        }
        for extra in &self.extra_hotkeys {
            if !(1..=3600).contains(&extra.seconds) {
                return Err(SettingsError::OutOfRange {
                    name: "extra_hotkeys seconds",
                    min: 1,
                    max: 3600,
                });
            }
            keys.push(Hotkey::parse(&extra.hotkey)?);
        }
        for (at, key) in keys.iter().enumerate() {
            if keys[..at].contains(key) {
                return Err(SettingsError::SameHotkey);
            }
        }
        self.check_games()?;
        // Otherwise clips would end up next to `hermium.exe` or in a folder of Windows.
        if !self.output_folder.is_absolute() {
            return Err(SettingsError::RelativeFolder);
        }
        Ok(())
    }

    fn check_games(&self) -> Result<(), SettingsError> {
        for (at, own) in self.per_game.iter().enumerate() {
            let before = &self.per_game[..at];
            if own.game.trim().is_empty() || before.iter().any(|other| other.is_for(&own.game)) {
                return Err(SettingsError::SameGame);
            }
            if own.clip_seconds.is_some_and(|s| !(1..=3600).contains(&s)) {
                return Err(SettingsError::OutOfRange {
                    name: "per_game clip_seconds",
                    min: 1,
                    max: 3600,
                });
            }
        }
        Ok(())
    }
}

/// Your user folder, for example `C:\Users\you`.
fn home_folder() -> PathBuf {
    std::env::var("USERPROFILE").map_or_else(|_| PathBuf::from("."), PathBuf::from)
}

// Tests: small programs that check our code still does what we expect.
// Run them all with `cargo test`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        assert!(Settings::default().check().is_ok());
    }

    #[test]
    fn a_game_can_have_its_own_length_and_quality() {
        let settings = Settings::from_json(
            r#"{ "clip_seconds": 20, "per_game": [
                { "game": "valorant", "clip_seconds": 60, "quality_preset": "high" },
                { "game": "MyGame.exe", "clip_seconds": 15 }
            ] }"#,
        )
        .unwrap();
        let of = |game| {
            let settings = settings.for_game(game);
            (settings.clip_seconds, settings.quality_preset)
        };
        assert_eq!(of("VALORANT"), (60, QualityPreset::High));
        assert_eq!(of("MyGame.exe"), (15, QualityPreset::Standard));
        assert_eq!(of("MyGame"), (15, QualityPreset::Standard)); // the name of its folder
        assert_eq!(of("Minecraft"), (20, QualityPreset::Standard));
        assert_eq!(of(""), (20, QualityPreset::Standard)); // no game
    }

    #[test]
    fn per_game_that_make_no_sense_are_rejected() {
        let error = |text: &str| {
            let text = format!(r#"{{ "per_game": [{text}] }}"#);
            Settings::from_json(&text).unwrap_err()
        };
        let twice = r#"{ "game": "MyGame" }, { "game": "mygame.exe" }"#;
        assert!(matches!(error(twice), SettingsError::SameGame));
        assert!(matches!(
            error(r#"{ "game": " " }"#),
            SettingsError::SameGame
        ));
        let too_short = r#"{ "game": "VALORANT", "clip_seconds": 0 }"#;
        assert!(matches!(error(too_short), SettingsError::OutOfRange { .. }));
    }

    #[test]
    fn missing_lines_use_defaults() {
        let settings = Settings::from_json(r#"{ "fps": 120 }"#).unwrap();
        assert_eq!(settings.fps, 120);
        assert_eq!(settings.clip_seconds, Settings::default().clip_seconds);
    }

    #[test]
    fn file_with_bom_is_read() {
        let settings = Settings::from_json("\u{feff}{ \"clip_seconds\": 10 }").unwrap();
        assert_eq!(settings.clip_seconds, 10);
    }

    #[test]
    fn bad_numbers_are_rejected() {
        assert!(Settings::from_json(r#"{ "fps": 0 }"#).is_err());
        assert!(Settings::from_json(r#"{ "clip_seconds": 0 }"#).is_err());
        assert!(Settings::from_json(r#"{ "bitrate_mbps": 0 }"#).is_err());
        assert!(Settings::from_json(r#"{ "microphone_volume": 1001 }"#).is_err());
        assert!(Settings::from_json(r#"{ "discord_volume": 201 }"#).is_err());
        assert!(Settings::from_json(r#"{ "hotkey": "Banana" }"#).is_err());
        assert!(Settings::from_json(r#"{ "screenshot_hotkey": "Banana" }"#).is_err());
    }

    #[test]
    fn codec_is_read_from_the_file() {
        assert_eq!(Settings::default().codec, Codec::H264);
        let settings = Settings::from_json(r#"{ "codec": "av1" }"#).unwrap();
        assert_eq!(settings.codec, Codec::Av1);
        assert_eq!(settings.codec.nvidia_encoder(), "av1_nvenc");
        assert_eq!(Codec::H265.mp4_tag(), Some("hvc1"));
        assert_eq!(Codec::H264.mp4_tag(), None);
        assert!(Settings::from_json(r#"{ "codec": "mp3" }"#).is_err());
    }

    #[test]
    fn screenshot_hotkey_can_be_off_but_not_the_same_key() {
        assert_eq!(Settings::default().screenshot_hotkey, "Alt+F7");
        let off = Settings::from_json(r#"{ "screenshot_hotkey": "" }"#).unwrap();
        assert_eq!(off.screenshot_hotkey, "");
        let same = Settings::from_json(r#"{ "switch_hotkey": "F9", "screenshot_hotkey": "f9" }"#);
        assert!(matches!(same, Err(SettingsError::SameHotkey)));
        let same = Settings::from_json(r#"{ "pause_hotkey": "F9", "bookmark_hotkey": "f9" }"#);
        assert!(matches!(same, Err(SettingsError::SameHotkey)));
        let same = Settings::from_json(r#"{ "copy_hotkey": "F9", "pause_hotkey": "f9" }"#);
        assert!(matches!(same, Err(SettingsError::SameHotkey)));
        let same = Settings::from_json(r#"{ "microphone_hotkey": "F9", "copy_hotkey": "f9" }"#);
        assert!(matches!(same, Err(SettingsError::SameHotkey)));
        let same = Settings::from_json(r#"{ "bookmark_hotkey": "F9", "record_hotkey": "f9" }"#);
        assert!(matches!(same, Err(SettingsError::SameHotkey)));
        let same = Settings::from_json(r#"{ "record_hotkey": "F9", "switch_hotkey": "f9" }"#);
        assert!(matches!(same, Err(SettingsError::SameHotkey)));
        let same = Settings::from_json(r#"{ "hotkey": "F9", "screenshot_hotkey": "f9" }"#);
        assert!(matches!(same, Err(SettingsError::SameHotkey)));
    }

    #[test]
    fn holding_is_off_until_you_give_it_a_length() {
        let old = Settings::from_json(r#"{ "clip_seconds": 30 }"#).unwrap();
        assert_eq!(old.hold_seconds, 0);
        assert_eq!(old.longest_clip(), 30);

        let on = Settings::from_json(r#"{ "clip_seconds": 30, "hold_seconds": 120 }"#).unwrap();
        assert_eq!(on.longest_clip(), 120); // so the recording keeps enough
        assert!(Settings::from_json(r#"{ "hold_seconds": 3601 }"#).is_err());
    }

    #[test]
    fn extra_hotkeys_are_read_and_checked() {
        let settings = Settings::from_json(
            r#"{ "clip_seconds": 30, "extra_hotkeys": [{ "hotkey": "Alt+F9", "seconds": 120 }] }"#,
        )
        .unwrap();
        assert_eq!(settings.extra_hotkeys[0].hotkey, "Alt+F9");
        assert_eq!(settings.longest_clip(), 120);
        assert_eq!(Settings::default().longest_clip(), 30);

        let same = r#"{ "extra_hotkeys": [{ "hotkey": "alt+f8", "seconds": 15 }] }"#;
        assert!(matches!(
            Settings::from_json(same),
            Err(SettingsError::SameHotkey)
        ));
        let zero = r#"{ "extra_hotkeys": [{ "hotkey": "Alt+F9", "seconds": 0 }] }"#;
        assert!(Settings::from_json(zero).is_err());
    }

    #[test]
    fn cursor_and_frame_rate_mode_are_read_from_the_file() {
        let defaults = Settings::default();
        assert!(defaults.show_cursor);
        assert_eq!(defaults.frame_rate_mode, FrameRateMode::Constant);

        let settings =
            Settings::from_json(r#"{ "show_cursor": false, "frame_rate_mode": "variable" }"#)
                .unwrap();
        assert!(!settings.show_cursor);
        assert_eq!(settings.frame_rate_mode, FrameRateMode::Variable);
        assert!(Settings::from_json(r#"{ "frame_rate_mode": "fast" }"#).is_err());
    }

    #[test]
    fn the_pc_sound_is_read_from_the_file() {
        assert_eq!(Settings::default().pc_sound, PcSound::Everything);
        let settings = Settings::from_json(r#"{ "pc_sound": "no_discord" }"#).unwrap();
        assert_eq!(settings.pc_sound, PcSound::NoDiscord);
        let settings = Settings::from_json(r#"{ "pc_sound": "only_game" }"#).unwrap();
        assert_eq!(settings.pc_sound, PcSound::OnlyGame);
        assert!(Settings::from_json(r#"{ "pc_sound": "no_music" }"#).is_err());
    }

    #[test]
    fn the_look_is_read_from_the_file() {
        assert_eq!(Settings::default().look, Look::Gray);
        let old = Settings::from_json(r#"{ "look": "black" }"#).unwrap();
        assert_eq!(old.look, Look::Gray); // "black" is from before there was a gray
        let settings = Settings::from_json(r#"{ "look": "plum" }"#).unwrap();
        assert_eq!(settings.look, Look::Plum);
        assert!(Settings::from_json(r#"{ "look": "pink" }"#).is_err());
    }

    #[test]
    fn presets_choose_the_video_numbers() {
        let video = Settings::default().video();
        assert_eq!(video.resolution, Resolution::P1080);
        assert_eq!((video.fps, video.bitrate_mbps), (60, 12));

        let low = Settings::from_json(r#"{ "quality_preset": "low", "fps": 144 }"#).unwrap();
        assert_eq!(low.video().fps, 30); // presets ignore the custom fps

        let custom = Settings::from_json(
            r#"{ "quality_preset": "custom", "resolution": "1440p", "fps": 144, "bitrate_mbps": 40 }"#,
        )
        .unwrap();
        let video = custom.video();
        assert_eq!(video.resolution.height(), Some(1440));
        assert_eq!((video.fps, video.bitrate_mbps), (144, 40));

        assert_eq!(Resolution::Native.height(), None);
        assert!(Settings::from_json(r#"{ "resolution": "8k" }"#).is_err());
        assert!(Settings::from_json(r#"{ "quality_preset": "ultra" }"#).is_err());
    }

    #[test]
    fn clips_have_the_shape_of_the_screen_unless_you_choose_one() {
        assert_eq!(Settings::default().aspect_ratio, AspectRatio::Match);
        let settings = Settings::from_json(r#"{ "aspect_ratio": "4:3" }"#).unwrap();
        assert_eq!(settings.aspect_ratio, AspectRatio::Classic);
        assert_eq!(settings.aspect_ratio.ratio(), Some((4, 3)));
        let wide = Settings::from_json(r#"{ "aspect_ratio": "16:9" }"#).unwrap();
        assert_eq!(wide.aspect_ratio, AspectRatio::Wide);
        assert!(Settings::from_json(r#"{ "aspect_ratio": "21:9" }"#).is_err());
    }

    #[test]
    fn game_detection_is_on_but_can_be_turned_off() {
        assert!(Settings::default().game_detection);
        let settings =
            Settings::from_json(r#"{ "game_detection": false, "extra_games": ["MyGame.exe"] }"#)
                .unwrap();
        assert!(!settings.game_detection);
        assert_eq!(settings.extra_games, ["MyGame.exe"]);
    }

    #[test]
    fn typos_give_a_friendly_error() {
        let error = Settings::from_json("{ fps: 60 ").unwrap_err();
        assert!(error.to_string().contains("typo"));
    }

    #[test]
    fn the_clip_name_must_be_one_that_works() {
        assert_eq!(Settings::default().names(), ClipName::default());
        let settings = Settings::from_json(r#"{ "clip_name": "{date} {time} {game}" }"#).unwrap();
        assert_eq!(settings.names().fill("Clip", "a b"), "a b Clip");
        let error = Settings::from_json(r#"{ "clip_name": "ace" }"#).unwrap_err();
        assert!(matches!(error, SettingsError::ClipName(_)));
    }

    #[test]
    fn the_clips_folder_must_be_a_full_path() {
        let full = Settings::from_json(r#"{ "output_folder": "D:\\My clips" }"#).unwrap();
        assert_eq!(full.output_folder, PathBuf::from("D:\\My clips"));
        for folder in ["", "Clips", "..\\\\Clips", "\\\\Clips", "D:Clips"] {
            let text = format!(r#"{{ "output_folder": "{folder}" }}"#);
            let error = Settings::from_json(&text).unwrap_err();
            assert!(matches!(error, SettingsError::RelativeFolder), "{folder}");
        }
    }

    #[test]
    fn hermium_only_goes_online_if_you_turn_it_on() {
        assert!(!Settings::default().tell_new_version);
        let old = Settings::from_json(r#"{"clip_seconds": 30}"#).unwrap();
        assert!(!old.tell_new_version);
        let settings = Settings::from_json(r#"{"tell_new_version": true}"#).unwrap();
        assert!(settings.tell_new_version);
    }

    #[test]
    fn start_with_windows_is_off_unless_turned_on() {
        assert!(!Settings::default().start_with_windows);
        let settings = Settings::from_json(r#"{"start_with_windows": true}"#).unwrap();
        assert!(settings.start_with_windows);
    }

    #[test]
    fn no_clips_are_deleted_unless_you_set_a_limit() {
        assert_eq!(Settings::default().storage_limit_gb, 0);
        let settings = Settings::from_json(r#"{"storage_limit_gb": 50}"#).unwrap();
        assert_eq!(settings.storage_limit_gb, 50);
        assert!(Settings::from_json(r#"{"storage_limit_gb": 10001}"#).is_err());
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let original = Settings::default();
        let text = serde_json::to_string(&original).unwrap();
        assert_eq!(Settings::from_json(&text).unwrap(), original);
    }
}
