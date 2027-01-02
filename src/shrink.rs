//! Making a clip small enough to upload, for example to Discord.
//!
//! The size of a video is its length times its bitrate (how much data each second gets).
//! The length is fixed, so Hermium works out the bitrate that fits the limit and lets
//! FFmpeg make a new, smaller file next to the clip. The clip itself is never changed.
//!
//! The graphics card reads the clip (through Direct3D) and makes the new video, and FFmpeg gets a
//! limit on its memory. So shrinking while a game is being recorded stays under Hermium's limit.
//! Without an NVIDIA graphics card, the processor does both. That takes longer.

use crate::encoder::{Encoder, NO_ENCODER, NVIDIA_CARD, NVIDIA_NAME, SMALLEST};
use crate::settings::Codec;
use crate::{clip_list, clips, ffmpeg, job, memory};
use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::Duration;
use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

/// What Windows calls `FILE_SHARE_READ` and `FILE_SHARE_WRITE` together: other programs may read a
/// file and write to it while it is open, but not remove it.
const READ_AND_WRITE_ONLY: u32 = 1 | 2;
/// Below this many kilobits per second, a video looks too bad to be useful.
const WORST_BITRATE: u64 = 300;
/// Kilobits per second for the sound.
const SOUND_BITRATE: u64 = 128;
/// How often to try again with a lower bitrate if the file is still too big.
const TRIES: usize = 3;
/// How full the progress bar is before the first try and after each one, in thousandths. The first
/// one is almost always enough, so it gets nearly the whole bar. The last bit is for when it is
/// really done.
const BAR: [u16; TRIES + 1] = [0, 900, 960, 990];
/// How often to look whether FFmpeg is done, or whether you pressed Cancel.
const LOOK: Duration = Duration::from_millis(50);
/// The most memory FFmpeg gets, in megabytes. Without a limit, the graphics driver fills up to
/// 170 MB at the start (above all for trimmed clips) and keeps it, but it only needs it once.
const MEMORY_MB: usize = 80;
/// The same when the processor does it. Less, because recording needs more then.
const PROCESSOR_MEMORY_MB: usize = 55;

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
    #[error("{NO_ENCODER}")]
    NoEncoder,
    #[error("the disk with this clip is full. Make some room and try again")]
    DiskFull,
    #[error("Windows doesn't let Hermium write to the folder of this clip")]
    NotAllowed,
    #[error("FFmpeg stopped with an error ({0})")]
    Failed(ExitStatus),
    #[error("you cancelled it")]
    Cancelled,
    #[error("this clip is already being shrunk")]
    Busy,
}

/// How far shrinking is, and whether to stop it. The window and the thread that shrinks share it.
#[derive(Debug, Default)]
pub struct Progress {
    /// In thousandths.
    done: AtomicU16,
    cancelled: AtomicBool,
}

impl Progress {
    /// How much is done, from 0 to 1. Never goes down.
    pub fn done(&self) -> f32 {
        f32::from(self.done.load(Ordering::Relaxed)) / 1000.0
    }

    /// Asks to stop. The clip and an older small version of it stay as they are.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Try number `attempt` (counting from 0) has made `made` of a clip that is `length` long.
    fn update(&self, attempt: usize, made: Duration, length: Duration) {
        let (Some(&from), Some(&to)) = (BAR.get(attempt), BAR.get(attempt + 1)) else {
            return;
        };
        let part = made.as_millis() * u128::from(to - from) / length.as_millis().max(1);
        let part = u16::try_from(part).unwrap_or(u16::MAX);
        self.done
            .fetch_max(from.saturating_add(part).min(to), Ordering::Relaxed);
    }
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
    let clip = clips::newest(folder).ok_or(ShrinkError::NoClip)?;
    shrink(&clip, limit_mb, &Progress::default())
}

/// The same for the newest clip, but if it has a small version that fits, that one is good enough.
pub fn newest_to_share(folder: &Path, limit_mb: u32) -> Result<Shrunk, ShrinkError> {
    let clip = clips::newest(folder).ok_or(ShrinkError::NoClip)?;
    let small = small_name(&clip);
    if !fits(size(&clip)?, limit_mb) && size(&small).is_ok_and(|size| fits(size, limit_mb)) {
        return Ok(Shrunk::AlreadyFits(small));
    }
    shrink(&clip, limit_mb, &Progress::default())
}

/// Whether a clip of this many bytes can be shared without shrinking it.
pub fn fits(size: u64, limit_mb: u32) -> bool {
    size <= u64::from(limit_mb) * 1_000_000
}

