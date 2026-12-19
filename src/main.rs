//! Hermium: lightweight, open-source instant replay for Windows.
//!
//! When you run the app, Rust starts at the `main` function below.
//! Hermium records your screen nonstop in the background. Press the hotkey
//! (Alt+F8 unless you change it) to save the last 30 seconds as an MP4.
//! Everything is set in settings.json (see `settings.rs`).

mod hotkey; // the code in hotkey.rs
mod job; // the code in job.rs
mod replay; // the code in replay.rs
mod settings; // the code in settings.rs

use hotkey::Hotkey;
use settings::Settings;
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("Hermium: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Does the real work. Any error is returned as a message for `main` to print.
fn run() -> Result<(), String> {
    // 1. Read the settings (or create settings.json the first time).
    println!("Settings file: {}", Settings::file_path().display());
    let settings = Settings::load().map_err(|e| e.to_string())?;
    // Claim the hotkey first. If another Hermium is already running, this fails
    // before we touch its recording.
    Hotkey::parse(&settings.hotkey)
        .and_then(|hotkey| hotkey.register(&settings.hotkey))
        .map_err(|e| e.to_string())?;

    std::fs::create_dir_all(&settings.output_folder)
        .map_err(|e| format!("could not create {}: {e}", settings.output_folder.display()))?;

    // 2. Start recording nonstop in the background.
    let buffer = replay::buffer_folder();
    let mut ffmpeg = replay::start(&settings, &buffer).map_err(|e| e.to_string())?;

    // If FFmpeg ever stops, there is nothing to save, so stop Hermium too.
    std::thread::spawn(move || {
        let status = ffmpeg.wait();
        eprintln!("Hermium: the recording stopped unexpectedly ({status:?}).");
        eprintln!("Please report it at https://github.com/Na3cy/Hermium/issues");
        std::process::exit(1);
    });

    println!(
        "Instant replay is on. Press {} to save the last {} seconds. Press Ctrl+C to quit.",
        settings.hotkey, settings.clip_seconds
    );
    println!(
        "(A clip can only hold what was recorded since Hermium started, so the full {} seconds are ready after {} seconds.)",
        settings.clip_seconds, settings.clip_seconds
    );

    // 3. Wait for the hotkey. Each press saves a clip.
    hotkey::wait_for_presses(|| {
        let output = settings.output_folder.join(clip_file_name());
        match replay::save_clip(&buffer, settings.clip_seconds, &output) {
            Ok(()) => println!("Saved {}", output.display()),
            Err(error) => eprintln!("Hermium: {error}"),
        }
    });
    Ok(())
}

/// A file name that is different every time, for example `clip-1797708585.mp4`.
fn clip_file_name() -> String {
    let seconds_since_1970 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("clip-{seconds_since_1970}.mp4")
}
