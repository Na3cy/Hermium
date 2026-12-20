//! Starting FFmpeg, the program that does all the video work.
//!
//! FFmpeg is made for the terminal, so Windows gives it a black window of its own when the
//! program that starts it has none. Every part of Hermium starts FFmpeg through `command`,
//! which turns that window off.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// FFmpeg without a window and without keyboard input. The caller adds what it should do.
pub fn command() -> Command {
    let mut ffmpeg = Command::new("ffmpeg");
    ffmpeg.stdin(Stdio::null());
    // With `cargo run` there is a terminal. FFmpeg uses it too, so you can read its errors.
    if cfg!(not(debug_assertions)) {
        ffmpeg.creation_flags(CREATE_NO_WINDOW);
    }
    ffmpeg
}
