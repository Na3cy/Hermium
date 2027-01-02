//! Listening for a keyboard shortcut (a "hotkey"), even while a game has focus.
//!
//! Hermium asks Windows to tell it whenever the shortcut is pressed
//! (`RegisterHotKey`). This does not read any other keys and does not touch
//! the game, so it is safe with anti-cheat. Only for "tap or hold" it also looks whether the
//! hotkey's own key is still down, right after it was pressed.
//!
//! Windows doesn't do this for the side buttons of a mouse. If one of them is a hotkey, Hermium looks
//! about 60 to 100 times a second whether it is down. That doesn't touch the game either. There is
//! another way, a "hook", but then every movement of the mouse would have to wait for Hermium.
//! It looks at the buttons of a controller just as often, see controller.rs.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use crate::controller::{self, Controllers};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PostThreadMessageW, WM_HOTKEY,
};

/// Holding a key this long is a hold. Letting go sooner is a tap.
const HOLD_TIME: Duration = Duration::from_millis(500);

/// How often to look whether the key is still down.
const HOLD_CHECK: Duration = Duration::from_millis(10);

/// The side buttons of a mouse, with the names that games use for them.
const SIDE_BUTTONS: [(&str, u32); 2] = [
    ("mouse4", VK_XBUTTON1 as u32),
    ("mouse5", VK_XBUTTON2 as u32),
];

/// How often to look whether a button of the mouse or a controller is down.
const BUTTON_CHECK: Duration = Duration::from_millis(10);

/// Some programs make a `PlayStation` controller look like an Xbox one too. Then one press comes twice,
/// almost at the same time, and counts once.
const SAME_PRESS: Duration = Duration::from_millis(100);

/// A shortcut such as `Alt+F8`: modifier keys plus one normal key or a side button of the mouse.
/// Or one or more buttons of a controller, such as `PadView+PadRB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    modifiers: u32,
    /// The normal key or the side button. 0 if this is for a controller.
    key: u32,
    /// The buttons of a controller that have to be down together. 0 if this is not for one.
    buttons: u16,
}

/// What can go wrong with a hotkey.
#[derive(Debug, thiserror::Error)]
pub enum HotkeyError {
    #[error(
        "\"{0}\" is not a hotkey Hermium understands. Use something like \"Alt+F8\", \"Ctrl+Shift+S\", \"Mouse4\" or \"PadView+PadRB\""
    )]
    Invalid(String),
    #[error("could not use {0}. Another program may already use it, so pick a different hotkey")]
    InUse(String),
}

