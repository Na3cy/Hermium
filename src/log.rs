//! The log file: a diary of what Hermium does, to add to a bug report.
//!
//! It lives at `%LOCALAPPDATA%\Hermium\hermium.log` and never leaves your PC by itself. Bug
//! reports are public, so the folder with your Windows user name is written as `%USERPROFILE%`.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// When the log is bigger than this, a new one starts. The one before it is kept too.
const MAX_BYTES: u64 = 1024 * 1024;

/// The folder the log is in.
pub fn folder() -> PathBuf {
    std::env::var("LOCALAPPDATA")
        .map_or_else(|_| std::env::temp_dir(), PathBuf::from)
        .join("Hermium")
}

/// Prints `text` and adds it to the log.
pub fn say(text: &str) {
    println!("{text}");
    write(text);
}

/// Like `say`, for something that went wrong.
pub fn problem(text: &str) {
    eprintln!("Hermium: {text}");
    write(&format!("PROBLEM: {text}"));
}

/// Adds everything another program says to the log, line by line, until that program stops.
pub fn follow(name: &'static str, output: impl Read + Send + 'static) {
    std::thread::spawn(move || {
        for line in BufReader::new(output).split(b'\n') {
            let Ok(line) = line else { return };
            problem(&format!(
                "{name}: {}",
                String::from_utf8_lossy(&line).trim()
            ));
        }
    });
}

fn write(text: &str) {
    if cfg!(test) {
        return; // tests should not end up in the log of the Hermium you really use
    }
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    // If the log can't be written, there is no better place to say so. Hermium works without it.
    let _ = add_line(&folder(), &format!("{} {}", now(), hide(text, &home)));
}

/// Adds one line to the log in `folder`. Starts a new log if this one is too big.
fn add_line(folder: &Path, line: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let path = folder.join("hermium.log");
    if is_full(&path) {
        // If another program has one of the two open, this log just gets a bit bigger. The next line
        // tries it again.
        let _ = keep_old(folder, &path);
    }
    let mut file: File = OpenOptions::new().create(true).append(true).open(path)?;
    // All in one go, so lines from two windows of Hermium never get mixed.
    file.write_all(format!("{line}\r\n").as_bytes())
}

fn is_full(log: &Path) -> bool {
    std::fs::metadata(log).is_ok_and(|file| file.len() > MAX_BYTES)
}

/// Makes the full `log` in `folder` the old one. Two windows of Hermium can notice at the same time
/// that it is full. Only one at a time gets past `lock`, and the second one sees that it is done.
/// Otherwise it would replace the old log with the new one, which only has a line or two.
fn keep_old(folder: &Path, log: &Path) -> std::io::Result<()> {
    let turn = File::create(folder.join("hermium.log.lock"))?;
    turn.lock()?; // until `turn` is dropped
    if is_full(log) {
        std::fs::rename(log, folder.join("hermium.old.log"))?;
    }
    Ok(())
}

/// Replaces the user folder `home` with `%USERPROFILE%`, however the path is written:
/// `C:\Users\you`, `C:\\Users\\you` or `C:/Users/you`, in capitals or not.
fn hide(text: &str, home: &str) -> String {
    let mut text = text.to_string();
    if home.is_empty() {
        return text;
    }
    for home in [
        home.replace('\\', "\\\\"),
        home.to_string(),
        home.replace('\\', "/"),
    ] {
        // This only changes A to Z, so every letter stays in the same place.
        let home = home.to_ascii_lowercase();
        while let Some(start) = text.to_ascii_lowercase().find(&home) {
            text.replace_range(start..start + home.len(), "%USERPROFILE%");
        }
    }
    text
}

/// The time on your clock, like `2026-12-20 17:05:09`.
fn now() -> String {
    clock(':')
}

/// The time on your clock for a file name, like `2026-12-20 17-05-09`. Windows doesn't allow `:`
/// in file names.
pub fn now_for_file_name() -> String {
    clock('-')
}

/// The time on your clock, with `between` between the hours, minutes and seconds.
fn clock(between: char) -> String {
    let mut time = SYSTEMTIME::default();
    // SAFETY: Windows only fills in `time`, which lives until the call returns.
    unsafe { GetLocalTime(&raw mut time) };
    format!(
        "{}-{:02}-{:02} {:02}{between}{:02}{between}{:02}",
        time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_for_a_file_name_has_no_colons() {
        let time = now_for_file_name();
        assert_eq!(time.len(), "2026-12-20 17-05-09".len());
        assert!(
            time.chars()
                .all(|c| c.is_ascii_digit() || c == '-' || c == ' ')
        );
    }

    #[test]
    fn your_user_name_is_not_in_the_log() {
        let home = r"C:\Users\Zoë B";
        let text = r#"C:\Users\Zoë B\Videos, "c:\\users\\Zoë b\\Videos" and C:/Users/Zoë B/x"#;
        let hidden = r#"%USERPROFILE%\Videos, "%USERPROFILE%\\Videos" and %USERPROFILE%/x"#;
        assert_eq!(hide(text, home), hidden);
        assert_eq!(hide(r"D:\Clips", home), r"D:\Clips");
        assert_eq!(hide("nothing to hide", ""), "nothing to hide");
    }

    #[test]
    fn a_full_log_goes_on_while_the_old_one_is_in_use() {
        use std::os::windows::fs::OpenOptionsExt;

        let folder = std::env::temp_dir().join(format!("hermium-busy-log-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (log, old) = (folder.join("hermium.log"), folder.join("hermium.old.log"));
        let full = "x".repeat(usize::try_from(MAX_BYTES).unwrap() + 1);
        std::fs::write(&log, full).unwrap();
        std::fs::write(&old, "old").unwrap();

        let reading = File::options().read(true).share_mode(1).open(&old).unwrap();
        add_line(&folder, "first").unwrap();
        assert!(
            std::fs::read_to_string(&log)
                .unwrap()
                .ends_with("first\r\n")
        );
        drop(reading);
        add_line(&folder, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "second\r\n");
        assert!(
            std::fs::read_to_string(&old)
                .unwrap()
                .ends_with("first\r\n")
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_second_window_does_not_replace_the_old_log() {
        let folder = std::env::temp_dir().join(format!("hermium-two-logs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (log, old) = (folder.join("hermium.log"), folder.join("hermium.old.log"));
        let full = "x".repeat(usize::try_from(MAX_BYTES).unwrap() + 1);
        std::fs::write(&log, &full).unwrap();
        // Both windows saw that the log is full. The first one is done before the second one starts.
        add_line(&folder, "from the first window").unwrap();
        keep_old(&folder, &log).unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), full);
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            "from the first window\r\n"
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_full_log_is_kept_and_a_new_one_starts() {
        let folder = std::env::temp_dir().join(format!("hermium-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        add_line(&folder, "one").unwrap();
        add_line(&folder, "two").unwrap();
        assert_eq!(read("hermium.log"), "one\r\ntwo\r\n");
        assert!(!folder.join("hermium.old.log").exists());

        let full = "x".repeat(1024 * 1024 + 1);
        std::fs::write(folder.join("hermium.log"), &full).unwrap();
        add_line(&folder, "three").unwrap();
        assert_eq!(read("hermium.log"), "three\r\n");
        assert_eq!(read("hermium.old.log"), full);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_time_has_a_fixed_length() {
        assert_eq!(now().len(), "2026-12-20 17:05:09".len());
    }
}
