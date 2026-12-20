//! What all of Hermium's own windows have in common.
//!
//! Every window runs as its own program (like `hermium.exe --settings`), opened from the tray
//! menu. That way, all the memory a window needs is given back as soon as it closes.

use crate::memory;
use eframe::egui::{Ui, ViewportBuilder};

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
