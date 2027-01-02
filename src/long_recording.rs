//! Long recordings: you start one with a hotkey and stop it with the same one.
//!
//! How it works (the simple version):
//! - The game is recorded in pieces of 2 seconds anyway (see `replay.rs`). While a long recording runs,
//!   every finished piece is copied to a folder of its own, before the loop of tape records over it.
//!   The sound is copied too. So nothing is recorded twice.
//! - When it ends, Hermium starts itself a second time without a window (`save_all`). That one glues
//!   the pieces together and removes the folder. This way it goes on if you quit Hermium, and clips
//!   never have to wait for it.
//! - A bookmark becomes a chapter of the video, so a player can jump to it.
//! - After a crash or a power cut, the folder is still there. Then the next start of Hermium saves it.

use crate::replay::{self, Piece, ReplayError, StartTime};
use crate::settings::Settings;
use crate::sound::{self, Listener, Moment, Sound};
use crate::{disk, ffmpeg, job, log, memory, shrink};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How often to look for new pieces. The loop of tape keeps every piece for at least 4 seconds.
const CHECK: Duration = Duration::from_millis(500);
/// FFmpeg replaces its list when a piece is finished, and that fails while somebody reads it. So this
/// looks that many seconds after the list changed, long before the next time.
const AFTER_CHANGE: f64 = 0.7;
/// How often to look whether the disk is almost full.
const DISK_CHECK: Duration = Duration::from_secs(5);
/// Stop when there is less room than this, in bytes. A full disk would stop clips too.
const SPARE_ROOM: u64 = 1024 * 1024 * 1024;
/// How long to wait for the newest sound, in seconds. It arrives a moment after it was played.
const NEWEST_SOUND: f64 = 1.0;
/// How much sound from before the start to keep, in seconds. The first piece can start that much
/// earlier than you pressed the key.
const EARLIER_SOUND: f64 = replay::LONGER_CLIP as f64 + 1.0;
/// The most memory FFmpeg gets for gluing, in megabytes. It remembers where every picture is until the
/// video is done, which gets more with the length, but it hardly uses that in between.
const MEMORY_MB: usize = 50;

/// The files in the folder of a long recording. This one has the finished pieces, one on every line,
/// in the same form as FFmpeg's own list.
const PIECES: &str = "pieces.csv";
const ABOUT: &str = "about.json";
const CHAPTERS: &str = "chapters.txt";
/// Open as long as somebody works with the folder.
const IN_USE: &str = "in-use";

