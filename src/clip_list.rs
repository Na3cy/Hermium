//! The list of the clips Hermium saved, so the storage limit never deletes another video.
//!
//! It is a small hidden file in the clips folder, with the place of one clip on every line, like
//! `VALORANT\VALORANT 2026-12-22 14-20-55.mp4`. The places start at the clips folder, so you can
//! move that folder. A clip that you rename or delete is taken off the list. What isn't on the list
//! always stays.
//!
//! Your favorites are in it too, on a line of their own with a `*` in front. They always stay, also if
//! they are on the list.
//!
//! If there is no list yet, or if it is damaged, Hermium makes it from the clips that still have a
//! name from Hermium with the game in it.

use crate::clip_name::ClipName;
use crate::clips::{self, Clip};
use crate::log;
use std::cell::Cell;
use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// The name of the list in the clips folder.
const FILE: &str = "hermium-clips.txt";
/// What Windows calls `FILE_ATTRIBUTE_HIDDEN`: File Explorer doesn't show the file.
const HIDDEN: u32 = 2;
/// The first line. A list without it is damaged.
const TITLE: &str =
    "The clips that Hermium saved. The storage limit only deletes clips from this list.";

/// Comes before the place of a favorite. Windows doesn't allow it in the name of a file.
const STAR: char = '*';

/// The places of clips, in small letters: "Ace" and "ace" are the same file for Windows. Favorites
/// have a `STAR` in front.
type Places = BTreeSet<String>;

/// What the list says about a clip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// Hermium saved it and made up its name, so it counts for the storage limit.
    pub ours: bool,
    pub favorite: bool,
}

/// Adds the `clip` that was just saved in the clips folder `folder`. `names` is what clips are
/// called now, to make the list if there is none.
pub fn add(folder: &Path, clip: &Path, names: &ClipName) {
    let added = open(folder, true).and_then(|mut file| {
        let (mut places, damaged) = read(&mut file)?;
        if damaged {
            places.extend(recognized(folder, names));
            places.extend(place(folder, clip));
            return write(&mut file, &places);
        }
        append(&mut file, folder, clip)
    });
    say_if_failed(added);
}

/// Adds `copy`, the trimmed or small version of `clip`, if `clip` is on the list. A copy of a clip
/// you renamed, or of a video from another program, always stays.
pub fn add_copy(clip: &Path, copy: &Path) {
    in_lists_of(clip, |file, folder| {
        let (places, _) = read(file)?;
        if place(folder, clip).is_some_and(|place| places.contains(&place)) {
            append(file, folder, copy)?;
        }
        Ok(())
    });
}

/// Takes `clip` off the list, because you renamed or deleted it, or gave this name to another clip.
/// Returns what was on there.
pub fn forget(clip: &Path) -> Known {
    let known = Cell::new(Known::default());
    in_lists_of(clip, |file, folder| {
        let (mut places, damaged) = read(file)?;
        let Some(place) = place(folder, clip) else {
            return Ok(());
        };
        let here = Known {
            ours: places.remove(&place),
            favorite: places.remove(&starred(&place)),
        };
        known.set(Known {
            ours: known.get().ours || here.ours,
            favorite: known.get().favorite || here.favorite,
        });
        // A damaged list is made again later, and this must not make it look like a good one.
        if here != Known::default() && !damaged {
            write(file, &places)?;
        }
        Ok(())
    });
    known.get()
}

/// Puts what `forget` returned back on the list, for a clip that you took out of the Recycle Bin or
/// that has another name now.
pub fn put_back(clip: &Path, known: Known) {
    in_lists_of(clip, |file, folder| {
        if known.ours {
            append(file, folder, clip)?;
        }
        if known.favorite {
            append_star(file, folder, clip)?;
        }
        Ok(())
    });
}

/// Makes `clip`, which is in `folder`, a favorite, or not anymore. Makes the list if there is none,
/// like `add`.
pub fn set_favorite(
    folder: &Path,
    clip: &Path,
    favorite: bool,
    names: &ClipName,
) -> std::io::Result<()> {
    let mut file = open(folder, true)?;
    let (mut places, damaged) = read(&mut file)?;
    if favorite && !damaged {
        return append_star(&mut file, folder, clip);
    }
    if damaged {
        places.extend(recognized(folder, names));
    }
    if let Some(star) = place(folder, clip).map(|place| starred(&place)) {
        if favorite {
            places.insert(star);
        } else {
            places.remove(&star);
        }
    }
    write(&mut file, &places)
}

