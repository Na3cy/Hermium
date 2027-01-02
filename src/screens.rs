//! Which screen is which.
//!
//! Hermium counts the screens with the main one first: 0 is the main screen, then the others in
//! the order Windows lists them. Windows (and so FFmpeg) lists them in its own order, where the
//! main screen can be anywhere, so the number is changed before FFmpeg gets it.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::cmp::Ordering;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    DEVMODEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS,
    EnumDisplayDevicesW, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, HDC, HMONITOR,
    MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    MonitorFromWindow,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongW, GetWindowRect, IsIconic, WS_CAPTION,
};
use windows_sys::core::BOOL;

/// The size to use if Windows can't say how big a screen is.
const USUAL_SIZE: (u32, u32) = (1920, 1080);

/// How big screen `number` is right now, or `None` if Windows doesn't say. Unlike [`size`], it
/// writes nothing to the log, so it can be asked every few seconds.
pub fn size_now(number: u32) -> Option<(u32, u32)> {
    pixel_size(monitor(number))
}

/// Whether a real screen is connected. Without one, Windows makes up a screen so that windows have
/// a place to be. That one is in the list of screens too, but it can't be recorded.
pub fn connected() -> bool {
    (0..)
        .map_while(display)
        .any(|display| display.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0)
}

/// How many times a second the fastest connected screen shows a new picture, or 0 if Windows doesn't
/// say. Windows puts the pictures of all screens together at that speed.
pub fn fastest() -> u32 {
    (0..)
        .map_while(display)
        .filter(|display| display.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0)
        .filter_map(|display| refresh_rate(&display))
        .max()
        .unwrap_or(0)
}

