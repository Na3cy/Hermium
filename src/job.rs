//! Makes sure FFmpeg stops when Hermium stops, even if Hermium is closed
//! from Task Manager or crashes.
//!
//! Windows can group programs into a "job". We put FFmpeg in a job that is
//! set to end every program in it as soon as Hermium (the job's owner) is gone.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::os::windows::io::AsRawHandle;
use std::process::Child;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

/// Windows refused to set up the job.
#[derive(Debug, thiserror::Error)]
#[error("could not link FFmpeg to Hermium: {0}")]
pub struct JobError(std::io::Error);

/// Ties `child` to Hermium: when Hermium exits for any reason, Windows ends `child` too.
pub fn stop_with_hermium(child: &Child) -> Result<(), JobError> {
    let last_error = || JobError(std::io::Error::last_os_error());

    // SAFETY: null arguments mean "default security, no name", which is allowed.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return Err(last_error());
    }

    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let size = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
        .map_err(|_| JobError(std::io::Error::other("job settings too large")))?;

    // SAFETY: `job` is a valid handle we just created, and `limits` lives until the call returns.
    let ok = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size,
        )
    };
    if ok == 0 {
        return Err(last_error());
    }

    // SAFETY: both handles are valid. The child's handle stays valid while `child` exists.
    if unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) } == 0 {
        return Err(last_error());
    }

    // We never close `job` on purpose: Windows closes it when Hermium exits,
    // and that is what ends FFmpeg.
    Ok(())
}
