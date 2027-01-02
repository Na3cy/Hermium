//! The timeline of the Trim window: how loud the clip is, the part you keep, and where you are.

use crate::icons::Icon;
use crate::pieces::{self, Piece, Pieces};
use crate::style;
use crate::trim::Bookmark;
use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, EventFilter, InputState, Key, PointerButton, Pos2,
    Rect, Response, Role, Sense, Stroke, StrokeKind, TextStyle, Ui, Vec2, WidgetInfo, pos2, vec2,
};

/// The shortest clip you can make, in seconds.
pub const SHORTEST: f64 = 0.5;
/// How high the part with the sound wave is.
const HEIGHT: f32 = 76.0;
/// How wide the two handles are. You can grab them a bit next to it too.
const HANDLE: f32 = 12.0;
/// The room for the times under the timeline.
const TIMES: f32 = 36.0;
/// How big a bookmark is. It is at the top of the timeline.
const BOOKMARK: f32 = 20.0;
/// The thin bar between the timeline and the times. It shows which part you see when zoomed in.
const BAR: f32 = 6.0;
/// The most you can zoom in: until you see this many seconds, but not more often than this.
const CLOSEST: f64 = 3.0;
const MOST_STEPS: usize = 10;
/// How far the arrow keys go, and the page keys, in seconds.
const STEP: f64 = 0.1;
const BIG_STEP: f64 = 5.0;
const KEYS: [(Key, f64); 4] = [
    (Key::ArrowLeft, -STEP),
    (Key::ArrowRight, STEP),
    (Key::PageDown, -BIG_STEP),
    (Key::PageUp, BIG_STEP),
];

/// What you can move on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    Start,
    End,
    /// The picture you see now.
    Now,
}

/// The part of a clip to keep, and the moment you are looking at. All in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub length: f64,
    pub start: f64,
    pub end: f64,
    pub now: f64,
    /// What **Split** and **Remove part** did.
    pub pieces: Pieces,
}

impl Cut {
    /// Keeps the whole clip.
    pub fn new(length: f64) -> Cut {
        Cut {
            length,
            start: 0.0,
            end: length,
            now: 0.0,
            pieces: Pieces::new(length),
        }
    }

    pub fn get(&self, mark: Mark) -> f64 {
        match mark {
            Mark::Start => self.start,
            Mark::End => self.end,
            Mark::Now => self.now,
        }
    }

    /// Moves something as close to `to` as it can go. You see the picture of what you move.
    pub fn set(&mut self, mark: Mark, to: f64) {
        match mark {
            Mark::Start => self.start = to.min(self.end - SHORTEST).max(0.0),
            Mark::End => self.end = to.max(self.start + SHORTEST).min(self.length),
            Mark::Now => self.now = to.clamp(0.0, self.length),
        }
        self.now = self.get(mark);
    }

    /// The pieces between the start and the end.
    pub fn pieces(&self) -> Vec<Piece> {
        self.pieces.between(self.start, self.end)
    }

    /// The piece with the white line in it.
    pub fn piece_now(&self) -> Option<Piece> {
        let mut pieces = self.pieces().into_iter().rev();
        pieces.find(|piece| (piece.from..=piece.to).contains(&self.now))
    }

    /// The parts of the new clip, from and to in seconds.
    pub fn kept(&self) -> Vec<(f64, f64)> {
        pieces::kept(&self.pieces())
    }

    /// How long the new clip gets.
    pub fn new_length(&self) -> f64 {
        self.kept().iter().map(|(from, to)| to - from).sum()
    }

    /// Whether the white line is in a piece you keep, and not too close to its ends.
    pub fn can_split(&self) -> bool {
        self.piece_now().is_some_and(|piece| {
            let shorter = (self.now - piece.from).min(piece.to - self.now);
            !piece.gone && shorter >= SHORTEST - 1e-9
        })
    }

    /// Whether the piece with the white line in it can be taken out. The last one has to stay.
    pub fn can_remove(&self) -> bool {
        let others = self.pieces().iter().filter(|piece| !piece.gone).count() > 1;
        others && self.piece_now().is_some_and(|piece| !piece.gone)
    }
}

