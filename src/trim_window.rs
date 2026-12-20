//! The window for cutting the start and the end off your last clip.
//!
//! It runs as its own program (`hermium.exe --trim`), see `window.rs`.

use crate::settings::Settings;
use crate::shrink;
use crate::trim::{self, Picture, TrimError};
use crate::window;
use eframe::egui::{
    Button, CentralPanel, ColorImage, Context, Slider, TextureHandle, TextureOptions, Ui,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

/// The shortest clip you can make, in seconds.
const SHORTEST: f64 = 0.5;

/// Opens the window for the newest clip and waits until it is closed.
pub fn run() -> Result<(), String> {
    let settings = Settings::load().map_err(|e| e.to_string())?;
    let clip = shrink::find_newest(&settings.output_folder)
        .ok_or("There is no clip to trim yet. Save one first.")?;
    let length = shrink::length(&clip).map_err(|e| e.to_string())?;
    let mut window = TrimWindow::new(clip, length.as_secs_f64());
    window::run("Trim clip", [700.0, 330.0], move |ui| window.show(ui))
}

/// Everything the window remembers while it is open.
struct TrimWindow {
    clip: PathBuf,
    /// How long the clip is, in seconds.
    length: f64,
    /// Where the new clip starts and ends.
    start: Cut,
    end: Cut,
    /// The picture that is being made right now. Only one at a time, to save memory.
    loading: Option<Loading>,
    /// Brings the name of the new file, while it is being made.
    saving: Option<Receiver<Result<PathBuf, TrimError>>>,
    /// What to tell the person, next to the Save button.
    message: String,
}

/// One of the two places to cut.
#[derive(Default)]
struct Cut {
    /// In seconds from the start of the clip.
    at: f64,
    picture: Option<TextureHandle>,
    /// The moment that `picture` belongs to.
    picture_at: Option<f64>,
}

struct Loading {
    is_start: bool,
    at: f64,
    result: Receiver<Result<Picture, TrimError>>,
}

impl TrimWindow {
    fn new(clip: PathBuf, length: f64) -> TrimWindow {
        TrimWindow {
            clip,
            length,
            start: Cut::default(),
            end: Cut {
                at: length,
                ..Cut::default()
            },
            loading: None,
            saving: None,
            message: String::new(),
        }
    }

    /// Draws the window. Runs again every time something changes.
    fn show(&mut self, ui: &mut Ui) {
        self.use_results(ui.ctx());
        CentralPanel::default().show(ui, |ui| {
            ui.heading(file_name(&self.clip));
            ui.columns(2, |sides| {
                if self.start.show(&mut sides[0], "Start", self.length) {
                    self.start.at = self.start.at.min(self.end.at - SHORTEST).max(0.0);
                }
                if self.end.show(&mut sides[1], "End", self.length) {
                    self.end.at = self.end.at.max(self.start.at + SHORTEST).min(self.length);
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let save = Button::new("Save as new clip");
                if ui.add_enabled(self.saving.is_none(), save).clicked() {
                    let (clip, start, end) = (self.clip.clone(), self.start.at, self.end.at);
                    self.message = "Saving...".to_string();
                    self.saving = Some(in_background(ui.ctx(), move || {
                        trim::cut(&clip, start, end)
                    }));
                }
                ui.label(format!("New length: {}", time(self.end.at - self.start.at)));
            });
            ui.label(&self.message);
        });
        self.load_next(ui.ctx());
    }

    /// Picks up what the background work has finished.
    fn use_results(&mut self, window: &Context) {
        if let Some(loading) = &self.loading
            && let Some(result) = finished(&loading.result)
        {
            let cut = if loading.is_start {
                &mut self.start
            } else {
                &mut self.end
            };
            cut.picture_at = Some(loading.at); // also after an error, so it isn't tried forever
            match result {
                Ok(picture) => {
                    let size = [picture.width, picture.height];
                    let image = ColorImage::from_rgb(size, &picture.dots);
                    cut.picture =
                        Some(window.load_texture("picture", image, TextureOptions::default()));
                }
                Err(error) => self.message = format!("No picture: {error}"),
            }
            self.loading = None;
        }
        if let Some(saving) = &self.saving
            && let Some(result) = finished(saving)
        {
            self.message = match result {
                Ok(file) => format!("Saved as {}, next to the original.", file_name(&file)),
                Err(error) => format!("Not saved: {error}"),
            };
            self.saving = None;
        }
    }

    /// Starts making the next picture, if one is missing. While you drag a slider, this skips
    /// the moments in between and always goes for the newest one.
    fn load_next(&mut self, window: &Context) {
        if self.loading.is_some() {
            return;
        }
        for (cut, is_start) in [(&self.start, true), (&self.end, false)] {
            if cut.picture_at != Some(cut.at) {
                let (clip, at) = (self.clip.clone(), cut.at);
                let result = in_background(window, move || trim::picture(&clip, at));
                self.loading = Some(Loading {
                    is_start,
                    at,
                    result,
                });
                return;
            }
        }
    }
}

impl Cut {
    /// Draws the picture with its slider. Returns true if the slider was moved.
    fn show(&mut self, ui: &mut Ui, name: &str, length: f64) -> bool {
        if let Some(picture) = &self.picture {
            ui.image(picture);
        }
        let label = ui.label(format!("{name}: {}", time(self.at))).id;
        ui.spacing_mut().slider_width = ui.available_width();
        let slider = Slider::new(&mut self.at, 0.0..=length)
            .step_by(0.1)
            .show_value(false);
        ui.add(slider)
            .labelled_by(label)
            .on_hover_text("Click it and use the arrow keys for small steps")
            .changed()
    }
}

/// Does `work` on its own thread, so the window stays quick, and draws again when it is done.
fn in_background<T: Send + 'static>(
    window: &Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (sender, result) = std::sync::mpsc::channel();
    let window = window.clone();
    std::thread::spawn(move || {
        // This only fails if the window is gone, and then nobody needs the result.
        let _ = sender.send(work());
        window.request_repaint();
    });
    result
}

/// What came out of the background work, or `None` while it is still going on.
fn finished<T>(result: &Receiver<Result<T, TrimError>>) -> Option<Result<T, TrimError>> {
    match result.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Disconnected) => Some(Err(TrimError::Crashed)),
        Err(TryRecvError::Empty) => None,
    }
}

