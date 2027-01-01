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
//! with anti-cheat) and makes the video on the NVIDIA chip (NVENC), or on the processor if there
//! is none (see `encoder.rs`).

use crate::encoder::{Encoder, NO_ENCODER, NVIDIA_CARD, NVIDIA_NAME};
use crate::memory;
use crate::picture::{Limits, Picture, picture};
use crate::settings::{Codec, FrameRateMode, Settings};
use crate::shrink;
use crate::sound::{self, Moment, Sound};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Length of one piece of video, in seconds.
pub const SEGMENT_SECONDS: u32 = 2;
/// How much longer than asked a clip can get, in seconds. It starts with a whole piece, so a bit
/// of extra time is normal.
pub const LONGER_CLIP: u32 = 2 * SEGMENT_SECONDS;
/// File FFmpeg keeps up to date with the names of the finished pieces, oldest first.
pub const SEGMENT_LIST: &str = "segments.txt";
/// The widest picture NVIDIA's H.264 encoder takes. H.265 and AV1 go up to 8192.
const H264_MAX_WIDTH: u64 = 4096;
/// The most memory FFmpeg gets when the processor makes the video, in megabytes. The encoder of
/// Windows fills up to 450 MB, but hardly uses most of it.
const PROCESSOR_MEMORY_MB: usize = 75;

/// How long to keep trying to give a new clip its name, and how long to wait in between.
const NAME_TIME: Duration = Duration::from_secs(2);
const NAME_WAIT: Duration = Duration::from_millis(50);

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
    #[error(transparent)]
    Sound(#[from] sound::SoundError),
    #[error("{NO_ENCODER}")]
    NoEncoder,
    // Windows only sends pictures when something on the screen changes, so on a still screen
    // waiting alone doesn't help.
    #[error(
        "nothing is recorded yet. Hermium may have just started, or nothing has moved on the \
         screen yet. Move something, wait a few seconds and try again"
    )]
    NothingRecorded,
    #[error("saving the clip failed ({0})")]
    SaveFailed(std::process::ExitStatus),
    #[error("could not give the new clip its name: {0}")]
    Name(#[source] std::io::Error),
}

/// Where the pieces of video are kept: `%LOCALAPPDATA%\Hermium\buffer`.
pub fn buffer_folder() -> PathBuf {
    std::env::var("LOCALAPPDATA")
        .map_or_else(|_| std::env::temp_dir(), PathBuf::from)
        .join("Hermium")
        .join("buffer")
}

/// Finds out what can make the video on this PC, and the settings that fit it.
pub fn find_encoder(settings: &Settings) -> Result<(Encoder, Settings), ReplayError> {
    let found = Encoder::find(settings.codec).map_err(start_error)?;
    let (encoder, codec) = found.ok_or(ReplayError::NoEncoder)?;
    Ok((encoder, encoder.fit(codec, settings)))
}

/// Empties the buffer folder and starts FFmpeg recording into it, in the background. `encoder`
/// and `settings` come from `find_encoder`. Also returns when the recording started, which gets more
/// exact while it runs.
pub fn start(
    settings: &Settings,
    encoder: Encoder,
    folder: &Path,
) -> Result<(Child, StartTime), ReplayError> {
    let io_error = |source| ReplayError::Io {
        path: folder.to_path_buf(),
        source,
    };
    if folder.exists() {
        std::fs::remove_dir_all(folder).map_err(io_error)?; // pieces left from last time
    }
    std::fs::create_dir_all(folder).map_err(io_error)?;

    let size = crate::screens::size(settings.monitor);
    // FFmpeg counts the screens in Windows' order, Hermium with the main screen first.
    let screen = Settings {
        monitor: crate::screens::capture_index(settings.monitor),
        ..settings.clone()
    };
    let fps = settings.video().fps;
    // The processor has enough to do, and variable clips keep every picture they get.
    let asked = if encoder == Encoder::Nvidia && settings.frame_rate_mode == FrameRateMode::Constant
    {
        pictures_to_ask(fps, crate::screens::fastest())
    } else {
        fps
    };
    let mut ffmpeg = crate::ffmpeg::command()
        .args(buffer_args(&screen, encoder, size, asked))
        .current_dir(folder) // FFmpeg writes the pieces here
        .stdout(Stdio::piped()) // and says here how much it has made
        .spawn()
        .map_err(start_error)?;
    crate::job::stop_with_hermium(&mut ffmpeg)?;
    if encoder == Encoder::Processor {
        memory::limit(&ffmpeg, PROCESSOR_MEMORY_MB); // only after the line above, which would undo it
    }
    let delay = encoder.delay(fps);
    let said = ffmpeg.stdout.take();
    let start = said.map(|said| StartTime::follow(said, delay));
    Ok((ffmpeg, start.unwrap_or_default()))
}

