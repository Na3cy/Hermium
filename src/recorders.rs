//! Noticing another recorder that is open next to Hermium.
//!
//! Two recorders at once need more memory, and the same hotkey only works in one of them. Many people
//! forget that the other one still starts with Windows. So Hermium says it, once for each recorder. It
//! never closes one: some people need both, for example to stream with OBS.

use crate::log;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

/// The recorders it looks for: the name for people, and the program that does the recording.
const RECORDERS: &[(&str, &str)] = &[("Medal", "MedalEncoder.exe"), ("OBS", "obs64.exe")];
/// How many checks in a row it has to be open: about 20 seconds. So the popup about Hermium's own
/// start is gone by then.
const LONG_ENOUGH: u32 = 10;

/// What was seen since Hermium started.
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

#[derive(Debug, Default)]
struct Seen {
    /// At how many checks in a row a recorder was open that you don't know about yet.
    checks: u32,
    /// The recorders you were told about.
    told: Vec<String>,
}

/// Call this at every check while no game runs, or while Hermium doesn't look for games. Returns a
/// recorder that you should hear about now, and remembers that you did, also after Hermium starts
/// again.
pub fn to_tell(running: &[String]) -> Option<&'static str> {
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    let seen = seen.get_or_insert_with(|| {
        let told = std::fs::read_to_string(file()).unwrap_or_default();
        Seen {
            checks: 0,
            told: told.lines().map(String::from).collect(),
        }
    });
    let recorder = seen.check(running)?;
    if let Err(error) = std::fs::write(file(), seen.told.join("\n")) {
        log::problem(&format!(
            "warning: could not remember that you know about {recorder}: {error}"
        ));
    }
    Some(recorder)
}

impl Seen {
    fn check(&mut self, running: &[String]) -> Option<&'static str> {
        let is_open = |program: &str| {
            running
                .iter()
                .any(|name| name.eq_ignore_ascii_case(program))
        };
        let is_new = |recorder: &str| !self.told.iter().any(|told| told == recorder);
        let found = RECORDERS
            .iter()
            .find(|(recorder, program)| is_new(recorder) && is_open(program));
        let Some((recorder, _)) = found else {
            self.checks = 0;
            return None;
        };
        self.checks += 1;
        if self.checks < LONG_ENOUGH {
            return None;
        }
        self.checks = 0;
        self.told.push((*recorder).to_string());
        Some(recorder)
    }
}

/// The recorders you were told about, one per line.
fn file() -> PathBuf {
    log::folder().join("other-recorders.txt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_it_once_for_each_recorder() {
        let open = |programs: &[&str]| programs.iter().map(ToString::to_string).collect::<Vec<_>>();
        let both = open(&["explorer.exe", "obs64.exe", "medalencoder.exe"]);
        let mut seen = Seen::default();
        let mut told = Vec::new();
        for check in 1..=40 {
            if let Some(recorder) = seen.check(&both) {
                told.push((check, recorder));
            }
        }
        assert_eq!(told, [(10, "Medal"), (20, "OBS")]);
    }

    #[test]
    fn a_recorder_that_closes_again_is_fine() {
        let obs = vec!["obs64.exe".to_string()];
        let mut seen = Seen::default();
        for _ in 0..5 {
            for _ in 1..LONG_ENOUGH {
                assert_eq!(seen.check(&obs), None);
            }
            assert_eq!(seen.check(&[]), None);
        }
        // Medal's window alone doesn't record.
        let medal = vec!["Medal.exe".to_string()];
        assert!((0..40).all(|_| seen.check(&medal).is_none()));
    }
}
