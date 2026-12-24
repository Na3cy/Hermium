//! Listening for a keyboard shortcut (a "hotkey"), even while a game has focus.
//!
//! Hermium asks Windows to tell it whenever the shortcut is pressed
//! (`RegisterHotKey`). This does not read any other keys and does not touch
//! the game, so it is safe with anti-cheat. Only for "tap or hold" it also looks whether the
//! hotkey's own key is still down, right after it was pressed.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::time::{Duration, Instant};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

/// Holding a key this long is a hold. Letting go sooner is a tap.
const HOLD_TIME: Duration = Duration::from_millis(500);

/// How often to look whether the key is still down.
const HOLD_CHECK: Duration = Duration::from_millis(10);

/// A shortcut such as `Alt+F8`: modifier keys plus one normal key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    modifiers: u32,
    key: u32,
}

/// What can go wrong with a hotkey.
#[derive(Debug, thiserror::Error)]
pub enum HotkeyError {
    #[error(
        "\"{0}\" is not a hotkey Hermium understands. Use something like \"Alt+F8\" or \"Ctrl+Shift+S\""
    )]
    Invalid(String),
    #[error("could not use {0}. Another program may already use it, so pick a different hotkey")]
    InUse(String),
}

impl Hotkey {
    /// Reads text like `Ctrl+Shift+F9`. Modifiers: Ctrl, Alt, Shift, Win.
    /// Keys: A to Z, 0 to 9, F1 to F24.
    pub fn parse(text: &str) -> Result<Hotkey, HotkeyError> {
        let invalid = || HotkeyError::Invalid(text.to_string());
        let mut modifiers = MOD_NOREPEAT; // holding the key down counts as one press
        let mut key = None;

        for part in text.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers |= MOD_CONTROL,
                "alt" => modifiers |= MOD_ALT,
                "shift" => modifiers |= MOD_SHIFT,
                "win" | "windows" => modifiers |= MOD_WIN,
                _ if key.is_none() => key = Some(key_code(part).ok_or_else(invalid)?),
                _ => return Err(invalid()), // two normal keys
            }
        }
        Ok(Hotkey {
            modifiers,
            key: key.ok_or_else(invalid)?,
        })
    }

    /// Whether this is a key you type with, like `S` or `Shift+5`. Windows gives it only to Hermium
    /// then, so you can't type it anywhere else.
    pub fn stops_typing(self) -> bool {
        let is_letter_or_digit = self.key <= u32::from(b'Z'); // F1 to F24 come after the letters
        is_letter_or_digit && self.modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0
    }

    /// Asks Windows to send this program a message whenever the hotkey is pressed.
    /// Fails if another program (or another Hermium) already uses it.
    /// `id` is a number we pick; `wait_for_presses` hands it back so we know which hotkey it was.
    pub fn register(self, id: i32, name: &str) -> Result<(), HotkeyError> {
        // SAFETY: a null window handle means "send the message to this thread",
        // which is allowed. The other arguments are plain numbers.
        let registered =
            unsafe { RegisterHotKey(std::ptr::null_mut(), id, self.modifiers, self.key) };
        if registered == 0 {
            return Err(HotkeyError::InUse(name.to_string()));
        }
        Ok(())
    }

    /// Call this right after the hotkey was pressed. Waits until its key is let go (`false`, a
    /// tap) or was down for `HOLD_TIME` (`true`, a hold).
    pub fn is_held(self) -> bool {
        let pressed = Instant::now();
        while pressed.elapsed() < HOLD_TIME {
            if !is_down(self.key) {
                return false;
            }
            std::thread::sleep(HOLD_CHECK);
        }
        true
    }
}

/// Whether the key with this number is down right now.
fn is_down(key: u32) -> bool {
    let Ok(key) = i32::try_from(key) else {
        return false;
    };
    // SAFETY: `key` is a plain number, and Windows only answers with a number. It is below zero
    // while the key is down.
    unsafe { GetAsyncKeyState(key) < 0 }
}

/// Gives a hotkey back to Windows, so it can be used for something else. Does nothing if `id`
/// has no hotkey. Must run on the same thread that called `Hotkey::register`.
pub fn release(id: i32) {
    // SAFETY: a null window handle means "a hotkey of this thread". `id` is a plain number.
    unsafe { UnregisterHotKey(std::ptr::null_mut(), id) };
}

/// Calls `on_press` with the id every time one of our hotkeys is pressed, or with the
/// action's number when something is chosen in the tray menu.
/// Runs until the program stops. Must run on the same thread that called `Hotkey::register`.
pub fn wait_for_presses(mut on_press: impl FnMut(i32)) {
    // SAFETY: MSG is a plain struct of numbers and pointers, so all zeros is a valid value.
    let mut message: MSG = unsafe { std::mem::zeroed() };
    // GetMessageW waits (using no CPU) until Windows has a message for this thread.
    // SAFETY: `message` is a valid place for Windows to write the message into.
    while unsafe { GetMessageW(&raw mut message, std::ptr::null_mut(), 0, 0) } > 0 {
        // For a hotkey message, `wParam` holds the id we gave to `register`.
        // For a menu choice, it holds the action's number.
        if matches!(message.message, WM_HOTKEY | crate::tray::MENU_CHOSEN)
            && let Ok(id) = i32::try_from(message.wParam)
        {
            on_press(id);
        }
    }
}

/// Turns a key name such as `F8`, `S` or `5` into the number Windows uses for it.
fn key_code(name: &str) -> Option<u32> {
    let upper = name.to_ascii_uppercase();
    let mut chars = upper.chars();
    match (chars.next(), chars.next()) {
        // One letter or digit: Windows uses its ASCII code.
        (Some(c), None) if c.is_ascii_alphanumeric() => Some(u32::from(c)),
        // F1 to F24: codes 0x70 to 0x87.
        (Some('F'), Some(_)) => match upper[1..].parse::<u32>() {
            Ok(n @ 1..=24) => Some(0x70 + n - 1),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_hotkeys() {
        let hotkey = Hotkey::parse("Alt+F8").unwrap();
        assert_eq!(hotkey.key, 0x77);
        assert_eq!(hotkey.modifiers, MOD_ALT | MOD_NOREPEAT);

        let hotkey = Hotkey::parse("ctrl + shift + s").unwrap();
        assert_eq!(hotkey.key, u32::from('S'));
        assert_eq!(hotkey.modifiers, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT);

        assert_eq!(Hotkey::parse("F24").unwrap().key, 0x87);
        assert_eq!(Hotkey::parse("Win+5").unwrap().key, u32::from('5'));
    }

    #[test]
    fn a_letter_needs_ctrl_alt_or_win() {
        for (text, stops_typing) in [
            ("S", true),
            ("Shift+5", true),
            ("Z", true),
            ("Alt+S", false),
            ("Ctrl+Shift+S", false),
            ("Win+5", false),
            ("F9", false),
            ("Shift+F1", false),
        ] {
            let hotkey = Hotkey::parse(text).unwrap();
            assert_eq!(hotkey.stops_typing(), stops_typing, "{text}");
        }
    }

    #[test]
    fn rejects_nonsense() {
        for text in [
            "",
            "Alt",
            "Alt+",
            "F0",
            "F25",
            "Ctrl+A+B",
            "Alt+Space",
            "Hyper+F1",
        ] {
            assert!(Hotkey::parse(text).is_err(), "{text} should be rejected");
        }
    }
}
