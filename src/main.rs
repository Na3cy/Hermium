//! Hermium: lightweight, open-source instant replay for Windows.
//!
//! When you run the app, Rust starts at the `main` function below.
//! While a game runs, Hermium records your screen in the background. Press the
//! hotkey (Alt+F8 unless you change it) to save the last 30 seconds as an MP4.
//! Everything is set in settings.json (see `settings.rs`).

mod games; // the code in games.rs
mod hotkey; // the code in hotkey.rs
mod job; // the code in job.rs
mod replay; // the code in replay.rs
mod screenshot; // the code in screenshot.rs
mod settings; // the code in settings.rs
mod settings_window; // the code in settings_window.rs
mod startup; // the code in startup.rs
mod tray; // the code in tray.rs

use games::Game;
use hotkey::Hotkey;
use settings::Settings;
use std::path::Path;
use std::process::{Child, Command, ExitCode};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tray::Tray;

fn main() -> ExitCode {
    // The tray menu starts Hermium a second time with this, just to show the window.
    let result = if std::env::args().any(|arg| arg == SETTINGS_ARGUMENT) {
        settings_window::run()
    } else {
        run()
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("Hermium: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Everything a hotkey or the tray menu can ask for. Windows hands these numbers back to us.
const SAVE_CLIP: i32 = 1;
const TAKE_SCREENSHOT: i32 = 2;
const OPEN_CLIPS: i32 = 3;
const OPEN_SETTINGS: i32 = 4;
const QUIT: i32 = 5;

/// Starts Hermium as just the settings window.
const SETTINGS_ARGUMENT: &str = "--settings";

/// How often to check whether a game started or stopped.
const GAME_CHECK: Duration = Duration::from_secs(2);

/// Does the real work. Any error is returned as a message for `main` to print.
fn run() -> Result<(), String> {
    // 1. Read the settings (or create settings.json the first time).
    println!("Settings file: {}", Settings::file_path().display());
    let settings = Settings::load().map_err(|e| e.to_string())?;
    // Add Hermium to the programs that start with Windows, or take it out, to match
    // the `start_with_windows` setting. A problem here should not stop the recording.
    if let Err(error) = startup::sync(settings.start_with_windows) {
        eprintln!("Hermium: {error}");
    }
    // Claim the hotkeys first. If another Hermium is already running, this fails
    // before we touch its recording.
    Hotkey::parse(&settings.hotkey)
        .and_then(|hotkey| hotkey.register(SAVE_CLIP, &settings.hotkey))
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&settings.output_folder)
        .map_err(|e| format!("could not create {}: {e}", settings.output_folder.display()))?;

    // The tray icon is a bonus: without it, the hotkeys still work. It comes early, so it
    // can show the problems below.
    let tray = Tray::show()
        .inspect_err(|error| eprintln!("Hermium: warning: {error}."))
        .ok();

    // The screenshot key is a bonus too: if another program already uses it, warn and
    // keep going, so clips still work.
    let screenshots_on = !settings.screenshot_hotkey.is_empty()
        && match Hotkey::parse(&settings.screenshot_hotkey)
            .and_then(|hotkey| hotkey.register(TAKE_SCREENSHOT, &settings.screenshot_hotkey))
        {
            Ok(()) => true,
            Err(error) => {
                eprintln!("Hermium: warning: {error}. Screenshots are off; clips still work.");
                popup(&settings, &format!("Screenshots are off: {error}"));
                false
            }
        };

    // 2. Record in the background: while a game runs, or all the time if game detection is off.
    let buffer = replay::buffer_folder();
    let games = if settings.game_detection {
        Some(games::list(&settings.extra_games).map_err(|e| format!("games.json: {e}"))?)
    } else {
        None
    };
    // Shared with the recording thread: true once there is something to save. It stays true
    // after a game closes, because the last clip is still in the buffer until the next game.
    // Whoever uses the buffer holds the lock, so a save and a new recording never overlap.
    let can_save = Arc::new(Mutex::new(false));
    std::thread::spawn({
        let (settings, buffer, can_save) = (settings.clone(), buffer.clone(), can_save.clone());
        move || {
            // Without the recording there is nothing to save, so if it fails, stop Hermium too.
            let error = record(&settings, games.as_deref(), &buffer, &can_save);
            eprintln!("Hermium: {error}");
            std::process::exit(1);
        }
    });

    println!(
        "Press {} to save the last {} seconds. Press Ctrl+C to quit.",
        settings.hotkey, settings.clip_seconds
    );
    if screenshots_on {
        println!("Press {} to save a screenshot.", settings.screenshot_hotkey);
    }
    println!(
        "(A clip can only hold what was recorded since the recording started, so the full {} seconds are ready after {} seconds.)",
        settings.clip_seconds, settings.clip_seconds
    );

    // The settings window, while it is open.
    let mut settings_window: Option<Child> = None;

    // 3. Wait for a hotkey or a choice from the tray menu, and do what it asks.
    hotkey::wait_for_presses(|action| {
        let folder = &settings.output_folder;
        match action {
            OPEN_CLIPS => return open_with("explorer", folder),
            OPEN_SETTINGS => return open_settings_window(&mut settings_window),
            QUIT => {
                if let Some(tray) = &tray {
                    tray.remove();
                }
                std::process::exit(0);
            }
            _ => {} // saving a clip or a screenshot, below
        }
        let result = if action == TAKE_SCREENSHOT {
            let output = replay::unique_path(folder, "screenshot", "png", seconds_since_1970());
            screenshot::take(&settings, &output)
                .map(|()| output)
                .map_err(|e| e.to_string())
        } else {
            let can_save = lock(&can_save); // held until the clip is saved
            if *can_save {
                let output = replay::unique_path(folder, "clip", "mp4", seconds_since_1970());
                replay::save_clip(&buffer, &settings, &output)
                    .map(|()| output)
                    .map_err(|e| e.to_string())
            } else {
                Err("no game has been recorded yet, so there is nothing to save".to_string())
            }
        };
        match result {
            Ok(output) => {
                println!("Saved {}", output.display());
                let text = if action == TAKE_SCREENSHOT {
                    "Screenshot saved"
                } else {
                    "Clip saved"
                };
                popup(&settings, text);
            }
            Err(error) => {
                eprintln!("Hermium: {error}");
                popup(&settings, &format!("Not saved: {error}"));
            }
        }
    });
    Ok(())
}

/// Waits until nobody else holds the lock, then takes it. It is given back by itself when
/// the result goes out of use.
fn lock(can_save: &Mutex<bool>) -> MutexGuard<'_, bool> {
    // "Poisoned" means another thread crashed while holding the lock. The value is only a
    // yes or no, so it is still fine to use.
    can_save.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Shows `text` as a small popup, if popups are on in the settings.
fn popup(settings: &Settings, text: &str) {
    if settings.show_popups {
        tray::popup(text);
    }
}

/// Opens the settings window, unless it is already open.
fn open_settings_window(window: &mut Option<Child>) {
    if let Some(window) = window
        && matches!(window.try_wait(), Ok(None))
    {
        return;
    }
    let started =
        std::env::current_exe().and_then(|exe| Command::new(exe).arg(SETTINGS_ARGUMENT).spawn());
    match started {
        Ok(child) => *window = Some(child),
        Err(error) => eprintln!("Hermium: could not open the settings window: {error}"),
    }
}

/// Opens `path` with a Windows program, for example a folder with File Explorer.
fn open_with(program: &str, path: &Path) {
    if let Err(error) = Command::new(program).arg(path).spawn() {
        eprintln!("Hermium: could not open {}: {error}", path.display());
    }
}

/// Keeps the replay buffer recording while one of `games` runs, or all the time if
/// `games` is `None`. Only returns if something goes wrong, with the reason.
fn record(
    settings: &Settings,
    games: Option<&[Game]>,
    buffer: &Path,
    can_save: &Mutex<bool>,
) -> String {
    let mut ffmpeg: Option<Child> = None;
    let mut warned = false; // so a problem is reported once, not every 2 seconds
    if games.is_some() {
        println!("Waiting for a game to start...");
    }
    loop {
        // FFmpeg should only stop when we stop it.
        if let Some(child) = &mut ffmpeg
            && let Ok(Some(status)) = child.try_wait()
        {
            return format!(
                "the recording stopped unexpectedly ({status}).\n\
                 Please report it at https://github.com/Na3cy/Hermium/issues"
            );
        }

        // What we should be recording right now, or `None` for nothing.
        let target = if let Some(games) = games {
            let running = match games::running_programs() {
                Ok(running) => running,
                Err(error) => {
                    // Change nothing and ask again later, but say so the first time.
                    if !warned {
                        eprintln!(
                            "Hermium: warning: could not see which programs are running ({error}). Trying again."
                        );
                        popup(
                            settings,
                            "Can't see which programs are running. Trying again.",
                        );
                        warned = true;
                    }
                    std::thread::sleep(GAME_CHECK);
                    continue;
                }
            };
            games::find_running(games, &running).map(|game| game.name.as_str())
        } else {
            Some("your screen")
        };

        ffmpeg = match (target, ffmpeg) {
            (Some(target), None) => {
                // Starting empties the buffer, so wait here if a clip is being saved right now.
                let mut can_save = lock(can_save);
                match replay::start(settings, buffer) {
                    Ok(child) => {
                        *can_save = true;
                        println!("Recording {target}.");
                        popup(settings, &format!("Recording {target}"));
                        Some(child)
                    }
                    Err(error) => return error.to_string(),
                }
            }
            (None, Some(mut child)) => {
                let _ = child.kill(); // it may have just stopped by itself, which is fine
                let _ = child.wait();
                println!(
                    "The game closed. You can still press {} to save its last {} seconds, until the next game starts.",
                    settings.hotkey, settings.clip_seconds
                );
                None
            }
            (_, unchanged) => unchanged,
        };
        std::thread::sleep(GAME_CHECK);
    }
}

/// The current time as seconds since 1 January 1970, the usual way computers count time.
fn seconds_since_1970() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