/// Why a long recording couldn't start, go on or be saved.
#[derive(Debug, thiserror::Error)]
pub enum LongError {
    #[error("nothing is recorded yet. Wait a few seconds and try again")]
    NothingRecorded,
    #[error("there is almost no room left on the disk")]
    NoRoom,
    #[error("could not use the folder {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("a file of the recording is damaged: {0}")]
    Damaged(#[from] serde_json::Error),
    #[error(transparent)]
    Replay(#[from] ReplayError),
    #[error("could not copy the sound: {0}")]
    Sound(#[from] sound::SoundError),
    #[error("the disk with your clips is full. Make some room")]
    DiskFull,
    #[error("{}", ffmpeg::CLIPS_FOLDER_NOT_ALLOWED)]
    NotAllowed,
    #[error("FFmpeg stopped with an error ({0})")]
    Failed(ExitStatus),
}

/// Where long recordings are until they are saved: `%LOCALAPPDATA%\Hermium\recordings`. Every one has
/// its own folder in it. It is on the same disk as the buffer, because a clips folder can be on a slow
/// disk, or on one that you unplug.
pub fn folder() -> PathBuf {
    log::folder().join("recordings")
}

/// What is needed to save a recording, next to its pieces.
#[derive(Debug, Serialize, Deserialize)]
struct About {
    /// The folder for its game inside the clips folder. Empty if we don't know the game.
    game_folder: String,
    /// The name of the video, without `.mp4`.
    name: String,
    tracks: Vec<Track>,
    /// What the video format is called in an MP4 file, if players need that.
    tag: Option<String>,
    /// When you pressed the key. This and the other times are in seconds since the first picture of
    /// the buffer, like the times of the pieces.
    from: f64,
    /// When the sound starts.
    sound_from: f64,
    /// When it ended. `None` after a crash: then it ends with the last piece.
    until: Option<f64>,
    /// How many seconds after the key for the recording you pressed the one for bookmarks.
    bookmarks: Vec<f64>,
}

/// One sound of a recording.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Track {
    file: String,
    name: String,
    /// In percent.
    volume: u32,
}

/// A long recording that is running, or that was just told to end.
#[derive(Debug)]
pub struct LongRecording {
    /// The settings from when it started.
    pub settings: Settings,
    /// When it started.
    started: Instant,
    /// Tells the thread what to do.
    orders: Sender<Order>,
    ending: bool,
    thread: JoinHandle<()>,
}

/// What the thread of a long recording can be told.
#[derive(Debug)]
enum Order {
    Bookmark(Moment),
    End(Moment),
}

/// What `LongRecording::start` needs to know about the recording that is going on.
#[derive(Debug)]
pub struct Source<'a> {
    /// The folder with the pieces.
    pub buffer: &'a Path,
    /// The settings it is recorded with.
    pub recorded: &'a Settings,
    pub sounds: &'a [Sound],
    pub start: &'a StartTime,
    pub game_folder: &'a str,
    /// What the video will be called, without `.mp4`.
    pub name: String,
}

impl LongRecording {
    /// Starts to keep everything that `source` records from now on. `settings` are your current ones.
    /// `when_done` runs when everything is in the folder. It gets an error if the recording had to end
    /// by itself.
    pub fn start(
        source: Source,
        settings: &Settings,
        when_done: impl FnOnce(Result<(), LongError>) + Send + 'static,
    ) -> Result<LongRecording, LongError> {
        let mut collector = Collector::new(source, settings, &folder())?;
        let (orders, received) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let result = collector.run(&received);
            drop(collector); // the folder is free now
            when_done(result);
        });
        Ok(LongRecording {
            settings: settings.clone(),
            started: Instant::now(),
            orders,
            ending: false,
            thread,
        })
    }

    /// How long it runs already, or `None` if it ended.
    pub fn running(&self) -> Option<Duration> {
        (!self.ending && !self.thread.is_finished()).then(|| self.started.elapsed())
    }

    /// Whether it still needs the buffer.
    pub fn is_busy(&self) -> bool {
        !self.thread.is_finished()
    }

    /// Remembers the moment `at`.
    pub fn bookmark(&self, at: Moment) {
        let _ = self.orders.send(Order::Bookmark(at)); // it only fails if it ended already
    }

    /// Ends it now. Doesn't wait until the last piece is copied.
    pub fn end(&mut self) {
        if !self.ending {
            self.ending = true;
            let _ = self.orders.send(Order::End(Moment::now())); // it only fails if it ended already
        }
    }

    /// Ends it and waits until it doesn't need the buffer anymore. That takes about a second if the
    /// recording stopped before.
    pub fn end_and_wait(mut self) {
        self.end();
        let _ = self.thread.join(); // it only fails if the thread crashed, and then it is done too
    }
}

/// Copies the pieces and the sound to the folder of a long recording.
#[derive(Debug)]
struct Collector {
    buffer: PathBuf,
    /// How many names FFmpeg uses for its pieces.
    loop_size: u32,
    start: StartTime,
    /// When you pressed the key.
    pressed: Moment,
    /// The clips folder, to see whether the video will fit there.
    clips_folder: PathBuf,
    folder: PathBuf,
    about: About,
    pieces: File,
    /// When the newest copied piece started, and how many there are.
    newest: f64,
    count: u32,
    /// How long the video has to be before the list is worth a look.
    next_look: f64,
    /// How many bytes are copied.
    size: u64,
    sounds: Vec<(Listener, File)>,
    /// All sound before this moment is copied.
    sound_until: Moment,
    /// As long as this is open, nobody else saves this recording.
    _in_use: File,
}