/// The part of the clip that you see on the timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    length: f64,
    /// How often you zoomed in. Each time shows half as much.
    step: usize,
    /// The first moment you see, in seconds.
    from: f64,
    /// The last moment the timeline made sure that you see it.
    seen: f64,
}

impl View {
    /// Shows the whole clip.
    pub fn new(length: f64) -> View {
        View {
            length,
            step: 0,
            from: 0.0,
            seen: 0.0,
        }
    }

    /// How often you can zoom in.
    pub fn steps(&self) -> usize {
        (1..=MOST_STEPS)
            .take_while(|step| self.length / times_bigger(*step) >= CLOSEST)
            .count()
    }

    pub fn can_zoom_in(&self) -> bool {
        self.step < self.steps()
    }

    pub fn is_whole(&self) -> bool {
        self.step == 0
    }

    /// Like `4×`.
    pub fn name(&self) -> String {
        format!("{}×", times_bigger(self.step))
    }

    /// Shows half as much, with this moment in the middle.
    pub fn zoom_in(&mut self, now: f64) {
        self.zoom((self.step + 1).min(self.steps()), now);
    }

    /// Shows twice as much.
    pub fn zoom_out(&mut self, now: f64) {
        self.zoom(self.step.saturating_sub(1), now);
    }

    pub fn show_all(&mut self) {
        self.zoom(0, 0.0);
    }

    fn zoom(&mut self, step: usize, now: f64) {
        self.step = step;
        self.go_to(now - self.span() / 2.0);
    }

    /// How many seconds you see.
    fn span(&self) -> f64 {
        self.length / times_bigger(self.step)
    }

    /// Starts at this moment, or as close to it as it can.
    fn go_to(&mut self, from: f64) {
        self.from = from.clamp(0.0, self.length - self.span());
    }

    /// Moves along if this is a new moment and you don't see it, like while the clip is playing.
    fn follow(&mut self, now: f64) {
        if (now - self.seen).abs() < 1e-9 {
            return; // or you couldn't look at another part
        }
        self.seen = now;
        if now > self.from + self.span() {
            self.go_to(now - self.span() * 0.1);
        } else if now < self.from {
            self.go_to(now - self.span() * 0.5);
        }
    }

    /// Where a moment is on the timeline. It can be outside of what you see.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a place in a window doesn't need more"
    )]
    fn to_x(&self, line: Rect, at: f64) -> f32 {
        line.left() + line.width() * ((at - self.from) / self.span().max(0.01)) as f32
    }

    /// The moment at this place, in steps of a tenth of a second, like the times you see.
    fn to_seconds(&self, line: Rect, place: Pos2) -> f64 {
        let part = f64::from((place.x - line.left()) / line.width().max(1.0));
        round(self.from + part.clamp(0.0, 1.0) * self.span())
    }
}

/// How many times bigger everything is after zooming in this often.
fn times_bigger(step: usize) -> f64 {
    f64::from(1_u32 << step.min(MOST_STEPS))
}

/// What someone did with the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Did {
    Moved,
    /// Pressed the space bar on it, to play or pause.
    Space,
}

/// The moment of the next bookmark after `now`. After the last one, it starts again with the first.
pub fn next_bookmark(bookmarks: &[Bookmark], now: f64) -> Option<f64> {
    let mut moments = bookmarks.iter().map(|bookmark| round(bookmark.at));
    let first = moments.clone().next();
    moments.find(|at| *at > now + STEP / 2.0).or(first)
}

