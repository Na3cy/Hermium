//! What new clips are called.
//!
//! You choose it with the `clip_name` setting, for example `{game} {date} {time}`. The words between
//! `{` and `}` are filled in when a clip is saved, and the rest stays as you wrote it.

use crate::clips;

/// What clips are called if you don't choose anything else.
pub const DEFAULT: &str = "{game} {date} {time}";
/// How long `clip_name` can be. Windows allows 255 letters for a whole file name, and the name of the
/// game and endings like `-trimmed` have to fit too.
const LONGEST: usize = 100;

/// What can be wrong with the `clip_name` setting.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ClipNameError {
    #[error("clip_name can't have {{{0}}} in it. Use {{game}}, {{date}} and {{time}}")]
    Unknown(String),
    #[error("clip_name needs {{date}} and {{time}}, so every clip gets its own name")]
    NoTime,
    #[error("clip_name needs {{game}}, so it can't be the name of a video from another program")]
    NoGame,
    #[error("clip_name can't have any of these: \\ / : * ? \" < > |")]
    BadLetter,
    #[error("clip_name can't start with a space, or end with a space, a dot or \"-small\"")]
    BadEdge,
    #[error("clip_name can be at most {LONGEST} letters long")]
    TooLong,
}

/// One part of the name.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    /// The same in every clip.
    Text(String),
    /// The folder of the game, or `Clip` if there is none.
    Game,
    /// Like `2026-12-22`.
    Date,
    /// Like `14-20-55`.
    Time,
}

/// The parts of the `clip_name` setting, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipName(Vec<Part>);

impl Default for ClipName {
    /// The same as `DEFAULT`.
    fn default() -> ClipName {
        let space = || Part::Text(" ".to_string());
        ClipName(vec![Part::Game, space(), Part::Date, space(), Part::Time])
    }
}

impl ClipName {
    /// Reads text like `{game} {date} {time}`, and checks that Windows allows such names.
    pub fn parse(text: &str) -> Result<ClipName, ClipNameError> {
        if text.chars().count() > LONGEST {
            return Err(ClipNameError::TooLong);
        }
        let mut parts = Vec::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once('{') {
            let (word, after) = after
                .split_once('}')
                .ok_or_else(|| ClipNameError::Unknown(after.to_string()))?;
            if !before.is_empty() {
                parts.push(Part::Text(before.to_string()));
            }
            parts.push(match word {
                "game" => Part::Game,
                "date" => Part::Date,
                "time" => Part::Time,
                _ => return Err(ClipNameError::Unknown(word.to_string())),
            });
            rest = after;
        }
        if !rest.is_empty() {
            parts.push(Part::Text(rest.to_string()));
        }

        let texts = parts.iter().filter_map(|part| match part {
            Part::Text(text) => Some(text),
            _ => None,
        });
        if !texts
            .flat_map(|text| text.chars())
            .all(clips::allowed_in_name)
        {
            return Err(ClipNameError::BadLetter);
        }
        // Windows drops a space or a dot at the end. And Hermium takes a clip that ends with
        // "-small" for the small version of another one.
        if text.starts_with(' ')
            || text.ends_with([' ', '.'])
            || text.to_lowercase().ends_with(clips::SMALL)
        {
            return Err(ClipNameError::BadEdge);
        }
        // They also tell the storage limit which clips still have a name from Hermium.
        if !parts.contains(&Part::Date) || !parts.contains(&Part::Time) {
            return Err(ClipNameError::NoTime);
        }
        // OBS names its videos `2026-12-22 14-20-55` or `Replay 2026-12-22 14-20-55`. If clips could
        // have such names too, the storage limit would delete the ones of OBS in the same folder.
        if !parts.contains(&Part::Game) {
            return Err(ClipNameError::NoGame);
        }
        Ok(ClipName(parts))
    }

    /// The name for a clip of `game` saved at `now`, which looks like `2026-12-22 14-20-55` (see
    /// `log::now_for_file_name`).
    pub fn fill(&self, game: &str, now: &str) -> String {
        let (date, time) = now.split_once(' ').unwrap_or((now, ""));
        self.0
            .iter()
            .map(|part| match part {
                Part::Text(text) => text,
                Part::Game => game,
                Part::Date => date,
                Part::Time => time,
            })
            .collect()
    }

