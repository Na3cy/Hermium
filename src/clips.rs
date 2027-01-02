//! The clips on your PC: finding them in the clips folder, and giving them another name.

use crate::clip_name::ClipName;
use crate::{clip_list, log, shrink};
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

/// How the name of a clip or a small version ends while it is still being made, see
/// `shrink::unfinished_name`.
const UNFINISHED: &str = ".mp4.unfinished";

/// How the name of a screenshot ends.
const PICTURE: &str = "png";

/// The first word of the name of a clip that is not from a game.
pub const NO_GAME: &str = "Clip";

/// How the name of a small version for Discord ends.
pub const SMALL: &str = "-small";

/// A video or a screenshot in the clips folder. If the file changes, it counts as a different clip,
/// so the clip list knows that it needs a new picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub path: PathBuf,
    /// In bytes.
    pub size: u64,
    pub saved: SystemTime,
    /// The folder it is in, if that is not the clips folder itself. Hermium makes one per game.
    pub game: Option<String>,
}

/// Why a clip did not get its new name.
#[derive(Debug, thiserror::Error)]
pub enum RenameError {
    #[error("a name can't be empty, end with a dot, or have any of these: \\ / : * ? \" < > |")]
    BadName,
    #[error("there already is a file with that name")]
    Taken,
    #[error("there still is a small version of an older clip with that name")]
    SmallTaken,
    #[error("the small version of the clip {0} gets that name")]
    ForSmall(String),
    #[error("{0}")]
    Windows(#[from] std::io::Error),
}

/// Which clips to show. The usual one shows them all.
#[derive(Debug, Default)]
pub struct Filter {
    /// Every word in here must be in the name or the game of a clip.
    pub search: String,
    /// Only clips of this game, or `None` for all games.
    pub game: Option<String>,
}

impl Filter {
    /// Whether `clip` is one to show. Capital letters don't matter.
    pub fn shows(&self, clip: &Clip) -> bool {
        if self.game.is_some() && self.game != clip.game {
            return false;
        }
        let game = clip.game.as_deref().unwrap_or_default();
        let text = format!("{} {game}", name(&clip.path)).to_lowercase();
        let search = self.search.to_lowercase();
        search.split_whitespace().all(|word| text.contains(word))
    }

    /// Goes back to all games when the chosen game has no clips left.
    pub fn forget_empty_game(&mut self, clips: &[Clip]) {
        if clips.iter().all(|clip| clip.game != self.game) {
            self.game = None;
        }
    }
}

/// The games that `clips` are from, each one once, in the order of the alphabet.
pub fn games(clips: &[Clip]) -> Vec<String> {
    let games: BTreeSet<&String> = clips.iter().filter_map(|clip| clip.game.as_ref()).collect();
    games.into_iter().cloned().collect()
}

/// All videos in the clips folder and in the folders of the games, the newest first.
pub fn list(folder: &Path) -> Vec<Clip> {
    files_of(folder, "mp4")
}

/// The same for the screenshots, and for the pictures you saved in the trim window.
pub fn screenshots(folder: &Path) -> Vec<Clip> {
    files_of(folder, PICTURE)
}

/// Whether this is a screenshot, and not a video.
pub fn is_picture(file: &Path) -> bool {
    has_kind(file, PICTURE)
}

fn has_kind(file: &Path, kind: &str) -> bool {
    file.extension()
        .is_some_and(|end| end.eq_ignore_ascii_case(kind))
}

/// Everything that ends with this `kind`, in the clips folder and in the folders of the games.
fn files_of(folder: &Path, kind: &str) -> Vec<Clip> {
    let mut clips = files_in(folder, kind, None);
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if file.path().is_dir() {
            let game = file.file_name().to_string_lossy().into_owned();
            clips.extend(files_in(&file.path(), kind, Some(&game)));
        }
    }
    clips.sort_by(|a, b| b.saved.cmp(&a.saved).then_with(|| a.path.cmp(&b.path)));
    clips
}

/// The ones in just this folder. A folder that can't be read counts as empty.
fn files_in(folder: &Path, kind: &str, game: Option<&str>) -> Vec<Clip> {
    let Ok(files) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    files
        .filter_map(Result::ok)
        .filter_map(|file| {
            let (path, about) = (file.path(), file.metadata().ok()?);
            let is_one = about.is_file() && has_kind(&path, kind);
            is_one.then_some(Clip {
                path,
                size: about.len(),
                saved: about.modified().ok()?,
                game: game.map(String::from),
            })
        })
        .collect()
}

