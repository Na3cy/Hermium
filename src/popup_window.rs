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

use crate::icons::Icon;
use crate::settings::Look;
use crate::style::{self, Colors};
use eframe::egui::Color32;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CLEARTYPE_QUALITY, CreateFontW, CreateSolidBrush,
    DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CALCRECT, DT_EDITCONTROL, DT_NOPREFIX, DT_WORDBREAK,
    DeleteObject, DrawTextW, EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect, GetDC, GetMonitorInfoW,
    HDC, InvalidateRect, MONITORINFO, PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode,
    SetDIBitsToDevice, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForWindow,
    MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, HWND_TOPMOST, KillTimer, PostMessageW,
    RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetTimer, SetWindowDisplayAffinity,
    SetWindowPos, SetWindowTextW, ShowWindow, WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_LBUTTONUP,
    WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_sys::core::w;

// Sizes for a screen at 100% scaling. `scaled` makes them bigger on sharper screens.
const WIDTH: i32 = 270;
const PADDING: i32 = 12;
const ICON: i32 = 24;
/// The space between one text and the next one under it.
const GAP: i32 = 2;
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
/// The same for a popup that you can click to do something, so you have time to read it and get there.
const HIDE_LATER_MS: u32 = 20_000;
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
    icon: Icon,
    /// The first line is the title. The rest is under it, smaller.
    text: String,
    /// Which screen to show it on, counted like the `monitor` setting.
    monitor: u32,
    /// Stay until the next popup, instead of going away after a few seconds.
    stays: bool,
    ding: Ding,
    /// What a click on it asks the main thread to do, if anything.
    click: Option<i32>,
    /// Which colors it has.
    look: Look,
    /// The last warning, and when it came.
    warning: Option<(String, Instant)>,
}

static POPUP: Mutex<Popup> = Mutex::new(Popup {
    icon: Icon::Clips,
    text: String::new(),
    monitor: 0,
    stays: false,
    ding: Ding::Never,
    click: None,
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
pub fn show(monitor: u32, icon: Icon, text: &str, ding: Ding) {
    replace(monitor, icon, text, false, ding, false, None);
}

/// Shows `text` for longer, and a click on it asks the main thread to do `action`.
pub fn show_to_click(monitor: u32, icon: Icon, text: &str, action: i32) {
    replace(monitor, icon, text, false, Ding::Never, false, Some(action));
}

/// Shows a problem you should know about. If another popup comes right after it, like "Recording"
/// when Hermium starts during a game, that one says the problem too.
pub fn warn(monitor: u32, text: &str) {
    replace(monitor, Icon::Warning, text, false, Ding::Never, true, None);
}

/// Shows `text` until the next popup. Use it for work that ends with a popup too.
pub fn show_until_next(monitor: u32, icon: Icon, text: &str) {
    replace(monitor, icon, text, true, Ding::Never, false, None);
}

fn replace(
    monitor: u32,
    icon: Icon,
    text: &str,
    stays: bool,
    ding: Ding,
    warns: bool,
    click: Option<i32>,
) {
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
        icon: if recent.is_some() {
            Icon::Warning
        } else {
            icon
        },
        warning: if warns {
            Some((text.clone(), now))
        } else {
            recent
        },
        text,
        monitor,
        stays,
        ding,
        click,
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
    // and `on_message` has the shape Windows expects.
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
            ask_dwm(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                DWMWCP_ROUND.cast_unsigned(),
            );
        }
        window
    }
}

