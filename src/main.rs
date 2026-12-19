// main.rs - the starting point of Hermium.
// When you run the app, Rust starts at the `main` function below.
//
// Step 2: record your main screen for 10 seconds and save it as an MP4 video.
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

use std::path::PathBuf;
use std::process::{Command, ExitCode};

const SECONDS_TO_RECORD: u32 = 10;

fn main() -> ExitCode {
    // 1. Decide where the video goes: Videos\Hermium in your user folder.
    let folder = videos_folder().join("Hermium");
    if let Err(error) = std::fs::create_dir_all(&folder) {
        println!("Could not create the folder {}: {error}", folder.display());
        return ExitCode::FAILURE;
    }

    // Use the current time in the file name, so a new test never overwrites an old one.
    let seconds_since_1970 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let output_path = folder.join(format!("test-{seconds_since_1970}.mp4"));

    println!("Hermium: recording your screen for {SECONDS_TO_RECORD} seconds...");

    // 2. Start FFmpeg with our instructions, and wait for it to finish.
    let result = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "warning"]) // only show problems
        // The video source: Windows Graphics Capture, main screen, up to 60 frames per second.
        .args(["-filter_complex", "gfxcapture=monitor_idx=0:max_framerate=60"])
        .args(["-t", &SECONDS_TO_RECORD.to_string()]) // stop after 10 seconds
        .args(["-c:v", "h264_nvenc"]) // make the video on the NVIDIA chip (H.264 = most common format)
        .args(["-preset", "p4"]) // balance between speed and quality
        .args(["-cq", "23"]) // quality: lower = sharper but bigger file
        .arg(&output_path)
        .status();

    // 3. Tell the user how it went.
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

/// Finds your Videos folder (for example C:\Users\you\Videos).
fn videos_folder() -> PathBuf {
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join("Videos")
}
