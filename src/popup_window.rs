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

use crate::ding::{self, Sound};
use crate::icons::Icon;
use crate::settings::Look;
use crate::style::{self, Colors};
use eframe::egui::{Color32, Vec2, vec2};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DwmEnableBlurBehindWindow, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CLEARTYPE_QUALITY, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, CreateRectRgn, CreateSolidBrush, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_CALCRECT, DT_EDITCONTROL, DT_NOPREFIX, DT_WORDBREAK, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect, GdiFlush, GetDC, GetMonitorInfoW, HDC,
    InvalidateRect, MONITORINFO, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkMode,
    SetDIBitsToDevice, SetTextColor, TRANSPARENT,
};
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
/// How far a round corner reaches along the sides. It looks about as round as a circle of 14 pixels, but
/// the curve starts more gently. See `from_edge`.
const CORNER: i32 = 20;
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
            see_through(window);
        }
        window
    }
}

/// Lets Windows use how see-through every pixel is, so we can draw our own round corners. This doesn't
/// use a layered window (`WS_EX_LAYERED`), because Windows can't leave those out of recordings.
fn see_through(window: HWND) {
    let corners = DWMWCP_DONOTROUND; // or Windows cuts off its own corners as well
    // SAFETY: `corners` and `glass` live until the calls return, 4 is the size of `corners` in bytes,
    // and the region is deleted after its last use.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE.cast_unsigned(),
            (&raw const corners).cast(),
            4,
        );
        // An empty region: nothing behind the popup is blurred.
        let nothing = CreateRectRgn(0, 0, -1, -1);
        let glass = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: 1,
            hRgnBlur: nothing,
            fTransitionOnMaximized: 0,
        };
        DwmEnableBlurBehindWindow(window, &raw const glass);
        DeleteObject(nothing);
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
        ding::play(if popup.ding == Ding::ErrorWhenHidden {
            Sound::Problem
        } else {
            Sound::Saved
        });
    }
    if hidden {
        return;
    }
    let name = wide(&popup.text);
    let (screen, dpi) = screen(popup.monitor);
    let width = scaled(WIDTH, dpi);
    let colors = style::colors(popup.look);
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

/// Draws the popup: the background, the icon, the texts, and then the border with its round corners.
/// It does so in a picture first, because letters drawn by Windows would be see-through.
fn paint(window: HWND) {
    let popup = POPUP.lock().unwrap_or_else(PoisonError::into_inner);
    let dpi = dpi(window);
    let colors = style::colors(popup.look);
    let mut work = PAINTSTRUCT::default();
    let mut all = RECT::default();
    // SAFETY: `work`, `all` and `pixels` are valid places for Windows to write to. If there is a
    // `picture`, it has `right * bottom` pixels of 4 bytes, and nothing else uses them while we do
    // (`GdiFlush` waits until Windows is done). Everything made here is deleted or given back.
    unsafe {
        let area = BeginPaint(window, &raw mut work);
        GetClientRect(window, &raw mut all);
        let (width, height) = (all.right, all.bottom);
        let sketch = CreateCompatibleDC(area);
        let about = about_picture(width, height);
        let mut pixels = null_mut();
        let picture = CreateDIBSection(
            sketch,
            &raw const about,
            DIB_RGB_COLORS,
            &raw mut pixels,
            null_mut(),
            0,
        );
        if !picture.is_null() {
            let old = SelectObject(sketch, picture);
            let background = CreateSolidBrush(for_windows(colors.card));
            FillRect(sketch, &raw const all, background);
            DeleteObject(background);
            draw_icon(sketch, popup.icon, colors, dpi);
            draw_texts(sketch, &popup.text, colors, width, dpi, true);
            GdiFlush();
            let count = usize::try_from(width * height).unwrap_or(0);
            let pixels = std::slice::from_raw_parts_mut(pixels.cast::<COLORREF>(), count);
            cut_out(pixels, width, height, dpi, colors.line);
            BitBlt(area, 0, 0, width, height, sketch, 0, 0, SRCCOPY);
            SelectObject(sketch, old);
            DeleteObject(picture);
        }
        DeleteDC(sketch);
        EndPaint(window, &raw const work);
    }
}

