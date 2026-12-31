//! Telling you when there is a new version of Hermium.
//!
//! Once a day, Hermium asks GitHub for the list of releases, like your browser does when you open the
//! page. It sends nothing about you or your clips. It never downloads or installs anything by itself:
//! the tray menu gets a line that opens the page with the new version.
//!
//! It asks with `curl`, a small program that is part of Windows. Hermium would keep Windows' own code
//! for the internet in memory all the time, but `curl` is gone after a second.

use crate::{log, tray};
use serde::Deserialize;
use std::num::ParseIntError;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// The newest releases, for programs.
const LIST: &str = "https://api.github.com/repos/Novoah/Hermium/releases?per_page=10";
/// The same for people.
pub const PAGE: &str = "https://github.com/Novoah/Hermium/releases";
/// How often to see if there is something to do. Also how long after the start the first time is, so
/// your PC can connect to the internet first.
const CHECK: Duration = Duration::from_secs(60);
/// How long to wait before asking GitHub again.
const DAY: Duration = Duration::from_hours(24);
/// The same if it didn't work, for example without internet.
const HOUR: Duration = Duration::from_hours(1);

/// Whether you want to know about new versions, the setting `tell_new_version`.
static WANTED: AtomicBool = AtomicBool::new(false);
static FOUND: Mutex<Option<Found>> = Mutex::new(None);

/// A version that is newer than this one.
struct Found {
    version: String,
    /// Whether you saw the popup about it.
    told: bool,
}

/// What can go wrong while asking GitHub.
#[derive(Debug, thiserror::Error)]
enum LookError {
    #[error("could not start curl: {0}")]
    Start(#[from] std::io::Error),
    #[error("{0}")]
    Curl(String),
    #[error("GitHub sent something else than a list of releases: {0}")]
    Json(#[from] serde_json::Error),
}

/// Starts or stops looking, to match the setting.
pub fn use_setting(wanted: bool) {
    WANTED.store(wanted, Ordering::Relaxed);
}

/// Looks for a new version from now on, in the background.
pub fn watch() {
    std::thread::spawn(|| {
        let mut next = Instant::now();
        loop {
            std::thread::sleep(CHECK);
            if !WANTED.load(Ordering::Relaxed) {
                continue;
            }
            if Instant::now() >= next {
                next = Instant::now() + if look() { DAY } else { HOUR };
            }
            if found().as_ref().is_some_and(|found| !found.told) {
                tray::send_to_main(crate::TELL_NEW_VERSION);
            }
        }
    });
}

/// The new version for the tray menu, if there is one and you want to know.
pub fn to_get() -> Option<String> {
    let wanted = WANTED.load(Ordering::Relaxed);
    let found = found().as_ref().map(|found| found.version.clone());
    found.filter(|_| wanted)
}

/// Remembers that you saw the popup, also after Hermium starts again.
pub fn told() {
    if let Some(found) = found().as_mut() {
        found.told = true;
        // If this fails, you only see the popup once more.
        let _ = std::fs::write(told_file(), &found.version);
    }
}

fn found() -> MutexGuard<'static, Option<Found>> {
    FOUND.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The last version you saw the popup about.
fn told_file() -> PathBuf {
    log::folder().join("new-version.txt")
}

/// Asks GitHub once. Returns false if that didn't work.
fn look() -> bool {
    let newest = match ask().and_then(|list| newer(&list, env!("CARGO_PKG_VERSION"))) {
        Ok(newest) => newest,
        Err(error) => {
            log::say(&format!("Could not look for a new version: {error}"));
            return false;
        }
    };
    let Some(version) = newest else {
        return true;
    };
    let mut found = found();
    if found.as_ref().is_none_or(|found| found.version != version) {
        log::say(&format!("Hermium {version} is out."));
        let told = std::fs::read_to_string(told_file()).is_ok_and(|told| told == version);
        *found = Some(Found { version, told });
    }
    true
}

/// The list of releases, as GitHub sends it.
fn ask() -> Result<Vec<u8>, LookError> {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let curl = Path::new(&windows).join("System32\\curl.exe");
    let answer = Command::new(curl)
        .arg("--disable") // don't use the person's own curl settings
        .args(["--silent", "--show-error", "--fail", "--location"])
        .args(["--proto", "=https", "--max-time", "20"])
        .arg(LIST)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if answer.status.success() {
        Ok(answer.stdout)
    } else {
        let problem = String::from_utf8_lossy(&answer.stderr);
        Err(LookError::Curl(problem.trim().to_string()))
    }
}

/// One release, with only what we need from it.
#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

/// The newest version in GitHub's `list`, if it is newer than `current`.
fn newer(list: &[u8], current: &str) -> Result<Option<String>, LookError> {
    let releases: Vec<Release> = serde_json::from_slice(list)?;
    let Ok(current) = current.parse::<Version>() else {
        return Ok(None); // built by somebody with a version we don't know
    };
    let versions = releases.iter().filter_map(|release| {
        let name = release.tag_name.strip_prefix('v')?;
        Some((name.parse::<Version>().ok()?, name))
    });
    let newest = versions
        .filter(|(version, _)| *version > current && (current.is_beta() || !version.is_beta()))
        .max_by_key(|(version, _)| *version);
    Ok(newest.map(|(_, name)| name.to_string()))
}

/// A version like `0.1.0-beta.6` or `1.2.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    numbers: [u32; 3],
    /// The number of the beta, or `FINISHED`.
    beta: u32,
}

/// A finished version is newer than all its betas.
const FINISHED: u32 = u32::MAX;

impl Version {
    fn is_beta(self) -> bool {
        self.beta != FINISHED
    }
}

impl FromStr for Version {
    type Err = ParseIntError;