    /// If `name` is one that `fill` makes for `game`, returns what comes after it, like `-trimmed`.
    /// Capital letters don't matter, just like in Windows.
    pub fn ending<'a>(&self, name: &'a str, game: &str) -> Option<&'a str> {
        self.0.iter().try_fold(name, |rest, part| match part {
            Part::Text(text) => after(rest, text),
            Part::Game => after(rest, game),
            Part::Date => after_numbers(rest, "0000-00-00"),
            Part::Time => after_numbers(rest, "00-00-00"),
        })
    }
}

/// What comes after `start` in `name`, or `None` if it starts with something else.
fn after<'a>(name: &'a str, start: &str) -> Option<&'a str> {
    let (first, rest) = name.split_at_checked(start.len())?;
    first.eq_ignore_ascii_case(start).then_some(rest)
}

/// What comes after the date or time that `name` starts with. `form` has a 0 for every number.
fn after_numbers<'a>(name: &'a str, form: &str) -> Option<&'a str> {
    let (first, rest) = name.split_at_checked(form.len())?;
    let fits = first.bytes().zip(form.bytes()).all(|(letter, form)| {
        if form == b'0' {
            letter.is_ascii_digit()
        } else {
            letter == form
        }
    });
    fits.then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-22 14-20-55";

    fn filled(text: &str) -> String {
        ClipName::parse(text).unwrap().fill("VALORANT", NOW)
    }

    #[test]
    fn fills_in_the_game_and_the_time() {
        assert_eq!(filled(DEFAULT), "VALORANT 2026-12-22 14-20-55");
        assert_eq!(
            filled("{date}_{time}_{game}"),
            "2026-12-22_14-20-55_VALORANT"
        );
        assert_eq!(
            filled("Yo's {game} ({time}, {date})"),
            "Yo's VALORANT (14-20-55, 2026-12-22)"
        );
    }

    #[test]
    fn the_default_is_the_same_in_both_places() {
        assert_eq!(ClipName::parse(DEFAULT), Ok(ClipName::default()));
    }

    #[test]
    fn says_what_is_wrong_with_a_name() {
        let unknown = |word: &str| ClipNameError::Unknown(word.to_string());
        let too_long = format!("{}{DEFAULT}", "a".repeat(LONGEST));
        for (text, problem) in [
            ("{gmae} {date} {time}", unknown("gmae")),
            ("{date} {time} {", unknown("")),
            ("", ClipNameError::NoTime),
            ("{game}", ClipNameError::NoTime),
            ("{game} {date}", ClipNameError::NoTime),
            ("{date} {time}", ClipNameError::NoGame), // like OBS
            ("Replay {date} {time}", ClipNameError::NoGame),
            ("{game}\\{date} {time}", ClipNameError::BadLetter),
            ("{date} {time}?", ClipNameError::BadLetter),
            (" {date} {time}", ClipNameError::BadEdge),
            ("{date} {time} ", ClipNameError::BadEdge),
            ("{date} {time}.", ClipNameError::BadEdge),
            ("{date} {time}-Small", ClipNameError::BadEdge),
            (&too_long, ClipNameError::TooLong),
        ] {
            assert_eq!(ClipName::parse(text), Err(problem), "{text}");
        }
        assert_eq!(
            unknown("gmae").to_string(),
            "clip_name can't have {gmae} in it. Use {game}, {date} and {time}"
        );
    }

    #[test]
    fn recognizes_the_names_it_made() {
        for text in [
            DEFAULT,
            "{date}_{time}_{game}",
            "{time} é {game} {date}!",
            "{game}{date}{time}",
        ] {
            let name = ClipName::parse(text).unwrap();
            let made = name.fill("VALORANT", NOW);
            assert_eq!(name.ending(&made, "VALORANT"), Some(""), "{text}");
            assert_eq!(name.ending(&made, "Valorant"), Some(""), "{text}");
            let trimmed = format!("{made}-trimmed");
            assert_eq!(name.ending(&trimmed, "VALORANT"), Some("-trimmed"));
            assert_eq!(name.ending("My best ace", "VALORANT"), None, "{text}");
            assert_eq!(name.ending("", "VALORANT"), None, "{text}");
        }
        let name = ClipName::default();
        let other_game = "Minecraft 2026-12-22 14-20-55";
        assert_eq!(name.ending(other_game, "VALORANT"), None);
        assert_eq!(
            name.ending("VALORANT 2026-12-22 14:20:55", "VALORANT"),
            None
        );
        assert_eq!(
            name.ending("VALORANT 2026-12-2é 14-20-55", "VALORANT"),
            None
        );
    }
}
