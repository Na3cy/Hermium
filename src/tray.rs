//! The Hermium icon in the tray (next to the clock) and its menu.
//!
//! Windows sends mouse clicks on a tray icon to a window, so Hermium makes one that
//! is never shown. Clicking the icon opens a small menu, and the choice goes to the
//! same place as the hotkeys (`hotkey::wait_for_presses`), as a number.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, GetCursorPos,
    IDI_APPLICATION, LoadIconW, MF_STRING, PostMessageW, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu, WM_APP, WM_LBUTTONUP,
    WM_RBUTTONUP, WNDCLASSW,
};
use windows_sys::core::{PCWSTR, w};

/// The menu, from top to bottom: the action's number and the text people see.
const MENU: [(i32, PCWSTR); 4] = [
    (crate::SAVE_CLIP, w!("Save clip")),
    (crate::OPEN_CLIPS, w!("Open clips folder")),
    (crate::OPEN_SETTINGS, w!("Open settings")),
    (crate::QUIT, w!("Quit Hermium")),
];

/// Windows sends our hidden window this message when the mouse does something on the icon.
const ICON_CLICKED: u32 = WM_APP + 1;
/// We send this message to ourselves when a menu item is chosen. `wParam` is the action's number.
pub const MENU_CHOSEN: u32 = WM_APP + 2;
/// The number of the message Windows sends when the taskbar restarts (0 = not known yet).
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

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
    /// Shows the icon. Must run on the same thread as `hotkey::wait_for_presses`.
    pub fn show() -> Result<Tray, TrayError> {
        let class = w!("HermiumTray");
        // SAFETY: `class` and the message name are valid texts that live forever, null means
        // "this program" or "none", and `on_message` has the shape Windows expects.
        let window = unsafe {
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
            // Never made visible, so the size and position don't matter.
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
        };
        if window.is_null() || !add_icon(window) {
            return Err(TrayError(std::io::Error::last_os_error()));
        }
        Ok(Tray { window })
    }

    /// Takes the icon away. Without this it stays until the mouse moves over it.
    pub fn remove(&self) {
        let data = icon_data(self.window);
        // SAFETY: `data` is filled in and lives until the call returns.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) };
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

/// Puts the icon next to the clock. Returns false if Windows refused.
fn add_icon(window: HWND) -> bool {
    let mut data = icon_data(window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = ICON_CLICKED;
    for (to, from) in data.szTip.iter_mut().zip("Hermium".encode_utf16()) {
        *to = from;
    }
    // SAFETY: `1 as PCWSTR` is how Windows wants icon number 1 (the one build.rs puts in
    // hermium.exe); it is never read as text. `data` lives until the call returns.
    unsafe {
        data.hIcon = LoadIconW(GetModuleHandleW(null()), 1 as PCWSTR);
        if data.hIcon.is_null() {
            data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION); // built without our icon
        }
        Shell_NotifyIconW(NIM_ADD, &raw const data) != 0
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
    // The taskbar crashed and came back without our icon, so add it again.
    if message != 0 && message == TASKBAR_CREATED.load(Ordering::Relaxed) {
        add_icon(window);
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
        if chosen != 0 {
            PostMessageW(window, MENU_CHOSEN, usize::try_from(chosen).unwrap_or(0), 0);
        }
        DestroyMenu(menu);
    }
}
