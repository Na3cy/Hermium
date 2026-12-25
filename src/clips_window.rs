//! The window with all your clips: play, trim, shrink, rename or delete them.
//!
//! It runs as its own program (`hermium.exe --clips`), see `window.rs`.

use crate::clips::{self, Clip, Filter};
use crate::settings::Settings;
use crate::shrink::{self, Progress, Shrunk};
use crate::trim::{self, Picture};
use crate::trim_window::TrimWindow;
use crate::window::{self, Work};
use crate::{clip_list, file_name, shell, style};
use eframe::egui::{
    Align, Button, CentralPanel, ComboBox, Context, Image, Key, Label, Layout, Panel, ProgressBar,
    RichText, ScrollArea, TextEdit, TextureHandle, Ui, Vec2,
};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The space for the picture of a clip. Every row is as high as this.
const PICTURE: Vec2 = Vec2::new(160.0, 90.0);
/// Which moment of a clip the picture shows, in seconds.
const PICTURE_AT: f64 = 1.0;
/// How often to look for new clips.
const LOOK_AGAIN: Duration = Duration::from_secs(2);
/// How often to draw the progress bar again. Only while a clip is being shrunk.
const MOVE_BAR: Duration = Duration::from_millis(200);

/// The choice that shows the clips of every game.
const ALL_GAMES: &str = "All games";

/// Opens the window and waits until it is closed.
pub fn run() -> Result<(), String> {
    let settings = Settings::load().map_err(|e| e.to_string())?;
    let clips = Rc::new(RefCell::new(ClipsWindow::new(settings)));
    let drawn = clips.clone();
    window::run("Hermium clips", [700.0, 560.0], move |ui| {
        drawn.borrow_mut().show(ui);
    })?;
    // Closed while shrinking or trimming? Finish that first, or half a video would stay behind.
    let clips = clips.borrow();
    if let Some(shrinking) = &clips.shrinking {
        shrinking.work.wait();
    }
    if let Some(trimming) = &clips.trimming {
        trimming.finish_saving();
    }
    Ok(())
}

/// Everything the window remembers while it is open.
struct ClipsWindow {
    settings: Settings,
    /// The newest first.
    clips: Vec<Clip>,
    /// Which of them to show.
    filter: Filter,
    /// When we last looked for clips.
    looked: Option<Instant>,
    /// The pictures of the clips you can see. `None` if a clip has no picture.
    pictures: Vec<(Clip, Option<TextureHandle>)>,
    /// The picture that is being made right now.
    loading: Option<(Clip, Work<Picture>)>,
    /// The clip to shrink as soon as no picture is being made.
    shrink_next: Option<PathBuf>,
    shrinking: Option<Shrinking>,
    /// While you trim a clip, this is shown instead of the list.
    trimming: Option<TrimWindow>,
    renaming: Option<Renaming>,
    /// What to tell the person, at the bottom.
    message: String,
}

/// The clip that is being shrunk.
struct Shrinking {
    clip: PathBuf,
    progress: Arc<Progress>,
    work: Work<Shrunk>,
}

/// The clip that is getting another name.
struct Renaming {
    clip: PathBuf,
    /// What is typed so far.
    name: String,
    /// Not drawn yet, so the keyboard still has to go to the text box.
    is_new: bool,
}

impl ClipsWindow {
    fn new(settings: Settings) -> ClipsWindow {
        ClipsWindow {
            settings,
            clips: Vec::new(),
            filter: Filter::default(),
            looked: None,
            pictures: Vec::new(),
            loading: None,
            shrink_next: None,
            shrinking: None,
            trimming: None,
            renaming: None,
            message: String::new(),
        }
    }

    /// Draws the window. Runs again every time something changes.
    fn show(&mut self, ui: &mut Ui) {
        self.use_results(ui.ctx());
        style::apply(ui, self.settings.look);
        if let Some(trimming) = &mut self.trimming {
            // Going back forgets the trim window, so not while it is still saving.
            let back = Button::new("Back to all clips");
            let back = Panel::top("back").show(ui, |ui| {
                ui.add_enabled(!trimming.is_saving(), back).clicked()
            });
            trimming.show(ui);
            if back.inner {
                self.trimming = None;
                self.looked = None;
            }
            return;
        }
        if self.looked.is_none_or(|time| time.elapsed() >= LOOK_AGAIN) {
            // They may have changed in the settings window. If they can't be read, keep the old ones.
            if let Ok(settings) = Settings::load() {
                self.settings = settings;
            }
            self.clips = clips::list(&self.settings.output_folder);
            self.filter.forget_empty_game(&self.clips);
            self.looked = Some(Instant::now());
        }
        Panel::bottom("message").show(ui, |ui| {
            self.show_shrinking(ui);
            ui.label(&self.message);
        });
        Panel::top("filter").show(ui, |ui| self.show_filter(ui));
        let mut visible = Vec::new();
        CentralPanel::default().show(ui, |ui| {
            let matching = self.clips.iter().filter(|clip| self.filter.shows(clip));
            let count = matching.count();
            if self.clips.is_empty() {
                let key = &self.settings.hotkey;
                ui.label(format!(
                    "No clips yet. Press {key} during a game to save one."
                ));
            } else if count == 0 {
                ui.label("No clips match your search.");
            }
            // Draws only the rows you can see, so hundreds of clips are no problem.
            let list = ScrollArea::vertical().auto_shrink(false);
            list.show_rows(ui, PICTURE.y, count, |ui, rows| {
                let matching = self.clips.iter().filter(|clip| self.filter.shows(clip));
                visible = matching
                    .skip(rows.start)
                    .take(rows.len())
                    .cloned()
                    .collect();
                for clip in &visible {
                    ui.push_id(&clip.path, |ui| self.show_clip(ui, clip));
                }
            });
        });
        // Forget the pictures you can't see anymore, so they don't pile up in memory.
        self.pictures.retain(|(clip, _)| visible.contains(clip));
        self.start_next(ui.ctx(), &visible);
        ui.ctx().request_repaint_after(LOOK_AGAIN);
    }

