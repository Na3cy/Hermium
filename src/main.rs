// main.rs - the starting point of Hermium.
// When you run the app, Rust starts at the `main` function below.
//
// Right now Hermium records your screen and saves it as an MP4 video.
// How long, how smooth (fps) and how sharp are set in settings.json (see settings.rs).
//
// How it works (the simple version):
//   Hermium does not film the screen itself. It hands the job to a free helper
//   program called FFmpeg, like a director telling a camera operator what to do.
//   FFmpeg uses two built-in features:
//     - "Windows Graphics Capture": the official, safe way to see the screen
//       (the Snipping Tool uses it too). It never touches the game, so
//       anti-cheat has nothing to complain about.
//     - "NVENC": a small video chip on your NVIDIA graphics card, so recording
//       barely slows your PC down.

mod settings; // use the code in settings.rs

use settings::Settings;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    // 1. Read the settings (or create settings.json the first time).
    let settings = match Settings::load() {
        Ok(settings) => settings,
        Err(message) => {
            println!("Problem with your settings: {message}");
            println!("Settings file: {}", Settings::file_path().display());
            return ExitCode::FAILURE;
        }
    };
    println!("Settings file: {}", Settings::file_path().display());

    // 2. Make sure the output folder exists.
    if let Err(error) = std::fs::create_dir_all(&settings.output_folder) {
        println!("Could not create the folder {}: {error}", settings.output_folder.display());
        return ExitCode::FAILURE;
    }

    // Use the current time in the file name, so a new video never overwrites an old one.
    let seconds_since_1970 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let output_path = settings.output_folder.join(format!("clip-{seconds_since_1970}.mp4"));

    println!(
        "Hermium: recording screen {} for {} seconds at {} fps...",
        settings.monitor, settings.clip_seconds, settings.fps
    );

    // 3. Start FFmpeg with our instructions, and wait for it to finish.
    let source = format!(
        "gfxcapture=monitor_idx={}:max_framerate={}",
        settings.monitor, settings.fps
    );
    let result = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "warning"]) // only show problems
        .args(["-filter_complex", &source]) // the video source: Windows Graphics Capture
        .args(["-t", &settings.clip_seconds.to_string()]) // how long to record
        // Keep a steady frame rate. Windows only sends a new picture when something on
        // screen changes, so without this a still screen would give a "jumpy" fps.
        .args(["-fps_mode", "cfr", "-r", &settings.fps.to_string()])
        .args(["-c:v", "h264_nvenc"]) // make the video on the NVIDIA chip (H.264 = most common format)
        .args(["-preset", "p4"]) // balance between speed and quality
        .args(["-cq", &settings.quality.to_string()]) // quality: lower = sharper but bigger file
        .arg(&output_path)
        .status();

    // 4. Tell the user how it went.
    match result {
        Ok(status) if status.success() && output_path.exists() => {
            println!("Done! Your video is here:");
            println!("{}", output_path.display());
            ExitCode::SUCCESS
        }
        Ok(status) => {
            println!("Recording failed ({status}). Copy the text above and send it to Claude.");
            ExitCode::FAILURE
        }
        Err(_) => {
            // Windows could not find a program called "ffmpeg".
            println!("Could not find FFmpeg. Install it with:  winget install Gyan.FFmpeg");
            println!("Then close this terminal, open a new one, and try again.");
            ExitCode::FAILURE
        }
    }
}
