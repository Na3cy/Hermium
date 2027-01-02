//! What the tray icon says when you point at it: whether Hermium records, and how much of a
//! clip is ready.

use crate::sound::Moment;
use std::time::Duration;

/// What Hermium is doing right now.
#[derive(Debug, Clone, Copy)]
pub enum Status<'a> {
    /// No game runs. `clip` is whether the last game can still be saved.
    Waiting { clip: bool },
    /// The recording starts again in a moment, after a crash or with the screen's new size.
    Restarting,
    /// You paused the recording with the hotkey.
    Paused,
    /// The recording can't go on. Hermium quits after its error message is closed.
    Stopped,
    /// Recording `what`. `seconds` is how much was recorded, or `None` if nothing can be saved yet.
    Recording { what: &'a str, seconds: Option<f64> },
    /// Also keeping everything for a long recording, for `minutes` already.
    LongRecording { what: &'a str, minutes: u64 },
}

impl<'a> Status<'a> {
    /// Recording `what`. `start` is when the first picture was recorded, if there is one yet, and
    /// `long` is how long a long recording runs, if there is one.
    pub fn recording(what: &'a str, start: Option<Moment>, long: Option<Duration>) -> Status<'a> {
        if let Some(long) = long {
            let minutes = long.as_secs() / 60;
            return Status::LongRecording { what, minutes };
        }
        let seconds = start.map(|start| Moment::now().seconds_since(start));
        Status::Recording { what, seconds }
    }

    /// No game runs, or you paused the recording. `start` belongs to the last recording, if there was
    /// one.
    pub fn waiting(start: Option<Moment>, paused: bool) -> Status<'a> {
        if paused {
            return Status::Paused;
        }
        Status::Waiting {
            clip: start.is_some(),
        }
    }

    /// The status in words, at most two lines. `length` is how many seconds a normal clip has.
    pub fn text(self, length: u32) -> String {
        match self {
            Status::Waiting { clip: false } => "Hermium: waiting for a game".to_string(),
            Status::Waiting { clip: true } => {
                "Hermium: waiting for a game\nThe last clip can still be saved".to_string()
            }
            Status::Restarting => "Hermium: starting again".to_string(),
            Status::Paused => "Hermium: paused, not recording".to_string(),
            Status::Stopped => "Hermium: not recording".to_string(),
            Status::Recording { what, seconds } => {
                let ready = match seconds {
                    None => "Nothing to save yet".to_string(),
                    Some(seconds) if seconds >= f64::from(length) => {
                        format!("The last {length} seconds are ready")
                    }
                    // Rounded down, so it never promises more than there is.
                    Some(seconds) => format!("{:.0} of {length} seconds ready", seconds.floor()),
                };
                format!("Hermium: recording {what}\n{ready}")
            }
            Status::LongRecording { what, minutes } => {
                format!("Hermium: recording {what}\nLong recording: {minutes} min")
            }
        }
    }
}

/// Adds that your microphone is off, because that is easy to forget. Right after the first line:
/// Windows cuts the end off if the name of the game is long.
pub fn with_microphone_off(text: &str) -> String {
    let (first, rest) = text.split_at(text.find('\n').unwrap_or(text.len()));
    format!("{first}\nYour microphone is off{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recording(seconds: Option<f64>) -> String {
        let what = "VALORANT on the main screen";
        Status::Recording { what, seconds }.text(60)
    }

    #[test]
    fn says_how_much_is_ready() {
        let first = "Hermium: recording VALORANT on the main screen\n";
        assert_eq!(recording(None), format!("{first}Nothing to save yet"));
        assert_eq!(
            recording(Some(42.9)),
            format!("{first}42 of 60 seconds ready")
        );
        assert_eq!(
            recording(Some(59.9)),
            format!("{first}59 of 60 seconds ready")
        );
        assert_eq!(
            recording(Some(60.0)),
            format!("{first}The last 60 seconds are ready")
        );
        assert_eq!(recording(Some(9000.0)), recording(Some(60.0)));
    }

    #[test]
    fn says_that_the_microphone_is_off_before_how_much_is_ready() {
        assert_eq!(
            with_microphone_off(&recording(None)),
            "Hermium: recording VALORANT on the main screen\nYour microphone is off\nNothing to save yet"
        );
        assert_eq!(
            with_microphone_off("Hermium: waiting for a game"),
            "Hermium: waiting for a game\nYour microphone is off"
        );
    }

    #[test]
    fn says_how_long_a_long_recording_is() {
        let what = "VALORANT";
        let text = Status::LongRecording { what, minutes: 12 }.text(60);
        assert_eq!(text, "Hermium: recording VALORANT\nLong recording: 12 min");
    }

    #[test]
    fn says_whether_the_last_game_can_still_be_saved() {
        let nothing = Status::Waiting { clip: false }.text(60);
        assert_eq!(nothing, "Hermium: waiting for a game");
        let clip = Status::Waiting { clip: true }.text(60);
        assert_eq!(clip, format!("{nothing}\nThe last clip can still be saved"));
    }
}