/// Shrinks `clip` to at most `limit_mb` megabytes. `progress` says how far it is, and can stop it.
pub fn shrink(clip: &Path, limit_mb: u32, progress: &Progress) -> Result<Shrunk, ShrinkError> {
    // Discord doesn't say if its MB are 1,000,000 or 1,048,576 bytes, so use the smaller one.
    let limit = u64::from(limit_mb) * 1_000_000;
    if fits(size(clip)?, limit_mb) {
        return Ok(Shrunk::AlreadyFits(clip.to_path_buf()));
    }
    let length = length(clip)?;
    if fitting_bitrate(limit, length) < WORST_BITRATE {
        return Err(ShrinkError::TooLong(limit_mb));
    }
    let output = small_name(clip);
    let unfinished = unfinished_name(&output);
    let claimed = claim(&unfinished)?;
    let made = make(clip, limit_mb, length, &unfinished, progress);
    drop(claimed); // an open file can't get its real name
    finish(made, &unfinished, &output)?;
    clip_list::add_copy(clip, &output);
    Ok(Shrunk::Made(output))
}

/// Makes the small version of `clip` in the file `output`. If this fails, the file can be half
/// done or too big.
fn make(
    clip: &Path,
    limit_mb: u32,
    length: Duration,
    output: &Path,
    progress: &Progress,
) -> Result<(), ShrinkError> {
    let limit = u64::from(limit_mb) * 1_000_000;
    let mut bitrate = fitting_bitrate(limit, length);
    let found = Encoder::find(Codec::H264).map_err(ShrinkError::Start)?;
    let (encoder, _) = found.ok_or(ShrinkError::NoEncoder)?;

    for attempt in 0..TRIES {
        let too_low = bitrate < WORST_BITRATE || attempt + 1 == TRIES;
        let aim = match encoder {
            // The encoder of Windows often misses a low bitrate, but it has another way.
            Encoder::Processor if too_low => None,
            _ if bitrate < WORST_BITRATE => break,
            _ => Some(bitrate),
        };
        let args = shrink_args(clip, aim, output, encoder);
        run(&args, encoder, progress, |made| {
            progress.update(attempt, made, length);
        })?;
        let size = size(output)?;
        if size <= limit {
            return Ok(());
        }
        if aim.is_none() {
            break; // it doesn't get any smaller
        }
        // FFmpeg only aims for the bitrate. Lower it by as much as the file is too big.
        bitrate = bitrate * limit / size * 95 / 100;
    }
    Err(ShrinkError::TooLong(limit_mb))
}

/// Gives the `unfinished` file its real name if it was `made`. It replaces an older small version
/// only now, so that one stays if you cancel or if something goes wrong.
fn finish(
    made: Result<(), ShrinkError>,
    unfinished: &Path,
    output: &Path,
) -> Result<(), ShrinkError> {
    made.and_then(|()| std::fs::rename(unfinished, output).map_err(ShrinkError::Clip))
        .inspect_err(|_| remove(unfinished))
}

/// The bitrate of the video (in kilobits per second) that, together with the sound, fills about
/// 93% of `limit` bytes. The rest is room for the parts of the file that are not video or sound.
fn fitting_bitrate(limit: u64, length: Duration) -> u64 {
    let milliseconds = u64::try_from(length.as_millis()).unwrap_or(u64::MAX).max(1);
    // Bits per millisecond is the same as kilobits per second.
    (limit * 8 * 93 / 100 / milliseconds).saturating_sub(SOUND_BITRATE)
}

