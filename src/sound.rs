//! Recording sound: what your PC plays, and your microphone.
//!
//! How it works (the simple version):
//! - FFmpeg can't record the PC's own sound on Windows, so Hermium asks Windows for a copy
//!   of it ("loopback"). This never touches the game, so it is safe with anti-cheat.
//! - If you don't want Discord in your clips, Windows gives us a copy of everything except Discord.
//!   If you only want the game, Windows gives us a copy of just the game's sound. And Discord can be
//!   recorded next to it, as a sound of its own.
//! - The microphone works the same way, next to it. It is only opened if you chose one, and it is closed
//!   while you turned it off with the hotkey.
//! - Each sound goes into its own file that works like a loop of tape: the newest seconds are
//!   recorded over the oldest, so it never grows, and almost nothing is kept in RAM.
//! - Windows says exactly when every bit of sound was played. Each bit is put in the place in
//!   the file that belongs to that moment, so sound and video stay together, also when nothing
//!   plays or the screen stands still.
//! - When you save a clip, the right part is copied out and FFmpeg adds it to the video.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]
#![allow(clippy::inline_always)] // in the code that `#[implement]` writes for us

use crate::{games, log};
use std::borrow::Cow;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{E_ACCESSDENIED, E_FAIL, ERROR_NOT_FOUND, HANDLE};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR, AUDCLNT_E_DEVICE_IN_USE,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync, DEVICE_STATE_ACTIVE, ERole,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVE_FORMAT_PCM, WAVEFORMATEX, eCapture, eCommunications, eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{Interface, Owned, Ref, implement};

/// Samples per second. One sample here means one for the left and one for the right ear.
pub const RATE: u32 = 48_000;
/// Left and right.
pub const CHANNELS: u16 = 2;
/// Bytes per sample: two ears, 16 bits each.
const SAMPLE_BYTES: u16 = CHANNELS * 2;
/// How much longer than a clip the loop of tape is. A clip can start a few seconds earlier
/// than asked, and after a still moment even more. While Hermium waits for the last pictures of a
/// clip (see `CATCH_UP_TIME`), the sound goes on too, and it must not replace the start of the clip.
pub const SPARE_SECONDS: u32 = 90;
/// How often to pick up new sound from Windows, which keeps up to a second for us.
const PICK_UP: Duration = Duration::from_millis(50);
/// The same while you hear yourself, where every moment of waiting makes it later.
const PICK_UP_LIVE: Duration = Duration::from_millis(5);
/// How long Windows may take to open the sound of some programs. It takes a few milliseconds.
const OPEN_TIME: Duration = Duration::from_secs(5);
/// What the Discord app is called. There are two test versions of it.
const DISCORD: [&str; 3] = ["Discord.exe", "DiscordPTB.exe", "DiscordCanary.exe"];
/// How often to check whether you switched to another headset or speaker, or opened Discord.
const DEVICE_CHECK: Duration = Duration::from_secs(1);
/// The loudest noise that Windows adds to silence, with some room.
const WINDOWS_NOISE: u16 = 3;
/// How long a game may be silent from the start, before Hermium says that it hears nothing.
const SILENT_START: Duration = Duration::from_secs(60);
/// Windows sends nothing while nothing plays. Anything older than this is silence for sure.
const LATEST: i64 = samples(100);
/// If sound is this much too early or too late, there was a gap. Put it where it belongs.
const GAP: i64 = samples(50);
/// The sound card's clock is never exactly as fast as the PC's. From this much difference,
/// correct it by one sample at a time, which nobody can hear.
const DRIFT: i64 = samples(5);
/// How many times louder one side of a microphone has to be, so the other one counts as empty.
const MUCH_LOUDER: u16 = 16;
/// Anything quieter than this (1% of the loudest there is) can be noise. It doesn't tell which sides of
/// a microphone are in use.
const NOISE: u16 = 328;

/// What Hermium says then.
const SILENT_GAME: &str = "Hermium hears nothing from the game. If you do, choose Everything you hear \
    in the settings, under Sound";

/// How many samples fit in this many milliseconds.
const fn samples(milliseconds: i64) -> i64 {
    milliseconds * RATE as i64 / 1000
}

