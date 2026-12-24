//! Makes sure FFmpeg stops when Hermium stops, even if Hermium is closed
//! from Task Manager or crashes.
//!
//! Windows can group programs into a "job". We put FFmpeg in a job that is
//! set to end every program in it as soon as Hermium (the job's owner) is gone.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::Child;
use std::sync::{Mutex, PoisonError};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

/// Windows refused to set up the job.
#[derive(Debug, thiserror::Error)]
#[error("could not link FFmpeg to Hermium: {0}")]
pub struct JobError(std::io::Error);

/// The one job for every FFmpeg. It is made for the first one and kept for the others, because each
/// job stays open until Hermium exits. We never close it ourselves: Windows does that when Hermium
/// is gone, and that is what ends FFmpeg.
static JOB: Mutex<Option<OwnedHandle>> = Mutex::new(None);

/// Ties `child` to Hermium: when Hermium exits for any reason, Windows ends `child` too.
/// If Windows refuses that, this ends `child` right away, so it never goes on without Hermium.
pub fn stop_with_hermium(child: &mut Child) -> Result<(), JobError> {
    tie(child).inspect_err(|_| {
        let _ = child.kill(); // it may have just stopped by itself, which is fine
        let _ = child.wait();
    })
}

fn tie(child: &Child) -> Result<(), JobError> {
    // "Poisoned" means another thread crashed while holding the lock. The job is still fine then.
    let mut kept = JOB.lock().unwrap_or_else(PoisonError::into_inner);
    let job = match kept.take() {
        Some(job) => job,
        None => new_job()?,
    };
    let job = kept.insert(job);

    // SAFETY: both handles are valid. The child's handle stays valid while `child` exists.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
        return Err(last_error());
    }
    Ok(())
}

/// Makes a job that ends every program in it when Hermium exits.
fn new_job() -> Result<OwnedHandle, JobError> {
    // SAFETY: null arguments mean "default security, no name", which is allowed.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return Err(last_error());
    }
    // SAFETY: we just made `job`, and nothing else closes it.
    let job = unsafe { OwnedHandle::from_raw_handle(job) };

    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let size = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
        .map_err(|_| JobError(std::io::Error::other("job settings too large")))?;

    // SAFETY: `job` is a valid handle, and `limits` lives until the call returns.
    let ok = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size,
        )
    };
    if ok == 0 {
        return Err(last_error());
    }
    Ok(job)
}

fn last_error() -> JobError {
    JobError(std::io::Error::last_os_error())
}
