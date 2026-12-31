//! The buttons of a game controller, for hotkeys like `PadView+PadRB`.
//!
//! This uses `XInput`, a part of Windows that most games use too. It knows Xbox controllers and others
//! that work the same way. It only tells which buttons are down, and doesn't touch the game. The ones
//! from `PlayStation` are in playstation.rs. They use the same names.

// Asking Windows needs `unsafe` Rust, see hotkey.rs. It is kept to this file.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

use crate::playstation::PlayStation;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::UI::Input::XboxController::{
    XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_DPAD_DOWN,
    XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_UP,
    XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB, XINPUT_GAMEPAD_RIGHT_SHOULDER,
    XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_GAMEPAD_START, XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y,
    XINPUT_STATE, XInputGetState,
};

/// Every button with its name. Each one has its own bit, so a number can hold several of them.
const BUTTONS: [(&str, u16); 14] = [
    ("PadA", XINPUT_GAMEPAD_A),
    ("PadB", XINPUT_GAMEPAD_B),
    ("PadX", XINPUT_GAMEPAD_X),
    ("PadY", XINPUT_GAMEPAD_Y),
    ("PadLB", XINPUT_GAMEPAD_LEFT_SHOULDER),
    ("PadRB", XINPUT_GAMEPAD_RIGHT_SHOULDER),
    ("PadLS", XINPUT_GAMEPAD_LEFT_THUMB), // press the left stick
    ("PadRS", XINPUT_GAMEPAD_RIGHT_THUMB),
    ("PadView", XINPUT_GAMEPAD_BACK), // the two small buttons in the middle
    ("PadMenu", XINPUT_GAMEPAD_START),
    ("PadUp", XINPUT_GAMEPAD_DPAD_UP),
    ("PadDown", XINPUT_GAMEPAD_DPAD_DOWN),
    ("PadLeft", XINPUT_GAMEPAD_DPAD_LEFT),
    ("PadRight", XINPUT_GAMEPAD_DPAD_RIGHT),
];

/// Windows knows at most this many controllers of this kind.
const MOST: usize = 4;

/// How often to look for a controller that was just connected. Microsoft asks to do this only every
/// few seconds, because it is slow.
const SEARCH: Duration = Duration::from_secs(3);

/// The buttons that were down on each controller at the last look. First come the Xbox ones, then as many
/// from `PlayStation`.
static DOWN: [AtomicU16; 2 * MOST] = [const { AtomicU16::new(0) }; 2 * MOST];

/// The button with this name, like `PadA`.
pub fn button(name: &str) -> Option<u16> {
    BUTTONS
        .iter()
        .find(|(button, _)| button.eq_ignore_ascii_case(name))
        .map(|&(_, bit)| bit)
}

/// Whether all these `buttons` were down on one controller at the last look.
pub fn are_down(buttons: u16) -> bool {
    DOWN.iter()
        .any(|down| has_all(down.load(Ordering::Relaxed), buttons))
}

/// Whether `down` has all of these `buttons`, and maybe others.
pub fn has_all(down: u16, buttons: u16) -> bool {
    down & buttons == buttons
}

/// The controllers that are connected.
#[derive(Debug, Default)]
pub struct Controllers {
    /// The buttons that are down on each one, or `None` where there is no controller.
    down: [Option<u16>; MOST],
    /// When Hermium last looked for new ones.
    searched: Option<Instant>,
    /// The ones from `PlayStation`. Stays `None` if Windows doesn't let Hermium listen to them.
    playstation: Option<PlayStation>,
}

impl Controllers {
    /// Looks at every controller. Returns the buttons that were down before and the ones that are down
    /// now, for each controller that was there both times.
    pub fn look(&mut self) -> Vec<(u16, u16)> {
        let search = self.searched.is_none_or(|time| time.elapsed() >= SEARCH);
        if search {
            self.searched = Some(Instant::now());
            if self.playstation.is_none() {
                self.playstation = PlayStation::listen();
            }
        }
        let mut changes = Vec::new();
        for (place, down) in self.down.iter_mut().enumerate() {
            if down.is_none() && !search {
                continue;
            }
            let before = *down;
            *down = buttons_of(place);
            DOWN[place].store(down.unwrap_or(0), Ordering::Relaxed);
            changes.extend(before.zip(*down));
        }
        if let Some(playstation) = &mut self.playstation {
            changes.extend(playstation.look());
            let down = playstation.down().chain(std::iter::repeat(0));
            for (place, down) in DOWN[MOST..].iter().zip(down) {
                place.store(down, Ordering::Relaxed);
            }
        }
        changes
    }
}

/// The buttons that are down on this controller, or `None` if it isn't connected.
fn buttons_of(place: usize) -> Option<u16> {
    let mut state = XINPUT_STATE::default();
    // SAFETY: `state` is a valid place for Windows to write to, and lives until the call returns.
    let result = unsafe { XInputGetState(u32::try_from(place).ok()?, &raw mut state) };
    (result == ERROR_SUCCESS).then_some(state.Gamepad.wButtons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_has_its_own_name_and_bit() {
        for (at, (name, bit)) in BUTTONS.iter().enumerate() {
            assert_eq!(button(name), Some(*bit), "{name}");
            assert_eq!(button(&name.to_lowercase()), Some(*bit), "{name}");
            assert_eq!(bit.count_ones(), 1, "{name}");
            assert!(
                BUTTONS[..at].iter().all(|(_, other)| other != bit),
                "{name}"
            );
        }
        assert_eq!(button("A"), None); // that is a key
        assert_eq!(button("PadXbox"), None); // Windows keeps this one for itself
    }
}