    /// Draws how far shrinking is, with a button to cancel it. Nothing if no clip is being shrunk.
    fn show_shrinking(&mut self, ui: &mut Ui) {
        // A clip that has to wait for a picture first is at 0%.
        let (clip, done, stopping) = match (&self.shrinking, &self.shrink_next) {
            (Some(Shrinking { clip, progress, .. }), _) => {
                (clip, progress.done(), progress.is_cancelled())
            }
            (None, Some(clip)) => (clip, 0.0, false),
            (None, None) => return,
        };
        ui.add(Label::new(format!("Shrinking {}", file_name(clip))).truncate());
        // From right to left, so the bar gets all the space that Cancel leaves.
        let from_the_right = Layout::right_to_left(Align::Center);
        let cancel = ui.horizontal(|ui| {
            ui.with_layout(from_the_right, |ui| {
                let cancel = ui.add_enabled(!stopping, Button::new("Cancel"));
                // Next to the bar, because no text color is easy to read on both of its colors.
                ui.label(format!("{:.0}%", (done * 100.0).floor()));
                ui.add(ProgressBar::new(done));
                cancel.clicked()
            })
        });
        if cancel.inner.inner {
            if let Some(shrinking) = &self.shrinking {
                shrinking.progress.cancel(); // `use_results` says so when it has stopped
            } else {
                self.shrink_next = None;
                self.message = "Not shrunk: you cancelled it.".to_string();
            }
        }
        ui.ctx().request_repaint_after(MOVE_BAR);
    }