/// What can go wrong while recording sound.
#[derive(Debug, thiserror::Error)]
pub enum SoundError {
    #[error("could not use the sound buffer: {0}")]
    Io(#[from] std::io::Error),
    /// Some programs (Voicemeeter, for example) can keep a headset or speaker for themselves.
    #[error("another program is using this sound output")]
    OutputTaken,
    #[error("there is no headset or speaker")]
    NoOutput,
    #[error("another program is using the microphone")]
    MicrophoneTaken,
    #[error("there is no microphone")]
    NoMicrophone,
    #[error("{0} is not connected")]
    NotConnected(String),
    #[error(
        "Windows doesn't let Hermium use the microphone. Allow it in the Windows settings, \
         under Privacy & security, Microphone"
    )]
    MicrophoneBlocked,
    #[error("the microphone doesn't work: {0}")]
    Microphone(#[source] windows::core::Error),
    #[error(
        "Windows couldn't pick the sound you want, which needs Windows 11. You can choose \
         Everything you hear in the settings, under Sound: {0}"
    )]
    Picking(#[source] windows::core::Error),
    #[error("the game isn't running")]
    NoGame,
    #[error("Windows did not give access to the PC's sound: {0}")]
    Windows(#[from] windows::core::Error),
}

impl SoundError {
    /// Replaces Windows' own text, which is hard to understand, for the problems we know.
    fn explain(self, source: &Source) -> SoundError {
        let SoundError::Windows(error) = self else {
            return self;
        };
        let code = error.code();
        let (taken, missing) = (
            code == AUDCLNT_E_DEVICE_IN_USE,
            code == ERROR_NOT_FOUND.to_hresult(),
        );
        match source {
            Source::Pc(_) if taken => SoundError::OutputTaken,
            Source::Pc(_) if missing => SoundError::NoOutput,
            Source::Pc(_) => SoundError::Windows(error),
            Source::Microphone(_) if taken => SoundError::MicrophoneTaken,
            Source::Microphone(_) if missing => SoundError::NoMicrophone,
            Source::Microphone(_) if code == E_ACCESSDENIED => SoundError::MicrophoneBlocked,
            Source::Microphone(_) => SoundError::Microphone(error),
        }
    }
}

/// The `microphone` setting for "whichever microphone Windows uses".
pub const DEFAULT_MICROPHONE: &str = "default";
/// The `microphone` setting for "whichever microphone Windows uses for calls". Windows lets you
/// choose that one separately, so it can be a different one.
pub const CALLS_MICROPHONE: &str = "calls";

/// Whether you turned the microphone off with the hotkey.
static MICROPHONE_OFF: AtomicBool = AtomicBool::new(false);

/// Turns the microphone on or off. While it is off, it is closed, and clips have silence there.
pub fn turn_microphone(on: bool) {
    MICROPHONE_OFF.store(!on, Ordering::Relaxed);
}

/// Whether the microphone is turned off. That doesn't say if you chose one.
pub fn is_microphone_off() -> bool {
    MICROPHONE_OFF.load(Ordering::Relaxed)
}

/// Which sound of the PC to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Everything,
    /// Everything except the Discord app.
    NoDiscord,
    /// Only the game that is called one of these, for example "cs2.exe".
    Only(Vec<String>),
    /// Only the Discord app. Without it, this is silent.
    Discord,
}

/// What to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// What you hear, or a part of it.
    Pc(Heard),
    /// The microphone with this name, [`DEFAULT_MICROPHONE`] or [`CALLS_MICROPHONE`].
    Microphone(String),
}

impl Source {
    /// Whether you don't want it recorded right now.
    fn is_off(&self) -> bool {
        matches!(self, Source::Microphone(_)) && is_microphone_off()
    }

    /// The file it is recorded into.
    fn file_name(&self) -> &'static str {
        match self {
            Source::Pc(Heard::Discord) => "discord.pcm",
            Source::Pc(_) => "sound.pcm",
            Source::Microphone(_) => "microphone.pcm",
        }
    }
}

/// How loud your friends in Discord and your microphone are in clips, in percent.
#[derive(Debug, Clone, Copy)]
pub struct Volumes {
    pub discord: u32,
    pub microphone: u32,
}

/// A moment on Windows' precise clock, in units of 100 nanoseconds. Windows uses the same
/// clock to say when sound was played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment(i64);

impl Moment {
    pub fn now() -> Moment {
        let (mut count, mut per_second) = (0, 1);
        // SAFETY: both are valid places for Windows to write a number to. These calls can't
        // fail on any Windows that Hermium runs on.
        unsafe {
            let _ = QueryPerformanceCounter(&raw mut count);
            let _ = QueryPerformanceFrequency(&raw mut per_second);
        }
        let units = i128::from(count) * 10_000_000 / i128::from(per_second.max(1));
        Moment(i64::try_from(units).unwrap_or(i64::MAX))
    }

    #[allow(clippy::cast_possible_truncation)] // fits for thousands of years
    pub fn plus_seconds(self, seconds: f64) -> Moment {
        Moment(self.0 + (seconds * 10_000_000.0) as i64)
    }

    #[allow(clippy::cast_precision_loss)] // exact for hundreds of years
    pub fn seconds_since(self, earlier: Moment) -> f64 {
        (self.0 - earlier.0) as f64 / 10_000_000.0
    }

    /// How many samples there are from `start` until this moment.
    fn samples_since(self, start: Moment) -> i64 {
        (self.0 - start.0) * i64::from(RATE) / 10_000_000
    }
}

/// One sound, being recorded in the background. Stops when this goes out of use.
#[derive(Debug)]
pub struct Sound {
    source: Source,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    path: PathBuf,
    /// How many samples fit in the file.
    size: i64,
    /// When it was stopped, if it was.
    stopped: Option<Moment>,
}

/// What the recording thread and the rest of Hermium both use.
#[derive(Debug)]
struct Shared {
    /// The moment of sample number 0.
    start: Moment,
    /// Every sample before this number is in the file.
    written: AtomicI64,
    stop: AtomicBool,
    /// Why there is no sound right now, if something is wrong.
    problem: Mutex<Option<String>>,
}

impl Sound {
    /// Starts recording into a file in `folder`, which keeps enough for a clip of `clip_seconds`.
    pub fn start(folder: &Path, source: Source, clip_seconds: u32) -> Result<Sound, SoundError> {
        let path = folder.join(source.file_name());
        let size = i64::from(clip_seconds + SPARE_SECONDS) * i64::from(RATE);
        let shared = Arc::new(Shared {
            start: Moment::now(),
            written: AtomicI64::new(0),
            stop: AtomicBool::new(false),
            problem: Mutex::new(None),
        });
        let mut tape = Tape::new(File::create(&path)?, size);
        let thread = std::thread::spawn({
            let (shared, source) = (shared.clone(), source.clone());
            move || record(&source, &shared, &mut tape)
        });
        Ok(Sound {
            source,
            shared,
            thread: Some(thread),
            path,
            size,
            stopped: None,
        })
    }

