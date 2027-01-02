//! Hermium: lightweight, open-source instant replay for Windows.
//!
//! When you run the app, Rust starts at the `main` function below.
//! While a game runs, Hermium records your screen in the background. Press the
//! hotkey (Alt+F8 unless you change it) to save the last 30 seconds as an MP4.
//! Everything is set in settings.json (see `settings.rs`).

// The installed Hermium runs without a terminal window. `cargo run` keeps the terminal, so you
// can read what Hermium prints while you work on it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ask_game; // the code in ask_game.rs
mod clip_grid; // the code in clip_grid.rs
mod clip_list; // the code in clip_list.rs
mod clip_name; // the code in clip_name.rs
mod clips; // the code in clips.rs
mod clips_window; // the code in clips_window.rs
mod close; // the code in close.rs
mod controller; // the code in controller.rs
mod day; // the code in day.rs
mod ding; // the code in ding.rs
mod disk; // the code in disk.rs
mod encoder; // the code in encoder.rs
mod ffmpeg; // the code in ffmpeg.rs
mod folder_picker; // the code in folder_picker.rs
mod games; // the code in games.rs
mod hotkey; // the code in hotkey.rs
mod hotkey_page; // the code in hotkey_page.rs
mod icons; // the code in icons.rs
mod instance; // the code in instance.rs
mod job; // the code in job.rs
mod log; // the code in log.rs
mod long_recording; // the code in long_recording.rs
mod memory; // the code in memory.rs
mod message_box; // the code in message_box.rs
mod mic_test; // the code in mic_test.rs
mod new_version; // the code in new_version.rs
mod parts; // the code in parts.rs
mod pc; // the code in pc.rs
mod per_game_card; // the code in per_game_card.rs
mod picture; // the code in picture.rs
mod pieces; // the code in pieces.rs
mod player; // the code in player.rs
mod playstation; // the code in playstation.rs
mod popup_window; // the code in popup_window.rs
mod recorders; // the code in recorders.rs
mod recycle_bin; // the code in recycle_bin.rs
mod registry; // the code in registry.rs
mod replay; // the code in replay.rs
mod screens; // the code in screens.rs
mod screenshot; // the code in screenshot.rs
mod settings; // the code in settings.rs
mod settings_window; // the code in settings_window.rs
mod shell; // the code in shell.rs
mod shrink; // the code in shrink.rs
mod sound; // the code in sound.rs
mod speaker; // the code in speaker.rs
mod startup; // the code in startup.rs
mod status; // the code in status.rs
mod style; // the code in style.rs
mod timeline; // the code in timeline.rs
mod tray; // the code in tray.rs
mod trim; // the code in trim.rs
mod trim_window; // the code in trim_window.rs
mod undo; // the code in undo.rs
mod wave; // the code in wave.rs
mod window; // the code in window.rs

use ask_game::UnknownWatch;
use encoder::Encoder;
use games::Game;
use hotkey::{Hotkey, HotkeyError};
use icons::Icon;
use long_recording::{LongError, LongRecording};
use popup_window::Ding;
use replay::{NewClip, ReplayError, StartTime};
use settings::{PcSound, Settings};
use shrink::Shrunk;
use sound::{Heard, Moment, Sound, Source};
use status::Status;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};
use tray::Tray;
use windows_sys::Win32::Foundation::{ERROR_SHARING_VIOLATION, HWND};
use windows_sys::Win32::System::Threading::BELOW_NORMAL_PRIORITY_CLASS;

fn main() -> ExitCode {
    show_crashes();
    // The tray menu starts Hermium a second time with this, just to show a window.
    let result = match std::env::args().nth(1).as_deref() {
        Some(SETTINGS_ARGUMENT) => settings_window::run(),
        Some(CLIPS_ARGUMENT) => clips_window::run(),
        Some(TRIM_ARGUMENT) => trim_window::run(),
        Some(SAVE_ARGUMENT) => save_long_recordings(),
        _ => run(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            log::problem(&message);
            message_box::show_error(&message);
            ExitCode::FAILURE
        }
    }
}

/// If Hermium itself has a bug and crashes, says so in a message box too.
fn show_crashes() {
    let print = std::panic::take_hook(); // what Rust normally does: print the crash
    std::panic::set_hook(Box::new(move |crash| {
        print(crash);
        log::problem(&format!("crash: {crash}"));
        message_box::show_error(&format!(
            "Something went wrong inside Hermium. Please start it again, and report this at \
             https://github.com/Novoah/Hermium/issues\n\n{crash}"
        ));
    }));
}

/// Everything a hotkey or the tray menu can ask for. Windows hands these numbers back to us.
const SAVE_CLIP: i32 = 1;
const TAKE_SCREENSHOT: i32 = 2;
/// Extra clip hotkey number `n` (counting from 0) does action `EXTRA_CLIP + n`.
const EXTRA_CLIP: i32 = 100;
const OPEN_CLIPS: i32 = 3;
const OPEN_SETTINGS: i32 = 4;
const QUIT: i32 = 5;
const SHRINK_CLIP: i32 = 7;
const TRIM_CLIP: i32 = 8;
const SHOW_CLIPS: i32 = 9;
const OPEN_LAST_CLIP: i32 = 10;
/// Only a hotkey, not in the menu.
const SWITCH_GAME: i32 = 11;
/// Starts and stops a long recording. Not in the menu either.
const LONG_RECORDING: i32 = 12;
/// Marks a moment in a long recording. Not in the menu either.
const BOOKMARK: i32 = 13;
/// Pauses the recording, or goes on with it. Not in the menu either.
const PAUSE: i32 = 14;
/// Copies the last clip for Discord, and shrinks it first if it is too big. Not in the menu either.
const COPY_CLIP: i32 = 15;
/// Opens the page with the new version. Only in the menu if there is one.
const GET_NEW_VERSION: i32 = 16;
/// Not in the menu: there is a new version to tell about.
const TELL_NEW_VERSION: i32 = 17;
/// Not in the menu: turns the microphone off, and on again.
const MICROPHONE: i32 = 18;
/// Not in the menu: settings.json changed.
const RELOAD: i32 = 6;

/// Starts Hermium as just the settings window.
const SETTINGS_ARGUMENT: &str = "--settings";
/// Starts Hermium as just the window with all clips.
const CLIPS_ARGUMENT: &str = "--clips";
/// Starts Hermium as just the window for trimming the last clip.
const TRIM_ARGUMENT: &str = "--trim";
/// Starts Hermium without a window, to save long recordings and quit.
const SAVE_ARGUMENT: &str = "--save-recordings";

/// What is recorded if it isn't a game.
const SCREEN: &str = "your screen";

/// How often to check whether a game started or stopped, or the settings changed.
const GAME_CHECK: Duration = Duration::from_secs(2);

/// How long the popup about a saved long recording needs.
const POPUP_TIME: Duration = Duration::from_secs(6);

/// File Explorer counts this way too.
const BYTES_PER_GB: u64 = 1024 * 1024 * 1024;

/// How long to wait before reading settings.json again if it looks half-written.
const HALF_WRITTEN: Duration = Duration::from_millis(300);

/// Does the real work. Any error is returned as a message for `main` to print.
fn run() -> Result<(), String> {
    // Only one Hermium records at a time. Checked first, before we touch its recording.
    if !instance::first() {
        return Err("Hermium is already running: look for its icon next to the clock.".to_string());
    }
    // 1. Read the settings (or create settings.json the first time).
    log::say(&format!(
        "Settings file: {}",
        Settings::file_path().display()
    ));
    let (settings, settings_changed, settings_window) = load_settings()?;
    log::say(&format!(
        "Hermium {} started with {settings:?}",
        env!("CARGO_PKG_VERSION")
    ));
    // Add Hermium to the programs that start with Windows, or take it out, to match
    // the `start_with_windows` setting. A problem here should not stop the recording.
    if let Err(error) = startup::sync(settings.start_with_windows) {
        log::problem(&error.to_string());
    }
    // If another program has the clip hotkey, keep going and say so once the popups work, so
    // it can be changed in the settings window. Save clip in the tray menu still works.
    let clip_key = claim(SAVE_CLIP, &settings.hotkey);

    // The popups and the tray icon are a bonus: without them, the hotkeys still work. The
    // popups come early, so they can show the problems below.
    popup_window::use_look(settings.look);
    ding::use_volume(settings.ding_volume);
    if let Err(error) = popup_window::start() {
        log::problem(&format!("warning: {error}."));
    }
    let tray = Tray::show()
        .inspect_err(|error| log::problem(&format!("warning: {error}.")))
        .ok();

    new_version::use_setting(settings.tell_new_version);
    new_version::watch();

    // 2. Record in the background.
    let buffer = replay::buffer_folder();
    let recorded = Arc::new(Mutex::new(None));
    let (updates, new_settings) = std::sync::mpsc::channel();
    let asked = Asked::default();
    std::thread::spawn({
        let (settings, buffer, recorded) = (settings.clone(), buffer.clone(), recorded.clone());
        let asked = asked.clone();
        move || {
            // Without the recording there is nothing to save, so if it fails, stop Hermium too.
            let error = record(
                settings.clone(),
                settings_changed,
                &new_settings,
                &buffer,
                &recorded,
                &asked,
            );
            log::problem(&error);
            tray::show_status(&Status::Stopped.text(settings.clip_seconds));
            popup(
                &settings,
                Icon::Warning,
                "Hermium stopped recording",
                Ding::Never,
            ); // easier to notice during a game
            message_box::show_error(&error);
            tray::send_to_main(QUIT); // also takes the tray icon away
        }
    });

    let mut app = App {
        settings,
        tray,
        buffer,
        recorded,
        updates,
        asked,
        clips_window: None,
        settings_window,
        trim_window: None,
        shrinking: None,
    };
    match clip_key {
        Ok(()) => log::say(&format!(
            "Press {} to save the last {} seconds. Press Ctrl+C to quit.",
            app.settings.hotkey, app.settings.clip_seconds
        )),
        Err(error) => app.warn(&format!(
            "The clip hotkey doesn't work: {error} in Settings. Until then, Save clip in the tray menu still works"
        )),
    }
    // Keep going without the clips folder too: it can be on a drive that isn't plugged in yet.
    // Saving a clip tries to make it again.
    if let Err(error) = create_folder(&app.settings.output_folder) {
        app.warn(&format!(
            "Clips can't be saved yet: {error}. Plug in the drive, or choose another folder in Settings"
        ));
    }
    // In the background, so a slow drive doesn't hold up the start.
    let folder = app.settings.output_folder.clone();
    std::thread::spawn(move || clips::remove_leftovers(&folder));
    // A crash or a power cut may have left a long recording that isn't saved yet.
    save_long_recordings_later();
    app.claim_screenshot_key();
    app.claim_bonus_keys();
    app.claim_extra_keys();
    log::say(&format!(
        "(A clip can only hold what was recorded since the recording started, so the full {} seconds are ready after {} seconds.)",
        app.settings.clip_seconds, app.settings.clip_seconds
    ));

    // 3. Wait for a hotkey or a choice from the tray menu, and do what it asks.
    hotkey::wait_for_presses(|action| app.handle(action));
    Ok(())
}