    /// Draws the search box and the list of games at the top.
    fn show_filter(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let name = ui.label("Search").id;
            let search = TextEdit::singleline(&mut self.filter.search);
            ui.add(search.hint_text("Name or game").desired_width(200.0))
                .labelled_by(name);
            let name = ui.label("Game").id;
            let game = &mut self.filter.game;
            ComboBox::from_id_salt("game")
                .width(180.0)
                .selected_text(game.as_deref().unwrap_or(ALL_GAMES))
                .truncate()
                .show_ui(ui, |ui| {
                    ui.selectable_value(game, None, ALL_GAMES);
                    for name in clips::games(&self.clips) {
                        ui.selectable_value(game, Some(name.clone()), name);
                    }
                })
                .response
                .labelled_by(name);
        });
    }

    /// Draws one clip: its picture, its name and its buttons.
    fn show_clip(&mut self, ui: &mut Ui, clip: &Clip) {
        ui.horizontal_top(|ui| {
            let (_, space) = ui.allocate_space(PICTURE);
            if let Some((_, Some(picture))) = self.pictures.iter().find(|(of, _)| of == clip) {
                ui.put(space, Image::new(picture).fit_to_exact_size(PICTURE));
            }
            ui.vertical(|ui| {
                if self.renaming.as_ref().is_some_and(|r| r.clip == clip.path) {
                    self.show_renaming(ui);
                    return;
                }
                ui.add(Label::new(RichText::new(clips::name(&clip.path)).strong()).truncate());
                let age = clip.saved.elapsed().unwrap_or_default();
                let about = format!("{}, {}", ago(age), megabytes(clip.size));
                ui.label(match &clip.game {
                    Some(game) => format!("{game}, {about}"),
                    None => about,
                });
                ui.horizontal_wrapped(|ui| self.show_buttons(ui, &clip.path));
            });
        });
    }

    fn show_buttons(&mut self, ui: &mut Ui, clip: &Path) {
        if ui.button("Play").clicked() && !shell::open(clip) {
            self.message = format!("Could not play {}.", file_name(clip));
        }
        // Trimming and shrinking both need memory, so only one at a time.
        let free = self.shrinking.is_none() && self.shrink_next.is_none();
        if ui.add_enabled(free, Button::new("Trim...")).clicked() {
            self.message.clear();
            match TrimWindow::open(clip.to_path_buf()) {
                Ok(window) => self.trimming = Some(window),
                Err(error) => self.message = format!("Can't trim this clip: {error}"),
            }
        }
        let shrink = ui.add_enabled(free, Button::new("Shrink for Discord"));
        if shrink.clicked() {
            self.message.clear();
            self.shrink_next = Some(clip.to_path_buf());
        }
        if ui.button("Rename").clicked() {
            self.message.clear();
            self.renaming = Some(Renaming {
                clip: clip.to_path_buf(),
                name: clips::name(clip),
                is_new: true,
            });
        }
        let delete = ui.button(style::danger(ui, "Delete"));
        if delete
            .on_hover_text("Moves it to the Recycle Bin")
            .clicked()
        {
            self.message = if shell::recycle(clip) {
                clip_list::forget(clip); // so it stays if you take it out again
                format!("{} is in the Recycle Bin.", file_name(clip))
            } else {
                format!("{} was not deleted. Is it still open?", file_name(clip))
            };
            self.looked = None;
        }
    }

    /// Draws the text box for a new name, with its buttons.
    fn show_renaming(&mut self, ui: &mut Ui) {
        let Some(renaming) = &mut self.renaming else {
            return;
        };
        let typed = ui.add(TextEdit::singleline(&mut renaming.name).desired_width(f32::INFINITY));
        if std::mem::take(&mut renaming.is_new) {
            typed.request_focus();
        }
        let (enter, escape) =
            ui.input(|keys| (keys.key_pressed(Key::Enter), keys.key_pressed(Key::Escape)));
        let (save, cancel) = ui
            .horizontal(|ui| (ui.button("Save").clicked(), ui.button("Cancel").clicked()))
            .inner;
        if cancel || escape {
            self.renaming = None;
            self.message.clear();
        } else if save || (enter && typed.lost_focus()) {
            match clips::rename(&renaming.clip, &renaming.name) {
                Ok(()) => {
                    self.renaming = None;
                    self.message.clear();
                }
                Err(error) => {
                    self.message = format!("Not renamed: {error}.");
                    renaming.is_new = true; // keep typing
                }
            }
            self.looked = None;
        }
    }

    /// Picks up what the background work has finished.
    fn use_results(&mut self, window: &Context) {
        if let Some((clip, work)) = &self.loading
            && let Some(result) = work.finished()
        {
            let picture = result.ok().map(|picture| picture.load(window));
            self.pictures.push((clip.clone(), picture));
            self.loading = None;
        }
        if let Some(result) = self.shrinking.as_ref().and_then(|s| s.work.finished()) {
            self.message = match result {
                Ok(Shrunk::Made(file)) => format!("Ready to share: {}", file_name(&file)),
                Ok(Shrunk::AlreadyFits(file)) => {
                    let limit = self.settings.upload_limit_mb;
                    format!("{} is already under {limit} MB.", file_name(&file))
                }
                Err(error) => format!("Not shrunk: {error}."),
            };
            self.shrinking = None;
            self.looked = None;
        }
    }

    /// Starts the next piece of background work. FFmpeg does all of it, and only one at a time,
    /// to save memory.
    fn start_next(&mut self, window: &Context, visible: &[Clip]) {
        if self.loading.is_some() || self.shrinking.is_some() {
            return;
        }
        if let Some(clip) = self.shrink_next.take() {
            let limit = self.settings.upload_limit_mb;
            let progress = Arc::new(Progress::default());
            let work = Work::start(window, {
                let (clip, progress) = (clip.clone(), progress.clone());
                move || shrink::shrink(&clip, limit, &progress)
            });
            self.shrinking = Some(Shrinking {
                clip,
                progress,
                work,
            });
            return;
        }
        let has_picture = |clip: &&Clip| self.pictures.iter().any(|(of, _)| of == *clip);
        if let Some(clip) = visible.iter().find(|clip| !has_picture(clip)) {
            let path = clip.path.clone();
            let work = Work::start(window, move || trim::picture(&path, PICTURE_AT));
            self.loading = Some((clip.clone(), work));
        }
    }
}

/// Like `5 minutes ago`.
fn ago(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    let (count, unit) = match minutes {
        0 => return "Just now".to_string(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{s} ago")
}

/// Like `12.3 MB`. Counts like the limit for Discord: a MB is a million bytes.
fn megabytes(bytes: u64) -> String {
    let tenths = bytes / 100_000;
    format!("{}.{} MB", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_and_sizes_are_easy_to_read() {
        let ago = |minutes: u64| ago(Duration::from_secs(minutes * 60));
        assert_eq!(ago(0), "Just now");
        assert_eq!(ago(1), "1 minute ago");
        assert_eq!(ago(59), "59 minutes ago");
        assert_eq!(ago(60), "1 hour ago");
        assert_eq!(ago(3 * 1440), "3 days ago");
        assert_eq!(megabytes(19_960_000), "19.9 MB");
        assert_eq!(megabytes(50_000), "0.0 MB");
    }
}
