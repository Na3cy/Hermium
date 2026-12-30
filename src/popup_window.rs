//! Hermium's small popups in the corner of the recorded screen, like "Clip saved".
//!
//! Windows has popups too, but it shows them one after another: "Ready to share" would have to
//! wait until "Shrinking..." is gone. So Hermium draws its own, and new text replaces the old
//! text at once.
//!
//! It is a normal window on top of the others. Nothing is put into the game. It never takes
//! the keyboard away from a game, and it is left out of recordings.
//!
//! A game in real ("exclusive") fullscreen has the whole screen for itself. Any window on top of
//! it makes the game minimize, so then there is no popup, only a sound.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use crate::settings::Look;
use crate::style;
use eframe::egui::Color32;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DT_CALCRECT,
    DT_EDITCONTROL, DT_NOPREFIX, DT_WORDBREAK, DeleteObject, DrawTextW, EndPaint, FW_NORMAL,
    FW_SEMIBOLD, FillRect, GetDC, GetMonitorInfoW, HDC, InvalidateRect, MONITORINFO, PAINTSTRUCT,
    ReleaseDC, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForWindow,
    MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DI_NORMAL, DefWindowProcW, DrawIconEx, GetClientRect, HWND_TOPMOST, KillTimer,
    LoadIconW, PostMessageW, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetTimer,
    SetWindowDisplayAffinity, SetWindowPos, SetWindowTextW, ShowWindow, WDA_EXCLUDEFROMCAPTURE,
    WM_APP, WM_LBUTTONUP, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows_sys::core::{PCWSTR, w};

// Sizes for a screen at 100% scaling. `scaled` makes them bigger on sharper screens.
const WIDTH: i32 = 320;
const PADDING: i32 = 16;
const ICON: i32 = 24;
const TITLE_HEIGHT: i32 = 20;
const FONT_SIZE: i32 = 15;
/// The space between the popup and the edges of the screen.
const MARGIN: i32 = 16;

/// We send the window this message when there is new text to show.
const NEW_TEXT: u32 = WM_APP + 1;
/// A short moment without a popup, so you notice that the text is a new one.
const SHOW_TIMER: usize = 1;
const SHOW_AFTER_MS: u32 = 150;
/// Hides the popup again.
const HIDE_TIMER: usize = 2;
const HIDE_AFTER_MS: u32 = 5000;
/// A popup that comes this soon after a warning says the warning too, so you can still read it.
const WARNING_TIME: Duration = Duration::from_millis(HIDE_AFTER_MS as u64);

/// When a popup plays a sound, and which one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ding {
    Never,
    /// Only when the popup can't be shown, because a game is in real fullscreen.
    WhenHidden,
    /// The same, but with the Windows error sound, so it doesn't sound like it worked.
    ErrorWhenHidden,
    Always,
}

impl Ding {
    fn plays(self, hidden: bool) -> bool {
        match self {
            Ding::Never => false,
            Ding::WhenHidden | Ding::ErrorWhenHidden => hidden,
            Ding::Always => true,
        }
    }
}

/// What the popup says.
struct Popup {
    text: String,
    /// Which screen to show it on, counted like the `monitor` setting.
    monitor: u32,
    /// Stay until the next popup, instead of going away after a few seconds.
    stays: bool,
    ding: Ding,
    /// Which colors it has.
    look: Look,
    /// The last warning, and when it came.
    warning: Option<(String, Instant)>,
}

static POPUP: Mutex<Popup> = Mutex::new(Popup {
    text: String::new(),
    monitor: 0,
    stays: false,
    ding: Ding::Never,
    look: Look::Gray,
    warning: None,
});
/// Our window as a plain number, so any thread can show a popup (0 = no window).
static WINDOW: AtomicUsize = AtomicUsize::new(0);

/// Windows refused to make the window.
#[derive(Debug, thiserror::Error)]
#[error("popups are off, because their window could not be made: {0}")]
pub struct PopupError(std::io::Error);

/// Gets the popup ready, on its own thread. Nothing is shown yet.
pub fn start() -> Result<(), PopupError> {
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
            crate::tray::handle_messages();
        }
    });
    let window = result
        .recv()
        .unwrap_or_else(|error| Err(std::io::Error::other(error)))
        .map_err(PopupError)?;
    WINDOW.store(window, Ordering::Relaxed);
    Ok(())
}

