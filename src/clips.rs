//! The clips on your PC: finding them in the clips folder, and giving them another name.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A video in the clips folder. If the file changes, it counts as a different clip, so the clip
/// list knows that it needs a new picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub path: PathBuf,
    /// In bytes.
    pub size: u64,
    pub saved: SystemTime,
}

/// Why a clip did not get its new name.
#[derive(Debug, thiserror::Error)]
pub enum RenameError {
    #[error("a name can't be empty, end with a dot, or have any of these: \\ / : * ? \" < > |")]
    BadName,
    #[error("there already is a clip with that name")]
    Taken,
    #[error("{0}")]
    Windows(#[from] std::io::Error),
}

/// All videos in `folder`, the newest first. A folder that can't be read counts as empty.
pub fn list(folder: &Path) -> Vec<Clip> {
    let Ok(files) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut clips: Vec<Clip> = files
        .filter_map(Result::ok)
        .filter_map(|file| {
            let (path, about) = (file.path(), file.metadata().ok()?);
            let is_video = about.is_file() && path.extension()?.eq_ignore_ascii_case("mp4");
            is_video.then_some(Clip {
                path,
                size: about.len(),
                saved: about.modified().ok()?,
            })
        })
        .collect();
    clips.sort_by(|a, b| b.saved.cmp(&a.saved).then_with(|| a.path.cmp(&b.path)));
    clips
}

/// The clip in `folder` that was saved last. Small versions for Discord don't count.
pub fn newest(folder: &Path) -> Option<PathBuf> {
    let mut clips = list(folder).into_iter().map(|clip| clip.path);
    clips.find(|clip| !name(clip).ends_with("-small"))
}

/// The name of a clip, without its folder and without `.mp4`.
pub fn name(clip: &Path) -> String {
    let name = clip.file_stem().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Gives a clip another name. Never replaces another file.
pub fn rename(clip: &Path, new: &str) -> Result<(), RenameError> {
    let new = new.trim();
    let forbidden = |letter: char| letter.is_control() || "\\/:*?\"<>|".contains(letter);
    if new.is_empty() || new.ends_with('.') || new.contains(forbidden) {
        return Err(RenameError::BadName);
    }
    let path = clip.with_file_name(format!("{new}.mp4"));
    // "Ace" and "ace" are the same file for Windows, so that is not another clip.
    let same_file = name(clip).to_lowercase() == new.to_lowercase();
    if !same_file && path.exists() {
        return Err(RenameError::Taken);
    }
    Ok(std::fs::rename(clip, path)?)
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

        let names: Vec<String> = list(&folder).iter().map(|clip| name(&clip.path)).collect();
        assert_eq!(names, ["ace-small", "ace", "clip-1"]);
        assert_eq!(newest(&folder), Some(folder.join("ace.mp4")));
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(list(&folder), []);
        assert_eq!(newest(&folder), None);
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
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
