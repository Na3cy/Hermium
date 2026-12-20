//! Starting Hermium when you sign in to Windows.
//!
//! Windows keeps a list of programs to start for each user, in the registry under
//! `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`. It is the same
//! list Task Manager shows under "Startup apps". Hermium adds or removes one entry
//! there, called "Hermium", to match the `start_with_windows` setting. It is the
//! current user's own list, so this needs no admin rights.
//!
//! This runs every time Hermium starts, so if hermium.exe has moved since the entry
//! was written, the entry is updated to the new place.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::path::Path;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

/// The current user's list of programs that start with Windows.
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The name of Hermium's entry in that list.
const ENTRY_NAME: &str = "Hermium";

/// What can go wrong while updating the startup entry.
#[derive(Debug, thiserror::Error)]
pub enum StartupError {
    #[error("could not find where hermium.exe is: {0}")]
    ExePath(#[source] std::io::Error),
    #[error("could not read Hermium's entry in the startup list: {0}")]
    Read(#[source] std::io::Error),
    #[error("could not add Hermium to the programs that start with Windows: {0}")]
    Write(#[source] std::io::Error),
    #[error("could not remove Hermium from the programs that start with Windows: {0}")]
    Remove(#[source] std::io::Error),
}

/// What has to happen to the startup entry.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    /// The entry is already right.
    Nothing,
    /// Add the entry, or replace it because it points somewhere else.
    Write(String),
    /// Take the entry out.
    Remove,
}

/// Makes the startup entry match the `start_with_windows` setting.
pub fn sync(start_with_windows: bool) -> Result<(), StartupError> {
    let exe = std::env::current_exe().map_err(StartupError::ExePath)?;
    let current = read_entry()?;
    match plan(start_with_windows, current.as_deref(), &exe) {
        Action::Nothing => Ok(()),
        Action::Write(command) => write_entry(&command),
        Action::Remove => remove_entry(),
    }
}

/// Decides what to do. Kept separate so tests can check it without touching the registry.
fn plan(start_with_windows: bool, current: Option<&str>, exe: &Path) -> Action {
    let wanted = command_for(exe);
    match (start_with_windows, current) {
        (true, Some(current)) if current == wanted => Action::Nothing,
        (true, _) => Action::Write(wanted),
        (false, Some(_)) => Action::Remove,
        (false, None) => Action::Nothing,
    }
}

/// The command Windows runs at sign-in. The path is in quotes, so folders with
/// spaces in their names (like "Program Files") work.
fn command_for(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// Reads Hermium's entry, or `None` if there is none.
fn read_entry() -> Result<Option<String>, StartupError> {
    let key = wide(RUN_KEY);
    let name = wide(ENTRY_NAME);

    // First ask only for the size of the entry, then read it into a buffer that big.
    let mut size: u32 = 0;
    // SAFETY: both names are zero-terminated and live until the call returns. Null
    // data and type pointers are allowed and mean "only tell me the size".
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut size,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    check(status).map_err(StartupError::Read)?;

    let units = usize::try_from(size).map_err(|_| too_big(StartupError::Read))?;
    let mut buffer = vec![0u16; units.div_ceil(2)];
    // SAFETY: `buffer` holds `size` bytes, and `size` tells Windows how much room there is.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    check(status).map_err(StartupError::Read)?;

    // The text ends at the first zero.
    let length = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Ok(Some(String::from_utf16_lossy(&buffer[..length])))
}

/// Adds Hermium's entry, or replaces it if it is already there.
fn write_entry(command: &str) -> Result<(), StartupError> {
    let key = wide(RUN_KEY);
    let name = wide(ENTRY_NAME);
    let data = wide(command);
    let bytes =
        u32::try_from(size_of_val(data.as_slice())).map_err(|_| too_big(StartupError::Write))?;
    // SAFETY: all three texts are zero-terminated and live until the call returns,
    // and `bytes` is the exact size of `data`, including its ending zero.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            bytes,
        )
    };
    check(status).map_err(StartupError::Write)
}

/// Takes Hermium's entry out. Already gone counts as done.
fn remove_entry() -> Result<(), StartupError> {
    let key = wide(RUN_KEY);
    let name = wide(ENTRY_NAME);
    // SAFETY: both names are zero-terminated and live until the call returns.
    let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(status).map_err(StartupError::Remove)
}

/// Text in the form Windows' "W" functions expect: UTF-16, ending with a zero.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Turns a Windows result code into a Rust error, with Windows' own description.
fn check(status: WIN32_ERROR) -> Result<(), std::io::Error> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(i32::try_from(status).map_or_else(
            |_| std::io::Error::other(format!("Windows error {status}")),
            std::io::Error::from_raw_os_error,
        ))
    }
}

/// The error for an entry too long to handle, which a real path never is.
fn too_big(kind: fn(std::io::Error) -> StartupError) -> StartupError {
    kind(std::io::Error::other("the startup entry is too long"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\Hermium\hermium.exe";
    const QUOTED: &str = r#""C:\Program Files\Hermium\hermium.exe""#;

    #[test]
    fn path_is_quoted_so_spaces_work() {
        assert_eq!(command_for(Path::new(EXE)), QUOTED);
    }

    #[test]
    fn turning_on_adds_the_entry() {
        assert_eq!(
            plan(true, None, Path::new(EXE)),
            Action::Write(QUOTED.to_string())
        );
    }

    #[test]
    fn correct_entry_is_left_alone() {
        assert_eq!(plan(true, Some(QUOTED), Path::new(EXE)), Action::Nothing);
    }

    #[test]
    fn entry_is_updated_when_hermium_moved() {
        let old = r#""C:\Users\you\Downloads\hermium.exe""#;
        assert_eq!(
            plan(true, Some(old), Path::new(EXE)),
            Action::Write(QUOTED.to_string())
        );
    }

    #[test]
    fn turning_off_removes_the_entry() {
        assert_eq!(plan(false, Some(QUOTED), Path::new(EXE)), Action::Remove);
    }

    #[test]
    fn off_and_no_entry_does_nothing() {
        assert_eq!(plan(false, None, Path::new(EXE)), Action::Nothing);
    }

    #[test]
    fn text_for_windows_ends_with_a_zero() {
        assert_eq!(wide("ab"), vec![u16::from(b'a'), u16::from(b'b'), 0]);
    }
}
