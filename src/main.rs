//! Hermium: lightweight, open-source instant replay for Windows.
//!
//! When you run the app, Rust starts at the `main` function below.
//! Hermium records your screen nonstop in the background. Press the hotkey
//! (Alt+F8 unless you change it) to save the last 30 seconds as an MP4.
//! Everything is set in settings.json (see `settings.rs`).

mod hotkey; // the code in hotkey.rs
mod job; // the code in job.rs
mod replay; // the code in replay.rs
mod screenshot; // the code in screenshot.rs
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

/// The numbers we give Windows for each hotkey, so we know which one was pressed.
const CLIP_HOTKEY: i32 = 1;
const SCREENSHOT_HOTKEY: i32 = 2;

/// Does the real work. Any error is returned as a message for `main` to print.
fn run() -> Result<(), String> {
    // 1. Read the settings (or create settings.json the first time).
    println!("Settings file: {}", Settings::file_path().display());
    let settings = Settings::load().map_err(|e| e.to_string())?;
    // Claim the hotkeys first. If another Hermium is already running, this fails
    // before we touch its recording.
    Hotkey::parse(&settings.hotkey)
        .and_then(|hotkey| hotkey.register(CLIP_HOTKEY, &settings.hotkey))
        .map_err(|e| e.to_string())?;
    // The screenshot key is a bonus: if another program already uses it, warn and
    // keep going, so clips still work.
    let screenshots_on = !settings.screenshot_hotkey.is_empty()
        && match Hotkey::parse(&settings.screenshot_hotkey)
            .and_then(|hotkey| hotkey.register(SCREENSHOT_HOTKEY, &settings.screenshot_hotkey))
        {
            Ok(()) => true,
            Err(error) => {
                eprintln!("Hermium: warning: {error}. Screenshots are off; clips still work.");
                false
            }
        };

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
    if screenshots_on {
        println!("Press {} to save a screenshot.", settings.screenshot_hotkey);
    }
    println!(
        "(A clip can only hold what was recorded since Hermium started, so the full {} seconds are ready after {} seconds.)",
        settings.clip_seconds, settings.clip_seconds
    );

    // 3. Wait for the hotkeys. Each press saves a clip or a screenshot.
    hotkey::wait_for_presses(|id| {
        let folder = &settings.output_folder;
        let result = if id == SCREENSHOT_HOTKEY {
            let output = replay::unique_path(folder, "screenshot", "png", seconds_since_1970());
            screenshot::take(&settings, &output)
                .map(|()| output)
                .map_err(|e| e.to_string())
        } else {
            let output = replay::unique_path(folder, "clip", "mp4", seconds_since_1970());
            replay::save_clip(&buffer, &settings, &output)
                .map(|()| output)
                .map_err(|e| e.to_string())
        };
        match result {
            Ok(output) => println!("Saved {}", output.display()),
            Err(error) => eprintln!("Hermium: {error}"),
        }
    });
    Ok(())
}

/// The current time as seconds since 1 January 1970, the usual way computers count time.
fn seconds_since_1970() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
