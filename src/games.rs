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

use serde::Deserialize;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

/// The list of known games, built into hermium.exe.
const KNOWN_GAMES: &str = include_str!("../games.json");

/// One game in the list.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Game {
    /// The name shown to people, for example "Counter-Strike 2".
    pub name: String,
    /// The program names it can run as, for example "cs2.exe".
    pub programs: Vec<String>,
}

/// The known games plus the person's own (`extra_games` in settings.json).
pub fn list(extra_games: &[String]) -> Result<Vec<Game>, serde_json::Error> {
    let mut games: Vec<Game> = serde_json::from_str(KNOWN_GAMES)?;
    games.extend(extra_games.iter().map(|program| Game {
        name: program.clone(),
        programs: vec![program.clone()],
    }));
    Ok(games)
}

/// The first game in `games` that is among the running programs, if any.
/// Capital letters don't matter, just like in Windows.
pub fn find_running<'a>(games: &'a [Game], running: &[String]) -> Option<&'a Game> {
    games.iter().find(|game| {
        game.programs
            .iter()
            .any(|program| running.iter().any(|r| r.eq_ignore_ascii_case(program)))
    })
}

/// The names of all programs running right now, for example `["explorer.exe", "cs2.exe"]`.
pub fn running_programs() -> std::io::Result<Vec<String>> {
    // SAFETY: asks Windows for a list of running programs. Both arguments are plain numbers.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }

    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).map_err(std::io::Error::other)?,
        ..Default::default()
    };
    let mut names = Vec::new();
    // SAFETY: `snapshot` is valid until we close it below, and `entry` is a valid place
    // for Windows to write to, with its size filled in as Windows requires.
    let mut more = unsafe { Process32FirstW(snapshot, &raw mut entry) };
    while more != 0 {
        // The name is in a fixed-size box; a zero marks where it ends.
        let name = &entry.szExeFile;
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        names.push(String::from_utf16_lossy(&name[..end]));
        // SAFETY: same as above.
        more = unsafe { Process32NextW(snapshot, &raw mut entry) };
    }
    // SAFETY: we opened `snapshot` above and don't use it after this.
    unsafe { CloseHandle(snapshot) };
    Ok(names)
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
            find_running(&games, &strings(running)).map(|game| game.name.as_str())
        };
        assert_eq!(find(&["explorer.exe", "CS2.EXE"]), Some("Counter-Strike 2"));
        assert_eq!(find(&["mygame.exe"]), Some("MyGame.exe"));
        assert_eq!(find(&["explorer.exe", "notcs2.exe"]), None);
    }

    #[test]
    fn sees_this_test_running() {
        let me = std::env::current_exe().unwrap();
        let my_name = me.file_name().unwrap().to_string_lossy().to_string();
        assert!(running_programs().unwrap().contains(&my_name));
    }
}