/// What was recorded, or `None` if nothing was recorded yet. It stays after a
/// game closes, because the last clip is still in the buffer until the next game.
/// Whoever uses the buffer holds the lock, so a save and a new recording never overlap.
type Recorded = Mutex<Option<Recording>>;

/// What is in the buffer.
struct Recording {
    /// The settings it was recorded with. They can be lower than yours without an NVIDIA card.
    settings: Settings,
    /// What made the video.
    encoder: Encoder,
    /// The folder for its clips inside the clips folder, or empty if we don't know the game.
    game_folder: String,
    /// The sounds that belong to it, unless they are turned off.
    sounds: Vec<Sound>,
    /// When the first picture was recorded. Needed to add the right sound.
    start: StartTime,
    /// Whether it still goes on.
    running: bool,
    /// The long recording that is running or was just ended, if any.
    long: Option<LongRecording>,
    /// Whether `record_session` had its turn already.
    session_started: bool,
    /// Whether you ended its long recording yourself. Then `record_session` doesn't start another one
    /// until the game closes, also if the recording has to start again.
    session_ended: bool,
}

/// What you asked the recording thread to do with a hotkey.
#[derive(Debug, Clone, Default)]
struct Asked {
    /// Record the game in front, without waiting. The thread turns this off again.
    switch: Arc<AtomicBool>,
    /// Don't record anything until this is off again.
    pause: Arc<AtomicBool>,
}

impl Asked {
    fn is_paused(&self) -> bool {
        self.pause.load(Ordering::Relaxed)
    }
}

/// Everything the main thread needs to do what the hotkeys and the menu ask for.
struct App {
    settings: Settings,
    tray: Option<Tray>,
    /// The folder with the recorded pieces.
    buffer: PathBuf,
    recorded: Arc<Recorded>,
    /// Sends new settings to the recording thread.
    updates: Sender<Settings>,
    asked: Asked,
    /// The window with all clips, while it is open.
    clips_window: Option<Child>,
    /// The settings window, while it is open.
    settings_window: Option<Child>,
    /// The window for trimming, while it is open.
    trim_window: Option<Child>,
    /// The thread that shrinks a clip, if one was started.
    shrinking: Option<JoinHandle<()>>,
}

impl App {
    /// Does what a hotkey or a menu choice asks for.
    fn handle(&mut self, action: i32) {
        match action {
            OPEN_CLIPS => self.open_clips_folder(),
            OPEN_SETTINGS => {
                show_window(&self.settings, &mut self.settings_window, SETTINGS_ARGUMENT);
            }
            SHOW_CLIPS => show_window(&self.settings, &mut self.clips_window, CLIPS_ARGUMENT),
            OPEN_LAST_CLIP => self.open_last_clip(),
            TRIM_CLIP => show_window(&self.settings, &mut self.trim_window, TRIM_ARGUMENT),
            SHRINK_CLIP => self.shrink_clip(false),
            COPY_CLIP => self.shrink_clip(true),
            RELOAD => self.reload(),
            QUIT => {
                if let Some(tray) = &self.tray {
                    tray.remove();
                }
                let windows = [
                    &mut self.clips_window,
                    &mut self.settings_window,
                    &mut self.trim_window,
                ];
                windows.into_iter().flatten().for_each(close::ask);
                if let Some(recording) = lock(&self.recorded).as_mut() {
                    end_long_recording(recording, "You quit Hermium");
                }
                save_long_recordings_later(); // also one that was still being ended
                log::say("Hermium quit.");
                std::process::exit(0);
            }
            TAKE_SCREENSHOT => self.report(self.take_screenshot()),
            SWITCH_GAME => self.asked.switch.store(true, Ordering::Relaxed),
            LONG_RECORDING => self.start_or_end_long_recording(),
            BOOKMARK => self.add_bookmark(),
            PAUSE => self.pause_or_go_on(),
            MICROPHONE => self.turn_microphone_off_or_on(),
            GET_NEW_VERSION => {
                if !shell::open(Path::new(new_version::PAGE)) {
                    self.warn(&format!("Could not open {}", new_version::PAGE));
                }
            }
            TELL_NEW_VERSION => self.tell_new_version(),
            _ => {
                // An extra hotkey saves its own length, the normal one the usual length or the
                // one for holding it.
                let extra = usize::try_from(action - EXTRA_CLIP).ok();
                let seconds = if action == SAVE_CLIP {
                    self.held_length()
                } else {
                    extra
                        .and_then(|n| self.settings.extra_hotkeys.get(n))
                        .map(|extra| extra.seconds)
                };
                let result = self.save_clip(seconds);
                let saved = result.is_ok();
                self.report(result);
                if saved {
                    self.make_room();
                }
            }
        }
    }

    /// The length for holding the clip hotkey, or `None` if it was tapped, if holding is turned
    /// off, or if this came from the tray menu (then the key isn't down).
    fn held_length(&self) -> Option<u32> {
        let seconds = self.settings.hold_seconds;
        let key = Hotkey::parse(&self.settings.hotkey).ok()?;
        (seconds > 0 && key.is_held()).then_some(seconds)
    }

    /// Returns the new file, and the icon and the text for the popup about it.
    fn take_screenshot(&self) -> Result<(PathBuf, Icon, String), String> {
        let folder = &self.settings.output_folder;
        create_folder(folder)?; // its drive may have been plugged in after Hermium started
        let name = format!("Screenshot {}", log::now_for_file_name());
        let output = replay::unique_path(folder, &name, "png");
        screenshot::take(&self.settings, &output).map_err(|e| e.to_string())?;
        Ok((output, Icon::Screenshot, "Screenshot saved".to_string()))
    }

    /// Returns the new file, and the icon and the text for the popup about it.
    /// `seconds` is the length of the clip, or `None` for the usual length.
    fn save_clip(&self, seconds: Option<u32>) -> Result<(PathBuf, Icon, String), String> {
        let recorded = lock(&self.recorded); // held until the clip is saved
        let paused = self.asked.is_paused();
        let Some(recording) = recorded.as_ref() else {
            let why = if paused {
                format!(
                    "Hermium is paused. Press {} to go on",
                    self.settings.pause_hotkey
                )
            } else {
                "no game has been recorded yet, so there is nothing to save".to_string()
            };
            return Err(why);
        };
        let folder = self.settings.output_folder.join(&recording.game_folder);
        create_folder(&folder)?;
        let game = game_in_name(&recording.game_folder);
        let name = self.settings.names().fill(game, &log::now_for_file_name());
        let output = replay::unique_path(&folder, &name, "mp4");
        let sounds = &recording.sounds;
        // Use the settings the buffer was recorded with. The current ones may be newer. Only the
        // volume can still be changed afterwards.
        let volume = self.settings.microphone_volume;
        let settings = self.settings.for_game(&recording.game_folder);
        let seconds = clip_length(seconds, &settings, &recording.settings);
        replay::save_clip(
            &self.buffer,
            &recording.settings,
            NewClip {
                seconds,
                game: &recording.game_folder,
                output: &output,
            },
            sounds,
            volume,
            &recording.start,
        )
        .map_err(|error| not_saved(&error))?;
        clip_list::add(
            &self.settings.output_folder,
            &output,
            &self.settings.names(),
        );
        // All in one popup, because a second one would replace the first before you see it.
        let problems: Vec<String> = sounds.iter().filter_map(Sound::problem).collect();
        let (icon, text) = if problems.is_empty() {
            (Icon::Clips, "Clip saved".to_string())
        } else {
            let problems = problems.join(", and ");
            let text = with_title(&format!(
                "Clip saved, but some sound is missing: {problems}"
            ));
            (Icon::Warning, text)
        };
        // Easy to forget. Without this, you would think it saved what you see now.
        let text = if paused {
            format!("{text}\nHermium is paused, so it is from before that")
        } else if sound::is_microphone_off() && !self.settings.microphone.is_empty() {
            format!("{text}\nYour microphone is off")
        } else {
            text
        };
        Ok((output, icon, text))
    }

    /// The hotkey for long recordings: the first press starts one, the next one ends it.
    fn start_or_end_long_recording(&self) {
        let mut recorded = lock(&self.recorded);
        let Some(recording) = recorded.as_mut().filter(|recording| recording.running) else {
            return self.warn("No long recording: no game is being recorded right now");
        };
        match &mut recording.long {
            Some(long) if long.running().is_some() => {
                long.end();
                recording.session_ended = true;
                log::say("The long recording ended. Saving it...");
                popup(
                    &self.settings,
                    Icon::LongRecording,
                    "Saving the recording...",
                    Ding::Never,
                );
            }
            // Its last piece is still being copied. That takes a second or two.
            Some(long) if long.is_busy() => {}
            _ => match start_long_recording(&self.settings, &self.buffer, recording) {
                Ok(long) => {
                    recording.long = Some(long);
                    recording.session_ended = false; // so you want it again
                    let key = &self.settings.record_hotkey;
                    log::say("A long recording started.");
                    let text = format!("Long recording started\nPress {key} to stop it");
                    popup(&self.settings, Icon::LongRecording, &text, Ding::Never);
                }
                Err(error) => self.warn(&format!("The long recording didn't start: {error}")),
            },
        }
    }

    /// The hotkey for pausing. What was recorded before can still be saved.
    fn pause_or_go_on(&self) {
        let paused = !self.asked.pause.fetch_xor(true, Ordering::Relaxed);
        // The recording thread waits for new settings, so this wakes it up. It only fails if that
        // thread is gone, and then Hermium stops anyway.
        let _ = self.updates.send(self.settings.clone());
        let (icon, text) = if paused {
            let key = &self.settings.pause_hotkey;
            let text = format!("Recording paused\nPress {key} to go on");
            (Icon::Pause, text)
        } else {
            (Icon::Clips, "Recording is on again".to_string())
        };
        log::say(&text.replace('\n', ". "));
        popup(&self.settings, icon, &text, Ding::Never);
    }

    /// The hotkey for the microphone. It only changes what Hermium records.
    fn turn_microphone_off_or_on(&self) {
        if self.settings.microphone.is_empty() {
            return self.warn("No microphone to turn on. Choose one in the settings, under Sound");
        }
        let on = sound::is_microphone_off(); // so now it goes on
        sound::turn_microphone(on);
        let _ = self.updates.send(self.settings.clone()); // so the tray icon says it right away
        let (icon, text) = if on {
            let text = "Microphone on\nYour voice is in your clips again".to_string();
            (Icon::Microphone, text)
        } else {
            let key = &self.settings.microphone_hotkey;
            let text = format!("Microphone off\nPress {key} to turn it on");
            (Icon::MicrophoneOff, text)
        };
        log::say(&text.replace('\n', ". "));
        popup(&self.settings, icon, &text, Ding::Never);
    }

    /// The hotkey for bookmarks.
    fn add_bookmark(&self) {
        let now = Moment::now();
        let recorded = lock(&self.recorded);
        let long = recorded.as_ref().and_then(|r| r.long.as_ref());
        let Some(long) = long.filter(|long| long.running().is_some()) else {
            return self.warn("No bookmark: no long recording is running");
        };
        long.bookmark(now);
        log::say("Bookmark added.");
        popup(
            &self.settings,
            Icon::Bookmark,
            "Bookmark added",
            Ding::Never,
        );
    }

