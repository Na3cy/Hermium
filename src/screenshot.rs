//! Saving a screenshot: one picture of the screen, as a PNG file.
//!
//! Like recording, this asks FFmpeg to use Windows Graphics Capture, so it never
//! touches the game. It grabs a single frame and copies it from the graphics card
//! into a PNG file. That takes about a quarter of a second.

use crate::ffmpeg;
use crate::settings::Settings;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The last bytes of every complete PNG file.
const PNG_END: &[u8; 8] = b"IEND\xaeB`\x82";

/// What can go wrong while taking a screenshot.
#[derive(Debug, thiserror::Error)]
pub enum ScreenshotError {
    #[error("could not start FFmpeg for the screenshot: {0}")]
    Start(#[source] std::io::Error),
    #[error(transparent)]
    Job(#[from] crate::job::JobError),
    #[error("the disk with your clips folder is full. Make some room and try again")]
    DiskFull,
    #[error("{}", ffmpeg::CLIPS_FOLDER_NOT_ALLOWED)]
    NotAllowed,
    #[error("taking the screenshot failed ({0})")]
    Failed(std::process::ExitStatus),
    #[error("the screenshot took longer than 5 seconds, so it was stopped")]
    TimedOut,
}

/// Saves a picture of the screen chosen in the settings to `output`, which must be a new file. If
/// that fails, no half picture stays behind.
pub fn take(settings: &Settings, output: &Path) -> Result<(), ScreenshotError> {
    grab(settings, output).inspect_err(|_| {
        let _ = std::fs::remove_file(output); // there may be none
    })
}

fn grab(settings: &Settings, output: &Path) -> Result<(), ScreenshotError> {
    // FFmpeg counts the screens in Windows' order, Hermium with the main screen first.
    let screen = Settings {
        monitor: crate::screens::capture_index(settings.monitor),
        ..settings.clone()
    };
    let mut ffmpeg = ffmpeg::command()
        .args(screenshot_args(&screen))
        .arg(output)
        .spawn()
        .map_err(ScreenshotError::Start)?;
    // If Hermium closes while this runs, this FFmpeg stops too.
    crate::job::stop_with_hermium(&mut ffmpeg)?;

    // FFmpeg writes the picture right away, but when the screen is still it can then
    // hang while closing Windows Graphics Capture, until something on screen moves.
    // So we watch for the finished picture ourselves and stop FFmpeg once it is there.
    for _ in 0..100 {
        // Check every 50 ms, for at most 5 seconds.
        if let Some(status) = ffmpeg.try_wait().map_err(ScreenshotError::Start)? {
            return if status.success() && output.exists() {
                Ok(())
            } else if ffmpeg::disk_was_full(status) {
                Err(ScreenshotError::DiskFull)
            } else if ffmpeg::was_not_allowed(status) {
                Err(ScreenshotError::NotAllowed)
            } else {
                Err(ScreenshotError::Failed(status))
            };
        }
        if is_complete(output) {
            let _ = ffmpeg.kill(); // it may have just exited on its own, which is fine
            let _ = ffmpeg.wait();
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = ffmpeg.kill();
    let _ = ffmpeg.wait(); // so it lets go of the file
    Err(ScreenshotError::TimedOut)
}

/// Whether all of the PNG file `picture` is there.
fn is_complete(picture: &Path) -> bool {
    let end = || -> std::io::Result<[u8; PNG_END.len()]> {
        let mut file = File::open(picture)?;
        let mut end = [0; PNG_END.len()];
        file.seek(SeekFrom::End(-8))?;
        file.read_exact(&mut end)?;
        Ok(end)
    };
    end().is_ok_and(|end| end == *PNG_END)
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
        // Use the file name as it is. Without this, FFmpeg numbers its pictures, so in a folder
        // like `50%done` it would put a 1 in place of `%d` and not find the folder.
        "-update",
        "1",
    ]
    .iter()
    .map(ToString::to_string)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffmpeg_uses_the_file_name_as_it_is() {
        let args = screenshot_args(&Settings::default());
        assert!(args.windows(2).any(|pair| pair == ["-update", "1"]));
    }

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

    #[test]
    fn a_half_picture_is_not_complete() {
        let picture = std::env::temp_dir().join(format!("hermium-half-{}.png", std::process::id()));
        assert!(!is_complete(&picture)); // not there yet
        for (dots, complete) in [
            (&b"PNG"[..], false),
            (b"PNG and half of the dots", false),
            (b"PNG and all dots IEND\xaeB`\x82", true),
        ] {
            std::fs::write(&picture, dots).unwrap();
            assert_eq!(is_complete(&picture), complete);
        }
        std::fs::remove_file(&picture).unwrap();
    }
}