/// Which of `clips`, which are all in `folder`, are your favorites. Only looks, like `counted`.
pub fn favorites(folder: &Path, clips: &[Clip]) -> std::io::Result<HashSet<PathBuf>> {
    let (places, _) = look(folder)?;
    let is_favorite =
        |clip: &&Clip| place(folder, &clip.path).is_some_and(|at| places.contains(&starred(&at)));
    let favorites = clips.iter().filter(is_favorite);
    Ok(favorites.map(|clip| clip.path.clone()).collect())
}

/// The clips in `folder` that are on the list, the newest first, but not your favorites. Makes the
/// list if there is none, and takes clips off that are gone.
pub fn ours(folder: &Path, names: &ClipName) -> std::io::Result<Vec<Clip>> {
    let mut file = open(folder, true)?;
    let (mut places, damaged) = read(&mut file)?;
    if damaged {
        places.extend(recognized(folder, names));
    }
    let on_list = places.len();
    // Ask Windows about every single one. If the folder can't be read for a moment, it only looks
    // empty, and the list must not get empty too.
    places.retain(|place| {
        let file = folder.join(place.trim_start_matches(STAR));
        file.try_exists().unwrap_or(true)
    });
    if damaged || places.len() < on_list {
        write(&mut file, &places)?;
    }
    let mut clips = clips::list(folder);
    clips.retain(|clip| place(folder, &clip.path).is_some_and(|place| counts(&places, &place)));
    Ok(clips)
}

/// How many bytes `clips`, which are all in `folder`, count for the storage limit. Only looks: unlike
/// `ours`, it never makes or changes the list.
pub fn counted(folder: &Path, clips: &[Clip], names: &ClipName) -> std::io::Result<u64> {
    let (mut places, damaged) = look(folder)?;
    if damaged {
        places.extend(recognized(folder, names));
    }
    let counts = |clip: &&Clip| place(folder, &clip.path).is_some_and(|at| counts(&places, &at));
    Ok(clips.iter().filter(counts).map(|clip| clip.size).sum())
}

/// Whether the clip at `place` counts for the storage limit.
fn counts(places: &Places, place: &str) -> bool {
    places.contains(place) && !places.contains(&starred(place))
}

/// How the clip at `place` is on the list as a favorite.
fn starred(place: &str) -> String {
    format!("{STAR}{place}")
}

/// Reads the list in `folder`, and says whether it is damaged. No list counts as damaged too.
fn look(folder: &Path) -> std::io::Result<(Places, bool)> {
    match open(folder, false) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok((Places::new(), true)),
        opened => read(&mut opened?),
    }
}

/// The places of the clips in `folder` that Hermium made up the name of.
fn recognized(folder: &Path, names: &ClipName) -> Vec<String> {
    let clips = clips::list(folder).into_iter();
    clips
        .filter(|clip| clips::has_our_name(clip, names))
        .filter_map(|clip| place(folder, &clip.path))
        .collect()
}

/// Where `clip` is in `folder`, the way it is on the list. `None` if it is somewhere else.
fn place(folder: &Path, clip: &Path) -> Option<String> {
    let parts = clip.strip_prefix(folder).ok()?.iter();
    let parts: Vec<String> = parts
        .map(|part| part.to_string_lossy().to_lowercase())
        .collect();
    Some(parts.join("\\"))
}

/// Does `work` with the list of the clips folder that `clip` is in. That is the folder of the clip,
/// or the one around it if the clip is in the folder of a game. Without a list, there is nothing to
/// do: `clip` doesn't have to be in the clips folder, and a new list is made when it is needed.
fn in_lists_of(clip: &Path, work: impl Fn(&mut File, &Path) -> std::io::Result<()>) {
    for folder in clip.ancestors().skip(1).take(2) {
        let done = match open(folder, false) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            opened => opened.and_then(|mut file| work(&mut file, folder)),
        };
        say_if_failed(done);
    }
}

/// Opens the list in `folder`. Only one window of Hermium at a time can have it open, the others
/// wait. If there is none, `make` makes an empty one, which then counts as damaged.
fn open(folder: &Path, make: bool) -> std::io::Result<File> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(make)
        .truncate(false)
        .attributes(HIDDEN) // only for a new file
        .open(folder.join(FILE))?;
    file.lock()?; // until `file` is dropped
    Ok(file)
}

