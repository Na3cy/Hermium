//! Noticing when a game is running.
//!
//! Hermium asks Windows for the names of the running programs, the same names
//! Task Manager shows, and compares them with a list of known games. It never
//! opens, reads or changes the game itself, so it is safe with anti-cheat.
//!
//! The known games are in `games.json`, a plain list anyone can add to. People can
//! also add their own games with the `extra_games` setting.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use crate::{clips, screens};
use serde::Deserialize;
use std::cmp::Reverse;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// The list of known games, built into hermium.exe.
const KNOWN_GAMES: &str = include_str!("../games.json");

/// One game in the list.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Game {
    /// The name shown to people, for example "Counter-Strike 2".
    pub name: String,
    /// The program names it can run as, for example "cs2.exe".
    pub programs: Vec<String>,
    /// Whether it only counts while it has a window. For games like Roblox, which keep running in
    /// the background after you close them.
    #[serde(default)]
    pub needs_window: bool,
}

impl Game {
    /// Whether it is one of the `running` programs.
    pub fn runs(&self, running: &[String]) -> bool {
        running.iter().any(|program| self.is_called(program))
    }

    /// Whether `program` is one of its names. Capital letters don't matter, just like in Windows.
    pub fn is_called(&self, program: &str) -> bool {
        let same = |name: &String| name.eq_ignore_ascii_case(program);
        self.programs.iter().any(same)
    }
}

/// The known games plus the person's own (`extra_games` in settings.json).
pub fn list(extra_games: &[String]) -> Result<Vec<Game>, serde_json::Error> {
    let mut games: Vec<Game> = serde_json::from_str(KNOWN_GAMES)?;
    let own = extra_games.iter().filter_map(|text| program_name(text));
    // The list knows more about its games, so a game that is in both only counts once.
    let new = own.filter(|program| !games.iter().any(|game| game.is_called(program)));
    let new: Vec<Game> = new
        .map(|program| Game {
            name: program.clone(),
            programs: vec![program],
            needs_window: false,
        })
        .collect();
    games.extend(new);
    Ok(games)
}

/// The name Windows shows for a program, however someone wrote it down: `MyGame`, `MyGame.EXE`
/// and `"C:\Games\MyGame.exe"` all become `MyGame.exe`. `None` if there is no name in it.
fn program_name(text: &str) -> Option<String> {
    let file = text.rsplit(['\\', '/']).next()?; // what comes after the last folder
    let file = file.trim_matches(|letter: char| letter == '"' || letter.is_whitespace());
    let name = match file
        .len()
        .checked_sub(4)
        .and_then(|at| file.split_at_checked(at))
    {
        Some((name, ending)) if ending.eq_ignore_ascii_case(".exe") => name,
        _ => file,
    };
    (!name.is_empty()).then(|| format!("{name}.exe"))
}

/// The game called `playing` if it is still among the running programs, so a second game doesn't
/// interrupt it. Otherwise the first game in `games` that is running, if any.
pub fn find_running<'a>(games: &'a [Game], running: &[String], playing: &str) -> Option<&'a Game> {
    let runs = |game: &&Game| game.runs(running);
    let still_playing = games.iter().filter(|game| game.name == playing).find(runs);
    still_playing.or_else(|| games.iter().find(runs))
}

/// The game whose window is in front, if another game than `playing` is running too. With only one
/// game there is nothing to choose, so then this doesn't ask Windows.
pub fn in_front<'a>(games: &'a [Game], running: &[String], playing: &str) -> Option<&'a Game> {
    let another = |game: &Game| game.name != playing && game.runs(running);
    if !games.iter().any(another) {
        return None;
    }
    // SAFETY: only asks Windows for the window in front.
    let program = program_of(unsafe { GetForegroundWindow() })?;
    games.iter().find(|game| game.is_called(&program))
}

/// The name of the program in front if its window fills a whole screen, like a game does.
pub fn filling_the_screen() -> Option<String> {
    // SAFETY: only asks Windows for the window in front.
    let window = unsafe { GetForegroundWindow() };
    screens::is_filled_by(window).then(|| program_of(window))?
}

/// The name of the program that `window` belongs to, or `None` if Windows doesn't say.
fn program_of(window: HWND) -> Option<String> {
    let mut id = 0;
    // SAFETY: asks Windows for the number of the program. `id` is a valid place for the answer.
    // Without a window, it stays 0.
    unsafe { GetWindowThreadProcessId(window, &raw mut id) };
    let program = running().ok()?.into_iter().find(|p| p.id == id)?;
    Some(program.name)
}