/// Sorts a "could not start FFmpeg" error into the right `ReplayError`.
/// Only a missing program means "not found"; anything else keeps its real reason.
pub fn start_error(error: std::io::Error) -> ReplayError {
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
pub fn loop_size(clip_seconds: u32) -> u32 {
    pieces_per_clip(clip_seconds) + 3
}

/// What `buffer_args` records of a screen of `screen` pixels, and how big.
fn picture_of(settings: &Settings, encoder: Encoder, screen: (u32, u32)) -> Picture {
    let height = settings.video().resolution.height();
    let limits = Limits {
        // The processor gets no more pixels than a 16:9 picture of the same height.
        pixels: height
            .filter(|_| encoder == Encoder::Processor)
            .map(|height| u64::from(height) * u64::from(height) * 16 / 9),
        width: (settings.codec == Codec::H264).then_some(H264_MAX_WIDTH),
    };
    picture(screen, height, settings.aspect_ratio, limits)
}

/// The width and height of the clips that `settings` and `encoder` make of a screen of `screen`
/// pixels.
pub fn clip_size(settings: &Settings, encoder: Encoder, screen: (u32, u32)) -> (u32, u32) {
    let picture = picture_of(settings, encoder, screen);
    let [left, top, right, bottom] = picture.crop;
    picture.size.unwrap_or((
        screen.0.saturating_sub(left + right),
        screen.1.saturating_sub(top + bottom),
    ))
}

/// How many pictures a second to ask Windows for, to get at least `fps`. `refresh` is how often the
/// fastest screen shows a new picture.
///
/// Windows only sends a picture when a screen shows a new one. With 320 a second and 60 asked, it has
/// to wait for every 6th, and that makes only 53 a second. So this asks for every 5th (64), and FFmpeg
/// skips the few that are too many. It asks for 3 % more than that, because asking for exactly 64 can
/// miss one that comes a tiny bit early.
fn pictures_to_ask(fps: u32, refresh: u32) -> u32 {
    // Windows says 59 or 119 for screens with 59.94 or 119.88.
    match (refresh + 1) / fps.max(1) {
        0 => fps, // a slower screen: Windows sends everything it shows
        every => (refresh * 103).div_ceil(every * 100),
    }
}

/// The instructions for FFmpeg's nonstop recording. Kept separate so tests can check it.
/// `settings.monitor` goes to FFmpeg as it is, so `start` changes it to FFmpeg's number first.
/// `screen` is the width and height of that screen in pixels, and `asked` is how many pictures a
/// second Windows should send.
pub fn buffer_args(
    settings: &Settings,
    encoder: Encoder,
    screen: (u32, u32),
    asked: u32,
) -> Vec<String> {
    // Enough for the longest clip any hotkey saves.
    let pieces = pieces_per_clip(settings.longest_clip());
    let video = settings.video();
    let picture = picture_of(settings, encoder, screen);
    // Cutting and shrinking the picture happen on the graphics card, inside Windows Graphics
    // Capture. The size already has the right shape, so "scale" fills it without black bars.
    let sides = ["crop_left", "crop_top", "crop_right", "crop_bottom"];
    let mut options: Vec<String> = sides
        .iter()
        .zip(picture.crop)
        .filter(|&(_, pixels)| pixels > 0)
        .map(|(side, pixels)| format!("{side}={pixels}"))
        .collect();
    if let Some((width, height)) = picture.size {
        options.push(format!("width={width}:height={height}:resize_mode=scale"));
    }
    let size = if options.is_empty() {
        String::new()
    } else {
        format!(":{}", options.join(":"))
    };
    // Video stores colors in another way than a screen, and there are several ways to do it. The
    // labels (setparams) say which one was used, because a player that guesses wrong shows slightly
    // wrong colors. The NVIDIA chip changes the colors by itself, always in the way called BT.601.
    // The processor needs the pictures in normal memory, with the colors already changed.
    let for_encoder = match encoder {
        Encoder::Nvidia => ",setparams=range=tv:colorspace=bt470bg",
        Encoder::Processor => {
            ",hwdownload,format=bgra,scale=out_color_matrix=bt709:out_range=tv,format=nv12,\
             setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709"
        }
    };
    let source = format!(
        "gfxcapture=monitor_idx={}:max_framerate={asked}:capture_cursor={}{size}{for_encoder}",
        settings.monitor, settings.show_cursor
    );
    let segment_seconds = SEGMENT_SECONDS.to_string();
    // "2 seconds after the last forced keyframe", not "every 2 seconds since the start":
    // after a still moment the second rule would fire many times in a row and make
    // pieces with only one frame.
    let keyframe_rule = format!("expr:isnan(prev_forced_t)+gte(t,prev_forced_t+{SEGMENT_SECONDS})");
    let fps = video.fps.to_string();
    // Constant: exactly `fps` frames every second, repeating a frame when the screen is still.
    // Variable: only the frames Windows sends, which is fewer when little moves.
    let frame_timing: &[&str] = match settings.frame_rate_mode {
        FrameRateMode::Constant => &["-fps_mode", "cfr", "-r", &fps],
        FrameRateMode::Variable => &["-fps_mode", "vfr"],
    };
    // Aim for the chosen bitrate on average, allow short peaks of 1.5 times that.
    let bitrate = format!("{}M", video.bitrate_mbps);
    let max_bitrate = format!("{}k", video.bitrate_mbps * 1500);
    let buffer_size = format!("{}M", video.bitrate_mbps * 2);
    let list_size = (pieces + 1).to_string();
    let wrap = loop_size(settings.longest_clip()).to_string();

    let start = [
        "-nostdin", // never wait for keyboard input
        "-hide_banner",
        "-loglevel",
        "error", // only show real problems
        "-progress",
        "pipe:1", // say how much is made, see `StartTime`
        "-stats_period",
        "0.016", // in seconds, so for about every picture
        "-filter_threads",
        "1", // more of them would only cost memory
    ];
    // Record with the card that also makes the video.
    let card = match encoder {
        Encoder::Nvidia => [&NVIDIA_CARD[..], &["-filter_hw_device", NVIDIA_NAME]].concat(),
        Encoder::Processor => Vec::new(),
    };
    let source = ["-filter_complex", &source]; // the video source: Windows Graphics Capture
    let mut make_video = encoder.args(settings.codec, "p4");
    if encoder == Encoder::Nvidia {
        // Make every keyframe below one that a clip can start with.
        make_video.extend(["-forced-idr", "1"].map(String::from));
        // Every picture only needs the one before it. Then a player keeps fewer pictures in memory,
        // which matters in 4K. We measured no difference in quality or size.
        make_video.extend(["-dpb_size", "1"].map(String::from));
    }
    let rest = [
        "-b:v",
        &bitrate,
        "-maxrate",
        &max_bitrate,
        "-bufsize",
        &buffer_size,
        // Start every piece with a full picture ("keyframe"), so pieces can be glued anywhere.
        // Done by time (every 2 seconds), so it also works with a variable frame rate.
        "-force_key_frames",
        &keyframe_rule,
        "-f",
        "segment", // cut the video into pieces
        "-segment_time",
        &segment_seconds,
        "-segment_wrap",
        &wrap, // reuse old file names: the loop of tape
        "-segment_list",
        SEGMENT_LIST,
        "-segment_list_type",
        "csv", // each line: file name, start time, end time
        "-segment_list_size",
        &list_size,
        "-segment_format",
        "matroska", // MKV: works for every format, including AV1
        // Write every frame to disk right away (and close MKV "clusters" every 0.1 s),
        // so the newest 1 to 2 seconds are already on disk when you save.
        "-segment_format_options",
        "flush_packets=1:cluster_time_limit=100",
        "seg%04d.mkv",
    ];

    let text = |args: &[&str]| args.iter().map(ToString::to_string).collect::<Vec<_>>();
    let before = [&start, &card[..], &source, frame_timing].concat();
    [text(&before), make_video, text(&rest)].concat()
}

/// When the first picture of a recording was made. The right sound for a clip is found with it.
///
/// FFmpeg says about 60 times a second how much video it has made. Now minus that is when the
/// first picture was made, or a bit later if FFmpeg was slow for a moment or the screen stood
/// still. So the earliest answer during a recording is the best one.
#[derive(Clone, Debug, Default)]
pub struct StartTime(Arc<Mutex<Progress>>);

/// What FFmpeg said about a recording.
#[derive(Debug, Default)]
struct Progress {
    /// The earliest answer to when the first picture was made.
    start: Option<Moment>,
    /// How much video there is.
    made: Duration,
}

impl StartTime {
    /// Listens to what FFmpeg says until it stops. `delay` is how long the encoder keeps a picture
    /// to itself.
    fn follow(said: ChildStdout, delay: Duration) -> StartTime {
        let start = StartTime::default();
        let earliest = StartTime(start.0.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(said).lines().map_while(Result::ok) {
                if let Some(made) = made_so_far(&line) {
                    earliest.update(Moment::now(), made, delay);
                }
            }
        });
        start
    }

    /// At the moment `now`, the recording was `made` long, and FFmpeg had `delay` more to itself.
    pub fn update(&self, now: Moment, made: Duration, delay: Duration) {
        let mut progress = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let found = now.plus_seconds(-(made + delay).as_secs_f64());
        progress.start = Some(progress.start.map_or(found, |start| start.min(found)));
        progress.made = made;
    }

    /// When the first picture was made, and how much video there is. `None` before the first picture.
    pub fn progress(&self) -> Option<(Moment, Duration)> {
        let progress = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Some((progress.start?, progress.made))
    }

    /// How much video there is, and how much is missing until now. On a still screen the second one
    /// grows, because no pictures come. `None` before the first picture.
    pub fn made_and_missing(&self) -> Option<(Duration, Duration)> {
        let progress = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let so_far = Moment::now().seconds_since(progress.start?);
        let missing = Duration::try_from_secs_f64(so_far).ok()?;
        Some((progress.made, missing.saturating_sub(progress.made)))
    }

    /// Waits until there is video up to the moment `end`. On a still screen no more pictures come, so
    /// this stops when there is nothing new for `PICTURE_TIME`.
    ///
    /// After a long still moment, FFmpeg first makes copies of the last picture for all that time, and
    /// that can take many seconds. This waits for that, but at most for `CATCH_UP_TIME`.
    pub fn wait_until_made(&self, end: Moment) {
        let started = Instant::now();
        let (mut last, mut last_new) = (Duration::ZERO, started);
        while started.elapsed() < CATCH_UP_TIME {
            let (start, made) = {
                let progress = self.0.lock().unwrap_or_else(PoisonError::into_inner);
                (progress.start, progress.made)
            };
            if start.is_none_or(|start| made.as_secs_f64() >= end.seconds_since(start)) {
                return;
            }
            if made != last {
                (last, last_new) = (made, Instant::now());
            } else if last_new.elapsed() >= PICTURE_TIME {
                return;
            }
            std::thread::sleep(PICTURE_WAIT);
        }
    }

    /// The best answer so far, or `None` while the buffer `folder` has no finished piece, because
    /// then there is nothing to save yet.
    pub fn get(&self, folder: &Path) -> Option<Moment> {
        let list = std::fs::metadata(folder.join(SEGMENT_LIST)).ok()?;
        let start = self.0.lock().unwrap_or_else(PoisonError::into_inner).start;
        start.filter(|_| list.len() > 0)
    }
}