/// Draws the timeline. `wave` comes from `wave.rs`: how loud the clip is, for each step of `view`.
pub fn show(
    ui: &mut Ui,
    cut: &mut Cut,
    view: &mut View,
    wave: &[Vec<f32>],
    bookmarks: &[Bookmark],
) -> Option<Did> {
    let before = cut.clone();
    let size = vec2(ui.available_width(), HEIGHT + TIMES);
    let (all, _) = ui.allocate_exact_size(size, Sense::hover());
    // A handle at the start or the end of the clip needs room next to the line.
    let mut line = all.shrink2(vec2(HANDLE, 0.0));
    line.set_height(HEIGHT);
    show_bar(ui, line, view);
    draw_times(ui, line, view);

    // Zoomed in, a part of it is outside. You can't see or grab that part.
    let whole_window = ui.clip_rect();
    let seen = Rect::from_x_y_ranges(all.x_range().expand(2.0), line.y_range().expand(4.0));
    ui.set_clip_rect(seen.intersect(whole_window));

    // The handles come later, so they are on top of the rest.
    let now = move_mark(ui, line, view, cut, Mark::Now, line);
    let marked = click_bookmarks(ui, line, view, cut, bookmarks);
    let handle = |view: &View, cut: &Cut, mark| {
        let x = view.to_x(line, cut.get(mark));
        let place = Rect::from_min_size(pos2(x, line.top()), vec2(HANDLE, HEIGHT));
        match mark {
            Mark::Start => place.translate(vec2(-HANDLE, 0.0)),
            _ => place,
        }
    };
    let grabbed = [Mark::Start, Mark::End].map(|mark| {
        let place = handle(view, cut, mark).expand2(vec2(4.0, 0.0));
        let grabbed = move_mark(ui, line, view, cut, mark, place);
        grabbed.on_hover_cursor(CursorIcon::ResizeHorizontal)
    });

    let chosen = now.has_focus() || grabbed.iter().any(Response::has_focus);
    let space = chosen && ui.input(|input| input.key_pressed(Key::Space));

    view.follow(cut.now);
    let view = &*view;
    let handle = |mark| handle(view, cut, mark);
    let pieces = cut.pieces();
    let now = cut.piece_now().filter(|_| pieces.len() > 1);
    draw_wave(
        ui,
        line,
        view,
        (&pieces, now),
        cut.length,
        wave.get(view.step),
    );
    draw_pieces(ui, line, view, &pieces);
    draw_bookmarks(ui, line, &marked);
    draw_handles(ui, [Mark::Start, Mark::End].map(handle), &grabbed);
    let now = view.to_x(line, cut.now);
    let place = Rect::from_center_size(pos2(now, line.center().y), vec2(2.0, HEIGHT + 8.0));
    ui.painter()
        .rect_filled(place, 1.0, ui.visuals().text_color());
    ui.set_clip_rect(whole_window);
    if *cut == before {
        space.then_some(Did::Space)
    } else {
        Some(Did::Moved)
    }
}

/// Whether someone may be in the middle of moving something, with the mouse or the keyboard.
pub fn is_moving(input: &InputState) -> bool {
    input.pointer.any_down() || KEYS.iter().any(|(key, _)| input.key_down(*key))
}

/// Moves a mark with the mouse or the keyboard. `place` is where you can grab it.
fn move_mark(
    ui: &mut Ui,
    line: Rect,
    view: &View,
    cut: &mut Cut,
    mark: Mark,
    place: Rect,
) -> Response {
    let id = ui.scope_id().with(mark);
    let grabbed = ui.interact(place, id, Sense::click_and_drag());
    // A quick click can be over before the next drawing, so ask for that too.
    if (grabbed.is_pointer_button_down_on() || grabbed.clicked())
        && let Some(mouse) = grabbed.interact_pointer_pos()
    {
        let to = view.to_seconds(line, mouse);
        if (to - cut.get(mark)).abs() > 1e-9 {
            cut.set(mark, to);
        }
        grabbed.request_focus();
    }
    if grabbed.has_focus() {
        // Or the arrow keys would go to the next button.
        let keys = EventFilter {
            horizontal_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, keys));
        for (key, step) in KEYS {
            let times = ui
                .input_mut(|input| input.count_and_consume_key(eframe::egui::Modifiers::NONE, key));
            for _ in 0..times {
                cut.set(mark, round(cut.get(mark) + step));
            }
        }
    }
    let name = match mark {
        Mark::Start => "Start of the new clip, in seconds",
        Mark::End => "End of the new clip, in seconds",
        Mark::Now => "The picture you see now, in seconds",
    };
    let value = cut.get(mark);
    grabbed.widget_info(|| WidgetInfo::slider(true, value, name));
    grabbed
}