/// The clip in `folder` that was saved last. Small versions for Discord don't count.
pub fn newest(folder: &Path) -> Option<PathBuf> {
    let mut clips = list(folder).into_iter().map(|clip| clip.path);
    clips.find(|clip| !name(clip).ends_with(SMALL))
}

/// Deletes the oldest clips in `folder` for good, until the others are at most `limit` bytes
/// together. Not to the Recycle Bin, because files in there still take up space. `names` is what
/// clips are called now, see `clip_list::ours`.
pub fn make_room(folder: &Path, limit: u64, names: &ClipName) {
    let clips = match clip_list::ours(folder, names) {
        Ok(clips) => clips,
        // Better too many clips than a video that isn't from Hermium deleted.
        Err(error) => {
            log::problem(&format!(
                "warning: could not read the list of clips: {error}"
            ));
            return;
        }
    };
    for clip in over_limit(&clips, limit) {
        let name = name(&clip.path);
        match std::fs::remove_file(&clip.path) {
            Ok(()) => log::say(&format!("Over the storage limit, so {name} is deleted.")),
            // Probably open in another program. The next saved clip tries it again.
            Err(error) => log::problem(&format!("warning: could not delete {name}: {error}")),
        }
    }
}

/// Deletes the half-made clips that a crash or a power cut left in `folder` and in the folders of
/// the games. They aren't in **My clips...**, but they take up room. One that is still being made
/// stays: Windows doesn't let anyone delete a file while FFmpeg or Hermium has it open.
pub fn remove_leftovers(folder: &Path) {
    for file in leftovers(folder) {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        match std::fs::remove_file(&file) {
            Ok(()) => log::say(&format!("Deleted {name}, which was left half made.")),
            // Still being made, or gone already.
            Err(error)
                if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.cast_signed())
                    || error.kind() == ErrorKind::NotFound => {}
            Err(error) => log::problem(&format!("warning: could not delete {name}: {error}")),
        }
    }
}

/// The half-made clips in `folder` and in the folders of the games.
fn leftovers(folder: &Path) -> Vec<PathBuf> {
    let files_in = |folder: PathBuf| {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        files.map(|file| file.path())
    };
    let games = files_in(folder.to_path_buf()).filter(|path| path.is_dir());
    std::iter::once(folder.to_path_buf())
        .chain(games)
        .flat_map(files_in)
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            path.is_file() && name.to_lowercase().ends_with(UNFINISHED)
        })
        .collect()
}

/// The oldest clips that have to go, so the others are at most `limit` bytes together. `clips` has
/// the newest first, like `clip_list::ours` returns them. The newest one is always kept, even if it
/// is bigger than the limit.
fn over_limit(clips: &[Clip], limit: u64) -> Vec<&Clip> {
    let mut total = 0;
    clips
        .iter()
        .enumerate()
        .filter_map(|(place, clip)| {
            total += clip.size;
            (place > 0 && total > limit).then_some(clip)
        })
        .collect()
}

/// Whether Hermium made up the name of this clip, like `VALORANT 2026-12-22 14-20-55`, with
/// `-2`, `-trimmed` or `-small` after it. That is a name like `names`, or like the default ones. The
/// game must be the clip's game folder, or `Clip` outside a game folder. Names from older versions,
/// like `clip-1797720636`, count too. They always have 10 digits, so `clip-1` is a name you gave it.
///
/// If `names` has no game in it, only the default ones count: a video from another program can have
/// a name like `2026-12-22 14-20-55` too.
pub fn has_our_name(clip: &Clip, names: &ClipName) -> bool {
    let name = name(&clip.path);
    let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let endings_are_ours = |endings: &str| {
        endings
            .split('-')
            .all(|part| number(part) || part == "trimmed" || part == "small")
    };
    // Older versions: `clip-1797720636`, `clip-1797720636-2`, `clip-1797720636-trimmed-small`.
    if let Some(rest) = name.strip_prefix("clip-") {
        let seconds = rest.split('-').next().unwrap_or_default();
        if seconds.len() == 10 && number(seconds) && endings_are_ours(rest) {
            return true;
        }
    }
    let game = clip.game.as_deref().unwrap_or(NO_GAME);
    [names, &ClipName::default()]
        .into_iter()
        .filter(|names| names.has_game())
        .filter_map(|names| names.ending(&name, game))
        .any(|rest| rest.is_empty() || rest.strip_prefix('-').is_some_and(endings_are_ours))
}

