//! The window with all your clips: play, trim, shrink, rename or delete them, or make them favorites.
//!
//! It runs as its own program (`hermium.exe --clips`), see `window.rs`.

use crate::clip_grid::{Grid, Row, picture_height};
use crate::clip_list::{self, Known};
use crate::clips::{self, Clip, Filter};
use crate::day::Moment;
use crate::icons::Icon;
use crate::settings::Settings;
use crate::shrink::{self, Progress, Shrunk};
use crate::trim::{self, Picture};
use crate::trim_window::TrimWindow;
use crate::window::{self, Work};
use crate::{file_name, parts, recycle_bin, shell, style};
use eframe::egui::containers::menu::MenuButton;
use eframe::egui::{
    Align, Align2, Button, CentralPanel, Color32, ComboBox, Context, CornerRadius, FontId, Frame,
    Image, Key, Label, Layout, Margin, Memory, Panel, ProgressBar, Rect, Response, RichText, Role,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, TextStyle, TextureHandle, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// The space between the edge of the window and everything in it.
const EDGE: i8 = 24;
/// The space between the edge of a card and its text and buttons.
const CARD_EDGE: f32 = 12.0;
/// The space around the icon and the text of a button on a card. You only see it with the mouse on it.
const BUTTON_EDGE: f32 = 6.0;
/// The height of a button on a card.
const BUTTON: f32 = 28.0;
/// The height of the name of a day, without the space under it.
const DAY_TEXT: f32 = 28.0;
/// The roundness of a card.
const CARD_CORNER: u8 = 8;
/// With less room than this, there is no title at the top.
const NARROW: f32 = 480.0;
/// With less room than this, **Favorites** and **Screenshots** are under the search box.
const TWO_ROWS: f32 = 640.0;
/// The size of the round button with the star.
const STAR: Vec2 = Vec2::splat(28.0);
/// What is behind the length, the star and the play button, so they are easy to read on every picture.
const SHADE: Color32 = Color32::from_black_alpha(190);
/// Which moment of a clip the picture shows, in seconds.
const PICTURE_AT: f64 = 1.0;
/// How often to look for new clips.
const LOOK_AGAIN: Duration = Duration::from_secs(2);
/// How often to draw the progress bar again. Only while a clip is being shrunk.
const MOVE_BAR: Duration = Duration::from_millis(200);

/// What the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Show {
    Clips,
    Favorites,
    Screenshots,
}

/// The choice that shows the clips of every game.
const ALL_GAMES: &str = "All games";

/// Opens the window and waits until it is closed.
pub fn run() -> Result<(), String> {
    let settings = Settings::load().map_err(|e| e.to_string())?;
    let clips = Rc::new(RefCell::new(ClipsWindow::new(settings)));
    let drawn = clips.clone();
    window::run("Hermium clips", [900.0, 720.0], move |ui| {
        drawn.borrow_mut().show(ui);
    })?;
    // Closed while shrinking or trimming? Finish that first, or half a video would stay behind.
    let mut clips = clips.borrow_mut();
    if let Some(trimming) = &mut clips.trimming {
        trimming.finish(); // first, because it also stops the sound
    }
    if let Some(shrinking) = &clips.shrinking {
        shrinking.work.wait();
    }
    Ok(())
}

/// Everything the window remembers while it is open.
struct ClipsWindow {
    settings: Settings,
    /// The newest first.
    clips: Vec<Clip>,
    /// The same for the screenshots. Empty while you don't look at them.
    screenshots: Vec<Clip>,
    /// Which of them to show.
    filter: Filter,
    /// How many bytes of them count for the storage limit. `None` without a limit.
    counted: Option<u64>,
    favorites: HashSet<PathBuf>,
    show: Show,
    /// When we last looked for clips.
    looked: Option<Instant>,
    /// The pictures and lengths of the clips you can see.
    previews: Vec<Preview>,
    /// The picture that is being made right now.
    loading: Option<(Clip, Work<Found>)>,
    /// The clip to shrink as soon as no picture is being made.
    shrink_next: Option<PathBuf>,
    shrinking: Option<Shrinking>,
    /// Whether you can see the card of the clip that is being shrunk. The progress is on there.
    shrinking_seen: bool,
    /// While you trim a clip, this is shown instead of the list.
    trimming: Option<TrimWindow>,
    renaming: Option<Renaming>,
    /// What to tell the person, at the bottom.
    message: String,
    /// The clip you deleted last.
    deleted: Option<Deleted>,
}

