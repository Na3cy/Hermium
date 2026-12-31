//! The Hermium icon in the tray (next to the clock) and its menu.
//!
//! Windows sends mouse clicks on a tray icon to a window, so Hermium makes one that
//! is never shown. Clicking the icon opens a small menu, and the choice goes to the
//! same place as the hotkeys (`hotkey::wait_for_presses`), as a number.
//!
//! All of this runs on its own thread. An open menu keeps its thread busy, and the
//! hotkeys have to keep working in the meantime.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use crate::{log, new_version};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    GetCursorPos, GetMessageW, IDI_APPLICATION, KillTimer, LoadIconW, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, MSG, PostMessageW, PostThreadMessageW, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, SetTimer, TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu, WM_APP,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};
use windows_sys::core::{PCWSTR, w};

/// The menu, from top to bottom: the action's number and the text people see.
const MENU: [(i32, PCWSTR); 8] = [
    (crate::SAVE_CLIP, w!("Save clip")),
    (crate::OPEN_LAST_CLIP, w!("Open last clip")),
    (crate::SHOW_CLIPS, w!("My clips...")),
    (crate::TRIM_CLIP, w!("Trim last clip...")),
    (crate::SHRINK_CLIP, w!("Shrink last clip for Discord")),
    (crate::OPEN_CLIPS, w!("Open clips folder")),
    (crate::OPEN_SETTINGS, w!("Open settings")),
    (crate::QUIT, w!("Quit Hermium")),
];

/// Windows sends our hidden window this message when the mouse does something on the icon.
const ICON_CLICKED: u32 = WM_APP + 1;
/// We send this message to the main thread when a menu item is chosen. `wParam` is the action's number.
pub const MENU_CHOSEN: u32 = WM_APP + 2;
/// Tries again to show the icon, if Windows refused.
const ICON_TIMER: usize = 1;
const ICON_RETRY_MS: u32 = 2000;
/// The number of the main thread, which waits for hotkeys and menu choices.
static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);
/// The number of the message Windows sends when the taskbar restarts (0 = not known yet).
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// The hidden window the icon belongs to, as a plain number (0 = there is no icon).
static ICON_WINDOW: AtomicUsize = AtomicUsize::new(0);
/// What the icon says when you point at it. Empty until the recording starts.
static STATUS: Mutex<String> = Mutex::new(String::new());

/// Windows refused to show the icon.
#[derive(Debug, thiserror::Error)]
#[error("could not show the tray icon: {0}")]
pub struct TrayError(std::io::Error);

/// The icon next to the clock.
#[derive(Debug)]
pub struct Tray {
    window: HWND,
}

impl Tray {
    /// Shows the icon. Must be called on the thread that runs `hotkey::wait_for_presses`.
    pub fn show() -> Result<Tray, TrayError> {
        // SAFETY: only asks for the number of the current thread.
        MAIN_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);

        // The new thread reports back once, with the window or the reason it failed.
        let (report, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let window = create_window();
            let failed = window.is_null();
            let _ = report.send(if failed {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(window as usize) // a plain number, because a pointer can't change threads
            });
            if !failed {
                if !show_icon(window) {
                    log::problem("warning: Windows can't show the tray icon yet. Trying again.");
                }
                handle_messages();
            }
        });
        match result.recv() {
            Ok(Ok(window)) => Ok(Tray {
                window: window as HWND,
            }),
            Ok(Err(error)) => Err(TrayError(error)),
            Err(error) => Err(TrayError(std::io::Error::other(error))),
        }
    }

    /// Takes the icon away. Without this it stays until the mouse moves over it.
    pub fn remove(&self) {
        let data = icon_data(self.window);
        // SAFETY: `data` is filled in and lives until the call returns.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) };
    }
}

/// Changes what the icon says when you point at it, and the gray lines at the top of its menu.
/// Any thread can use this.
pub fn show_status(text: &str) {
    let mut status = STATUS.lock().unwrap_or_else(PoisonError::into_inner);
    if *status == text {
        return; // nothing new, so don't bother Windows
    }
    text.clone_into(&mut status);
    drop(status);
    let window = ICON_WINDOW.load(Ordering::Relaxed);
    if window == 0 {
        return;
    }
    let mut data = icon_data(window as HWND);
    data.uFlags = NIF_TIP;
    copy_text(&mut data.szTip, text);
    // SAFETY: `data` is filled in and lives until the call returns.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const data) };
}

/// What the icon says right now.
fn status() -> String {
    let status = STATUS.lock().unwrap_or_else(PoisonError::into_inner);
    if status.is_empty() {
        "Hermium".to_string()
    } else {
        status.clone()
    }
}

/// Asks the main thread to do something, as if it was chosen in the menu. Any thread can use this.
pub fn send_to_main(action: i32) {
    // SAFETY: only sends plain numbers. If the thread doesn't exist, nothing happens.
    unsafe {
        PostThreadMessageW(
            MAIN_THREAD.load(Ordering::Relaxed),
            MENU_CHOSEN,
            usize::try_from(action).unwrap_or(0),
            0,
        )
    };
}

/// Copies `text` into one of the form's fixed-size boxes. Text that is too long is cut off
/// between two letters, because some (like emoji) take two places and half of one is garbage.
/// The last place always stays zero, because that is how Windows knows where the text ends.
fn copy_text(to: &mut [u16], text: &str) {
    let mut used = 0;
    for letter in text.chars() {
        let size = letter.len_utf16();
        if used + size >= to.len() {
            break; // no room for the whole letter
        }
        letter.encode_utf16(&mut to[used..used + size]);
        used += size;
    }
}