impl Collector {
    fn new(source: Source, settings: &Settings, folder: &Path) -> Result<Collector, LongError> {
        let pressed = Moment::now();
        let start = source.start.get(source.buffer);
        let start = start.ok_or(LongError::NothingRecorded)?;
        let sound_from = pressed.plus_seconds(-EARLIER_SOUND);
        let mut folder = folder.join(&source.name);
        while folder.exists() {
            folder.as_mut_os_string().push("-2"); // two in the same second
        }
        let io_error = |source| io_error(&folder, source);
        std::fs::create_dir_all(&folder).map_err(io_error)?;
        let in_use = claim(&folder).map_err(io_error)?;
        let tracks = source.sounds.iter().map(|sound| Track {
            file: sound.clip_file_name(),
            name: sound.track_name().to_string(),
            volume: if sound.is_microphone() {
                settings.microphone_volume
            } else {
                100
            },
        });
        let about = About {
            game_folder: source.game_folder.to_string(),
            name: source.name,
            tracks: tracks.collect(),
            tag: source.recorded.codec.mp4_tag().map(String::from),
            from: pressed.seconds_since(start),
            sound_from: sound_from.seconds_since(start),
            until: None,
            bookmarks: Vec::new(),
        };
        let sounds: std::io::Result<Vec<_>> = source
            .sounds
            .iter()
            .map(|sound| {
                let file = File::create(folder.join(sound.clip_file_name()))?;
                Ok((sound.listener(), file))
            })
            .collect();
        let collector = Collector {
            buffer: source.buffer.to_path_buf(),
            loop_size: replay::loop_size(source.recorded.longest_clip()),
            start: source.start.clone(),
            pressed,
            clips_folder: settings.output_folder.clone(),
            about,
            pieces: File::create(folder.join(PIECES)).map_err(io_error)?,
            newest: f64::NEG_INFINITY,
            count: 0,
            next_look: 0.0,
            size: 0,
            sounds: sounds.map_err(io_error)?,
            sound_until: sound_from,
            _in_use: in_use,
            folder,
        };
        let ready = collector
            .check_room()
            .and_then(|()| collector.write_about());
        ready.inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&collector.folder); // there is nothing in it yet
        })?;
        Ok(collector)
    }

    /// Copies everything until it is told to end, or until something goes wrong.
    fn run(&mut self, orders: &Receiver<Order>) -> Result<(), LongError> {
        let mut last_check = Instant::now();
        loop {
            let mut collected = match orders.recv_timeout(CHECK) {
                Err(RecvTimeoutError::Timeout) => Ok(()),
                Ok(Order::Bookmark(at)) => self.add_bookmark(at),
                Ok(Order::End(at)) => return self.finish(at),
                Err(RecvTimeoutError::Disconnected) => return self.finish(Moment::now()),
            };
            let sound_until = Moment::now().plus_seconds(-NEWEST_SOUND);
            collected = collected.and_then(|()| self.collect(sound_until));
            if collected.is_ok() && last_check.elapsed() >= DISK_CHECK {
                last_check = Instant::now();
                collected = self.check_room();
            }
            if collected.is_err() {
                let _ = self.finish(Moment::now()); // what is there can still be saved
                return collected;
            }
        }
    }

    /// Writes it down right away, so it is still there after a crash.
    fn add_bookmark(&mut self, at: Moment) -> Result<(), LongError> {
        self.about.bookmarks.push(at.seconds_since(self.pressed));
        self.write_about()
    }

    /// Copies the pieces that are new since the last time, and the sound until `sound_until`.
    fn collect(&mut self, sound_until: Moment) -> Result<(), LongError> {
        self.copy_sound(sound_until)?;
        let Some((start, made)) = self.start.progress() else {
            return Ok(());
        };
        // It gets more exact in the first seconds.
        let from = self.pressed.seconds_since(start);
        if (from - self.about.from).abs() > 0.001 {
            self.about.from = from;
            self.about.sound_from = from - EARLIER_SOUND;
            self.write_about()?;
        }
        let made = made.as_secs_f64();
        if made < self.next_look {
            return Ok(());
        }
        let finished = self.finished();
        // Every piece is `SEGMENT_SECONDS` long, so that is when the list changes again.
        let next_change = finished.last().map_or(made, |newest| {
            (newest.end + f64::from(replay::SEGMENT_SECONDS)).max(made)
        });
        self.next_look = next_change + AFTER_CHANGE;
        self.keep_new(&finished)
    }

    /// Copies the sound that is new since the last time.
    fn copy_sound(&mut self, until: Moment) -> Result<(), LongError> {
        if until > self.sound_until {
            for (listener, file) in &mut self.sounds {
                let mut file = BufWriter::new(file);
                listener.copy(self.sound_until, until, &mut file)?;
                file.flush()
                    .map_err(|source| io_error(&self.folder, source))?;
            }
            self.sound_until = until;
        }
        Ok(())
    }

    fn keep_new(&mut self, pieces: &[Piece]) -> Result<(), LongError> {
        for piece in pieces {
            if piece.start > self.newest && piece.end > self.about.from {
                self.keep(piece)?;
            }
        }
        Ok(())
    }

    /// The finished pieces that are still in the buffer, oldest first.
    fn finished(&self) -> Vec<Piece> {
        // FFmpeg may be writing it right now. There is always a next time.
        let list = std::fs::read_to_string(self.buffer.join(replay::SEGMENT_LIST));
        replay::parse_piece_list(&list.unwrap_or_default())
    }

    /// Copies one `piece`. If the loop of tape was faster and it is gone, the picture before it stays
    /// on the screen for that long.
    fn keep(&mut self, piece: &Piece) -> Result<(), LongError> {
        let from = self.buffer.join(&piece.name);
        let name = format!("{:06}.mkv", self.count);
        let copied = std::fs::copy(&from, self.folder.join(&name));
        // FFmpeg uses the names again. If the piece still starts at the same time now, the copy is
        // the right one.
        let is_same = replay::first_picture(&from).is_some_and(|at| (at - piece.start).abs() < 0.1);
        match copied {
            Ok(size) if is_same => {
                self.size += size;
                self.count += 1;
                let line = format!("{name},{:.6},{:.6}\n", piece.start, piece.end);
                let added = self.pieces.write_all(line.as_bytes());
                added.map_err(|source| io_error(&self.folder, source))?;
            }
            Err(source) if from.exists() => return Err(io_error(&self.folder, source)),
            _ => log::problem("warning: a piece of the long recording is missing."),
        }
        self.newest = piece.start;
        Ok(())
    }

    /// Copies the rest until `end`.
    fn finish(&mut self, end: Moment) -> Result<(), LongError> {
        self.start.wait_until_made(end);
        let sound = self.copy_sound(end);
        let until = self.about.from + end.seconds_since(self.pressed);
        self.about.until = Some(until);
        let mut pieces = self.finished();
        self.add_unlisted(&mut pieces, until);
        let kept = self.keep_new(&pieces);
        sound.and(kept).and(self.write_about())
    }

    /// Adds the piece that is being recorded right now, because it isn't on the list yet. Sometimes the
    /// one before it isn't either.
    fn add_unlisted(&self, pieces: &mut Vec<Piece>, until: f64) {
        let mut is_first = true;
        while let Some(newest) = pieces.last_mut() {
            let Some(name) = replay::piece_after(&newest.name, self.loop_size) else {
                return;
            };
            let path = self.buffer.join(&name);
            // Older pieces with the same name start earlier. Only the first one can still be missing on
            // the disk.
            let start = if is_first {
                replay::wait_for_picture(&path, newest.start)
            } else {
                replay::first_picture(&path).filter(|&start| start > newest.start)
            };
            is_first = false;
            let Some(start) = start.filter(|&start| start < until) else {
                return;
            };
            newest.end = newest.end.max(start);
            pieces.push(Piece::new(name, start, until));
        }
    }

    /// Whether there is room to go on, and to save the video later.
    fn check_room(&self) -> Result<(), LongError> {
        let has = |folder: &Path, room: u64| disk::free(folder).is_none_or(|free| free >= room);
        if has(&self.folder, SPARE_ROOM) && has(&self.clips_folder, self.size + SPARE_ROOM) {
            Ok(())
        } else {
            Err(LongError::NoRoom)
        }
    }

    /// Writes a new file first and then swaps the two, so a power cut can't leave half a file.
    fn write_about(&self) -> Result<(), LongError> {
        let text = serde_json::to_string_pretty(&self.about)?;
        let new = self.folder.join("about.new");
        let write = || {
            let mut file = File::create(&new)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?; // wait until it is really on the disk
            drop(file);
            std::fs::rename(&new, self.folder.join(ABOUT))
        };
        write().map_err(|source| io_error(&self.folder, source))
    }
}