/// The instructions for FFmpeg. Kept separate so tests can check them. Without a `bitrate`, the
/// processor makes the video as small as it can.
fn shrink_args(clip: &Path, bitrate: Option<u64>, output: &Path, encoder: Encoder) -> Vec<String> {
    let mut args: Vec<String> = [
        "-nostdin",
        "-y", // replace an unfinished file from last time
        "-hide_banner",
        "-loglevel",
        "error",
        "-progress",
        "pipe:1", // say how far it is, see `made_so_far`
        "-threads",
        "1",
    ]
    .map(String::from)
    .to_vec();
    if encoder == Encoder::Nvidia {
        // Read the clip on the graphics card. Without this, FFmpeg needs up to 390 MB.
        let on_the_card = [
            "-hwaccel",
            "d3d11va",
            "-hwaccel_device",
            NVIDIA_NAME,
            "-hwaccel_output_format",
            "d3d11",
        ];
        args.extend(NVIDIA_CARD.map(String::from));
        args.extend(on_the_card.map(String::from));
    }
    args.extend(["-i".to_string(), clip.display().to_string()]);

    // With little data per second, a smaller picture looks better than a blocky big one.
    let height = match bitrate.unwrap_or(0) {
        // Without the graphics card, a big picture takes too long.
        4000.. if encoder == Encoder::Nvidia => None,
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
        let scale = match encoder {
            Encoder::Nvidia => format!("hwdownload,format=nv12,{fps}scale=-2:min({height}\\,ih)"),
            Encoder::Processor => format!("{fps}scale=-2:min({height}\\,ih),format=nv12"),
        };
        args.extend(["-filter_threads", "1", "-vf"].map(String::from));
        args.push(scale);
    }

    args.extend(encoder.args(Codec::H264, "p5"));
    if let Some(bitrate) = bitrate {
        for (name, kilobits) in [
            ("-b:v", bitrate),
            ("-maxrate", bitrate * 3 / 2),
            ("-bufsize", bitrate * 2),
        ] {
            args.extend([name.to_string(), format!("{kilobits}k")]);
        }
    } else {
        args.extend(SMALLEST.map(String::from)); // replaces the same options from before
    }
    args.extend(["-movflags", "+faststart"].map(String::from)); // starts playing right away
    // Only the first sound track, which has everything. The ? is for clips without sound.
    args.extend(["-map", "0:v:0", "-map", "0:a:0?"].map(String::from));
    args.extend(["-af", ffmpeg::SOUND_IN_TIME, "-c:a", "aac", "-b:a"].map(String::from));
    args.push(format!("{SOUND_BITRATE}k"));
    args.extend(["-f", "mp4"].map(String::from)); // the unfinished file has another ending
    args.push(output.display().to_string());
    args
}

/// Runs FFmpeg and waits until it is done, or stops it when `progress` is cancelled. `made` gets
/// how much of the new video there is, about twice a second.
fn run(
    args: &[String],
    encoder: Encoder,
    progress: &Progress,
    made: impl Fn(Duration) + Send,
) -> Result<(), ShrinkError> {
    let mut ffmpeg = ffmpeg::command()
        .args(args)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(ShrinkError::Start)?;
    // If Hermium closes while this runs, this FFmpeg stops too.
    job::stop_with_hermium(&mut ffmpeg)?;
    let memory = match encoder {
        Encoder::Nvidia => MEMORY_MB,
        Encoder::Processor => PROCESSOR_MEMORY_MB,
    };
    memory::limit(&ffmpeg, memory); // only after the line above, which would undo it
    let said = ffmpeg.stdout.take();
    let status = std::thread::scope(|threads| {
        // On its own thread, so Cancel also works when FFmpeg says nothing for a while.
        threads.spawn(move || {
            let lines = said
                .into_iter()
                .flat_map(|said| BufReader::new(said).lines());
            lines
                .map_while(Result::ok)
                .filter_map(|line| made_so_far(&line))
                .for_each(made);
        });
        wait(&mut ffmpeg, progress)
    })?;
    if status.success() {
        Ok(())
    } else if ffmpeg::disk_was_full(status) {
        Err(ShrinkError::DiskFull)
    } else if ffmpeg::was_not_allowed(status) {
        Err(ShrinkError::NotAllowed)
    } else {
        Err(ShrinkError::Failed(status))
    }
}

/// Waits until `ffmpeg` is done. If `progress` is cancelled, ends it and waits until it is gone, so
/// its file can be removed.
fn wait(ffmpeg: &mut Child, progress: &Progress) -> Result<ExitStatus, ShrinkError> {
    loop {
        if progress.is_cancelled() {
            let _ = ffmpeg.kill(); // it may have just stopped by itself, which is fine
            let _ = ffmpeg.wait();
            return Err(ShrinkError::Cancelled);
        }
        if let Some(status) = ffmpeg.try_wait().map_err(ShrinkError::Start)? {
            return Ok(status);
        }
        std::thread::sleep(LOOK);
    }
}

/// How much of the new video there is, from a line like `out_time_us=1500000` (in millionths of a
/// second). `None` for all the other things FFmpeg says, and before the first picture.
fn made_so_far(line: &str) -> Option<Duration> {
    let time = line.trim().strip_prefix("out_time_us=")?;
    Some(Duration::from_micros(time.parse().ok()?))
}

/// How long a clip is.
pub fn length(clip: &Path) -> Result<Duration, ShrinkError> {
    parse_length(&describe(clip)?).ok_or(ShrinkError::Length)
}

/// What FFmpeg says about a clip: its length and its tracks. FFmpeg prints it when it opens a
/// file, and then stops with an error because we don't tell it what to make. That error is
/// expected.
pub fn describe(clip: &Path) -> Result<String, ShrinkError> {
    let output = ffmpeg::command()
        .args(["-nostdin", "-hide_banner", "-i"])
        .arg(clip)
        .stderr(Stdio::piped()) // we read it here, so it doesn't go to the log
        .output()
        .map_err(ShrinkError::Start)?;
    Ok(String::from_utf8_lossy(&output.stderr).into_owned())
}

