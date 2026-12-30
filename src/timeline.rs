//! The timeline of the Trim window: how loud the clip is, the part you keep, and where you are.

use crate::style;
use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, EventFilter, Key, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, TextStyle, Ui, WidgetInfo, pos2, vec2,
};

/// The shortest clip you can make, in seconds.
pub const SHORTEST: f64 = 0.5;
/// How high the part with the sound wave is.
const HEIGHT: f32 = 76.0;
/// How wide the two handles are. You can grab them a bit next to it too.
const HANDLE: f32 = 12.0;
/// The room for the times under the timeline.
const TIMES: f32 = 24.0;
/// How far the arrow keys go, and the page keys, in seconds.
const STEP: f64 = 0.1;
const BIG_STEP: f64 = 5.0;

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
}

impl Cut {
    /// Keeps the whole clip.
    pub fn new(length: f64) -> Cut {
        Cut {
            length,
            start: 0.0,
            end: length,
            now: 0.0,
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
}

/// What someone did with the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Did {
    Moved,
    /// Pressed the space bar on it, to play or pause.
    Space,
}

/// Draws the timeline. `wave` is how loud the clip is from its start to its end, from 0 to 1.
pub fn show(ui: &mut Ui, cut: &mut Cut, wave: &[f32]) -> Option<Did> {
    let before = cut.clone();
    let size = vec2(ui.available_width(), HEIGHT + TIMES);
    let (all, _) = ui.allocate_exact_size(size, Sense::hover());
    // A handle at the start or the end of the clip needs room next to the line.
    let mut line = all.shrink2(vec2(HANDLE, 0.0));
    line.set_height(HEIGHT);

    // The handles come later, so they are on top of the rest.
    let now = move_mark(ui, line, cut, Mark::Now, line);
    let handle = |cut: &Cut, mark| {
        let x = to_x(line, cut.length, cut.get(mark));
        let place = Rect::from_min_size(pos2(x, line.top()), vec2(HANDLE, HEIGHT));
        match mark {
            Mark::Start => place.translate(vec2(-HANDLE, 0.0)),
            _ => place,
        }
    };
    let grabbed = [Mark::Start, Mark::End].map(|mark| {
        let place = handle(cut, mark).expand2(vec2(4.0, 0.0));
        let grabbed = move_mark(ui, line, cut, mark, place);
        grabbed.on_hover_cursor(CursorIcon::ResizeHorizontal)
    });

    let chosen = now.has_focus() || grabbed.iter().any(Response::has_focus);
    let space = chosen && ui.input(|input| input.key_pressed(Key::Space));

    draw_wave(ui, line, cut, wave);
    let places = [Mark::Start, Mark::End].map(|mark| handle(cut, mark));
    draw_kept_part(ui, places, &grabbed);
    let now = to_x(line, cut.length, cut.now);
    let place = Rect::from_center_size(pos2(now, line.center().y), vec2(2.0, HEIGHT + 8.0));
    ui.painter()
        .rect_filled(place, 1.0, ui.visuals().text_color());
    draw_times(ui, line, cut.length);
    if *cut == before {
        space.then_some(Did::Space)
    } else {
        Some(Did::Moved)
    }
}

/// Moves a mark with the mouse or the keyboard. `place` is where you can grab it.
fn move_mark(ui: &mut Ui, line: Rect, cut: &mut Cut, mark: Mark, place: Rect) -> Response {
    let id = ui.scope_id().with(mark);
    let grabbed = ui.interact(place, id, Sense::click_and_drag());
    // A quick click can be over before the next drawing, so ask for that too.
    if (grabbed.is_pointer_button_down_on() || grabbed.clicked())
        && let Some(mouse) = grabbed.interact_pointer_pos()
    {
        let to = to_seconds(line, cut.length, mouse);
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
        let steps = [
            (Key::ArrowLeft, -STEP),
            (Key::ArrowRight, STEP),
            (Key::PageDown, -BIG_STEP),
            (Key::PageUp, BIG_STEP),
        ];
        for (key, step) in steps {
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

/// How loud the clip is. What you don't keep is darker.
fn draw_wave(ui: &Ui, line: Rect, cut: &Cut, wave: &[f32]) {
    let visuals = ui.visuals();
    let (kept, gone) = (visuals.weak_text_color(), visuals.window_stroke.color);
    let painter = ui.painter();
    painter.rect_filled(line, CornerRadius::same(4), visuals.window_fill);
    if wave.is_empty() {
        painter.hline(line.x_range(), line.center().y, Stroke::new(1.0, gone));
        return;
    }
    let step = line.width() / count(wave.len());
    let first = to_x(line, cut.length, cut.start);
    let last = to_x(line, cut.length, cut.end);
    for (number, loud) in wave.iter().enumerate() {
        let x = line.left() + (count(number) + 0.5) * step;
        let height = (loud * (HEIGHT - 16.0)).max(2.0);
        let bar = Rect::from_center_size(pos2(x, line.center().y), vec2(step * 0.6, height));
        let color = if (first..=last).contains(&x) {
            kept
        } else {
            gone
        };
        painter.rect_filled(bar, 1.0, color);
    }
}

/// The green frame around the part you keep, with a handle at both ends.
fn draw_kept_part(ui: &Ui, [start, end]: [Rect; 2], grabbed: &[Response; 2]) {
    let accent = ui.visuals().selection;
    let painter = ui.painter();
    let border = Stroke::new(2.0, accent.bg_fill);
    let kept = start.union(end);
    painter.rect_stroke(kept, 6.0, border, StrokeKind::Inside);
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

/// Five times under the timeline, from the start to the end of the clip.
fn draw_times(ui: &Ui, line: Rect, length: f64) {
    let font = TextStyle::Small.resolve(ui.style());
    let color = ui.visuals().weak_text_color();
    for (part, side) in [
        (0.0, Align2::LEFT_BOTTOM),
        (0.25, Align2::CENTER_BOTTOM),
        (0.5, Align2::CENTER_BOTTOM),
        (0.75, Align2::CENTER_BOTTOM),
        (1.0, Align2::RIGHT_BOTTOM),
    ] {
        let at = length * part;
        let place = pos2(to_x(line, length, at), line.bottom() + TIMES);
        ui.painter()
            .text(place, side, short_time(at), font.clone(), color);
    }
}

/// Where a moment is on the timeline.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a place in a window doesn't need more"
)]
fn to_x(line: Rect, length: f64, at: f64) -> f32 {
    line.left() + line.width() * (at / length.max(0.01)) as f32
}

/// The moment at this place, in steps of a tenth of a second, like the times you see.
fn to_seconds(line: Rect, length: f64, place: Pos2) -> f64 {
    let part = f64::from((place.x - line.left()) / line.width().max(1.0));
    round(part.clamp(0.0, 1.0) * length)
}

/// In steps of a tenth of a second.
pub fn round(seconds: f64) -> f64 {
    (seconds * 10.0).round() / 10.0
}

#[expect(clippy::cast_precision_loss, reason = "a few hundred at most")]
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
    fn a_place_on_the_timeline_is_a_moment() {
        let line = Rect::from_min_size(pos2(100.0, 0.0), vec2(600.0, HEIGHT));
        assert_eq!(to_seconds(line, 30.0, pos2(400.0, 5.0)), 15.0);
        assert_eq!(to_seconds(line, 30.0, pos2(0.0, 5.0)), 0.0);
        assert_eq!(to_seconds(line, 30.0, pos2(900.0, 5.0)), 30.0);
        assert!((to_x(line, 30.0, 15.0) - 400.0).abs() < 0.01);
    }
}