fn io_error(folder: &Path, source: std::io::Error) -> LongError {
    LongError::Io {
        path: folder.to_path_buf(),
        source,
    }
}

/// Keeps others from using `folder` as long as the file it returns is open.
fn claim(folder: &Path) -> std::io::Result<File> {
    File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0) // nobody else can open it
        .open(folder.join(IN_USE))
}

/// Saves every recording in `folder` that nobody works with. `when_done` gets the new video and how
/// long it is, or why it wasn't saved. Then its folder stays, for the next try.
pub fn save_all(
    folder: &Path,
    clips_folder: &Path,
    mut when_done: impl FnMut(Result<(PathBuf, Duration), LongError>),
) {
    let folders = std::fs::read_dir(folder).into_iter().flatten().flatten();
    for folder in folders.map(|file| file.path()).filter(|path| path.is_dir()) {
        // Another Hermium still records or saves it.
        let Ok(in_use) = claim(&folder) else { continue };
        // Without the list it was saved already, but not removed completely.
        if !folder.join(PIECES).exists() {
            remove(&folder, in_use);
            continue;
        }
        let saved = save(&folder, clips_folder);
        // Without a single piece there is nothing to save, also not the next time.
        if matches!(saved, Ok(_) | Err(LongError::NothingRecorded)) {
            remove(&folder, in_use);
        }
        when_done(saved);
    }
}