/// What FFmpeg found out about a clip. A broken video has no picture or no length.
type Found = (Option<Picture>, Option<Duration>);

/// What a card shows of the video itself.
struct Preview {
    clip: Clip,
    picture: Option<TextureHandle>,
    length: Option<Duration>,
}

/// The clip that is being shrunk.
struct Shrinking {
    clip: PathBuf,
    progress: Arc<Progress>,
    work: Work<Shrunk>,
}

/// A clip in the Recycle Bin.
struct Deleted {
    clip: PathBuf,
    /// What the list of clips said about it.
    known: Known,
    /// What the window said about it. As long as it says that, there is a button to undo it.
    message: String,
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
            screenshots: Vec::new(),
            filter: Filter::default(),
            counted: None,
            favorites: HashSet::new(),
            show: Show::Clips,
            looked: None,
            previews: Vec::new(),
            loading: None,
            shrink_next: None,
            shrinking: None,
            shrinking_seen: false,
            trimming: None,
            renaming: None,
            message: String::new(),
            deleted: None,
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
            self.screenshots = if self.show == Show::Screenshots {
                clips::screenshots(&self.settings.output_folder)
            } else {
                Vec::new()
            };
            let shown = match self.show {
                Show::Screenshots => &self.screenshots,
                Show::Clips | Show::Favorites => &self.clips,
            };
            self.filter.forget_empty_game(shown);
            self.counted = count(&self.settings, &self.clips);
            // If the list can't be read for a moment, keep what we know.
            if let Ok(favorites) = clip_list::favorites(&self.settings.output_folder, &self.clips) {
                self.favorites = favorites;
            }
            self.looked = Some(Instant::now());
        }
        let edge = Frame::side_top_panel(ui.style()).inner_margin(Margin::symmetric(EDGE, 12));
        let card = style::colors(self.settings.look).card;
        Panel::bottom("space")
            .frame(edge.fill(card))
            .show_separator_line(false)
            .show(ui, |ui| self.show_space(ui));
        let shrinking = self.shrinking_clip().filter(|_| !self.shrinking_seen);
        let shrinking = shrinking.map(file_name);
        if shrinking.is_some() || !self.message.is_empty() {
            let message = Panel::bottom("message").frame(edge.fill(card));
            message.show_separator_line(false).show(ui, |ui| {
                if let Some(name) = shrinking {
                    ui.add(Label::new(format!("Shrinking {name}")).truncate());
                    self.show_progress(ui);
                }
                if !self.message.is_empty() {
                    self.show_message(ui);
                }
            });
        }
        Panel::top("filter")
            .frame(edge)
            .show_separator_line(false)
            .show(ui, |ui| self.show_top(ui));
        // No edge on the right, so the scroll bar is at the edge of the window.
        let edge = Frame::central_panel(ui.style()).inner_margin(Margin {
            left: EDGE,
            top: 12,
            ..Margin::ZERO
        });
        let visible = CentralPanel::default()
            .frame(edge)
            .show(ui, |ui| self.show_list(ui))
            .inner;
        let shrinking = self.shrinking_clip();
        self.shrinking_seen = visible.iter().any(|clip| Some(&*clip.path) == shrinking);
        // Forget the pictures you can't see anymore, so they don't pile up in memory.
        self.previews.retain(|seen| visible.contains(&seen.clip));
        self.start_next(ui.ctx(), &visible);
        ui.ctx().request_repaint_after(LOOK_AGAIN);
    }

    /// Draws the cards, and says which clips you can see.
    fn show_list(&mut self, ui: &mut Ui) -> Vec<Clip> {
        let matching = self.all().iter().filter(|clip| {
            let fits = self.show != Show::Favorites || self.favorites.contains(&clip.path);
            fits && self.filter.shows(clip)
        });
        let shown: Vec<Clip> = matching.cloned().collect();
        if shown.is_empty() {
            ui.label(self.nothing_to_show());
        }
        let moments: Vec<_> = shown.iter().map(|clip| Moment::new(clip.saved)).collect();
        let days: Vec<u64> = moments.iter().map(|m| m.map_or(0, |m| m.day)).collect();
        let today = Moment::new(SystemTime::now());
        let mut visible = Vec::new();
        // Draws only the rows you can see, so hundreds of clips are no problem.
        let list = ScrollArea::vertical().auto_shrink(false);
        list.show_viewport(ui, |ui, part| {
            let grid = Grid::new(ui.available_width() - f32::from(EDGE), &days);
            ui.set_height(grid.height);
            let start = ui.max_rect().min.to_vec2();
            for row in grid.visible(part.y_range()) {
                match row {
                    Row::Day { place, clips } => {
                        let name = match (&moments[clips.start], &today) {
                            (Some(moment), Some(today)) => moment.day_name(today),
                            _ => "Some time ago".to_string(),
                        };
                        let count = self.count_of(clips.len());
                        show_day(ui, place.translate(start), &name, &count);
                    }
                    Row::Cards { top, clips } => {
                        for (number, place) in clips.clone().zip(grid.places(*top)) {
                            let (clip, moment) = (&shown[number], moments[number].as_ref());
                            self.show_card(ui, place.translate(start), clip, moment);
                            visible.push(clip.clone());
                        }
                    }
                }
            }
        });
        visible
    }

    /// The clips, or the screenshots while you look at those.
    fn all(&self) -> &[Clip] {
        match self.show {
            Show::Screenshots => &self.screenshots,
            Show::Clips | Show::Favorites => &self.clips,
        }
    }

    /// Like `3 clips`, or `3 screenshots` while you look at those.
    fn count_of(&self, count: usize) -> String {
        let what = match self.show {
            Show::Screenshots => "screenshot",
            Show::Clips | Show::Favorites => "clip",
        };
        number_of(count, what)
    }

    /// Why the list is empty.
    fn nothing_to_show(&self) -> String {
        let (hotkey, screenshot) = (&self.settings.hotkey, &self.settings.screenshot_hotkey);
        match self.show {
            Show::Screenshots if self.screenshots.is_empty() && screenshot.is_empty() => {
                "No screenshots yet. Choose a hotkey for them in the settings.".to_string()
            }
            Show::Screenshots if self.screenshots.is_empty() => {
                format!("No screenshots yet. Press {screenshot} to take one.")
            }
            Show::Screenshots => "No screenshots match your search.".to_string(),
            _ if self.clips.is_empty() => {
                format!("No clips yet. Press {hotkey} during a game to save one.")
            }
            Show::Favorites if self.favorites.is_empty() => {
                "No favorites yet. Click the star on a clip to make it one.".to_string()
            }
            Show::Clips | Show::Favorites => "No clips match your search.".to_string(),
        }
    }

    /// The clip that is being shrunk, or that is next.
    fn shrinking_clip(&self) -> Option<&Path> {
        let now = self.shrinking.as_ref().map(|shrinking| &shrinking.clip);
        now.or(self.shrink_next.as_ref()).map(PathBuf::as_path)
    }

    /// Draws how much room the clips take, and the button for their folder.
    fn show_space(&mut self, ui: &mut Ui) {
        let colors = style::colors(self.settings.look);
        // From right to left, so the bar gets what the button leaves.
        let from_the_right = Layout::right_to_left(Align::Center);
        let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(row, from_the_right, |ui| {
            let folder = &self.settings.output_folder;
            if ui.button("Open folder").clicked() && !shell::open(folder) {
                self.message = "Could not open the folder.".to_string();
            }
            ui.add_space(16.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                let Some(counted) = self.counted else {
                    let all = self.all().iter().map(|clip| clip.size).sum();
                    let count = self.count_of(self.all().len());
                    ui.add_space(6.0); // in the middle of the button's height
                    ui.label(format!("{count}, {}", size(all)));
                    return;
                };
                ui.spacing_mut().item_spacing.y = 6.0;
                let limit = self.settings.storage_limit_gb;
                let text = format!("{} of your {limit} GB limit", size(counted));
                ui.label(RichText::new(text).small()).on_hover_text(
                    "Favorites and clips you renamed don't count. They always stay.",
                );
                let full = part_of(counted, u64::from(limit) * crate::BYTES_PER_GB);
                ui.visuals_mut().extreme_bg_color = colors.background; // the empty part
                let bar = ProgressBar::new(full)
                    .desired_height(6.0)
                    .fill(colors.quiet_text);
                ui.add(bar.desired_width(ui.available_width().min(420.0)));
            });
        });
    }

    /// Draws what there is to tell. After deleting a clip, there is a button to undo that.
    fn show_message(&mut self, ui: &mut Ui) {
        let deleted = self.deleted.as_ref();
        let Some(deleted) = deleted.filter(|deleted| deleted.message == self.message) else {
            ui.label(&self.message);
            return;
        };
        // From right to left, so a long name gets what the button leaves.
        let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
        let from_the_right = Layout::right_to_left(Align::Center);
        let undo = ui.allocate_ui_with_layout(row, from_the_right, |ui| {
            let undo = ui.button("Undo").clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(&self.message).truncate());
            });
            undo
        });
        if !undo.inner {
            return;
        }
        let name = file_name(&deleted.clip);
        self.message = match recycle_bin::restore(&deleted.clip) {
            Ok(()) => {
                clip_list::put_back(&deleted.clip, deleted.known);
                format!("{name} is back.")
            }
            Err(error) => format!("{name} is not back: {error}."),
        };
        self.deleted = None;
        self.looked = None;
    }

    /// Draws how far shrinking is, with a button to cancel it. Nothing if no clip is being shrunk.
    fn show_progress(&mut self, ui: &mut Ui) {
        // A clip that has to wait for a picture first is at 0%.
        let (done, stopping) = match (&self.shrinking, &self.shrink_next) {
            (Some(Shrinking { progress, .. }), _) => (progress.done(), progress.is_cancelled()),
            (None, Some(_)) => (0.0, false),
            (None, None) => return,
        };
        // From right to left, so the bar gets all the space that Cancel leaves.
        let from_the_right = Layout::right_to_left(Align::Center);
        let cancel = ui.horizontal(|ui| {
            ui.with_layout(from_the_right, |ui| {
                let cancel = ui.add_enabled(!stopping, Button::new("Cancel"));
                // Next to the bar, because no text color is easy to read on both of its colors.
                ui.label(format!("{:.0}%", (done * 100.0).floor()));
                ui.add(ProgressBar::new(done).desired_height(8.0));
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

    /// Draws the title, the search box and the list of games at the top.
    fn show_top(&mut self, ui: &mut Ui) {
        let two_rows = ui.available_width() < TWO_ROWS;
        ui.horizontal(|ui| {
            // In a narrow window, the search box needs this room.
            if ui.available_width() >= NARROW {
                ui.label(RichText::new("My clips").heading().strong());
            }
            // From right to left, so the search box gets what is left.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let names = clips::games(self.all());
                let game = &mut self.filter.game;
                let games = ComboBox::from_id_salt("game")
                    .width(160.0)
                    .selected_text(game.as_deref().unwrap_or(ALL_GAMES))
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.selectable_value(game, None, ALL_GAMES);
                        for name in names {
                            ui.selectable_value(game, Some(name.clone()), name);
                        }
                    });
                name_for_screen_readers(&games.response, "Game");
                if !two_rows {
                    self.show_choice(ui, Show::Screenshots, "Screenshots");
                    self.show_choice(ui, Show::Favorites, "Favorites");
                }
                let width = ui.available_width().min(240.0);
                let search = parts::field(&mut self.filter.search, width);
                let search = search.hint_text("Search name or game");
                name_for_screen_readers(&ui.add(search), "Search");
            });
        });
        if two_rows {
            ui.horizontal(|ui| {
                self.show_choice(ui, Show::Favorites, "Favorites");
                self.show_choice(ui, Show::Screenshots, "Screenshots");
            });
        }
    }

    /// Draws a button that shows only those. Clicking it again shows all clips.
    fn show_choice(&mut self, ui: &mut Ui, what: Show, name: &str) {
        let button = Button::selectable(self.show == what, name);
        if ui.add(button.frame_when_inactive(true)).clicked() {
            self.show = if self.show == what { Show::Clips } else { what };
            if self.show == Show::Screenshots {
                self.screenshots = clips::screenshots(&self.settings.output_folder);
            }
            self.looked = None;
        }
    }

    /// Draws one clip: its picture, its name and its buttons.
    fn show_card(&mut self, ui: &mut Ui, place: Rect, clip: &Clip, moment: Option<&Moment>) {
        let colors = style::colors(self.settings.look);
        let chosen = is_chosen(ui, place);
        let color = if chosen {
            colors.card.lerp_to_gamma(colors.raised, 0.6)
        } else {
            colors.card
        };
        ui.painter().rect_filled(place, CARD_CORNER, color);
        let inside = UiBuilder::new().id_salt(&clip.path).max_rect(place);
        let mut card = ui.new_child(inside);
        let picture = vec2(place.width(), picture_height(place.width()));
        let picture = Rect::from_min_size(place.min, picture);
        let play = self.show_picture(&mut card, picture, clip, chosen);
        if play.clicked() && !shell::open(&clip.path) {
            self.message = format!("Could not open {}.", file_name(&clip.path));
        }
        let is_picture = clips::is_picture(&clip.path);
        if !is_picture {
            self.show_star(&mut card, picture, clip, chosen);
        }
        let about = Rect::from_min_max(pos2(place.left(), picture.bottom()), place.max);
        let mut about = card.new_child(UiBuilder::new().max_rect(about.shrink(CARD_EDGE)));
        let ui = &mut about;
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        ui.spacing_mut().button_padding.x = 8.0; // so all buttons fit in a narrow card
        // Like in `parts::card`: fields are darker than the card, and buttons lighter.
        ui.visuals_mut().extreme_bg_color = colors.background;
        let button = &mut ui.visuals_mut().widgets.inactive;
        button.weak_bg_fill = colors.raised;
        button.bg_stroke = Stroke::NONE; // calmer, with so many buttons
        if self.renaming.as_ref().is_some_and(|r| r.clip == clip.path) {
            self.show_renaming(ui);
            return;
        }
        let name = style::thick(&clips::name(&clip.path)).size(15.0);
        ui.add(Label::new(name).truncate());
        let size = size(clip.size);
        let quiet = |text: String| RichText::new(text).small().weak();
        let line = vec2(
            ui.available_width(),
            ui.text_style_height(&TextStyle::Small),
        );
        ui.allocate_ui(line, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(moment) = moment {
                    ui.label(quiet(moment.clock()));
                }
                let text = match &clip.game {
                    Some(game) => format!("{game}, {size}"),
                    None => size,
                };
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(Label::new(quiet(text)).truncate());
                });
            });
        });
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            if self.shrinking_clip() == Some(&*clip.path) {
                self.show_progress(ui);
            } else {
                // A bit wider than the texts, so the icons are right under them.
                let row = ui.max_rect().expand2(vec2(BUTTON_EDGE, 0.0));
                let row = row.with_min_y(row.bottom() - BUTTON);
                let line = Layout::left_to_right(Align::Center);
                let mut ui = ui.new_child(UiBuilder::new().max_rect(row).layout(line));
                if is_picture {
                    self.show_copy(&mut ui, &clip.path, "Copy");
                    self.show_dots(&mut ui, &clip.path);
                } else {
                    self.show_buttons(&mut ui, clip);
                }
            }
        });
    }

    /// Draws the star in the corner of the picture. Clicking it makes the clip a favorite, or not anymore.
    /// An empty star is only there on the `chosen` card.
    fn show_star(&mut self, ui: &mut Ui, picture: Rect, clip: &Clip, chosen: bool) {
        let colors = style::colors(self.settings.look);
        let place = Align2::RIGHT_TOP.anchor_size(picture.right_top() + vec2(-8.0, 8.0), STAR);
        let button = ui.interact(place, ui.scope_id().with("favorite"), Sense::click());
        let favorite = self.favorites.contains(&clip.path);
        let name = format!("Favorite {}", clips::name(&clip.path));
        button.widget_info(|| WidgetInfo::selected(Role::Button, true, favorite, &name));
        let (icon, color, hint) = if favorite {
            let hint = "Favorite. The storage limit never deletes it";
            (Icon::FullStar, colors.success, hint)
        } else {
            (Icon::Star, Color32::WHITE, "Make it a favorite")
        };
        if favorite || chosen {
            let round = place.width() / 2.0;
            ui.painter().circle_filled(place.center(), round, SHADE);
            if button.hovered() || button.has_focus() {
                let line = Stroke::new(2.0, colors.accent);
                ui.painter()
                    .circle_stroke(place.center(), round - 1.0, line);
            }
            let square = Rect::from_center_size(place.center(), Vec2::splat(16.0));
            icon.draw(ui.painter(), square, color);
        }
        if button.on_hover_text(hint).clicked() {
            let (folder, names) = (&self.settings.output_folder, self.settings.names());
            let set = clip_list::set_favorite(folder, &clip.path, !favorite, &names);
            self.message = match set {
                Ok(()) => String::new(),
                Err(error) => format!("Could not change your favorites: {error}."),
            };
            self.looked = None;
        }
    }

    /// Draws the picture of a clip with its length. Clicking it plays the clip. The round play button is
    /// only there on the `chosen` card.
    fn show_picture(&self, ui: &mut Ui, place: Rect, clip: &Clip, chosen: bool) -> Response {
        let colors = style::colors(self.settings.look);
        let play = ui.interact(place, ui.scope_id().with("play"), Sense::click());
        let is_picture = clips::is_picture(&clip.path);
        let verb = if is_picture { "Open" } else { "Play" };
        let name = format!("{verb} {}", clips::name(&clip.path));
        play.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let corner = CornerRadius {
            nw: CARD_CORNER,
            ne: CARD_CORNER,
            ..CornerRadius::ZERO
        };
        ui.painter().rect_filled(place, corner, colors.raised);
        let preview = self.previews.iter().find(|preview| preview.clip == *clip);
        if let Some(picture) = preview.and_then(|preview| preview.picture.as_ref()) {
            Image::new(picture)
                .uv(middle(picture.resolution_vec2(), place.size()))
                .corner_radius(corner)
                .paint_at(ui, place);
        }
        let painter = ui.painter();
        if chosen && !is_picture {
            let (circle, triangle) = if play.hovered() || play.has_focus() {
                (colors.accent, colors.text_on_accent)
            } else {
                (SHADE, Color32::WHITE)
            };
            let center = place.center();
            painter.circle_filled(center, 20.0, circle);
            let corners = [vec2(-5.0, -8.0), vec2(9.0, 0.0), vec2(-5.0, 8.0)];
            let corners = corners.map(|corner| center + corner).to_vec();
            painter.add(Shape::convex_polygon(corners, triangle, Stroke::NONE));
        }
        // FFmpeg says that a screenshot is a very short video.
        let length = preview.and_then(|preview| preview.length);
        if let Some(length) = length.filter(|_| !is_picture) {
            let font = FontId::proportional(12.0);
            let text = painter.layout_no_wrap(minutes(length), font, Color32::WHITE);
            let size = text.size() + vec2(12.0, 6.0);
            let badge = Align2::RIGHT_BOTTOM.anchor_size(place.max - vec2(8.0, 8.0), size);
            painter.rect_filled(badge, 4.0, SHADE);
            painter.galley(badge.min + vec2(6.0, 3.0), text, Color32::WHITE);
        }
        if play.has_focus() {
            let line = Stroke::new(2.0, colors.accent);
            painter.rect_stroke(place, corner, line, StrokeKind::Inside);
        }
        play
    }

    fn show_buttons(
        &mut self,
        ui: &mut Ui,
        Clip {
            path: clip, size, ..
        }: &Clip,
    ) {
        let spacing = ui.spacing_mut();
        spacing.item_spacing.x = 2.0;
        spacing.interact_size.y = BUTTON;
        spacing.button_padding.x = BUTTON_EDGE;
        // Trimming and shrinking both need memory, so only one at a time.
        let free = self.shrinking.is_none() && self.shrink_next.is_none();
        let busy = "Wait until shrinking is done";
        let hint = "Cut off the start or the end, or take out a part";
        let trim = ui.add_enabled_ui(free, |ui| {
            parts::calm_button(ui, Icon::Scissors, "Trim", hint)
        });
        let trim = trim.inner;
        if trim.on_disabled_hover_text(busy).clicked() {
            self.message.clear();
            match TrimWindow::open(clip.clone()) {
                Ok(window) => self.trimming = Some(window),
                Err(error) => self.message = format!("Can't trim this clip: {error}"),
            }
        }
        if shrink::fits(*size, self.settings.upload_limit_mb) {
            self.show_copy(ui, clip, "Copy for Discord");
        } else {
            let hint = "Makes a smaller copy that you can send in a chat";
            let shrink = ui.add_enabled_ui(free, |ui| {
                parts::calm_button(ui, Icon::Shrink, "Shrink for Discord", hint)
            });
            let shrink = shrink.inner;
            if shrink.on_disabled_hover_text(busy).clicked() {
                self.message.clear();
                self.shrink_next = Some(clip.clone());
            }
        }
        self.show_dots(ui, clip);
    }

    /// Draws the button that copies the file.
    fn show_copy(&mut self, ui: &mut Ui, file: &Path, text: &str) {
        let hint = "Copies the file. Then press Ctrl+V in a chat.";
        if parts::calm_button(ui, Icon::Share, text, hint).clicked() {
            self.message = if shell::copy(file) {
                format!("Copied {}. Press Ctrl+V in Discord.", file_name(file))
            } else {
                format!("Could not copy {}. Please try again.", file_name(file))
            };
        }
    }

    /// Draws the three dots on the right, with a menu behind them.
    fn show_dots(&mut self, ui: &mut Ui, clip: &Path) {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let dots = Button::new("•••").frame_when_inactive(false);
            let (more, _) = MenuButton::from_button(dots).ui(ui, |ui| self.show_more(ui, clip));
            let name = format!("More for {}", clips::name(clip));
            name_for_screen_readers(&more, &name);
        });
    }

    /// Draws the menu behind the three dots.
    fn show_more(&mut self, ui: &mut Ui, clip: &Path) {
        if ui.button("Rename").clicked() {
            self.message.clear();
            self.renaming = Some(Renaming {
                clip: clip.to_path_buf(),
                name: clips::name(clip),
                is_new: true,
            });
        }
        if ui.button("Show in folder").clicked() {
            self.message = if shell::show_in_folder(clip) {
                String::new()
            } else {
                format!("Could not show {}.", file_name(clip))
            };
        }
        ui.separator();
        let delete = ui.button(style::danger(ui, "Delete"));
        if delete
            .on_hover_text("Moves it to the Recycle Bin")
            .clicked()
        {
            self.message = if shell::recycle(clip) {
                let message = format!("{} is in the Recycle Bin.", file_name(clip));
                self.deleted = Some(Deleted {
                    clip: clip.to_path_buf(),
                    known: clip_list::forget(clip), // so it stays if you take it out yourself
                    message: message.clone(),
                });
                message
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
        let typed = ui.add(parts::field(&mut renaming.name, f32::INFINITY));
        name_for_screen_readers(&typed, "New name");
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
            let (picture, length) = result.unwrap_or_default();
            self.previews.push(Preview {
                clip: clip.clone(),
                picture: picture.map(|picture| picture.load(window)),
                length,
            });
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
        let is_ready = |clip: &&Clip| self.previews.iter().any(|seen| seen.clip == **clip);
        if let Some(clip) = visible.iter().find(|clip| !is_ready(clip)) {
            let path = clip.path.clone();
            let scaling = window.pixels_per_point();
            let work = Work::start(window, move || {
                let picture = trim::picture(&path, PICTURE_AT, scaling).ok();
                Ok::<Found, String>((picture, shrink::length(&path).ok()))
            });
            self.loading = Some((clip.clone(), work));
        }
    }
}

/// Whether the mouse is on this card, or the keyboard is at something on it.
fn is_chosen(ui: &Ui, card: Rect) -> bool {
    let focused = ui.memory(Memory::focused);
    let focused = focused.and_then(|id| ui.ctx().read_response(id));
    // Only the part you can see: the search box can be above a card that is scrolled under it.
    let seen = card.intersect(ui.clip_rect());
    let keyboard = focused.is_some_and(|button| seen.contains(button.rect.center()));
    keyboard || ui.rect_contains_pointer(card)
}

/// Draws the name of a day and how many clips it has.
fn show_day(ui: &mut Ui, place: Rect, name: &str, count: &str) {
    let place = place.with_max_y(place.top() + DAY_TEXT);
    let line = Layout::left_to_right(Align::Center);
    let inside = UiBuilder::new().max_rect(place).layout(line);
    let mut ui = ui.new_child(inside);
    ui.label(style::thick(name).size(16.0));
    ui.weak(count);
}

/// Like `1 clip` or `3 screenshots`.
fn number_of(count: usize, what: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {what}{s}")
}

/// How many bytes of `clips` count for the storage limit. `None` if there is no limit, or if the
/// list of clips can't be read.
fn count(settings: &Settings, clips: &[Clip]) -> Option<u64> {
    if settings.storage_limit_gb == 0 {
        return None;
    }
    clip_list::counted(&settings.output_folder, clips, &settings.names()).ok()
}

/// How big a part `bytes` are of `limit`, from 0 to 1.
fn part_of(bytes: u64, limit: u64) -> f32 {
    let thousandths = bytes.saturating_mul(1000) / limit.max(1);
    f32::from(u16::try_from(thousandths.min(1000)).unwrap_or(1000)) / 1000.0
}

/// Tells screen readers what this is for, when no text next to it says so.
fn name_for_screen_readers(response: &Response, name: &str) {
    let window = &response.ctx;
    window.accesskit_node_builder(response.id, |node| node.set_label(name));
}

/// The part of a picture of size `picture` that fills `place`: the middle, with a bit cut off if the
/// shapes are different. From 0 to 1, like the graphics card wants it.
fn middle(picture: Vec2, place: Vec2) -> Rect {
    let scale = (place / picture).max_elem();
    Rect::from_center_size(pos2(0.5, 0.5), place / (picture * scale))
}

/// Like `0:30` or `1:02:05`.
fn minutes(length: Duration) -> String {
    let seconds = (length.as_millis() + 500) / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours == 0 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

/// Like `12.3 MB` or `37.8 GB`. A MB is a million bytes, like for the limit of Discord. A GB is as big as
/// in the storage limit.
fn size(bytes: u64) -> String {
    let (tenths, unit) = if bytes < crate::BYTES_PER_GB {
        (bytes / 100_000, "MB")
    } else {
        (bytes.saturating_mul(10) / crate::BYTES_PER_GB, "GB")
    };
    format!("{}.{} {unit}", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_sizes_are_easy_to_read() {
        let minutes = |seconds| minutes(Duration::from_secs_f64(seconds));
        assert_eq!(minutes(4.2), "0:04");
        assert_eq!(minutes(29.97), "0:30");
        assert_eq!(minutes(120.4), "2:00");
        assert_eq!(minutes(3725.0), "1:02:05");
        assert_eq!(size(19_960_000), "19.9 MB");
        assert_eq!(size(50_000), "0.0 MB");
        assert_eq!(size(1_073_741_823), "1073.7 MB");
        assert_eq!(size(50 * crate::BYTES_PER_GB), "50.0 GB");
        assert_eq!(number_of(1, "clip"), "1 clip");
        assert_eq!(number_of(0, "screenshot"), "0 screenshots");
    }

    #[test]
    fn the_storage_bar_never_goes_over_the_end() {
        assert_eq!(part_of(0, 50), 0.0);
        assert_eq!(part_of(25, 50), 0.5);
        assert_eq!(part_of(80, 50), 1.0); // until the next saved clip makes room
        assert_eq!(part_of(5, 0), 1.0);
    }

    #[test]
    fn a_picture_fills_its_place_without_stretching() {
        let place = vec2(160.0, 90.0);
        assert_eq!(
            middle(vec2(320.0, 180.0), place),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
        );
        // An ultrawide clip loses some of its left and right.
        let wide = middle(vec2(640.0, 180.0), place);
        assert_eq!(wide, Rect::from_min_max(pos2(0.25, 0.0), pos2(0.75, 1.0)));
        // A clip that is too high loses some of its top and bottom.
        let high = middle(vec2(160.0, 180.0), place);
        assert_eq!(high, Rect::from_min_max(pos2(0.0, 0.25), pos2(1.0, 0.75)));
    }
}
