//! The instant replay buffer.
//!
//! How it works (the simple version):
//! - FFmpeg records the screen nonstop and cuts the video into small pieces
//!   ("segments") of 2 seconds each, saved in a buffer folder on disk.
//! - Only the newest few pieces are kept: like a loop of tape, old pieces are
//!   recorded over, so the buffer never grows. Almost nothing is kept in RAM.
//! - Saving a clip just glues the newest pieces together into one MP4. The video
//!   is copied, not re-made ("re-encoded"), so saving takes a fraction of a second.
//!
//! FFmpeg captures with Windows Graphics Capture (no injection into games, safe
//! with anti-cheat) and makes the video on the NVIDIA chip (NVENC).

use crate::settings::{FrameRateMode, Settings};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Length of one piece of video, in seconds.
const SEGMENT_SECONDS: u32 = 2;
/// File FFmpeg keeps up to date with the names of the finished pieces, oldest first.
const SEGMENT_LIST: &str = "segments.txt";

/// What can go wrong with the replay buffer.
#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    /// Windows could not find a program called `ffmpeg`.
    #[error("could not find FFmpeg. Install it with: winget install Gyan.FFmpeg")]
    FfmpegNotFound,
    /// FFmpeg was found, but Windows could not start it (for example, access denied).
    #[error("FFmpeg is installed but could not be started: {0}")]
    FfmpegStartFailed(#[source] std::io::Error),
    #[error("could not use the buffer folder {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(transparent)]
    Job(#[from] crate::job::JobError),
    #[error("nothing is recorded yet. Wait a few seconds and try again")]
    NothingRecorded,
    #[error("saving the clip failed ({0})")]
    SaveFailed(std::process::ExitStatus),
}

/// Where the pieces of video are kept: `%LOCALAPPDATA%\Hermium\buffer`.
pub fn buffer_folder() -> PathBuf {
    std::env::var("LOCALAPPDATA")
        .map_or_else(|_| std::env::temp_dir(), PathBuf::from)
        .join("Hermium")
        .join("buffer")
}

/// Empties the buffer folder and starts FFmpeg recording into it, in the background.
pub fn start(settings: &Settings, folder: &Path) -> Result<Child, ReplayError> {
    let io_error = |source| ReplayError::Io {
        path: folder.to_path_buf(),
        source,
    };
    if folder.exists() {
        std::fs::remove_dir_all(folder).map_err(io_error)?; // pieces left from last time
    }
    std::fs::create_dir_all(folder).map_err(io_error)?;

    let ffmpeg = Command::new("ffmpeg")
        .args(buffer_args(settings))
        .current_dir(folder) // FFmpeg writes the pieces here
        .stdin(Stdio::null())
        .spawn()
        .map_err(start_error)?;
    crate::job::stop_with_hermium(&ffmpeg)?;
    Ok(ffmpeg)
}

/// Sorts a "could not start FFmpeg" error into the right `ReplayError`.
/// Only a missing program means "not found"; anything else keeps its real reason.
fn start_error(error: std::io::Error) -> ReplayError {
    if error.kind() == std::io::ErrorKind::NotFound {
        ReplayError::FfmpegNotFound
    } else {
        ReplayError::FfmpegStartFailed(error)
    }
}

/// How many finished pieces a clip needs. The piece being recorded right now is added on top.
fn pieces_per_clip(clip_seconds: u32) -> u32 {
    clip_seconds.div_ceil(SEGMENT_SECONDS)
}

/// How many file names FFmpeg reuses in its loop. A few spare ones so the piece being
/// recorded never overwrites one a clip still needs.
fn loop_size(clip_seconds: u32) -> u32 {
    pieces_per_clip(clip_seconds) + 3
}

/// The instructions for FFmpeg's nonstop recording. Kept separate so tests can check it.
pub fn buffer_args(settings: &Settings) -> Vec<String> {
    let pieces = pieces_per_clip(settings.clip_seconds);
    let source = format!(
        "gfxcapture=monitor_idx={}:max_framerate={}:capture_cursor={}",
        settings.monitor, settings.fps, settings.show_cursor
    );
    let segment_seconds = SEGMENT_SECONDS.to_string();
    let keyframe_rule = format!("expr:gte(t,n_forced*{SEGMENT_SECONDS})");
    let fps = settings.fps.to_string();
    // Constant: exactly `fps` frames every second, repeating a frame when the screen is still.
    // Variable: only the frames Windows sends, which is fewer when little moves.
    let frame_timing: &[&str] = match settings.frame_rate_mode {
        FrameRateMode::Constant => &["-fps_mode", "cfr", "-r", &fps],
        FrameRateMode::Variable => &["-fps_mode", "vfr"],
    };
    let quality = settings.quality.to_string();
    let list_size = (pieces + 1).to_string();
    let wrap = loop_size(settings.clip_seconds).to_string();

    let start = [
        "-nostdin", // never wait for keyboard input
        "-hide_banner",
        "-loglevel",
        "error", // only show real problems
        "-filter_complex",
        &source, // the video source: Windows Graphics Capture
    ];
    let rest = [
        "-c:v",
        settings.codec.nvidia_encoder(), // make the video on the NVIDIA chip, in the chosen format
        "-preset",
        "p4",
        "-cq",
        &quality,
        // Start every piece with a full picture ("keyframe"), so pieces can be glued anywhere.
        // Done by time (every 2 seconds), so it also works with a variable frame rate.
        "-force_key_frames",
        &keyframe_rule,
        "-forced-idr",
        "1",
        // Low memory: no looking ahead, no reordered frames, and only 2 frames
        // waiting for the video chip. This cuts FFmpeg's RAM use by about two thirds.
        "-rc-lookahead",
        "0",
        "-bf",
        "0",
        "-delay",
        "0",
        "-surfaces",
        "2",
        "-f",
        "segment", // cut the video into pieces
        "-segment_time",
        &segment_seconds,
        "-segment_wrap",
        &wrap, // reuse old file names: the loop of tape
        "-segment_list",
        SEGMENT_LIST,
        "-segment_list_type",
        "flat",
        "-segment_list_size",
        &list_size,
        "-reset_timestamps",
        "1",
        "-segment_format",
        "matroska", // MKV: works for every format, including AV1
        // Write every frame to disk right away (and close MKV "clusters" every 0.1 s),
        // so the newest 1 to 2 seconds are already on disk when you save.
        "-segment_format_options",
        "flush_packets=1:cluster_time_limit=100",
        "seg%04d.mkv",
    ];

    start
        .iter()
        .chain(frame_timing)
        .chain(rest.iter())
        .map(ToString::to_string)
        .collect()
}

/// Glues the newest pieces into `output`. Takes a fraction of a second.
pub fn save_clip(folder: &Path, settings: &Settings, output: &Path) -> Result<(), ReplayError> {
    let clip_seconds = settings.clip_seconds;
    let io_error = |source| ReplayError::Io {
        path: folder.to_path_buf(),
        source,
    };
    let list = match std::fs::read_to_string(folder.join(SEGMENT_LIST)) {
        Ok(list) => list,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ReplayError::NothingRecorded);
        }
        Err(e) => return Err(io_error(e)),
    };
    let finished: Vec<&str> = list.lines().filter(|line| !line.is_empty()).collect();
    let pieces = newest_pieces(&finished, pieces_per_clip(clip_seconds));
    let Some(newest) = pieces.last() else {
        return Err(ReplayError::NothingRecorded);
    };
    // Also take the piece being recorded right now, so the clip ends at the moment you pressed the key.
    let current = piece_after(newest, loop_size(clip_seconds))
        .filter(|current| folder.join(current).exists());

    let concat_path = folder.join("clip-list.txt");
    std::fs::write(&concat_path, concat_list(&pieces, current.as_deref())).map_err(io_error)?;

    let mut save = Command::new("ffmpeg");
    save
        // -nostdin: never wait for keyboard input. -n: never overwrite a file; fail instead.
        .args(["-nostdin", "-n", "-hide_banner", "-loglevel", "fatal"])
        .args(["-f", "concat", "-i"])
        .arg(&concat_path)
        .args(["-c", "copy"]) // copy the video as it is: no re-encoding
        .args(["-movflags", "+faststart"]); // lets players start the MP4 right away
    if let Some(tag) = settings.codec.mp4_tag() {
        save.args(["-tag:v", tag]);
    }
    let mut ffmpeg = save
        .arg(output)
        .stdin(Stdio::null())
        .spawn()
        .map_err(start_error)?;
    // If Hermium closes while saving, this FFmpeg stops too.
    crate::job::stop_with_hermium(&ffmpeg)?;
    let status = ffmpeg.wait().map_err(io_error)?;

    if status.success() && output.exists() {
        Ok(())
    } else {
        Err(ReplayError::SaveFailed(status))
    }
}