/// How much video FFmpeg has made, from a line like `out_time_us=1500000` (in millionths of a
/// second). `None` for all the other things it says, and before the first picture.
fn made_so_far(line: &str) -> Option<Duration> {
    let time = line.trim().strip_prefix("out_time_us=")?.parse().ok()?;
    (time > 0).then(|| Duration::from_micros(time))
}

/// A clip that is going to be saved.
#[derive(Debug, Clone, Copy)]
pub struct NewClip<'a> {
    /// Its length, at most `settings.longest_clip()`.
    pub seconds: u32,
    /// The game in it, or `""` if it is your screen.
    pub game: &'a str,
    pub output: &'a Path,
}

/// The instructions for FFmpeg that write the name of the `game` in the video, so you can still tell
/// after you rename or move it. Windows and video players call this the album. The title stays empty:
/// some players show that instead of the name you gave the file.
pub fn game_args(game: &str) -> Vec<String> {
    if game.is_empty() {
        return Vec::new();
    }
    vec!["-metadata".to_string(), format!("album={game}")]
}

/// Glues the newest pieces into the new `clip`, with the `sounds` that belong to them if there are any.
/// `settings` are what they were recorded with. `microphone_volume` is in percent.
/// `start` is when the first picture was recorded. Takes about a second.
///
/// Until the clip is done, the file has another name. So if Hermium or the PC stops while saving,
/// there is no clip that doesn't play.
pub fn save_clip(
    folder: &Path,
    settings: &Settings,
    clip: NewClip,
    sounds: &[Sound],
    microphone_volume: u32,
    start: &StartTime,
) -> Result<(), ReplayError> {
    let io_error = |source| ReplayError::Io {
        path: folder.to_path_buf(),
        source,
    };
    // When the recording started and ended, if there is sound.
    let sounds_end = sounds.iter().map(Sound::end).min();
    let times = start.get(folder).zip(sounds_end);
    // Then wait until the last pictures before that moment are on disk too.
    start.wait_until_made(sounds_end.unwrap_or_else(Moment::now));
    let list = match std::fs::read_to_string(folder.join(SEGMENT_LIST)) {
        Ok(list) => list,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ReplayError::NothingRecorded);
        }
        Err(e) => return Err(io_error(e)),
    };
    let finished = parse_piece_list(&list);
    let Some(newest) = finished.last() else {
        return Err(ReplayError::NothingRecorded);
    };
    // Also take the piece being recorded right now, so the clip ends at the moment you pressed the key.
    let current = piece_after(&newest.name, loop_size(settings.longest_clip())).and_then(|name| {
        let start = wait_for_picture(&folder.join(&name), newest.start)?;
        Some((name, start))
    });
    let current_start = current.as_ref().map(|&(_, start)| start);
    let finished = without_gaps(finished, |piece| folder.join(&piece.name).exists());
    if finished.is_empty() && current_start.is_none() {
        return Err(ReplayError::NothingRecorded);
    }
    // While waiting, a new piece may have started. Then the clip needs one more from before.
    let count = pieces_per_clip(clip.seconds) + u32::from(times.is_some());
    let end = times.map(|(start, end)| end.seconds_since(start));
    let part = choose_part(finished, current_start, count, clip.seconds, end);

    let concat_path = folder.join("clip-list.txt");
    let concat = concat_list(&part.pieces, current);
    std::fs::write(&concat_path, concat).map_err(io_error)?;

    let mut save = crate::ffmpeg::command();
    save
        // -nostdin: never wait for keyboard input. -n: never overwrite a file; fail instead.
        .args(["-nostdin", "-n", "-hide_banner", "-loglevel", "fatal"])
        .args(ONLY_COPY)
        .args(["-f", "concat", "-i"])
        .arg(&concat_path);
    if let Some((start, end)) = times {
        let clip_start = start.plus_seconds(part.start);
        let (rate, channels) = (sound::RATE.to_string(), sound::CHANNELS.to_string());
        for sound in sounds {
            let sound_path = folder.join(sound.clip_file_name());
            sound.copy(clip_start, end, &sound_path)?;
            save.args(["-f", "s16le", "-ar", &rate, "-ac", &channels, "-i"])
                .arg(sound_path);
        }
        let tracks: Vec<(&str, u32)> = sounds
            .iter()
            .map(|sound| {
                let volume = if sound.is_microphone() {
                    microphone_volume
                } else {
                    100
                };
                (sound.track_name(), volume)
            })
            .collect();
        save.args(sound_args(&tracks))
            // The video goes on while we save. Stop both at the moment the key was pressed.
            .args(["-t", &format!("{:.3}", end.seconds_since(clip_start))]);
    }
    save.args(["-c:v", "copy"]) // copy the video as it is: no re-encoding
        .args(game_args(clip.game))
        .args(["-movflags", "+faststart"]); // lets players start the MP4 right away
    if let Some(tag) = settings.codec.mp4_tag() {
        save.args(["-tag:v", tag]);
    }
    let unfinished = shrink::unfinished_name(clip.output);
    save.args(["-f", "mp4"]).arg(&unfinished); // its name doesn't tell FFmpeg what to make
    let mut ffmpeg = save.spawn().map_err(start_error)?;
    // If Hermium closes while saving, this FFmpeg stops too.
    crate::job::stop_with_hermium(&mut ffmpeg)?;
    let status = ffmpeg.wait().map_err(io_error)?;

    let saved = if status.success() {
        give_name(&unfinished, clip.output).map_err(ReplayError::Name)
    } else {
        Err(ReplayError::SaveFailed(status))
    };
    if saved.is_err() {
        let _ = std::fs::remove_file(&unfinished); // often there is nothing to remove
    }
    saved
}