    /// Says once that there is a new version. Not while you play: then it is asked again later.
    fn tell_new_version(&self) {
        let playing = |r: &Recording| r.running && !r.game_folder.is_empty();
        if lock(&self.recorded).as_ref().is_some_and(playing) {
            return;
        }
        if let Some(version) = new_version::to_get() {
            let text = format!("Hermium {version} is out\nClick the tray icon to get it");
            popup(&self.settings, Icon::Download, &text, Ding::Never);
            new_version::told();
        }
    }

    /// Deletes the oldest clips if there are more than the storage limit allows. On its own
    /// thread, so the next clip never has to wait for it.
    fn make_room(&self) {
        let limit = u64::from(self.settings.storage_limit_gb) * BYTES_PER_GB;
        if limit == 0 {
            return; // keep everything
        }
        let folder = self.settings.output_folder.clone();
        let names = self.settings.names();
        std::thread::spawn(move || clips::make_room(&folder, limit, &names));
    }

    /// Makes a small version of the newest clip. This takes a few seconds, so it runs on its
    /// own thread, and the hotkeys keep working. With `copy`, you can paste it in Discord after that.
    fn shrink_clip(&mut self, copy: bool) {
        if self
            .shrinking
            .as_ref()
            .is_some_and(|work| !work.is_finished())
        {
            log::say("Still shrinking the last clip.");
            return;
        }
        let settings = self.settings.clone();
        log::say("Shrinking the last clip...");
        if settings.show_popups {
            popup_window::show_until_next(
                settings.monitor,
                Icon::Shrink,
                "Shrinking the last clip...",
            );
        }
        self.shrinking = Some(std::thread::spawn(move || {
            let limit = settings.upload_limit_mb;
            let shrunk = if copy {
                shrink::newest_to_share(&settings.output_folder, limit)
            } else {
                shrink::newest_clip(&settings.output_folder, limit)
            };
            let (icon, text) = match shrunk {
                Ok(Shrunk::Made(file) | Shrunk::AlreadyFits(file)) if copy => {
                    let name = file_name(&file);
                    if shell::copy(&file) {
                        let text =
                            format!("Ready to share\n{name}\nCopied. Press Ctrl+V in Discord");
                        (Icon::Share, text)
                    } else {
                        let place = place(&file);
                        let text = format!("Not copied, please try again\n{name}\n{place}");
                        (Icon::Warning, text)
                    }
                }
                Ok(Shrunk::Made(file)) => {
                    let text = format!("Ready to share\n{}\n{}", file_name(&file), place(&file));
                    (Icon::Share, text)
                }
                Ok(Shrunk::AlreadyFits(file)) => {
                    let name = file_name(&file);
                    let text = format!("Already under {limit} MB\n{name}\n{}", place(&file));
                    (Icon::Share, text)
                }
                Err(error) => (Icon::Warning, with_title(&format!("Not shrunk: {error}"))),
            };
            log::say(&text.replacen('\n', ": ", 1)); // the title on the same line as the rest
            // With a ding, because you may be doing something else in the meantime.
            popup(&settings, icon, &text, Ding::Always);
        }));
    }

    /// Shows the clips folder in File Explorer. Makes it again if it was deleted.
    fn open_clips_folder(&self) {
        let folder = &self.settings.output_folder;
        if let Err(error) = create_folder(folder) {
            self.warn(&format!("Can't open the clips folder: {error}"));
        } else if !shell::open(folder) {
            self.warn(&format!("Could not open {}", folder.display()));
        }
    }

    /// Plays the newest clip in the video player Windows uses for it.
    fn open_last_clip(&self) {
        let Some(clip) = clips::newest(&self.settings.output_folder) else {
            log::say("There is no clip yet."); // also when popups are off
            popup(
                &self.settings,
                Icon::Warning,
                "There is no clip yet",
                Ding::Never,
            );
            return;
        };
        if shell::open(&clip) {
            log::say(&format!("Opened {}", clip.display()));
        } else {
            self.warn(&format!("Could not open {}", file_name(&clip)));
        }
    }

    /// Tells the person how saving went.
    fn report(&self, result: Result<(PathBuf, Icon, String), String>) {
        match result {
            Ok((output, icon, text)) => {
                log::say(&format!("Saved {}", output.display()));
                popup(&self.settings, icon, &text, saved_ding(&self.settings));
            }
            Err(error) => {
                log::problem(&error);
                popup(
                    &self.settings,
                    Icon::Warning,
                    &with_title(&format!("Not saved: {error}")),
                    Ding::ErrorWhenHidden,
                );
            }
        }
    }

    /// Reads settings.json again and starts using what changed.
    fn reload(&mut self) {
        // Another program may be halfway through writing the file, so give it one more chance.
        let mut loaded = Settings::load();
        if loaded.is_err() {
            std::thread::sleep(HALF_WRITTEN);
            loaded = Settings::load();
        }
        let mut new = match loaded {
            Ok(new) => new,
            Err(error) => return self.warn(&format!("The new settings are not used: {error}")),
        };
        if new.start_with_windows != self.settings.start_with_windows
            && let Err(error) = startup::sync(new.start_with_windows)
        {
            self.warn(&error.to_string());
        }
        popup_window::use_look(new.look);
        ding::use_volume(new.ding_volume);
        new_version::use_setting(new.tell_new_version);
        if let Err(error) = create_folder(&new.output_folder) {
            self.warn(&format!("Kept the old clips folder: {error}"));
            new.output_folder.clone_from(&self.settings.output_folder);
        }
        // Give all keys back and ask for them again, so they can also swap places. Also if they
        // didn't change: one that another program had before can be free now.
        self.release_extra_keys();
        hotkey::release(SAVE_CLIP);
        hotkey::release(TAKE_SCREENSHOT);
        hotkey::release(SWITCH_GAME);
        hotkey::release(LONG_RECORDING);
        hotkey::release(BOOKMARK);
        hotkey::release(PAUSE);
        hotkey::release(COPY_CLIP);
        hotkey::release(MICROPHONE);
        let mut clip_key = claim(SAVE_CLIP, &new.hotkey);
        if let Err(error) = &clip_key
            && new.hotkey != self.settings.hotkey
        {
            self.warn(&format!("Kept {}: {error}", self.settings.hotkey));
            new.hotkey.clone_from(&self.settings.hotkey);
            // Another program could have taken the old one in the meantime.
            clip_key = claim(SAVE_CLIP, &new.hotkey);
        }
        if let Err(error) = clip_key {
            self.warn(&format!("No clip hotkey works right now: {error}"));
        }
        self.settings = new;
        if self.settings.pause_hotkey.is_empty() {
            self.asked.pause.store(false, Ordering::Relaxed); // no key could do it anymore
        }
        if self.settings.microphone_hotkey.is_empty() || self.settings.microphone.is_empty() {
            sound::turn_microphone(true); // the same, and a microphone you choose later is on
        }
        self.claim_screenshot_key();
        self.claim_bonus_keys();
        self.claim_extra_keys();
        // This only fails if the recording thread is gone, and then Hermium stops anyway.
        let _ = self.updates.send(self.settings.clone());
        log::say(&format!("Using the new settings: {:?}", self.settings));
    }

    /// The screenshot key is a bonus: if another program already uses it, warn and keep
    /// going, so clips still work.
    fn claim_screenshot_key(&self) {
        let key = &self.settings.screenshot_hotkey;
        if key.is_empty() {
            return; // screenshots are turned off
        }
        match claim(TAKE_SCREENSHOT, key) {
            Ok(()) => log::say(&format!("Press {key} to save a screenshot.")),
            Err(error) => self.warn(&format!("Screenshots are off: {error}")),
        }
    }

    /// The keys for switching games, long recordings, bookmarks, pausing, copying and the microphone are
    /// a bonus too.
    fn claim_bonus_keys(&self) {
        let keys = [
            (
                SWITCH_GAME,
                &self.settings.switch_hotkey,
                "record the game in front",
            ),
            (
                LONG_RECORDING,
                &self.settings.record_hotkey,
                "start and stop a long recording",
            ),
            (
                BOOKMARK,
                &self.settings.bookmark_hotkey,
                "mark a moment in a long recording",
            ),
            (
                PAUSE,
                &self.settings.pause_hotkey,
                "pause the recording and go on with it",
            ),
            (
                COPY_CLIP,
                &self.settings.copy_hotkey,
                "copy the last clip for Discord",
            ),
            (
                MICROPHONE,
                &self.settings.microphone_hotkey,
                "turn the microphone off and on",
            ),
        ];
        // An empty one is turned off.
        for (action, key, what) in keys.into_iter().filter(|(_, key, _)| !key.is_empty()) {
            match claim(action, key) {
                Ok(()) => log::say(&format!("Press {key} to {what}.")),
                Err(error) => self.warn(&format!("{key} doesn't work: {error}")),
            }
        }
    }

    /// Extra clip hotkeys are a bonus too: one another program already uses is skipped.
    fn claim_extra_keys(&self) {
        for (action, extra) in (EXTRA_CLIP..).zip(&self.settings.extra_hotkeys) {
            let (key, seconds) = (&extra.hotkey, extra.seconds);
            match claim(action, key) {
                Ok(()) => log::say(&format!("Press {key} to save the last {seconds} seconds.")),
                Err(error) => self.warn(&format!("{key} doesn't work: {error}")),
            }
        }
    }

    fn release_extra_keys(&self) {
        for (action, _) in (EXTRA_CLIP..).zip(&self.settings.extra_hotkeys) {
            hotkey::release(action);
        }
    }

    fn warn(&self, text: &str) {
        warn(&self.settings, text);
    }
}

/// Writes a problem that Hermium can go on with in the log, and shows it if popups are on.
fn warn(settings: &Settings, text: &str) {
    log::problem(&format!("warning: {text}"));
    if settings.show_popups {
        popup_window::warn(settings.monitor, &with_title(text));
    }
}

/// Makes the part before the first colon the title of a popup: `Not saved: the drive is full` gets
/// `Not saved` as its title, and `The drive is full` under it.
fn with_title(text: &str) -> String {
    let Some((title, rest)) = text.split_once(": ") else {
        return text.to_string();
    };
    // Something like settings.json keeps its small letter.
    let is_word = |word: &str| word.chars().all(char::is_alphabetic);
    let mut letters = rest.chars();
    match letters.next() {
        Some(first) if rest.split(' ').next().is_some_and(is_word) => {
            format!("{title}\n{}{}", first.to_uppercase(), letters.as_str())
        }
        _ => format!("{title}\n{rest}"),
    }
}

/// Asks Windows for the hotkey written as `name`. `action` is what it should do.
fn claim(action: i32, name: &str) -> Result<(), HotkeyError> {
    Hotkey::parse(name)?.register(action, name)
}

/// Just the name of a file, without its folder.
fn file_name(file: &Path) -> String {
    file.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string()
}

/// Like `It is in C:\Videos\Hermium\VALORANT`.
fn place(file: &Path) -> String {
    let folder = file.parent().unwrap_or(file);
    format!("It is in {}", folder.display())
}

/// Why the recording stopped, if its disk is full.
const RECORDING_DISK_FULL: &str = "the disk with the recording is full";

