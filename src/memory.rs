//! Keeping the memory of Hermium and FFmpeg low.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::os::windows::io::AsRawHandle;
use std::process::Child;
use windows_sys::Win32::System::Memory::{
    QUOTA_LIMITS_HARDWS_MAX_ENABLE, QUOTA_LIMITS_HARDWS_MIN_DISABLE, SetProcessWorkingSetSizeEx,
};
use windows_sys::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Lets Windows use all the memory of this program for something else. What we still need
/// comes back by itself as soon as we use it, so this is only worth it after a moment that
/// needed much more than usual.
pub fn give_back() {
    // SAFETY: both only concern our own program. If it fails, we just keep the memory.
    unsafe { EmptyWorkingSet(GetCurrentProcess()) };
}

/// Never lets `child` use more than `max_mb` megabytes of RAM at the same time. Windows takes away
/// what it hasn't used for a while, so a limit that is too low makes it slow, but never stops it.
pub fn limit(child: &Child, max_mb: usize) {
    const MB: usize = 1024 * 1024;
    // SAFETY: the handle stays valid while `child` exists, and the rest are plain numbers. If it
    // fails, the program works as before, just without the limit.
    unsafe {
        SetProcessWorkingSetSizeEx(
            child.as_raw_handle(),
            MB, // Windows wants a lowest amount too, but doesn't have to keep to it
            max_mb * MB,
            QUOTA_LIMITS_HARDWS_MIN_DISABLE | QUOTA_LIMITS_HARDWS_MAX_ENABLE,
        )
    };
}