/// Like `1:05.3` for 65.3 seconds.
fn time(seconds: f64) -> String {
    let seconds = (seconds * 10.0).round() / 10.0; // first, or 59.96 would become 0:60.0
    let minutes = (seconds / 60.0).floor();
    format!("{minutes}:{:04.1}", seconds - minutes * 60.0)
}

fn file_name(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_easy_to_read() {
        assert_eq!(time(5.0), "0:05.0");
        assert_eq!(time(65.34), "1:05.3");
        assert_eq!(time(59.96), "1:00.0");
    }

    #[test]
    fn a_picture_is_used_and_the_next_one_is_for_the_newest_moment() {
        let window = Context::default();
        let mut trim = TrimWindow::new(PathBuf::from("clip-1.mp4"), 30.0);
        let (sender, result) = std::sync::mpsc::channel();
        trim.loading = Some(Loading {
            is_start: true,
            at: 0.0,
            result,
        });
        trim.use_results(&window);
        assert!(trim.loading.is_some()); // not finished yet

        let dots = vec![0; 2 * 2 * 3];
        let picture = Picture {
            width: 2,
            height: 2,
            dots,
        };
        sender.send(Ok(picture)).unwrap();
        trim.start.at = 4.0; // the slider moved on in the meantime
        trim.use_results(&window);
        assert!(trim.loading.is_none());
        assert!(trim.start.picture.is_some());
        assert_eq!(trim.start.picture_at, Some(0.0)); // so 4.0 is still missing
    }
}