/// Gives the `unfinished` file its real name. A virus scanner may look at a new file for a moment,
/// and then it can't get another name. A clip is too important for that, so this tries again.
/// Windows would replace a file that already has the name, so it never does that.
pub fn give_name(unfinished: &Path, output: &Path) -> std::io::Result<()> {
    let started = Instant::now();
    loop {
        if output.exists() {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        let named = std::fs::rename(unfinished, output);
        if named.is_ok() || started.elapsed() >= NAME_TIME {
            return named;
        }
        std::thread::sleep(NAME_WAIT);
    }
}

/// The name of the first sound track of a clip with more than one sound. It has all of them.
pub const ALL_SOUNDS: &str = "Everything";

/// Keeps sound that became too loud from crackling. It does nothing to the rest.
pub const LIMITER: &str = "alimiter=level=0:latency=1";

/// The instructions for FFmpeg that put every sound on its own track. `sounds` has the name and
/// the volume in percent of every sound, in the order of the inputs after the video.
///
/// With more than one sound, there is an extra first track with everything together, because
/// Discord and most video players only play the first track.
pub fn sound_args(sounds: &[(&str, u32)]) -> Vec<String> {
    let together = sounds.len() > 1;
    let mut filters = Vec::new();
    let mut tracks = Vec::new(); // where each track comes from, and its name
    let mut inputs = String::new(); // what goes into the track with everything
    for (number, (name, volume)) in (1..).zip(sounds) {
        let mut from = format!("{number}:a");
        let mut input = format!("[{from}]");
        if *volume != 100 {
            let louder = format!("{input}volume={volume}/100,{LIMITER}");
            from = format!("[own{number}]");
            // FFmpeg can use the result of a filter only once, so make two of it if needed.
            if together {
                input = format!("[mix{number}]");
                filters.push(format!("{louder},asplit{from}{input}"));
            } else {
                filters.push(format!("{louder}{from}"));
            }
        }
        inputs += &input;
        tracks.push((from, *name));
    }
    if together {
        // normalize=0: keep every sound as loud as it was.
        let count = sounds.len();
        filters.push(format!(
            "{inputs}amix=inputs={count}:normalize=0,{LIMITER}[all]"
        ));
        tracks.insert(0, ("[all]".to_string(), ALL_SOUNDS));
    }

    let mut args = vec!["-map".to_string(), "0:v".to_string()];
    if !filters.is_empty() {
        args.extend(["-filter_complex".to_string(), filters.join(";")]);
    }
    for (number, (from, name)) in tracks.into_iter().enumerate() {
        args.extend(["-map".to_string(), from]);
        // MP4 files have no "title" for a track, but they do have this.
        let name = format!("handler_name={name}");
        args.extend([format!("-metadata:s:a:{number}"), name]);
        // Windows' player picks the track with the highest bitrate, so the first one gets the most.
        let bitrate = if number == 0 { "192k" } else { "160k" };
        args.extend([format!("-b:a:{number}"), bitrate.to_string()]);
    }
    args.extend(["-c:a", "aac"].map(String::from)); // small, so this is quick
    args
}

/// One finished piece of video, as FFmpeg lists it: its file name and when it
/// starts and ends, in seconds since recording began.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub name: String,
    pub start: f64,
    pub end: f64,
    /// The same as `start`, unless a clip uses less of this piece.
    first_picture: f64,
}

impl Piece {
    pub fn new(name: String, start: f64, end: f64) -> Piece {
        Piece {
            name,
            start,
            end,
            first_picture: start,
        }
    }
}

/// Reads FFmpeg's list of finished pieces (oldest first). Each line looks like
/// `seg0003.mkv,6.000000,8.000000`. Lines that don't look like that are skipped.
pub fn parse_piece_list(text: &str) -> Vec<Piece> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.trim().split(',');
            let name = parts.next()?.to_string();
            let start = parts.next()?.parse().ok()?;
            let end = parts.next()?.parse().ok()?;
            Some(Piece::new(name, start, end))
        })
        .collect()
}

/// How long to wait for the last pictures of a clip, and how long in between.
const PICTURE_TIME: Duration = Duration::from_millis(500);
const PICTURE_WAIT: Duration = Duration::from_millis(10);

/// How long to wait at most while FFmpeg fills up a still moment. It makes a few hundred pictures a
/// second, so this is enough for several minutes.
const CATCH_UP_TIME: Duration = Duration::from_secs(60);

/// Like `first_picture`, for the piece that is being recorded right now. If it is brand new, its first
/// picture may not be on the disk yet, so this waits a moment for it. Until then, there can also be
/// an old piece with the same name, from before the `newest` finished one started.
pub fn wait_for_picture(piece: &Path, newest: f64) -> Option<f64> {
    let started = Instant::now();
    loop {
        let start = first_picture(piece).filter(|&start| start > newest);
        if start.is_some() || started.elapsed() >= PICTURE_TIME {
            return start;
        }
        std::thread::sleep(PICTURE_WAIT);
    }
}

/// When the first picture in the video `piece` was made, in seconds since recording began. `None`
/// if there is no picture on the disk yet.
pub fn first_picture(piece: &Path) -> Option<f64> {
    let mut start = Vec::new();
    let file = std::fs::File::open(piece).ok()?;
    file.take(4096).read_to_end(&mut start).ok()?; // the first picture is far before that
    first_cluster_time(&start)
}

/// The time in seconds of the first "cluster" in the `video`, which is what MKV calls a few
/// pictures that belong together.
///
/// An MKV file is a row of blocks, and some blocks have others inside. Every block says what it is
/// and how long it is. This goes from one to the next, so bytes inside another block that look like
/// a cluster don't matter.
fn first_cluster_time(mut video: &[u8]) -> Option<f64> {
    const SEGMENT: u64 = 0x1853_8067; // the block around everything after the header
    const CLUSTER: u64 = 0x1F43_B675;
    const TIME: u64 = 0xE7; // in milliseconds, inside a cluster
    loop {
        let (id, _, rest) = mkv_number(video)?;
        let (_, length, rest) = mkv_number(rest)?;
        match id {
            SEGMENT | CLUSTER => video = rest, // look inside
            TIME => {
                let time = rest.get(..usize::try_from(length).ok()?)?;
                let time = u32::try_from(big_endian(time)).ok()?;
                return Some(f64::from(time) / 1000.0);
            }
            _ => video = rest.get(usize::try_from(length).ok()?..)?,
        }
    }
}

/// Reads the number at the start of `video` and returns it, the same without its first 1, and what
/// comes after it. The zeros before that 1 tell how many bytes the number has. MKV uses the first
/// kind for what a block is, and the second kind for how long it is.
fn mkv_number(video: &[u8]) -> Option<(u64, u64, &[u8])> {
    let bytes = video.first()?.leading_zeros() + 1;
    if bytes > 8 {
        return None;
    }
    let (number, rest) = video.split_at_checked(usize::try_from(bytes).ok()?)?;
    let number = big_endian(number);
    Some((number, number & !(1 << (7 * bytes)), rest))
}

/// The number that these `bytes` stand for, with the biggest part first.
fn big_endian(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0, |number, &byte| (number << 8) | u64::from(byte))
}

/// The part of the recording that becomes a clip.
#[derive(Debug, PartialEq)]
struct Part {
    /// The finished pieces in it. The one being recorded right now comes after them.
    pieces: Vec<Piece>,
    /// When it starts, in seconds since recording began.
    start: f64,
}

/// Chooses the newest `clip_seconds` from the `finished` pieces, which are at most `count` of them.
/// `current` is when the piece being recorded right now started, if we know it. `end` is when the
/// clip ends, or `None` if there is no sound that has to fit.
///
/// While nothing moves, no pictures come and no piece ends. So one piece can last for minutes, and
/// then only its end belongs in the clip.
fn choose_part(
    mut finished: Vec<Piece>,
    current: Option<f64>,
    count: u32,
    clip_seconds: u32,
    end: Option<f64>,
) -> Part {
    if let (Some(newest), Some(current)) = (finished.last_mut(), current) {
        newest.end = newest.end.max(current);
    }
    let finished = with_still_moments(finished);
    let end = end.or(finished.last().map(|newest| newest.end));
    let end = end.unwrap_or_default();
    let earliest = end - f64::from(clip_seconds + LONGER_CLIP);

    let pieces = newest_pieces(&finished, count);
    let mut recent = recent_pieces(pieces, end - f64::from(clip_seconds));
    if recent.is_empty() && current.is_none() {
        recent = newest_pieces(pieces, 1); // there may be no other picture
    }
    let mut pieces = recent.to_vec();
    if let Some(oldest) = pieces.first_mut() {
        skip_still_moment(oldest, earliest);
    }
    let start = pieces.first().map(|oldest| oldest.start).or(current);
    // Only a piece in which nothing moves anymore can be older than this. The sound has to start
    // later then, and the picture is the same anyway.
    let start = start.unwrap_or_default().max(earliest);
    Part { pieces, start }
}