/// Gives the popups the colors of `look`, from the next one on.
pub fn use_look(look: Look) {
    POPUP.lock().unwrap_or_else(PoisonError::into_inner).look = look;
}

/// Shows `text` for a few seconds on the screen that is recorded. Replaces the popup that is
/// there now.
pub fn show(monitor: u32, text: &str, ding: Ding) {
    replace(monitor, text, false, ding, false);
}

/// Shows a problem you should know about. If another popup comes right after it, like "Recording"
/// when Hermium starts during a game, that one says the problem too.
pub fn warn(monitor: u32, text: &str) {
    replace(monitor, text, false, Ding::Never, true);
}

/// Shows `text` until the next popup. Use it for work that ends with a popup too.
pub fn show_until_next(monitor: u32, text: &str) {
    replace(monitor, text, true, Ding::Never, false);
}

fn replace(monitor: u32, text: &str, stays: bool, ding: Ding, warns: bool) {
    let window = WINDOW.load(Ordering::Relaxed) as HWND;
    if window.is_null() {
        return;
    }
    let now = Instant::now();
    let mut popup = POPUP.lock().unwrap_or_else(PoisonError::into_inner);
    let recent = popup
        .warning
        .take()
        .filter(|(_, came)| now.duration_since(*came) < WARNING_TIME);
    let text = with_warning(text, recent.as_ref().map(|(warning, _)| warning.as_str()));
    *popup = Popup {
        warning: if warns {
            Some((text.clone(), now))
        } else {
            recent
        },
        text,
        monitor,
        stays,
        ding,
        look: popup.look,
    };
    drop(popup);
    // SAFETY: only sends plain numbers to our own window.
    unsafe { PostMessageW(window, NEW_TEXT, 0, 0) };
}

/// `text`, with the `warning` that came just before it, if there is one.
fn with_warning(text: &str, warning: Option<&str>) -> String {
    match warning {
        Some(warning) if !warning.contains(text) => format!("{text}\n{warning}"),
        Some(warning) => warning.to_string(), // the same problem again
        None => text.to_string(),
    }
}

/// Makes the window, still hidden. Returns null if Windows refused.
fn create_window() -> HWND {
    let class = w!("HermiumPopup");
    // SAFETY: `class` is a valid text that lives forever, null means "this program" or "none",
    // `corners` lives until the call returns, and `on_message` has the shape Windows expects.
    unsafe {
        // Without this, Windows draws the popup small and stretches it, which looks blurry.
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let program = GetModuleHandleW(null());
        let kind = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: program,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&raw const kind);
        let window = CreateWindowExW(
            // On top of other windows, not in the taskbar, and never takes the keyboard.
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            class,
            WS_POPUP, // no title bar or border
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            program,
            null(),
        );
        if !window.is_null() {
            // Both are extras. If Windows is too old for them, the popup still works.
            SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
            let corners = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE.cast_unsigned(),
                (&raw const corners).cast(),
                4, // the size of `corners` in bytes
            );
        }
        window
    }
}

