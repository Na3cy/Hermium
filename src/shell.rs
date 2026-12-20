//! Two things File Explorer can do with a file, for our own windows: open it, and move it to the
//! Recycle Bin.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
    SHFILEOPSTRUCTW, SHFileOperationW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Opens `file` like a double-click does: a clip starts in your video player. Returns false if
/// Windows couldn't.
pub fn open(file: &Path) -> bool {
    let name = windows_text(file);
    // SAFETY: `name` ends with a zero and lives until the call returns. Null means "none", or
    // the normal thing to do with this kind of file.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            name.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    result as usize > 32 // how Windows says that it worked
}

/// Moves `file` to the Recycle Bin, so deleting by accident can be undone. Returns false if the
/// file is still there. If its drive has no Recycle Bin, Windows asks before deleting for good.
pub fn recycle(file: &Path) -> bool {
    delete(file, FOF_WANTNUKEWARNING)
}

/// Like `recycle`, but never shows a window, because you may be in a game. If the drive has no
/// Recycle Bin, the file is gone for good.
pub fn recycle_silently(file: &Path) -> bool {
    delete(file, FOF_SILENT)
}

fn delete(file: &Path, extra_flags: u32) -> bool {
    // Windows wants a list of files here, and one more zero says where the list ends.
    let mut names = windows_text(file);
    names.push(0);
    let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | extra_flags;
    let mut work = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: names.as_ptr(),
        fFlags: u16::try_from(flags).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: `work` is filled in, and `names` ends with two zeros and lives until the call returns.
    let result = unsafe { SHFileOperationW(&raw mut work) };
    result == 0 && work.fAnyOperationsAborted == 0
}

/// The full path of `file` the way Windows wants it: in UTF-16, with a zero at the end. The
/// Recycle Bin only works with full paths.
fn windows_text(file: &Path) -> Vec<u16> {
    let full = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    full.as_os_str().encode_wide().chain([0]).collect()
}