/// Goes to a bookmark when you click it. Returns the ones you can see.
fn click_bookmarks(
    ui: &Ui,
    line: Rect,
    view: &View,
    cut: &mut Cut,
    bookmarks: &[Bookmark],
) -> Vec<Response> {
    let mut seen = Vec::new();
    for (number, bookmark) in bookmarks.iter().enumerate() {
        let x = view.to_x(line, bookmark.at);
        if !line.x_range().contains(x) {
            continue;
        }
        let place = pos2(x, line.top() + 2.0 + BOOKMARK / 2.0);
        let place = Rect::from_center_size(place, Vec2::splat(BOOKMARK));
        let id = ui.scope_id().with(("bookmark", number));
        let mark = ui.interact(place, id, Sense::click());
        let name = format!("{}, {}", bookmark.name, time(bookmark.at));
        mark.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        if mark.clicked() {
            cut.set(Mark::Now, round(bookmark.at));
        }
        if mark.clicked_by(PointerButton::Primary) {
            mark.surrender_focus(); // so the space bar plays from here
        }
        seen.push(mark.on_hover_text(format!("{name} (B for the next one)")));
    }
    seen
}

fn draw_bookmarks(ui: &Ui, line: Rect, marked: &[Response]) {
    let visuals = ui.visuals();
    let painter = ui.painter();
    for mark in marked {
        let x = mark.rect.center().x;
        let chosen = mark.hovered() || mark.has_focus();
        let color = if chosen {
            visuals.selection.bg_fill
        } else {
            visuals.text_color()
        };
        painter.vline(x, line.y_range(), Stroke::new(1.0, color));
        painter.rect_filled(mark.rect, 4.0, visuals.panel_fill);
        Icon::Bookmark.draw(painter, mark.rect.shrink(3.0), color);
    }
}