    /// What its track in a clip is called.
    pub fn track_name(&self) -> &'static str {
        match self.source {
            Source::Pc(Heard::Discord) => "Discord",
            Source::Pc(_) => "PC sound",
            Source::Microphone(_) => "Microphone",
        }
    }

    /// How loud it is in a clip, in percent.
    pub fn volume(&self, volumes: Volumes) -> u32 {
        match self.source {
            Source::Pc(Heard::Discord) => volumes.discord,
            Source::Pc(_) => 100,
            Source::Microphone(_) => volumes.microphone,
        }
    }

    /// A good name for the file with the part that belongs in a clip.
    pub fn clip_file_name(&self) -> String {
        format!("clip-{}", self.source.file_name())
    }

    /// Stops recording. What was recorded can still be saved.
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            self.stopped = Some(Moment::now());
            let _ = thread.join(); // it only fails if the thread crashed, and then it stopped too
        }
    }

    /// Why there is no sound right now, if something is wrong.
    pub fn problem(&self) -> Option<String> {
        let problem = self.shared.problem.lock();
        problem.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The last moment that belongs in a clip: now, or when the recording was stopped.
    pub fn end(&self) -> Moment {
        self.stopped.unwrap_or_else(Moment::now)
    }

    /// Copies the sound between two moments into the file `output`, see `Listener::copy`.
    pub fn copy(&self, from: Moment, until: Moment, output: &Path) -> Result<(), SoundError> {
        let mut output = std::io::BufWriter::new(File::create(output)?);
        self.listener().copy(from, until, &mut output)?;
        output.flush()?;
        Ok(())
    }

    /// Something that can copy this sound by itself, also while a clip is being saved.
    pub fn listener(&self) -> Listener {
        Listener {
            shared: self.shared.clone(),
            path: self.path.clone(),
            size: self.size,
        }
    }
}

/// Copies what a `Sound` records.
#[derive(Debug)]
pub struct Listener {
    shared: Arc<Shared>,
    path: PathBuf,
    /// How many samples fit in the file.
    size: i64,
}

