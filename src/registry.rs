//! Reading texts from the registry, where Windows keeps its settings.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::io::Error;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
};

/// The two big parts of the registry.
#[derive(Debug, Clone, Copy)]
pub enum Root {
    /// What is different for each user.
    User,
    /// What is the same for everyone on this PC.
    Pc,
}

/// Reads the text called `name` in `key`, or `None` if there is none. Every key
/// also has a text without a name: then `name` is empty.
pub fn read_text(root: Root, key: &str, name: &str) -> Result<Option<String>, Error> {
    let root = match root {
        Root::User => HKEY_CURRENT_USER,
        Root::Pc => HKEY_LOCAL_MACHINE,
    };
    let key = wide(key);
    let name = wide(name);

    // First ask only for the size of the text, then read it into a buffer that big.
    let mut size: u32 = 0;
    // SAFETY: both names are zero-terminated and live until the call returns. Null
    // data and type pointers are allowed and mean "only tell me the size".
    let status = unsafe {
        RegGetValueW(
            root,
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
    check(status)?;

    let units = usize::try_from(size).map_err(Error::other)?;
    let mut buffer = vec![0u16; units.div_ceil(2)];
    // SAFETY: `buffer` holds `size` bytes, and `size` tells Windows how much room there is.
    let status = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    check(status)?;

    Ok(Some(text(&buffer)))
}

/// Text from Windows, which ends at the first zero.
pub fn text(buffer: &[u16]) -> String {
    let length = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..length])
}

/// Text in the form Windows' "W" functions expect: UTF-16, ending with a zero.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Turns a Windows result code into a Rust error, with Windows' own description.
pub fn check(status: WIN32_ERROR) -> Result<(), Error> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(i32::try_from(status).map_or_else(
            |_| Error::other(format!("Windows error {status}")),
            Error::from_raw_os_error,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_windows_keeps() {
        // Every user has this one. Windows fills in the real folder by itself.
        let folders = r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";
        let videos = read_text(Root::User, folders, "My Video").unwrap().unwrap();
        assert!(!videos.is_empty() && !videos.contains('%'), "{videos}");
        assert!(
            read_text(Root::User, folders, "Hermium's test")
                .unwrap()
                .is_none()
        );
        assert!(
            read_text(Root::User, r"Software\Hermium's test", "")
                .unwrap()
                .is_none()
        );
    }
}
