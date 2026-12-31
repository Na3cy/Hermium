//! Cutting the start and the end off a clip.
//!
//! The part you keep is copied as it is, so cutting takes a fraction of a second and looks
//! exactly as good as the original. A video can only be copied from certain pictures on (we
//! record one every 2 seconds). If you start in between, the new file also has the pictures
//! from just before your start, with a note that tells players to skip them.

use crate::replay::{ALL_SOUNDS, LIMITER};
use crate::{clip_list, ffmpeg, shrink};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

/// How wide the small pictures of the clip are. Their height follows from the clip's shape.
const PICTURE_WIDTH: usize = 320;
/// How wide the big picture of the Trim window is. That is sharp enough for the size it is shown at,
/// and every bigger step costs memory while it plays.
pub const BIG_WIDTH: usize = 800;
/// If there is no picture at the chosen moment, look this many seconds earlier. The sound can
/// go on a bit longer than the pictures, for example when the screen stood still.
const LOOK_BACK: [f64; 4] = [0.0, 0.5, 2.0, 10.0];

/// What can go wrong while trimming a clip.
#[derive(Debug, thiserror::Error)]
pub enum TrimError {
    #[error("could not start FFmpeg: {0}")]
    Start(#[source] std::io::Error),
    #[error("there is no picture at this moment of the clip")]
    NoPicture,
    #[error("the disk with this clip is full. Make some room and try again")]
    DiskFull,
    #[error("Windows doesn't let Hermium write to the folder of this clip")]
    NotAllowed,
    #[error("FFmpeg stopped with an error ({0})")]
    Failed(ExitStatus),
    #[error("could not give the new clip its name: {0}")]
    Name(#[source] std::io::Error),
}

/// A small picture from a clip: three bytes (red, green, blue) for every dot.
#[derive(Debug)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub dots: Vec<u8>,
}

impl Picture {
    /// Gives the picture to the graphics card, so `window` can draw it.
    pub fn load(&self, window: &Context) -> TextureHandle {
        window.load_texture("picture", self.image(), TextureOptions::default())
    }

    /// Puts the picture in the place of an older one on the graphics card.
    pub fn replace(&self, older: &mut TextureHandle) {
        older.set(self.image(), TextureOptions::default());
    }

    fn image(&self) -> ColorImage {
        ColorImage::from_rgb([self.width, self.height], &self.dots)
    }
}

/// The small picture that the clip shows `at` this many seconds.
pub fn picture(clip: &Path, at: f64) -> Result<Picture, TrimError> {
    picture_of_width(clip, at, PICTURE_WIDTH)
}

/// The same, but big.
pub fn big_picture(clip: &Path, at: f64) -> Result<Picture, TrimError> {
    picture_of_width(clip, at, BIG_WIDTH)
}

fn picture_of_width(clip: &Path, at: f64, width: usize) -> Result<Picture, TrimError> {
    for earlier in LOOK_BACK {
        let output = ffmpeg::command()
            .args(picture_args(clip, (at - earlier).max(0.0), width))
            .output()
            .map_err(TrimError::Start)?;
        let height = output.stdout.len() / (width * 3);
        if height > 0 {
            return Ok(Picture {
                width,
                height,
                dots: output.stdout,
            });
        }
    }
    Err(TrimError::NoPicture)
}

/// One of the sounds in a clip, on its own track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sound {
    /// Which sound track of the clip it is. The first one is 0.
    pub track: usize,
    pub name: String,
    /// Whether the new clip gets it.
    pub keep: bool,
}

/// What FFmpeg calls a sound track without a name, like the one in clips from beta 2.
const NO_NAME: &str = "SoundHandler";

