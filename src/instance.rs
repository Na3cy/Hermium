//! Makes sure only one Hermium records at a time.
//!
//! The first Hermium hangs a named tag in Windows (a "mutex" called `Local\Hermium`). A second
//! one finds the tag and knows Hermium is already running. Windows takes the tag down by itself
//! when Hermium ends, also after a crash.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::core::w;

/// Hangs the tag. Returns `false` if another Hermium already has it.
pub fn first() -> bool {
    // SAFETY: the name is a valid text that lives forever, and no security settings are given.
    // The handle is never closed on purpose: the tag must stay up as long as Hermium runs.
    unsafe {
        let tag = CreateMutexW(std::ptr::null(), 0, w!("Local\\Hermium"));
        tag.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
    }
}