/// How many times a second `display` shows a new picture, or `None` if Windows doesn't say.
fn refresh_rate(display: &DISPLAY_DEVICEW) -> Option<u32> {
    let mut mode = DEVMODEW {
        dmSize: u16::try_from(size_of::<DEVMODEW>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: the name comes from Windows and ends with a 0. `mode` is a valid place for Windows to
    // write to, and it knows its size.
    let found = unsafe {
        EnumDisplaySettingsW(
            display.DeviceName.as_ptr(),
            ENUM_CURRENT_SETTINGS,
            &raw mut mode,
        )
    } != 0;
    // 0 and 1 both mean "the usual speed of this screen", without saying which.
    (found && mode.dmDisplayFrequency > 1).then_some(mode.dmDisplayFrequency)
}

/// What Windows says about output `number` of the graphics cards, or `None` after the last one.
pub fn display(number: u32) -> Option<DISPLAY_DEVICEW> {
    let mut device = DISPLAY_DEVICEW {
        cb: u32::try_from(size_of::<DISPLAY_DEVICEW>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: `device` is a valid place for Windows to write to, and it knows its size.
    let found = unsafe { EnumDisplayDevicesW(null(), number, &raw mut device, 0) } != 0;
    found.then_some(device)
}

/// Hermium's number for the screen that most of the biggest of `windows` is on, or `None` if
/// Windows doesn't say. Minimized windows don't count, because Windows moves them out of sight.
pub fn of_biggest(windows: &[HWND]) -> Option<u32> {
    let (biggest, _) = windows
        .iter()
        .filter_map(|&window| area(window).map(|area| (window, area)))
        .max_by_key(|&(_, area)| area)?;
    // SAFETY: only asks which screen a window that Windows gave us is on.
    let monitor = unsafe { MonitorFromWindow(biggest, MONITOR_DEFAULTTONULL) };
    number_of(monitor)
}

/// Hermium's number for `monitor`, or `None` if it isn't one of the connected screens.
pub fn number_of(monitor: HMONITOR) -> Option<u32> {
    let (all, main) = screens();
    let index = all.iter().position(|&screen| screen == monitor)?;
    u32::try_from(hermium_number(index, main)).ok()
}

/// How much of the screen `window` covers, or `None` if it is minimized or Windows doesn't say.
fn area(window: HWND) -> Option<i64> {
    let mut place = RECT::default();
    // SAFETY: only passes on a window that Windows gave us, and `place` is a valid place for
    // Windows to write to.
    let found = unsafe { IsIconic(window) == 0 && GetWindowRect(window, &raw mut place) != 0 };
    let area = i64::from(place.right - place.left) * i64::from(place.bottom - place.top);
    (found && area > 0).then_some(area)
}

/// Whether `window` fills a whole screen without a title bar, like a game in fullscreen or
/// borderless. A normal window never does, also not if it is maximized and the taskbar is hidden.
pub fn is_filled_by(window: HWND) -> bool {
    let (mut place, mut info) = (RECT::default(), empty_info());
    // SAFETY: only asks about a window, and it's fine if that is gone. `place` and `info` are valid
    // places for Windows to write to.
    let known = unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONULL);
        let known = IsIconic(window) == 0
            && GetWindowLongW(window, GWL_STYLE).cast_unsigned() & WS_CAPTION != WS_CAPTION
            && GetWindowRect(window, &raw mut place) != 0
            && GetMonitorInfoW(monitor, &raw mut info) != 0;
        SetThreadDpiAwarenessContext(old);
        known
    };
    known && covers(&place, &info.rcMonitor)
}

/// Whether nothing of `screen` is outside of `window`.
fn covers(window: &RECT, screen: &RECT) -> bool {
    window.left <= screen.left
        && window.top <= screen.top
        && window.right >= screen.right
        && window.bottom >= screen.bottom
}

/// FFmpeg's number for Hermium's screen `number`. The main screen if there is no such screen.
pub fn capture_index(number: u32) -> u32 {
    let (all, main) = screens();
    u32::try_from(windows_index(number, all.len(), main)).unwrap_or(0)
}

/// Hermium's screen `number`. The main screen if there is no such screen.
pub fn monitor(number: u32) -> HMONITOR {
    let (all, main) = screens();
    all.get(windows_index(number, all.len(), main))
        .copied()
        // SAFETY: only asks which screen is the main one.
        .unwrap_or_else(|| unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
}

/// Width and height in pixels of Hermium's screen `number`, as Windows Graphics Capture records
/// it, also when Windows scales text and apps up.
pub fn size(number: u32) -> (u32, u32) {
    pixel_size(monitor(number)).unwrap_or_else(|| {
        crate::log::say(&format!(
            "Windows didn't say how big screen {number} is, so it is recorded as 1920 x 1080."
        ));
        USUAL_SIZE
    })
}

/// What to call Hermium's screen `number` in a sentence, or `None` if there is only one screen.
pub fn name(number: u32) -> Option<String> {
    let (all, main) = screens();
    let is_main = windows_index(number, all.len(), main) == main;
    match all.len() {
        0 | 1 => None,
        _ if is_main => Some("the main screen".to_string()),
        _ => Some(format!("screen {number}")), // the same number as in the settings window
    }
}

/// Labels for connected screens in the same order used for recording.
pub fn labels() -> Vec<String> {
    let (all, main) = screens();
    let count = u32::try_from(all.len()).unwrap_or(0).max(1);
    (0..count)
        .map(|number| {
            let name = if number == 0 {
                "Main screen".to_string()
            } else {
                format!("Screen {number}")
            };
            let size = all
                .get(windows_index(number, all.len(), main))
                .and_then(|&screen| pixel_size(screen));
            if let Some((width, height)) = size {
                format!("{name} ({width} × {height})")
            } else {
                name
            }
        })
        .collect()
}

/// Reads physical pixels even if Windows is scaling the interface.
fn pixel_size(monitor: HMONITOR) -> Option<(u32, u32)> {
    let mut info = empty_info();
    // SAFETY: `info` is a valid place for Windows to write to. The thread gets its old setting
    // back afterwards.
    let found = unsafe {
        // Real pixels, not the smaller ones Windows makes up for programs that don't ask for this.
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let found = GetMonitorInfoW(monitor, &raw mut info) != 0;
        SetThreadDpiAwarenessContext(old);
        found
    };
    let screen = info.rcMonitor;
    let width = u32::try_from(screen.right - screen.left).unwrap_or(0);
    let height = u32::try_from(screen.bottom - screen.top).unwrap_or(0);
    (found && width > 0 && height > 0).then_some((width, height))
}

/// For Windows to write in what it knows about a screen.
fn empty_info() -> MONITORINFO {
    MONITORINFO {
        cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or(0),
        ..Default::default()
    }
}

/// Where in Windows' list of `count` screens Hermium's screen `number` is, when the main screen
/// is at `main` in that list.
fn windows_index(number: u32, count: usize, main: usize) -> usize {
    let others = (0..count).filter(|&screen| screen != main);
    let ours: Vec<usize> = std::iter::once(main).chain(others).collect();
    usize::try_from(number)
        .ok()
        .and_then(|number| ours.get(number).copied())
        .unwrap_or(main)
}

/// Hermium's number for the screen at `index` in Windows' list of screens, when the main screen is
/// at `main`. The opposite of [`windows_index`].
fn hermium_number(index: usize, main: usize) -> usize {
    match index.cmp(&main) {
        Ordering::Equal => 0,
        Ordering::Less => index + 1,
        Ordering::Greater => index,
    }
}

/// All screens in Windows' order, and where the main one is in that list.
fn screens() -> (Vec<HMONITOR>, usize) {
    let mut all: Vec<HMONITOR> = Vec::new();
    // SAFETY: `add_screen` only uses `all`, which lives until the call returns.
    let main = unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(add_screen),
            (&raw mut all).expose_provenance().cast_signed(),
        );
        MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
    };
    let main = all.iter().position(|&screen| screen == main).unwrap_or(0);
    (all, main)
}

/// Windows calls this once for every screen. `all` is the list from `screens`.
unsafe extern "system" fn add_screen(monitor: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> BOOL {
    let all = std::ptr::with_exposed_provenance_mut::<Vec<HMONITOR>>(all.cast_unsigned());
    // SAFETY: `screens` passes its own list, and waits until Windows is done with it.
    unsafe { (*all).push(monitor) };
    1 // go on with the next screen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_screen_comes_first() {
        // Windows lists the main screen second, like on a PC where it is the right one of two.
        assert_eq!(windows_index(0, 2, 1), 1);
        assert_eq!(windows_index(1, 2, 1), 0);
        // With three screens, the others keep Windows' order.
        assert_eq!(windows_index(1, 3, 1), 0);
        assert_eq!(windows_index(2, 3, 1), 2);
        // When Windows lists the main screen first, nothing changes.
        assert_eq!(windows_index(0, 2, 0), 0);
        assert_eq!(windows_index(1, 2, 0), 1);
    }

    #[test]
    fn a_game_covers_all_of_its_screen() {
        let place = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let second = place(1920, 0, 3840, 1080);
        assert!(covers(&second, &second));
        assert!(covers(&place(1919, -1, 3841, 1081), &second)); // some games are a bit bigger
        assert!(!covers(&place(1920, 0, 3840, 1040), &second)); // the taskbar is free
        assert!(!covers(&place(0, 0, 1920, 1080), &second));
    }

    #[test]
    fn screen_numbers_go_both_ways() {
        for (count, main) in [(1, 0), (2, 0), (2, 1), (3, 1), (3, 2)] {
            for index in 0..count {
                let number = u32::try_from(hermium_number(index, main)).unwrap();
                assert_eq!(
                    windows_index(number, count, main),
                    index,
                    "{count} screens, {main}"
                );
            }
        }
    }

    #[test]
    fn a_missing_screen_means_the_main_one() {
        assert_eq!(windows_index(5, 2, 1), 1);
        assert_eq!(windows_index(0, 0, 0), 0);
    }
}
