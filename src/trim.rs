//! Cutting the start and the end off a clip.
//!
//! The part you keep is copied as it is, so cutting takes a fraction of a second and looks
//! exactly as good as the original. A video can only be copied from certain pictures on (we
//! record one every 2 seconds). If you start in between, the new file also has the pictures
//! from just before your start, with a note that tells players to skip them.

use crate::ffmpeg;
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

/// How wide the small pictures of the clip are. Their height follows from the clip's shape.
const PICTURE_WIDTH: usize = 320;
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
    #[error("FFmpeg stopped with an error ({0})")]
    Failed(ExitStatus),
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
        let image = ColorImage::from_rgb([self.width, self.height], &self.dots);
        window.load_texture("picture", image, TextureOptions::default())
    }
}

/// The picture that the clip shows `at` this many seconds.
pub fn picture(clip: &Path, at: f64) -> Result<Picture, TrimError> {
    for earlier in LOOK_BACK {
        let output = ffmpeg::command()
            .args(picture_args(clip, (at - earlier).max(0.0)))
            .output()
            .map_err(TrimError::Start)?;
        let height = output.stdout.len() / (PICTURE_WIDTH * 3);
        if height > 0 {
            return Ok(Picture {
                width: PICTURE_WIDTH,
                height,
                dots: output.stdout,
            });
        }
    }
    Err(TrimError::NoPicture)
}

/// Copies the part from `start` until `end` (in seconds) into a new file next to the clip, and
/// returns its name. The clip itself doesn't change.
pub fn cut(clip: &Path, start: f64, end: f64) -> Result<PathBuf, TrimError> {
    let output = trimmed_name(clip);
    let status = ffmpeg::command()
        .args(cut_args(clip, start, end, &output))
        .status()
        .map_err(TrimError::Start)?;
    if status.success() {
        return Ok(output);
    }
    let _ = std::fs::remove_file(&output); // don't leave half a clip behind
    Err(TrimError::Failed(status))
}

/// The instructions for FFmpeg. Kept separate so tests can check them.
fn picture_args(clip: &Path, at: f64) -> Vec<String> {
    let (at, clip) = (format!("{at:.3}"), clip.display().to_string());
    let scale = format!("scale={PICTURE_WIDTH}:-2");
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
fn cut_args(clip: &Path, start: f64, end: f64, output: &Path) -> Vec<String> {
    let (start, end) = (format!("{start:.3}"), format!("{end:.3}"));
    let (clip, output) = (clip.display().to_string(), output.display().to_string());
    // -n: never overwrite a file. "-c copy": copy video and sound as they are.
    let from = [
        "-nostdin", "-n", "-v", "fatal", "-ss", &start, "-to", &end, "-i",
    ];
    let to = [&clip, "-map", "0", "-c", "copy", "-movflags", "+faststart"];
    [&from[..], &to, &[&output]]
        .concat()
        .into_iter()
        .map(String::from)
        .collect()
}

/// `clip-123-trimmed.mp4` for `clip-123.mp4`, or with a number if that already exists.
fn trimmed_name(clip: &Path) -> PathBuf {
    let name = clip.file_stem().unwrap_or_default().to_string_lossy();
    let mut path = clip.with_file_name(format!("{name}-trimmed.mp4"));
    let mut number = 2;
    while path.exists() {
        path = clip.with_file_name(format!("{name}-trimmed-{number}.mp4"));
        number += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutting_copies_only_the_chosen_part() {
        let args = cut_args(Path::new("a.mp4"), 1.5, 20.0, Path::new("b.mp4")).join(" ");
        // The times have to come before the clip. After it, FFmpeg reads everything before them.
        assert!(args.contains("-ss 1.500 -to 20.000 -i a.mp4"));
        assert!(args.contains("-map 0 -c copy"));
        assert!(args.contains(" -n "));
        assert!(args.ends_with("b.mp4"));
    }

    #[test]
    fn a_new_file_never_replaces_an_old_one() {
        let folder = std::env::temp_dir().join(format!("hermium-trim-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let clip = folder.join("clip-123.mp4");
        assert_eq!(trimmed_name(&clip), folder.join("clip-123-trimmed.mp4"));
        std::fs::write(folder.join("clip-123-trimmed.mp4"), "").unwrap();
        assert_eq!(trimmed_name(&clip), folder.join("clip-123-trimmed-2.mp4"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
