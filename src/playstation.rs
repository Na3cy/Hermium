//! The buttons of `PlayStation` controllers: the ones of the PS5 (`DualSense`) and the PS4.
//!
//! They don't work with `XInput`, so this asks Windows for "raw input": what a controller sends, also
//! while a game is in front. It only listens, and the game gets everything too.

// Asking Windows needs `unsafe` Rust, see hotkey.rs. It is kept to this file.
#![allow(unsafe_code)]

use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HANDLE, HWND};
use windows_sys::Win32::UI::Input::XboxController::{
    XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_DPAD_DOWN,
    XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_UP,
    XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB, XINPUT_GAMEPAD_RIGHT_SHOULDER,
    XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_GAMEPAD_START, XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, HRAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RID_DEVICE_INFO, RID_INPUT, RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIM_TYPEHID,
    RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW,
    WM_INPUT,
};
use windows_sys::core::w;

/// The number that every controller from Sony has.
const SONY: u32 = 0x054C;

/// How Windows calls a joystick and a gamepad.
const DESKTOP: u16 = 0x01;
const JOYSTICK: u16 = 0x04;
const GAMEPAD: u16 = 0x05;

/// These controllers send all the time. After this long without a word, no button is down anymore,
/// for example because the battery is empty.
const SILENT: Duration = Duration::from_secs(3);

/// Room for one message from a controller. The longest one is about 110 bytes.
const ROOM: usize = 512;
/// A message starts with who sent it, how long each report is, and how many there are.
const START: usize = size_of::<RAWINPUTHEADER>() + 8;

/// The buttons in the first two bytes, with the ones of an Xbox controller in the same place. L2 and R2
/// don't work as hotkeys, like on an Xbox controller.
const BUTTONS: [(u16, u16); 10] = [
    (0x0010, XINPUT_GAMEPAD_X), // square
    (0x0020, XINPUT_GAMEPAD_A), // cross
    (0x0040, XINPUT_GAMEPAD_B), // circle
    (0x0080, XINPUT_GAMEPAD_Y), // triangle
    (0x0100, XINPUT_GAMEPAD_LEFT_SHOULDER),
    (0x0200, XINPUT_GAMEPAD_RIGHT_SHOULDER),
    (0x1000, XINPUT_GAMEPAD_BACK), // Create, or Share on a PS4 controller
    (0x2000, XINPUT_GAMEPAD_START), // Options
    (0x4000, XINPUT_GAMEPAD_LEFT_THUMB),
    (0x8000, XINPUT_GAMEPAD_RIGHT_THUMB),
];

/// The arrow buttons are one number: up is 0, and then it goes around clockwise. 8 is none.
const ARROWS: [u16; 8] = [
    XINPUT_GAMEPAD_DPAD_UP,
    XINPUT_GAMEPAD_DPAD_UP | XINPUT_GAMEPAD_DPAD_RIGHT,
    XINPUT_GAMEPAD_DPAD_RIGHT,
    XINPUT_GAMEPAD_DPAD_DOWN | XINPUT_GAMEPAD_DPAD_RIGHT,
    XINPUT_GAMEPAD_DPAD_DOWN,
    XINPUT_GAMEPAD_DPAD_DOWN | XINPUT_GAMEPAD_DPAD_LEFT,
    XINPUT_GAMEPAD_DPAD_LEFT,
    XINPUT_GAMEPAD_DPAD_UP | XINPUT_GAMEPAD_DPAD_LEFT,
];

/// Which controller it is. They send their buttons in other places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Model {
    Ps4,
    Ps5,
}

/// A device that has sent something.
#[derive(Debug)]
struct Device {
    handle: HANDLE,
    /// `None` if it isn't from Sony. Those are left alone.
    model: Option<Model>,
    /// The buttons that are down, and when it said so. `None` before the first time.
    down: Option<(u16, Instant)>,
}