impl Listener {
    /// Adds the sound between two moments to `output`. Anything that was not recorded becomes
    /// silence, so the result always has the right length.
    pub fn copy(
        &self,
        from: Moment,
        until: Moment,
        output: &mut impl Write,
    ) -> Result<(), SoundError> {
        let from = from.samples_since(self.shared.start);
        let until = until.samples_since(self.shared.start);
        // Sound arrives a moment after it was played. Wait for the last bit, but not forever.
        let written = || self.shared.written.load(Ordering::Acquire);
        let started = Instant::now();
        while !self.shared.stop.load(Ordering::Relaxed)
            && written() < until
            && started.elapsed() < Duration::from_millis(500)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut tape = Tape::new(File::open(&self.path)?, self.size);
        tape.written = written();
        tape.copy(from, until, output)?;
        Ok(())
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The file that works like a loop of tape. Sample number `n` is always at place `n % size`.
struct Tape<F> {
    file: F,
    /// How many samples fit.
    size: i64,
    /// Every sample before this number was written (or recorded over since).
    written: i64,
}

impl<F: Seek> Tape<F> {
    fn new(file: F, size: i64) -> Tape<F> {
        Tape {
            file,
            size,
            written: 0,
        }
    }

    /// Goes to the place of a sample. Returns how many samples fit until the end of the tape.
    fn go_to(&mut self, sample: i64) -> std::io::Result<i64> {
        let place = sample.rem_euclid(self.size);
        let byte = u64::try_from(place).unwrap_or(0) * u64::from(SAMPLE_BYTES);
        self.file.seek(SeekFrom::Start(byte))?;
        Ok(self.size - place)
    }
}

impl<F: Write + Seek> Tape<F> {
    /// Adds `sound` after what is already there.
    fn add(&mut self, mut sound: &[u8]) -> std::io::Result<()> {
        while sample_count(sound) > 0 {
            let room = self.go_to(self.written)?;
            let count = sample_count(sound).min(room);
            let (now, later) = sound.split_at(byte_count(count));
            self.file.write_all(now)?;
            self.written += count;
            sound = later;
        }
        Ok(())
    }

    /// Adds silence until sample number `until`.
    fn add_silence(&mut self, until: i64) -> std::io::Result<()> {
        const SILENCE: [u8; 4096] = [0; 4096];
        // After a long sleep of the PC, going around the tape once is enough.
        self.written = self.written.max(until - self.size);
        while self.written < until {
            let count = (until - self.written).min(sample_count(&SILENCE));
            self.add(&SILENCE[..byte_count(count)])?;
        }
        Ok(())
    }

    /// Adds `sound` that was played from sample number `at` on, in the place where it belongs.
    fn add_at(&mut self, at: i64, sound: &[u8]) -> std::io::Result<()> {
        let one = byte_count(1).min(sound.len());
        let late = at - self.written;
        if late.abs() > GAP {
            return self.add_exactly_at(at, sound);
        } else if late > DRIFT {
            self.add(&sound[..one])?; // the first sample twice
        } else if late < -DRIFT {
            return self.add(&sound[one..]); // without the first sample
        }
        self.add(sound)
    }

    /// The same, but not even a little off. That can make a short silence or a small jump.
    fn add_exactly_at(&mut self, at: i64, sound: &[u8]) -> std::io::Result<()> {
        self.add_silence(at)?;
        // What we already have of this moment is left out.
        let known = byte_count((self.written - at).min(sample_count(sound)));
        self.add(&sound[known..])
    }
}

impl<F: Read + Seek> Tape<F> {
    /// Copies the samples from number `from` until number `until` to `output`.
    fn copy(&mut self, from: i64, until: i64, output: &mut impl Write) -> std::io::Result<()> {
        // What is still on the tape.
        let oldest = (self.written - self.size).max(0);
        let first = from.max(oldest).min(until);
        let last = until.min(self.written).max(first);

        silence(first - from, output)?;
        let mut at = first;
        while at < last {
            let count = self.go_to(at)?.min(last - at);
            let bytes = u64::try_from(byte_count(count)).unwrap_or(0);
            std::io::copy(&mut (&mut self.file).take(bytes), output)?;
            at += count;
        }
        silence(until - last, output)
    }
}

/// Whether nobody could hear this. Windows adds a tiny bit of noise to silence, so it isn't just zeros.
fn is_silent(sound: &[u8]) -> bool {
    let (values, _) = sound.as_chunks::<2>();
    let quiet = |value: &[u8; 2]| i16::from_le_bytes(*value).unsigned_abs() <= WINDOWS_NOISE;
    values.iter().all(quiet)
}

/// Writes this many samples of silence.
fn silence(count: i64, output: &mut impl Write) -> std::io::Result<()> {
    let bytes = u64::try_from(byte_count(count)).unwrap_or(0);
    std::io::copy(&mut std::io::repeat(0).take(bytes), output)?;
    Ok(())
}

fn sample_count(sound: &[u8]) -> i64 {
    i64::try_from(sound.len() / usize::from(SAMPLE_BYTES)).unwrap_or(0)
}

fn byte_count(samples: i64) -> usize {
    usize::try_from(samples).unwrap_or(0) * usize::from(SAMPLE_BYTES)
}

/// Records until it is told to stop. If the sound device is gone (a headset was unplugged),
/// it keeps trying, and the missing part becomes silence. The same goes for Discord while it is closed.
fn record(source: &Source, shared: &Shared, tape: &mut Tape<File>) {
    // SAFETY: prepares this thread for talking to Windows' sound system. It is undone below,
    // after everything that uses it is gone.
    let ready = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    while !shared.stop.load(Ordering::Relaxed) {
        if source.is_off() {
            shared.set_problem(None); // nothing is missing, this is what you want
            std::thread::sleep(PICK_UP);
            let _ = shared.fill(tape); // without it, the end of the clip is silent anyway
            continue;
        }
        let result = Device::open(source).and_then(|device| {
            shared.set_problem(None);
            let Some(mut device) = device else {
                return Ok(false);
            };
            device.record(shared, tape)?;
            Ok(true)
        });
        match result {
            Ok(true) => continue,
            Ok(false) => {} // no Discord, which is fine
            Err(error) => shared.set_problem(Some(error.explain(source).to_string())),
        }
        // Wait half a second before trying again, but stay quick to stop.
        for _ in 0..10 {
            if !shared.stop.load(Ordering::Relaxed) {
                std::thread::sleep(PICK_UP);
                let _ = shared.fill(tape); // if this fails, so does the next try, which says why
            }
        }
    }
    if ready {
        // SAFETY: undoes the successful call above, on the same thread.
        unsafe { CoUninitialize() };
    }
}

/// Listens to `microphone` until `stop`, or until `new_sound` says `false`. It gets every bit of sound
/// right away, in the form of [`RATE`]. Nothing is kept.
pub fn listen(
    microphone: &str,
    stop: &AtomicBool,
    new_sound: impl FnMut(&[u8]) -> bool,
) -> Result<(), SoundError> {
    let source = Source::Microphone(microphone.to_string());
    // SAFETY: prepares this thread for talking to Windows' sound system. It is undone below,
    // after everything that uses it is gone.
    let ready = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let listened = Device::open(&source).and_then(|device| match device {
        Some(device) => device.listen(stop, new_sound),
        None => Err(SoundError::NoMicrophone),
    });
    if ready {
        // SAFETY: undoes the successful call above, on the same thread.
        unsafe { CoUninitialize() };
    }
    listened.map_err(|error| error.explain(&source))
}

impl Shared {
    fn set_problem(&self, problem: Option<String>) {
        let mut current = self.problem.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(problem) = &problem
            && current.is_none()
        {
            log::problem(&format!(
                "warning: some sound is missing right now ({problem}). Trying again."
            ));
        }
        *current = problem;
    }

    /// Makes every moment that Windows sent nothing for silent, and says how far we are.
    fn fill(&self, tape: &mut Tape<File>) -> std::io::Result<()> {
        tape.add_silence(Moment::now().samples_since(self.start) - LATEST)?;
        self.written.store(tape.written, Ordering::Release);
        Ok(())
    }
}

/// Some microphones only fill one side, for example at an audio interface with two inputs. Then you
/// would hear your voice in one ear only, so this puts it in both.
#[derive(Debug, Default)]
struct BothEars {
    /// The side with the voice if the other one is empty: 0 is left, 1 is right.
    only: Option<usize>,
}

impl BothEars {
    /// The next `sound` of the microphone, with the voice in both ears. Quiet moments don't change
    /// which side is used, so it can't jump between your words.
    fn put<'a>(&mut self, sound: &'a [u8]) -> Cow<'a, [u8]> {
        let (samples, _) = sound.as_chunks::<{ SAMPLE_BYTES as usize }>();
        let loudest = |side: usize| {
            let values = samples
                .iter()
                .map(|sample| i16::from_le_bytes([sample[2 * side], sample[2 * side + 1]]));
            values.map(i16::unsigned_abs).max().unwrap_or(0)
        };
        let (left, right) = (loudest(0), loudest(1));
        let (louder, quieter) = (left.max(right), left.min(right));
        if louder >= NOISE && quieter < louder / MUCH_LOUDER {
            self.only = Some(usize::from(right > left));
        } else if quieter >= NOISE {
            self.only = None; // both sides are in use
        }
        let Some(side) = self.only else {
            return Cow::Borrowed(sound);
        };
        let twice = |sample: &[u8; SAMPLE_BYTES as usize]| {
            let [low, high] = [sample[2 * side], sample[2 * side + 1]];
            [low, high, low, high]
        };
        samples.iter().flat_map(twice).collect()
    }
}