/// Why a clip could not be saved, in words.
fn not_saved(error: &ReplayError) -> String {
    match error {
        ReplayError::SaveFailed(status) if ffmpeg::disk_was_full(*status) => {
            "the disk with your clips is full. Make some room and try again".to_string()
        }
        ReplayError::SaveFailed(status) if ffmpeg::was_not_allowed(*status) => {
            ffmpeg::CLIPS_FOLDER_NOT_ALLOWED.to_string()
        }
        _ => error.to_string(),
    }
}

/// Makes `folder` if it isn't there yet.
fn create_folder(folder: &Path) -> Result<(), String> {
    std::fs::create_dir_all(folder)
        // For a whole drive like `E:\` or a network folder, the line above also says it went well
        // if it isn't there. Looking at it tells the truth.
        .and_then(|()| std::fs::metadata(folder))
        .map(|_| ())
        .map_err(|e| format!("could not create {}: {e}", folder.display()))
}

/// Waits until nobody else holds the lock, then takes it. It is given back by itself when
/// the result goes out of use.
fn lock(recorded: &Recorded) -> MutexGuard<'_, Option<Recording>> {
    // "Poisoned" means another thread crashed while holding the lock. The value is only ever
    // replaced as a whole, so it is still fine to use.
    recorded.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts to keep everything that `recording` records from now on.
fn start_long_recording(
    settings: &Settings,
    buffer: &Path,
    recording: &Recording,
) -> Result<LongRecording, LongError> {
    let game = game_in_name(&recording.game_folder);
    let clip = settings.names().fill(game, &log::now_for_file_name());
    let source = long_recording::Source {
        buffer,
        recorded: &recording.settings,
        sounds: &recording.sounds,
        start: &recording.start,
        game_folder: &recording.game_folder,
        name: long_recording::name(&clip),
    };
    let current = settings.clone();
    LongRecording::start(source, settings, move |result| {
        if let Err(error) = result {
            let text = format!("The long recording stopped: {error}. Saving what is there");
            warn(&current, &text);
        }
        save_long_recordings_later();
    })
}

/// With `record_session`, starts a long recording as soon as the first picture of a game is there. It
/// does that once for every game, so you can still end it yourself. Does nothing while a clip is being
/// saved: there is always a next time.
fn keep_session(settings: &Settings, buffer: &Path, recorded: &Recorded) {
    if !settings.record_session {
        return;
    }
    let Ok(mut recorded) = recorded.try_lock() else {
        return;
    };
    let Some(recording) = recorded.as_mut().filter(|recording| {
        let is_game = !recording.game_folder.is_empty();
        is_game && recording.running && !recording.session_started
    }) else {
        return;
    };
    if recording.start.get(buffer).is_none() {
        return; // no picture yet
    }
    recording.session_started = true;
    if recording.long.is_some() {
        return; // you were faster
    }
    match start_long_recording(settings, buffer, recording) {
        Ok(long) => {
            recording.long = Some(long);
            log::say("Recording the whole session.");
        }
        Err(error) => warn(
            settings,
            &format!("The session is not recorded: {error}. Clips still work"),
        ),
    }
}

/// After the game closed, `record_session` may record it again the next time. While Hermium is paused, the
/// game can still be open.
fn forget_ended_session(recorded: &Recorded, asked: &Asked) {
    if asked.is_paused() {
        return;
    }
    if let Some(recording) = lock(recorded).as_mut() {
        recording.session_ended = false;
    }
}

/// Ends the long recording if there is one, and waits until it doesn't need the buffer anymore. `why`
/// is what to tell the person. Starting to record again empties the buffer, so call this before.
fn end_long_recording(recording: &mut Recording, why: &str) {
    let Some(ending) = recording.long.take() else {
        return;
    };
    if ending.running().is_some() {
        let text = format!("{why}, so the long recording ended. Saving it...");
        log::say(&text);
        popup(&ending.settings, Icon::LongRecording, &text, Ding::Never);
    }
    ending.end_and_wait();
}

/// Starts Hermium a second time to save the long recordings that ended, if there are any. It doesn't
/// stop when this one does.
fn save_long_recordings_later() {
    let is_there = std::fs::read_dir(long_recording::folder())
        .is_ok_and(|mut recordings| recordings.next().is_some());
    if is_there {
        let started = std::env::current_exe().and_then(|exe| {
            Command::new(exe)
                .arg(SAVE_ARGUMENT)
                .creation_flags(BELOW_NORMAL_PRIORITY_CLASS) // your game goes first
                .spawn()
        });
        if let Err(error) = started {
            log::problem(&format!("could not save the long recording: {error}"));
        }
    }
}

/// What the second Hermium does: saves the long recordings, and says so.
fn save_long_recordings() -> Result<(), String> {
    let settings = Settings::load().map_err(|error| error.to_string())?;
    popup_window::use_look(settings.look);
    ding::use_volume(settings.ding_volume);
    if let Err(error) = popup_window::start() {
        log::problem(&format!("warning: {error}."));
    }
    let mut said = false;
    long_recording::save_all(
        &long_recording::folder(),
        &settings.output_folder,
        |saved| {
            match saved {
                Ok((output, length)) => {
                    log::say(&format!("Saved {}", output.display()));
                    let length = long_recording::in_words(length);
                    let text = format!("Recording saved: {length}");
                    popup(&settings, Icon::LongRecording, &text, saved_ding(&settings));
                }
                Err(LongError::NothingRecorded) => {
                    warn(
                        &settings,
                        "The long recording is empty, so there is nothing to save",
                    );
                }
                Err(error) => {
                    let text = format!(
                        "The long recording isn't saved yet: {error}. Hermium tries it again when it starts"
                    );
                    warn(&settings, &text);
                }
            }
            said = true;
        },
    );
    if said {
        std::thread::sleep(POPUP_TIME); // the popup goes away with this Hermium
    }
    Ok(())
}

/// How long a clip is: `asked` for an extra hotkey, or the usual length in `settings` (the
/// current ones). At most what the buffer holds, which was started with `recorded`, maybe before
/// this length was chosen.
fn clip_length(asked: Option<u32>, settings: &Settings, recorded: &Settings) -> u32 {
    asked
        .unwrap_or(settings.clip_seconds)
        .min(recorded.longest_clip())
}

/// The sound for "saved": only where the popup can't be seen, and only if it is on.
fn saved_ding(settings: &Settings) -> Ding {
    if settings.clip_sound {
        Ding::WhenHidden
    } else {
        Ding::Never
    }
}

/// Shows `text` as a small popup, if popups are on in the settings.
fn popup(settings: &Settings, icon: Icon, text: &str, ding: Ding) {
    if settings.show_popups {
        popup_window::show(settings.monitor, icon, text, ding);
    }
}

/// Reads the settings. If the file is damaged, opens the settings window, which says what is wrong
/// and can repair it, and waits until it is saved. Also returns that window, if it is open.
fn load_settings() -> Result<(Settings, Option<SystemTime>, Option<Child>), String> {
    let mut window = None;
    loop {
        // Asked before reading, so a change while Hermium is still starting isn't missed. The first
        // time there is no file yet, because reading the settings makes it.
        let changed = settings_changed_at();
        let error = match Settings::load() {
            Ok(settings) => return Ok((settings, changed.or_else(settings_changed_at), window)),
            Err(error) => error,
        };
        if window.is_none() {
            log::problem(&error.to_string());
            open_window(&mut window, SETTINGS_ARGUMENT);
        }
        // Closed without saving, or it didn't open at all.
        if !matches!(window.as_mut().map(Child::try_wait), Some(Ok(None))) {
            let file = Settings::file_path();
            return Err(format!(
                "{error}.\n\nThe settings are in {}",
                file.display()
            ));
        }
        std::thread::sleep(HALF_WRITTEN);
    }
}

/// Opens one of our windows. If it is already open, it comes to the front instead.
fn show_window(settings: &Settings, window: &mut Option<Child>, argument: &str) {
    if let Some(open) = window
        && matches!(open.try_wait(), Ok(None))
    {
        if !close::bring_to_front(open) {
            let text = "This window is still busy. Try again in a moment";
            popup(settings, Icon::Warning, text, Ding::Never);
        }
        return;
    }
    open_window(window, argument);
}

/// Opens one of our windows.
fn open_window(window: &mut Option<Child>, argument: &str) {
    let started = std::env::current_exe().and_then(|exe| Command::new(exe).arg(argument).spawn());
    match started {
        Ok(child) => *window = Some(child),
        Err(error) => log::problem(&format!("could not open the window: {error}")),
    }
}

/// Keeps the replay buffer recording while a game runs, or all the time if game detection is
/// off. Switches to newer settings as they come in through `new_settings`. `last_change` is when
/// settings.json was last changed before `yours` were read.
/// Only returns if something goes wrong, with the reason.
fn record(
    mut yours: Settings,
    mut last_change: Option<SystemTime>,
    new_settings: &Receiver<Settings>,
    buffer: &Path,
    recorded: &Recorded,
    asked: &Asked,
) -> String {
    let mut games = match game_list(&yours) {
        Ok(games) => games,
        Err(error) => return error,
    };
    let mut settings = yours.clone(); // yours, with what is different for the game being recorded
    let mut ffmpeg: Option<Child> = None;
    let mut started = Instant::now(); // when FFmpeg was last started
    let mut crashes = Crashes::default();
    let mut warned = false; // so a problem is reported once, not every 2 seconds
    let mut watches = Watches::new();
    let mut picture = PictureWatch::default();
    let mut game_place = ScreenWatch::default();
    let mut playing = String::new(); // the game that is being recorded, or "your screen"
    let mut what = String::new(); // the same, with the name of the screen
    say_if_waiting(&yours);
    loop {
        let known = games.as_deref();
        let mut restarting = crashes.must_wait(ffmpeg.is_some() || screens::connected());
        // FFmpeg should only stop when we stop it. If it stops by itself, try again at the next
        // check. Until then, what was recorded can still be saved.
        if let Some(child) = &mut ffmpeg
            && let Ok(Some(status)) = child.try_wait()
        {
            stop(&mut ffmpeg, recorded, "The recording stopped by itself");
            let problem = why_stopped(status);
            if let Err(error) = after_crash(&settings, &problem, &mut crashes, started.elapsed()) {
                return error;
            }
            restarting = true;
        }

        match target(known, &playing, &mut watches, asked, &settings) {
            Ok(Some(target)) if ffmpeg.is_none() && !restarting => {
                picture = PictureWatch::started(&settings);
                playing = target.to_string();
                settings = yours.for_game(target);
                what = with_screen(target, &settings);
                started = Instant::now();
                match start(&settings, target, known, buffer, recorded, &mut crashes) {
                    Ok(child) => {
                        ffmpeg = Some(child);
                        picture.progress = lock(recorded).as_ref().map(|r| r.start.clone());
                    }
                    Err(error) => {
                        if let Err(error) = after_failed_start(&settings, error, &mut crashes) {
                            return error;
                        }
                        restarting = true;
                    }
                }
            }
            Ok(None) => {
                crashes.start_over(); // also if it closed before starting again
                forget_ended_session(recorded, asked);
                if ffmpeg.is_some() {
                    stop_for_now(&mut ffmpeg, recorded, &settings, &playing, asked);
                    game_place = ScreenWatch::default(); // the next time it may be elsewhere
                }
            }
            // You play another game now, or game detection was turned on or off. Start again, so the
            // next clips get the right name.
            Ok(Some(target)) if ffmpeg.is_some() && target != playing => {
                say_other_game(target, &playing);
                stop(&mut ffmpeg, recorded, "Hermium records something else now");
                playing = target.to_string();
                restarting = true;
            }
            // Change nothing and ask again later, but say so the first time.
            Err(error) if !warned => {
                say_cant_see_programs(&settings, &error);
                warned = true;
            }
            // Already doing the right thing, or already told about the problem.
            Ok(Some(_)) | Err(_) => {}
        }

        if ffmpeg.is_some()
            && let Some(why) = picture.why_start_again(&settings)
        {
            stop(&mut ffmpeg, recorded, &why);
            log::say(&format!("{why}, so the recording starts again."));
            restarting = true;
        }

        keep_session(&settings, buffer, recorded);
        game_place.watch(ffmpeg.is_some(), known, &playing, &settings);

        update_status(&settings, buffer, recorded, |start, long| {
            if ffmpeg.is_some() {
                Status::recording(&what, start, long)
            } else if restarting {
                Status::Restarting
            } else {
                Status::waiting(start, asked.is_paused())
            }
        });

        say_if_settings_changed(&mut last_change);
        if let Some(new) = wait_for_change(new_settings, &yours) {
            games = match game_list(&new) {
                Ok(games) => games,
                Err(error) => return error,
            };
            let new_here = new.for_game(&playing);
            if recorded_differently(&settings, &new_here) {
                stop(&mut ffmpeg, recorded, "The settings changed");
            }
            (settings, yours) = (new_here, new);
        }
    }
}

