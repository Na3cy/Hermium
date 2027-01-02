//! The window for cutting the start and the end off a clip, and parts out of its middle.
//!
//! The tray menu opens it for your last clip, as its own program (`hermium.exe --trim`, see
//! `window.rs`). The window with all your clips shows it for any clip.

use crate::icons::Icon;
use crate::pieces::Pieces;
use crate::player::Player;
use crate::settings::Settings;
use crate::shrink::{self, ShrinkError};
use crate::timeline::{self, Cut, Did, Mark, View};
use crate::trim::{self, Bookmark, Picture, Sound};
use crate::undo::Undo;
use crate::wave::wave;
use crate::window::{self, Work};
use crate::{clips, file_name, parts, style};
use eframe::egui::{
    Align, Button, CentralPanel, Color32, Context, CornerRadius, Frame, Image, Key, Label, Layout,
    Margin, Modifiers, Panel, Rect, RichText, Role, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// How wide the part with the times and the sounds is, next to the picture.
const SIDE: f32 = 232.0;
/// With less room than this, that part goes under the picture.
const NARROW: f32 = 640.0;
/// The smallest height of the picture.
const LOWEST: f32 = 160.0;
/// What is under the picture: the tools, the timeline and the space around them.
const UNDER: f32 = 206.0;
/// With less room than this, the tools have no text.
const NO_TEXT: f32 = 600.0;
/// How high the tools are.
const TOOLS: f32 = 34.0;
/// After a part that you take out, the clip goes on at most this many seconds sooner or later.
const NEAR: f64 = 10.0;
/// How big the round play button is.
const PLAY: f32 = 48.0;

/// Opens the window for the newest clip and waits until it is closed.
pub fn run() -> Result<(), String> {
    let settings = Settings::load().map_err(|e| e.to_string())?;
    let clip = clips::newest(&settings.output_folder)
        .ok_or("There is no clip to trim yet. Save one first.")?;
    let window = Rc::new(RefCell::new(TrimWindow::open(clip)?));
    let drawn = window.clone();
    window::run("Trim clip", [900.0, 672.0], move |ui| {
        style::apply(ui, settings.look);
        drawn.borrow_mut().show(ui);
    })?;
    window.borrow_mut().finish();
    Ok(())
}

/// What **Undo** takes back: the parts to keep, and which of the sounds.
#[derive(Debug, Clone, PartialEq)]
struct Edit {
    start: f64,
    end: f64,
    pieces: Pieces,
    sounds: Vec<bool>,
}

/// Everything the window remembers while it is open.
pub struct TrimWindow {
    clip: PathBuf,
    /// Whether its pictures are bigger than 1440p.
    huge: bool,
    /// How many bytes the clip has.
    size: u64,
    /// The part to keep, and the moment you are looking at.
    cut: Cut,
    /// The sounds in the clip, and which of them to keep.
    sounds: Vec<Sound>,
    /// The moments you marked during a long recording.
    bookmarks: Vec<Bookmark>,
    picture: Option<TextureHandle>,
    /// The moment that `picture` belongs to.
    picture_at: Option<f64>,
    /// The picture that is being made right now, and its moment. Only one at a time, to save memory.
    loading: Option<(f64, Work<Picture>)>,
    /// Which part of the clip the timeline shows.
    view: View,
    /// For taking changes back.
    undo: Undo<Edit>,
    /// How loud the clip is, for the timeline. Empty until we know.
    wave: Vec<Vec<f32>>,
    listening: Option<Work<Vec<Vec<f32>>>>,
    /// The piece that is being taken out: the pieces before, a moment in it, and where the clip can go
    /// on after it.
    removing: Option<(Pieces, f64, Work<Vec<f64>>)>,
    /// Plays the clip, while it is playing.
    player: Option<Player>,
    /// The time that is being typed right now.
    typing: Option<(Mark, String)>,
    /// Whether the last typed time was no time at all.
    wrong: bool,
    /// Brings the name of the new file, while it is being made.
    saving: Option<Work<PathBuf>>,
    /// Brings the name of the picture, while it is being saved.
    saving_picture: Option<Work<PathBuf>>,
    /// What to tell the person, next to the Save button, and whether it is a problem.
    message: String,
    problem: bool,
    /// The same for the picture you saved, or why that didn't work. It has its own line, so you can
    /// still read it while a clip is saved.
    about_picture: Option<Result<String, String>>,
}

impl TrimWindow {
    /// Gets everything ready for this clip.
    pub fn open(clip: PathBuf) -> Result<TrimWindow, String> {
        let about = shrink::describe(&clip).map_err(|e| e.to_string())?;
        let length = shrink::parse_length(&about).ok_or(ShrinkError::Length);
        let length = length.map_err(|e| e.to_string())?.as_secs_f64();
        let mut window = TrimWindow::new(clip, length, trim::sounds(&about));
        window.huge = trim::is_huge(&about);
        window.bookmarks = trim::bookmarks(&about);
        Ok(window)
    }

    fn new(clip: PathBuf, length: f64, sounds: Vec<Sound>) -> TrimWindow {
        let undo = Undo::new(Edit {
            start: 0.0,
            end: length,
            pieces: Pieces::new(length),
            sounds: sounds.iter().map(|sound| sound.keep).collect(),
        });
        TrimWindow {
            view: View::new(length),
            undo,
            size: std::fs::metadata(&clip).map_or(0, |about| about.len()),
            clip,
            huge: false,
            cut: Cut::new(length),
            sounds,
            bookmarks: Vec::new(),
            picture: None,
            picture_at: None,
            loading: None,
            wave: Vec::new(),
            listening: None,
            removing: None,
            player: None,
            typing: None,
            wrong: false,
            saving: None,
            saving_picture: None,
            message: String::new(),
            problem: false,
            about_picture: None,
        }
    }

    /// Whether a new clip or a picture is being made right now.
    pub fn is_saving(&self) -> bool {
        self.saving.is_some() || self.saving_picture.is_some()
    }

    /// Stops playing, and waits until the new files are done. Otherwise they would never get their real
    /// names.
    pub fn finish(&mut self) {
        self.player = None;
        for saving in [&self.saving, &self.saving_picture].into_iter().flatten() {
            saving.wait();
        }
    }

    /// Draws the window. Runs again every time something changes.
    pub fn show(&mut self, ui: &mut Ui) {
        // Only once, also if it is done before the first picture.
        let is_new = self.picture_at.is_none() && self.wave.is_empty();
        if is_new && self.listening.is_none() && !self.sounds.is_empty() {
            let (clip, length) = (self.clip.clone(), self.cut.length);
            let steps = self.view.steps();
            self.listening = Some(Work::start(ui.ctx(), move || wave(&clip, length, steps)));
        }
        self.use_results(ui.ctx());
        self.keep_playing(ui.ctx());

        let (page, card) = (ui.visuals().panel_fill, ui.visuals().window_fill);
        let edge = Margin::symmetric(24, 12);
        Panel::bottom("save new clip")
            .frame(Frame::new().fill(card).inner_margin(edge))
            .show_separator_line(false)
            .show(ui, |ui| self.save_row(ui));
        Panel::top("clip name")
            .frame(Frame::new().fill(page).inner_margin(edge))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(style::thick("Trim").size(20.0));
                    let name = RichText::new(clips::name(&self.clip)).weak();
                    ui.add(Label::new(name).truncate());
                });
            });
        let content = Frame::new().fill(page).inner_margin(Margin {
            left: 16,
            ..Margin::ZERO
        });
        CentralPanel::default().frame(content).show(ui, |ui| {
            let room = ui.available_height() - UNDER;
            parts::page(ui, |ui| self.content(ui, room));
        });
        // Not while you type: a space belongs in the text then. The timeline has its own.
        let nothing_chosen = ui.memory(|memory| memory.focused().is_none());
        if nothing_chosen && ui.input(|input| input.key_pressed(Key::Space)) {
            self.play_or_pause(ui.ctx());
        }
        if self.typing.is_none() {
            self.use_keys(ui);
        }
        // Dragging a handle, or holding an arrow key, is one change and not many small ones.
        if !ui.input(timeline::is_moving) && self.undo.remember(&self.edit()) {
            ui.ctx().request_repaint(); // so you can click Undo now
        }
        self.load_next(ui.ctx());
    }

    /// The picture, the times, the sounds and the timeline. `room` is how high the picture may be.
    fn content(&mut self, ui: &mut Ui, room: f32) {
        let gap = 24.0;
        if ui.available_width() < NARROW {
            self.show_picture(ui, ui.available_width(), room);
            ui.add_space(12.0);
            self.show_tools(ui);
            ui.add_space(12.0);
            self.show_timeline(ui);
            ui.add_space(12.0);
            self.show_side(ui);
            return;
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            self.show_picture(ui, ui.available_width() - SIDE - gap, room);
            ui.vertical(|ui| self.show_side(ui));
        });
        ui.add_space(12.0);
        self.show_tools(ui);
        ui.add_space(12.0);
        self.show_timeline(ui);
    }

    /// The big picture. A click on it plays the clip.
    fn show_picture(&mut self, ui: &mut Ui, width: f32, room: f32) {
        let shape = self.picture.as_ref().map_or(vec2(16.0, 9.0), |picture| {
            picture.resolution_vec2().max(Vec2::splat(1.0))
        });
        let height = (width * shape.y / shape.x).min(room.max(LOWEST));
        let (place, clicked) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let name = self.play_name();
        clicked.widget_info(|| WidgetInfo::labeled(Role::Image, true, name));
        let corners = CornerRadius::same(8);
        ui.painter().rect_filled(place, corners, Color32::BLACK);
        if let Some(picture) = &self.picture {
            let size = shape * (place.width() / shape.x).min(place.height() / shape.y);
            Image::new(picture)
                .corner_radius(corners)
                .paint_at(ui, Rect::from_center_size(place.center(), size));
        }
        timeline::draw_moment(ui, place, &self.cut);
        if clicked.clicked() {
            clicked.surrender_focus();
            self.play_or_pause(ui.ctx());
        }
    }

    /// The times of the start and the end, and the sounds to keep.
    fn show_side(&mut self, ui: &mut Ui) {
        ui.set_max_width(ui.available_width().min(SIDE));
        ui.spacing_mut().item_spacing.y = 8.0;
        self.time_row(ui, Mark::Start, "Start", "Start here");
        ui.add_space(8.0);
        self.time_row(ui, Mark::End, "End", "End here");
        if self.wrong {
            let text = format!(
                "Type a time between 0:00.0 and {}, like 0:05.5.",
                timeline::time(self.cut.length)
            );
            ui.label(
                RichText::new(text)
                    .small()
                    .color(ui.visuals().error_fg_color),
            );
        }
        if self.sounds.is_empty() {
            return;
        }
        ui.add_space(12.0);
        ui.label(style::thick("Sound in the new clip"));
        let mut changed = false;
        for sound in &mut self.sounds {
            changed |= parts::checkbox(ui, &mut sound.keep, &sound.name);
        }
        if changed && self.player.is_some() {
            self.player = None;
            self.play_or_pause(ui.ctx()); // from here on, with the other sound
        }
    }

    /// A field with a time, and a button that takes the moment you see now.
    fn time_row(&mut self, ui: &mut Ui, mark: Mark, name: &str, button: &str) {
        let label = ui.label(style::thick(name)).id;
        let row = ui.horizontal(|ui| {
            parts::on_card(ui);
            ui.spacing_mut().item_spacing.x = 8.0;
            let mut text = match &self.typing {
                Some((typed, text)) if *typed == mark => text.clone(),
                _ => timeline::time(self.cut.get(mark)),
            };
            let button = Button::new(button).min_size(vec2(96.0, 0.0));
            let width = ui.available_width() - 96.0 - ui.spacing().item_spacing.x;
            let field = ui.add(parts::field(&mut text, width)).labelled_by(label);
            let hint = "Cuts at the picture you see now";
            let here = ui.add(button).on_hover_text(hint).clicked();
            if field.has_focus() && (field.changed() || field.gained_focus()) {
                self.typing = Some((mark, text.clone()));
            }
            (field.lost_focus().then_some(text), here)
        });
        let (typed, here) = row.inner;
        if let Some(text) = typed {
            self.typing = None;
            if !ui.input(|input| input.key_pressed(Key::Escape)) {
                self.use_typed(mark, &text);
            }
        }
        if here {
            self.stop();
            self.wrong = false;
            self.cut.set(mark, self.cut.now);
        }
    }

    /// Moves the start or the end to a typed time.
    fn use_typed(&mut self, mark: Mark, text: &str) {
        if text == timeline::time(self.cut.get(mark)) {
            return; // the same as before, so it stays exactly where it was
        }
        let time = timeline::read_time(text);
        let time = time.filter(|time| *time <= timeline::round(self.cut.length));
        self.wrong = time.is_none();
        if let Some(time) = time {
            self.stop();
            self.cut.set(mark, time);
        }
    }

    /// The row with the tools: zooming on the right, and the others on the left.
    fn show_tools(&mut self, ui: &mut Ui) {
        let look = Frame::new().fill(ui.visuals().window_fill);
        look.corner_radius(8).inner_margin(4).show(ui, |ui| {
            ui.spacing_mut().interact_size.y = TOOLS;
            ui.spacing_mut().item_spacing.x = 2.0;
            let room = ui.available_width() > NO_TEXT;
            ui.horizontal(|ui| {
                let (undo, redo) = (self.undo.can_undo(), self.undo.can_redo());
                let nothing = "Nothing to undo";
                if tool(ui, Icon::Undo, "Undo (Ctrl+Z)", undo, nothing) {
                    self.take_back();
                }
                let nothing = "Nothing to redo";
                if tool(ui, Icon::Redo, "Redo (Ctrl+Y)", redo, nothing) {
                    self.make_again();
                }
                let (line, _) = ui.allocate_exact_size(vec2(8.0, 20.0), Sense::hover());
                let border = ui.visuals().window_stroke;
                ui.painter().vline(line.center().x, line.y_range(), border);
                self.show_piece_tools(ui, room);
                let ready = self.picture.is_some() && self.saving_picture.is_none();
                let about = "Saves what you see now, in full size, next to the clip";
                let photo = (Icon::Camera, "Save picture", room);
                if text_tool(ui, photo, about, ready, "Wait for the picture") {
                    self.save_picture(ui.ctx());
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.show_zoom(ui);
                });
            });
        });
    }

    /// **Split** and **Remove part**. That one becomes **Put part back** in a part you took out.
    fn show_piece_tools(&mut self, ui: &mut Ui, room: bool) {
        let split = (Icon::Scissors, "Split", room);
        let about = "Cuts the clip in two at the white line (S)";
        let why_not = "Move the white line to where you want to split";
        if text_tool(ui, split, about, self.cut.can_split(), why_not) {
            self.split();
        }
        if self.cut.piece_now().is_some_and(|piece| piece.gone) {
            let back = (Icon::PutBack, "Put part back", room);
            let about = "Puts this part back in the new clip (Delete)";
            if text_tool(ui, back, about, true, "") {
                self.put_back();
            }
            return;
        }
        let remove = (Icon::Bin, "Remove part", room);
        let about = "Takes out the part with the white line in it (Delete)";
        let can = self.cut.can_remove() && self.removing.is_none();
        let why_not = "Split the clip first, then you can remove a part";
        if text_tool(ui, remove, about, can, why_not) {
            self.remove_part(ui.ctx());
        }
    }

    fn split(&mut self) {
        self.stop();
        if self.cut.can_split() {
            self.cut.pieces.split(self.cut.now);
            self.clear_messages();
        }
    }

    /// Takes out the part with the white line in it. First FFmpeg looks where the clip can go on.
    fn remove_part(&mut self, window: &Context) {
        self.stop();
        let Some(piece) = self.cut.piece_now() else {
            return;
        };
        if !self.cut.can_remove() || self.removing.is_some() {
            return;
        }
        self.clear_messages();
        let middle = piece.from + piece.length() / 2.0;
        let (start, end) = (self.cut.start, self.cut.end);
        let Some((first, last, now)) = self.cut.pieces.may_go_on(middle, start, end) else {
            self.cut.pieces.remove(middle, None);
            return;
        };
        let clip = self.clip.clone();
        let (first, last) = (first.max(now - NEAR), last.min(now + NEAR));
        let work = Work::start(window, move || trim::full_pictures(&clip, first, last));
        self.removing = Some((self.cut.pieces.clone(), middle, work));
    }

    fn put_back(&mut self) {
        self.stop();
        if let Some(piece) = self.cut.piece_now() {
            let middle = piece.from + piece.length() / 2.0;
            self.cut.pieces.put_back(middle);
            self.clear_messages();
        }
    }

    /// Takes the piece out, now that we know the `moments` where the clip can go on after it.
    fn use_moments(&mut self, middle: f64, moments: &[f64]) {
        let (start, end) = (self.cut.start, self.cut.end);
        let Some((_, _, now)) = self.cut.pieces.may_go_on(middle, start, end) else {
            return;
        };
        let away = |at: &f64| (at - now).abs();
        let Some(&best) = (moments.iter()).min_by(|a, b| away(a).total_cmp(&away(b))) else {
            self.say_problem(
                "This is too short. Make this part or the next one at least 3 seconds long."
                    .to_string(),
            );
            return;
        };
        self.cut.pieces.remove(middle, Some(best));
        if self.cut.now >= best {
            self.cut.now = timeline::round(best - 0.1); // stay in this part, to put it back
        }
        if away(&best) >= 0.05 {
            self.problem = false;
            self.message = format!(
                "The part ends at {} now. A clip can only go on at certain pictures.",
                timeline::time(best)
            );
        }
    }

    /// From right to left, but the Tab key goes through them the same way.
    fn show_zoom(&mut self, ui: &mut Ui) {
        let (closer, whole) = (self.view.can_zoom_in(), self.view.is_whole());
        let most = "This is as close as it gets";
        if tool(ui, Icon::ZoomIn, "Zoom in (+)", closer, most) {
            self.view.zoom_in(self.cut.now);
        }
        let all = "You see the whole clip";
        let text = Button::new(self.view.name()).frame(false);
        let text = ui.add_enabled(!whole, text.min_size(vec2(44.0, TOOLS)));
        let name = "Show the whole clip (0)";
        text.widget_info(|| WidgetInfo::labeled(Role::Button, !whole, name));
        if text
            .on_hover_text(name)
            .on_disabled_hover_text(all)
            .clicked()
        {
            self.view.show_all();
        }
        if tool(ui, Icon::ZoomOut, "Zoom out (-)", !whole, all) {
            self.view.zoom_out(self.cut.now);
        }
    }

    /// The keys for the tools. Not while you type a time: the field has its own undo.
    fn use_keys(&mut self, ui: &Ui) {
        let ctrl = Modifiers::COMMAND;
        let pressed = |held, key| ui.input_mut(|input| input.consume_key(held, key));
        if pressed(ctrl, Key::Y) || pressed(ctrl | Modifiers::SHIFT, Key::Z) {
            self.make_again();
        } else if pressed(ctrl, Key::Z) {
            self.take_back();
        }
        if pressed(Modifiers::NONE, Key::B)
            && let Some(at) = timeline::next_bookmark(&self.bookmarks, self.cut.now)
        {
            self.stop();
            self.cut.set(Mark::Now, at);
        }
        if pressed(Modifiers::NONE, Key::S) {
            self.split();
        } else if pressed(Modifiers::NONE, Key::Delete) {
            if self.cut.piece_now().is_some_and(|piece| piece.gone) {
                self.put_back();
            } else {
                self.remove_part(ui.ctx());
            }
        }
        // Not with Ctrl: that makes everything in the window bigger or smaller.
        let none = Modifiers::NONE;
        if pressed(none, Key::Plus) || pressed(none, Key::Equals) {
            self.view.zoom_in(self.cut.now);
        } else if pressed(none, Key::Minus) {
            self.view.zoom_out(self.cut.now);
        } else if pressed(none, Key::Num0) {
            self.view.show_all();
        }
    }

    fn edit(&self) -> Edit {
        Edit {
            start: self.cut.start,
            end: self.cut.end,
            pieces: self.cut.pieces.clone(),
            sounds: self.sounds.iter().map(|sound| sound.keep).collect(),
        }
    }

    /// Goes back to before the last change.
    fn take_back(&mut self) {
        self.undo.remember(&self.edit());
        let edit = self.undo.undo();
        self.use_edit(edit);
    }

    /// Makes the change again that was taken back last.
    fn make_again(&mut self) {
        self.undo.remember(&self.edit());
        let edit = self.undo.redo();
        self.use_edit(edit);
    }

    /// The picture stays where it is, so you can go on from there.
    fn use_edit(&mut self, edit: Option<Edit>) {
        let Some(edit) = edit else {
            return;
        };
        self.stop();
        self.wrong = false;
        (self.cut.start, self.cut.end) = (edit.start, edit.end);
        self.cut.pieces = edit.pieces;
        for (sound, keep) in self.sounds.iter_mut().zip(edit.sounds) {
            sound.keep = keep;
        }
    }

    /// The play button with the timeline next to it.
    fn show_timeline(&mut self, ui: &mut Ui) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            if self.play_button(ui) {
                self.play_or_pause(ui.ctx());
            }
            let (cut, view) = (&mut self.cut, &mut self.view);
            match timeline::show(ui, cut, view, &self.wave, &self.bookmarks) {
                Some(Did::Moved) => {
                    self.stop();
                    self.wrong = false;
                }
                Some(Did::Space) => self.play_or_pause(ui.ctx()),
                None => {}
            }
        });
    }

    /// `true` if it was clicked.
    fn play_button(&self, ui: &mut Ui) -> bool {
        let size = vec2(PLAY, 76.0); // as high as the timeline, so it is in the middle of it
        let (room, _) = ui.allocate_exact_size(size, Sense::hover());
        let place = Rect::from_center_size(room.center(), Vec2::splat(PLAY));
        let button = ui.interact(place, ui.scope_id().with("play the clip"), Sense::click());
        let name = self.play_name();
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        let visuals = ui.visuals();
        let border = if button.has_focus() {
            Stroke::new(2.0, visuals.selection.bg_fill)
        } else if button.hovered() {
            visuals.widgets.hovered.bg_stroke
        } else {
            Stroke::NONE
        };
        let round = PLAY / 2.0;
        let (back, color) = (visuals.widgets.hovered.bg_fill, visuals.text_color());
        let painter = ui.painter();
        painter.rect(place, round, back, border, StrokeKind::Inside);
        let middle = place.center();
        if self.player.is_some() {
            for x in [-5.0, 5.0] {
                let bar = Rect::from_center_size(middle + vec2(x, 0.0), vec2(4.0, 16.0));
                painter.rect_filled(bar, 1.0, color);
            }
        } else {
            let corners = [(-5.0, -8.0), (9.0, 0.0), (-5.0, 8.0)];
            let corners = corners.map(|(x, y)| pos2(middle.x + x, middle.y + y));
            painter.add(Shape::convex_polygon(corners.into(), color, Stroke::NONE));
        }
        let button = button.on_hover_text(format!("{name} (space bar)"));
        button.clicked()
    }

    fn play_name(&self) -> &'static str {
        if self.player.is_some() {
            "Pause"
        } else {
            "Play the new clip"
        }
    }

    /// The new length and size, and the button to save.
    fn save_row(&mut self, ui: &mut Ui) {
        let kept = self.cut.new_length();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let saving = self.saving.is_some();
            let text = if saving {
                "Saving..."
            } else {
                "Save as new clip"
            };
            let save = style::main_button(ui, text).min_size(vec2(150.0, 36.0));
            if ui.add_enabled(!saving && kept > 0.0, save).clicked() {
                self.save(ui.ctx());
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let length = format!("New clip: {}", timeline::time(kept));
                ui.label(style::thick(&length));
                let bad = ui.visuals().error_fg_color;
                let picture = self.about_picture.as_ref().map(|about| match about {
                    Ok(saved) => RichText::new(saved),
                    Err(problem) => RichText::new(problem).color(bad),
                });
                let only_picture = self.message.is_empty() && picture.is_some();
                if let Some(text) = picture {
                    ui.label(text.small());
                }
                if only_picture {
                    return;
                }
                let text = if self.message.is_empty() {
                    let size = about_size(self.size, kept / self.cut.length.max(0.1));
                    RichText::new(format!("About {size}. The original stays as it is.")).weak()
                } else if self.problem {
                    RichText::new(&self.message).color(bad)
                } else {
                    RichText::new(&self.message)
                };
                ui.label(text.small());
            });
        });
    }

    fn save(&mut self, window: &Context) {
        self.stop();
        let (clip, parts) = (self.clip.clone(), self.cut.kept());
        let sounds = self.sounds.clone();
        self.message.clear();
        let cut = move || trim::cut(&clip, &parts, &sounds);
        self.saving = Some(Work::start(window, cut));
    }

    /// Saves the picture you see. While the clip plays, it stops there, so you see which one it is.
    fn save_picture(&mut self, window: &Context) {
        self.stop();
        let (clip, at) = (self.clip.clone(), self.cut.now);
        self.about_picture = None;
        self.saving_picture = Some(Work::start(window, move || trim::save_picture(&clip, at)));
    }

    /// Plays the parts you keep, from the moment you see. If you don't keep that one, it plays from the
    /// next part, or from the start.
    fn play_or_pause(&mut self, window: &Context) {
        if self.player.is_some() {
            self.stop();
            return;
        }
        let (now, parts) = (self.cut.now, self.cut.kept());
        let later = parts.iter().find(|(_, end)| now < end - 0.1);
        let later = later.filter(|_| now >= self.cut.start);
        if let Some(&(start, end)) = later.or(parts.first()) {
            let inside = (start..end).contains(&now);
            self.play(window, if inside { now } else { start }, end);
        }
    }

    fn play(&mut self, window: &Context, from: f64, until: f64) {
        let Some(picture) = &self.picture else {
            return; // still opening, or a clip that can't be shown
        };
        self.cut.now = from;
        let height = picture.resolution()[1];
        let part = (from, until);
        match Player::start(&self.clip, part, &self.sounds, height, self.huge) {
            Ok(player) => self.player = Some(player),
            Err(error) => self.say_problem(format!("Can't play this clip: {error}.")),
        }
        window.request_repaint();
    }

    /// Stops playing. The picture stays, until there is a sharper one for this moment.
    fn stop(&mut self) {
        if self.player.take().is_some() {
            self.cut.now = timeline::round(self.cut.now).min(self.cut.length);
        }
    }

    /// Shows the next picture while the clip is playing.
    fn keep_playing(&mut self, window: &Context) {
        let Some(player) = &mut self.player else {
            return;
        };
        if let Some(picture) = player.picture() {
            match &mut self.picture {
                Some(older) => picture.replace(older),
                None => self.picture = Some(picture.load(window)),
            }
        }
        self.cut.now = player.now();
        self.picture_at = Some(self.cut.now);
        if player.is_over() {
            let over = self.cut.now;
            self.stop();
            // After a part you took out, it goes on with the next one.
            let next = self.cut.kept().into_iter().find(|(from, _)| *from > over);
            if let Some((from, until)) = next {
                self.play(window, from, until);
            }
        } else {
            window.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn clear_messages(&mut self) {
        self.message.clear();
        self.about_picture = None;
    }

    fn say_problem(&mut self, message: String) {
        self.message = message;
        self.problem = true;
    }

    /// Picks up what the background work has finished.
    fn use_results(&mut self, window: &Context) {
        if let Some((at, work)) = &self.loading
            && let Some(result) = work.finished()
        {
            let at = *at;
            self.loading = None;
            match result {
                _ if self.player.is_some() => {} // it has newer pictures
                Ok(picture) => {
                    self.picture = Some(picture.load(window));
                    self.picture_at = Some(at);
                }
                Err(error) => {
                    self.picture_at = Some(at); // or it is tried forever
                    self.say_problem(format!("No picture: {error}."));
                }
            }
        }
        if let Some(result) = self.listening.as_ref().and_then(Work::finished) {
            self.wave = result.unwrap_or_default(); // without it, the timeline is just flat
            self.listening = None;
        }
        if let Some((pieces, middle, work)) = &self.removing
            && let Some(result) = work.finished()
        {
            let (same, middle) = (*pieces == self.cut.pieces, *middle);
            self.removing = None;
            match result {
                Ok(moments) if same => self.use_moments(middle, &moments),
                Ok(_) => {} // you changed something in the meantime
                Err(error) => self.say_problem(format!("Not removed: {error}.")),
            }
        }
        if let Some(result) = self.saving.as_ref().and_then(Work::finished) {
            self.saving = None;
            match result {
                Ok(file) => {
                    self.message = format!("Saved as {}, next to the original.", file_name(&file));
                    self.problem = false;
                }
                Err(error) => self.say_problem(format!("Not saved: {error}.")),
            }
        }
        if let Some(result) = self.saving_picture.as_ref().and_then(Work::finished) {
            self.saving_picture = None;
            self.about_picture = Some(match result {
                Ok(file) => Ok(format!("Saved as {}, next to the clip.", file_name(&file))),
                Err(error) => Err(format!("Picture not saved: {error}.")),
            });
        }
    }

    /// Starts making the picture of the moment you are at, if it is another one. While you drag,
    /// this skips the moments in between and always goes for the newest one.
    fn load_next(&mut self, window: &Context) {
        let at = self.cut.now;
        // One FFmpeg after the other, because each one needs memory.
        let busy = self.loading.is_some() || self.saving_picture.is_some();
        if !busy && self.player.is_none() && self.picture_at != Some(at) {
            let clip = self.clip.clone();
            let work = Work::start(window, move || trim::big_picture(&clip, at));
            self.loading = Some((at, work));
        }
    }
}

/// A button with an icon. `true` if it was clicked. If it can't be used, hovering says why.
fn tool(ui: &mut Ui, icon: Icon, name: &str, enabled: bool, why_not: &str) -> bool {
    let button = ui.add_enabled_ui(enabled, |ui| parts::icon_button(ui, icon, name));
    button.inner.on_disabled_hover_text(why_not).clicked()
}

/// The same with an icon, a text and whether there is room for that text.
fn text_tool(
    ui: &mut Ui,
    (icon, text, room): (Icon, &str, bool),
    about: &str,
    enabled: bool,
    why_not: &str,
) -> bool {
    let button = ui.add_enabled_ui(enabled, |ui| {
        parts::text_and_icon_button(ui, icon, text, room, about)
    });
    button.inner.on_disabled_hover_text(why_not).clicked()
}

/// About how big a part of a clip is, like `45.3 MB`.
#[expect(clippy::cast_precision_loss, reason = "it is only about right anyway")]
fn about_size(bytes: u64, part: f64) -> String {
    let megabytes = bytes as f64 * part / 1_000_000.0;
    if megabytes >= 1000.0 {
        format!("{:.1} GB", megabytes / 1000.0)
    } else {
        format!("{megabytes:.1} MB")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window_of(length: f64) -> TrimWindow {
        TrimWindow::new(PathBuf::from("clip-1.mp4"), length, Vec::new())
    }

    #[test]
    fn a_picture_is_used_and_the_next_one_is_for_the_newest_moment() {
        let window = Context::default();
        let mut trim = window_of(30.0);
        let picture = || {
            Ok::<_, String>(Picture {
                width: 2,
                height: 2,
                dots: vec![0; 2 * 2 * 3],
            })
        };
        trim.loading = Some((0.0, Work::start(&window, picture)));
        trim.cut.set(Mark::Start, 4.0); // you moved on in the meantime
        while trim.loading.is_some() {
            std::thread::yield_now();
            trim.use_results(&window);
        }
        assert!(trim.picture.is_some());
        assert_eq!(trim.picture_at, Some(0.0)); // so 4.0 is still missing
        assert_eq!(trim.cut.now, 4.0);
    }

    #[test]
    fn saving_a_picture_and_a_clip_together_says_both() {
        let window = Context::default();
        let mut trim = window_of(30.0);
        let file = |name: &'static str| move || Ok::<_, String>(PathBuf::from(name));
        trim.saving = Some(Work::start(&window, file("a-trimmed.mp4")));
        trim.saving_picture = Some(Work::start(&window, file("a-picture.png")));
        while trim.saving.is_some() || trim.saving_picture.is_some() {
            std::thread::yield_now();
            trim.use_results(&window);
        }
        assert_eq!(
            trim.message,
            "Saved as a-trimmed.mp4, next to the original."
        );
        let picture = "Saved as a-picture.png, next to the clip.".to_string();
        assert_eq!(trim.about_picture, Some(Ok(picture)));
    }

    #[test]
    fn a_typed_time_moves_the_cut() {
        let mut trim = window_of(30.04);
        trim.use_typed(Mark::Start, "0:05,5");
        trim.use_typed(Mark::End, "20");
        assert_eq!((trim.cut.start, trim.cut.end), (5.5, 20.0));
        for wrong in ["soon", "31"] {
            trim.use_typed(Mark::End, wrong);
            assert!(trim.wrong, "{wrong}");
            assert_eq!(trim.cut.end, 20.0);
        }
        trim.use_typed(Mark::End, "0:30.0");
        assert!(!trim.wrong);
    }

    #[test]
    fn undo_takes_back_the_cut_and_the_sounds_but_not_the_picture() {
        let mut trim = window_of(30.0);
        trim.sounds = vec![Sound {
            track: 0,
            name: "Microphone".into(),
            keep: true,
        }];
        trim.undo = Undo::new(trim.edit());
        trim.use_typed(Mark::Start, "5");
        trim.undo.remember(&trim.edit());
        trim.sounds[0].keep = false;
        trim.take_back(); // also a change that wasn't remembered yet
        assert_eq!((trim.cut.start, trim.sounds[0].keep), (5.0, true));
        trim.take_back();
        assert_eq!((trim.cut.start, trim.cut.now), (0.0, 5.0));
        trim.take_back(); // nothing left
        trim.make_again();
        trim.make_again();
        assert_eq!((trim.cut.start, trim.sounds[0].keep), (5.0, false));
    }

    #[test]
    fn a_removed_part_ends_where_the_clip_can_go_on() {
        let mut trim = window_of(30.0);
        for at in [10.0, 20.0] {
            trim.cut.set(Mark::Now, at);
            trim.split();
        }
        trim.split(); // twice at the same place does nothing
        assert_eq!(trim.cut.pieces().len(), 3);
        trim.cut.set(Mark::Now, 19.9);
        trim.use_moments(15.0, &[18.0, 19.5, 22.0]);
        assert_eq!(trim.cut.kept(), [(0.0, 10.0), (19.5, 30.0)]);
        assert_eq!((trim.cut.now, trim.cut.new_length()), (19.4, 20.5));
        assert!(trim.message.contains("0:19.5") && !trim.problem);

        trim.put_back();
        assert_eq!(trim.cut.kept(), [(0.0, 30.0)]);
        trim.use_moments(15.0, &[]);
        assert!(trim.problem);
        assert_eq!(trim.cut.kept(), [(0.0, 30.0)]);
        trim.take_back();
        assert_eq!(trim.cut.pieces().len(), 1);
    }

    #[test]
    fn the_last_part_cannot_be_removed() {
        let mut trim = window_of(30.0);
        assert!(!trim.cut.can_remove());
        trim.cut.set(Mark::Now, 10.0);
        trim.split();
        assert!(trim.cut.can_remove());
        trim.remove_part(&Context::default()); // nothing comes after it, so it is quick
        assert_eq!(trim.cut.kept(), [(0.0, 10.0)]);
        trim.cut.set(Mark::Now, 5.0);
        assert!(!trim.cut.can_remove() && trim.cut.can_split());
    }

    #[test]
    fn the_new_size_follows_the_length() {
        assert_eq!(about_size(181_300_000, 0.25), "45.3 MB");
        assert_eq!(about_size(11_000_000_000, 0.5), "5.5 GB");
    }
}
