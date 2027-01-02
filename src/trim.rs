//! Cutting the start and the end off a clip, and parts out of its middle.
//!
//! The part you keep is copied as it is, so cutting takes a fraction of a second and looks
//! exactly as good as the original. A video can only be copied from certain pictures on (we
//! record one every 2 seconds). If you start in between, the new file also has the pictures
//! from just before your start, with a note that tells players to skip them. That note only works
//! at the start. So after a part that you take out, the clip goes on at one of those certain pictures.

use crate::replay::ALL_SOUNDS;
use crate::shrink::{self, ShrinkError};
use crate::{clip_list, ffmpeg};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

/// How wide the small pictures of the clip are, if Windows shows everything at 100%. Their height
/// follows from the clip's shape.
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
    #[error("could not give the new file its name: {0}")]
    Name(#[source] std::io::Error),
    #[error("could not write the list of parts: {0}")]
    List(#[source] std::io::Error),
    #[error("{0}")]
    Clip(#[from] ShrinkError),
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

/// The small picture that the clip shows `at` this many seconds. `scaling` is 1.5 if Windows shows
/// everything at 150%. Then the picture needs more dots, or it looks blurry.
pub fn picture(clip: &Path, at: f64, scaling: f32) -> Result<Picture, TrimError> {
    picture_of_width(clip, at, small_width(scaling))
}

/// Only as big as it has to be, because every dot costs memory. Above 200% you can't see it anymore.
fn small_width(scaling: f32) -> usize {
    if scaling <= 1.0 {
        PICTURE_WIDTH
    } else if scaling <= 1.5 {
        PICTURE_WIDTH / 2 * 3
    } else {
        PICTURE_WIDTH * 2
    }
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

/// The moments where a clip can go on after a part that you take out, from `from` until `to` in seconds.
/// Only a picture that doesn't need the ones before it will do. We record one every 2 seconds.
pub fn full_pictures(clip: &Path, from: f64, to: f64) -> Result<Vec<f64>, TrimError> {
    let from = from.max(0.0);
    let output = ffmpeg::command()
        .args(["-nostdin", "-v", "fatal", "-discard", "nokey", "-copyts"])
        .args(["-ss", &format!("{from:.3}"), "-to", &format!("{to:.3}")])
        .arg("-i")
        .arg(clip)
        .args(["-map", "0:v:0", "-c", "copy", "-f", "framecrc", "-"])
        .output()
        .map_err(TrimError::Start)?;
    let mut moments = read_full_pictures(&String::from_utf8_lossy(&output.stdout));
    moments.retain(|at| (from..=to).contains(at));
    Ok(moments)
}

/// Reads FFmpeg's list of pictures. `#tb 0: 1/15360` says in which steps it counts, and then there is a
/// line for each picture: `0, 10752, 10752, 256, 8044, 0x692b7f91`. The third number is its moment.
/// At the end, a picture that needs others has `F=0x0`, or another even number.
fn read_full_pictures(list: &str) -> Vec<f64> {
    let step = list.lines().find_map(|line| line.strip_prefix("#tb 0: "));
    let step = step.and_then(|step| {
        let (above, below) = step.trim().split_once('/')?;
        Some(above.parse::<f64>().ok()? / below.parse::<f64>().ok()?)
    });
    let Some(step) = step else {
        return Vec::new();
    };
    let pictures = list.lines().filter(|line| !line.starts_with('#'));
    let moments = pictures.filter_map(|line| {
        let flags = line.split_once("F=0x").map(|(_, flags)| flags);
        let flags = flags.and_then(|flags| flags.split(',').next());
        let full =
            flags.is_none_or(|flags| u32::from_str_radix(flags, 16).is_ok_and(|f| f % 2 == 1));
        let moment = line.split(',').nth(2)?.trim().parse::<f64>().ok()?;
        full.then_some(moment * step)
    });
    moments.collect()
}

/// Copies the `parts` of the clip (from and to, in seconds) into a new file next to it, one after the
/// other, and returns its name. Leaves out the `sounds` you don't keep. The clip itself doesn't change.
///
/// A long clip takes a few seconds. Until it is done, the new file has another name, so nothing
/// else takes half a video for your newest clip.
pub fn cut(clip: &Path, parts: &[(f64, f64)], sounds: &[Sound]) -> Result<PathBuf, TrimError> {
    let output = trimmed_name(clip);
    let unfinished = shrink::unfinished_name(&output);
    let made = match parts {
        [(start, end)] => run(cut_args(clip, *start, *end, sounds, &unfinished)),
        _ => glue(clip, parts, sounds, &unfinished),
    };
    let made = made.and_then(|()| std::fs::rename(&unfinished, &output).map_err(TrimError::Name));
    if made.is_err() {
        let _ = std::fs::remove_file(&unfinished); // don't leave half a clip behind
    }
    made?;
    clip_list::add_copy(clip, &output);
    Ok(output)
}

/// Copies several parts of a clip into one new file.
fn glue(
    clip: &Path,
    parts: &[(f64, f64)],
    sounds: &[Sound],
    output: &Path,
) -> Result<(), TrimError> {
    let clip = std::path::absolute(clip).map_err(TrimError::List)?;
    let about = shrink::describe(&clip)?;
    let list = output.with_extension("parts.txt");
    let bookmarks = output.with_extension("bookmarks.txt");
    let made = std::fs::write(&list, part_list(&clip, parts))
        .and_then(|()| std::fs::write(&bookmarks, moved_bookmarks(&about, parts)))
        .map_err(TrimError::List)
        .and_then(|()| run(glue_args(&clip, &list, &bookmarks, parts, sounds, output)));
    let _ = std::fs::remove_file(list);
    let _ = std::fs::remove_file(bookmarks);
    made
}

/// The parts of the clip, in the form FFmpeg reads.
fn part_list(clip: &Path, parts: &[(f64, f64)]) -> String {
    // In this list, a ' in a name ends the name. So it has to be outside of the '...'.
    let clip = clip.display().to_string().replace('\'', r"'\''");
    let parts = parts.iter().enumerate().map(|(number, (from, to))| {
        // A tiny bit later, or FFmpeg could take the full picture before the right one.
        let from = if number == 0 { *from } else { from + 0.0005 };
        format!("file 'file:{clip}'\ninpoint {from:.6}\noutpoint {to:.6}\n")
    });
    let head = "ffconcat version 1.0\n".to_string();
    std::iter::once(head).chain(parts).collect()
}

/// A moment that you marked during a long recording.
#[derive(Debug, Clone, PartialEq)]
pub struct Bookmark {
    /// Where it is in the clip, in seconds.
    pub at: f64,
    pub name: String,
}

/// The bookmarks in a clip, from what FFmpeg says about it. The first chapter isn't one of them: that is
/// what comes before the first bookmark.
pub fn bookmarks(about: &str) -> Vec<Bookmark> {
    let marked = chapters(about).filter(|chapter| chapter.start > 0.0);
    marked
        .map(|chapter| Bookmark {
            at: chapter.start,
            name: if chapter.title.is_empty() {
                "Bookmark".to_string()
            } else {
                chapter.title.to_string()
            },
        })
        .collect()
}

/// A part of a video with a name. `long_recording.rs` makes one for every bookmark.
struct Chapter<'a> {
    start: f64,
    end: f64,
    title: &'a str,
}

/// The chapters of a video, from what FFmpeg says about it.
fn chapters(about: &str) -> impl Iterator<Item = Chapter<'_>> {
    // Like `Chapter #0:1: start 5.000000, end 14.000000`, and two lines later `title : Bookmark 1`.
    about.split("Chapter #").skip(1).filter_map(|chapter| {
        let (_, times) = chapter.lines().next()?.split_once(": start ")?;
        let (start, end) = times.split_once(", end ")?;
        let title = chapter.lines().filter_map(|line| line.split_once(':'));
        let title = title.skip(1).find(|(what, _)| what.trim() == "title");
        Some(Chapter {
            start: start.parse().ok()?,
            end: end.trim().parse().ok()?,
            title: title.map_or("", |(_, title)| title.trim()),
        })
    })
}

/// The bookmarks of a long recording, where they are in the new clip. They are chapters: each one goes
/// on until the next.
fn moved_bookmarks(about: &str, parts: &[(f64, f64)]) -> String {
    let moved = |at: f64| -> f64 {
        let before = parts.iter().map(|(from, to)| at.clamp(*from, *to) - from);
        before.sum()
    };
    let chapters = chapters(about).filter_map(|Chapter { start, end, title }| {
        let (start, end) = (moved(start) * 1000.0, moved(end) * 1000.0);
        (end - start >= 1.0).then(|| {
            format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={start:.0}\nEND={end:.0}\ntitle={title}\n")
        })
    });
    let head = ";FFMETADATA1\n".to_string();
    std::iter::once(head).chain(chapters).collect()
}

/// Saves the picture that the clip shows `at` this many seconds next to the clip, as big as the
/// video, and returns its name.
pub fn save_picture(clip: &Path, at: f64) -> Result<PathBuf, TrimError> {
    let output = free_name(clip, "picture", "png");
    let unfinished = shrink::unfinished_name(&output);
    let made = make_picture(clip, at, &unfinished)
        .and_then(|()| std::fs::rename(&unfinished, &output).map_err(TrimError::Name));
    if made.is_err() {
        let _ = std::fs::remove_file(&unfinished); // often there is nothing to remove
    }
    made.map(|()| output)
}

fn make_picture(clip: &Path, at: f64, output: &Path) -> Result<(), TrimError> {
    for earlier in LOOK_BACK {
        run(save_picture_args(clip, (at - earlier).max(0.0), output))?;
        if output.exists() {
            return Ok(());
        }
    }
    Err(TrimError::NoPicture)
}

/// Starts FFmpeg to make a file, and waits until it is done.
fn run(args: Vec<String>) -> Result<(), TrimError> {
    let status = ffmpeg::command().args(args).status();
    let status = status.map_err(TrimError::Start)?;
    if status.success() {
        Ok(())
    } else if ffmpeg::disk_was_full(status) {
        Err(TrimError::DiskFull)
    } else if ffmpeg::was_not_allowed(status) {
        Err(TrimError::NotAllowed)
    } else {
        Err(TrimError::Failed(status))
    }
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
fn save_picture_args(clip: &Path, at: f64, output: &Path) -> Vec<String> {
    let (at, clip) = (format!("{at:.3}"), clip.display().to_string());
    let output = output.display().to_string();
    // One thread each: a bit slower, but it needs far less memory.
    let before = ["-nostdin", "-n", "-v", "fatal", "-threads", "1"];
    let from = ["-ss", &at, "-i", &clip, "-frames:v", "1"];
    let form = ["-threads", "1", "-filter_threads", "1", "-c:v", "png"];
    // -update: use the file name as it is, or FFmpeg would put a number in place of `%d`.
    let to = ["-f", "image2", "-update", "1", &output];
    [&before[..], &from, &form, &to]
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
    // -n: never overwrite a file. "-c copy": copy video and sound as they are.
    let from = [
        "-nostdin", "-n", "-v", "fatal", "-ss", &start, "-to", &end, "-i",
    ];
    let tracks = kept_tracks(sounds);
    let tracks: Vec<&str> = tracks.iter().flat_map(|track| ["-map", track]).collect();
    let copy = ["-c", "copy", "-movflags", "+faststart"];
    // The name of an unfinished file doesn't say what is in it, so -f does.
    let to = ["-t", &length, "-f", "mp4", &output];
    [&from[..], &[&clip], &tracks, &copy, &to]
        .concat()
        .into_iter()
        .map(String::from)
        .collect()
}

/// The instructions for FFmpeg. Kept separate so tests can check them.
fn glue_args(
    clip: &Path,
    list: &Path,
    bookmarks: &Path,
    parts: &[(f64, f64)],
    sounds: &[Sound],
    output: &Path,
) -> Vec<String> {
    let length: f64 = parts.iter().map(|(from, to)| to - from).sum();
    let length = format!("{length:.3}");
    let [clip, list, bookmarks, output] =
        [clip, list, bookmarks, output].map(|path| path.display().to_string());
    // -copyts: or the pictures from just before the start would be in the clip too.
    // All parts are from the same clip, so there is nothing to convert between them.
    let from = ["-nostdin", "-n", "-v", "fatal", "-copyts", "-f", "concat"];
    let from = [
        &from[..],
        &["-safe", "0", "-auto_convert", "0", "-i", &list],
    ]
    .concat();
    // The name of the game comes from the clip itself, because the list doesn't have it.
    let about = ["-i", &clip, "-f", "ffmetadata", "-i", &bookmarks];
    let about_new = ["-map_metadata", "1", "-map_chapters", "2"];
    let tracks = kept_tracks(sounds);
    let tracks: Vec<&str> = tracks.iter().flat_map(|track| ["-map", track]).collect();
    let copy = ["-c", "copy", "-movflags", "+faststart"];
    let to = ["-t", &length, "-f", "mp4", &output];
    [&from[..], &about, &tracks, &about_new, &copy, &to]
        .concat()
        .into_iter()
        .map(String::from)
        .collect()
}

/// The tracks for the new clip, the way FFmpeg calls them.
fn kept_tracks(sounds: &[Sound]) -> Vec<String> {
    if sounds.iter().all(|sound| sound.keep) {
        // The ? is for clips without sound. Bookmarks are in a track of their own, which FFmpeg makes
        // again. With just "0", the new clip would get it twice.
        return ["0:v", "0:a?"].map(String::from).to_vec();
    }
    // The track with everything together has the muted sound in it too, so it can't stay.
    let kept = sounds.iter().filter(|sound| sound.keep);
    let kept = kept.map(|sound| format!("0:a:{}", sound.track));
    std::iter::once("0:v".to_string()).chain(kept).collect()
}

/// `VALORANT 2026-12-22 14-20-55-trimmed.mp4` for `VALORANT 2026-12-22 14-20-55.mp4`, or with a
/// number if that already exists. Also if only its small version is left: shrinking the new clip
/// would replace that one. Or if another window is making a clip with that name right now.
fn trimmed_name(clip: &Path) -> PathBuf {
    free_name(clip, "trimmed", "mp4")
}

/// The name of the clip with `what` it is after it, or also with a number if that already exists.
fn free_name(clip: &Path, what: &str, kind: &str) -> PathBuf {
    let name = clip.file_stem().unwrap_or_default().to_string_lossy();
    let mut path = clip.with_file_name(format!("{name}-{what}.{kind}"));
    let mut number = 2;
    while path.exists()
        || shrink::small_name(&path).exists()
        || shrink::unfinished_name(&path).exists()
    {
        path = clip.with_file_name(format!("{name}-{what}-{number}.{kind}"));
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

    #[test]
    fn several_parts_are_copied_one_after_the_other() {
        let parts = [(1.5, 20.0), (32.016_667, 40.0)];
        let list = part_list(Path::new("It's.mp4"), &parts);
        let expected = r"ffconcat version 1.0
file 'file:It'\''s.mp4'
inpoint 1.500000
outpoint 20.000000
file 'file:It'\''s.mp4'
inpoint 32.017167
outpoint 40.000000
";
        assert_eq!(list, expected);
        let [clip, list, marks, output] = ["a.mp4", "l", "b", "c.mp4"].map(Path::new);
        let args = glue_args(clip, list, marks, &parts, &[], output).join(" ");
        assert!(args.contains("-copyts -f concat -safe 0 -auto_convert 0 -i l -i a.mp4"));
        assert!(args.contains("-map 0:v -map 0:a? -map_metadata 1 -map_chapters 2 -c copy"));
        assert!(args.contains(" -n "));
        assert!(args.ends_with("-t 26.483 -f mp4 c.mp4"));
    }

    /// What FFmpeg says about the bookmarks of a long recording.
    const CHAPTERS: &str = "  Chapters:
    Chapter #0:0: start 0.000000, end 5.000000
      Metadata:
        title           : Start
    Chapter #0:1: start 5.000000, end 14.000000
      Metadata:
        title           : Bookmark 1
    Chapter #0:2: start 14.000000, end 16.000000
      Metadata:
        title           : Bookmark 2
    Chapter #0:3: start 16.000000, end 30.000000
      Metadata:
        title           : Bookmark 3
  Stream #0:0[0x1](und): Video: h264 (High)";

    #[test]
    fn finds_the_bookmarks_of_a_clip() {
        let found = bookmarks(CHAPTERS);
        let found: Vec<(f64, &str)> = found.iter().map(|b| (b.at, &*b.name)).collect();
        let expected = [
            (5.0, "Bookmark 1"),
            (14.0, "Bookmark 2"),
            (16.0, "Bookmark 3"),
        ];
        assert_eq!(found, expected);
        let no_name = "Chapter #0:0: start 3.500000, end 5.000000\n  Stream #0:0: Video: h264";
        assert_eq!(bookmarks(no_name)[0].name, "Bookmark");
        assert_eq!(bookmarks("Chapter #0:0: start soon, end later"), []);
        assert_eq!(bookmarks(ABOUT), []);
    }

    #[test]
    fn bookmarks_move_with_their_part() {
        let moved = moved_bookmarks(CHAPTERS, &[(2.0, 10.0), (18.0, 25.0)]);
        let chapter = |start, end, title| {
            format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={start}\nEND={end}\ntitle={title}\n")
        };
        let expected = [
            ";FFMETADATA1\n".to_string(),
            chapter(0, 3000, "Start"),
            chapter(3000, 8000, "Bookmark 1"), // the second one is taken out
            chapter(8000, 15000, "Bookmark 3"),
        ];
        assert_eq!(moved, expected.concat());
        assert_eq!(moved_bookmarks("no chapters", &[]), ";FFMETADATA1\n");
    }

    #[test]
    fn finds_the_pictures_where_a_clip_can_go_on() {
        let list = "#software: Lavf61.7.100
#tb 0: 1/15360
#media_type 0: video
0,     -19968,     -19968,      256,     8101, 0x234be05e, F=0x5
0,     -19712,     -19712,      256,      701, 0x234be05e, F=0x4
0,      10752,      10752,      256,     8044, 0x692b7f91
0,      11008,      11008,      256,      804, 0x692b7f91, F=0x0
0,      41472,      41472,      256,     8965, 0x4edb42e3, S=1,        1, 0x00e000e0
";
        assert_eq!(read_full_pictures(list), [-1.3, 0.7, 2.7]);
        assert_eq!(read_full_pictures(""), [] as [f64; 0]);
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
        let tracks = |pc: bool, microphone: bool| {
            let mut sounds = sounds(ABOUT);
            (sounds[0].keep, sounds[1].keep) = (pc, microphone);
            kept_tracks(&sounds)
        };
        assert_eq!(tracks(true, true), ["0:v", "0:a?"]);
        assert_eq!(tracks(true, false), ["0:v", "0:a:1"]);
        assert_eq!(tracks(false, true), ["0:v", "0:a:2"]);
        assert_eq!(tracks(false, false), ["0:v"]);
        assert_eq!(kept_tracks(&[]), ["0:v", "0:a?"]); // a clip without sound
    }

    #[test]
    fn a_picture_is_as_big_as_the_video_and_keeps_its_name() {
        let (clip, output) = (Path::new("a.mp4"), Path::new("50%d.png"));
        let args = save_picture_args(clip, 1.5, output).join(" ");
        assert!(args.contains("-ss 1.500 -i a.mp4 -frames:v 1"));
        assert!(args.contains(" -n "));
        assert!(!args.contains("scale"));
        assert!(args.ends_with("-update 1 50%d.png"));
        assert_eq!(
            free_name(Path::new("no-folder-like-this/a.mp4"), "picture", "png"),
            Path::new("no-folder-like-this/a-picture.png")
        );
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

    #[test]
    fn small_pictures_are_sharp_when_windows_makes_everything_bigger() {
        let widths = [1.0, 1.25, 1.5, 1.75, 2.0, 3.0].map(small_width);
        assert_eq!(widths, [320, 480, 480, 640, 640, 640]);
    }
}
