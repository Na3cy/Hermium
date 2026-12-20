//! Giving memory back to Windows that we don't need anymore.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use windows_sys::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Lets Windows use all the memory of this program for something else. What we still need
/// comes back by itself as soon as we use it, so this is only worth it after a moment that
/// needed much more than usual.
pub fn give_back() {
    // SAFETY: both only concern our own program. If it fails, we just keep the memory.
    unsafe { EmptyWorkingSet(GetCurrentProcess()) };
}