/// Gives a picture its border in the color `line` and its round corners. What is outside of them
/// becomes see-through, and the edge itself a bit, so it looks smooth.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // sizes of a small window, and colors from 0 to 255
fn cut_out(pixels: &mut [COLORREF], width: i32, height: i32, dpi: i32, line: Color32) {
    let (thick, reach) = (dpi as f32 / 96.0, scaled(CORNER, dpi) as f32);
    let half = vec2(width as f32, height as f32) / 2.0;
    let rows = pixels.chunks_exact_mut(usize::try_from(width).unwrap_or(1).max(1));
    for (y, row) in rows.enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let middle = vec2(x as f32 + 0.5, y as f32 + 0.5);
            let away = from_edge((middle - half).abs(), half, reach);
            let border = (0.5 + away + thick).clamp(0.0, 1.0);
            let seen = (0.5 - away).clamp(0.0, 1.0);
            let [blue, green, red, _] = pixel.to_le_bytes();
            let color = Color32::from_rgb(red, green, blue).lerp_to_gamma(line, border);
            // Windows wants the colors darker by how see-through the pixel is.
            let part = |value: u8| (f32::from(value) * seen).round() as u8;
            *pixel = COLORREF::from_le_bytes([
                part(color.b()),
                part(color.g()),
                part(color.r()),
                part(255),
            ]);
        }
    }
}

/// How far a point is outside of a box with continuous corners. Below zero is inside. `from_middle` is
/// how far the point is from the middle of the box, `half` is half the size of the box, and the corners
/// reach `reach` pixels along the sides.
///
/// A normal round corner is a part of a circle: `x^2 + y^2 = 1`. This one is `x^3 + y^3 = 1`, which
/// bends slowly at first, so you don't see where the straight side ends.
fn from_edge(from_middle: Vec2, half: Vec2, reach: f32) -> f32 {
    // Where the point is in the corner: 0 where the curve starts, 1 at the sides of the box.
    let place = ((from_middle - half + Vec2::splat(reach)) / reach).max(Vec2::ZERO);
    let length = (place.x.powi(3) + place.y.powi(3)).cbrt();
    if length == 0.0 {
        return -reach; // not near a corner
    }
    // How fast `length` grows here, to get from it to pixels.
    let slope = place.x.powi(4) + place.y.powi(4);
    (length - 1.0) * reach * length.powi(2) / slope.sqrt()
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
    let about = about_picture(size.into(), size.into());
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

/// Tells Windows how a picture is stored: 4 bytes for every pixel, and the top row first.
fn about_picture(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
            biWidth: width,
            biHeight: -height, // minus means: the first row is the top one
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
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
    fn corners_are_see_through_and_the_middle_is_not() {
        let (card, line) = (
            Color32::from_rgb(10, 20, 30),
            Color32::from_rgb(200, 210, 220),
        );
        let mut pixels = vec![for_picture(card); 270 * 60];
        cut_out(&mut pixels, 270, 60, 96, line);
        let at = |x: usize, y: usize| pixels[y * 270 + x].to_le_bytes();
        assert_eq!(at(0, 0), [0; 4]); // nothing to see
        assert_eq!(at(269, 59), [0; 4]);
        assert_eq!(at(135, 30), [30, 20, 10, 255]); // the background, not see-through
        assert_eq!(at(135, 0), [220, 210, 200, 255]); // the border
        assert_eq!(at(0, 30), [220, 210, 200, 255]);
        assert_eq!(at(135, 1), [30, 20, 10, 255]);
        let smooth = pixels.iter().map(|pixel| pixel.to_le_bytes()[3]);
        assert!(smooth.filter(|seen| (1..255).contains(seen)).count() > 20);
    }

    #[test]
    fn a_continuous_corner_starts_gently() {
        let (half, reach) = (vec2(100.0, 100.0), 20.0);
        let edge = |x, y| from_edge(vec2(x, y), half, reach);
        assert!((edge(0.0, 100.0)).abs() < 0.001); // on a side
        assert!((edge(0.0, 97.0) + 3.0).abs() < 0.001);
        assert!((edge(100.0, 80.0)).abs() < 0.001); // where the curve starts
        assert!(edge(100.0, 82.0) < 0.05); // and it hardly bends there
        assert!(edge(100.0, 100.0) > 4.0); // the tip is cut off
        assert!(edge(0.0, 0.0) < -1.0);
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
