//! Closes Hermium's own windows when you quit, and brings them back to the front. It also finds the
//! windows of a game, so Hermium can tell which screen it is on.
//!
//! Every window is its own program (see `window.rs`), so it would stay open without this, and an
//! uninstaller could not delete `hermium.exe`.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::process::Child;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SW_RESTORE,
    SetForegroundWindow, ShowWindow, WM_CLOSE,
};
use windows_sys::core::BOOL;

/// Asks the windows of `program` to close, like a click on their X. A window that is shrinking a
/// clip still finishes that, because half a video would stay behind if we ended it right away.
pub fn ask(program: &mut Child) {
    if !matches!(program.try_wait(), Ok(None)) {
        return; // already closed
    }
    for window in windows_of(program.id()) {
        // SAFETY: this only passes on the window that Windows gave us and plain numbers.
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    }
}

/// Puts the window of `program` in front of the others, also if it was minimized. Returns `false`
/// if it has none, for example because you closed it while it still shrinks a clip.
pub fn bring_to_front(program: &Child) -> bool {
    let windows = windows_of(program.id());
    for &window in &windows {
        // SAFETY: these only pass on the window that Windows gave us and a plain number.
        unsafe {
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
    }
    !windows.is_empty()
}

/// A program, and the windows of it that were found so far.
struct Search {
    program: u32,
    found: Vec<HWND>,
}

/// The windows of the program with process number `program` that you can see. Minimized ones
/// count too.
pub fn windows_of(program: u32) -> Vec<HWND> {
    let mut search = Search {
        program,
        found: Vec::new(),
    };
    // SAFETY: `add_window` has the shape Windows expects. Windows only calls it before
    // `EnumWindows` returns, so `search` is still there and nothing else uses it.
    unsafe { EnumWindows(Some(add_window), &raw mut search as LPARAM) };
    search.found
}

/// Windows calls this for every open window. `search` points to a `Search`.
unsafe extern "system" fn add_window(window: HWND, search: LPARAM) -> BOOL {
    let mut owner = 0;
    // SAFETY: `windows_of` passes a valid `Search`, and `owner` is a valid place for Windows to
    // write to. The other calls only pass on the window that Windows gave us.
    unsafe {
        let search = &mut *(search as *mut Search);
        GetWindowThreadProcessId(window, &raw mut owner);
        // A program also has hidden helper windows, which must stay.
        if owner == search.program && IsWindowVisible(window) != 0 {
            search.found.push(window);
        }
    }
    1 // go on with the next window
}