/// The headset, speaker or microphone whose sound is being recorded.
struct Device {
    source: Source,
    both_ears: BothEars,
    list: IMMDeviceEnumerator,
    id: String,
    client: IAudioClient,
    sound: IAudioCaptureClient,
    /// The program that is left out or recorded alone right now, if any.
    picked: Option<Picked>,
    /// Windows sets this off when there is new sound. Only used with `picked`, because Windows
    /// then keeps only a few hundredths of a second for us.
    new_sound: Option<Owned<HANDLE>>,
    /// Whether nothing came from it yet.
    is_new: bool,
    /// Whether there was anything else than silence yet.
    heard: bool,
}

impl Device {
    /// Opens the microphone you chose, or the device Windows plays sound on right now. `None` if only
    /// Discord is wanted, and it is closed.
    fn open(source: &Source) -> Result<Option<Device>, SoundError> {
        let format = WAVEFORMATEX {
            wFormatTag: u16::try_from(WAVE_FORMAT_PCM).unwrap_or(1),
            nChannels: CHANNELS,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * u32::from(SAMPLE_BYTES),
            nBlockAlign: SAMPLE_BYTES,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // Let Windows convert it to `format`.
        let mut flags =
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if matches!(source, Source::Pc(_)) {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK; // a copy of what is played
        }
        let picked = pick(source)?;
        match source {
            Source::Pc(Heard::Only(_)) if picked.is_none() => return Err(SoundError::NoGame),
            Source::Pc(Heard::Discord) if picked.is_none() => return Ok(None),
            _ => {}
        }
        if picked.is_some() {
            flags |= AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        }
        let one_second = 10_000_000; // in units of 100 nanoseconds
        // SAFETY: this thread was prepared in `record`, and `format` lives until the calls return.
        unsafe {
            let list: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = find(&list, source)?;
            let client: IAudioClient = match picked {
                Some(picked) => open_picked(picked).map_err(SoundError::Picking)?,
                None => device.Activate(CLSCTX_ALL, None)?,
            };
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                one_second,
                0,
                &raw const format,
                None,
            )?;
            let mut new_sound = None;
            if picked.is_some() {
                let event = Owned::new(CreateEventW(None, false, false, None)?);
                client.SetEventHandle(*event)?;
                new_sound = Some(event);
            }
            let sound = client.GetService()?;
            client.Start()?;
            Ok(Some(Device {
                source: source.clone(),
                both_ears: BothEars::default(),
                id: device_id(&device)?,
                list,
                client,
                sound,
                picked,
                new_sound,
                is_new: true,
                heard: false,
            }))
        }
    }

    /// Waits until there is probably new sound.
    fn wait(&self) {
        match &self.new_sound {
            // SAFETY: the event exists as long as `self`. Without any sound, this ends by itself.
            Some(event) => unsafe {
                WaitForSingleObject(**event, u32::try_from(PICK_UP.as_millis()).unwrap_or(50));
            },
            None => std::thread::sleep(PICK_UP),
        }
    }

    /// Records until told to stop, until you turn the microphone off, until Windows switches to another
    /// device, or until Discord or the game starts again and has another process number.
    fn record(&mut self, shared: &Shared, tape: &mut Tape<File>) -> Result<(), SoundError> {
        let opened = Instant::now();
        let mut last_check = opened;
        while !shared.stop.load(Ordering::Relaxed) {
            self.wait();
            if self.source.is_off() {
                break; // `record` above closes it
            }
            self.pick_up(shared.start, tape)?;
            shared.fill(tape)?;
            if last_check.elapsed() >= DEVICE_CHECK {
                last_check = Instant::now();
                let device = device_id(&find(&self.list, &self.source)?)?;
                if device != self.id || self.picks_another()? {
                    break; // `record` above opens the new one
                }
                if matches!(self.source, Source::Pc(Heard::Only(_))) {
                    let silent = !self.heard && opened.elapsed() >= SILENT_START;
                    shared.set_problem(silent.then(|| SILENT_GAME.to_string()));
                }
            }
        }
        Ok(())
    }