/// The sounds in a clip, from what FFmpeg says about it (see `shrink::describe`). The track with
/// everything together isn't one of them.
pub fn sounds(about: &str) -> Vec<Sound> {
    let tracks = about.split("Stream #").skip(1);
    tracks
        .filter(|track| track.lines().next().is_some_and(|l| l.contains(": Audio:")))
        .enumerate()
        .map(|(track, text)| {
            let mut lines = text.lines().filter_map(|line| line.split_once(':'));
            let name = lines.find(|(what, _)| what.trim() == "handler_name");
            let name = name.map(|(_, name)| name.trim());
            Sound {
                track,
                name: name
                    .filter(|&n| n != NO_NAME)
                    .unwrap_or("Sound")
                    .to_string(),
                keep: true,
            }
        })
        .filter(|sound| sound.name != ALL_SOUNDS)
        .collect()
}

/// Whether the pictures of a clip are bigger than 1440p, from what FFmpeg says about it.
pub fn is_huge(about: &str) -> bool {
    let video = about.lines().find(|line| line.contains(": Video:"));
    let words = video.unwrap_or_default().split([',', ' ']);
    let mut sizes = words.filter_map(|word| {
        let (width, height) = word.split_once('x')?;
        Some((width.parse::<u64>().ok()?, height.parse::<u64>().ok()?))
    });
    // The name of the format has a number like 0x31637661 too.
    let size = sizes.find(|&(width, _)| width > 0);
    size.is_some_and(|(width, height)| width * height > 2560 * 1440)
}

/// Copies the part from `start` until `end` (in seconds) into a new file next to the clip, and
/// returns its name. Leaves out the `sounds` you don't keep. The clip itself doesn't change.
///
/// A long clip takes a few seconds. Until it is done, the new file has another name, so nothing
/// else takes half a video for your newest clip.
pub fn cut(clip: &Path, start: f64, end: f64, sounds: &[Sound]) -> Result<PathBuf, TrimError> {
    let output = trimmed_name(clip);
    let unfinished = shrink::unfinished_name(&output);
    let status = ffmpeg::command()
        .args(cut_args(clip, start, end, sounds, &unfinished))
        .status()
        .map_err(TrimError::Start)?;
    let made = if status.success() {
        std::fs::rename(&unfinished, &output).map_err(TrimError::Name)
    } else if ffmpeg::disk_was_full(status) {
        Err(TrimError::DiskFull)
    } else if ffmpeg::was_not_allowed(status) {
        Err(TrimError::NotAllowed)
    } else {
        Err(TrimError::Failed(status))
    };
    if made.is_err() {
        let _ = std::fs::remove_file(&unfinished); // don't leave half a clip behind
    }
    made?;
    clip_list::add_copy(clip, &output);
    Ok(output)
}

/// The instructions for FFmpeg. Kept separate so tests can check them.
fn picture_args(clip: &Path, at: f64, width: usize) -> Vec<String> {
    let (at, clip) = (format!("{at:.3}"), clip.display().to_string());
    let scale = format!("scale={width}:-2");
    // One thread: a bit slower, but it needs far less memory.
    let before = ["-nostdin", "-v", "fatal", "-threads", "1", "-ss", &at];
    let after = ["-i", &clip, "-frames:v", "1", "-vf", &scale];
    let form = ["-f", "rawvideo", "-pix_fmt", "rgb24", "-"];
    [&before[..], &after, &form]
        .concat()
        .into_iter()
        .map(String::from)
        .collect()
}

/// The instructions for FFmpeg. Kept separate so tests can check them.
fn cut_args(clip: &Path, start: f64, end: f64, sounds: &[Sound], output: &Path) -> Vec<String> {
    // The bookmarks of a long recording are kept too. Without this length, the last one would go on
    // after the new end, and players would show a video that is too long.
    let length = format!("{:.3}", end - start);
    let (start, end) = (format!("{start:.3}"), format!("{end:.3}"));
    let (clip, output) = (clip.display().to_string(), output.display().to_string());
    // -n: never overwrite a file.
    let from = [
        "-nostdin", "-n", "-v", "fatal", "-ss", &start, "-to", &end, "-i",
    ];
    let tracks = track_args(sounds);
    let tracks: Vec<&str> = tracks.iter().map(String::as_str).collect();
    let start_quickly = ["-movflags", "+faststart"];
    // The name of an unfinished file doesn't say what is in it, so -f does.
    let to = ["-t", &length, "-f", "mp4", &output];
    [&from[..], &[&clip], &tracks, &start_quickly, &to]
        .concat()
        .into_iter()
        .map(String::from)
        .collect()
}