/// The small text file FFmpeg's "concat" reads: which pieces to glue, in order.
///
/// Every finished piece is marked as exactly 2 seconds long. With a variable frame
/// rate, a piece where nothing moved may hold only a frame or two, and without this
/// mark FFmpeg would squeeze the still moments out and the clip would play too short.
fn concat_list(finished: &[String], current: Option<&str>) -> String {
    let mut lines: Vec<String> = finished
        .iter()
        .map(|piece| format!("file '{piece}'\nduration {SEGMENT_SECONDS}\n"))
        .collect();
    if let Some(piece) = current {
        lines.push(format!("file '{piece}'\n")); // still growing, so no fixed length
    }
    lines.concat()
}

/// A file name for a new clip in `folder` that is not taken yet, for example
/// `clip-1797708585.mp4`, or `clip-1797708585-2.mp4` when two clips are saved in the same second.
pub fn unique_clip_path(folder: &Path, seconds_since_1970: u64) -> PathBuf {
    let mut path = folder.join(format!("clip-{seconds_since_1970}.mp4"));
    let mut number = 2;
    while path.exists() {
        path = folder.join(format!("clip-{seconds_since_1970}-{number}.mp4"));
        number += 1;
    }
    path
}

/// The last `count` names from the list of finished pieces (oldest first).
fn newest_pieces(finished: &[&str], count: u32) -> Vec<String> {
    let count = usize::try_from(count).unwrap_or(usize::MAX);
    let start = finished.len().saturating_sub(count);
    finished[start..].iter().map(ToString::to_string).collect()
}

