//! What File Explorer can do with a file, for our own windows: open it, show it in its folder, copy
//! it, and move it to the Recycle Bin. Copying text is here too, because it works the same.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, CLIPBOARD_FORMAT};
use windows_sys::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_WANTNUKEWARNING,
    SHFILEOPSTRUCTW, SHFileOperationW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Opens `file` like a double-click does: a clip starts in your video player, and a folder opens in
/// File Explorer. Returns false if Windows couldn't.
pub fn open(file: &Path) -> bool {
    // With a `\` at the end. Without it, Windows starts `Clips.exe` if that is next to a folder `Clips`.
    let folder = file.is_dir().then(|| file.join(""));
    start(folder.as_deref().unwrap_or(file), None)
}

/// Opens the folder of `file` in File Explorer, with the file selected. Returns false if the file
/// is gone, or if Windows couldn't.
pub fn show_in_folder(file: &Path) -> bool {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let explorer = Path::new(&windows).join("explorer.exe");
    // Without the file, File Explorer would open another folder.
    file.exists() && start(&explorer, Some(&select(file)))
}

/// Tells File Explorer to select `file`. A name can't have a `"` in it, so the path ends where it should.
fn select(file: &Path) -> Vec<u16> {
    let before = "/select,\"".encode_utf16();
    let mut path = windows_text(file);
    path.pop(); // the zero comes after the last `"`
    let after = "\"\0".encode_utf16();
    before.chain(path).chain(after).collect()
}

/// Opens `file`, or starts it with `arguments` if it is a program.
fn start(file: &Path, arguments: Option<&[u16]>) -> bool {
    let name = windows_text(file);
    let arguments = arguments.map_or(null(), <[u16]>::as_ptr);
    // SAFETY: `name` and `arguments` end with a zero and live until the call returns. Null means
    // "none", or the normal thing to do with this kind of file.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            name.as_ptr(),
            arguments,
            null(),
            SW_SHOWNORMAL,
        )
    };
    result as usize > 32 // how Windows says that it worked
}

/// Copies `file` like Ctrl+C in File Explorer does, so you can paste it in a chat or a folder.
/// Returns false if Windows couldn't.
pub fn copy(file: &Path) -> bool {
    put(&file_list(file), CF_HDROP)
}

/// Copies `text`, so you can paste it anywhere. Returns false if Windows couldn't.
pub fn copy_text(text: &str) -> bool {
    let letters = text.encode_utf16().chain([0]);
    let bytes: Vec<u8> = letters.flat_map(u16::to_le_bytes).collect();
    put(&bytes, CF_UNICODETEXT)
}

/// Puts `data` on the clipboard, as `kind`.
fn put(data: &[u8], kind: CLIPBOARD_FORMAT) -> bool {
    // Another program can be busy with the clipboard for a moment, so try a few times.
    let is_open = (0..10).any(|attempt| {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
        // SAFETY: null means that no window owns the clipboard. It is closed below.
        unsafe { OpenClipboard(null_mut()) != 0 }
    });
    if !is_open {
        return false;
    }
    // SAFETY: the clipboard is open. `memory` is as big as `data`, and only used while it is locked.
    // It belongs to Windows once `SetClipboardData` worked, and to us if it didn't.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len());
        let place = GlobalLock(memory).cast::<u8>();
        let mut copied = false;
        if !place.is_null() {
            place.copy_from_nonoverlapping(data.as_ptr(), data.len());
            GlobalUnlock(memory);
            copied = EmptyClipboard() != 0 && !SetClipboardData(kind.into(), memory).is_null();
        }
        if !copied {
            GlobalFree(memory);
        }
        CloseClipboard();
        copied
    }
}

/// A list with only `file` in it, the way Windows keeps copied files: 20 bytes about the list (a
/// `DROPFILES`), then the path, and one more zero that says where the list ends.
fn file_list(file: &Path) -> Vec<u8> {
    let about: [u32; 5] = [
        20, // where the path starts
        0, 0, 0, // only for dragging files
        1, // the path is in UTF-16
    ];
    let path = windows_text(file).into_iter().chain([0]);
    let about = about.into_iter().flat_map(u32::to_le_bytes);
    about.chain(path.flat_map(u16::to_le_bytes)).collect()
}

/// Moves `file` to the Recycle Bin, so deleting by accident can be undone. Returns false if the
/// file is still there. If its drive has no Recycle Bin, Windows asks before deleting for good.
pub fn recycle(file: &Path) -> bool {
    // Windows wants a list of files here, and one more zero says where the list ends.
    let mut names = windows_text(file);
    names.push(0);
    let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_WANTNUKEWARNING;
    let mut work = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: names.as_ptr(),
        fFlags: u16::try_from(flags).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: `work` is filled in, and `names` ends with two zeros and lives until the call returns.
    let result = unsafe { SHFileOperationW(&raw mut work) };
    result == 0 && work.fAnyOperationsAborted == 0
}

/// The full path of `file` the way Windows wants it: in UTF-16, with a zero at the end. The
/// Recycle Bin only works with full paths.
fn windows_text(file: &Path) -> Vec<u16> {
    let full = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    full.as_os_str().encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_explorer_gets_the_whole_path() {
        let text = select(Path::new("C:\\My clips\\Größe, 1.mp4"));
        let text = String::from_utf16(&text).unwrap();
        assert_eq!(text, "/select,\"C:\\My clips\\Größe, 1.mp4\"\0");
        assert!(!show_in_folder(Path::new("C:\\no such folder\\clip.mp4")));
    }

    #[test]
    fn a_copied_file_is_a_list_with_one_path() {
        let list = file_list(Path::new("C:\\é.mp4"));
        let (about, path) = list.split_at(20);
        assert_eq!(about[0], 20);
        assert_eq!(about[16], 1);
        let path: Vec<u16> = path
            .chunks(2)
            .map(|two| u16::from_le_bytes([two[0], two[1]]))
            .collect();
        assert_eq!(String::from_utf16(&path).unwrap(), "C:\\é.mp4\0\0");
    }
}