/// Removes the `folder` of a recording. The list goes first, so if this is interrupted, nobody saves
/// the rest as another video.
fn remove(folder: &Path, in_use: File) {
    let _ = std::fs::remove_file(folder.join(PIECES)); // it can be gone already
    drop(in_use); // an open file can't be removed
    if let Err(error) = std::fs::remove_dir_all(folder) {
        let folder = folder.display();
        log::problem(&format!("warning: could not remove {folder}: {error}"));
    }
}

/// Glues the pieces in `folder` to a video in the clips folder.
fn save(folder: &Path, clips_folder: &Path) -> Result<(PathBuf, Duration), LongError> {
    let io_error = |source| io_error(folder, source);
    // A power cut can leave zeros at the end. Such a line doesn't count.
    let list = std::fs::read(folder.join(PIECES)).map_err(io_error)?;
    let mut pieces = replay::parse_piece_list(&String::from_utf8_lossy(&list));
    pieces.retain(|piece| replay::first_picture(&folder.join(&piece.name)).is_some());
    if pieces.is_empty() {
        return Err(LongError::NothingRecorded);
    }
    let about: About =
        serde_json::from_slice(&std::fs::read(folder.join(ABOUT)).map_err(io_error)?)?;
    let (pieces, length) = part(pieces, &about);
    let start = pieces.first().map_or(about.from, |oldest| oldest.start);
    let concat = replay::concat_list(&pieces, None);
    std::fs::write(folder.join("concat.txt"), concat).map_err(io_error)?;
    let chapters = chapters(&about, start, length);
    std::fs::write(folder.join(CHAPTERS), chapters).map_err(io_error)?;

    let to = clips_folder.join(&about.game_folder);
    std::fs::create_dir_all(&to).map_err(|source| self::io_error(&to, source))?;
    let output = replay::unique_path(&to, &about.name, "mp4");
    let unfinished = shrink::unfinished_name(&output);
    let glued = glue(folder, &about, start, length, &unfinished)
        .and_then(|()| Ok(replay::give_name(&unfinished, &output).map_err(ReplayError::Name)?));
    if let Err(error) = glued {
        let _ = std::fs::remove_file(&unfinished); // often there is nothing to remove
        return Err(error);
    }
    Ok((output, length))
}

/// The pieces with the times they really have in the video, and how long it gets.
fn part(mut pieces: Vec<Piece>, about: &About) -> (Vec<Piece>, Duration) {
    // While nothing moves, no piece ends. So the first one can be from long before you pressed the key.
    if let Some(newest) = pieces.last_mut() {
        newest.end = about.until.unwrap_or(newest.end).max(newest.start);
    }
    let mut pieces = replay::with_still_moments(pieces);
    let end = pieces.last().map_or(0.0, |newest| newest.end);
    if let Some(oldest) = pieces.first_mut() {
        replay::skip_still_moment(oldest, about.from - f64::from(replay::LONGER_CLIP));
    }
    let start = pieces.first().map_or(0.0, |oldest| oldest.start);
    let length = Duration::try_from_secs_f64(end - start).unwrap_or_default();
    (pieces, length)
}