/// Changes how Windows itself draws our window. Windows 10 doesn't know the ones we use, and then
/// nothing happens.
fn ask_dwm(window: HWND, what: DWMWINDOWATTRIBUTE, value: u32) {
    // SAFETY: `value` lives until the call returns, and 4 is its size in bytes.
    unsafe { DwmSetWindowAttribute(window, what.cast_unsigned(), (&raw const value).cast(), 4) };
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
            // A click closes it, and some popups do something then.
            WM_LBUTTONUP => {
                ShowWindow(window, SW_HIDE);
                let click = POPUP.lock().unwrap_or_else(PoisonError::into_inner).click;
                if let Some(action) = click {
                    crate::tray::send_to_main(action);
                }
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
    let name = wide(&popup.text);
    let (screen, dpi) = screen(popup.monitor);
    let width = scaled(WIDTH, dpi);
    let colors = style::colors(popup.look);
    // The border is as light as the one of a card in the windows.
    ask_dwm(window, DWMWA_BORDER_COLOR, for_windows(colors.line));
    // SAFETY: `name` ends with a zero, and the drawing area is given back before the function ends.
    unsafe {
        // The name of the window, so screen readers can read it.
        SetWindowTextW(window, name.as_ptr());
        let area = GetDC(window);
        let bottom = draw_texts(area, &popup.text, colors, width, dpi, false);
        ReleaseDC(window, area);

        // Never smaller than the icon with the same room on every side.
        let height = bottom.max(scaled(PADDING + ICON, dpi)) + scaled(PADDING, dpi);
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
            let time = if popup.click.is_some() {
                HIDE_LATER_MS
            } else {
                HIDE_AFTER_MS
            };
            SetTimer(window, HIDE_TIMER, time, None);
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

/// Draws the popup: the background, the icon and the texts.
fn paint(window: HWND) {
    let popup = POPUP.lock().unwrap_or_else(PoisonError::into_inner);
    let dpi = dpi(window);
    let colors = style::colors(popup.look);
    let mut work = PAINTSTRUCT::default();
    let mut all = RECT::default();
    // SAFETY: `work` and `all` are valid places for Windows to write to, and everything made
    // here is deleted or given back before the function ends.
    unsafe {
        let area = BeginPaint(window, &raw mut work);
        GetClientRect(window, &raw mut all);
        let background = CreateSolidBrush(for_windows(colors.card));
        FillRect(area, &raw const all, background);
        DeleteObject(background);
        draw_icon(area, popup.icon, colors, dpi);
        draw_texts(area, &popup.text, colors, all.right, dpi, true);
        EndPaint(window, &raw const work);
    }
}

fn draw_icon(area: HDC, icon: Icon, colors: &Colors, dpi: i32) {
    let color = match icon {
        Icon::Warning => colors.danger,
        Icon::Clips | Icon::Screenshot | Icon::Share => colors.success,
        _ => colors.accent,
    };
    let place = scaled(PADDING, dpi);
    let size = u16::try_from(scaled(ICON, dpi)).unwrap_or(0);
    let pixels = icon.pixels(size, color, colors.card);
    let pixels: Vec<COLORREF> = pixels.into_iter().map(for_picture).collect();
    let about = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
            biWidth: size.into(),
            biHeight: -i32::from(size), // minus means: the first row is the top one
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: `about` says how many `pixels` there are, and both live until the call returns.
    unsafe {
        SetDIBitsToDevice(
            area,
            place,
            place,
            size.into(),
            size.into(),
            0,
            0,
            0,
            size.into(),
            pixels.as_ptr().cast(),
            &raw const about,
            DIB_RGB_COLORS,
        )
    };
}

/// How a text looks. The size is for a screen at 100% scaling.
struct Letters {
    size: i32,
    weight: u32,
    color: Color32,
}

/// Draws the texts under each other, next to the icon, in a popup of this width: "Hermium", the
/// first line of `text` as the title, and the rest. Returns where the last one ends. If not
/// `visible`, it only measures.
fn draw_texts(area: HDC, text: &str, colors: &Colors, width: i32, dpi: i32, visible: bool) -> i32 {
    let (title, rest) = text.split_once('\n').unwrap_or((text, ""));
    let letters = |size, weight, color| Letters {
        size,
        weight,
        color,
    };
    let mut bottom = scaled(PADDING, dpi);
    for (text, letters) in [
        ("Hermium", letters(12, FW_NORMAL, colors.quiet_text)),
        (title, letters(15, FW_SEMIBOLD, colors.text)),
        (rest, letters(13, FW_NORMAL, colors.quiet_text)),
    ] {
        if text.is_empty() {
            continue;
        }
        let place = RECT {
            left: scaled(PADDING + ICON + PADDING, dpi),
            top: bottom,
            right: width - scaled(PADDING, dpi),
            bottom,
        };
        bottom = draw_text(area, text, place, &letters, dpi, visible) + scaled(GAP, dpi);
    }
    bottom - scaled(GAP, dpi)
}

/// Draws `text` from the top of `place`, as wide as `place`. Returns where it ends. If not `visible`,
/// it only measures.
fn draw_text(
    area: HDC,
    text: &str,
    mut place: RECT,
    letters: &Letters,
    dpi: i32,
    visible: bool,
) -> i32 {
    let text = wide(text);
    // Continue on the next line when it doesn't fit, also in the middle of a long file name.
    let flags = DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX;
    // SAFETY: `text` ends with a zero (-1 means "read until the zero"), `place` and `needed` are
    // valid, and the font is put back and deleted before the function ends.
    unsafe {
        let font = CreateFontW(
            -scaled(letters.size, dpi), // minus means: the height of the letters themselves
            0,
            0,
            0,
            letters.weight.cast_signed(),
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
        let mut needed = place;
        DrawTextW(
            area,
            text.as_ptr(),
            -1,
            &raw mut needed,
            flags | DT_CALCRECT,
        );
        place.bottom = needed.bottom;
        if visible {
            SetBkMode(area, TRANSPARENT.cast_signed());
            SetTextColor(area, for_windows(letters.color));
            DrawTextW(area, text.as_ptr(), -1, &raw mut place, flags);
        }
        SelectObject(area, old_font);
        DeleteObject(font);
    }
    place.bottom
}

/// The same color the way Windows writes it: blue, green, red.
fn for_windows(color: Color32) -> COLORREF {
    COLORREF::from_le_bytes([color.r(), color.g(), color.b(), 0])
}

/// The same color the way it is in a picture for Windows: the other way around.
fn for_picture(color: Color32) -> COLORREF {
    COLORREF::from_le_bytes([color.b(), color.g(), color.r(), 0])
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
        assert_eq!(for_picture(color), 0x001F_C28E);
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
        assert_eq!(corner(&screen, 270, 60, 16), (1634, 956));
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
        assert_eq!(corner(&screen, 270, 60, 16), (-286, 956));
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
        assert_eq!(scaled(270, 96), 270); // 100%
        assert_eq!(scaled(270, 144), 405); // 150%
    }

    #[test]
    fn text_for_windows_ends_with_zero() {
        assert_eq!(wide("ab"), [97, 98, 0]);
    }
}
