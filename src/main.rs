//! Hermium: a lightweight, open-source game clipper for Windows.
//!
//! When you run the app, Rust starts at the `main` function below.
//! Right now Hermium records your screen and saves it as an MP4 video.
//! How long, how smooth (fps) and how sharp are set in settings.json (see `settings.rs`).

mod recorder; // the code in recorder.rs
mod settings; // the code in settings.rs

use recorder::RecordError;
use settings::Settings;
use std::process::ExitCode;

fn main() -> ExitCode {
    // 1. Read the settings (or create settings.json the first time).
    println!("Settings file: {}", Settings::file_path().display());
    let settings = match Settings::load() {
        Ok(settings) => settings,
        Err(message) => {
            eprintln!("Problem with your settings: {message}");
            return ExitCode::FAILURE;
        }
    };

    // 2. Make sure the output folder exists.
    if let Err(error) = std::fs::create_dir_all(&settings.output_folder) {
        eprintln!(
            "Could not create the folder {}: {error}",
            settings.output_folder.display()
        );
        return ExitCode::FAILURE;
    }

    // Use the current time in the file name, so a new video never overwrites an old one.
    let seconds_since_1970 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let output_path = settings
        .output_folder
        .join(format!("clip-{seconds_since_1970}.mp4"));

    println!(
        "Hermium: recording screen {} for {} seconds at {} fps...",
        settings.monitor, settings.clip_seconds, settings.fps
    );

    // 3. Record, then tell the user how it went.
    match recorder::record(&settings, &output_path) {
        Ok(()) => {
            println!("Done! Your video is here:");
            println!("{}", output_path.display());
            ExitCode::SUCCESS
        }
        Err(RecordError::FfmpegNotFound) => {
            eprintln!("Could not find FFmpeg. Install it with:  winget install Gyan.FFmpeg");
            eprintln!("Then close this terminal, open a new one, and try again.");
            ExitCode::FAILURE
        }
        Err(RecordError::FfmpegFailed(status)) => {
            eprintln!("Recording failed ({status}).");
            eprintln!("Please report it at https://github.com/Na3cy/Hermium/issues");
            ExitCode::FAILURE
        }
    }
}
