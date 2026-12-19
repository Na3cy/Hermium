//! Recording the screen by handing the job to FFmpeg.
//!
//! Hermium does not film the screen itself. It starts a free helper program
//! called FFmpeg, like a director telling a camera operator what to do.
//! FFmpeg uses two built-in features:
//! - **Windows Graphics Capture**: the official, safe way to see the screen
//!   (the Snipping Tool uses it too). It never touches the game, so anti-cheat
//!   has nothing to complain about.
//! - **NVENC**: a small video chip on NVIDIA graphics cards, so recording
//!   barely slows the PC down.

use crate::settings::Settings;
use std::path::Path;
use std::process::Command;

/// What can go wrong while recording.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    /// Windows could not start a program called `ffmpeg`.
    #[error("could not start FFmpeg: {0}")]
    FfmpegNotFound(#[source] std::io::Error),
    /// FFmpeg ran but stopped with an error.
    #[error("recording failed ({0})")]
    FfmpegFailed(std::process::ExitStatus),
}

/// Records the screen into `output` using the given settings, and waits until it is done.
pub fn record(settings: &Settings, output: &Path) -> Result<(), RecordError> {
    let status = Command::new("ffmpeg")
        .args(ffmpeg_args(settings, output))
        .status()
        .map_err(RecordError::FfmpegNotFound)?;

    if status.success() && output.exists() {
        Ok(())
    } else {
        Err(RecordError::FfmpegFailed(status))
    }
}

/// Builds the list of instructions we give FFmpeg. Kept separate so tests can check it.
pub fn ffmpeg_args(settings: &Settings, output: &Path) -> Vec<String> {
    let source = format!(
        "gfxcapture=monitor_idx={}:max_framerate={}",
        settings.monitor, settings.fps
    );
    let mut args: Vec<String> = [
        "-hide_banner",
        "-loglevel",
        "warning", // only show problems
        "-filter_complex",
        &source, // the video source: Windows Graphics Capture
        "-t",
        &settings.clip_seconds.to_string(), // how long to record
        // Keep a steady frame rate. Windows only sends a new picture when something on
        // screen changes, so without this a still screen would give a "jumpy" fps.
        "-fps_mode",
        "cfr",
        "-r",
        &settings.fps.to_string(),
        "-c:v",
        "h264_nvenc", // make the video on the NVIDIA chip (H.264 = most common format)
        "-preset",
        "p4", // balance between speed and quality
        "-cq",
        &settings.quality.to_string(), // quality: lower = sharper but bigger file
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    args.push(output.display().to_string());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_use_the_settings() {
        let settings = Settings {
            clip_seconds: 15,
            fps: 120,
            quality: 20,
            monitor: 1,
            ..Settings::default()
        };
        let args = ffmpeg_args(&settings, Path::new("clip.mp4"));

        assert!(args.contains(&"gfxcapture=monitor_idx=1:max_framerate=120".to_string()));
        assert!(args.windows(2).any(|pair| pair == ["-t", "15"]));
        assert!(args.windows(2).any(|pair| pair == ["-r", "120"]));
        assert!(args.windows(2).any(|pair| pair == ["-cq", "20"]));
        assert_eq!(args.last().unwrap(), "clip.mp4");
    }
}