/// Listens to the `PlayStation` controllers. Use it only on the thread that made it.
#[derive(Debug)]
pub struct PlayStation {
    /// Windows sends the messages to this window. You never see it.
    window: HWND,
    devices: Vec<Device>,
}

impl PlayStation {
    /// Starts to listen, or returns `None` if Windows doesn't allow it.
    pub fn listen() -> Option<PlayStation> {
        // SAFETY: "STATIC" is a kind of window that Windows brings along. The null pointers mean "no
        // menu, no program and nothing else to say".
        let window = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE, // only for messages, never on the screen
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if window.is_null() {
            return None;
        }
        let listener = PlayStation {
            window,
            devices: Vec::new(),
        };
        let wanted = [JOYSTICK, GAMEPAD].map(|usage| RAWINPUTDEVICE {
            usUsagePage: DESKTOP,
            usUsage: usage,
            dwFlags: RIDEV_INPUTSINK, // also while another window is in front
            hwndTarget: window,
        });
        // SAFETY: `wanted` lives until the call returns, and the two numbers are its real sizes.
        let listening = unsafe {
            RegisterRawInputDevices(wanted.as_ptr(), 2, bytes(size_of::<RAWINPUTDEVICE>())) != 0
        };
        listening.then_some(listener)
    }

    /// Reads everything that came since the last look. Returns the buttons before and after each
    /// change. So a very quick press counts too.
    pub fn look(&mut self) -> Vec<(u16, u16)> {
        let mut changes = Vec::new();
        let mut message = MSG::default();
        // SAFETY: `message` is a valid place to write to, and the window belongs to this thread.
        while unsafe { PeekMessageW(&raw mut message, self.window, WM_INPUT, WM_INPUT, PM_REMOVE) }
            != 0
        {
            self.read(message.lParam as HRAWINPUT, &mut changes);
            // SAFETY: `message` came from Windows just now. This lets Windows clean up after it.
            unsafe { DispatchMessageW(&raw const message) };
        }
        for device in &mut self.devices {
            if let Some((down, time)) = &mut device.down
                && *down != 0
                && time.elapsed() > SILENT
            {
                *down = 0;
            }
        }
        changes
    }

    /// The buttons that are down, for each controller where there are any. A controller gets a new
    /// handle when it connects again, so there can be more and more devices that are gone.
    pub fn down(&self) -> impl Iterator<Item = u16> {
        let down = self.devices.iter().filter_map(|d| Some(d.down?.0));
        down.filter(|down| *down != 0)
    }

    /// Reads one message.
    fn read(&mut self, message: HRAWINPUT, changes: &mut Vec<(u16, u16)>) {
        let mut data = [0_u64; ROOM / 8]; // Windows wants it to start at a multiple of 8
        let mut size = bytes(ROOM);
        // SAFETY: `data` has room for `size` bytes. A longer message is left out and gives an error.
        let read = unsafe {
            GetRawInputData(
                message,
                RID_INPUT,
                data.as_mut_ptr().cast(),
                &raw mut size,
                bytes(size_of::<RAWINPUTHEADER>()),
            )
        };
        let read = usize::try_from(read).unwrap_or(usize::MAX);
        if !(START..=ROOM).contains(&read) {
            return;
        }
        // SAFETY: Windows filled in at least the header, `data` is big enough for one, and starts at
        // a multiple of 8.
        let header = unsafe { *data.as_ptr().cast::<RAWINPUTHEADER>() };
        if header.dwType != RIM_TYPEHID {
            return;
        }
        // SAFETY: Windows filled in `read` bytes, which is not more than `data` has.
        let data = unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), read) };
        let device = self.device(header.hDevice);
        let Some(model) = device.model else {
            return;
        };
        for report in reports(&data[size_of::<RAWINPUTHEADER>()..]) {
            if let Some(now) = buttons(model, report) {
                changes.extend(device.now_down(now));
            }
        }
    }

    /// The device with this handle. A new one gets its place here.
    fn device(&mut self, handle: HANDLE) -> &mut Device {
        let known = self.devices.iter().position(|d| d.handle == handle);
        let at = known.unwrap_or_else(|| {
            self.devices.push(Device {
                handle,
                model: model(handle),
                down: None,
            });
            self.devices.len() - 1
        });
        &mut self.devices[at]
    }
}