/// Windows calls this for every message to the popup.
unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: `window` is our own window, and the last line passes on exactly what Windows
    // gave us, for its normal handling.
    unsafe {
        match message {
            NEW_TEXT => {
                ShowWindow(window, SW_HIDE);
                KillTimer(window, HIDE_TIMER);
                SetTimer(window, SHOW_TIMER, SHOW_AFTER_MS, None);
            }
            WM_TIMER if wparam == SHOW_TIMER => {
                KillTimer(window, SHOW_TIMER);
                show_window(window);
            }
            WM_TIMER if wparam == HIDE_TIMER => {
                KillTimer(window, HIDE_TIMER);
                ShowWindow(window, SW_HIDE);
            }
            // A click closes it.
            WM_LBUTTONUP => {
                ShowWindow(window, SW_HIDE);
            }
            WM_PAINT => paint(window),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    0
}

/// Makes the window big enough for the text and shows it in the bottom right corner. With a
/// game in real fullscreen it stays hidden.
fn show_window(window: HWND) {
    let popup = POPUP.lock().unwrap_or_else(PoisonError::into_inner);
    let hidden = game_in_fullscreen();
    if popup.ding.plays(hidden) {
        play(popup.ding);
    }
    if hidden {
        return;
    }
    let text = wide(&popup.text);
    let (screen, dpi) = screen(popup.monitor);
    // SAFETY: `text` ends with a zero, and the drawing area is given back before the function ends.
    unsafe {
        // The name of the window, so screen readers can read it.
        SetWindowTextW(window, text.as_ptr());
        let area = GetDC(window);
        let mut needed = text_area(dpi, scaled(WIDTH, dpi));
        // Only measures, so the color doesn't matter.
        draw_text(
            area,
            &popup.text,
            &mut needed,
            0,
            FW_NORMAL,
            dpi,
            DT_CALCRECT,
        );
        ReleaseDC(window, area);

        let width = scaled(WIDTH, dpi);
        let height = needed.bottom + scaled(PADDING, dpi);
        let (x, y) = corner(&screen, width, height, scaled(MARGIN, dpi));
        SetWindowPos(
            window,
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        InvalidateRect(window, null(), 0); // draw the new text
        if !popup.stays {
            SetTimer(window, HIDE_TIMER, HIDE_AFTER_MS, None);
        }
    }
}

/// Whether a game has the whole screen for itself right now. Borderless games don't count.
fn game_in_fullscreen() -> bool {
    let mut state = 0;
    // SAFETY: `state` is a valid place for Windows to write to.
    unsafe { SHQueryUserNotificationState(&raw mut state) };
    state == QUNS_RUNNING_D3D_FULL_SCREEN
}

/// Plays in the background. There is no sound if it is turned off in Windows.
fn play(ding: Ding) {
    let sound = if ding == Ding::ErrorWhenHidden {
        w!("SystemExclamation")
    } else {
        w!("Notification.Default")
    };
    let flags = SND_ALIAS | SND_ASYNC | SND_NODEFAULT;
    // SAFETY: the name of the sound is a valid text that lives forever.
    unsafe { PlaySoundW(sound, null_mut(), flags) };
}

/// Draws the popup: the background, the wing, "Hermium" and the text.
fn paint(window: HWND) {
    let popup = POPUP.lock().unwrap_or_else(PoisonError::into_inner);
    let dpi = dpi(window);
    let colors = style::colors(popup.look);
    let mut work = PAINTSTRUCT::default();
    let mut all = RECT::default();
    // SAFETY: `work` and `all` are valid places for Windows to write to, and everything made
    // here is deleted or given back before the function ends. `1 as PCWSTR` is how Windows
    // wants icon number 1 (the one build.rs puts in hermium.exe); it is never read as text.
    unsafe {
        let area = BeginPaint(window, &raw mut work);
        GetClientRect(window, &raw mut all);
        let background = CreateSolidBrush(for_windows(colors.card));
        FillRect(area, &raw const all, background);
        DeleteObject(background);

        let (padding, icon) = (scaled(PADDING, dpi), scaled(ICON, dpi));
        let wing = LoadIconW(GetModuleHandleW(null()), 1 as PCWSTR);
        DrawIconEx(
            area,
            padding,
            padding,
            wing,
            icon,
            icon,
            0,
            null_mut(),
            DI_NORMAL,
        );

        let mut text = text_area(dpi, all.right);
        let mut title = RECT {
            top: padding,
            bottom: text.top,
            ..text
        };
        let color = for_windows(colors.accent);
        draw_text(area, "Hermium", &mut title, color, FW_SEMIBOLD, dpi, 0);
        text.bottom = all.bottom;
        let color = for_windows(colors.text);
        draw_text(area, &popup.text, &mut text, color, FW_NORMAL, dpi, 0);
        EndPaint(window, &raw const work);
    }
}

/// Where the text goes in a popup of this width: right of the wing and under the title.
/// The bottom is not known yet, so it is the same as the top.
fn text_area(dpi: i32, width: i32) -> RECT {
    let top = scaled(PADDING + TITLE_HEIGHT, dpi);
    RECT {
        left: scaled(PADDING + ICON + PADDING, dpi),
        top,
        right: width - scaled(PADDING, dpi),
        bottom: top,
    }
}

/// Draws `text` inside `place`. With `DT_CALCRECT` as `extra` it draws nothing, and makes
/// `place` as high as the text needs.
fn draw_text(
    area: HDC,
    text: &str,
    place: &mut RECT,
    color: COLORREF,
    weight: u32,
    dpi: i32,
    extra: u32,
) {
    let text = wide(text);
    // SAFETY: `text` ends with a zero (-1 means "read until the zero"), `place` is valid, and
    // the font is put back and deleted before the function ends.
    unsafe {
        let font = CreateFontW(
            -scaled(FONT_SIZE, dpi), // minus means: the height of the letters themselves
            0,
            0,
            0,
            weight.cast_signed(),
            0,
            0,
            0,
            DEFAULT_CHARSET.into(),
            0,
            0,
            CLEARTYPE_QUALITY.into(),
            0,
            w!("Segoe UI"),
        );
        let old_font = SelectObject(area, font);
        SetBkMode(area, TRANSPARENT.cast_signed());
        SetTextColor(area, color);
        // Continue on the next line when it doesn't fit, also in the middle of a long file name.
        let flags = DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX | extra;
        DrawTextW(area, text.as_ptr(), -1, &raw mut *place, flags);
        SelectObject(area, old_font);
        DeleteObject(font);
    }
}

/// The same color the way Windows writes it: blue, green, red.
fn for_windows(color: Color32) -> COLORREF {
    COLORREF::from_le_bytes([color.r(), color.g(), color.b(), 0])
}

/// How sharp the screen is: 96 at 100% scaling, 144 at 150%, and so on.
fn dpi(window: HWND) -> i32 {
    // SAFETY: only asks for a number about our own window.
    i32::try_from(unsafe { GetDpiForWindow(window) }).unwrap_or(96)
}

/// The screen with this number (counted like the `monitor` setting), without its taskbar, and
/// how sharp it is (see `dpi`).
fn screen(number: u32) -> (RECT, i32) {
    let monitor = crate::screens::monitor(number);
    let mut info = MONITORINFO {
        cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or(0),
        ..Default::default()
    };
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: `info`, `dpi` and `same` are valid places for Windows to write to.
    unsafe {
        GetMonitorInfoW(monitor, &raw mut info);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut same);
    }
    (info.rcWork, i32::try_from(dpi).unwrap_or(96))
}

/// A size for a 100% screen, made to fit this screen.
fn scaled(size: i32, dpi: i32) -> i32 {
    size * dpi / 96
}

/// The top left point of a popup of this size in the bottom right corner of `screen`.
fn corner(screen: &RECT, width: i32, height: i32, margin: i32) -> (i32, i32) {
    (
        screen.right - width - margin,
        screen.bottom - height - margin,
    )
}

/// Text the way Windows wants it: two bytes per letter, with a zero at the end.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_gets_the_right_color() {
        // Red is the lowest byte for Windows, so the codes look turned around.
        let color = Color32::from_rgb(0x1F, 0xC2, 0x8E);
        assert_eq!(for_windows(color), 0x008E_C21F);
    }

    #[test]
    fn popup_sits_in_the_bottom_right_corner() {
        // A 1080p screen with a taskbar of 48 pixels at the bottom.
        let screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        assert_eq!(corner(&screen, 320, 80, 16), (1584, 936));
    }

    #[test]
    fn popup_sits_in_the_corner_of_a_second_screen() {
        // Left of the main screen, so its numbers are below zero.
        let screen = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1032,
        };
        assert_eq!(corner(&screen, 320, 80, 16), (-336, 936));
    }

    #[test]
    fn ding_replaces_a_hidden_popup() {
        assert!(Ding::WhenHidden.plays(true));
        assert!(!Ding::WhenHidden.plays(false));
        assert!(Ding::ErrorWhenHidden.plays(true));
        assert!(!Ding::ErrorWhenHidden.plays(false));
        assert!(Ding::Always.plays(false));
        assert!(!Ding::Never.plays(true));
    }

    #[test]
    fn a_popup_right_after_a_warning_says_both() {
        assert_eq!(with_warning("Recording", None), "Recording");
        let both = with_warning("Recording", Some("Alt+F8 doesn't work"));
        assert_eq!(both, "Recording\nAlt+F8 doesn't work");
        let twice = with_warning("Alt+F8 doesn't work", Some("Alt+F8 doesn't work"));
        assert_eq!(twice, "Alt+F8 doesn't work");
    }

    #[test]
    fn sizes_grow_with_the_screen_scaling() {
        assert_eq!(scaled(320, 96), 320); // 100%
        assert_eq!(scaled(320, 144), 480); // 150%
    }

    #[test]
    fn text_for_windows_ends_with_zero() {
        assert_eq!(wide("ab"), [97, 98, 0]);
    }
}
