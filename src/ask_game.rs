//! Noticing games that Hermium doesn't know, so it can ask "Record this game?".
//!
//! It only asks Windows which window is in front and how big it is. It never opens, reads or changes
//! the game itself, so it is safe with anti-cheat, like everything in `games.rs`.

use crate::games::{self, Game};
use crate::log;
use std::path::PathBuf;

/// How many checks a program has to fill the whole screen before Hermium asks about it: about 3
/// minutes. It doesn't have to be in one go.
const LONG_ENOUGH: u32 = 90;
/// How many checks in a row nothing may fill the screen before Hermium asks: about 6 seconds. So it
/// never asks while you play, and not when a game changes its window for a moment.
const GONE: u32 = 3;

/// The program of the desktop. That is a window too, as big as all your screens together.
const DESKTOP: &str = "explorer.exe";

/// Programs that often fill the whole screen and are no games.
const NO_GAMES: &[&str] = &[
    // Windows itself
    "ApplicationFrameHost.exe", // has the window of many other apps, so its name says nothing
    "LockApp.exe",
    "LogonUI.exe",
    "SearchHost.exe",
    "ShellExperienceHost.exe",
    "ShellHost.exe",
    "StartMenuExperienceHost.exe",
    "ScreenClippingHost.exe",
    "SnippingTool.exe",
    "Photos.exe",
    "mstsc.exe",
    // Browsers
    "brave.exe",
    "chrome.exe",
    "chromium.exe",
    "firefox.exe",
    "librewolf.exe",
    "msedge.exe",
    "msedgewebview2.exe",
    "opera.exe",
    "vivaldi.exe",
    "waterfox.exe",
    "zen.exe",
    // Video and music
    "Microsoft.Media.Player.exe",
    "mpc-be64.exe",
    "mpc-hc.exe",
    "mpc-hc64.exe",
    "mpv.exe",
    "Plex.exe",
    "Plex HTPC.exe",
    "PotPlayerMini64.exe",
    "Spotify.exe",
    "stremio.exe",
    "vlc.exe",
    "wmplayer.exe",
    "kodi.exe",
    // Recording and streaming
    "hermium.exe",
    "Medal.exe",
    "obs64.exe",
    "NVIDIA Overlay.exe",
    "Streamlabs OBS.exe",
    // Talking to others
    "Discord.exe",
    "DiscordCanary.exe",
    "DiscordPTB.exe",
    "ms-teams.exe",
    "Teams.exe",
    "Zoom.exe",
    // Work
    "Code.exe",
    "devenv.exe",
    "EXCEL.EXE",
    "POWERPNT.EXE",
    "WINWORD.EXE",
    "Acrobat.exe",
    "VirtualBoxVM.exe",
    "vmware.exe",
    "vmconnect.exe",
    // Shops for games
    "EpicGamesLauncher.exe",
    "GalaxyClient.exe",
    "Playnite.FullscreenApp.exe",
    "steam.exe",
    "steamwebhelper.exe",
];

/// Notices a program that fills the screen for a while, and that Hermium doesn't know.
#[derive(Debug, Default)]
pub struct UnknownWatch {
    /// The program, or empty if there was none yet.
    program: String,
    /// At how many checks it filled the screen.
    checks: u32,
    /// At how many checks in a row nothing like that was in front.
    gone: u32,
    /// The programs you were asked about before.
    asked: Vec<String>,
}

impl UnknownWatch {
    /// Starts with what you were asked before, also before Hermium started again.
    pub fn new() -> UnknownWatch {
        let asked = std::fs::read_to_string(asked_file()).unwrap_or_default();
        UnknownWatch {
            asked: asked.lines().map(String::from).collect(),
            ..UnknownWatch::default()
        }
    }

    /// Call this at every check. Returns a program once you stopped using it and Hermium should ask
    /// about it. While a game is `recorded`, the question waits.
    pub fn check(&mut self, games: &[Game], recorded: bool) -> Option<String> {
        let front = games::filling_the_screen();
        let program = self.count(front.as_deref(), games, recorded)?;
        self.remember(&program);
        Some(program)
    }

    /// The same for the program that fills the screen now, if any.
    fn count(&mut self, front: Option<&str>, games: &[Game], recorded: bool) -> Option<String> {
        // You often see the desktop right after a game, and that is a good moment to ask.
        let front = front.filter(|front| !front.eq_ignore_ascii_case(DESKTOP));
        let Some(front) = front else {
            self.gone = self.gone.saturating_add(1);
            let ask = self.checks >= LONG_ENOUGH && self.gone >= GONE && !recorded;
            return ask.then(|| {
                self.checks = 0;
                std::mem::take(&mut self.program)
            });
        };
        self.gone = 0;
        if self.can_be_game(front, games) {
            if self.program != front {
                self.program = front.to_string();
                self.checks = 0;
            }
            self.checks = self.checks.saturating_add(1);
        }
        None
    }

