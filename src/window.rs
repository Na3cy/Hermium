//! What all of Hermium's own windows have in common.
//!
//! Every window runs as its own program (like `hermium.exe --settings`), opened from the tray
//! menu. That way, all the memory a window needs is given back as soon as it closes.

use crate::{memory, style};
use eframe::egui::{Context, Ui, ViewportBuilder};
use std::fmt::Display;
use std::sync::mpsc::{Receiver, TryRecvError};

/// Opens a window and waits until it is closed. `draw` runs again every time something changes.
pub fn run(
    title: &str,
    size: [f32; 2],
    mut draw: impl FnMut(&mut Ui) + 'static,
) -> Result<(), String> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/window-icon.png"))
        .map_err(|e| format!("could not read the window icon: {e}"))?;
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size([420.0, 320.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_ui_native(title, options, move |ui, _| {
        if ui.ctx().cumulative_frame_nr() == 0 {
            style::apply(ui);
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
}