/// Waits until the next check, or until settings come in that are different from `yours`. Pausing sends the
/// same ones again, to end the waiting. Then there is nothing new to use, or to warn about.
fn wait_for_change(new_settings: &Receiver<Settings>, yours: &Settings) -> Option<Settings> {
    let new = new_settings.recv_timeout(GAME_CHECK).ok();
    new.filter(|new| new != yours)
}

/// Writes in the log that nothing is recorded until a game starts, if that is what you chose.
fn say_if_waiting(settings: &Settings) {
    if settings.game_detection && !settings.desktop_mode {
        log::say("Waiting for a game to start...");
    }
}

/// Tells the person if `per_game` has a game that isn't in the list, because of a typo for
/// example. Its settings would never be used.
fn say_unknown_games(settings: &Settings, games: &[Game]) {
    for own in &settings.per_game {
        if !games.iter().any(|game| own.is_for(&game.name)) {
            let text = format!(
                "Check the games in your settings: Hermium doesn't know {}, so its own length and \
                 quality are not used",
                own.game
            );
            warn(settings, &text);
        }
    }
}

/// Changes what the tray icon says. `status` gets the time of the first picture, if there is
/// something to save, and how long a long recording runs. Does nothing while a clip is being saved:
/// there is always a next time.
fn update_status<'a>(
    settings: &Settings,
    buffer: &Path,
    recorded: &Recorded,
    status: impl FnOnce(Option<Moment>, Option<Duration>) -> Status<'a>,
) {
    if let Ok(recorded) = recorded.try_lock() {
        let start = recorded.as_ref().and_then(|r| r.start.get(buffer));
        let long = recorded.as_ref().and_then(|r| r.long.as_ref()?.running());
        let mut text = status(start, long).text(settings.clip_seconds);
        if sound::is_microphone_off() && !settings.microphone.is_empty() {
            text = status::with_microphone_off(&text);
        }
        tray::show_status(&text);
    }
}

fn say_other_game(target: &str, playing: &str) {
    log::say(&format!(
        "Now it is {target} instead of {playing}, so the recording starts again."
    ));
}

/// Ends the recording without starting another one, and writes in the log why. The last seconds of a closed
/// game can still be saved.
fn stop_for_now(
    ffmpeg: &mut Option<Child>,
    recorded: &Recorded,
    settings: &Settings,
    playing: &str,
    asked: &Asked,
) {
    if asked.is_paused() {
        return stop(ffmpeg, recorded, "You paused Hermium"); // the log says so already
    }
    if playing == SCREEN {
        // No game closed: you turned off recording the screen.
        stop(ffmpeg, recorded, "Your screen isn't recorded anymore");
        return log::say("Waiting for a game to start...");
    }
    stop(ffmpeg, recorded, "The game closed");
    log::say(&format!(
        "The game closed. You can still press {} to save its last {} seconds, until the next game starts.",
        settings.hotkey, settings.clip_seconds
    ));
}

/// Tells the person that Hermium can't look for games right now.
fn say_cant_see_programs(settings: &Settings, error: &std::io::Error) {
    log::problem(&format!(
        "warning: could not see which programs are running ({error}). Trying again."
    ));
    let text = "Can't see which programs are running. Trying again.";
    popup(settings, Icon::Warning, text, Ding::Never);
}

/// Whether the recording has to start over to use the `new` settings.
fn recorded_differently(old: &Settings, new: &Settings) -> bool {
    let video = |settings: &Settings| {
        let screen = screens::size(settings.monitor);
        replay::buffer_args(settings, Encoder::Nvidia, screen, settings.video().fps)
    };
    video(old) != video(new)
        || sources(old, None) != sources(new, None)
        || old.pc_sound != new.pc_sound
}

/// Tells the person that the recording stopped after `lasted`, because of `problem`. It starts
/// again soon, or this returns the reason to give up.
fn after_crash(
    settings: &Settings,
    problem: &str,
    crashes: &mut Crashes,
    lasted: Duration,
) -> Result<(), String> {
    log::problem(&format!("{problem}."));
    let (popup, advice) = after_stopping(problem);
    match crashes.next(lasted) {
        Next::Soon => warn(settings, popup),
        Next::Later if crashes.count == RETRIES + 1 => warn(
            settings,
            "The recording keeps stopping. Trying again every 30 seconds",
        ),
        Next::Later => {} // already said so
        Next::GiveUp => {
            return Err(format!(
                "the recording keeps stopping: {problem}.\n{advice}"
            ));
        }
    }
    Ok(())
}

/// Why FFmpeg stopped recording by itself, in words.
fn why_stopped(status: ExitStatus) -> String {
    if ffmpeg::disk_was_full(status) {
        RECORDING_DISK_FULL.to_string()
    } else {
        format!("FFmpeg stopped by itself ({status})")
    }
}

/// What to say if the recording stopped because of `problem`: the popup when it starts again, and
/// the advice when Hermium gives up.
fn after_stopping(problem: &str) -> (&'static str, &'static str) {
    if problem == RECORDING_DISK_FULL {
        (
            "The disk with the recording is full. Starting it again. Make some room if this comes back",
            "Make some room, then start Hermium again",
        )
    } else {
        (
            "The recording stopped. Starting it again",
            "Please report it at https://github.com/Novoah/Hermium/issues",
        )
    }
}

/// Why the recording couldn't start.
#[derive(Debug, PartialEq, Eq)]
enum NotStarted {
    /// Another program has a piece of the last recording open, so Hermium can't make room for the
    /// new one yet.
    Busy,
    Failed(String),
}

impl NotStarted {
    /// Sorts what went wrong while starting FFmpeg.
    fn from_replay(error: &ReplayError) -> NotStarted {
        match error {
            ReplayError::Io { source, .. }
                if source.raw_os_error() == Some(ERROR_SHARING_VIOLATION.cast_signed()) =>
            {
                NotStarted::Busy
            }
            _ => NotStarted::Failed(error.to_string()),
        }
    }
}

/// The recording couldn't start. If another program is in the way, try again until it is gone.
/// Right after a crash, the graphics card may just need a moment longer, so that counts as one more
/// crash. Otherwise this returns the `error`.
fn after_failed_start(
    settings: &Settings,
    error: NotStarted,
    crashes: &mut Crashes,
) -> Result<(), String> {
    let error = match error {
        NotStarted::Failed(error) => error,
        NotStarted::Busy => {
            if crashes.busy_again() {
                let text = "Not recording yet: another program has Hermium's last recording open. \
                            Close it, and Hermium starts by itself";
                warn(settings, text);
            }
            return Ok(());
        }
    };
    if !crashes.any() {
        return Err(error);
    }
    after_crash(settings, &error, crashes, Duration::ZERO)
}

/// How many times in a row to start the recording again right after it stopped by itself.
const RETRIES: u32 = 3;

/// How long to wait between tries after that.
const LONG_WAIT: Duration = Duration::from_secs(30);

/// How long to wait if another program is in the way.
const BUSY_WAIT: Duration = Duration::from_secs(5);

/// A recording that lasted this long was fine, so the next crash is the first one again.
const FINE_AFTER: Duration = Duration::from_secs(60);

/// A recording that lasted this long really worked. One that can't work stops much sooner.
const WORKED_AFTER: Duration = Duration::from_secs(5);

/// What to do after the recording stopped by itself.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// Start it again at the next check.
    Soon,
    /// Start it again after `LONG_WAIT`.
    Later,
    /// It never worked, so trying again won't help.
    GiveUp,
}

/// Counts how many times in a row the recording stopped by itself.
#[derive(Debug, Default)]
struct Crashes {
    count: u32,
    /// Whether a recording worked since Hermium started. Then it can work again, for example once
    /// the screen is back on.
    worked: bool,
    /// When to try again, if that isn't at the next check.
    wait_until: Option<Instant>,
    /// Whether no screen was connected at the last check.
    no_screen: bool,
    /// Whether it couldn't start the last time because of another program, see `NotStarted::Busy`.
    busy: bool,
}

impl Crashes {
    /// Whether to wait before starting the recording: it is too early to try again, or there is no
    /// `screen` to record. Trying without one would only count as more crashes.
    fn must_wait(&mut self, screen: bool) -> bool {
        if !screen && !self.no_screen {
            log::say("No screen is on. Hermium records again when one is back.");
        }
        self.no_screen = !screen;
        self.no_screen || self.waiting()
    }

    /// The recording stopped by itself after `lasted`. Returns what to do now.
    fn next(&mut self, lasted: Duration) -> Next {
        if lasted >= FINE_AFTER {
            self.start_over();
        }
        self.worked |= lasted >= WORKED_AFTER;
        self.count += 1;
        if self.count <= RETRIES {
            Next::Soon
        } else if self.worked {
            self.wait_until = Some(Instant::now() + LONG_WAIT);
            Next::Later
        } else {
            Next::GiveUp
        }
    }

    /// Another program is in the way. That isn't a crash, so Hermium never gives up. Returns whether
    /// this is the first time in a row.
    fn busy_again(&mut self) -> bool {
        self.wait_until = Some(Instant::now() + BUSY_WAIT);
        !std::mem::replace(&mut self.busy, true)
    }

    /// The next crash is the first one again.
    fn start_over(&mut self) {
        self.count = 0;
        self.busy = false;
        self.wait_until = None;
    }

    /// Whether it is too early to try again.
    fn waiting(&self) -> bool {
        self.wait_until.is_some_and(|until| Instant::now() < until)
    }