    fn listen(
        mut self,
        stop: &AtomicBool,
        mut new_sound: impl FnMut(&[u8]) -> bool,
    ) -> Result<(), SoundError> {
        let mut go_on = true;
        while go_on && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(PICK_UP_LIVE);
            self.take(|_, sound| {
                go_on = go_on && new_sound(sound);
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Whether another program has to be left out or recorded alone now. If the game closed, there is
    /// no other one: its recording stops soon, and until then it is just silent.
    fn picks_another(&self) -> std::io::Result<bool> {
        let now = pick(&self.source)?;
        let game_closed = now.is_none() && matches!(self.source, Source::Pc(Heard::Only(_)));
        Ok(now != self.picked && !game_closed)
    }

    /// Puts all the sound Windows has for us on the tape.
    fn pick_up(&mut self, start: Moment, tape: &mut Tape<File>) -> Result<(), SoundError> {
        let mut is_new = self.is_new;
        let picked_up = self.take(|played_at, sound| {
            // If Windows doesn't know when, it goes right after the last bit.
            let at = played_at.map_or(tape.written, |moment| moment.samples_since(start));
            // There is a small gap before the first sound anyway, so start in the right place.
            // Otherwise it would take many small corrections to get there.
            if std::mem::take(&mut is_new) {
                tape.add_exactly_at(at, sound)
            } else {
                tape.add_at(at, sound)
            }
        });
        self.is_new = is_new;
        picked_up
    }

    /// Takes all the sound Windows has for us. `use_it` gets every bit, and when it was played if
    /// Windows knows that.
    fn take(
        &mut self,
        mut use_it: impl FnMut(Option<Moment>, &[u8]) -> std::io::Result<()>,
    ) -> Result<(), SoundError> {
        loop {
            let (mut data, mut count, mut flags, mut played_at) = (std::ptr::null_mut(), 0, 0, 0);
            // SAFETY: all four are valid places for Windows to write to.
            unsafe {
                self.sound.GetBuffer(
                    &raw mut data,
                    &raw mut count,
                    &raw mut flags,
                    None,
                    Some(&raw mut played_at),
                )?;
            }
            if count == 0 {
                return Ok(()); // nothing left, and then there is nothing to give back either
            }
            let bytes = byte_count(i64::from(count));
            let has_flag = |flag: i32| flags & flag.cast_unsigned() != 0;
            let knows_when = !has_flag(AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0);
            let at = knows_when.then(|| Moment(i64::try_from(played_at).unwrap_or(0)));
            let sound = if has_flag(AUDCLNT_BUFFERFLAGS_SILENT.0) || data.is_null() {
                Cow::Owned(vec![0; bytes])
            } else {
                // SAFETY: Windows promises `count` samples at `data` until we give them back below.
                let sound = unsafe { std::slice::from_raw_parts(data, bytes) };
                match self.source {
                    Source::Pc(_) => Cow::Borrowed(sound),
                    Source::Microphone(_) => self.both_ears.put(sound),
                }
            };
            self.heard = self.heard || !is_silent(&sound);
            let used = use_it(at, &sound);
            // SAFETY: gives back exactly what we got above. `data` is not used after this.
            unsafe { self.sound.ReleaseBuffer(count) }?;
            used?;
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: `client` is valid. If it can't stop because the device is gone, it already did.
        let _ = unsafe { self.client.Stop() };
    }
}

/// A running program that Windows has to leave out of the sound, or has to record alone. The programs
/// it started count too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Picked {
    Without(u32),
    Only(u32),
}

/// The program to pick for `source`, if there is one and it is running.
fn pick(source: &Source) -> std::io::Result<Option<Picked>> {
    Ok(match source {
        Source::Pc(Heard::NoDiscord) => games::main_program(&DISCORD)?.map(Picked::Without),
        Source::Pc(Heard::Only(game)) => games::main_program(game)?.map(Picked::Only),
        Source::Pc(Heard::Discord) => games::main_program(&DISCORD)?.map(Picked::Only),
        Source::Pc(Heard::Everything) | Source::Microphone(_) => None,
    })
}

/// Lets us know that Windows is done with opening the sound.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Opened(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Opened_Impl {
    fn ActivateCompleted(
        &self,
        _: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(()); // it only fails if we don't wait anymore
        Ok(())
    }
}

/// The sound of the PC without a program, or only that of a program.
fn open_picked(picked: Picked) -> windows::core::Result<IAudioClient> {
    let (program, mode) = match picked {
        Picked::Without(program) => (program, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE),
        Picked::Only(program) => (program, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
    };
    let mut wish = Box::new(AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: program,
                ProcessLoopbackMode: mode,
            },
        },
    });
    let (done, wait) = channel();
    let done: IActivateAudioInterfaceCompletionHandler = Opened(done).into();
    let mut envelope = Box::new(ManuallyDrop::new(PROPVARIANT::default()));
    // SAFETY: `envelope` says that it holds `wish`, with its size, and both live until Windows is
    // done with them. What is in `envelope` is not cleaned up, because `wish` is not Windows' to give back.
    unsafe {
        let inside = &mut *envelope.Anonymous.Anonymous;
        inside.vt = VT_BLOB;
        inside.Anonymous.blob = BLOB {
            cbSize: u32::try_from(size_of_val(&*wish)).unwrap_or(0),
            pBlobData: (&raw mut *wish).cast(),
        };
        let work = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&raw const **envelope),
            &done,
        )?;
        if wait.recv_timeout(OPEN_TIME).is_err() {
            // Windows may still read them, so they stay in memory.
            Box::leak(wish);
            Box::leak(envelope);
            return Err(E_FAIL.into());
        }
        let (mut result, mut client) = (E_FAIL, None);
        work.GetActivateResult(&raw mut result, &raw mut client)?;
        result.ok()?;
        client.ok_or(E_FAIL)?.cast()
    }
}

