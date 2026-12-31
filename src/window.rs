//! What all of Hermium's own windows have in common.
//!
//! Every window runs as its own program (like `hermium.exe --settings`), opened from the tray
//! menu. That way, all the memory a window needs is given back as soon as it closes.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use crate::{memory, style};
use eframe::egui::{ColorImage, Context, Rect, Ui, Vec2, ViewportBuilder, pos2, vec2};
use std::fmt::Display;
use std::sync::mpsc::{Receiver, TryRecvError};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_UNAWARE, SetThreadDpiAwarenessContext};
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SystemParametersInfoW};

/// Hermium's icon, for the title bar of its windows.
const ICON: &[u8] = include_bytes!("../assets/window-icon.png");

/// The smallest size a window can get.
const SMALLEST: Vec2 = vec2(420.0, 320.0);
/// Room for the title bar and the borders, which don't count for the size of a window.
const TITLE_BAR: Vec2 = vec2(16.0, 40.0);

/// Opens a window in the middle of the main screen, and waits until it is closed. It gets smaller
/// than `size` if the screen has no room for that. `draw` runs again every time something changes.
pub fn run(
    title: &str,
    size: [f32; 2],
    mut draw: impl FnMut(&mut Ui) + 'static,
) -> Result<(), String> {
    let icon = eframe::icon_data::from_png_bytes(ICON)
        .map_err(|e| format!("could not read the window icon: {e}"))?;
    let mut viewport = ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size(SMALLEST)
        .with_icon(icon);
    if let Some(free) = free_space() {
        let place = fit(size.into(), free);
        viewport = viewport
            .with_inner_size(place.size() - TITLE_BAR)
            .with_position(place.min);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_ui_native(title, options, move |ui, _| {
        if ui.ctx().cumulative_frame_nr() == 0 {
            style::load_letters(ui.ctx());
        }
        draw(ui);
        // Getting ready to draw takes a lot of memory, above all the first time after an
        // update. The graphics driver keeps it, but doesn't need it once the window is there.
        match ui.ctx().cumulative_frame_nr() {
            0 | 1 => ui.ctx().request_repaint(),
            2 => memory::give_back(),
            _ => {}
        }
    })
    .map_err(|e| format!("could not open the window: {e}"))
}

/// Hermium's icon, to draw it inside a window.
pub fn icon_picture() -> ColorImage {
    let icon = eframe::icon_data::from_png_bytes(ICON).unwrap_or_default();
    let size = [icon.width as usize, icon.height as usize];
    ColorImage::from_rgba_unmultiplied(size, &icon.rgba)
}

/// The main screen without its taskbar. `None` if Windows doesn't say.
fn free_space() -> Option<Rect> {
    let mut area = RECT::default();
    // SAFETY: `area` is a valid place for Windows to write to, and the rest are plain values.
    let known = unsafe {
        // At 150% scaling, a program that doesn't know about scaling gets the size divided by 1.5.
        // egui counts the same way, so ask like such a program.
        let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
        let known = SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0);
        SetThreadDpiAwarenessContext(before);
        known
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "no screen has millions of pixels"
    )]
    let corner = |x: i32, y: i32| pos2(x as f32, y as f32);
    (known != 0)
        .then(|| Rect::from_min_max(corner(area.left, area.top), corner(area.right, area.bottom)))
}

/// Where a window with this `size` inside goes, with its title bar: in the middle of the `free`
/// space, and never bigger than that.
fn fit(size: Vec2, free: Rect) -> Rect {
    Rect::from_center_size(free.center(), (size + TITLE_BAR).min(free.size()))
}

/// Work that runs on its own thread, so the window stays quick.
pub struct Work<T>(Receiver<Result<T, String>>);

impl<T: Send + 'static> Work<T> {
    /// Starts `work`. The window is drawn again when it is done.
    pub fn start<E: Display>(
        window: &Context,
        work: impl FnOnce() -> Result<T, E> + Send + 'static,
    ) -> Work<T> {
        let (sender, result) = std::sync::mpsc::channel();
        let window = window.clone();
        std::thread::spawn(move || {
            // This only fails if the window is gone, and then nobody needs the result.
            let _ = sender.send(work().map_err(|error| error.to_string()));
            window.request_repaint();
        });
        Work(result)
    }

    /// What came out of it, or `None` while it is still going on.
    pub fn finished(&self) -> Option<Result<T, String>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Disconnected) => {
                Some(Err("something went wrong inside Hermium".to_string()))
            }
            Err(TryRecvError::Empty) => None,
        }
    }

    /// Waits until it is done.
    pub fn wait(&self) {
        let _ = self.0.recv(); // nobody is left to read the result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_brings_its_result_once() {
        let (sender, result) = std::sync::mpsc::channel();
        let work: Work<i32> = Work(result);
        assert!(work.finished().is_none()); // still going on
        sender.send(Ok(5)).unwrap();
        assert_eq!(work.finished(), Some(Ok(5)));
        drop(sender); // the thread is gone, as if it crashed
        assert!(matches!(work.finished(), Some(Err(_))));
    }

    #[test]
    fn a_window_never_goes_behind_the_taskbar() {
        // A laptop with 1920 x 1080 pixels at 150%, and a taskbar at the bottom.
        let laptop = Rect::from_min_max(pos2(0.0, 0.0), pos2(1280.0, 672.0));
        let settings = fit(vec2(500.0, 790.0), laptop);
        assert!(laptop.contains_rect(settings));
        assert!(settings.width() > 500.0); // only as much smaller as it has to be

        // A big screen with the taskbar on the left.
        let big = Rect::from_min_max(pos2(60.0, 0.0), pos2(2560.0, 1440.0));
        let settings = fit(vec2(500.0, 790.0), big);
        assert_eq!(settings.size(), vec2(500.0, 790.0) + TITLE_BAR);
        assert_eq!(settings.center(), big.center());
    }
}
