//! Starting FFmpeg, the program that does all the video work.
//!
//! FFmpeg is made for the terminal, so Windows gives it a black window of its own when the
//! program that starts it has none. Every part of Hermium starts FFmpeg through `command`,
//! which hides that window. Starting it without any terminal would save 1 MB, but the FFmpeg from
//! Scoop or Chocolatey is a small starter for the real one, which then gets a window that you see.

use crate::log;
use std::os::windows::process::CommandExt;
use std::process::{Command, ExitStatus, Stdio};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// The number FFmpeg stops with if there is no space left on the disk.
pub const DISK_FULL: i32 = -28;

/// Whether FFmpeg stopped because there is no space left on the disk it writes to.
pub fn disk_was_full(status: ExitStatus) -> bool {
    status.code() == Some(DISK_FULL)
}

/// The number FFmpeg stops with if Windows doesn't let it write the file.
pub const NOT_ALLOWED: i32 = -13;

/// What to say if that happens in the clips folder.
pub const CLIPS_FOLDER_NOT_ALLOWED: &str =
    "Windows doesn't let Hermium write to your clips folder. Choose another one in the settings";

/// Whether FFmpeg stopped because Windows doesn't let it write to the folder, for example a
/// folder of another user.
pub fn was_not_allowed(status: ExitStatus) -> bool {
    status.code() == Some(NOT_ALLOWED)
}

/// For everything that makes new sound from a clip. Where Trim took a part out, a few milliseconds of
/// sound are left over. The clip says when each bit of sound belongs, but FFmpeg ignores that and
/// plays all of it, so the sound gets later with every part. This puts it back in its place when
/// it is more than 0.01 seconds off. Other clips sound exactly the same as without it.
pub const SOUND_IN_TIME: &str = "aresample=async=1:min_hard_comp=0.01";

/// FFmpeg without a window and without keyboard input. What it says goes to the log. The caller
/// adds what it should do.
pub fn command() -> Command {
    let mut ffmpeg = Command::new("ffmpeg");
    ffmpeg.stdin(Stdio::null());
    ffmpeg.creation_flags(CREATE_NO_WINDOW);
    // A pipe works like a straw: FFmpeg talks into one end, and the log listens at the other.
    // Without one, FFmpeg works just as well, only its errors are lost.
    if let Ok((listen, talk)) = std::io::pipe() {
        ffmpeg.stderr(talk);
        log::follow("FFmpeg", listen);
    }
    ffmpeg
}