/// The places on the list, and whether it is damaged. A power cut can leave zeros in a file.
fn read(file: &mut File) -> std::io::Result<(Places, bool)> {
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    let has_title = lines.next() == Some(TITLE);
    let damaged = !has_title || text.contains(['\0', char::REPLACEMENT_CHARACTER]);
    let places = lines.filter(|line| !line.is_empty()).map(String::from);
    Ok((places.collect(), damaged))
}

/// Adds the place of `clip` in `folder` at the end of the list.
fn append(file: &mut File, folder: &Path, clip: &Path) -> std::io::Result<()> {
    place(folder, clip).map_or(Ok(()), |place| append_line(file, &place))
}

/// Adds `clip` at the end of the list as a favorite.
fn append_star(file: &mut File, folder: &Path, clip: &Path) -> std::io::Result<()> {
    place(folder, clip).map_or(Ok(()), |place| append_line(file, &starred(&place)))
}

/// Adds a line at the end of the list, so the lines before it can't get damaged. It starts a new line,
/// because a power cut may have left half a line at the end.
fn append_line(file: &mut File, line: &str) -> std::io::Result<()> {
    file.seek(std::io::SeekFrom::End(0))?;
    file.write_all(format!("\r\n{line}").as_bytes())
}

/// Replaces everything on the list.
fn write(file: &mut File, places: &Places) -> std::io::Result<()> {
    let mut text = TITLE.to_string();
    for place in places {
        text.push_str("\r\n");
        text.push_str(place);
    }
    file.rewind()?;
    file.write_all(text.as_bytes())?;
    file.set_len(text.len() as u64)
}