/// The name of the folder for the clips of a game. Windows doesn't allow every letter in it, so
/// "Call of Duty: Modern Warfare" becomes "Call of Duty Modern Warfare".
pub fn folder_name(game: &str) -> String {
    let allowed: String = game
        .chars()
        .filter(|&letter| clips::allowed_in_name(letter))
        .collect();
    // Games from `extra_games` are called after their program, like "MyGame.exe".
    let name = allowed.strip_suffix(".exe").unwrap_or(&allowed);
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() { "Other" } else { name }.to_string()
}

/// The names of all programs running right now, for example `["explorer.exe", "cs2.exe"]`.
pub fn running_programs() -> std::io::Result<Vec<String>> {
    Ok(running()?.into_iter().map(|program| program.name).collect())
}

/// The process numbers of the running programs called one of `programs`. Capital letters don't
/// matter, just like in Windows.
pub fn running_ids(programs: &[String]) -> std::io::Result<Vec<u32>> {
    let wanted = |name: &str| {
        programs
            .iter()
            .any(|program| program.eq_ignore_ascii_case(name))
    };
    Ok(running()?
        .into_iter()
        .filter(|program| wanted(&program.name))
        .map(|program| program.id)
        .collect())
}

/// The process number of the running program called one of `names` that started the others with
/// those names. Programs like Discord run several times: one main program and its helpers.
pub fn main_program(names: &[impl AsRef<str>]) -> std::io::Result<Option<u32>> {
    Ok(first_of(&running()?, names))
}

fn first_of(running: &[Program], names: &[impl AsRef<str>]) -> Option<u32> {
    let wanted = |program: &&Program| {
        let same = |name: &str| name.eq_ignore_ascii_case(&program.name);
        names.iter().any(|name| same(name.as_ref()))
    };
    let family: Vec<&Program> = running.iter().filter(wanted).collect();
    // Not just the one that no other started: Windows can give the number of a closed program, like
    // the updater that started Discord, to a helper. Then that helper seems to have started Discord.
    let helpers = |id: u32| family.iter().filter(|program| program.parent == id).count();
    let first = family
        .iter()
        .min_by_key(|program| Reverse(helpers(program.id)));
    first.map(|program| program.id)
}

/// A program that is running right now.
struct Program {
    name: String,
    /// Its process number.
    id: u32,
    /// The process number of the program that started it.
    parent: u32,
}