/// Makes the window that is never shown. Returns null if Windows refused.
fn create_window() -> HWND {
    let class = w!("HermiumTray");
    // SAFETY: `class` and the message name are valid texts that live forever, null means
    // "this program" or "none", and `on_message` has the shape Windows expects.
    unsafe {
        let program = GetModuleHandleW(null());
        let kind = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: program,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&raw const kind);
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );
        // Never made visible, so the size and position (the zeros) don't matter.
        CreateWindowExW(
            0,
            class,
            class,
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            program,
            null(),
        )
    }
}

/// Passes every message for the windows of this thread to their `on_message`. Runs until the
/// program stops.
pub fn handle_messages() {
    let mut message = MSG::default();
    // SAFETY: `message` is a valid place for Windows to write to, and is filled in
    // before it is passed on.
    unsafe {
        while GetMessageW(&raw mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&raw const message);
        }
    }
}

/// The form we fill in for Windows, with the parts that say which icon it is about.
fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

/// Puts the icon next to the clock. If Windows refuses, for example because it is too busy right
/// after you sign in, this returns false and tries again in a moment.
fn show_icon(window: HWND) -> bool {
    let shown = add_icon(window);
    // SAFETY: `window` is our own window, and the rest are plain numbers. Setting a timer that
    // already runs only starts it over, and stopping one that doesn't run does nothing.
    unsafe {
        if shown {
            KillTimer(window, ICON_TIMER);
        } else {
            SetTimer(window, ICON_TIMER, ICON_RETRY_MS, None);
        }
    }
    shown
}

/// Asks Windows once to put the icon next to the clock. Returns false if it refused.
fn add_icon(window: HWND) -> bool {
    let mut data = icon_data(window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = ICON_CLICKED;
    copy_text(&mut data.szTip, &status());
    ICON_WINDOW.store(window as usize, Ordering::Relaxed);
    // SAFETY: `1 as PCWSTR` is how Windows wants icon number 1 (the one build.rs puts in
    // hermium.exe); it is never read as text. `data` lives until the call returns.
    unsafe {
        data.hIcon = LoadIconW(GetModuleHandleW(null()), 1 as PCWSTR);
        if data.hIcon.is_null() {
            data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION); // built without our icon
        }
        // If Windows was only slow to answer, the icon can be there already. It can't be added
        // twice, but it can be changed.
        Shell_NotifyIconW(NIM_ADD, &raw const data) != 0
            || Shell_NotifyIconW(NIM_MODIFY, &raw const data) != 0
    }
}

/// Windows calls this for every message to our hidden window.
unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == ICON_CLICKED {
        // `lparam` says what the mouse did. Both a left and a right click open the menu.
        if matches!(u32::try_from(lparam), Ok(WM_LBUTTONUP | WM_RBUTTONUP)) {
            open_menu(window);
        }
        return 0;
    }
    if message == WM_TIMER && wparam == ICON_TIMER {
        show_icon(window);
        return 0;
    }
    // The taskbar crashed and came back without our icon, so add it again.
    if message != 0 && message == TASKBAR_CREATED.load(Ordering::Relaxed) {
        show_icon(window);
    }
    // SAFETY: passes on exactly what Windows gave us, for its normal handling.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Opens the menu at the mouse and sends the choice as a `MENU_CHOSEN` message.
fn open_menu(window: HWND) {
    let mut mouse = POINT::default();
    // SAFETY: `menu` is valid until we destroy it at the end, the texts in `MENU` live
    // forever, and `mouse` is a valid place for Windows to write to.
    unsafe {
        let menu = CreatePopupMenu();
        for line in status().lines() {
            // In a menu, "&" underlines the next letter. Two of them make a normal "&".
            let line: Vec<u16> = line.replace('&', "&&").encode_utf16().chain([0]).collect();
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, line.as_ptr()); // Windows copies the text
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        if let Some(version) = new_version::to_get() {
            let text = format!("Get Hermium {version}...\0");
            let text: Vec<u16> = text.encode_utf16().collect();
            let action = usize::try_from(crate::GET_NEW_VERSION).unwrap_or(0);
            AppendMenuW(menu, MF_STRING, action, text.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        }
        for (action, text) in MENU {
            AppendMenuW(menu, MF_STRING, usize::try_from(action).unwrap_or(0), text);
        }
        GetCursorPos(&raw mut mouse);
        // Without this, the menu would stay open when you click somewhere else.
        SetForegroundWindow(window);
        // Waits for a choice. 0 means the menu was closed without one.
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            mouse.x,
            mouse.y,
            0,
            window,
            null(),
        );
        // Windows needs a message after the menu closes, even an empty one. Without it, the
        // menu can close by itself the next time it opens.
        PostMessageW(window, WM_NULL, 0, 0);
        if chosen != 0 {
            send_to_main(chosen);
        }
        DestroyMenu(menu);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_off_and_still_ends_with_zero() {
        let mut small = [0; 4];
        copy_text(&mut small, "abcdef");
        assert_eq!(small, [97, 98, 99, 0]); // a, b, c and the end

        let mut roomy = [0; 4];
        copy_text(&mut roomy, "a");
        assert_eq!(roomy, [97, 0, 0, 0]);
    }

    #[test]
    fn an_emoji_is_never_cut_in_half() {
        // "ab" plus an emoji needs 4 places and the end, so the emoji does not fit in 4.
        let mut small = [0; 4];
        copy_text(&mut small, "ab\u{1F3AE}");
        assert_eq!(small, [97, 98, 0, 0]);

        let mut enough = [0; 5];
        copy_text(&mut enough, "ab\u{1F3AE}");
        assert_eq!(enough, [97, 98, 0xD83C, 0xDFAE, 0]);
    }
}