impl Drop for PlayStation {
    fn drop(&mut self) {
        // SAFETY: the window is ours. Windows stops sending when it is gone.
        unsafe { DestroyWindow(self.window) };
    }
}

impl Device {
    /// Remembers the buttons. Returns what was down before and now, if that is something else. The
    /// first time doesn't count, because the button could be down for longer.
    fn now_down(&mut self, now: u16) -> Option<(u16, u16)> {
        let before = self.down.map_or(now, |(down, _)| down);
        self.down = Some((now, Instant::now()));
        (before != now).then_some((before, now))
    }
}

/// Sizes in the form Windows wants. They are all small.
fn bytes(size: usize) -> u32 {
    u32::try_from(size).unwrap_or(0)
}

/// Which controller this is, or `None` if it isn't one of these.
fn model(device: HANDLE) -> Option<Model> {
    let mut size = bytes(size_of::<RID_DEVICE_INFO>());
    let mut about = RID_DEVICE_INFO {
        cbSize: size,
        ..Default::default()
    };
    // SAFETY: `about` is as big as `size` says, and lives until the call returns.
    let written = unsafe {
        GetRawInputDeviceInfoW(
            device,
            RIDI_DEVICEINFO,
            (&raw mut about).cast(),
            &raw mut size,
        )
    };
    if written == u32::MAX || written == 0 || about.dwType != RIM_TYPEHID {
        return None;
    }
    // SAFETY: for this type, Windows filled in `hid`.
    let hid = unsafe { about.Anonymous.hid };
    match (hid.dwVendorId, hid.dwProductId) {
        (SONY, 0x0CE6 | 0x0DF2) => Some(Model::Ps5), // the second one is the DualSense Edge
        (SONY, 0x05C4 | 0x09CC | 0x0BA0) => Some(Model::Ps4), // the last one is its USB stick
        _ => None,
    }
}

/// The reports in a message: how long each one is, how many there are, and then one after the other.
fn reports(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let number = |at: usize| {
        let part = data.get(at..at + 4).and_then(|part| part.try_into().ok());
        usize::try_from(part.map_or(0, u32::from_ne_bytes)).unwrap_or(0)
    };
    let (long, many) = (number(0), number(4));
    let data = data.get(8..).unwrap_or_default();
    data.chunks_exact(long.max(1)).take(many)
}

