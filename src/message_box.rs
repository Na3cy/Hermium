//! A normal Windows message box, for problems that make Hermium stop.
//!
//! The installed Hermium has no terminal window, so nobody would see a printed error.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::ptr::null_mut;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows_sys::core::w;

/// Shows `text` and waits until the person presses OK.
/// It doesn't force itself in front of other windows, because that could interrupt a game.
pub fn show_error(text: &str) {
    // Windows wants UTF-16 text that ends with a zero.
    let text: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: both texts end with a zero and live until the call returns. A null window means
    // the box doesn't belong to another window.
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            w!("Hermium"),
            MB_OK | MB_ICONERROR,
        )
    };
}