    fn can_be_game(&self, program: &str, games: &[Game]) -> bool {
        let same = |name: &str| name.eq_ignore_ascii_case(program);
        !games.iter().any(|game| game.is_called(program))
            && !NO_GAMES.iter().any(|name| same(name))
            && !self.asked.iter().any(|name| same(name))
    }

    /// Never asks about `program` again, and keeps the question for the settings window.
    fn remember(&mut self, program: &str) {
        self.asked.push(program.to_string());
        // If this fails, you are asked again after Hermium started again, or the settings window
        // doesn't show the question.
        let _ = std::fs::create_dir_all(log::folder());
        let _ = std::fs::write(asked_file(), self.asked.join("\n"));
        let _ = std::fs::write(question_file(), program);
    }
}

/// The program that Hermium wants to ask you about, for example `MyGame.exe`, if there is one.
pub fn question() -> Option<String> {
    let program = std::fs::read_to_string(question_file()).ok()?;
    (!program.trim().is_empty()).then(|| program.trim().to_string())
}

/// Call this once you answered the question.
pub fn answered() {
    let _ = std::fs::remove_file(question_file()); // if this fails, you only see it once more
}

/// The programs you were asked about, one on every line.
fn asked_file() -> PathBuf {
    log::folder().join("asked-games.txt")
}

/// The program you didn't answer about yet.
fn question_file() -> PathBuf {
    log::folder().join("unknown-game.txt")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks `times` times with `front` filling the screen, and returns the last answer.
    fn check(watch: &mut UnknownWatch, front: Option<&str>, times: u32) -> Option<String> {
        let games = games::list(&["Mine.exe".to_string()]).unwrap();
        (0..times).fold(None, |_, _| watch.count(front, &games, false))
    }

    #[test]
    fn it_asks_once_you_left_a_game_it_does_not_know() {
        let mut watch = UnknownWatch::default();
        assert_eq!(check(&mut watch, Some("New.exe"), LONG_ENOUGH), None);
        assert_eq!(check(&mut watch, None, GONE - 1), None);
        assert_eq!(check(&mut watch, None, 1).as_deref(), Some("New.exe"));
        assert_eq!(check(&mut watch, None, 100), None); // only once
    }

    #[test]
    fn it_asks_on_the_desktop() {
        let mut watch = UnknownWatch::default();
        check(&mut watch, Some("New.exe"), LONG_ENOUGH);
        assert_eq!(check(&mut watch, Some("explorer.exe"), GONE - 1), None);
        let asked = check(&mut watch, Some("Explorer.EXE"), 1);
        assert_eq!(asked.as_deref(), Some("New.exe"));
        // And it never asks about the desktop itself.
        assert_eq!(check(&mut watch, Some("explorer.exe"), LONG_ENOUGH), None);
        assert_eq!(check(&mut watch, None, GONE), None);
    }

    #[test]
    fn a_short_look_at_something_else_does_not_start_over() {
        let mut watch = UnknownWatch::default();
        assert_eq!(check(&mut watch, Some("New.exe"), LONG_ENOUGH - 1), None);
        assert_eq!(check(&mut watch, None, GONE), None); // not long enough yet
        assert_eq!(check(&mut watch, Some("chrome.exe"), 50), None);
        assert_eq!(check(&mut watch, Some("New.exe"), 1), None);
        // You watch a video after the game: it waits until that is over too.
        assert_eq!(check(&mut watch, Some("vlc.exe"), 50), None);
        assert_eq!(check(&mut watch, None, GONE).as_deref(), Some("New.exe"));
    }

    #[test]
    fn it_never_asks_about_these() {
        let mut watch = UnknownWatch {
            asked: vec!["Old.exe".to_string()],
            ..UnknownWatch::default()
        };
        for program in ["cs2.exe", "mine.exe", "CHROME.exe", "old.exe"] {
            check(&mut watch, Some(program), LONG_ENOUGH);
            assert_eq!(check(&mut watch, None, GONE), None, "{program}");
        }
        // A game in the list that is called like one of the others would never be found here.
        for game in games::list(&[]).unwrap() {
            assert!(!NO_GAMES.iter().any(|name| game.is_called(name)));
        }
    }

    #[test]
    fn it_waits_while_a_game_is_recorded() {
        let mut watch = UnknownWatch::default();
        check(&mut watch, Some("New.exe"), LONG_ENOUGH);
        for _ in 0..100 {
            assert_eq!(watch.count(None, &[], true), None);
        }
        assert_eq!(watch.count(None, &[], false).as_deref(), Some("New.exe"));
    }
}
