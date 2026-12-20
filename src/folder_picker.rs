//! Windows' own window for choosing a folder, the same one that other programs use.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{Error, HSTRING, w};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;

/// The folder the person chose, or `None` if they pressed Cancel.
pub type Choice = Result<Option<PathBuf>, Error>;

/// Opens the folder window, starting in `folder`, and returns right away. The choice arrives
/// later. Meanwhile our own window keeps drawing, but can't be clicked.
/// `when_done` is called as soon as the choice is there.
pub fn open(folder: &Path, when_done: impl FnOnce() + Send + 'static) -> Receiver<Choice> {
    let (sender, choice) = std::sync::mpsc::channel();
    let folder = folder.to_path_buf();
    // SAFETY: only asks which window of this thread is in use: the one with the button.
    let ours = unsafe { GetActiveWindow() } as usize; // as a number, so it can go to the thread
    std::thread::spawn(move || {
        // This only fails if our window is gone, and then nobody needs the answer.
        let _ = sender.send(choose(&folder, ours));
        when_done();
    });
    choice
}

/// Prepares this thread for Windows' folder window, and cleans up after it.
fn choose(folder: &Path, ours: usize) -> Choice {
    // SAFETY: undone below on the same thread, after everything that uses it is gone.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    let choice = ask(folder, HWND(ours as *mut _));
    // SAFETY: undoes the successful call above.
    unsafe { CoUninitialize() };
    choice
}

/// Shows the folder window in front of `ours` and waits until the person is done.
fn ask(folder: &Path, ours: HWND) -> Choice {
    // SAFETY: this thread was prepared in `choose`. All texts end with a zero and live until
    // the calls return. Windows gives us the path as a text that we copy and then give back.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(w!("Choose where Hermium saves your clips"))?;
        // Folders instead of files, and only real ones (not "This PC").
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        // If the folder doesn't exist (yet), Windows starts where you were last time.
        let start = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(folder), None);
        if let Ok(start) = start {
            dialog.SetFolder(&start)?;
        }
        if let Err(error) = dialog.Show(Some(ours)) {
            // Windows calls it an error when the person presses Cancel.
            let canceled = error.code() == ERROR_CANCELLED.to_hresult();
            return if canceled { Ok(None) } else { Err(error) };
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let chosen = HSTRING::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Ok(Some(PathBuf::from(chosen.to_os_string())))
    }
}