/// Which tracks the new clip gets, the way FFmpeg wants it. They are copied as they are.
///
/// The track with everything together has a muted sound in it too, so it can't stay then. If you keep
/// more than one other sound, the new clip gets a new one, because Discord and most video players
/// only play the first track.
fn track_args(sounds: &[Sound]) -> Vec<String> {
    let kept: Vec<usize> = sounds.iter().filter(|s| s.keep).map(|s| s.track).collect();
    let kept_all = kept.len() == sounds.len();
    let together = !kept_all && kept.len() > 1;
    let mut tracks = vec!["0:v".to_string()];
    let mut args = Vec::new();
    if together {
        let inputs: Vec<String> = kept.iter().map(|track| format!("[0:a:{track}]")).collect();
        let (count, inputs) = (kept.len(), inputs.concat());
        let mix = format!("{inputs}amix=inputs={count}:normalize=0,{LIMITER}[all]");
        args.extend(["-filter_complex".to_string(), mix]);
        tracks.push("[all]".to_string());
    }
    if kept_all {
        // The ? is for clips without sound. Bookmarks are in a track of their own, which FFmpeg makes
        // again. With just "0", the new clip would get it twice.
        tracks.push("0:a?".to_string());
    } else {
        tracks.extend(kept.iter().map(|track| format!("0:a:{track}")));
    }
    args.extend(
        tracks
            .into_iter()
            .flat_map(|track| ["-map".to_string(), track]),
    );
    args.extend(["-c", "copy"].map(String::from));
    if together {
        let name = format!("handler_name={ALL_SOUNDS}");
        let new = ["-c:a:0", "aac", "-b:a:0", "192k", "-metadata:s:a:0", &name];
        args.extend(new.map(String::from));
    }
    args
}