/// The device to record `source` from right now.
fn find(list: &IMMDeviceEnumerator, source: &Source) -> Result<IMMDevice, SoundError> {
    // SAFETY: only asks Windows which device is in use now.
    let default = |kind, role| unsafe { list.GetDefaultAudioEndpoint(kind, role) };
    match source {
        Source::Pc(_) => Ok(default(eRender, eConsole)?),
        Source::Microphone(wanted) => match windows_choice(wanted) {
            Some(role) => Ok(default(eCapture, role)?),
            None => connected(list)?
                .into_iter()
                .find(|(name, _)| name == wanted)
                .map(|(_, device)| device)
                .ok_or_else(|| SoundError::NotConnected(wanted.clone())),
        },
    }
}

/// Which of the microphones that Windows chooses this is, or `None` if it is the name of one.
fn windows_choice(microphone: &str) -> Option<ERole> {
    match microphone {
        DEFAULT_MICROPHONE => Some(eConsole),
        CALLS_MICROPHONE => Some(eCommunications),
        _ => None,
    }
}

/// Every connected microphone, with its name.
fn connected(list: &IMMDeviceEnumerator) -> Result<Vec<(String, IMMDevice)>, SoundError> {
    // SAFETY: only reads which microphones there are, and what they are called.
    unsafe {
        let devices = list.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let mut found = Vec::new();
        for number in 0..devices.GetCount()? {
            let device = devices.Item(number)?;
            let details = device.OpenPropertyStore(STGM_READ)?;
            let name = details.GetValue(&PKEY_Device_FriendlyName)?;
            found.push((name.to_string(), device));
        }
        Ok(found)
    }
}

/// The names of the connected microphones, to choose from. This does not turn any of them on.
pub fn microphones() -> Vec<String> {
    let names = || {
        // SAFETY: prepares this thread for talking to Windows' sound system. The thread ends
        // right after, and only then is it undone, so nothing uses it anymore.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let list: windows::core::Result<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
            let names = list.map_err(SoundError::from).and_then(|list| {
                let found = connected(&list)?;
                Ok(found.into_iter().map(|(name, _)| name).collect::<Vec<_>>())
            });
            CoUninitialize();
            names
        }
    };
    // On its own thread, because the settings window needs its thread prepared differently.
    let names = std::thread::spawn(names).join();
    match names {
        Ok(Ok(names)) => names,
        Ok(Err(error)) => {
            log::problem(&format!("warning: could not list the microphones: {error}"));
            Vec::new()
        }
        Err(_) => Vec::new(), // it crashed, which was already reported
    }
}