/// The buttons that are down in this report, with the bits that `XInput` uses for them. `None` if the
/// report is about something else.
fn buttons(model: Model, report: &[u8]) -> Option<u16> {
    // The first byte says what kind of report it is. With a cable it is always 1. With Bluetooth it is
    // a short one that also starts with 1, or the long one if a game asked for that.
    let place = match (model, report.first()?) {
        (Model::Ps5, 0x01) if report.len() == 64 => 8,
        (Model::Ps5, 0x31) => 9,
        (Model::Ps4, 0x11) => 7,
        (_, 0x01) => 5,
        _ => return None,
    };
    let down = u16::from_le_bytes([*report.get(place)?, *report.get(place + 1)?]);
    let arrows = ARROWS.get(usize::from(down & 0xF)).copied().unwrap_or(0);
    let pressed = BUTTONS.iter().filter(|(bit, _)| down & bit != 0);
    Some(pressed.fold(arrows, |all, (_, button)| all | button))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A report of this length that starts with `kind` and has the two bytes with buttons at `place`.
    fn report(length: usize, kind: u8, place: usize, down: [u8; 2]) -> Vec<u8> {
        let mut report = vec![0x80; length]; // the sticks are in the middle
        report[0] = kind;
        report[place..place + 2].copy_from_slice(&down);
        report
    }

    #[test]
    fn every_way_to_connect_a_controller_works() {
        let create_and_r1 = [0x08, 0x12];
        let wanted = Some(XINPUT_GAMEPAD_BACK | XINPUT_GAMEPAD_RIGHT_SHOULDER);
        for (model, length, kind, place) in [
            (Model::Ps5, 64, 0x01, 8), // cable
            (Model::Ps5, 78, 0x31, 9), // Bluetooth
            (Model::Ps5, 78, 0x01, 5), // Bluetooth, short
            (Model::Ps4, 64, 0x01, 5),
            (Model::Ps4, 78, 0x11, 7),
            (Model::Ps4, 78, 0x01, 5),
        ] {
            let report = report(length, kind, place, create_and_r1);
            assert_eq!(buttons(model, &report), wanted, "{model:?} {length} {kind}");
        }
    }

    #[test]
    fn buttons_are_where_an_xbox_controller_has_them() {
        let read = |down| buttons(Model::Ps5, &report(64, 1, 8, down)).unwrap();
        assert_eq!(read([0x08, 0]), 0);
        assert_eq!(read([0x28, 0]), XINPUT_GAMEPAD_A); // cross is at the bottom, like A
        assert_eq!(read([0x18, 0]), XINPUT_GAMEPAD_X); // square is on the left, like X
        assert_eq!(read([0x00, 0]), XINPUT_GAMEPAD_DPAD_UP);
        let down_and_left = XINPUT_GAMEPAD_DPAD_DOWN | XINPUT_GAMEPAD_DPAD_LEFT;
        assert_eq!(read([0x05, 0]), down_and_left);
        assert_eq!(read([0x08, 0x0C]), 0); // L2 and R2
    }

    #[test]
    fn odd_reports_are_left_out() {
        assert_eq!(buttons(Model::Ps5, &[]), None);
        assert_eq!(buttons(Model::Ps5, &[0x31, 0, 0]), None);
        assert_eq!(buttons(Model::Ps5, &[0x02; 64]), None);
        assert_eq!(reports(&[]).count(), 0);
        assert_eq!(reports(&[0; 8]).count(), 0);
    }

    #[test]
    fn a_message_can_have_several_reports() {
        let mut data = Vec::new();
        data.extend(3_u32.to_ne_bytes());
        data.extend(2_u32.to_ne_bytes());
        data.extend([1, 2, 3, 4, 5, 6, 0, 0]); // the end is only there to fill it up
        let found: Vec<_> = reports(&data).collect();
        assert_eq!(found, [[1, 2, 3], [4, 5, 6]]);
    }

    #[test]
    fn a_button_that_was_already_down_does_not_count() {
        let mut device = Device {
            handle: null_mut(),
            model: Some(Model::Ps5),
            down: None,
        };
        assert_eq!(device.now_down(XINPUT_GAMEPAD_A), None);
        assert_eq!(device.now_down(XINPUT_GAMEPAD_A), None);
        assert_eq!(device.now_down(0), Some((XINPUT_GAMEPAD_A, 0)));
        assert_eq!(
            device.now_down(XINPUT_GAMEPAD_B),
            Some((0, XINPUT_GAMEPAD_B))
        );
    }

    #[test]
    fn windows_lets_hermium_listen() {
        let mut listener = PlayStation::listen().unwrap();
        assert_eq!(listener.look(), []);
        assert_eq!(listener.down().count(), 0);

        // A controller that connected again a few times.
        let time = Instant::now();
        listener.devices = [0, 0, 0, 0, XINPUT_GAMEPAD_A]
            .map(|down| Device {
                handle: null_mut(),
                model: Some(Model::Ps5),
                down: Some((down, time)),
            })
            .into();
        assert_eq!(listener.down().collect::<Vec<_>>(), [XINPUT_GAMEPAD_A]);
    }
}