    /// Whether the recording stopped by itself since the last time all was fine.
    fn any(&self) -> bool {
        self.count > 0
    }

    /// Whether to wait for the encoder the recording had `before`, instead of using the `found`
    /// one. After a crash, an NVIDIA card may need a few seconds, and until the next start the
    /// processor would make smaller videos. Only the last try takes whatever works.
    fn wait_for_nvidia(&self, before: Option<Encoder>, found: Encoder) -> bool {
        self.any()
            && self.count < RETRIES
            && before == Some(Encoder::Nvidia)
            && found == Encoder::Processor
    }
}

/// Notices when the recorded picture would be wrong, so the recording has to start again.
#[derive(Debug, Default)]
struct PictureWatch {
    size: SizeWatch,
    still: StillWatch,
    /// How far FFmpeg is. This is its own handle, because while a clip is being saved, the recording is
    /// locked. That save may be waiting for FFmpeg to fill up a long still time, and starting again ends
    /// that wait.
    progress: Option<StartTime>,
}

impl PictureWatch {
    /// For a recording that starts now.
    fn started(settings: &Settings) -> PictureWatch {
        PictureWatch {
            size: SizeWatch::started(screens::size_now(settings.monitor)),
            still: StillWatch::default(),
            progress: None,
        }
    }

    /// The reason to start again, or `None` if all is well.
    fn why_start_again(&mut self, settings: &Settings) -> Option<String> {
        // A game changed the screen's resolution or shape. The picture was worked out for the old
        // size and would look stretched.
        if let Some((width, height)) = self.size.check(screens::size_now(settings.monitor)) {
            return Some(format!("The screen is {width} x {height} now"));
        }
        let progress = self.progress.as_ref().and_then(StartTime::made_and_missing);
        let filling = self.still.check(progress, settings.longest_clip());
        filling.then(|| "Something moves again after a long still time".to_string())
    }
}

/// How many checks in a row (2 seconds apart) a new screen size must stay before the recording
/// starts again: about 10 seconds. Games change the size for a moment while they load, when
/// they close and when you alt-tab, and starting again would empty the buffer each time.
const SIZE_CHECKS: u32 = 5;

/// Watches the size of the recorded screen.
#[derive(Debug, Default)]
struct SizeWatch {
    /// The size when the recording started.
    recorded: Option<(u32, u32)>,
    /// A new size, and at how many checks in a row it was there.
    new: Option<((u32, u32), u32)>,
}

impl SizeWatch {
    fn started(size: Option<(u32, u32)>) -> SizeWatch {
        SizeWatch {
            recorded: size,
            new: None,
        }
    }

    /// The screen's new size, once it has been there for `SIZE_CHECKS` checks in a row.
    fn check(&mut self, now: Option<(u32, u32)>) -> Option<(u32, u32)> {
        let (Some(recorded), Some(now)) = (self.recorded, now) else {
            return None; // Windows didn't say
        };
        if now == recorded {
            self.new = None; // back to the old size, so nothing to do
            return None;
        }
        let checks = match self.new {
            Some((size, checks)) if size == now => checks + 1,
            _ => 1,
        };
        self.new = Some((now, checks));
        (checks >= SIZE_CHECKS).then_some(now)
    }
}

/// A shorter still time than this is no problem: FFmpeg needs less than 20 seconds for it, and saving
/// a clip waits for that.
const LONG_STILL: Duration = Duration::from_secs(120);

/// Notices when something moves again after a long still time, or after the PC slept.
///
/// Windows sends no pictures while nothing moves. At the next one, FFmpeg first makes copies of the
/// last picture for all that time, and clips have no new pictures until it is done. After an hour
/// that takes many minutes, so it is better to start the recording again.
#[derive(Debug, Default)]
struct StillWatch {
    /// How much video there was at the last check.
    made: Duration,
}

impl StillWatch {
    /// Whether FFmpeg is filling up a long still time right now. `now` is how much video there is, and
    /// how much is missing. `longest_clip` is in seconds.
    ///
    /// If the still time was shorter than the longest clip, something from before it could still be
    /// saved, so then the recording goes on.
    fn check(&mut self, now: Option<(Duration, Duration)>, longest_clip: u32) -> bool {
        let (made, missing) = now.unwrap_or_default();
        let more = made > self.made;
        self.made = made;
        more && missing > LONG_STILL.max(Duration::from_secs(longest_clip.into()))
    }
}

/// How many checks in a row the game's window must be on the same screen before Hermium decides
/// where it is: about 6 seconds. Games often show a launcher or a loading window somewhere else
/// first.
const SCREEN_CHECKS: u32 = 3;

/// Notices once per game if it is on another screen than the recorded one.
#[derive(Default)]
struct ScreenWatch {
    /// The game it is about. Another game is checked again, and so is the same one after it was
    /// closed. After a crash it is not, so it warns once.
    game: String,
    /// The screen the game's window was on, and at how many checks in a row.
    seen: Option<(u32, u32)>,
    /// Whether it is decided for this game: it was on the recorded screen, or Hermium said where
    /// it is. Then it isn't checked anymore, so a game moved later isn't noticed.
    done: bool,
}

impl ScreenWatch {
    /// While `playing` is recorded, checks which screen its window is on, and warns once if that
    /// isn't the recorded one. It is only a warning: the settings stay as they are, and the
    /// recording goes on.
    fn watch(
        &mut self,
        recording: bool,
        games: Option<&[Game]>,
        playing: &str,
        settings: &Settings,
    ) {
        self.about(playing);
        if !recording || self.done {
            return;
        }
        let recorded = screens::number_of(screens::monitor(settings.monitor));
        if let Some((game, recorded)) = self.check(game_screen(games, playing), recorded) {
            let text = on_other_screen(playing, game, recorded);
            log::problem(&format!("warning: {text}"));
            if settings.show_popups {
                popup_window::warn(game, &text); // on the game's screen, where the person looks
            }
        }
    }

    /// Starts over if `playing` is another game than the one watched so far.
    fn about(&mut self, playing: &str) {
        if self.game != playing {
            *self = ScreenWatch {
                game: playing.to_string(),
                ..ScreenWatch::default()
            };
        }
    }

    /// `game` is the screen the game's window is on now, and `recorded` the recorded one. Returns
    /// both once, when the game has been on another screen for `SCREEN_CHECKS` checks in a row.
    fn check(&mut self, game: Option<u32>, recorded: Option<u32>) -> Option<(u32, u32)> {
        let (false, Some(game), Some(recorded)) = (self.done, game, recorded) else {
            return None; // decided already, or Windows didn't say
        };
        let checks = match self.seen {
            Some((screen, checks)) if screen == game => checks + 1,
            _ => 1,
        };
        self.seen = Some((game, checks));
        self.done = checks >= SCREEN_CHECKS;
        (self.done && game != recorded).then_some((game, recorded))
    }
}

/// Everything that notices something about the games while Hermium runs.
struct Watches {
    front: FrontWatch,
    hidden: HiddenWatch,
    unknown: UnknownWatch,
}

impl Watches {
    fn new() -> Watches {
        Watches {
            front: FrontWatch::default(),
            hidden: HiddenWatch::default(),
            unknown: UnknownWatch::new(),
        }
    }
}

/// How many checks in a row another game must be in front before Hermium switches to it: about 20
/// seconds. Starting again empties the buffer, so a short look at another game must not do it.
const FRONT_CHECKS: u32 = 10;

/// Notices when you play another game than the one that is recorded.
#[derive(Debug, Default)]
struct FrontWatch {
    /// The other game, and at how many checks in a row it was in front.
    game: String,
    checks: u32,
}

impl FrontWatch {
    /// `front` is the game in front now, if any. Returns it once it is another one than `playing` for
    /// `FRONT_CHECKS` checks in a row, or right away if you `asked`.
    fn check<'a>(&mut self, front: Option<&'a str>, playing: &str, asked: bool) -> Option<&'a str> {
        let game = front.unwrap_or(playing);
        if self.game != game {
            self.game = game.to_string();
            self.checks = 0;
        }
        self.checks += 1;
        front.filter(|&game| game != playing && (asked || self.checks >= FRONT_CHECKS))
    }
}

/// How many checks in a row a game that needs a window may have none: about 6 seconds. Some games
/// close their window for a moment and open a new one, and starting again empties the buffer.
const HIDDEN_CHECKS: u32 = 3;

/// Notices when a game is closed but keeps running in the background, like Roblox.
#[derive(Debug, Default)]
struct HiddenWatch {
    /// At how many checks in a row the recorded game had no window.
    checks: u32,
}

impl HiddenWatch {
    /// Takes the games out of the `running` programs that need a window and have none. The one that
    /// is recorded, `playing`, stays for `HIDDEN_CHECKS` checks.
    fn leave_out(
        &mut self,
        games: &[Game],
        running: &mut Vec<String>,
        playing: &str,
        has_window: impl Fn(&Game) -> bool,
    ) {
        for game in games.iter().filter(|game| game.needs_window) {
            let open = game.runs(running) && has_window(game);
            let recorded = game.name == playing;
            if recorded {
                self.checks = if open {
                    0
                } else {
                    self.checks.saturating_add(1)
                };
            }
            let counts = open || (recorded && self.checks <= HIDDEN_CHECKS);
            if !counts {
                running.retain(|program| !game.is_called(program));
            }
        }
    }
}

/// The windows of `game`, or `None` if Windows doesn't say. Only asks Windows, so it never touches
/// the game.
fn game_windows(game: &Game) -> Option<Vec<HWND>> {
    let ids = games::running_ids(&game.programs).ok()?;
    Some(ids.into_iter().flat_map(close::windows_of).collect())
}

/// The screen that the game called `playing` is on, or `None` if game detection is off or Windows
/// doesn't say.
fn game_screen(games: Option<&[Game]>, playing: &str) -> Option<u32> {
    let game = games?.iter().find(|game| game.name == playing)?;
    screens::of_biggest(&game_windows(game)?)
}

/// Like "VALORANT is on screen 2, but Hermium records the main screen. You can change it in the
/// settings."
fn on_other_screen(game: &str, screen: u32, recorded: u32) -> String {
    let name = |number| screens::name(number).unwrap_or_else(|| format!("screen {number}"));
    format!(
        "{game} is on {}, but Hermium records {}. You can change it in the settings.",
        name(screen),
        name(recorded)
    )
}