/// How loud the clip is. What you don't keep is darker. `now` is the piece that the tools are for.
fn draw_wave(
    ui: &Ui,
    line: Rect,
    view: &View,
    (pieces, now): (&[Piece], Option<Piece>),
    length: f64,
    wave: Option<&Vec<f32>>,
) {
    let visuals = ui.visuals();
    let (kept, gone) = (visuals.weak_text_color(), visuals.window_stroke.color);
    let painter = ui.painter().with_clip_rect(line.intersect(ui.clip_rect()));
    painter.rect_filled(line, CornerRadius::same(4), visuals.window_fill);
    if let Some(now) = now {
        let place = place_of(line, view, now);
        painter.rect_filled(place, 0.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let Some(wave) = wave else {
        painter.hline(line.x_range(), line.center().y, Stroke::new(1.0, gone));
        return;
    };
    let (left, right) = (view.to_x(line, 0.0), view.to_x(line, length));
    let step = (right - left) / count(wave.len());
    let bright: Vec<Rect> = pieces
        .iter()
        .filter(|piece| !piece.gone)
        .map(|piece| place_of(line, view, *piece))
        .collect();
    for (number, loud) in wave.iter().enumerate() {
        let x = left + (count(number) + 0.5) * step;
        if !line.x_range().expand(step).contains(x) {
            continue;
        }
        let height = (loud * (HEIGHT - 16.0)).max(2.0);
        let bar = Rect::from_center_size(pos2(x, line.center().y), vec2(step * 0.6, height));
        let color = if bright.iter().any(|place| place.x_range().contains(x)) {
            kept
        } else {
            gone
        };
        painter.rect_filled(bar, 1.0, color);
    }
}

fn place_of(line: Rect, view: &View, piece: Piece) -> Rect {
    let (from, to) = (view.to_x(line, piece.from), view.to_x(line, piece.to));
    Rect::from_x_y_ranges(from..=to, line.y_range())
}

/// A green line above and below what you keep, and one where you split the clip. What you took out is
/// almost gone.
fn draw_pieces(ui: &Ui, line: Rect, view: &View, pieces: &[Piece]) {
    let visuals = ui.visuals();
    let green = visuals.selection.bg_fill;
    let painter = ui.painter();
    for piece in pieces {
        let place = place_of(line, view, *piece);
        if piece.gone {
            painter.rect_filled(place, 0.0, visuals.panel_fill.gamma_multiply(0.8));
            let font = TextStyle::Small.resolve(ui.style());
            let color = visuals.weak_text_color();
            let text = painter.layout_no_wrap("Removed".to_string(), font, color);
            if text.size().x + 16.0 < place.width() {
                painter.galley(place.min + vec2(8.0, 6.0), text, color);
            }
        } else {
            for y in [place.top() + 1.0, place.bottom() - 1.0] {
                painter.hline(place.x_range(), y, Stroke::new(2.0, green));
            }
        }
    }
    for piece in pieces.iter().skip(1) {
        let x = view.to_x(line, piece.from);
        painter.vline(x, line.y_range(), Stroke::new(4.0, green));
    }
}

/// A green handle at both ends of the new clip.
fn draw_handles(ui: &Ui, [start, end]: [Rect; 2], grabbed: &[Response; 2]) {
    let accent = ui.visuals().selection;
    let painter = ui.painter();
    let (left, right) = (
        CornerRadius {
            nw: 6,
            sw: 6,
            ..CornerRadius::ZERO
        },
        CornerRadius {
            ne: 6,
            se: 6,
            ..CornerRadius::ZERO
        },
    );
    for ((place, corners), handle) in [(start, left), (end, right)].into_iter().zip(grabbed) {
        painter.rect_filled(place, corners, accent.bg_fill);
        let grip = Rect::from_center_size(place.center(), vec2(2.0, 18.0));
        painter.rect_filled(grip, 1.0, accent.stroke.color);
        if handle.has_focus() {
            let line = Stroke::new(2.0, ui.visuals().text_color());
            painter.rect_stroke(place, corners, line, StrokeKind::Outside);
        }
    }
}

/// The bar that shows which part of the clip you see. Drag it to see another part.
fn show_bar(ui: &mut Ui, line: Rect, view: &mut View) {
    if view.is_whole() {
        return;
    }
    let place = Rect::from_min_size(line.left_bottom() + vec2(0.0, 7.0), vec2(line.width(), BAR));
    let visuals = ui.visuals();
    let (back, front) = (visuals.window_fill, visuals.weak_text_color());
    // Not for the Tab key: with the keyboard, the timeline moves along with what you do.
    let id = ui.scope_id().with("the part you see");
    let bar = ui.interact(
        place.expand2(vec2(0.0, 4.0)),
        id,
        Sense::CLICK | Sense::DRAG,
    );
    let seconds = |x: f32| f64::from(x / line.width().max(1.0)) * view.length;
    if let Some(mouse) = bar.interact_pointer_pos() {
        let at = seconds(mouse.x - line.left());
        let pressed = ui.input(|input| input.pointer.any_pressed()) || bar.clicked();
        if pressed && !(view.from..=view.from + view.span()).contains(&at) {
            view.go_to(at - view.span() / 2.0);
        } else if bar.dragged() {
            view.go_to(view.from + seconds(bar.drag_delta().x));
        }
    }
    let seen = |part: f64| place.left() + place.width() * to_f32(part / view.length);
    let (from, to) = (seen(view.from), seen(view.from + view.span()));
    let to = to.max(from + BAR); // so you can always see and grab it
    ui.painter().rect_filled(place, BAR / 2.0, back);
    let part = Rect::from_x_y_ranges(from..=to, place.y_range());
    ui.painter().rect_filled(part, BAR / 2.0, front);
}

/// Five times under the timeline, from the first to the last moment you see.
fn draw_times(ui: &Ui, line: Rect, view: &View) {
    let font = TextStyle::Small.resolve(ui.style());
    let color = ui.visuals().weak_text_color();
    let moment = |part: f64| view.from + view.span() * part;
    // With tenths for all of them, or for none.
    let whole = |part| time(moment(part)).ends_with(".0");
    let short = [0.0, 0.25, 0.5, 0.75, 1.0].into_iter().all(whole);
    for (part, side) in [
        (0.0, Align2::LEFT_BOTTOM),
        (0.25, Align2::CENTER_BOTTOM),
        (0.5, Align2::CENTER_BOTTOM),
        (0.75, Align2::CENTER_BOTTOM),
        (1.0, Align2::RIGHT_BOTTOM),
    ] {
        let at = moment(part);
        let text = if short { short_time(at) } else { time(at) };
        let place = pos2(view.to_x(line, at), line.bottom() + TIMES);
        ui.painter().text(place, side, text, font.clone(), color);
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a place in a window doesn't need more"
)]
fn to_f32(number: f64) -> f32 {
    number as f32
}

/// In steps of a tenth of a second.
pub fn round(seconds: f64) -> f64 {
    (seconds * 10.0).round() / 10.0
}

#[expect(clippy::cast_precision_loss, reason = "never that many")]
fn count(number: usize) -> f32 {
    number as f32
}

/// Like `1:05.3` for 65.3 seconds.
pub fn time(seconds: f64) -> String {
    let seconds = round(seconds); // first, or 59.96 would become 0:60.0
    let minutes = (seconds / 60.0).floor();
    format!("{minutes}:{:04.1}", seconds - minutes * 60.0)
}

/// Like `time`, without the tenths if there are none.
fn short_time(seconds: f64) -> String {
    let time = time(seconds);
    time.strip_suffix(".0").map_or(time.clone(), String::from)
}

/// The seconds for a time that someone typed, like `1:05.3` or `65,3`.
pub fn read_time(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    let (minutes, seconds) = text.split_once(':').unwrap_or(("0", &text));
    let only_digits = |text: &str| text.chars().all(|c| c.is_ascii_digit() || c == '.');
    if !only_digits(minutes) || !only_digits(seconds) {
        return None; // Rust also reads "inf" and "1e5" as numbers
    }
    let minutes: u32 = minutes.parse().ok()?;
    let seconds: f64 = seconds.parse().ok()?;
    Some(f64::from(minutes) * 60.0 + seconds)
}

/// A line with a moment on the picture, like `0:05.0 of 0:30.0`.
pub fn draw_moment(ui: &Ui, picture: Rect, cut: &Cut) {
    let text = format!("{} of {}", time(cut.now), time(cut.length));
    let font = style::thick_font(13.0);
    let painter = ui.painter();
    let text = painter.layout_no_wrap(text, font, Color32::WHITE);
    let size = text.size() + vec2(16.0, 8.0);
    let place = Align2::LEFT_BOTTOM.anchor_size(picture.left_bottom() + vec2(10.0, -10.0), size);
    painter.rect_filled(place, 4.0, Color32::from_black_alpha(190));
    painter.galley(place.min + vec2(8.0, 4.0), text, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_easy_to_read() {
        assert_eq!(time(5.0), "0:05.0");
        assert_eq!(time(65.34), "1:05.3");
        assert_eq!(time(59.96), "1:00.0");
        assert_eq!(short_time(30.0), "0:30");
        assert_eq!(short_time(7.5), "0:07.5");
    }

    #[test]
    fn you_can_type_a_time_in_a_few_ways() {
        for text in ["1:05.3", " 65.3 ", "65,3", "0:65.3"] {
            assert_eq!(read_time(text), Some(65.3), "{text}");
        }
        for text in ["", ":", "abc", "-5", "1:", "inf", "1e5", "1:2:3", "NaN"] {
            assert_eq!(read_time(text), None, "{text}");
        }
        for seconds in [0.0, 5.0, 65.3, 3725.9] {
            assert_eq!(read_time(&time(seconds)), Some(seconds));
        }
    }

    #[test]
    fn the_start_stays_before_the_end() {
        let mut cut = Cut::new(30.0);
        cut.set(Mark::End, 10.0);
        cut.set(Mark::Start, 20.0);
        assert_eq!((cut.start, cut.end, cut.now), (9.5, 10.0, 9.5));
        cut.set(Mark::End, 2.0);
        assert_eq!((cut.end, cut.now), (10.0, 10.0));
        cut.set(Mark::Now, 99.0); // you can look at what you don't keep
        assert_eq!((cut.start, cut.end, cut.now), (9.5, 10.0, 30.0));

        let mut tiny = Cut::new(0.2); // shorter than the shortest one you can make
        tiny.set(Mark::Start, 0.1);
        tiny.set(Mark::End, 0.1);
        assert_eq!((tiny.start, tiny.end), (0.0, 0.2));
    }

    #[test]
    fn the_next_bookmark_is_the_first_one_after_the_last() {
        let bookmarks = [5.04, 9.0].map(|at| Bookmark {
            at,
            name: String::new(),
        });
        assert_eq!(next_bookmark(&bookmarks, 0.0), Some(5.0));
        assert_eq!(next_bookmark(&bookmarks, 5.0), Some(9.0)); // not the same one again
        assert_eq!(next_bookmark(&bookmarks, 9.0), Some(5.0));
        assert_eq!(next_bookmark(&[], 3.0), None);
    }

    #[test]
    fn a_click_on_a_bookmark_goes_there() {
        use eframe::egui::{Context, Event, Modifiers, RawInput};
        let window = Context::default();
        let (mut cut, mut view) = (Cut::new(30.0), View::new(30.0));
        let bookmarks = [Bookmark {
            at: 15.04,
            name: "Bookmark 1".to_string(),
        }];
        let mut did = Vec::new();
        let mut line = Rect::ZERO;
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for step in 0..4 {
            // A bit next to the middle of the bookmark, where the timeline itself has another moment.
            let pos = pos2(line.center().x + 7.0, line.top() + 10.0);
            let events = match step {
                1 => vec![Event::PointerMoved(pos)],
                2 => vec![button(pos, true)],
                3 => vec![button(pos, false)],
                _ => Vec::new(),
            };
            let input = RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 300.0))),
                ..RawInput::default()
            };
            let drawn = window.run_ui(input, |ui| {
                line = ui.available_rect_before_wrap();
                did.extend(show(ui, &mut cut, &mut view, &[], &bookmarks));
            });
            drawn.drop_without_applying_deltas();
        }
        // Pressing moves the white line to the mouse, and letting go to the bookmark.
        assert_eq!((cut.now, did), (15.0, vec![Did::Moved; 2]));
    }

    #[test]
    fn a_place_on_the_timeline_is_a_moment() {
        let line = Rect::from_min_size(pos2(100.0, 0.0), vec2(600.0, HEIGHT));
        let mut view = View::new(30.0);
        assert_eq!(view.to_seconds(line, pos2(400.0, 5.0)), 15.0);
        assert_eq!(view.to_seconds(line, pos2(0.0, 5.0)), 0.0);
        assert_eq!(view.to_seconds(line, pos2(900.0, 5.0)), 30.0);
        assert!((view.to_x(line, 15.0) - 400.0).abs() < 0.01);

        view.zoom_in(20.0); // now it shows 12.5 to 27.5
        assert_eq!(view.to_seconds(line, pos2(400.0, 5.0)), 20.0);
        assert_eq!(view.to_seconds(line, pos2(0.0, 5.0)), 12.5);
        assert!((view.to_x(line, 27.5) - 700.0).abs() < 0.01);
    }

    #[test]
    fn zooming_in_shows_half_as_much_each_time() {
        let mut view = View::new(30.0);
        assert_eq!((view.steps(), view.name()), (3, "1×".into()));
        view.zoom_in(1.0); // too close to the start to be in the middle
        assert_eq!((view.from, view.span()), (0.0, 15.0));
        for _ in 0..5 {
            view.zoom_in(20.0);
        }
        assert_eq!((view.from, view.span()), (18.125, 3.75));
        assert_eq!(view.name(), "8×");
        assert!(!view.can_zoom_in());
        view.zoom_out(29.0);
        assert_eq!((view.from, view.span()), (22.5, 7.5));
        view.show_all();
        assert_eq!((view.from, view.is_whole()), (0.0, true));

        assert_eq!(View::new(2.0).steps(), 0); // short enough already
        assert_eq!(View::new(100_000.0).steps(), MOST_STEPS);
    }

    #[test]
    fn the_timeline_moves_along_but_lets_you_look_around() {
        let mut view = View::new(80.0);
        view.zoom_in(0.0);
        view.zoom_in(0.0);
        view.follow(20.5); // just after the end of what you see
        assert_eq!(view.from, 18.5);
        view.go_to(50.0); // you drag the bar
        view.follow(20.5);
        assert_eq!(view.from, 50.0);
        view.follow(20.6); // and then you go on
        assert_eq!(round(view.from), 10.6);
    }
}