/// The file name FFmpeg uses after `name` (for example `seg0004.mkv` after `seg0003.mkv`),
/// going back to `seg0000.mkv` after the last one, like a loop.
fn piece_after(name: &str, wrap: u32) -> Option<String> {
    let number: u32 = name
        .strip_prefix("seg")?
        .strip_suffix(".mkv")?
        .parse()
        .ok()?;
    Some(format!("seg{:04}.mkv", (number + 1) % wrap))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirty_seconds_needs_fifteen_pieces() {
        assert_eq!(pieces_per_clip(30), 15);
        assert_eq!(pieces_per_clip(31), 16);
        assert_eq!(pieces_per_clip(1), 1);
    }

    #[test]
    fn takes_the_newest_pieces() {
        let finished = ["seg0001.mkv", "seg0002.mkv", "seg0003.mkv"];
        assert_eq!(newest_pieces(&finished, 2), ["seg0002.mkv", "seg0003.mkv"]);
        assert_eq!(newest_pieces(&finished, 10).len(), 3);
        assert_eq!(newest_pieces(&[], 5).len(), 0);
    }

    #[test]
    fn next_piece_loops_around() {
        assert_eq!(piece_after("seg0003.mkv", 18).unwrap(), "seg0004.mkv");
        assert_eq!(piece_after("seg0017.mkv", 18).unwrap(), "seg0000.mkv");
        assert!(piece_after("other.mkv", 18).is_none());
    }

    #[test]
    fn concat_list_marks_finished_pieces_as_two_seconds() {
        let finished = ["seg0001.mkv".to_string(), "seg0002.mkv".to_string()];
        assert_eq!(
            concat_list(&finished, Some("seg0003.mkv")),
            "file 'seg0001.mkv'
duration 2
file 'seg0002.mkv'
duration 2
file 'seg0003.mkv'
"
        );
        assert_eq!(
            concat_list(&finished[..1], None),
            "file 'seg0001.mkv'
duration 2
"
        );
    }

    #[test]
    fn two_clips_in_the_same_second_get_different_names() {
        let folder = std::env::temp_dir().join(format!("hermium-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();

        let first = unique_clip_path(&folder, 1000);
        assert!(first.ends_with("clip-1000.mp4"));
        std::fs::write(&first, b"").unwrap();

        let second = unique_clip_path(&folder, 1000);
        assert!(second.ends_with("clip-1000-2.mp4"));
        std::fs::write(&second, b"").unwrap();

        assert!(unique_clip_path(&folder, 1000).ends_with("clip-1000-3.mp4"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn recorder_writes_frames_right_away() {
        let args = buffer_args(&Settings::default());
        assert!(args.windows(2).any(
            |pair| pair[0] == "-segment_format_options" && pair[1].contains("flush_packets=1")
        ));
        assert_eq!(args[0], "-nostdin");
    }

    #[test]
    fn cursor_and_frame_rate_mode_change_the_args() {
        let settings = Settings {
            show_cursor: false,
            frame_rate_mode: FrameRateMode::Variable,
            ..Settings::default()
        };
        let args = buffer_args(&settings);
        assert!(args.iter().any(|a| a.ends_with("capture_cursor=false")));
        assert!(args.windows(2).any(|pair| pair == ["-fps_mode", "vfr"]));
        assert!(!args.iter().any(|a| a == "-r"));

        let args = buffer_args(&Settings::default());
        assert!(args.windows(2).any(|pair| pair == ["-fps_mode", "cfr"]));
        assert!(args.windows(2).any(|pair| pair == ["-r", "60"]));
    }

    #[test]
    fn buffer_args_use_the_settings() {
        let settings = Settings {
            clip_seconds: 30,
            fps: 120,
            quality: 20,
            monitor: 1,
            ..Settings::default()
        };
        let args = buffer_args(&settings);
        let has = |a: &str, b: &str| args.windows(2).any(|pair| pair == [a, b]);

        assert!(has(
            "-filter_complex",
            "gfxcapture=monitor_idx=1:max_framerate=120:capture_cursor=true"
        ));
        assert!(has("-r", "120"));
        assert!(has("-cq", "20"));
        assert!(has("-c:v", "h264_nvenc")); // the default format
        assert!(has("-force_key_frames", "expr:gte(t,n_forced*2)")); // a keyframe every 2 seconds
        assert!(has("-surfaces", "2"));
        assert!(has("-segment_wrap", "18"));
        assert!(has("-segment_list_size", "16"));
    }

    #[test]
    fn missing_program_means_not_found() {
        let error = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert!(matches!(start_error(error), ReplayError::FfmpegNotFound));
    }

    #[test]
    fn other_start_errors_keep_their_reason() {
        let error = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        match start_error(error) {
            ReplayError::FfmpegStartFailed(inner) => {
                assert_eq!(inner.kind(), std::io::ErrorKind::PermissionDenied);
            }
            other => panic!("expected FfmpegStartFailed, got {other:?}"),
        }
    }
}