/// The name of a clip, without its folder and without `.mp4`.
pub fn name(clip: &Path) -> String {
    let name = clip.file_stem().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Whether Windows allows this letter in the name of a file or folder.
pub fn allowed_in_name(letter: char) -> bool {
    !letter.is_control() && !"\\/:*?\"<>|".contains(letter)
}

/// The name of the clip that `small` is the small version of, or `None` if its name doesn't end with
/// `-small`, in capitals or not.
fn big_name(small: &str) -> Option<&str> {
    let (big, ending) = small.split_at_checked(small.len().checked_sub(SMALL.len())?)?;
    ending.eq_ignore_ascii_case(SMALL).then_some(big)
}

/// Gives a clip another name. Never replaces another file, and never takes the name of a deleted
/// clip if its small version is still there: shrinking this clip would replace that one. For the
/// same reason, it doesn't take the name that the small version of another clip gets. A screenshot
/// has no small version.
pub fn rename(clip: &Path, new: &str) -> Result<(), RenameError> {
    let new = new.trim();
    if new.is_empty() || new.ends_with('.') || !new.chars().all(allowed_in_name) {
        return Err(RenameError::BadName);
    }
    let is_picture = is_picture(clip);
    let kind = if is_picture { PICTURE } else { "mp4" };
    let path = clip.with_file_name(format!("{new}.{kind}"));
    // "Ace" and "ace" are the same file for Windows, so that is not another clip.
    let same_file = name(clip).to_lowercase() == new.to_lowercase();
    if !same_file && path.exists() {
        return Err(RenameError::Taken);
    }
    if is_picture {
        return Ok(std::fs::rename(clip, &path)?);
    }
    if !same_file && shrink::small_name(&path).exists() {
        return Err(RenameError::SmallTaken);
    }
    if let Some(big) = big_name(new)
        && !same_file
        && big.to_lowercase() != name(clip).to_lowercase()
        && clip.with_file_name(format!("{big}.mp4")).exists()
    {
        return Err(RenameError::ForSmall(big.to_string()));
    }
    std::fs::rename(clip, &path)?;
    // You chose this name, so the storage limit keeps it, even if a clip from before had it.
    let favorite = clip_list::forget(clip).favorite;
    clip_list::forget(&path);
    let ours = false;
    clip_list::put_back(&path, clip_list::Known { ours, favorite });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// An empty folder for one test.
    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("hermium-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Makes a file that was saved this many seconds after 1970.
    fn save(file: &Path, seconds: u64) {
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        let file = std::fs::File::create(file).unwrap();
        file.set_modified(time).unwrap();
    }

    #[test]
    fn lists_videos_with_the_newest_first() {
        let folder = folder("list");
        save(&folder.join("clip-1.mp4"), 100);
        save(&folder.join("ace.mp4"), 300); // a clip with a new name is still a clip
        save(&folder.join("ace-small.mp4"), 400);
        save(&folder.join("screenshot-1.png"), 500);
        std::fs::create_dir(folder.join("folder.mp4")).unwrap();
        std::fs::create_dir(folder.join("VALORANT")).unwrap();
        save(&folder.join("VALORANT").join("clip-2.mp4"), 200);

        let names: Vec<String> = list(&folder).iter().map(|clip| name(&clip.path)).collect();
        assert_eq!(names, ["ace-small", "ace", "clip-2", "clip-1"]);
        let games: Vec<Option<String>> = list(&folder).into_iter().map(|clip| clip.game).collect();
        assert_eq!(games, [None, None, Some("VALORANT".to_string()), None]);
        assert_eq!(newest(&folder), Some(folder.join("ace.mp4")));

        save(&folder.join("VALORANT").join("ace-picture.PNG"), 600);
        let names: Vec<String> = screenshots(&folder).iter().map(|p| name(&p.path)).collect();
        assert_eq!(names, ["ace-picture", "screenshot-1"]);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(list(&folder), []);
        assert_eq!(newest(&folder), None);
    }

    /// A clip of 10 bytes with this name, not in a game folder.
    fn clip(name: &str) -> Clip {
        Clip {
            path: PathBuf::from(format!("C:\\Clips\\{name}.mp4")),
            size: 10,
            saved: SystemTime::UNIX_EPOCH,
            game: None,
        }
    }

    /// The same, in the folder of VALORANT.
    fn valorant_clip(name: &str) -> Clip {
        Clip {
            path: PathBuf::from(format!("C:\\Clips\\VALORANT\\{name}.mp4")),
            game: Some("VALORANT".to_string()),
            ..clip(name)
        }
    }

    #[test]
    fn a_filter_shows_the_right_clips() {
        let of_game = |name: &str, game: &str| Clip {
            game: Some(game.to_string()),
            ..clip(name)
        };
        let clips = [
            of_game("Triple Ace", "VALORANT"),
            of_game("clip-2", "VALORANT"),
            of_game("ace", "Rocket League"),
            clip("desktop"),
        ];
        let shown = |search: &str, game: Option<&str>| -> Vec<String> {
            let filter = Filter {
                search: search.to_string(),
                game: game.map(String::from),
            };
            let clips = clips.iter().filter(|clip| filter.shows(clip));
            clips.map(|clip| name(&clip.path)).collect()
        };
        assert_eq!(shown("", None).len(), 4);
        assert_eq!(shown("  ", None).len(), 4); // only spaces is the same as nothing
        assert_eq!(shown("ACE", None), ["Triple Ace", "ace"]);
        assert_eq!(shown("valorant", None), ["Triple Ace", "clip-2"]);
        assert_eq!(shown("ace valo", None), ["Triple Ace"]); // both words, in any order
        assert_eq!(shown("", Some("VALORANT")), ["Triple Ace", "clip-2"]);
        assert_eq!(shown("ace", Some("Rocket League")), ["ace"]);
        assert_eq!(shown("desktop", Some("VALORANT")), [""; 0]);
        assert_eq!(games(&clips), ["Rocket League", "VALORANT"]);
    }

    #[test]
    fn a_game_without_clips_goes_back_to_all_games() {
        let clips = [clip("desktop"), valorant_ace()];
        let mut filter = Filter {
            search: "ace".to_string(),
            game: Some("VALORANT".to_string()),
        };
        filter.forget_empty_game(&clips);
        assert_eq!(filter.game.as_deref(), Some("VALORANT")); // it still has one
        filter.forget_empty_game(&clips[..1]);
        assert_eq!(filter.game, None);
        assert_eq!(filter.search, "ace"); // what you typed stays
    }

    fn valorant_ace() -> Clip {
        Clip {
            game: Some("VALORANT".to_string()),
            ..clip("ace")
        }
    }

    #[test]
    fn only_the_oldest_clips_over_the_limit_have_to_go() {
        let clips = [
            "clip-1797720605",
            "clip-1797720604-small",
            "clip-1797720604-trimmed-2",
            "clip-1797720603",
        ]
        .map(clip);
        let names = |limit| -> Vec<String> {
            let clips = over_limit(&clips, limit);
            clips.iter().map(|clip| name(&clip.path)).collect()
        };
        assert_eq!(names(40), [""; 0]); // exactly full is fine
        assert_eq!(names(39), ["clip-1797720603"]);
        assert_eq!(names(20), ["clip-1797720604-trimmed-2", "clip-1797720603"]);
        assert_eq!(
            names(1),
            [
                "clip-1797720604-small",
                "clip-1797720604-trimmed-2",
                "clip-1797720603"
            ]
        ); // keeps the newest
    }

    #[test]
    fn making_room_deletes_the_oldest_clip_and_nothing_else() {
        let folder = folder("room");
        let game = folder.join("VALORANT");
        std::fs::create_dir(&game).unwrap();
        let files = [
            game.join("my ace.mp4"),          // older than all others, but renamed
            game.join("clip-1797720601.mp4"), // from an older version
            game.join("VALORANT 2026-12-22 14-20-55.mp4"),
            folder.join("clip-1797720603.mp4"),
            folder.join("screenshot-1.png"),
        ];
        for (seconds, path) in (100..).zip(&files) {
            save(path, seconds);
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_len(10).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        }

        make_room(&folder, 20, &ClipName::default());
        let left: Vec<bool> = files.iter().map(|file| file.exists()).collect();
        assert_eq!(left, [true, false, true, true, true]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn making_room_knows_the_names_you_chose() {
        let folder = folder("room-names");
        let game = folder.join("VALORANT");
        std::fs::create_dir(&game).unwrap();
        let files = [
            game.join("my ace.mp4"),                                 // renamed
            game.join("2026-12-22 14-20-51 in VALORANT my ace.mp4"), // renamed too
            folder.join("2026-11-01 20-00-00.mp4"), // OBS names its videos like this
            game.join("Replay 2026-11-01 21-00-00.mp4"), // and its replays like this
            game.join("2026-12-22 14-20-52 in VALORANT.mp4"),
            game.join("VALORANT 2026-12-22 14-20-53.mp4"), // from before you chose a name
            game.join("2026-12-22 14-20-54 in VALORANT.mp4"),
            folder.join("2026-12-22 14-20-55 in Clip.mp4"),
        ];
        for (seconds, path) in (100..).zip(&files) {
            save(path, seconds);
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_len(10).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        }

        let names = ClipName::parse("{date} {time} in {game}").unwrap();
        make_room(&folder, 20, &names);
        let left: Vec<bool> = files.iter().map(|file| file.exists()).collect();
        assert_eq!(left, [true, true, true, true, false, false, true, true]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Whether Hermium made up the name of `clip`, if you never changed `clip_name`.
    fn ours_by_default(clip: &Clip) -> bool {
        has_our_name(clip, &ClipName::default())
    }

    #[test]
    fn knows_which_names_hermium_made() {
        for ours in [
            "clip-1797720612",
            "clip-1797720612-2",
            "clip-1797720612-trimmed-3-small",
            "Clip 2026-12-22 14-20-55",
            "Clip 2026-12-22 14-20-55-2",
            "Clip 2026-12-22 14-20-55-trimmed-small",
        ] {
            assert!(ours_by_default(&clip(ours)), "{ours}");
        }
        for other in [
            "clip",
            "clip-",
            "clip-ace",
            "clip-1", // a name you gave it, old names have 10 digits
            "clip-2-small",
            "clip-17977206360",
            "clip-1797720612-ace",
            "clip-1797720612 ",
            "clip--1",
            "Movie",
            "Clip",
            "Clip ",
            "Clip 2026-12-22",
            "Clip 2026-12-22 14:20:55",
            "Clip 2026-12-22 14-20-55 ace",
            "Clip 2026-12-22 14-20-55-",
            "Clip 2026-12-22 14-20-55-ace",
            "Clip 2026-12-22 14-20-5x",
            "ace 2026-12-22 14-20-55",
            "VALORANT 2026-12-22 14-20-55", // only in the folder of VALORANT
        ] {
            assert!(!ours_by_default(&clip(other)), "{other}");
        }
        assert!(ours_by_default(&valorant_clip(
            "VALORANT 2026-12-22 14-20-55-small"
        )));
        // The folder was already there, with other capital letters.
        assert!(ours_by_default(&valorant_clip(
            "Valorant 2026-12-22 14-20-55"
        )));
        assert!(ours_by_default(&valorant_clip("clip-1797720612")));
        assert!(!ours_by_default(&valorant_clip("Clip 2026-12-22 14-20-55")));
        assert!(!ours_by_default(&valorant_clip(
            "my VALORANT 2026-12-22 14-20-55"
        )));
    }

    #[test]
    fn knows_the_names_you_chose_too() {
        let names = ClipName::parse("{date} {time} in {game}").unwrap();
        for ours in [
            "2026-12-22 14-20-55 in VALORANT",
            "2026-12-22 14-20-55 in VALORANT-2-trimmed-small",
            "VALORANT 2026-12-22 14-20-55", // from before you chose another name
            "clip-1797720612",
        ] {
            assert!(has_our_name(&valorant_clip(ours), &names), "{ours}");
        }
        for other in [
            "2026-12-22 14-20-55 in VALORANT ace",
            "2026-12-22 14-20-55 in Minecraft",
            "2026-12-22 14-20-55",
            "Ace",
        ] {
            assert!(!has_our_name(&valorant_clip(other), &names), "{other}");
        }
        let names = ClipName::parse("clip-{date} {time} {game}").unwrap();
        let ours = clip("clip-2026-12-22 14-20-55 Clip");
        assert!(has_our_name(&ours, &names));
        assert!(!has_our_name(&ours, &ClipName::default()));
        // OBS names its videos like this.
        let names = ClipName::parse("{date} {time}").unwrap();
        assert!(!has_our_name(&clip("2026-12-22 14-20-55"), &names));
    }

    #[test]
    fn a_screenshot_with_a_new_name_is_still_a_screenshot() {
        let folder = folder("rename-picture");
        let picture = folder.join("Screenshot 1.png");
        std::fs::write(&picture, "one").unwrap();
        std::fs::write(folder.join("win.png"), "two").unwrap();
        std::fs::write(folder.join("ace.mp4"), "a clip").unwrap();
        assert!(matches!(rename(&picture, "Win"), Err(RenameError::Taken)));
        rename(&picture, "ace").unwrap(); // the clip with that name is another file
        assert_eq!(std::fs::read(folder.join("ace.png")).unwrap(), b"one");
        assert_eq!(std::fs::read(folder.join("ace.mp4")).unwrap(), b"a clip");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_new_name_never_replaces_another_clip() {
        let folder = folder("rename");
        let clip = folder.join("clip-1.mp4");
        std::fs::write(&clip, "one").unwrap();
        std::fs::write(folder.join("ace.mp4"), "two").unwrap();

        assert!(matches!(rename(&clip, "ACE"), Err(RenameError::Taken)));
        for bad in ["", "  ", "a/b", "what?", "dot."] {
            assert!(matches!(rename(&clip, bad), Err(RenameError::BadName)));
        }
        assert!(clip.exists());
        rename(&clip, " 1v5, wow ").unwrap();
        assert_eq!(std::fs::read(folder.join("1v5, wow.mp4")).unwrap(), b"one");
        rename(&folder.join("ace.mp4"), "Ace").unwrap(); // only the capital letter changes
        assert_eq!(std::fs::read(folder.join("Ace.mp4")).unwrap(), b"two");

        // The big clip is gone, but its small version is still there.
        let clip = folder.join("1v5, wow.mp4");
        std::fs::write(folder.join("win-small.mp4"), "three").unwrap();
        assert!(matches!(rename(&clip, "win"), Err(RenameError::SmallTaken)));
        assert!(clip.exists());
        // A clip that has a small version of its own can still get another capital letter.
        std::fs::write(folder.join("Ace-small.mp4"), "four").unwrap();
        rename(&folder.join("Ace.mp4"), "ACE").unwrap();
        // Shrinking "1v5, wow" would replace a clip with this name.
        let error = rename(&folder.join("ACE.mp4"), "1V5, wow-SMALL").unwrap_err();
        assert!(matches!(error, RenameError::ForSmall(big) if big == "1V5, wow"));
        rename(&folder.join("ACE.mp4"), "nobody-small").unwrap();
        rename(&folder.join("1v5, wow.mp4"), "1v5, wow-small").unwrap(); // then there is no big one
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn half_made_clips_are_deleted_unless_they_are_still_being_made() {
        use std::os::windows::fs::OpenOptionsExt;

        let folder = folder("leftovers");
        std::fs::create_dir(folder.join("VALORANT")).unwrap();
        let (trimmed, small) = (
            folder.join("ace-trimmed.mp4.unfinished"),
            folder.join("VALORANT").join("ace-small.mp4.unfinished"),
        );
        for file in [&trimmed, &small] {
            std::fs::write(file, "half").unwrap();
        }
        let kept = [folder.join("ace.mp4"), folder.join("notes.unfinished")];
        for file in &kept {
            std::fs::write(file, "keep").unwrap();
        }

        // FFmpeg is still writing the small version. It lets others read and write, not delete.
        let writing = std::fs::File::options()
            .write(true)
            .share_mode(1 | 2)
            .open(&small)
            .unwrap();
        remove_leftovers(&folder);
        assert!(!trimmed.exists());
        assert!(small.exists());

        drop(writing); // then Hermium crashed
        remove_leftovers(&folder);
        assert!(!small.exists());
        assert!(kept.iter().all(|file| file.exists()));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