/// The newest `pieces` that are all there. A cleaning program may have deleted some. FFmpeg can't
/// glue those, and a clip with a hole in it would be strange, so only what comes after them is left.
fn without_gaps(mut pieces: Vec<Piece>, is_there: impl Fn(&Piece) -> bool) -> Vec<Piece> {
    let newest_missing = pieces.iter().rposition(|piece| !is_there(piece));
    pieces.drain(..newest_missing.map_or(0, |missing| missing + 1));
    pieces
}

/// Makes every piece last until the next one starts. FFmpeg says a piece ends at its last picture,
/// but if nothing moved after that, the same picture stayed on the screen.
pub fn with_still_moments(mut pieces: Vec<Piece>) -> Vec<Piece> {
    let starts: Vec<f64> = pieces.iter().skip(1).map(|next| next.start).collect();
    for (piece, next_start) in pieces.iter_mut().zip(starts) {
        piece.end = piece.end.max(next_start);
    }
    pieces
}

/// FFmpeg starts at the last full picture before a moment. The times in a piece are rounded to
/// milliseconds, so this makes sure that the first picture really is before it. In seconds.
const JUST_AFTER: f64 = 0.0005;

/// Before it copies an H.264 video, FFmpeg unpacks the first few pictures of it, to find out in which
/// order they are shown. In 4K that takes about 70 MB. Our pictures are always in the right order, and
/// each has its time in the file. So this gives FFmpeg a list of the unpackers it may use for the
/// video, with only a name on it that doesn't exist.
const ONLY_COPY: [&str; 2] = ["-codec_whitelist", "none"];

/// The small text file FFmpeg's "concat" reads: which pieces to glue, in order.
///
/// Each finished piece gets its real length: from its start to the start of the next
/// piece (or to its own end, for the newest one). With a variable frame rate, a piece
/// where nothing moved may hold only a frame or two, and without these lengths FFmpeg
/// would squeeze the still moments out or stretch them, and the clip would play wrong.
///
/// FFmpeg also has to know when the first picture of a piece was made. It can't find out by itself
/// if there are only one or two. `current` is the name of the piece being recorded right now, and
/// when it started.
pub fn concat_list(finished: &[Piece], current: Option<(String, f64)>) -> String {
    let mut lines: Vec<String> = finished
        .iter()
        .enumerate()
        .map(|(i, piece)| {
            let until = finished.get(i + 1).map_or(piece.end, |next| next.start);
            let seconds = (until - piece.start).max(0.0);
            let first = piece.first_picture + JUST_AFTER;
            format!(
                "file '{}'\ninpoint {first:.6}\nduration {seconds:.6}\n",
                piece.name
            )
        })
        .collect();
    if let Some((name, start)) = current {
        let first = start + JUST_AFTER;
        lines.push(format!("file '{name}'\ninpoint {first:.6}\n")); // still growing, so no fixed length
    }
    lines.concat()
}

/// A file in `folder` that is not there yet, like `VALORANT 2026-12-22 14-20-55.mp4` for the `name`
/// `VALORANT 2026-12-22 14-20-55`, or `VALORANT 2026-12-22 14-20-55-2.mp4` when two are saved in the
/// same second. A file that is not finished yet has its name too.
pub fn unique_path(folder: &Path, name: &str, extension: &str) -> PathBuf {
    let mut path = folder.join(format!("{name}.{extension}"));
    let mut number = 2;
    while path.exists() || shrink::unfinished_name(&path).exists() {
        path = folder.join(format!("{name}-{number}.{extension}"));
        number += 1;
    }
    path
}

/// The last `count` pieces from the list of finished pieces (oldest first).
fn newest_pieces(finished: &[Piece], count: u32) -> &[Piece] {
    let count = usize::try_from(count).unwrap_or(usize::MAX);
    &finished[finished.len().saturating_sub(count)..]
}

/// `pieces` without the ones that ended before `earliest`. After a still moment a piece can be much
/// longer than normal, and then fewer pieces are enough.
fn recent_pieces(pieces: &[Piece], earliest: f64) -> &[Piece] {
    let first = pieces.iter().position(|piece| piece.end >= earliest);
    &pieces[first.unwrap_or(pieces.len())..]
}

/// Makes a `piece` that began before `earliest` shorter, if nothing moved in most of it. All its
/// pictures are at its start, so those stay, and only the still moment after them gets shorter.
pub fn skip_still_moment(piece: &mut Piece, earliest: f64) {
    let still = piece.end - f64::from(LONGER_CLIP);
    piece.start = piece.start.max(earliest.min(still));
}