/// Finds the length in FFmpeg's text, which has a line like `Duration: 00:01:30.50, start: ...`.
pub fn parse_length(text: &str) -> Option<Duration> {
    let time = text.split("Duration: ").nth(1)?.split(',').next()?;
    let mut parts = time.trim().split(':');
    let hours: u32 = parts.next()?.parse().ok()?;
    let minutes: u32 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    let whole = Duration::from_secs(u64::from(hours * 3600 + minutes * 60));
    Some(whole + Duration::try_from_secs_f64(seconds).ok()?)
}

/// `VALORANT 2026-12-22 14-20-55-small.mp4` for `VALORANT 2026-12-22 14-20-55.mp4`.
pub fn small_name(clip: &Path) -> PathBuf {
    let name = clip.file_stem().unwrap_or_default().to_string_lossy();
    clip.with_file_name(format!("{name}-small.mp4"))
}

/// The name of a new clip while it is being made. It doesn't end with `.mp4`, so it isn't in
/// the list of clips yet.
pub fn unfinished_name(output: &Path) -> PathBuf {
    let name = output.file_name().unwrap_or_default().to_string_lossy();
    output.with_file_name(format!("{name}.unfinished"))
}

/// Makes an empty `unfinished` file and keeps it open. FFmpeg can still write to it, but nobody can
/// remove it. So if the tray menu and **My clips...** shrink the same clip at the same time, the
/// second one notices. A file that was left behind isn't open anymore, so it is replaced.
fn claim(unfinished: &Path) -> Result<File, ShrinkError> {
    let claimed = match std::fs::remove_file(unfinished) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => File::options()
            .write(true)
            .create_new(true)
            .share_mode(READ_AND_WRITE_ONLY)
            .open(unfinished),
    };
    claimed.map_err(|error| {
        let in_use = error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.cast_signed());
        if in_use || error.kind() == ErrorKind::AlreadyExists {
            ShrinkError::Busy
        } else {
            ShrinkError::Clip(error)
        }
    })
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
        let with = |bitrate, encoder| {
            shrink_args(Path::new("a.mp4"), bitrate, Path::new("b.mp4"), encoder).join(" ")
        };
        let args = |bitrate| with(Some(bitrate), Encoder::Nvidia);
        assert!(!args(5000).contains("scale="));
        assert!(args(2000).contains("scale=-2:min(720\\,ih)"));
        assert!(args(1000).contains("scale=-2:min(480\\,ih)"));
        assert!(args(1000).contains("fps=min(30\\,source_fps)"));
        assert!(!args(2000).contains("fps="));
        assert!(args(2000).contains("-b:v 2000k -maxrate 3000k -bufsize 4000k"));
        assert!(args(2000).contains("-map 0:v:0 -map 0:a:0? -af aresample=async=1"));
        assert!(args(2000).ends_with("b.mp4"));
        let card = "-init_hw_device d3d11va=nvidia:,vendor_id=0x10de -hwaccel d3d11va -hwaccel_device nvidia";
        assert!(args(5000).contains(card));
        assert!(args(5000).contains("-progress pipe:1"));

        // The processor never makes more than 720p.
        let slow = with(Some(5000), Encoder::Processor);
        assert!(slow.contains("-vf scale=-2:min(720\\,ih),format=nv12"));
        assert!(slow.contains("-c:v h264_mf"));
        assert!(!slow.contains("hwaccel"));
        let smallest = with(None, Encoder::Processor);
        assert!(smallest.contains("min(480\\,ih)"));
        assert!(smallest.contains("-rate_control quality -quality 10"));
        assert!(!smallest.contains("-b:v"));
    }

    #[test]
    fn reads_the_length() {
        let text = "Input #0\n  Duration: 01:02:03.50, start: 0.000000, bitrate: 8109 kb/s\n";
        assert_eq!(parse_length(text), Some(Duration::from_millis(3_723_500)));
        assert_eq!(parse_length("Duration: N/A, start: 0"), None);
        assert_eq!(parse_length("nothing"), None);
    }

    #[test]
    fn a_clip_is_not_shrunk_twice_to_share_it() {
        let folder = std::env::temp_dir().join(format!("hermium-share-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let clip = folder.join("VALORANT 2026-12-22 14-20-55.mp4");
        let small = small_name(&clip);
        let share = |clip_size: usize, small_size: usize| {
            std::fs::write(&clip, vec![0; clip_size]).unwrap();
            std::fs::write(&small, vec![0; small_size]).unwrap();
            newest_to_share(&folder, 1)
        };
        let shared = |result| match result {
            Ok(Shrunk::AlreadyFits(file)) => file,
            other => panic!("{other:?}"),
        };
        assert_eq!(shared(share(2_000_000, 900_000)), small);
        assert_eq!(shared(share(800_000, 900_000)), clip); // the clip itself looks better
        // Made for a higher limit. It has to be shrunk again, but this isn't a real video.
        assert!(share(2_000_000, 1_500_000).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(matches!(
            newest_to_share(&folder, 1),
            Err(ShrinkError::NoClip)
        ));
    }

    #[test]
    fn the_small_version_has_its_own_name() {
        assert_eq!(
            small_name(Path::new("Clip 2026-12-22 14-20-55.mp4")),
            Path::new("Clip 2026-12-22 14-20-55-small.mp4")
        );
    }

    #[test]
    fn reads_how_much_is_made() {
        let made = |line| made_so_far(line);
        assert_eq!(
            made("out_time_us=1500000"),
            Some(Duration::from_millis(1500))
        );
        assert_eq!(made("out_time_us=1500000\r"), made("out_time_us=1500000"));
        assert_eq!(made("out_time_us=N/A"), None); // before the first picture
        assert_eq!(made("out_time_us=-21333"), None);
        assert_eq!(made("out_time=00:00:01.500000"), None);
        assert_eq!(made("progress=continue"), None);
        assert_eq!(made(""), None);
    }

    /// Exactly the same thousandths, so comparing them is safe.
    fn thousandths(progress: &Progress) -> u16 {
        progress.done.load(Ordering::Relaxed)
    }

    #[test]
    fn the_progress_never_goes_back() {
        let progress = Progress::default();
        let length = Duration::from_secs(30);
        let update = |attempt, seconds| {
            progress.update(attempt, Duration::from_secs(seconds), length);
            thousandths(&progress)
        };
        assert_eq!(update(0, 0), 0);
        assert_eq!(update(0, 15), 450);
        assert_eq!(update(0, 10), 450);
        assert_eq!(update(0, 40), 900); // longer than the clip
        assert_eq!(update(1, 0), 900); // the next try starts over, but the bar doesn't
        assert_eq!(update(1, 15), 930);
        assert_eq!(update(2, 30), 990);
        assert_eq!(update(3, 30), 990); // there is no fourth try
        // A clip without a length must not divide by zero.
        progress.update(0, length, Duration::ZERO);
        assert!((progress.done() - 0.99).abs() < 0.001);
    }

    #[test]
    fn cancelling_ends_the_program() {
        // A program that would go on for a minute.
        let mut program = std::process::Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let progress = Progress::default();
        progress.cancel();
        let result = wait(&mut program, &progress);
        assert!(matches!(result, Err(ShrinkError::Cancelled)));
        assert!(program.try_wait().unwrap().is_some()); // it is gone
    }

    #[test]
    fn only_a_finished_file_replaces_the_older_one() {
        let folder = std::env::temp_dir().join(format!("hermium-shrink-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let output = folder.join("ace-small.mp4");
        let unfinished = unfinished_name(&output);
        assert_eq!(unfinished, folder.join("ace-small.mp4.unfinished"));
        std::fs::write(&output, "older").unwrap();

        std::fs::write(&unfinished, "half").unwrap();
        let result = finish(Err(ShrinkError::Cancelled), &unfinished, &output);
        assert!(matches!(result, Err(ShrinkError::Cancelled)));
        assert!(!unfinished.exists());
        assert_eq!(std::fs::read_to_string(&output).unwrap(), "older");

        std::fs::write(&unfinished, "new").unwrap();
        finish(Ok(()), &unfinished, &output).unwrap();
        assert!(!unfinished.exists());
        assert_eq!(std::fs::read_to_string(&output).unwrap(), "new");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_clip_is_only_shrunk_once_at_the_same_time() {
        let name = format!("hermium-claim-{}.unfinished", std::process::id());
        let unfinished = std::env::temp_dir().join(name);
        std::fs::write(&unfinished, "left behind").unwrap();
        let claimed = claim(&unfinished).unwrap();
        assert_eq!(size(&unfinished).unwrap(), 0); // a new file
        assert!(matches!(claim(&unfinished), Err(ShrinkError::Busy)));
        std::fs::write(&unfinished, "from FFmpeg").unwrap(); // still possible
        drop(claimed);
        assert!(claim(&unfinished).is_ok());
        std::fs::remove_file(&unfinished).unwrap();
    }
}
