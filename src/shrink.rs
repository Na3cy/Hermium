//! Making a clip small enough to upload, for example to Discord.
//!
//! The size of a video is its length times its bitrate (how much data each second gets).
//! The length is fixed, so Hermium works out the bitrate that fits the limit and lets
//! FFmpeg make a new, smaller file next to the clip. The clip itself is never changed.
//!
//! The graphics card reads the clip (through Direct3D) and makes the new video, and FFmpeg gets a
//! limit on its memory. So shrinking while a game is being recorded stays under Hermium's limit.

use crate::{ffmpeg, job, memory};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::time::Duration;

/// Below this many kilobits per second, a video looks too bad to be useful.
const WORST_BITRATE: u64 = 300;
/// Kilobits per second for the sound.
const SOUND_BITRATE: u64 = 128;
/// How often to try again with a lower bitrate if the file is still too big.
const TRIES: u32 = 3;
/// The most memory FFmpeg gets, in megabytes. Without a limit, the graphics driver fills up to
/// 170 MB at the start (above all for trimmed clips) and keeps it, but it only needs it once.
const MEMORY_MB: usize = 80;

/// What can go wrong while shrinking a clip.
#[derive(Debug, thiserror::Error)]
pub enum ShrinkError {
    #[error("there is no clip to shrink yet")]
    NoClip,
    #[error("could not start FFmpeg: {0}")]
    Start(#[source] std::io::Error),
    #[error("could not use the clip: {0}")]
    Clip(#[source] std::io::Error),
    #[error("could not read how long the clip is")]
    Length,
    #[error("the clip is too long to fit in {0} MB")]
    TooLong(u32),
    #[error(transparent)]
    Job(#[from] job::JobError),
    #[error("FFmpeg stopped with an error ({0})")]
    Failed(ExitStatus),
}

/// How shrinking went.
#[derive(Debug)]
pub enum Shrunk {
    /// The clip already fits, so there is nothing to do.
    AlreadyFits(PathBuf),
    /// The new, smaller file.
    Made(PathBuf),
}

/// Shrinks the newest clip in `folder` to at most `limit_mb` megabytes.
pub fn newest_clip(folder: &Path, limit_mb: u32) -> Result<Shrunk, ShrinkError> {
    let clip = find_newest(folder).ok_or(ShrinkError::NoClip)?;
    // Discord doesn't say if its MB are 1,000,000 or 1,048,576 bytes, so use the smaller one.
    let limit = u64::from(limit_mb) * 1_000_000;
    if size(&clip)? <= limit {
        return Ok(Shrunk::AlreadyFits(clip));
    }
    let length = length(&clip)?;
    let mut bitrate = fitting_bitrate(limit, length);
    let output = small_name(&clip);

    for _ in 0..TRIES {
        if bitrate < WORST_BITRATE {
            break;
        }
        run(&shrink_args(&clip, bitrate, &output)).inspect_err(|_| remove(&output))?;
        let size = size(&output)?;
        if size <= limit {
            return Ok(Shrunk::Made(output));
        }
        // FFmpeg only aims for the bitrate. Lower it by as much as the file is too big.
        bitrate = bitrate * limit / size * 95 / 100;
    }
    remove(&output);
    Err(ShrinkError::TooLong(limit_mb))
}

/// The bitrate of the video (in kilobits per second) that, together with the sound, fills about
/// 93% of `limit` bytes. The rest is room for the parts of the file that are not video or sound.
fn fitting_bitrate(limit: u64, length: Duration) -> u64 {
    let milliseconds = u64::try_from(length.as_millis()).unwrap_or(u64::MAX).max(1);
    // Bits per millisecond is the same as kilobits per second.
    (limit * 8 * 93 / 100 / milliseconds).saturating_sub(SOUND_BITRATE)
}

/// The instructions for FFmpeg. Kept separate so tests can check them.
fn shrink_args(clip: &Path, bitrate: u64, output: &Path) -> Vec<String> {
    let mut args: Vec<String> = [
        "-nostdin",
        "-y", // replace an older small version of the same clip
        "-hide_banner",
        "-loglevel",
        "error",
        // Read the clip on the graphics card. Without this, FFmpeg needs up to 390 MB.
        "-threads",
        "1",
        "-hwaccel",
        "d3d11va",
        "-hwaccel_output_format",
        "d3d11",
        "-i",
    ]
    .map(String::from)
    .to_vec();
    args.push(clip.display().to_string());

    // With little data per second, a smaller picture looks better than a blocky big one.
    let height = match bitrate {
        4000.. => None,
        1500.. => Some(720),
        _ => Some(480),
    };
    if let Some(height) = height {
        // FFmpeg's scaler for the graphics card doesn't work here, so the pictures go through
        // normal memory one by one. -2 keeps the shape of the picture, and min() never makes a
        // small picture bigger.
        // For very long clips, 30 pictures per second are enough. This filter keeps every picture
        // at its own time. FFmpeg's simpler `-fpsmax` makes them late, so the sound would be early.
        let fps = if height == 480 {
            "fps=min(30\\,source_fps),"
        } else {
            ""
        };
        let scale = format!("hwdownload,format=nv12,{fps}scale=-2:min({height}\\,ih)");
        args.extend(["-filter_threads", "1", "-vf"].map(String::from));
        args.push(scale);
    }

    args.extend(["-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr"].map(String::from));
    for (name, kilobits) in [
        ("-b:v", bitrate),
        ("-maxrate", bitrate * 3 / 2),
        ("-bufsize", bitrate * 2),
    ] {
        args.extend([name.to_string(), format!("{kilobits}k")]);
    }
    // The same low-memory settings as the recorder, and an MP4 that starts playing right away.
    args.extend(
        [
            "-rc-lookahead",
            "0",
            "-bf",
            "0",
            "-delay",
            "0",
            "-surfaces",
            "2",
            "-movflags",
            "+faststart",
        ]
        .map(String::from),
    );
    args.extend(["-c:a", "aac", "-b:a"].map(String::from));
    args.push(format!("{SOUND_BITRATE}k"));
    args.push(output.display().to_string());
    args
}

/// Runs FFmpeg and waits until it is done.
fn run(args: &[String]) -> Result<(), ShrinkError> {
    let mut ffmpeg = ffmpeg::command()
        .args(args)
        .spawn()
        .map_err(ShrinkError::Start)?;
    // If Hermium closes while this runs, this FFmpeg stops too.
    job::stop_with_hermium(&ffmpeg)?;
    memory::limit(&ffmpeg, MEMORY_MB); // only after the line above, which would undo it
    let status = ffmpeg.wait().map_err(ShrinkError::Start)?;
    if status.success() {
        Ok(())
    } else {
        Err(ShrinkError::Failed(status))
    }
}

/// How long a clip is. FFmpeg prints it when it opens a file, and then stops with an error
/// because we don't tell it what to make. That error is expected.
pub fn length(clip: &Path) -> Result<Duration, ShrinkError> {
    let output = ffmpeg::command()
        .args(["-nostdin", "-hide_banner", "-i"])
        .arg(clip)
        .output()
        .map_err(ShrinkError::Start)?;
    parse_length(&String::from_utf8_lossy(&output.stderr)).ok_or(ShrinkError::Length)
}

/// Finds the length in FFmpeg's text, which has a line like `Duration: 00:01:30.50, start: ...`.
fn parse_length(text: &str) -> Option<Duration> {
    let time = text.split("Duration: ").nth(1)?.split(',').next()?;
    let mut parts = time.trim().split(':');
    let hours: u32 = parts.next()?.parse().ok()?;
    let minutes: u32 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    let whole = Duration::from_secs(u64::from(hours * 3600 + minutes * 60));
    Some(whole + Duration::try_from_secs_f64(seconds).ok()?)
}

/// The clip in `folder` that was saved last. Small versions don't count.
pub fn find_newest(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .filter(|file| is_clip(&file.file_name().to_string_lossy()))
        .max_by_key(|file| file.metadata().and_then(|m| m.modified()).ok())
        .map(|file| file.path())
}

/// True for names like `clip-1797708585.mp4`, but not for `clip-1797708585-small.mp4`.
fn is_clip(name: &str) -> bool {
    name.strip_prefix("clip-")
        .and_then(|name| name.strip_suffix(".mp4"))
        .is_some_and(|name| !name.ends_with("-small"))
}

/// `clip-123-small.mp4` for `clip-123.mp4`.
fn small_name(clip: &Path) -> PathBuf {
    let name = clip.file_stem().unwrap_or_default().to_string_lossy();
    clip.with_file_name(format!("{name}-small.mp4"))
}

fn size(file: &Path) -> Result<u64, ShrinkError> {
    std::fs::metadata(file)
        .map(|file| file.len())
        .map_err(ShrinkError::Clip)
}

/// Removes an unfinished file. If that fails, there is nothing useful left to do.
fn remove(file: &Path) {
    let _ = std::fs::remove_file(file);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bitrate_fits_the_limit() {
        // 20 MB for 30 seconds: 20,000,000 x 8 bits x 93% / 30 s = 4960 kilobits per second.
        // The sound needs 128 of those.
        let bitrate = fitting_bitrate(20_000_000, Duration::from_secs(30));
        assert_eq!(bitrate, 4960 - 128);
        assert!(bitrate * 1000 / 8 * 30 < 20_000_000);
        // A clip without a length must not divide by zero.
        assert!(fitting_bitrate(20_000_000, Duration::ZERO) > 0);
    }

    #[test]
    fn long_clips_get_a_smaller_picture() {
        let args = |bitrate| shrink_args(Path::new("a.mp4"), bitrate, Path::new("b.mp4")).join(" ");
        assert!(!args(5000).contains("scale="));
        assert!(args(2000).contains("scale=-2:min(720\\,ih)"));
        assert!(args(1000).contains("scale=-2:min(480\\,ih)"));
        assert!(args(1000).contains("fps=min(30\\,source_fps)"));
        assert!(!args(2000).contains("fps="));
        assert!(args(2000).contains("-b:v 2000k -maxrate 3000k -bufsize 4000k"));
        assert!(args(2000).ends_with("b.mp4"));
    }

    #[test]
    fn reads_the_length() {
        let text = "Input #0\n  Duration: 01:02:03.50, start: 0.000000, bitrate: 8109 kb/s\n";
        assert_eq!(parse_length(text), Some(Duration::from_millis(3_723_500)));
        assert_eq!(parse_length("Duration: N/A, start: 0"), None);
        assert_eq!(parse_length("nothing"), None);
    }

    #[test]
    fn small_versions_are_not_clips() {
        assert!(is_clip("clip-1.mp4"));
        assert!(is_clip("clip-1-2.mp4"));
        assert!(!is_clip("clip-1-small.mp4"));
        assert!(!is_clip("holiday.mp4"));
        assert_eq!(
            small_name(Path::new("clip-1.mp4")),
            Path::new("clip-1-small.mp4")
        );
    }
}