/// Every program running right now.
fn running() -> std::io::Result<Vec<Program>> {
    // SAFETY: asks Windows for a list of running programs. Both arguments are plain numbers.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }

    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).map_err(std::io::Error::other)?,
        ..Default::default()
    };
    let mut programs = Vec::new();
    // SAFETY: `snapshot` is valid until we close it below, and `entry` is a valid place
    // for Windows to write to, with its size filled in as Windows requires.
    let mut more = unsafe { Process32FirstW(snapshot, &raw mut entry) };
    while more != 0 {
        // The name is in a fixed-size box; a zero marks where it ends.
        let name = &entry.szExeFile;
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        programs.push(Program {
            name: String::from_utf16_lossy(&name[..end]),
            id: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
        });
        // SAFETY: same as above.
        more = unsafe { Process32NextW(snapshot, &raw mut entry) };
    }
    // SAFETY: we opened `snapshot` above and don't use it after this.
    unsafe { CloseHandle(snapshot) };
    Ok(programs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(ToString::to_string).collect()
    }

    // Guards games.json, so a typo in a contribution is caught by `cargo test`.
    #[test]
    fn game_list_is_valid() {
        let games = list(&[]).unwrap();
        assert!(games.iter().any(|game| game.name == "VALORANT"));

        let mut seen = std::collections::HashSet::new();
        for game in &games {
            assert_ne!(game.name, "");
            assert_ne!(game.programs.len(), 0, "{} needs a program name", game.name);
            for program in &game.programs {
                let lower = program.to_ascii_lowercase();
                assert!(
                    lower.strip_suffix(".exe").is_some() && !lower.contains(['\\', '/']),
                    "{program} should be just a file name that ends in .exe"
                );
                assert!(seen.insert(lower), "{program} is in the list twice");
            }
        }
    }

    #[test]
    fn finds_a_running_game() {
        let games = list(&strings(&["MyGame.exe"])).unwrap();
        let find = |running: &[&str]| {
            find_running(&games, &strings(running), "").map(|game| game.name.as_str())
        };
        assert_eq!(find(&["explorer.exe", "CS2.EXE"]), Some("Counter-Strike 2"));
        assert_eq!(find(&["mygame.exe"]), Some("MyGame.exe"));
        assert_eq!(find(&["explorer.exe", "notcs2.exe"]), None);
    }

    #[test]
    fn your_own_game_is_found_however_you_wrote_it() {
        for text in [
            "MyGame.exe",
            "MyGame",
            " mygame.EXE ",
            "C:\\Games\\My Game\\MyGame.exe",
            "\"C:/Games/MyGame.exe\"",
        ] {
            let games = list(&strings(&[text])).unwrap();
            let found = find_running(&games, &strings(&["MyGame.exe"]), "");
            let folder = found.map(|game| folder_name(&game.name).to_lowercase());
            assert_eq!(folder.as_deref(), Some("mygame"), "{text}");
        }
        // Dots and other letters in the name are fine, and an empty line is no game.
        assert_eq!(program_name("Game 2.0").as_deref(), Some("Game 2.0.exe"));
        assert_eq!(program_name("ゲーム").as_deref(), Some("ゲーム.exe"));
        for nothing in ["", "  ", "C:\\Games\\", ".exe"] {
            assert_eq!(program_name(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn a_known_game_stays_the_same_if_you_add_it_too() {
        let games = list(&strings(&["robloxplayerbeta", "MyGame"])).unwrap();
        assert_eq!(games.len(), list(&[]).unwrap().len() + 1);
        let roblox = find_running(&games, &strings(&["RobloxPlayerBeta.exe"]), "").unwrap();
        assert_eq!(roblox.name, "Roblox");
        assert!(roblox.needs_window);
        assert!(!games.last().unwrap().needs_window); // MyGame
    }

    #[test]
    fn a_second_game_only_counts_once_the_first_one_closes() {
        let games = list(&strings(&["A.exe", "B.exe"])).unwrap();
        let find = |running: &[&str], playing: &str| {
            find_running(&games, &strings(running), playing).map(|game| game.name.as_str())
        };
        // Also if the second game is earlier in the list.
        assert_eq!(find(&["A.exe", "B.exe"], "B.exe"), Some("B.exe"));
        assert_eq!(find(&["A.exe", "B.exe"], "A.exe"), Some("A.exe"));
        assert_eq!(find(&["A.exe"], "B.exe"), Some("A.exe"));
        assert_eq!(find(&["A.exe", "B.exe"], "your screen"), Some("A.exe"));
        assert_eq!(find(&["explorer.exe"], "A.exe"), None);
    }

    #[test]
    fn every_game_gets_a_folder_that_windows_allows() {
        assert_eq!(folder_name("VALORANT"), "VALORANT");
        assert_eq!(
            folder_name("Call of Duty: Modern Warfare"),
            "Call of Duty Modern Warfare"
        );
        assert_eq!(folder_name("MyGame.exe"), "MyGame");
        assert_eq!(folder_name("..\\.."), "Other"); // never a folder outside the clips folder

        // Two games in the same folder would be confusing.
        let folders: std::collections::HashSet<String> = list(&[])
            .unwrap()
            .iter()
            .map(|game| folder_name(&game.name).to_lowercase())
            .collect();
        assert_eq!(folders.len(), list(&[]).unwrap().len());
    }

    #[test]
    fn the_main_program_is_the_one_that_started_the_others() {
        let program = |name: &str, id, parent| Program {
            name: name.to_string(),
            id,
            parent,
        };
        let running = [
            program("explorer.exe", 1, 0),
            program("Discord.exe", 7, 5), // a helper
            program("discord.exe", 5, 1),
            program("Discord.exe", 9, 5),
            program("DiscordSystemHelper.exe", 3, 1),
        ];
        let names = ["Discord.exe", "DiscordPTB.exe"];
        assert_eq!(first_of(&running, &names), Some(5));
        assert_eq!(first_of(&running[..1], &names), None);

        // The updater (7) started Discord (5) and closed. Then a helper got its number.
        let running = [
            program("Discord.exe", 5, 7),
            program("Discord.exe", 7, 5),
            program("Discord.exe", 9, 5),
        ];
        assert_eq!(first_of(&running, &names), Some(5));
        // Without helpers, it is the first one.
        assert_eq!(first_of(&running[..1], &names), Some(5));
    }

    #[test]
    fn sees_this_test_running() {
        let me = std::env::current_exe().unwrap();
        let my_name = me.file_name().unwrap().to_string_lossy().to_string();
        assert!(running_programs().unwrap().contains(&my_name));
    }
}
