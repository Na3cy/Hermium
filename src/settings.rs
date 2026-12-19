// settings.rs - Hermium's settings, saved in a small text file you can edit.
//
// The file lives at  %APPDATA%\Hermium\settings.json
// (paste that into File Explorer's address bar to find it). Open it with
// Notepad, change a number, save, and run Hermium again.
//
// If the file does not exist yet, Hermium creates it with the defaults below.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Everything you can change. Each line becomes one entry in settings.json.
#[derive(Serialize, Deserialize, Debug)]
#[serde(default)] // if a line is missing from the file, use the default for it
pub struct Settings {
    /// How many seconds to record.
    pub clip_seconds: u32,
    /// Frames per second: 30 is smooth, 60 is very smooth, 120+ for fast games.
    pub fps: u32,
    /// Picture quality from 1 (best, big files) to 51 (worst, tiny files). 18-25 is a good range.
    pub quality: u32,
    /// Which screen to record: 0 is your main screen, 1 the next one, and so on.
    pub monitor: u32,
    /// Folder where videos are saved.
    pub output_folder: PathBuf,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            clip_seconds: 30,
            fps: 60,
            quality: 23,
            monitor: 0,
            output_folder: home_folder().join("Videos").join("Hermium"),
        }
    }
}

impl Settings {
    /// Where settings.json lives.
    pub fn file_path() -> PathBuf {
        let app_data = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| home_folder());
        app_data.join("Hermium").join("settings.json")
    }

    /// Reads settings.json. Creates it with defaults the first time.
    pub fn load() -> Result<Settings, String> {
        let path = Settings::file_path();

        if !path.exists() {
            let defaults = Settings::default();
            defaults.save()?;
            return Ok(defaults);
        }

        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        // Some editors add an invisible marker (a "BOM") at the start of the file. Skip it.
        let text = text.trim_start_matches('\u{feff}');
        let settings: Settings = serde_json::from_str(text).map_err(|e| {
            format!("settings.json has a typo ({e}). Fix it, or delete the file to get the defaults back.")
        })?;
        settings.check()?;
        Ok(settings)
    }

    /// Writes the settings to settings.json, nicely spaced out so it is easy to read.
    fn save(&self) -> Result<(), String> {
        let path = Settings::file_path();
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("Could not create {}: {e}", folder.display()))?;
        }
        let text = serde_json::to_string_pretty(self).expect("settings can always be turned into JSON");
        std::fs::write(&path, text).map_err(|e| format!("Could not write {}: {e}", path.display()))
    }

    /// Catches numbers that make no sense, with a friendly message.
    fn check(&self) -> Result<(), String> {
        if !(1..=3600).contains(&self.clip_seconds) {
            return Err("clip_seconds must be between 1 and 3600.".into());
        }
        if !(1..=240).contains(&self.fps) {
            return Err("fps must be between 1 and 240.".into());
        }
        if !(1..=51).contains(&self.quality) {
            return Err("quality must be between 1 and 51.".into());
        }
        Ok(())
    }
}

/// Your user folder, for example C:\Users\you
fn home_folder() -> PathBuf {
    std::env::var("USERPROFILE").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."))
}
