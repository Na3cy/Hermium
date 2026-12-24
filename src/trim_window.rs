//! The window for cutting the start and the end off a clip.
//!
//! The tray menu opens it for your last clip, as its own program (`hermium.exe --trim`, see
//! `window.rs`). The window with all your clips shows it for any clip.

use crate::settings::Settings;
use crate::shrink::{self, ShrinkError};
use crate::trim::{self, Picture, Sound};
use crate::window::{self, Work};
use crate::{clips, file_name, style};
use eframe::egui::{CentralPanel, Context, Slider, TextureHandle, Ui};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// The shortest clip you can make, in seconds.
const SHORTEST: f64 = 0.5;

/// Opens the window for the newest clip and waits until it is closed.
pub fn run() -> Result<(), String> {
    let settings = Settings::load().map_err(|e| e.to_string())?;
    let clip = clips::newest(&settings.output_folder)
        .ok_or("There is no clip to trim yet. Save one first.")?;
    let window = Rc::new(RefCell::new(TrimWindow::open(clip)?));
    let drawn = window.clone();
    window::run("Trim clip", [700.0, 355.0], move |ui| {
        style::apply(ui, settings.look);
        drawn.borrow_mut().show(ui);
    })?;
    window.borrow().finish_saving();
    Ok(())
}

/// Everything the window remembers while it is open.
pub struct TrimWindow {
    clip: PathBuf,
    /// How long the clip is, in seconds.
    length: f64,
    /// Where the new clip starts and ends.
    start: Cut,
    end: Cut,
    /// The sounds in the clip, and which of them to keep.
    sounds: Vec<Sound>,
    /// The picture that is being made right now. Only one at a time, to save memory.
    loading: Option<Loading>,
    /// Brings the name of the new file, while it is being made.
    saving: Option<Work<PathBuf>>,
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
    work: Work<Picture>,
}

impl TrimWindow {
    /// Gets everything ready for this clip.
    pub fn open(clip: PathBuf) -> Result<TrimWindow, String> {
        let about = shrink::describe(&clip).map_err(|e| e.to_string())?;
        let length = shrink::parse_length(&about).ok_or(ShrinkError::Length);
        let length = length.map_err(|e| e.to_string())?.as_secs_f64();
        Ok(TrimWindow::new(clip, length, trim::sounds(&about)))
    }

    fn new(clip: PathBuf, length: f64, sounds: Vec<Sound>) -> TrimWindow {
        TrimWindow {
            clip,
            length,
            start: Cut::default(),
            end: Cut {
                at: length,
                ..Cut::default()
            },
            sounds,
            loading: None,
            saving: None,
            message: String::new(),
        }
    }

    /// Whether a new clip is being made right now.
    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    /// Waits until the new clip is done. Otherwise it would never get its real name.
    pub fn finish_saving(&self) {
        if let Some(saving) = &self.saving {
            saving.wait();
        }
    }

    /// Draws the window. Runs again every time something changes.
    pub fn show(&mut self, ui: &mut Ui) {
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
            if !self.sounds.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Sound in the new clip:");
                    for sound in &mut self.sounds {
                        ui.checkbox(&mut sound.keep, &sound.name);
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                let save = style::main_button(ui, "Save as new clip");
                if ui.add_enabled(self.saving.is_none(), save).clicked() {
                    let (clip, start, end) = (self.clip.clone(), self.start.at, self.end.at);
                    self.message = "Saving...".to_string();
                    let sounds = self.sounds.clone();
                    let cut = move || trim::cut(&clip, start, end, &sounds);
                    self.saving = Some(Work::start(ui.ctx(), cut));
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
            && let Some(result) = loading.work.finished()
        {
            let cut = if loading.is_start {
                &mut self.start
            } else {
                &mut self.end
            };
            cut.picture_at = Some(loading.at); // also after an error, so it isn't tried forever
            match result {
                Ok(picture) => cut.picture = Some(picture.load(window)),
                Err(error) => self.message = format!("No picture: {error}"),
            }
            self.loading = None;
        }
        if let Some(result) = self.saving.as_ref().and_then(Work::finished) {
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
                let work = Work::start(window, move || trim::picture(&clip, at));
                self.loading = Some(Loading { is_start, at, work });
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

/// Like `1:05.3` for 65.3 seconds.
fn time(seconds: f64) -> String {
    let seconds = (seconds * 10.0).round() / 10.0; // first, or 59.96 would become 0:60.0
    let minutes = (seconds / 60.0).floor();
    format!("{minutes}:{:04.1}", seconds - minutes * 60.0)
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
        let mut trim = TrimWindow::new(PathBuf::from("clip-1.mp4"), 30.0, Vec::new());
        let picture = || {
            Ok::<_, String>(Picture {
                width: 2,
                height: 2,
                dots: vec![0; 2 * 2 * 3],
            })
        };
        trim.loading = Some(Loading {
            is_start: true,
            at: 0.0,
            work: Work::start(&window, picture),
        });
        trim.start.at = 4.0; // the slider moved on in the meantime
        while trim.loading.is_some() {
            std::thread::yield_now();
            trim.use_results(&window);
        }
        assert!(trim.start.picture.is_some());
        assert_eq!(trim.start.picture_at, Some(0.0)); // so 4.0 is still missing
    }
}
