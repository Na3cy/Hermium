//! Taking a clip out of the Recycle Bin again, for **Undo** in **My clips...**.
//!
//! Every drive has a hidden folder for its Recycle Bin. A deleted file is in there under a made-up
//! name, like `$RK3F9A2.mp4`. Next to it is a small note, `$IK3F9A2.mp4`, with its old path. So this
//! looks for the newest note with the path of the clip, and moves the clip back.
//!
//! Windows has no simple way to do this, and doesn't promise that the notes stay like this. If a note
//! looks different, nothing happens to it, and you can still open the Recycle Bin yourself.

use std::path::{Component, Path, PathBuf};

/// The hidden folder on every drive.
const FOLDER: &str = "$Recycle.Bin";
/// How the notes of Windows 10 and 11 start.
const VERSION: [u8; 8] = [2, 0, 0, 0, 0, 0, 0, 0];

/// Why a clip is still in the Recycle Bin.
#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    #[error("there is another file with that name now")]
    Taken,
    #[error("it is not in the Recycle Bin anymore")]
    Gone,
    #[error("{0}")]
    Windows(#[from] std::io::Error),
}

/// Moves `file` from the Recycle Bin back to where it was. Never replaces another file.
pub fn restore(file: &Path) -> Result<(), RestoreError> {
    let file = std::path::absolute(file)?;
    let drive = file
        .components()
        .take_while(|part| matches!(part, Component::Prefix(_) | Component::RootDir));
    restore_from(&drive.collect::<PathBuf>().join(FOLDER), &file)
}

fn restore_from(bin: &Path, file: &Path) -> Result<(), RestoreError> {
    if file.exists() {
        return Err(RestoreError::Taken);
    }
    let (note, deleted) = find(bin, file).ok_or(RestoreError::Gone)?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?; // you may have deleted that too
    }
    std::fs::rename(deleted, file)?;
    // Without its file, Windows doesn't show the note anymore, so it doesn't matter if this fails.
    let _ = std::fs::remove_file(note);
    Ok(())
}

/// The note about `file` and the deleted file itself, the last one if it was deleted more than once.
fn find(bin: &Path, file: &Path) -> Option<(PathBuf, PathBuf)> {
    let wanted = file.to_string_lossy().to_lowercase();
    // Everybody who uses the PC has a folder in it. Windows only lets us look in our own.
    let folders = std::fs::read_dir(bin).ok()?.flatten();
    let notes = folders.flat_map(|folder| std::fs::read_dir(folder.path()).into_iter().flatten());
    let found = notes.flatten().filter_map(|note| {
        let name = note.file_name().to_string_lossy().into_owned();
        let deleted = note
            .path()
            .with_file_name(format!("$R{}", name.strip_prefix("$I")?));
        let (when, path) = read(&std::fs::read(note.path()).ok()?)?;
        let is_it = path.to_lowercase() == wanted && deleted.is_file();
        is_it.then(|| (when, note.path(), deleted))
    });
    let (_, note, deleted) = found.max_by_key(|(when, ..)| *when)?;
    Some((note, deleted))
}

/// When the file of a `note` was deleted, and where it was. `None` if the note looks different.
fn read(note: &[u8]) -> Option<(u64, String)> {
    // The version, the size of the file, when it was deleted, how long its path is, and the path.
    let note = note.strip_prefix(&VERSION)?;
    let (_size, note) = note.split_first_chunk::<8>()?;
    let (when, note) = note.split_first_chunk::<8>()?;
    let (_length, path) = note.split_first_chunk::<4>()?;
    let (letters, _) = path.as_chunks::<2>();
    let letters: Vec<u16> = letters.iter().map(|two| u16::from_le_bytes(*two)).collect();
    let path = letters.split(|&letter| letter == 0).next()?; // a zero marks the end
    Some((u64::from_le_bytes(*when), String::from_utf16(path).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A note like Windows makes it.
    fn note(when: u64, path: &Path) -> Vec<u8> {
        let path: Vec<u16> = path.to_str().unwrap().encode_utf16().chain([0]).collect();
        let length = u32::try_from(path.len()).unwrap();
        let mut note = [VERSION, 5u64.to_le_bytes(), when.to_le_bytes()].concat();
        note.extend(length.to_le_bytes());
        note.extend(path.iter().flat_map(|letter| letter.to_le_bytes()));
        note
    }

    #[test]
    fn a_deleted_clip_comes_back() {
        let folder = std::env::temp_dir().join(format!("hermium-bin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let bin = folder.join(FOLDER);
        let mine = bin.join("S-1-5-21");
        std::fs::create_dir_all(&mine).unwrap();
        let clip = folder.join("VALORANT").join("Größe.mp4");
        let delete = |name: &str, when, path: &Path, video: &str| {
            std::fs::write(mine.join(format!("$I{name}")), note(when, path)).unwrap();
            std::fs::write(mine.join(format!("$R{name}")), video).unwrap();
        };
        delete("AAAAAA.mp4", 3, &clip, "older");
        delete(
            "BBBBBB.mp4",
            7,
            &folder.join("VALORANT").join("größe.mp4"),
            "newer",
        );
        delete("CCCCCC.mp4", 9, &folder.join("Other.mp4"), "another");
        std::fs::write(mine.join("$IDDDDDD.mp4"), "not a note").unwrap();
        std::fs::write(mine.join("desktop.ini"), "").unwrap();

        restore_from(&bin, &clip).unwrap();
        assert_eq!(std::fs::read_to_string(&clip).unwrap(), "newer");
        assert!(!mine.join("$IBBBBBB.mp4").exists());
        // It never replaces a file.
        let again = restore_from(&bin, &clip);
        assert!(matches!(again, Err(RestoreError::Taken)));
        assert!(mine.join("$RAAAAAA.mp4").exists());
        // The Recycle Bin was emptied.
        std::fs::remove_file(&clip).unwrap();
        std::fs::remove_dir_all(&mine).unwrap();
        let gone = restore_from(&bin, &clip);
        assert!(matches!(gone, Err(RestoreError::Gone)));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn half_a_note_is_not_a_note() {
        let whole = note(1, Path::new("C:\\a.mp4"));
        assert_eq!(read(&whole), Some((1, "C:\\a.mp4".to_string())));
        for length in 0..28 {
            assert_eq!(read(&whole[..length]), None, "{length}");
        }
    }
}