/// `VALORANT 2026-12-22 14-20-55-trimmed.mp4` for `VALORANT 2026-12-22 14-20-55.mp4`, or with a
/// number if that already exists. Also if only its small version is left: shrinking the new clip
/// would replace that one. Or if another window is making a clip with that name right now.
fn trimmed_name(clip: &Path) -> PathBuf {
    let name = clip.file_stem().unwrap_or_default().to_string_lossy();
    let mut path = clip.with_file_name(format!("{name}-trimmed.mp4"));
    let mut number = 2;
    while path.exists()
        || shrink::small_name(&path).exists()
        || shrink::unfinished_name(&path).exists()
    {
        path = clip.with_file_name(format!("{name}-trimmed-{number}.mp4"));
        number += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_clips_are_huge() {
        let about = |size| {
            format!(
                "Input #0, mov, from 'a 3840x2160.mp4':\n  Stream #0:0[0x1](und): Video: h264 (High) \
                 (avc1 / 0x31637661), yuv420p(tv, bt709), {size} [SAR 1:1 DAR 16:9], 30 kb/s, 60 fps"
            )
        };
        assert!(is_huge(&about("3840x2160")));
        assert!(!is_huge(&about("2560x1440")));
        assert!(!is_huge("no video"));
    }

    #[test]
    fn cutting_copies_only_the_chosen_part() {
        let args = cut_args(Path::new("a.mp4"), 1.5, 20.0, &[], Path::new("b.mp4")).join(" ");
        // The times have to come before the clip. After it, FFmpeg reads everything before them.
        assert!(args.contains("-ss 1.500 -to 20.000 -i a.mp4"));
        assert!(args.contains("-map 0:v -map 0:a? -c copy"));
        assert!(args.contains(" -n "));
        assert!(args.ends_with("-t 18.500 -f mp4 b.mp4"));
    }

    /// What FFmpeg says about a clip with the PC sound and the microphone, without the parts that
    /// don't matter.
    const ABOUT: &str = "  Duration: 00:00:08.00, start: 0.000000, bitrate: 2195 kb/s
  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), 60 fps (default)
    Metadata:
      handler_name    : VideoHandler
  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz (default)
    Metadata:
      handler_name    : Everything
  Stream #0:2[0x3](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz
    Metadata:
      handler_name    : PC sound
  Stream #0:3[0x4](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz
    Metadata:
      handler_name    : Microphone
At least one output file must be specified";

    #[test]
    fn finds_the_sounds_of_a_clip() {
        let found = sounds(ABOUT);
        let found: Vec<(usize, &str)> = found.iter().map(|s| (s.track, &*s.name)).collect();
        assert_eq!(found, [(1, "PC sound"), (2, "Microphone")]);
        let no_name = "Stream #0:1: Audio: aac\nAt least one output file must be specified";
        assert_eq!(sounds(no_name)[0].name, "Sound");
        let beta_2 = "Stream #0:1: Audio: aac\n    Metadata:\n      handler_name    : SoundHandler";
        assert_eq!(sounds(beta_2)[0].name, "Sound");
        assert_eq!(sounds("Stream #0:0: Video: h264"), []);
    }

    #[test]
    fn a_muted_sound_is_in_no_track_of_the_new_clip() {
        let args = |keep: &[bool]| {
            let sounds: Vec<Sound> = (1..)
                .zip(keep)
                .map(|(track, &keep)| Sound {
                    track,
                    name: "Sound".to_string(),
                    keep,
                })
                .collect();
            track_args(&sounds).join(" ")
        };
        assert_eq!(args(&[true, true]), "-map 0:v -map 0:a? -c copy");
        assert_eq!(args(&[true, false]), "-map 0:v -map 0:a:1 -c copy");
        assert_eq!(args(&[false, true]), "-map 0:v -map 0:a:2 -c copy");
        assert_eq!(args(&[false, false]), "-map 0:v -c copy");
        assert_eq!(args(&[]), "-map 0:v -map 0:a? -c copy"); // a clip without sound
        // The other two together come first, or most players would only play one of them.
        let two = args(&[true, false, true]);
        assert!(two.contains("[0:a:1][0:a:3]amix=inputs=2:normalize=0"));
        assert!(two.contains("-map 0:v -map [all] -map 0:a:1 -map 0:a:3 -c copy -c:a:0 aac"));
        assert!(two.ends_with("-metadata:s:a:0 handler_name=Everything"));
    }

    #[test]
    fn a_new_file_never_replaces_an_old_one() {
        let folder = std::env::temp_dir().join(format!("hermium-trim-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let clip = folder.join("Clip 2026-12-22 14-20-55.mp4");
        let trimmed = folder.join("Clip 2026-12-22 14-20-55-trimmed.mp4");
        assert_eq!(trimmed_name(&clip), trimmed);
        std::fs::write(&trimmed, "").unwrap();
        let second = folder.join("Clip 2026-12-22 14-20-55-trimmed-2.mp4");
        assert_eq!(trimmed_name(&clip), second);

        // The first one is deleted, but its small version is still there.
        let small = folder.join("Clip 2026-12-22 14-20-55-trimmed-small.mp4");
        std::fs::rename(&trimmed, &small).unwrap();
        assert_eq!(trimmed_name(&clip), second);

        // Another window is still making the first one.
        let unfinished = folder.join("Clip 2026-12-22 14-20-55-trimmed.mp4.unfinished");
        std::fs::rename(&small, unfinished).unwrap();
        assert_eq!(trimmed_name(&clip), second);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