/// Starts recording `target` with the best encoder this PC has, and tells the person about it.
fn start(
    settings: &Settings,
    target: &str,
    games: Option<&[Game]>,
    buffer: &Path,
    recorded: &Recorded,
    crashes: &mut Crashes,
) -> Result<Child, NotStarted> {
    let (encoder, fitting) =
        replay::find_encoder(settings).map_err(|e| NotStarted::Failed(e.to_string()))?;
    let before = lock(recorded).as_ref().map(|recording| recording.encoder);
    if crashes.wait_for_nvidia(before, encoder) {
        let text = "the NVIDIA graphics card doesn't answer yet";
        return Err(NotStarted::Failed(text.to_string()));
    }
    // The size the clips really have, which can be smaller than the chosen quality on a wide screen.
    let size = replay::clip_size(&fitting, encoder, screens::size(fitting.monitor));
    let note = encoder.note(settings.codec, &fitting, size);
    let ffmpeg = {
        // Starting empties the buffer, so wait here if a clip is being saved right now.
        let mut recorded = lock(recorded);
        // Without a game, anything could be on the screen.
        let game_folder = if target == SCREEN {
            String::new()
        } else {
            games::folder_name(target)
        };
        let session_ended = recorded
            .as_ref()
            .is_some_and(|before| before.session_ended && before.game_folder == game_folder);
        *recorded = None; // lets go of the old sound file, so it can be removed
        let (mut ffmpeg, start) =
            replay::start(&fitting, encoder, buffer).map_err(|e| NotStarted::from_replay(&e))?;
        let game = games.and_then(|games| games.iter().find(|game| game.name == target));
        let sounds: Result<Vec<Sound>, _> = sources(settings, game)
            .into_iter()
            .map(|source| Sound::start(buffer, source, settings.longest_clip()))
            .collect();
        let sounds = sounds.map_err(|error| {
            // FFmpeg would go on by itself, and its files would stop the next try too.
            end(&mut ffmpeg);
            NotStarted::Failed(error.to_string())
        })?;
        *recorded = Some(Recording {
            settings: fitting,
            encoder,
            game_folder,
            sounds,
            start,
            running: true,
            long: None,
            session_started: session_ended,
            session_ended,
        });
        ffmpeg
    };
    crashes.busy = false;
    log::say(&format!("Recording {target}."));
    let mut text = format!("Recording {target}");
    if let Some(note) = note {
        log::say(&format!("{note}."));
        text = format!("{text}\n{note}");
    }
    // After many crashes this may well stop again, so don't promise anything every 30 seconds.
    if crashes.count <= RETRIES {
        popup(settings, Icon::Clips, &text, Ding::Never);
    }
    Ok(ffmpeg)
}

/// Like `VALORANT on the main screen`. With one screen, it is just the `target`.
fn with_screen(target: &str, settings: &Settings) -> String {
    match screens::name(settings.monitor) {
        Some(screen) if target != SCREEN => format!("{target} on {screen}"),
        Some(screen) => screen,
        None => target.to_string(),
    }
}

/// The games to look for, or `None` if game detection is off.
fn game_list(settings: &Settings) -> Result<Option<Vec<Game>>, String> {
    if !settings.game_detection {
        return Ok(None);
    }
    let games = games::list(&settings.extra_games).map_err(|e| format!("games.json: {e}"))?;
    say_unknown_games(settings, &games);
    Ok(Some(games))
}

/// The sounds to record with `game`, or with your screen. Each one gets its own track in a clip.
fn sources(settings: &Settings, game: Option<&Game>) -> Vec<Source> {
    let mut sources = Vec::new();
    if settings.game_sound {
        sources.push(Source::Pc(match (settings.pc_sound, game) {
            (PcSound::NoDiscord, _) => Heard::NoDiscord,
            (PcSound::OnlyGame, Some(game)) => Heard::Only(game.programs.clone()),
            (PcSound::Everything | PcSound::OnlyGame, _) => Heard::Everything,
        }));
    }
    if !settings.microphone.is_empty() {
        sources.push(Source::Microphone(settings.microphone.clone()));
    }
    sources
}

/// What should be recorded right now, or `None` for nothing. `playing` is what was recorded last.
fn target<'a>(
    games: Option<&'a [Game]>,
    playing: &str,
    watches: &mut Watches,
    asked: &Asked,
    settings: &Settings,
) -> std::io::Result<Option<&'a str>> {
    let switch = asked.switch.swap(false, Ordering::Relaxed);
    if asked.is_paused() {
        return Ok(None);
    }
    let Some(games) = games else {
        // It also records your screen if Windows doesn't say which programs are open.
        if let Ok(running) = games::running_programs() {
            tell_about_recorder(settings, &running);
        }
        return Ok(Some(SCREEN));
    };
    let mut running = games::running_programs()?;
    watches
        .hidden
        .leave_out(games, &mut running, playing, |game| {
            game_windows(game).is_none_or(|windows| !windows.is_empty())
        });
    let name = |game: &'a Game| game.name.as_str();
    if games::find_running(games, &running, playing).is_none() {
        tell_about_recorder(settings, &running);
    }
    let in_front = games::in_front(games, &running, playing).map(name);
    let other = watches.front.check(in_front, playing, switch);
    if switch && other.is_none() {
        log::say("Not switched: no other game is in front.");
        popup(
            settings,
            Icon::Games,
            "No other game is in front",
            Ding::Never,
        );
    }
    let game = other.or_else(|| games::find_running(games, &running, playing).map(name));
    if settings.ask_about_games
        && let Some(program) = watches.unknown.check(games, game.is_some())
    {
        ask_about_game(settings, &program);
    }
    Ok(game.or(settings.desktop_mode.then_some(SCREEN)))
}

/// Asks if Hermium should record `program` from now on. The answer is in the settings window.
fn ask_about_game(settings: &Settings, program: &str) {
    log::say(&format!(
        "{program} filled the screen for a while, and Hermium doesn't know it."
    ));
    if settings.show_popups {
        let text = format!(
            "Record {}?\nHermium doesn't know this game yet. Click here to choose",
            games::folder_name(program)
        );
        popup_window::show_to_click(settings.monitor, Icon::Games, &text, OPEN_SETTINGS);
    }
}

/// Ends FFmpeg and waits until it is gone.
fn end(ffmpeg: &mut Child) {
    let _ = ffmpeg.kill(); // it may have just stopped by itself, which is fine
    let _ = ffmpeg.wait();
}

/// Says once that another recorder is open too.
fn tell_about_recorder(settings: &Settings, running: &[String]) {
    if let Some(recorder) = recorders::to_tell(running) {
        let title = format!("{recorder} is open too");
        let rest = "Two recorders need more memory, and a hotkey works in only one of them.";
        log::say(&format!("{title}. {rest}"));
        popup(
            settings,
            Icon::Warning,
            &format!("{title}\n{rest}"),
            Ding::Never,
        );
    }
}

/// Stops the recording, if there is one. What was recorded can still be saved.
fn stop(ffmpeg: &mut Option<Child>, recorded: &Recorded, why: &str) {
    if let Some(mut child) = ffmpeg.take() {
        end(&mut child);
    }
    if let Some(recording) = lock(recorded).as_mut() {
        recording.sounds.iter_mut().for_each(Sound::stop);
        recording.running = false;
        end_long_recording(recording, why);
    }
}

/// Tells the main thread if settings.json changed since `last_change`. The main thread reads the
/// new settings, because the hotkeys belong to it. While another program keeps the file to itself, it
/// can't be read, so this waits for the next check.
fn say_if_settings_changed(last_change: &mut Option<SystemTime>) {
    let now = settings_changed_at();
    if now != *last_change && !in_use(&Settings::file_path()) {
        *last_change = now;
        tray::send_to_main(RELOAD);
    }
}

/// Whether another program has `file` open and lets nobody else read it.
fn in_use(file: &Path) -> bool {
    std::fs::File::open(file)
        .is_err_and(|error| error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.cast_signed()))
}

/// When settings.json was last changed, or `None` if it can't be read right now.
fn settings_changed_at() -> Option<SystemTime> {
    std::fs::metadata(Settings::file_path())
        .and_then(|file| file.modified())
        .ok()
}