/// The file name FFmpeg uses after `name` (for example `seg0004.mkv` after `seg0003.mkv`),
/// going back to `seg0000.mkv` after the last one, like a loop.
pub fn piece_after(name: &str, wrap: u32) -> Option<String> {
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
    use crate::settings::{AspectRatio, QualityPreset, Resolution};
    use std::fs::File;
    use std::os::windows::fs::OpenOptionsExt;

    /// A 16:9 screen.
    const WIDE: (u32, u32) = (2560, 1440);

    #[test]
    fn a_video_of_a_game_says_which_one() {
        assert_eq!(
            game_args("Rocket League"),
            ["-metadata", "album=Rocket League"]
        );
        assert_eq!(game_args("").len(), 0); // your screen
    }

    #[test]
    fn thirty_seconds_needs_fifteen_pieces() {
        assert_eq!(pieces_per_clip(30), 15);
        assert_eq!(pieces_per_clip(31), 16);
        assert_eq!(pieces_per_clip(1), 1);
    }

    fn piece(name: &str, start: f64, end: f64) -> Piece {
        Piece {
            name: name.to_string(),
            start,
            end,
            first_picture: start,
        }
    }

    #[test]
    fn reads_the_piece_list() {
        let list = "seg0001.mkv,2.000000,4.000000\nbroken line\nseg0002.mkv,4.000000,6.016000\n";
        assert_eq!(
            parse_piece_list(list),
            [
                piece("seg0001.mkv", 2.0, 4.0),
                piece("seg0002.mkv", 4.0, 6.016)
            ]
        );
    }

    #[test]
    fn takes_the_newest_pieces() {
        let finished = [
            piece("seg0001.mkv", 0.0, 2.0),
            piece("seg0002.mkv", 2.0, 4.0),
            piece("seg0003.mkv", 4.0, 6.0),
        ];
        let newest = newest_pieces(&finished, 2);
        assert_eq!(newest[0].name, "seg0002.mkv");
        assert_eq!(newest.len(), 2);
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
    fn concat_list_uses_each_pieces_real_length() {
        // After a still moment, pieces are not 2 seconds long: here the second one is 7.
        let finished = [
            piece("seg0001.mkv", 0.0, 2.0),
            piece("seg0002.mkv", 2.0, 9.0),
            piece("seg0003.mkv", 9.0, 11.016),
        ];
        assert_eq!(
            concat_list(&finished, Some(("seg0004.mkv".to_string(), 11.016))),
            "file 'seg0001.mkv'\ninpoint 0.000500\nduration 2.000000\n\
             file 'seg0002.mkv'\ninpoint 2.000500\nduration 7.000000\n\
             file 'seg0003.mkv'\ninpoint 9.000500\nduration 2.016000\n\
             file 'seg0004.mkv'\ninpoint 11.016500\n"
        );
        assert_eq!(
            concat_list(&finished[..1], None),
            "file 'seg0001.mkv'\ninpoint 0.000500\nduration 2.000000\n"
        );
    }

    #[test]
    fn two_clips_in_the_same_second_get_different_names() {
        let folder = std::env::temp_dir().join(format!("hermium-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();

        let name = "VALORANT 2026-12-22 14-20-55";
        let first = unique_path(&folder, name, "mp4");
        assert!(first.ends_with("VALORANT 2026-12-22 14-20-55.mp4"));
        std::fs::write(&first, b"").unwrap();

        let second = unique_path(&folder, name, "mp4");
        assert!(second.ends_with("VALORANT 2026-12-22 14-20-55-2.mp4"));
        std::fs::write(shrink::unfinished_name(&second), b"").unwrap(); // being saved right now

        let third = unique_path(&folder, name, "mp4");
        assert!(third.ends_with("VALORANT 2026-12-22 14-20-55-3.mp4"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_new_clip_gets_its_name_when_the_virus_scanner_lets_go() {
        let folder = std::env::temp_dir().join(format!("hermium-name-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let output = folder.join("clip.mp4");
        let unfinished = shrink::unfinished_name(&output);
        std::fs::write(&unfinished, "video").unwrap();

        // share_mode 1: others can read it, but not give it another name.
        let scanner = File::options().read(true).share_mode(1).open(&unfinished);
        let scanner = scanner.unwrap();
        let scanning = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(scanner);
        });
        assert!(std::fs::rename(&unfinished, &output).is_err());
        give_name(&unfinished, &output).unwrap();
        scanning.join().unwrap();
        assert!(output.exists() && !unfinished.exists());

        // A file that already has the name stays as it is.
        std::fs::write(&unfinished, "another video").unwrap();
        let error = give_name(&unfinished, &output).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&output).unwrap(), b"video");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn recorder_writes_frames_right_away() {
        let args = buffer_args(&Settings::default(), Encoder::Nvidia, WIDE, 60);
        assert!(args.windows(2).any(
            |pair| pair[0] == "-segment_format_options" && pair[1].contains("flush_packets=1")
        ));
        assert_eq!(args[0], "-nostdin");
    }

    #[test]
    fn records_with_the_card_that_makes_the_video() {
        let args = |encoder| buffer_args(&Settings::default(), encoder, WIDE, 60).join(" ");
        let card = "-init_hw_device d3d11va=nvidia:,vendor_id=0x10de -filter_hw_device nvidia";
        assert!(args(Encoder::Nvidia).contains(&format!("{card} -filter_complex gfxcapture=")));
        assert!(!args(Encoder::Processor).contains("hw_device")); // any chip is fine for that
    }

    #[test]
    fn clips_need_little_memory_to_play() {
        let args = |encoder| buffer_args(&Settings::default(), encoder, WIDE, 60).join(" ");
        assert!(args(Encoder::Nvidia).contains("-dpb_size 1"));
        assert!(!args(Encoder::Processor).contains("-dpb_size")); // only NVIDIA's encoder knows it
    }

    #[test]
    fn cursor_and_frame_rate_mode_change_the_args() {
        let settings = Settings {
            show_cursor: false,
            frame_rate_mode: FrameRateMode::Variable,
            ..Settings::default()
        };
        let args = buffer_args(&settings, Encoder::Nvidia, WIDE, 60);
        assert!(args.iter().any(|a| a.contains("capture_cursor=false")));
        assert!(args.windows(2).any(|pair| pair == ["-fps_mode", "vfr"]));
        assert!(!args.iter().any(|a| a == "-r"));

        let args = buffer_args(&Settings::default(), Encoder::Nvidia, WIDE, 60);
        assert!(args.windows(2).any(|pair| pair == ["-fps_mode", "cfr"]));
        assert!(args.windows(2).any(|pair| pair == ["-r", "60"]));
    }

    #[test]
    fn presets_set_size_and_bitrate() {
        let args = buffer_args(&Settings::default(), Encoder::Nvidia, WIDE, 60); // the "standard" preset
        let has = |a: &str, b: &str| args.windows(2).any(|pair| pair == [a, b]);
        assert!(args.iter().any(|a| a.contains(":width=1920:height=1080:")));
        assert!(has("-b:v", "12M"));
        assert!(has("-maxrate", "18000k"));

        let high = Settings {
            quality_preset: QualityPreset::High,
            ..Settings::default()
        };
        let args = buffer_args(&high, Encoder::Nvidia, WIDE, 60);
        assert!(!args.iter().any(|a| a.contains(":width="))); // native size
        assert!(args.windows(2).any(|pair| pair == ["-b:v", "30M"]));
    }

    #[test]
    fn the_buffer_keeps_enough_for_the_longest_hotkey() {
        let settings = Settings {
            clip_seconds: 30,
            extra_hotkeys: vec![crate::settings::ExtraHotkey {
                hotkey: "Alt+F9".to_string(),
                seconds: 120,
            }],
            ..Settings::default()
        };
        let args = buffer_args(&settings, Encoder::Nvidia, (1920, 1080), 60);
        let has = |name: &str, value: &str| args.windows(2).any(|w| w[0] == name && w[1] == value);
        // 120 seconds are 60 pieces of 2 seconds, plus the spare ones.
        assert!(has("-segment_wrap", "63"));
        assert!(has("-segment_list_size", "61"));
    }

    #[test]
    fn windows_sends_enough_pictures() {
        for refresh in [59, 60, 75, 100, 119, 120, 144, 165, 240, 320, 360] {
            for fps in [30, 60, 120, 240] {
                let asked = f64::from(pictures_to_ask(fps, refresh));
                let (shown, wanted) = (f64::from(refresh), f64::from(fps));
                // Windows takes the first picture that is at least 1 / asked seconds after the last.
                let sent = shown / (shown / asked).ceil();
                let possible = wanted.min(shown) - 1.0; // 59 stands for 59.94
                assert!(sent >= possible, "{refresh} Hz, {fps} fps: only {sent}");
                assert!(sent < wanted * 2.0, "{refresh} Hz, {fps} fps: {sent}");
            }
        }
        assert_eq!(pictures_to_ask(60, 320), 66);
        assert_eq!(pictures_to_ask(60, 144), 75);
        assert_eq!(pictures_to_ask(60, 0), 60); // Windows didn't say
    }

    #[test]
    fn buffer_args_use_the_settings() {
        let settings = Settings {
            clip_seconds: 30,
            quality_preset: QualityPreset::Custom,
            resolution: Resolution::Native,
            fps: 120,
            bitrate_mbps: 20,
            monitor: 1,
            ..Settings::default()
        };
        let args = buffer_args(&settings, Encoder::Nvidia, WIDE, 124);
        let has = |a: &str, b: &str| args.windows(2).any(|pair| pair == [a, b]);

        assert!(has(
            "-filter_complex",
            "gfxcapture=monitor_idx=1:max_framerate=124:capture_cursor=true,\
             setparams=range=tv:colorspace=bt470bg"
        ));
        assert!(has("-r", "120"));
        assert!(has("-b:v", "20M"));
        assert!(has("-c:v", "h264_nvenc")); // the default format
        assert!(has(
            "-force_key_frames",
            "expr:isnan(prev_forced_t)+gte(t,prev_forced_t+2)"
        )); // a keyframe 2 seconds after the last one
        assert!(has("-surfaces", "2"));
        assert!(has("-segment_wrap", "18"));
        assert!(has("-segment_list_size", "16"));
    }

    #[test]
    fn clip_size_is_the_size_ffmpeg_makes() {
        let ultrawide = (3440, 1440);
        let settings = Settings::default(); // 1080p
        assert_eq!(
            clip_size(&settings, Encoder::Nvidia, ultrawide),
            (2580, 1080)
        );
        let processor = Encoder::Processor.fit(settings.codec, &settings);
        assert_eq!(
            clip_size(&processor, Encoder::Processor, ultrawide),
            (1480, 620)
        );
        // As big as the screen, cut to 16:9: what is left after cutting.
        let native = Settings {
            quality_preset: QualityPreset::Custom,
            resolution: Resolution::Native,
            aspect_ratio: AspectRatio::Wide,
            ..Settings::default()
        };
        assert_eq!(clip_size(&native, Encoder::Nvidia, ultrawide), (2560, 1440));
    }

    #[test]
    fn clips_have_the_shape_of_the_screen() {
        let ultrawide = (3440, 1440);
        let source = |settings: &Settings, encoder| {
            let args = buffer_args(settings, encoder, ultrawide, 60);
            let at = args.iter().position(|a| a == "-filter_complex").unwrap();
            args[at + 1].clone()
        };
        let settings = Settings::default(); // 1080p
        assert!(
            source(&settings, Encoder::Nvidia)
                .contains("capture_cursor=true:width=2580:height=1080:resize_mode=scale,")
        );
        // The processor makes 720p, with as many pixels as a 16:9 picture of that height.
        let processor = Encoder::Processor.fit(settings.codec, &settings);
        assert!(source(&processor, Encoder::Processor).contains(":width=1480:height=620:"));

        let forced = Settings {
            aspect_ratio: AspectRatio::Wide,
            ..Settings::default()
        };
        assert!(
            source(&forced, Encoder::Nvidia).contains(
                ":crop_left=440:crop_right=440:width=1920:height=1080:resize_mode=scale,"
            )
        );
        let native = Settings {
            quality_preset: QualityPreset::High,
            aspect_ratio: AspectRatio::Classic,
            ..Settings::default()
        };
        let native = source(&native, Encoder::Nvidia);
        assert!(native.contains(":crop_left=760:crop_right=760,"));
        assert!(!native.contains("width="));
    }

    #[test]
    fn h264_gets_a_picture_it_can_make() {
        let wide = (5120, 1440); // 32:9
        let settings = Settings {
            quality_preset: QualityPreset::Custom,
            resolution: Resolution::P1440,
            ..Settings::default()
        };
        let args = buffer_args(&settings, Encoder::Nvidia, wide, 60).join(" ");
        assert!(args.contains(":width=4096:height=1152:resize_mode=scale,"));
        // H.265 can make the whole width.
        let h265 = Settings {
            codec: Codec::H265,
            ..settings
        };
        let args = buffer_args(&h265, Encoder::Nvidia, wide, 60).join(" ");
        assert!(args.contains(":width=5120:height=1440:resize_mode=scale,"));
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

    #[test]
    fn every_sound_gets_its_own_track() {
        let one = sound_args(&[("PC sound", 100)]).join(" ");
        assert!(one.starts_with("-map 0:v -map 1:a -metadata:s:a:0 handler_name=PC sound"));
        assert!(!one.contains("-filter_complex"));

        // Everything together comes first, for players that only play one track.
        let two = sound_args(&[("PC sound", 100), ("Microphone", 100)]).join(" ");
        assert!(two.contains("[1:a][2:a]amix=inputs=2"));
        assert!(two.contains("-map [all] -metadata:s:a:0 handler_name=Everything"));
        assert!(two.contains("-map 1:a -metadata:s:a:1 handler_name=PC sound"));
        assert!(two.contains("-map 2:a -metadata:s:a:2 handler_name=Microphone"));
        assert!(!two.contains("volume"));
    }

    #[test]
    fn the_first_track_has_the_highest_bitrate() {
        let one = sound_args(&[("PC sound", 100)]).join(" ");
        assert!(one.contains("-b:a:0 192k"));
        let two = sound_args(&[("PC sound", 100), ("Microphone", 100)]).join(" ");
        assert!(two.contains("-b:a:0 192k"));
        assert!(two.contains("-b:a:1 160k"));
        assert!(two.contains("-b:a:2 160k"));
    }

    #[test]
    fn the_microphone_can_be_louder() {
        let one = sound_args(&[("Microphone", 250)]).join(" ");
        assert!(one.contains("[1:a]volume=250/100,alimiter=level=0:latency=1[own1] -map [own1]"));

        // Both its own track and the one with everything get louder. The PC stays the same.
        let two = sound_args(&[("PC sound", 100), ("Microphone", 250)]).join(" ");
        assert!(two.contains("[2:a]volume=250/100"));
        assert!(two.contains("asplit[own2][mix2];[1:a][mix2]amix=inputs=2"));
        assert!(two.contains("-map 1:a -metadata:s:a:1 handler_name=PC sound"));
        assert!(two.contains("-map [own2] -metadata:s:a:2 handler_name=Microphone"));
    }

    #[test]
    fn after_a_still_moment_fewer_pieces_are_enough() {
        // The screen stood still for 18 seconds during the second piece.
        let pieces = parse_piece_list("seg0000.mkv,0,2\nseg0001.mkv,2,20\nseg0002.mkv,20,22\n");
        // A clip of 5 seconds, saved at 23: it starts at 18, inside the second piece.
        assert_eq!(recent_pieces(&pieces, 18.0), &pieces[1..]);
        assert_eq!(recent_pieces(&pieces, 1000.0), []);
        assert_eq!(recent_pieces(&[], 0.0), []);
    }

    #[test]
    fn a_still_moment_belongs_to_the_piece_before_it() {
        let list = "seg0000.mkv,0,2\nseg0001.mkv,2,2.1\nseg0002.mkv,20,22\n";
        let pieces = with_still_moments(parse_piece_list(list));
        assert_eq!(
            pieces,
            [
                piece("seg0000.mkv", 0.0, 2.0),
                piece("seg0001.mkv", 2.0, 20.0),
                piece("seg0002.mkv", 20.0, 22.0),
            ]
        );
        // A clip that starts at 18 needs the still picture from the second piece.
        assert_eq!(recent_pieces(&pieces, 18.0), &pieces[1..]);
    }

    /// The names of the chosen pieces, when the first one starts in the clip, and when the clip starts.
    fn chosen(
        list: &str,
        current: Option<f64>,
        seconds: u32,
        end: Option<f64>,
    ) -> (String, Option<f64>, f64) {
        let count = pieces_per_clip(seconds);
        let part = choose_part(parse_piece_list(list), current, count, seconds, end);
        let names: Vec<&str> = part
            .pieces
            .iter()
            .map(|piece| piece.name.as_str())
            .collect();
        let first = part.pieces.first().map(|piece| piece.start);
        (names.join(" "), first, part.start)
    }

    #[test]
    fn a_clip_has_the_newest_pieces() {
        let list = "a,0,2\nb,2,4\nc,4,6\nd,6,8\n";
        let normal = ("b c d".to_string(), Some(2.0), 2.0);
        assert_eq!(chosen(list, Some(8.0), 6, Some(9.0)), normal);
        assert_eq!(chosen(list, None, 6, Some(9.0)), normal);
        assert_eq!(chosen(list, None, 6, None), normal);
    }

    #[test]
    fn a_clip_after_a_still_moment_has_the_right_length() {
        // Nothing moved from second 12.1 on, and the clip is saved at 600.
        let list = "a,8,10\nb,10,12\n";
        let only_sound = (String::new(), None, 590.0);
        assert_eq!(chosen(list, Some(12.0), 6, Some(600.0)), only_sound);
        // The same, but we don't know when the newest piece started. It may have no picture yet.
        let with_newest = ("b".to_string(), Some(10.0), 590.0);
        assert_eq!(chosen(list, None, 6, Some(600.0)), with_newest);

        // It moved again at 597. The picture before that has to last from 590 until then.
        let moved_again = ("b".to_string(), Some(590.0), 590.0);
        assert_eq!(chosen(list, Some(597.0), 6, Some(600.0)), moved_again);
        // It moved again at 592, so the piece from then on is long enough.
        let long_enough = (String::new(), None, 592.0);
        assert_eq!(chosen(list, Some(592.0), 6, Some(600.0)), long_enough);
    }

    #[test]
    fn missing_pieces_make_a_clip_shorter() {
        let left = |missing: &[&str]| {
            let pieces = parse_piece_list("a,0,2\nb,2,4\nc,4,6\nd,6,8\n");
            let pieces = without_gaps(pieces, |piece| !missing.contains(&piece.name.as_str()));
            let names: Vec<&str> = pieces.iter().map(|piece| piece.name.as_str()).collect();
            names.join(" ")
        };
        assert_eq!(left(&[]), "a b c d");
        assert_eq!(left(&["a"]), "b c d");
        assert_eq!(left(&["a", "c"]), "d");
        assert_eq!(left(&["a", "b", "c", "d"]), "");
        // Only the piece being recorded right now is left.
        assert_eq!(
            chosen("", Some(8.0), 6, Some(9.0)),
            (String::new(), None, 8.0)
        );
    }

    #[test]
    fn reads_when_a_piece_started() {
        // From a finished piece: with a checksum, and 2000 milliseconds.
        let finished = b"\x1F\x43\xB6\x75\x60\x61\xBF\x84\xE7\x81\xE0\xD5\xE7\x82\x07\xD0\xA3";
        assert_eq!(first_cluster_time(finished), Some(2.0));
        // From one that is still growing, so its length isn't known yet.
        let growing = b"\x1F\x43\xB6\x75\x01\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xE7\x83\x01\x00\x00\xA3";
        assert_eq!(first_cluster_time(growing), Some(65.536));
        assert_eq!(first_cluster_time(&growing[..14]), None);
        // After a header, and filler that looks like a cluster of second 1.
        let header = b"\x1A\x45\xDF\xA3\x81\x00\x18\x53\x80\x67\x01\xFF\xFF\xFF\xFF\xFF\xFF\xFF";
        let filler = b"\xEC\x89\x1F\x43\xB6\x75\x84\xE7\x82\x03\xE8";
        let whole = [&header[..], filler, finished].concat();
        assert_eq!(first_cluster_time(&whole), Some(2.0));
        assert_eq!(
            first_cluster_time(&whole[..header.len() + filler.len()]),
            None
        );
        assert_eq!(first_cluster_time(b"\x00\x00"), None);
        assert_eq!(first_cluster_time(b""), None);
    }

    #[test]
    fn waits_for_the_first_picture_of_a_new_piece() {
        let piece = std::env::temp_dir().join(format!("hermium-piece-{}.mkv", std::process::id()));
        // An old piece with the same name, from second 2.
        std::fs::write(&piece, b"\x1F\x43\xB6\x75\x81\xE7\x82\x07\xD0").unwrap();
        assert_eq!(first_picture(&piece), Some(2.0));
        assert_eq!(wait_for_picture(&piece, 14.0), None);

        let writing = std::thread::spawn({
            let piece = piece.clone();
            move || {
                std::fs::write(&piece, "").unwrap();
                std::thread::sleep(Duration::from_millis(100));
                std::fs::write(&piece, b"\x1F\x43\xB6\x75\x81\xE7\x82\x3E\x80").unwrap();
            }
        });
        assert_eq!(wait_for_picture(&piece, 14.0), Some(16.0));
        writing.join().unwrap();
        std::fs::remove_file(&piece).unwrap();
    }

    #[test]
    fn a_long_still_moment_gets_shorter() {
        let skipped = |start: f64, end: f64, earliest: f64| {
            let mut piece = piece("seg0001.mkv", start, end);
            skip_still_moment(&mut piece, earliest);
            assert!((piece.first_picture - start).abs() < 0.001); // its pictures stay the same
            piece.start
        };
        // Nothing moved from second 12 to second 600, and the clip may start at second 576.
        assert!((skipped(10.0, 600.0, 576.0) - 576.0).abs() < 0.001);
        // It keeps enough time for the pictures it has.
        assert!((skipped(10.0, 600.0, 599.0) - 596.0).abs() < 0.001);
        // A normal piece stays as it is, also if it is very old.
        assert!((skipped(10.0, 12.0, 8.0) - 10.0).abs() < 0.001);
        assert!((skipped(10.0, 12.0, 576.0) - 10.0).abs() < 0.001);
    }

    #[test]
    fn the_earliest_start_is_the_best_one() {
        let folder = std::env::temp_dir().join(format!("hermium-start-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (first, start) = (Moment::now(), StartTime::default());
        let update = |now: f64, made| start.update(first.plus_seconds(now), made, Duration::ZERO);
        update(1.05, Duration::from_millis(1000));
        update(1.11, Duration::from_millis(1100));
        update(1.35, Duration::from_millis(1200)); // FFmpeg was slow for a moment

        assert_eq!(start.get(&folder), None); // no finished piece yet
        std::fs::write(folder.join(SEGMENT_LIST), "").unwrap();
        assert_eq!(start.get(&folder), None);
        std::fs::write(folder.join(SEGMENT_LIST), "seg0000.mkv,0.0,2.0\n").unwrap();
        let late = start.get(&folder).unwrap().seconds_since(first);
        assert!((late - 0.01).abs() < 1e-6);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_sound_of_a_clip_is_still_there_after_the_longest_wait() {
        let longer = LONGER_CLIP + SEGMENT_SECONDS;
        assert!(u64::from(sound::SPARE_SECONDS - longer) > CATCH_UP_TIME.as_secs());
    }

    #[test]
    fn a_clip_waits_for_its_last_pictures() {
        let (first, start) = (Moment::now(), StartTime::default());
        let waited = |end: f64| {
            let started = Instant::now();
            start.wait_until_made(first.plus_seconds(end));
            started.elapsed()
        };
        assert!(waited(1.0) < PICTURE_TIME); // nothing recorded, so nothing to wait for
        let delay = Duration::from_millis(100);
        start.update(first.plus_seconds(5.1), Duration::from_secs(5), delay);
        assert!(waited(4.9) < PICTURE_TIME);
        assert!(waited(5.1) >= PICTURE_TIME); // still screen: no more pictures
        std::thread::scope(|threads| {
            threads.spawn(|| {
                std::thread::sleep(PICTURE_WAIT * 5);
                start.update(first.plus_seconds(5.3), Duration::from_millis(5200), delay);
            });
            let waited = waited(5.1);
            assert!(waited >= PICTURE_WAIT * 4 && waited < PICTURE_TIME);
        });
    }

    #[test]
    fn reads_how_much_is_made() {
        let made = |line| made_so_far(line);
        assert_eq!(
            made("out_time_us=1500000"),
            Some(Duration::from_millis(1500))
        );
        // Before the first picture, now is not when the recording started.
        assert_eq!(made("out_time_us=N/A"), None);
        assert_eq!(made("out_time_us=0"), None);
        assert_eq!(made("out_time=00:00:01.500000"), None);
        assert_eq!(made("progress=continue"), None);
    }
}