/// The text Windows uses to tell sound devices apart.
fn device_id(device: &IMMDevice) -> Result<String, SoundError> {
    // SAFETY: Windows gives us a text that ends with a zero. We copy it, then give it back.
    unsafe {
        let text = device.GetId()?;
        let id = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.as_ptr().cast()));
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Sound where every sample is the same number in both ears.
    fn sound(values: std::ops::Range<i16>) -> Vec<u8> {
        values
            .flat_map(|value| [value.to_le_bytes(), value.to_le_bytes()].concat())
            .collect()
    }

    fn tape(size: i64) -> Tape<Cursor<Vec<u8>>> {
        Tape::new(Cursor::new(Vec::new()), size)
    }

    /// The left ear of the samples from number `from` until number `until`.
    fn heard(tape: &mut Tape<Cursor<Vec<u8>>>, from: i64, until: i64) -> Vec<i16> {
        let mut output = Vec::new();
        tape.copy(from, until, &mut output).unwrap();
        let left = |sample: &[u8]| i16::from_le_bytes([sample[0], sample[1]]);
        output.chunks(4).map(left).collect()
    }

    #[test]
    fn a_microphone_that_is_off_is_silent_and_not_a_problem() {
        let folder = std::env::temp_dir().join("hermium-test-microphone-off");
        std::fs::create_dir_all(&folder).unwrap();
        turn_microphone(false);
        assert!(!Source::Pc(Heard::Everything).is_off());
        // There is no such microphone, so opening it would be a problem.
        let source = Source::Microphone("not a microphone".to_string());
        let mut microphone = Sound::start(&folder, source, 1).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(microphone.problem(), None);
        assert!(microphone.shared.written.load(Ordering::Acquire) > 0);

        turn_microphone(true);
        let started = Instant::now();
        while microphone.problem().is_none() && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(PICK_UP);
        }
        assert!(microphone.problem().is_some()); // so now it tried to open it
        microphone.stop();
        drop(microphone);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_newest_sound_replaces_the_oldest() {
        let mut tape = tape(10);
        tape.add(&sound(1..8)).unwrap();
        tape.add(&sound(8..15)).unwrap();
        assert_eq!(tape.file.get_ref().len(), 40); // never bigger than its size
        assert_eq!(heard(&mut tape, 9, 14), [10, 11, 12, 13, 14]);
        // Samples 2 and 3 were recorded over, and 14 and 15 don't exist yet: all silent.
        assert_eq!(heard(&mut tape, 2, 6), [0, 0, 5, 6]);
        assert_eq!(heard(&mut tape, 12, 16), [13, 14, 0, 0]);
        assert_eq!(heard(&mut tape, -2, 1), [0, 0, 0]);
        assert_eq!(heard(&mut tape, 20, 22), [0, 0]);
    }

    #[test]
    fn a_gap_becomes_silence_of_the_same_length() {
        let mut tape = tape(samples(1000));
        tape.add_at(0, &sound(1..4)).unwrap();
        let later = samples(200);
        tape.add_at(later, &sound(7..9)).unwrap();
        assert_eq!(tape.written, later + 2);
        assert_eq!(heard(&mut tape, 0, 5), [1, 2, 3, 0, 0]);
        assert_eq!(heard(&mut tape, later - 1, later + 2), [0, 7, 8]);
    }

    #[test]
    fn silence_longer_than_the_tape_is_quick_and_complete() {
        let mut tape = tape(10);
        tape.add(&sound(1..11)).unwrap();
        let end = i64::MAX / 2;
        tape.add_silence(end).unwrap();
        assert_eq!(tape.written, end);
        assert_eq!(heard(&mut tape, end - 10, end), [0; 10]);
    }

    #[test]
    fn sound_we_already_have_is_not_added_twice() {
        let mut tape = tape(samples(1000));
        tape.add_silence(samples(100)).unwrap();
        // 100 ms of sound that started 80 ms ago: only the last 20 ms are new.
        let packet = vec![1; byte_count(samples(100))];
        tape.add_at(samples(20), &packet).unwrap();
        assert_eq!(tape.written, samples(120));
    }

    #[test]
    fn a_slow_or_fast_sound_card_is_corrected_bit_by_bit() {
        let packet = sound(1..11);
        for (off_by, added) in [(0, 10), (DRIFT, 10), (DRIFT + 1, 11), (-DRIFT - 1, 9)] {
            let mut tape = tape(samples(1000));
            tape.add_silence(samples(500)).unwrap();
            tape.add_at(samples(500) + off_by, &packet).unwrap();
            assert_eq!(tape.written - samples(500), added, "off by {off_by}");
        }
    }

    #[test]
    fn a_new_device_starts_exactly_in_place() {
        let packet = sound(1..11);
        for off_by in [DRIFT + 1, -3] {
            let mut tape = tape(samples(1000));
            tape.add_silence(samples(500)).unwrap();
            let at = samples(500) + off_by;
            tape.add_exactly_at(at, &packet).unwrap();
            assert_eq!(tape.written, at + 10);
            assert_eq!(heard(&mut tape, at + 5, at + 10), [6, 7, 8, 9, 10]);
        }
    }

    #[test]
    fn a_voice_on_one_side_is_put_in_both_ears() {
        let sound = |samples: &[(i16, i16)]| -> Vec<u8> {
            let bytes = |&(left, right): &(i16, i16)| [left.to_le_bytes(), right.to_le_bytes()];
            samples.iter().flat_map(bytes).flatten().collect()
        };
        let mut ears = BothEars::default();
        let mut put = |samples: &[(i16, i16)]| ears.put(&sound(samples)).into_owned();

        // Nothing changes while there is only noise, or if both sides are in use.
        assert_eq!(put(&[(20, 0), (-9, 3)]), sound(&[(20, 0), (-9, 3)]));
        let stereo = [(9000, -4000), (-700, 2000)];
        assert_eq!(put(&stereo), sound(&stereo));

        // The right side only has a little noise.
        let left = put(&[(9000, 5), (-8000, -3)]);
        assert_eq!(left, sound(&[(9000, 9000), (-8000, -8000)]));
        // It stays like that between two words.
        assert_eq!(put(&[(12, 9), (-7, 4)]), sound(&[(12, 12), (-7, -7)]));
        // The other way around, also with the loudest sound there is.
        let right = put(&[(0, i16::MIN), (2, 500)]);
        assert_eq!(right, sound(&[(i16::MIN, i16::MIN), (500, 500)]));

        assert_eq!(put(&stereo), sound(&stereo)); // both sides again
        assert_eq!(put(&[]), sound(&[]));
    }

    #[test]
    fn the_noise_of_windows_is_silence() {
        assert!(is_silent(&sound(-1..2)));
        assert!(is_silent(&[]));
        assert!(!is_silent(&sound(0..40)));
        assert!(!is_silent(&sound(-40..0)));
    }

    #[test]
    fn windows_can_choose_the_microphone() {
        assert_eq!(windows_choice("default"), Some(eConsole));
        assert_eq!(windows_choice("calls"), Some(eCommunications));
        assert_eq!(windows_choice("Microphone (USB Audio)"), None);
    }

    #[test]
    fn known_problems_have_their_own_message() {
        let message = |source: &Source, code| {
            SoundError::from(windows::core::Error::from_hresult(code))
                .explain(source)
                .to_string()
        };
        let microphone = Source::Microphone(DEFAULT_MICROPHONE.to_string());
        let pc = Source::Pc(Heard::Everything);
        let gone = ERROR_NOT_FOUND.to_hresult();
        assert_eq!(
            message(&pc, AUDCLNT_E_DEVICE_IN_USE),
            "another program is using this sound output"
        );
        assert_eq!(
            message(&microphone, AUDCLNT_E_DEVICE_IN_USE),
            "another program is using the microphone"
        );
        assert_eq!(message(&microphone, gone), "there is no microphone");
        assert!(message(&microphone, E_ACCESSDENIED).contains("Privacy & security"));
        // Anything else keeps the text from Windows.
        let other = windows::Win32::Media::Audio::AUDCLNT_E_DEVICE_INVALIDATED;
        assert!(message(&pc, other).starts_with("Windows did not give access"));
        assert!(message(&microphone, other).starts_with("the microphone doesn't work"));
    }

    #[test]
    fn moments_count_in_samples() {
        let start = Moment(5);
        let later = start.plus_seconds(1.5);
        assert_eq!(later.samples_since(start), 72_000);
        assert!((later.seconds_since(start) - 1.5).abs() < 1e-9);
    }
}