    fn from_str(text: &str) -> Result<Version, ParseIntError> {
        let (numbers, beta) = match text.split_once("-beta.") {
            Some((numbers, beta)) => (numbers, beta.parse()?),
            None => (text, FINISHED),
        };
        let mut parts = numbers.splitn(3, '.');
        let mut next = || parts.next().unwrap_or_default().parse();
        Ok(Version {
            numbers: [next()?, next()?, next()?],
            beta,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What GitHub sends, with only the parts that matter here.
    fn list(tags: &[&str]) -> Vec<u8> {
        let release = |tag: &&str| format!(r#"{{ "tag_name": "{tag}", "draft": false }}"#);
        let releases: Vec<String> = tags.iter().map(release).collect();
        format!("[{}]", releases.join(",")).into_bytes()
    }

    #[test]
    fn finds_the_newest_version() {
        let tags = ["v0.1.0-beta.9", "v0.1.0-beta.10", "v0.1.0-beta.2", "test"];
        let newest = |current| newer(&list(&tags), current).unwrap();
        assert_eq!(newest("0.1.0-beta.6").as_deref(), Some("0.1.0-beta.10"));
        assert_eq!(newest("0.1.0-beta.10"), None);
        assert_eq!(newest("0.1.0"), None); // newer than all its betas
        assert_eq!(newest("my-own"), None);
    }

    #[test]
    fn betas_are_only_for_people_with_a_beta() {
        let tags = list(&["v1.1.0-beta.1", "v1.0.1", "v1.0.0"]);
        let newest = |current| newer(&tags, current).unwrap();
        assert_eq!(newest("1.0.0").as_deref(), Some("1.0.1"));
        assert_eq!(newest("1.0.0-beta.3").as_deref(), Some("1.1.0-beta.1"));
    }

    #[test]
    fn an_odd_answer_is_a_problem_and_not_a_crash() {
        assert!(newer(b"<html>", "0.1.0").is_err());
        assert_eq!(newer(b"[]", "0.1.0").unwrap(), None);
        for odd in [
            "",
            "1",
            "1.2",
            "1.2.x",
            "1.2.3.4",
            "1.2.3-rc.1",
            "1.2.3-beta.x",
        ] {
            assert!(odd.parse::<Version>().is_err(), "{odd}");
        }
    }
}