/// The bookmarks as chapters, in the form FFmpeg reads. The video starts at `start` and is `length` long.
/// A chapter goes on until the next one, so the first one is what comes before the first bookmark.
fn chapters(about: &About, start: f64, length: Duration) -> String {
    let bookmarks = about
        .bookmarks
        .iter()
        .filter_map(|after| Duration::try_from_secs_f64(about.from + after - start).ok())
        .map(|at| at.as_millis())
        .filter(|&at| at > 0 && at < length.as_millis());
    let mut starts: Vec<u128> = std::iter::once(0).chain(bookmarks).collect();
    if starts.len() == 1 {
        starts.clear(); // without a bookmark there are no chapters
    }
    let ends = starts.iter().skip(1).copied().chain([length.as_millis()]);
    let chapters = starts.iter().zip(ends).enumerate();
    let chapters = chapters.map(|(number, (start, end))| {
        let title = if number == 0 {
            "Start".to_string()
        } else {
            format!("Bookmark {number}")
        };
        format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={start}\nEND={end}\ntitle={title}\n")
    });
    let head = ";FFMETADATA1\n".to_string();
    std::iter::once(head).chain(chapters).collect()
}

/// Lets FFmpeg make the video `output`. The pictures are copied as they are, so for an hour this
/// takes a minute or two, mostly for the sound.
fn glue(
    folder: &Path,
    about: &About,
    start: f64,
    length: Duration,
    output: &Path,
) -> Result<(), LongError> {
    let mut save = ffmpeg::command();
    save.current_dir(folder)
        .args(["-nostdin", "-y", "-hide_banner", "-loglevel", "error"])
        .args(["-f", "concat", "-i", "concat.txt"]);
    let (rate, channels) = (sound::RATE.to_string(), sound::CHANNELS.to_string());
    let skip = format!("{:.6}", (start - about.sound_from).max(0.0));
    for track in &about.tracks {
        save.args(["-f", "s16le", "-ar", &rate, "-ac", &channels])
            .args(["-ss", &skip, "-i", &track.file]);
    }
    let tracks: Vec<(&str, u32)> = about
        .tracks
        .iter()
        .map(|track| (track.name.as_str(), track.volume))
        .collect();
    let number = (tracks.len() + 1).to_string(); // the video is 0, and the sounds come after it
    save.args(["-f", "ffmetadata", "-i", CHAPTERS, "-map_chapters", &number])
        .args(replay::sound_args(&tracks))
        .args(["-t", &format!("{:.3}", length.as_secs_f64())])
        .args(replay::game_args(&about.game_folder))
        .args(["-c:v", "copy"]);
    if let Some(tag) = &about.tag {
        save.args(["-tag:v", tag]);
    }
    // Without "+faststart": it would write the whole video a second time.
    save.args(["-f", "mp4"]).arg(output);
    let start_error = |error| LongError::Replay(replay::start_error(error));
    let mut ffmpeg = save.spawn().map_err(start_error)?;
    job::stop_with_hermium(&mut ffmpeg).map_err(ReplayError::Job)?;
    memory::limit(&ffmpeg, MEMORY_MB); // only after the line above, which would undo it
    let status = ffmpeg.wait().map_err(start_error)?;
    if status.success() {
        Ok(())
    } else if ffmpeg::disk_was_full(status) {
        Err(LongError::DiskFull)
    } else if ffmpeg::was_not_allowed(status) {
        Err(LongError::NotAllowed)
    } else {
        Err(LongError::Failed(status))
    }
}

/// The name of a long recording for the clip name `clip`. The word at the end tells the storage limit
/// that it isn't a clip, so it always stays.
pub fn name(clip: &str) -> String {
    format!("{clip} recording")
}