/// The clip itself is fine, so this only goes in the log. A clip that is missing on the list stays.
fn say_if_failed(done: std::io::Result<()>) {
    if let Err(error) = done {
        log::problem(&format!(
            "warning: could not change the list of clips: {error}"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names like the videos of OBS have.
    fn like_obs() -> ClipName {
        ClipName::parse("{date} {time}").unwrap()
    }

    /// An empty clips folder for one test, with a folder for VALORANT.
    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("hermium-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("VALORANT")).unwrap();
        folder
    }

    /// Makes an empty video in `folder`.
    fn video(folder: &Path, place: &str) -> PathBuf {
        let path = folder.join(place);
        File::create(&path).unwrap();
        path
    }

    /// The names of the clips on the list, in the order of the alphabet.
    fn names(folder: &Path) -> Vec<String> {
        let clips = ours(folder, &like_obs()).unwrap();
        let mut names: Vec<String> = clips.iter().map(|clip| clips::name(&clip.path)).collect();
        names.sort();
        names
    }

    #[test]
    fn a_clip_can_have_the_same_kind_of_name_as_a_video_of_obs() {
        let folder = folder("clip-list-obs");
        video(&folder, "2026-12-22 14-20-50.mp4"); // from OBS
        video(&folder, "VALORANT\\2026-12-22 14-20-51.mp4");
        let clip = video(&folder, "VALORANT\\2026-12-22 14-20-55.mp4");
        add(&folder, &clip, &like_obs());
        video(&folder, "2026-12-22 14-20-59.mp4"); // from OBS, after the list was made
        assert_eq!(names(&folder), ["2026-12-22 14-20-55"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_new_list_has_the_clips_from_before() {
        let folder = folder("clip-list-new");
        video(&folder, "VALORANT\\VALORANT 2026-12-22 14-20-50.mp4");
        video(&folder, "clip-1797720612-trimmed.mp4");
        video(&folder, "VALORANT\\my ace.mp4");
        video(&folder, "Replay 2026-12-22 14-20-52.mp4");
        let clip = video(&folder, "2026-12-22 14-20-55.mp4");
        add(&folder, &clip, &like_obs());
        let all = [
            "2026-12-22 14-20-55",
            "VALORANT 2026-12-22 14-20-50",
            "clip-1797720612-trimmed",
        ];
        assert_eq!(names(&folder), all);

        // Only a new or damaged list looks at names. This one is good.
        video(&folder, "Clip 2026-12-22 14-20-57.mp4");
        assert_eq!(names(&folder), all);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_damaged_list_is_made_again() {
        let folder = folder("clip-list-damaged");
        video(&folder, "VALORANT\\VALORANT 2026-12-22 14-20-50.mp4");
        video(&folder, "2026-12-22 14-20-52.mp4");
        let list = folder.join(FILE);
        for damaged in ["", "\0\0\0\0", "something else"] {
            let _ = std::fs::remove_file(&list); // Windows doesn't replace a hidden file
            std::fs::write(&list, damaged).unwrap();
            assert_eq!(names(&folder), ["VALORANT 2026-12-22 14-20-50"]);
            let text = std::fs::read_to_string(&list).unwrap();
            assert!(text.starts_with(TITLE), "{text}");
        }
        // The good lines of a list with zeros at the end still count.
        std::fs::remove_file(&list).unwrap();
        std::fs::write(&list, format!("{TITLE}\r\n2026-12-22 14-20-52.mp4\r\n\0\0")).unwrap();
        let both = ["2026-12-22 14-20-52", "VALORANT 2026-12-22 14-20-50"];
        assert_eq!(names(&folder), both);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn half_a_line_only_loses_that_clip() {
        let folder = folder("clip-list-half");
        let clip = video(&folder, "2026-12-22 14-20-55.mp4");
        video(&folder, "2026-12-22 14-20-50.mp4");
        std::fs::write(folder.join(FILE), format!("{TITLE}\r\n2026-12-22 14-2")).unwrap();
        add(&folder, &clip, &like_obs());
        assert_eq!(names(&folder), ["2026-12-22 14-20-55"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_copy_is_only_on_the_list_if_its_clip_is() {
        let folder = folder("clip-list-copy");
        let clip = video(&folder, "VALORANT\\2026-12-22 14-20-55.mp4");
        let other = video(&folder, "VALORANT\\my ace.mp4");
        add(&folder, &clip, &like_obs());
        let copy = |name| video(&folder, name);
        add_copy(&clip, &copy("VALORANT\\2026-12-22 14-20-55-trimmed.mp4"));
        add_copy(&other, &copy("VALORANT\\my ace-trimmed.mp4"));
        let both = ["2026-12-22 14-20-55", "2026-12-22 14-20-55-trimmed"];
        assert_eq!(names(&folder), both);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn renamed_and_deleted_clips_are_taken_off() {
        let folder = folder("clip-list-forget");
        let clips = ["50", "51", "52", "53"].map(|seconds| {
            let clip = video(
                &folder,
                &format!("VALORANT\\2026-12-22 14-20-{seconds}.mp4"),
            );
            add(&folder, &clip, &like_obs());
            clip
        });
        clips::rename(&clips[0], "Ace").unwrap();
        std::fs::remove_file(&clips[1]).unwrap(); // not by Hermium
        assert_eq!(
            names(&folder),
            ["2026-12-22 14-20-52", "2026-12-22 14-20-53"]
        );
        // Its old name is free now, but another clip with that name isn't from Hermium.
        std::fs::write(&clips[1], "").unwrap();
        // And a clip that you gave the name of a deleted one is a clip you renamed.
        std::fs::remove_file(&clips[2]).unwrap();
        clips::rename(&folder.join("VALORANT\\Ace.mp4"), "2026-12-22 14-20-52").unwrap();
        assert_eq!(names(&folder), ["2026-12-22 14-20-53"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn no_clip_gets_lost_if_two_windows_change_the_list() {
        let folder = folder("clip-list-together");
        let gone = video(&folder, "Ace.mp4");
        std::thread::scope(|threads| {
            for minute in 10..14 {
                let (folder, gone) = (&folder, &gone);
                threads.spawn(move || {
                    for second in 10..20 {
                        let name = format!("2026-12-22 14-{minute}-{second}.mp4");
                        add(folder, &video(folder, &name), &like_obs());
                        add(folder, gone, &like_obs());
                        forget(gone);
                        ours(folder, &like_obs()).unwrap();
                    }
                });
            }
        });
        assert_eq!(names(&folder).len(), 40);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn you_can_move_the_clips_folder() {
        let old = folder("clip-list-move");
        let new = old.with_extension("moved");
        let _ = std::fs::remove_dir_all(&new);
        let clip = video(&old, "VALORANT\\2026-12-22 14-20-55.mp4");
        add(&old, &clip, &like_obs());
        std::fs::rename(&old, &new).unwrap();
        assert_eq!(names(&new), ["2026-12-22 14-20-55"]);
        std::fs::remove_dir_all(&new).unwrap();
    }

    #[test]
    fn capital_letters_in_a_folder_do_not_matter() {
        let folder = folder("clip-list-capitals");
        video(&folder, "VALORANT\\2026-12-22 14-20-55.mp4");
        let clip = folder.join("Valorant\\2026-12-22 14-20-55.mp4");
        add(&folder, &clip, &like_obs());
        assert_eq!(names(&folder), ["2026-12-22 14-20-55"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_clips_on_the_list_count_for_the_storage_limit() {
        let folder = folder("clip-list-counted");
        let video = |name: &str, bytes: usize| {
            let path = folder.join("VALORANT").join(name);
            std::fs::write(&path, vec![0; bytes]).unwrap();
            path
        };
        let clip = video("VALORANT 2026-12-22 14-20-55.mp4", 100);
        video("Tutorial.mp4", 1000); // from another program
        let counted = || super::counted(&folder, &clips::list(&folder), &ClipName::default());
        assert_eq!(counted().unwrap(), 100);
        assert!(!folder.join(FILE).exists()); // looking doesn't make a list
        add(&folder, &clip, &ClipName::default());
        assert_eq!(counted().unwrap(), 100);
        clips::rename(&clip, "Ace").unwrap(); // clips you renamed always stay
        assert_eq!(counted().unwrap(), 0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn favorites_in(folder: &Path) -> Vec<String> {
        let favorites = favorites(folder, &clips::list(folder)).unwrap();
        let mut names: Vec<String> = favorites.iter().map(|clip| clips::name(clip)).collect();
        names.sort();
        names
    }

    #[test]
    fn the_storage_limit_never_deletes_a_favorite() {
        let folder = folder("clip-list-favorites");
        let clip = video(&folder, "VALORANT\\VALORANT 2026-12-22 14-20-55.mp4");
        video(&folder, "VALORANT\\VALORANT 2026-12-22 14-20-56.mp4");
        let other = video(&folder, "Tutorial.mp4"); // from another program
        let usual = ClipName::default();
        let ours = || ours(&folder, &usual).unwrap();
        // There is no list yet, so this makes one with the other clip on it too.
        set_favorite(&folder, &clip, true, &usual).unwrap();
        set_favorite(&folder, &other, true, &usual).unwrap();
        assert_eq!(ours().len(), 1);
        assert_eq!(
            favorites_in(&folder),
            ["Tutorial", "VALORANT 2026-12-22 14-20-55"]
        );
        std::fs::write(&clip, [0; 100]).unwrap();
        assert_eq!(counted(&folder, &clips::list(&folder), &usual).unwrap(), 0);
        // Not a favorite anymore: the clip of Hermium counts again, the other video still doesn't.
        set_favorite(&folder, &clip, false, &usual).unwrap();
        set_favorite(&folder, &other, false, &usual).unwrap();
        assert_eq!(ours().len(), 2);
        assert_eq!(
            counted(&folder, &clips::list(&folder), &usual).unwrap(),
            100
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_favorite_stays_one_with_another_name() {
        let folder = folder("clip-list-favorite-name");
        let clip = video(&folder, "VALORANT\\2026-12-22 14-20-55.mp4");
        add(&folder, &clip, &like_obs());
        set_favorite(&folder, &clip, true, &like_obs()).unwrap();
        clips::rename(&clip, "Ace").unwrap();
        assert_eq!(favorites_in(&folder), ["Ace"]);
        // The new name is yours, so it also stays when it isn't a favorite anymore.
        let ace = folder.join("VALORANT\\Ace.mp4");
        set_favorite(&folder, &ace, false, &like_obs()).unwrap();
        assert_eq!(names(&folder), Vec::<String>::new());
        // A deleted favorite doesn't make the next clip with its name one.
        set_favorite(&folder, &ace, true, &like_obs()).unwrap();
        std::fs::remove_file(&ace).unwrap();
        assert_eq!(names(&folder), Vec::<String>::new());
        video(&folder, "VALORANT\\Ace.mp4");
        assert_eq!(favorites_in(&folder), Vec::<String>::new());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_clip_from_the_recycle_bin_goes_back_on_the_list() {
        let folder = folder("clip-list-undo");
        let clip = video(&folder, "VALORANT\\2026-12-22 14-20-55.mp4");
        add(&folder, &clip, &like_obs());
        set_favorite(&folder, &clip, true, &like_obs()).unwrap();
        let known = forget(&clip);
        assert!(known.ours && known.favorite);
        assert_eq!(forget(&clip), Known::default()); // not on it anymore
        put_back(&clip, known);
        assert_eq!(favorites_in(&folder), ["2026-12-22 14-20-55"]);
        set_favorite(&folder, &clip, false, &like_obs()).unwrap();
        assert_eq!(names(&folder), ["2026-12-22 14-20-55"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_folder_without_a_list_stays_without_one() {
        let folder = folder("clip-list-none");
        let clip = video(&folder, "ace.mp4");
        forget(&clip);
        add_copy(&clip, &folder.join("ace-small.mp4"));
        assert!(!folder.join(FILE).exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