/// What `{game}` becomes in a clip's name: its game, or `Clip` when no game was found.
fn game_in_name(game_folder: &str) -> &str {
    if game_folder.is_empty() {
        clips::NO_GAME
    } else {
        game_folder
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use settings::ExtraHotkey;
    use std::os::windows::process::ExitStatusExt;

    fn with_extra(clip_seconds: u32, extra: u32) -> Settings {
        Settings {
            clip_seconds,
            extra_hotkeys: vec![ExtraHotkey {
                hotkey: "Alt+F6".to_string(),
                seconds: extra,
            }],
            ..Settings::default()
        }
    }

    #[test]
    fn only_a_game_is_recorded_alone() {
        let game = Game {
            name: "Counter-Strike 2".to_string(),
            programs: vec!["cs2.exe".to_string()],
            needs_window: false,
        };
        let heard = |pc_sound, game| {
            let settings = Settings {
                pc_sound,
                ..Settings::default()
            };
            sources(&settings, game)
        };
        let only = Source::Pc(Heard::Only(game.programs.clone()));
        assert_eq!(heard(PcSound::OnlyGame, Some(&game)), [only]);
        let all = Source::Pc(Heard::Everything);
        assert_eq!(heard(PcSound::OnlyGame, None), std::slice::from_ref(&all));
        assert_eq!(heard(PcSound::Everything, Some(&game)), [all]);
    }

    #[test]
    fn a_shorter_extra_key_keeps_the_buffer_as_it_is() {
        let settings = with_extra(30, 15);
        assert_eq!(clip_length(Some(15), &settings, &settings), 15);
        assert_eq!(clip_length(None, &settings, &settings), 30);
        // The buffer's size (and the loop of piece names) still comes from the longest one.
        assert_eq!(settings.longest_clip(), 30);
    }

    /// A recording that stopped right after it started.
    const AT_ONCE: Duration = Duration::from_secs(2);

    #[test]
    fn a_recording_that_never_worked_is_given_up() {
        let mut crashes = Crashes::default();
        for _ in 0..RETRIES {
            assert_eq!(crashes.next(AT_ONCE), Next::Soon);
        }
        assert_eq!(crashes.next(AT_ONCE), Next::GiveUp); // the fourth time in a row
    }

    #[test]
    fn a_recording_that_worked_before_is_never_given_up() {
        let mut crashes = Crashes::default();
        assert_eq!(crashes.next(WORKED_AFTER), Next::Soon);
        assert_eq!(crashes.next(AT_ONCE), Next::Soon);
        assert_eq!(crashes.next(AT_ONCE), Next::Soon);
        assert!(!crashes.waiting());
        for _ in 0..10 {
            assert_eq!(crashes.next(AT_ONCE), Next::Later);
            assert!(crashes.waiting());
        }
        // Closing the game starts the count over, but Hermium still knows that it can work.
        crashes.start_over();
        assert!(!crashes.waiting());
        assert_eq!(crashes.next(AT_ONCE), Next::Soon);
        assert!(crashes.worked);
    }

    #[test]
    fn without_a_screen_it_waits_and_counts_no_crashes() {
        let mut crashes = Crashes::default();
        for _ in 0..10 {
            assert!(crashes.must_wait(false));
        }
        assert!(!crashes.must_wait(true)); // the screen is back
        assert!(!crashes.any());
    }

    #[test]
    fn a_game_on_another_screen_is_told_about_once_it_stays_there() {
        let mut place = ScreenWatch::default();
        assert_eq!(place.check(Some(1), Some(0)), None); // a launcher, maybe
        assert_eq!(place.check(Some(0), Some(0)), None);
        assert_eq!(place.check(None, Some(0)), None); // Windows didn't say: changes nothing
        assert_eq!(place.check(Some(1), Some(0)), None); // the count starts over
        assert_eq!(place.check(Some(1), Some(0)), None);
        assert_eq!(place.check(Some(1), Some(0)), Some((1, 0)));
        assert_eq!(place.check(Some(1), Some(0)), None); // only once
    }

    #[test]
    fn another_game_is_checked_again() {
        let mut place = ScreenWatch::default();
        place.about("VALORANT");
        for _ in 0..SCREEN_CHECKS {
            place.check(Some(1), Some(0));
        }
        assert!(place.done);
        place.about("VALORANT"); // the same game, started again after a crash
        assert!(place.done);
        place.about("Counter-Strike 2");
        assert!(!place.done);
    }

    #[test]
    fn a_game_on_the_recorded_screen_is_never_told_about() {
        let mut place = ScreenWatch::default();
        for _ in 0..SCREEN_CHECKS {
            assert_eq!(place.check(Some(2), Some(2)), None);
        }
        assert!(place.done);
        assert_eq!(place.check(Some(0), Some(2)), None); // not checked anymore
    }

    #[test]
    fn it_switches_to_a_game_that_stays_in_front() {
        let mut front = FrontWatch::default();
        let mut checks = |game, times: u32| {
            let all: Vec<_> = (0..times).map(|_| front.check(game, "A", false)).collect();
            all.into_iter().flatten().collect::<Vec<&str>>()
        };
        let none: [&str; 0] = [];
        assert_eq!(checks(Some("A"), 20), none); // the one that is recorded
        assert_eq!(checks(None, 20), none); // no game is in front
        assert_eq!(checks(Some("B"), FRONT_CHECKS - 1), none);
        assert_eq!(checks(Some("A"), 1), none); // it only was a short look
        assert_eq!(checks(Some("B"), FRONT_CHECKS - 1), none);
        assert_eq!(checks(Some("C"), FRONT_CHECKS - 1), none); // every game counts by itself
        assert_eq!(checks(Some("C"), 1), ["C"]);
    }

    #[test]
    fn a_game_that_hides_in_the_background_is_closed() {
        let games = games::list(&[]).unwrap();
        let mut hidden = HiddenWatch::default();
        let mut finds = |playing, has_window: bool| {
            let mut running = vec!["cs2.exe".to_string(), "RobloxPlayerBeta.exe".to_string()];
            hidden.leave_out(&games, &mut running, playing, |_| has_window);
            assert!(running.iter().any(|program| program == "cs2.exe")); // needs no window
            running.len() == 2
        };
        assert!(!finds("", false)); // it started in the background
        assert!(finds("", true));
        for _ in 0..2 {
            assert!(finds("Roblox", true));
            for _ in 0..HIDDEN_CHECKS {
                assert!(finds("Roblox", false)); // maybe it only opens another window
            }
        }
        assert!(!finds("Roblox", false));
        assert!(!finds("Roblox", false));
        assert!(finds("Roblox", true)); // you play again
    }

    #[test]
    fn the_key_switches_right_away() {
        let mut front = FrontWatch::default();
        assert_eq!(front.check(Some("B"), "A", true), Some("B"));
        assert_eq!(front.check(Some("A"), "A", true), None);
        assert_eq!(front.check(None, "A", true), None);
    }

    #[test]
    fn a_crash_after_a_long_recording_counts_as_the_first() {
        let mut crashes = Crashes::default();
        for _ in 0..10 {
            assert_eq!(crashes.next(FINE_AFTER), Next::Soon);
        }
        assert_eq!(crashes.next(AT_ONCE), Next::Soon);
        assert_eq!(crashes.next(AT_ONCE), Next::Soon);
        assert_eq!(crashes.next(AT_ONCE), Next::Later);
    }

    #[test]
    fn a_busy_recording_is_tried_again_and_never_given_up() {
        let io = |code: u32| ReplayError::Io {
            path: PathBuf::from("buffer"),
            source: std::io::Error::from_raw_os_error(code.cast_signed()),
        };
        let busy = NotStarted::from_replay(&io(ERROR_SHARING_VIOLATION));
        assert_eq!(busy, NotStarted::Busy);
        let not_allowed = NotStarted::from_replay(&io(5));
        assert!(matches!(not_allowed, NotStarted::Failed(_)));

        let mut crashes = Crashes::default();
        assert!(crashes.busy_again()); // only the first time is worth a message
        assert!(crashes.waiting());
        for _ in 0..10 {
            assert!(!crashes.busy_again());
        }
        assert!(!crashes.any()); // it isn't a crash
        crashes.start_over();
        assert!(crashes.busy_again());
    }

    #[test]
    fn a_file_is_in_use_until_the_other_program_lets_go() {
        use std::os::windows::fs::OpenOptionsExt;

        let file = std::env::temp_dir().join(format!("hermium-in-use-{}", std::process::id()));
        assert!(!in_use(&file)); // not there
        let mut alone = std::fs::File::options();
        let writing = alone.write(true).create(true).truncate(true).share_mode(0);
        let writing = writing.open(&file).unwrap();
        assert!(in_use(&file));
        drop(writing);
        assert!(!in_use(&file));
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_drive_that_is_not_there_is_no_folder() {
        let mut drives = ('D'..='Z').map(|letter| PathBuf::from(format!(r"{letter}:\")));
        let missing = drives.find(|drive| !drive.exists()).unwrap();
        assert!(create_folder(&missing).is_err());
        assert!(create_folder(&missing.join("Clips")).is_err());
        assert!(create_folder(&std::env::temp_dir()).is_ok());
    }

    #[test]
    fn a_clip_that_could_not_be_saved_says_why() {
        let failed =
            |code: i32| ReplayError::SaveFailed(ExitStatus::from_raw(code.cast_unsigned()));
        assert!(not_saved(&failed(ffmpeg::DISK_FULL)).contains("is full"));
        assert!(not_saved(&failed(ffmpeg::NOT_ALLOWED)).contains("doesn't let Hermium write"));
        assert!(not_saved(&failed(1)).contains("saving the clip failed"));
    }

    #[test]
    fn a_full_disk_asks_for_room_and_not_for_a_report() {
        let stopped = |code: i32| why_stopped(ExitStatus::from_raw(code.cast_unsigned()));
        let (popup, advice) = after_stopping(&stopped(ffmpeg::DISK_FULL));
        assert!(popup.contains("is full"));
        assert!(advice.contains("Make some room"));

        let (popup, advice) = after_stopping(&stopped(1));
        assert!(!popup.contains("full"));
        assert!(advice.contains("report it"));
    }

    #[test]
    fn after_a_crash_the_nvidia_card_gets_two_chances() {
        let (nvidia, processor) = (Encoder::Nvidia, Encoder::Processor);
        let before = Some(nvidia);
        let after = |count| Crashes {
            count,
            ..Crashes::default()
        };
        assert!(!after(0).wait_for_nvidia(before, processor)); // no crash, so a normal start
        assert!(after(1).wait_for_nvidia(before, processor));
        assert!(after(2).wait_for_nvidia(before, processor));
        assert!(!after(3).wait_for_nvidia(before, processor)); // better small than nothing
        assert!(!after(1).wait_for_nvidia(before, nvidia)); // it works again
        assert!(!after(1).wait_for_nvidia(Some(processor), processor)); // it never had NVIDIA
    }

    #[test]
    fn a_new_usual_length_is_used_right_away() {
        let recorded = with_extra(10, 60);
        let now = with_extra(4, 60);
        assert_eq!(clip_length(None, &now, &recorded), 4);
    }

    #[test]
    fn a_clip_is_at_most_what_the_buffer_holds() {
        let recorded = with_extra(30, 15);
        let now = with_extra(30, 120); // a longer key added after the recording started
        assert_eq!(clip_length(Some(120), &now, &recorded), 30);
    }

    #[test]
    fn pausing_does_not_count_as_new_settings() {
        let (sender, new_settings) = std::sync::mpsc::channel();
        let yours = with_extra(30, 15);
        sender.send(yours.clone()).unwrap();
        assert_eq!(wait_for_change(&new_settings, &yours), None);
        sender.send(with_extra(30, 60)).unwrap();
        let new = wait_for_change(&new_settings, &yours);
        assert_eq!(new, Some(with_extra(30, 60)));
    }

    #[test]
    fn the_part_before_the_colon_is_the_title_of_a_popup() {
        let full = with_title("Not saved: the drive is full: 0 bytes left");
        assert_eq!(full, "Not saved\nThe drive is full: 0 bytes left");
        let file = with_title("The new settings are not used: settings.json is damaged");
        assert_eq!(
            file,
            "The new settings are not used\nsettings.json is damaged"
        );
        assert_eq!(with_title("Can't open C:\\clips"), "Can't open C:\\clips");
    }

    #[test]
    fn the_saved_ding_can_be_turned_off() {
        let on = Settings::default();
        assert_eq!(saved_ding(&on), Ding::WhenHidden);
        let off = Settings {
            clip_sound: false,
            ..Settings::default()
        };
        assert_eq!(saved_ding(&off), Ding::Never);
    }

    const FULL_HD: Option<(u32, u32)> = Some((1920, 1080));
    const STRETCHED: Option<(u32, u32)> = Some((1280, 960));

    /// What `check` says at each of `sizes`, one check after the other.
    fn checks(sizes: &[Option<(u32, u32)>]) -> Vec<Option<(u32, u32)>> {
        let mut screen = SizeWatch::started(FULL_HD);
        sizes.iter().map(|&size| screen.check(size)).collect()
    }

    #[test]
    fn a_long_still_time_starts_again_when_something_moves() {
        let seconds =
            |made, missing| Some((Duration::from_secs(made), Duration::from_secs(missing)));
        let mut still = StillWatch::default();
        assert!(!still.check(None, 30)); // no picture yet
        assert!(!still.check(seconds(10, 0), 30));
        assert!(!still.check(seconds(10, 3600), 30)); // nothing moves yet
        assert!(still.check(seconds(900, 2712), 30)); // FFmpeg is filling up the hour

        // Short enough to wait for.
        let mut still = StillWatch::default();
        assert!(!still.check(seconds(10, 100), 30));
        assert!(!still.check(seconds(30, 82), 30));

        // Something from before the still time is still part of a 10-minute clip.
        let mut still = StillWatch::default();
        assert!(!still.check(seconds(10, 400), 600));
        assert!(!still.check(seconds(200, 212), 600));
    }

    #[test]
    fn the_same_size_keeps_recording() {
        assert!(checks(&[FULL_HD; 10]).iter().all(Option::is_none));
    }

    #[test]
    fn a_new_size_starts_again_once_it_stays() {
        let said = checks(&[STRETCHED; SIZE_CHECKS as usize]);
        assert_eq!(said.last(), Some(&STRETCHED));
        assert!(said[..said.len() - 1].iter().all(Option::is_none));
    }

    #[test]
    fn a_short_change_keeps_recording() {
        // Like an alt-tab, or a game that closes a few seconds after the screen changes back.
        let mut sizes = vec![STRETCHED; SIZE_CHECKS as usize - 1];
        sizes.push(FULL_HD);
        sizes.extend(vec![STRETCHED; SIZE_CHECKS as usize - 1]);
        assert!(checks(&sizes).iter().all(Option::is_none));
    }

    #[test]
    fn an_unknown_size_keeps_recording() {
        assert!(checks(&[None; 10]).iter().all(Option::is_none));
        let mut unknown = SizeWatch::started(None);
        assert!((0..10).all(|_| unknown.check(STRETCHED).is_none()));
    }
}