impl Hotkey {
    /// Reads text like `Ctrl+Shift+F9`. Modifiers: Ctrl, Alt, Shift, Win.
    /// Keys: A to Z, 0 to 9, F1 to F24, and Mouse4 and Mouse5 for the side buttons of a mouse.
    /// Or only buttons of a controller, like `PadView+PadRB`.
    pub fn parse(text: &str) -> Result<Hotkey, HotkeyError> {
        let invalid = || HotkeyError::Invalid(text.to_string());
        let mut modifiers = MOD_NOREPEAT; // holding the key down counts as one press
        let mut key = None;
        let mut buttons = 0;

        for part in text.split('+').map(str::trim) {
            if let Some(button) = controller::button(part) {
                buttons |= button;
                continue;
            }
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers |= MOD_CONTROL,
                "alt" => modifiers |= MOD_ALT,
                "shift" => modifiers |= MOD_SHIFT,
                "win" | "windows" => modifiers |= MOD_WIN,
                _ if key.is_none() => key = Some(key_code(part).ok_or_else(invalid)?),
                _ => return Err(invalid()), // two normal keys
            }
        }
        if buttons != 0 && (key.is_some() || modifiers != MOD_NOREPEAT) {
            return Err(invalid()); // half on the keyboard and half on the controller
        }
        if buttons == 0 && key.is_none() {
            return Err(invalid());
        }
        Ok(Hotkey {
            modifiers,
            key: key.unwrap_or(0),
            buttons,
        })
    }

    /// Whether this is a key you type with, like `S` or `Shift+5`. Windows gives it only to Hermium
    /// then, so you can't type it anywhere else.
    pub fn stops_typing(self) -> bool {
        // The side buttons of a mouse come before the digits, and F1 to F24 after the letters.
        let is_letter_or_digit = (u32::from(b'0')..=u32::from(b'Z')).contains(&self.key);
        is_letter_or_digit && self.modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0
    }

    /// Asks Windows to send this program a message whenever the hotkey is pressed.
    /// Fails if another program (or another Hermium) already uses it.
    /// `id` is a number we pick; `wait_for_presses` hands it back so we know which hotkey it was.
    /// Buttons of the mouse and a controller always work, because other programs can use them too.
    pub fn register(self, id: i32, name: &str) -> Result<(), HotkeyError> {
        if self.buttons != 0 || self.is_side_button() {
            watch_button(id, self);
            return Ok(());
        }
        // SAFETY: a null window handle means "send the message to this thread",
        // which is allowed. The other arguments are plain numbers.
        let registered =
            unsafe { RegisterHotKey(std::ptr::null_mut(), id, self.modifiers, self.key) };
        if registered == 0 {
            return Err(HotkeyError::InUse(name.to_string()));
        }
        Ok(())
    }

    /// Whether the key is down right now, or all buttons of the controller.
    fn is_down(self) -> bool {
        if self.buttons == 0 {
            is_down(self.key)
        } else {
            controller::are_down(self.buttons)
        }
    }

    fn is_side_button(self) -> bool {
        SIDE_BUTTONS.iter().any(|&(_, button)| button == self.key)
    }

    /// Ctrl, Alt, Shift and Win, as far as this hotkey needs them.
    fn needed(self) -> u32 {
        self.modifiers & !MOD_NOREPEAT
    }

    /// Call this right after the hotkey was pressed. Waits until its key is let go (`false`, a
    /// tap) or was down for `HOLD_TIME` (`true`, a hold).
    pub fn is_held(self) -> bool {
        let pressed = Instant::now();
        while pressed.elapsed() < HOLD_TIME {
            if !self.is_down() {
                return false;
            }
            std::thread::sleep(HOLD_CHECK);
        }
        true
    }
}

/// Whether the key with this number is down right now.
fn is_down(key: u32) -> bool {
    key_state(key) < 0
}

/// What Windows knows about the key with this number. It is below zero while the key is down, and
/// odd if the key was pressed since the last time a program asked.
fn key_state(key: u32) -> i16 {
    let Ok(key) = i32::try_from(key) else {
        return 0;
    };
    // SAFETY: `key` is a plain number, and Windows only answers with a number.
    unsafe { GetAsyncKeyState(key) }
}

/// Gives a hotkey back to Windows, so it can be used for something else. Does nothing if `id`
/// has no hotkey. Must run on the same thread that called `Hotkey::register`.
pub fn release(id: i32) {
    watched().hotkeys.retain(|&(watched, _)| watched != id);
    // SAFETY: a null window handle means "a hotkey of this thread". `id` is a plain number.
    unsafe { UnregisterHotKey(std::ptr::null_mut(), id) };
}

/// The hotkeys with a side button of the mouse or buttons of a controller.
struct Watched {
    /// Each one with its id.
    hotkeys: Vec<(i32, Hotkey)>,
    /// Whether there is a thread that looks at the buttons. Without such hotkeys there is none.
    running: bool,
}

static WATCHED: Mutex<Watched> = Mutex::new(Watched {
    hotkeys: Vec::new(),
    running: false,
});

fn watched() -> MutexGuard<'static, Watched> {
    WATCHED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// From now on, sends this thread the same message as Windows does for a key, whenever `hotkey` is
/// pressed.
fn watch_button(id: i32, hotkey: Hotkey) {
    let mut watched = watched();
    watched.hotkeys.push((id, hotkey));
    if !watched.running {
        watched.running = true;
        // SAFETY: only asks for the number of the current thread.
        let thread = unsafe { GetCurrentThreadId() };
        std::thread::spawn(move || look_at_buttons(thread));
    }
}

