//! Closes Hermium's own windows when you quit.
//!
//! Every window is its own program (see `window.rs`), so it would stay open without this, and an
//! uninstaller could not delete `hermium.exe`.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::process::Child;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};
use windows_sys::core::BOOL;

/// Asks the windows of `program` to close, like a click on their X. A window that is shrinking a
/// clip still finishes that, because half a video would stay behind if we ended it right away.
pub fn ask(program: &mut Child) {
    if !matches!(program.try_wait(), Ok(None)) {
        return; // already closed
    }
    if let Ok(id) = LPARAM::try_from(program.id()) {
        // SAFETY: `ask_window` has the shape Windows expects, and `id` is a plain number.
        unsafe { EnumWindows(Some(ask_window), id) };
    }
}

/// Windows calls this for every open window. `program` is the number of the program to close.
unsafe extern "system" fn ask_window(window: HWND, program: LPARAM) -> BOOL {
    let mut owner = 0;
    // SAFETY: `owner` is a valid place for Windows to write to. The other calls only pass on the
    // window that Windows gave us and plain numbers.
    unsafe {
        GetWindowThreadProcessId(window, &raw mut owner);
        // A program also has hidden helper windows, which must stay.
        if LPARAM::try_from(owner) == Ok(program) && IsWindowVisible(window) != 0 {
            PostMessageW(window, WM_CLOSE, 0, 0);
        }
    }
    1 // go on with the next window
}
