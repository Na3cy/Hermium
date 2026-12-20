//! Saving a screenshot: one picture of the screen, as a PNG file.
//!
//! Like recording, this asks FFmpeg to use Windows Graphics Capture, so it never
//! touches the game. It grabs a single frame and copies it from the graphics card
//! into a PNG file. That takes about a quarter of a second.

use crate::settings::Settings;
use std::path::Path;

/// What can go wrong while taking a screenshot.
#[derive(Debug, thiserror::Error)]
pub enum ScreenshotError {
    #[error("could not start FFmpeg for the screenshot: {0}")]
    Start(#[source] std::io::Error),
    #[error(transparent)]
    Job(#[from] crate::job::JobError),
    #[error("taking the screenshot failed ({0})")]
    Failed(std::process::ExitStatus),
    #[error("the screenshot took longer than 5 seconds, so it was stopped")]
    TimedOut,
}

/// Saves a picture of the screen chosen in the settings to `output`.
pub fn take(settings: &Settings, output: &Path) -> Result<(), ScreenshotError> {
    // FFmpeg counts the screens in Windows' order, Hermium with the main screen first.
    let screen = Settings {
        monitor: crate::screens::capture_index(settings.monitor),
        ..settings.clone()
    };
    let mut ffmpeg = crate::ffmpeg::command()
        .args(screenshot_args(&screen))
        .arg(output)
        .spawn()
        .map_err(ScreenshotError::Start)?;
    // If Hermium closes while this runs, this FFmpeg stops too.
    crate::job::stop_with_hermium(&ffmpeg)?;

    // FFmpeg writes the picture right away, but when the screen is still it can then
    // hang while closing Windows Graphics Capture, until something on screen moves.
    // So we watch for the finished picture ourselves and stop FFmpeg once it is there.
    let mut last_size = 0;
    for _ in 0..100 {
        // Check every 50 ms, for at most 5 seconds.
        if let Some(status) = ffmpeg.try_wait().map_err(ScreenshotError::Start)? {
            return if status.success() && output.exists() {
                Ok(())
            } else {
                Err(ScreenshotError::Failed(status))
            };
        }
        let size = std::fs::metadata(output).map_or(0, |m| m.len());
        if size > 0 && size == last_size {
            // The picture has stopped growing, so it is complete.
            let _ = ffmpeg.kill(); // it may have just exited on its own, which is fine
            let _ = ffmpeg.wait();
            return Ok(());
        }
        last_size = size;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = ffmpeg.kill();
    Err(ScreenshotError::TimedOut)
}

/// The instructions for FFmpeg. Kept separate so tests can check them.
/// `settings.monitor` goes to FFmpeg as it is, so `take` changes it to FFmpeg's number first.
fn screenshot_args(settings: &Settings) -> Vec<String> {
    // hwdownload copies the picture from the graphics card; bgra is a normal color format.
    let source = format!(
        "gfxcapture=monitor_idx={}:capture_cursor={},hwdownload,format=bgra",
        settings.monitor, settings.show_cursor
    );
    [
        "-nostdin",
        "-n", // never overwrite a file
        "-hide_banner",
        "-loglevel",
        "error",
        "-filter_complex",
        &source,
        // One thread each for the picture work: a little slower, but much less memory,
        // so a screenshot during a 1440p recording stays under the 150 MB limit.
        "-threads",
        "1",
        "-filter_threads",
        "1",
        "-filter_complex_threads",
        "1",
        "-frames:v",
        "1", // just one picture
    ]
    .iter()
    .map(ToString::to_string)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grabs_one_frame_of_the_chosen_screen() {
        let settings = Settings {
            monitor: 1,
            ..Settings::default()
        };
        let args = screenshot_args(&settings);
        assert!(args.contains(
            &"gfxcapture=monitor_idx=1:capture_cursor=true,hwdownload,format=bgra".to_string()
        ));
        assert!(args.windows(2).any(|pair| pair == ["-frames:v", "1"]));
        assert!(args.windows(2).any(|pair| pair == ["-threads", "1"]));
    }
}