/// Looks at the buttons until no hotkey needs them anymore.
fn look_at_buttons(thread: u32) {
    let look = || SIDE_BUTTONS.map(|(_, button)| key_state(button));
    let mut before = look(); // a click from before this doesn't count
    let mut controllers = Controllers::default();
    let mut last: Option<(i32, Instant)> = None;
    loop {
        std::thread::sleep(BUTTON_CHECK);
        let now = look();
        let mut watched = watched();
        if watched.hotkeys.is_empty() {
            watched.running = false;
            return;
        }
        let mut ids = Vec::new();
        for (place, (_, button)) in SIDE_BUTTONS.into_iter().enumerate() {
            if is_new_press(before[place], now[place]) {
                ids.extend(pressed(&watched.hotkeys, button, modifiers_down()));
            }
        }
        before = now;
        // Without a hotkey for it, don't look at the controller at all.
        if watched
            .hotkeys
            .iter()
            .any(|(_, hotkey)| hotkey.buttons != 0)
        {
            for (before, now) in controllers.look() {
                let Some(id) = pressed_together(&watched.hotkeys, before, now) else {
                    continue;
                };
                if last.is_none_or(|(old, time)| old != id || time.elapsed() > SAME_PRESS) {
                    ids.push(id);
                    last = Some((id, Instant::now()));
                }
            }
        } else {
            // Or a PlayStation controller would go on sending, and nobody reads it.
            controllers = Controllers::default();
        }
        for id in ids {
            let id = usize::try_from(id).unwrap_or(0);
            // SAFETY: only sends plain numbers. If the thread is gone, nothing happens.
            unsafe { PostThreadMessageW(thread, WM_HOTKEY, id, 0) };
        }
    }
}

/// Whether a button was pressed between two looks at its `key_state`. A very quick click is already
/// over at the second look, but then the state is odd. Another program can ask first, and then it is
/// even, so a button that went down counts too.
fn is_new_press(before: i16, now: i16) -> bool {
    let went_down = before >= 0 && now < 0;
    went_down || now & 1 == 1
}

/// The id of the hotkey for this `button` while `modifiers` are down. In a game you often hold Shift or
/// Ctrl for something else, so `Mouse4` works then too, unless `Shift+Mouse4` is another hotkey.
fn pressed(hotkeys: &[(i32, Hotkey)], button: u32, modifiers: u32) -> Option<i32> {
    hotkeys
        .iter()
        .filter(|(_, hotkey)| hotkey.key == button && hotkey.needed() & !modifiers == 0)
        .max_by_key(|(_, hotkey)| hotkey.needed().count_ones())
        .map(|&(id, _)| id)
}

/// The id of the hotkey whose last button on the controller just went down. Other buttons may be down
/// too, because you are playing. If two hotkeys fit, it is the one with more buttons.
fn pressed_together(hotkeys: &[(i32, Hotkey)], before: u16, now: u16) -> Option<i32> {
    hotkeys
        .iter()
        .filter(|(_, hotkey)| {
            hotkey.buttons != 0
                && controller::has_all(now, hotkey.buttons)
                && !controller::has_all(before, hotkey.buttons)
        })
        .max_by_key(|(_, hotkey)| hotkey.buttons.count_ones())
        .map(|&(id, _)| id)
}