/// Like `43 minutes`, or `50 seconds` for a short one.
pub fn in_words(length: Duration) -> String {
    let seconds = length.as_secs();
    let (count, word) = if seconds < 60 {
        (seconds, "second")
    } else {
        (seconds / 60, "minute")
    };
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip_name::ClipName;

    /// An empty folder for one test.
    fn test_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("hermium-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Makes the smallest MKV file that says when its first picture was made.
    fn write_piece(folder: &Path, name: &str, start: u32) {
        let mut video = vec![0x1F, 0x43, 0xB6, 0x75, 0x86, 0xE7, 0x84];
        video.extend((start * 1000).to_be_bytes());
        std::fs::write(folder.join(name), video).unwrap();
    }

    /// Starts to collect in the 101st second of a recording without sound.
    fn collector(folder: &Path) -> Collector {
        let start = StartTime::default();
        start.update(Moment::now(), Duration::from_secs(100), Duration::ZERO);
        let settings = Settings {
            output_folder: folder.join("clips"),
            ..Settings::default()
        };
        let source = Source {
            buffer: folder,
            recorded: &settings,
            sounds: &[],
            start: &start,
            game_folder: "VALORANT",
            name: name("VALORANT 2026-12-22 14-20-55"),
        };
        Collector::new(source, &settings, &folder.join("recordings")).unwrap()
    }

    fn starts(pieces: &[Piece]) -> Vec<f64> {
        pieces.iter().map(|piece| piece.start).collect()
    }

    fn kept(collector: &Collector) -> Vec<f64> {
        let list = std::fs::read_to_string(collector.folder.join(PIECES)).unwrap();
        starts(&replay::parse_piece_list(&list))
    }

    #[test]
    fn keeps_every_piece_once() {
        let folder = test_folder("long-keep");
        let list = folder.join(replay::SEGMENT_LIST);
        write_piece(&folder, "seg0000.mkv", 97);
        write_piece(&folder, "seg0001.mkv", 99);
        write_piece(&folder, "seg0002.mkv", 101);
        std::fs::write(&list, "seg0000.mkv,97,99\n").unwrap();
        let mut collector = collector(&folder);
        collector.collect(Moment::now()).unwrap();
        assert_eq!(kept(&collector), [] as [f64; 0]); // it ended before you pressed the key

        std::fs::write(&list, "seg0000.mkv,97,99\nseg0001.mkv,99,101\n").unwrap();
        collector.collect(Moment::now()).unwrap();
        assert_eq!(kept(&collector), [] as [f64; 0]); // too early for another look
        collector.next_look = 0.0;
        collector.collect(Moment::now()).unwrap();
        collector.collect(Moment::now()).unwrap();
        assert_eq!(kept(&collector), [99.0]);

        // The loop of tape used the first name again, and was too fast for the second one.
        write_piece(&folder, "seg0000.mkv", 103);
        write_piece(&folder, "seg0001.mkv", 107);
        let pieces = "seg0002.mkv,101,103\nseg0000.mkv,103,105\nseg0001.mkv,105,107\n";
        std::fs::write(&list, pieces).unwrap();
        collector.next_look = 0.0;
        collector.collect(Moment::now()).unwrap();
        assert_eq!(kept(&collector), [99.0, 101.0, 103.0]);
        let third = collector.folder.join("000002.mkv");
        assert_eq!(replay::first_picture(&third), Some(103.0));
        drop(collector);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn also_keeps_the_piece_that_is_being_recorded() {
        let folder = test_folder("long-finish");
        write_piece(&folder, "seg0000.mkv", 97);
        write_piece(&folder, "seg0001.mkv", 99);
        std::fs::write(folder.join(replay::SEGMENT_LIST), "seg0000.mkv,97,99\n").unwrap();
        let begin = Instant::now();
        let mut collector = collector(&folder);
        // A tiny bit later, FFmpeg started another piece, but the list doesn't say so yet.
        write_piece(&folder, "seg0002.mkv", 100);
        write_piece(&folder, "seg0003.mkv", 80); // an old one with the next name
        std::thread::sleep(Duration::from_millis(20));
        collector.finish(Moment::now()).unwrap();
        assert_eq!(kept(&collector), [99.0, 100.0]);
        // It ends now. Writing the pieces takes a few seconds on a slow PC, so a clock says what now is.
        let until = collector.about.until.unwrap();
        let now = 100.0 + begin.elapsed().as_secs_f64();
        assert!((100.0..now).contains(&until), "{until} is not before {now}");
        drop(collector);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn nobody_saves_a_recording_that_still_runs() {
        let folder = test_folder("long-in-use");
        std::fs::write(folder.join(replay::SEGMENT_LIST), "seg0000.mkv,97,99\n").unwrap();
        let (recordings, clips) = (folder.join("recordings"), folder.join("clips"));
        let running = collector(&folder);
        save_all(&recordings, &clips, |_| panic!("it still runs"));
        assert!(running.folder.exists());

        // Without a piece there is nothing to save, so only the folder goes away.
        let path = running.folder.clone();
        drop(running);
        let mut results = Vec::new();
        save_all(&recordings, &clips, |result| results.push(result));
        assert!(matches!(results[..], [Err(LongError::NothingRecorded)]));
        assert!(!path.exists());

        // It was saved, but Windows stopped before everything was removed.
        std::fs::create_dir_all(&path).unwrap();
        write_piece(&path, "000000.mkv", 99);
        save_all(&recordings, &clips, |_| panic!("it was saved already"));
        assert!(!path.exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn about(from: f64, until: Option<f64>) -> About {
        About {
            game_folder: String::new(),
            name: String::new(),
            tracks: Vec::new(),
            tag: None,
            from,
            sound_from: from - EARLIER_SOUND,
            until,
            bookmarks: Vec::new(),
        }
    }

    fn piece(start: f64, end: f64) -> Piece {
        Piece::new(String::new(), start, end)
    }

    #[test]
    fn the_video_is_as_long_as_you_recorded() {
        let pieces = vec![piece(10.0, 12.0), piece(12.0, 14.0), piece(14.0, 14.5)];
        let (parts, length) = part(pieces.clone(), &about(11.5, Some(15.0)));
        assert_eq!(starts(&parts), [10.0, 12.0, 14.0]);
        assert_eq!(length, Duration::from_secs(5));
        // After a crash it ends with the last piece.
        let (_, length) = part(pieces, &about(11.5, None));
        assert_eq!(length, Duration::from_millis(4500));
    }

    #[test]
    fn bookmarks_become_chapters() {
        let mut about = about(11.5, Some(20.0));
        let text = |about: &About| chapters(about, 10.0, Duration::from_secs(10));
        assert_eq!(text(&about), ";FFMETADATA1\n");
        // The video starts 1.5 seconds before you pressed the key. The last one is after its end.
        about.bookmarks = vec![1.0, 4.25, 30.0];
        let chapter = |start, end, title| {
            format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={start}\nEND={end}\ntitle={title}\n")
        };
        let expected = [
            ";FFMETADATA1\n".to_string(),
            chapter(0, 2500, "Start"),
            chapter(2500, 5750, "Bookmark 1"),
            chapter(5750, 10_000, "Bookmark 2"),
        ];
        assert_eq!(text(&about), expected.concat());
    }

    #[test]
    fn a_bookmark_is_still_there_after_a_crash() {
        let folder = test_folder("long-bookmark");
        std::fs::write(folder.join(replay::SEGMENT_LIST), "seg0000.mkv,97,99\n").unwrap();
        let mut collector = collector(&folder);
        let at = collector.pressed.plus_seconds(12.5);
        collector.add_bookmark(at).unwrap();
        let about = std::fs::read(collector.folder.join(ABOUT)).unwrap();
        let about: About = serde_json::from_slice(&about).unwrap();
        assert!((about.bookmarks[0] - 12.5).abs() < 0.001);
        drop(collector);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_long_still_moment_before_the_start_is_left_out() {
        let pieces = vec![piece(10.0, 10.1), piece(300.0, 302.0)];
        let (parts, length) = part(pieces, &about(299.0, Some(302.0)));
        let start = 299.0 - f64::from(replay::LONGER_CLIP);
        assert_eq!(starts(&parts), [start, 300.0]);
        assert_eq!(length, Duration::from_secs(7));
        assert!(start >= about(299.0, None).sound_from); // there is sound for all of it
    }

    #[test]
    fn a_long_recording_never_looks_like_a_clip() {
        for form in ["{game} {date} {time}", "{date} {time} in {game}"] {
            let names = ClipName::parse(form).unwrap();
            let name = name(&names.fill("VALORANT", "2026-12-22 14-20-55"));
            let ending = names.ending(&name, "VALORANT");
            assert_eq!(ending, Some(" recording")); // the ones of clips start with "-"
        }
    }

    #[test]
    fn says_how_long_it_is() {
        let said = |seconds| in_words(Duration::from_secs(seconds));
        assert_eq!(said(1), "1 second");
        assert_eq!(said(59), "59 seconds");
        assert_eq!(said(60), "1 minute");
        assert_eq!(said(3599), "59 minutes");
    }
}