/// Which of Ctrl, Alt, Shift and Win are down right now.
fn modifiers_down() -> u32 {
    [
        (VK_CONTROL, MOD_CONTROL),
        (VK_MENU, MOD_ALT),
        (VK_SHIFT, MOD_SHIFT),
        (VK_LWIN, MOD_WIN),
        (VK_RWIN, MOD_WIN),
    ]
    .into_iter()
    .filter(|&(key, _)| is_down(key.into()))
    .fold(0, |down, (_, modifier)| down | modifier)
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

/// Turns a key name such as `F8`, `S`, `5` or `Mouse4` into the number Windows uses for it.
fn key_code(name: &str) -> Option<u32> {
    let side_button = SIDE_BUTTONS
        .iter()
        .find(|(button, _)| button.eq_ignore_ascii_case(name));
    if let Some(&(_, code)) = side_button {
        return Some(code);
    }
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

        assert_eq!(Hotkey::parse("Mouse4").unwrap().key, 0x05);
        let hotkey = Hotkey::parse("ctrl+MOUSE5").unwrap();
        assert_eq!(hotkey.key, 0x06);
        assert_eq!(hotkey.needed(), MOD_CONTROL);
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
            ("Mouse4", false),
            ("PadA", false),
            ("Shift+Mouse5", false),
        ] {
            let hotkey = Hotkey::parse(text).unwrap();
            assert_eq!(hotkey.stops_typing(), stops_typing, "{text}");
        }
    }

    #[test]
    fn buttons_of_a_controller_work_together() {
        let hotkey = |text| Hotkey::parse(text).unwrap();
        let (view, rb) = (hotkey("PadView").buttons, hotkey("padrb").buttons);
        assert_eq!(hotkey("PadView + PadRB").buttons, view | rb);
        assert_eq!(hotkey("PadRB+PadView"), hotkey("PadView+PadRB")); // the order doesn't matter

        let other = hotkey("PadA").buttons;
        let hotkeys = [(1, hotkey("PadView+PadRB")), (2, hotkey("Mouse4"))];
        let press = |before, now| pressed_together(&hotkeys, before, now);
        assert_eq!(press(0, view), None);
        assert_eq!(press(view, view | rb), Some(1));
        assert_eq!(press(0, view | rb), Some(1)); // both at once
        assert_eq!(press(view | rb, view | rb | other), None); // still down
        assert_eq!(press(view | other, view | rb | other), Some(1)); // while you jump
        assert_eq!(press(view | rb, view), None);

        let hotkeys = [(1, hotkey("PadRB")), (2, hotkey("PadView+PadRB"))];
        assert_eq!(pressed_together(&hotkeys, 0, rb), Some(1));
        assert_eq!(pressed_together(&hotkeys, view, view | rb), Some(2));
    }

    #[test]
    fn every_click_counts_once() {
        const DOWN: i16 = i16::MIN;
        let presses = |states: &[i16]| {
            let looks = states.windows(2);
            looks.filter(|look| is_new_press(look[0], look[1])).count()
        };
        assert_eq!(presses(&[0, 0, 0]), 0);
        assert_eq!(presses(&[0, DOWN | 1, DOWN, DOWN, 0, 0]), 1);
        assert_eq!(presses(&[0, DOWN, DOWN, 0]), 1); // another program asked first
        assert_eq!(presses(&[0, 1, 0]), 1); // over before the next look
        assert_eq!(presses(&[0, DOWN | 1, DOWN | 1, 0]), 2); // let go and pressed again in between
        assert_eq!(presses(&[1, 0]), 0); // from before Hermium started to look
    }

    #[test]
    fn a_side_button_does_what_fits_best() {
        let hotkey = |text| Hotkey::parse(text).unwrap();
        let hotkeys = [(1, hotkey("Mouse4")), (2, hotkey("Shift+Mouse4"))];
        let (four, five) = (hotkey("Mouse4").key, hotkey("Mouse5").key);
        assert_eq!(pressed(&hotkeys, four, 0), Some(1));
        assert_eq!(pressed(&hotkeys, four, MOD_CONTROL), Some(1)); // crouching, for example
        assert_eq!(pressed(&hotkeys, four, MOD_SHIFT), Some(2));
        assert_eq!(pressed(&hotkeys, four, MOD_SHIFT | MOD_ALT), Some(2));
        assert_eq!(pressed(&hotkeys, five, 0), None);
        assert_eq!(pressed(&hotkeys[1..], four, MOD_CONTROL), None); // Shift isn't down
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
            "Mouse1", // you need this one for everything else
            "Mouse6",
            "PadZ",
            "Ctrl+PadA", // half on the keyboard
            "PadA+F8",
            "PadA+",
            "Mouse4+F8",
        ] {
            assert!(Hotkey::parse(text).is_err(), "{text} should be rejected");
        }
    }
}
