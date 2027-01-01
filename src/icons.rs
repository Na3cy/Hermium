//! Small pictures made of lines, for the windows and the popups. We draw them ourselves, so they have
//! the colors of the look and stay sharp at every size.

use eframe::egui::{
    Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use std::f32::consts::TAU;

/// The icons are drawn on a square of this size, and then made as big as they need to be.
const GRID: f32 = 20.0;
/// How thick the lines are on that square.
const LINE: f32 = 1.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Clips,
    Hotkeys,
    Video,
    Sound,
    Games,
    App,
    /// Removes something, or turns it off.
    Cross,
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
    Camera,
    Scissors,
    Bin,
    /// Puts something back that was taken out.
    PutBack,
    Star,
    /// The same, but filled: this is a favorite.
    FullStar,
    Screenshot,
    Bookmark,
    LongRecording,
    Pause,
    Microphone,
    MicrophoneOff,
    Shrink,
    /// Something is ready to share.
    Share,
    /// There is something new to get.
    Download,
    Warning,
}

impl Icon {
    /// Draws the icon in the square `place`.
    pub fn draw(self, painter: &Painter, place: Rect, color: Color32) {
        let scale = place.width() / GRID;
        let at = |(x, y): Point| place.min + vec2(x, y) * scale;
        let all = |points: Vec<Point>| points.into_iter().map(at).collect();
        let stroke = Stroke::new(LINE * scale, color);
        painter.extend(self.parts().into_iter().map(|part| match part {
            Part::Line(points) => Shape::line(all(points), stroke),
            Part::Closed(points) => Shape::closed_line(all(points), stroke),
            Part::Filled(middle, corners) => {
                let mut shape = Mesh::default();
                shape.colored_vertex(at(middle), color);
                for &corner in corners.iter().chain(corners.first()) {
                    shape.colored_vertex(at(corner), color);
                }
                for (number, _) in (1..).zip(&corners) {
                    shape.add_triangle(0, number, number + 1);
                }
                Shape::mesh(shape)
            }
            Part::Rounded(corner, size) => {
                let place = Rect::from_min_size(at(corner), Vec2::from(size) * scale);
                Shape::rect_stroke(place, ROUND * scale, stroke, StrokeKind::Middle)
            }
            Part::Circle(middle, radius) => {
                Shape::circle_stroke(at(middle), radius * scale, stroke)
            }
            Part::Dot(middle) => Shape::circle_filled(at(middle), scale, color),
        }));
    }

    /// The icon as `size` rows of `size` pixels, on a `background` of one color. For the popups, which
    /// egui doesn't draw. Every pixel mixes the two colors by how much of it the lines cover, so the
    /// edges are smooth.
    pub fn pixels(self, size: u16, color: Color32, background: Color32) -> Vec<Color32> {
        let parts = self.parts();
        let scale = f32::from(size) / GRID;
        let pixel = |x: u16, y: u16| {
            let middle = pos2(f32::from(x) + 0.5, f32::from(y) + 0.5) / scale;
            let away = parts.iter().map(|part| part.distance(middle));
            let away = away.fold(f32::INFINITY, f32::min);
            background.lerp_to_gamma(color, (0.5 - away * scale).clamp(0.0, 1.0))
        };
        (0..size)
            .flat_map(|y| (0..size).map(move |x| (x, y)))
            .map(|(x, y)| pixel(x, y))
            .collect()
    }

    /// What the icon is made of.
    #[allow(clippy::too_many_lines)] // a list with a few lines for every icon
    fn parts(self) -> Vec<Part> {
        let mut pen = Pen::default();
        match self {
            Icon::Clips => {
                pen.rounded((2.5, 4.0), (15.0, 12.0));
                pen.closed(&[(8.5, 7.5), (12.5, 10.0), (8.5, 12.5)]);
            }
            Icon::Hotkeys => {
                pen.rounded((2.0, 5.0), (16.0, 10.0));
                for x in [5.0, 8.3, 11.6, 15.0] {
                    pen.dot((x, 8.0));
                }
                pen.line(&[(6.5, 12.0), (13.5, 12.0)]);
            }
            Icon::Video => {
                pen.rounded((2.5, 3.5), (15.0, 10.5));
                pen.line(&[(7.0, 17.0), (13.0, 17.0)]);
            }
            Icon::Sound => {
                let speaker = [
                    (3.0, 8.0),
                    (3.0, 12.0),
                    (6.0, 12.0),
                    (10.0, 15.5),
                    (10.0, 4.5),
                    (6.0, 8.0),
                ];
                pen.closed(&speaker);
                pen.line(&arc((13.0, 7.5), (13.0, 12.5), 3.5));
                pen.line(&arc((15.3, 5.2), (15.3, 14.8), 6.8));
            }
            Icon::Games => {
                let controller = [
                    arc((13.5, 5.5), (17.8, 10.5), 4.5),
                    arc((17.6, 13.4), (14.2, 14.3), 1.9),
                    vec![(12.8, 12.5), (7.2, 12.5)],
                    arc((5.8, 14.3), (2.4, 13.4), 1.9),
                    arc((2.2, 10.5), (6.5, 5.5), 4.5),
                ];
                pen.closed(&controller.concat());
                pen.line(&[(7.0, 7.8), (7.0, 10.6)]);
                pen.line(&[(5.6, 9.2), (8.4, 9.2)]);
                pen.dot((13.0, 8.2));
                pen.dot((14.2, 10.0));
            }
            Icon::App => {
                pen.line(&[(3.0, 6.0), (10.0, 6.0)]);
                pen.line(&[(14.0, 6.0), (17.0, 6.0)]);
                pen.circle((12.0, 6.0), 2.0);
                pen.line(&[(3.0, 14.0), (6.0, 14.0)]);
                pen.line(&[(10.0, 14.0), (17.0, 14.0)]);
                pen.circle((8.0, 14.0), 2.0);
            }
            Icon::Cross => {
                pen.line(&[(5.5, 5.5), (14.5, 14.5)]);
                pen.line(&[(14.5, 5.5), (5.5, 14.5)]);
            }
            Icon::Undo => {
                pen.line(&[(7.0, 4.0), (3.5, 7.5), (7.0, 11.0)]);
                let back = arc((12.0, 7.5), (12.0, 16.0), 4.25);
                pen.line(&[vec![(3.5, 7.5)], back, vec![(8.5, 16.0)]].concat());
            }
            Icon::Redo => {
                pen.line(&[(13.0, 4.0), (16.5, 7.5), (13.0, 11.0)]);
                let back = arc((8.0, 16.0), (8.0, 7.5), 4.25);
                pen.line(&[vec![(11.5, 16.0)], back, vec![(16.5, 7.5)]].concat());
            }
            Icon::Camera => {
                let camera = [
                    vec![(6.3, 6.5), (7.6, 4.5), (12.4, 4.5), (13.7, 6.5)],
                    arc((16.0, 6.5), (17.5, 8.0), 1.5),
                    arc((17.5, 14.5), (16.0, 16.0), 1.5),
                    arc((4.0, 16.0), (2.5, 14.5), 1.5),
                    arc((2.5, 8.0), (4.0, 6.5), 1.5),
                ];
                pen.closed(&camera.concat());
                pen.circle((10.0, 11.0), 2.7);
            }
            Icon::Scissors => {
                pen.circle((5.3, 5.6), 2.3);
                pen.circle((5.3, 14.4), 2.3);
                pen.line(&[(7.2, 7.0), (17.0, 14.6)]);
                pen.line(&[(7.2, 13.0), (17.0, 5.4)]);
            }
            Icon::Bin => {
                pen.line(&[(3.5, 5.5), (16.5, 5.5)]);
                pen.line(&[(8.0, 5.5), (8.0, 3.5), (12.0, 3.5), (12.0, 5.5)]);
                pen.line(&[(5.2, 5.5), (6.0, 16.5), (14.0, 16.5), (14.8, 5.5)]);
            }
            Icon::PutBack => {
                pen.rounded((3.5, 3.5), (13.0, 13.0));
                pen.line(&[(10.0, 7.0), (10.0, 13.0)]);
                pen.line(&[(7.0, 10.0), (13.0, 10.0)]);
            }
            Icon::ZoomIn | Icon::ZoomOut => {
                pen.circle((9.0, 9.0), 5.8);
                pen.line(&[(13.3, 13.3), (17.0, 17.0)]);
                pen.line(&[(6.5, 9.0), (11.5, 9.0)]);
                if self == Icon::ZoomIn {
                    pen.line(&[(9.0, 6.5), (9.0, 11.5)]);
                }
            }
            Icon::Star => pen.closed(&star()),
            Icon::FullStar => {
                pen.filled((10.0, 10.8), &star());
                pen.closed(&star());
            }
            Icon::Screenshot => {
                // The corners of a picture, with something in the middle.
                for (x, y, right, down) in [
                    (3.0, 3.5, 1.0, 1.0),
                    (17.0, 3.5, -1.0, 1.0),
                    (17.0, 16.5, -1.0, -1.0),
                    (3.0, 16.5, 1.0, -1.0),
                ] {
                    pen.line(&[(x + 4.0 * right, y), (x, y), (x, y + 4.0 * down)]);
                }
                pen.circle((10.0, 10.0), 2.8);
            }
            Icon::Bookmark => {
                pen.closed(&[
                    (5.0, 3.0),
                    (15.0, 3.0),
                    (15.0, 17.0),
                    (10.0, 13.0),
                    (5.0, 17.0),
                ]);
            }
            Icon::LongRecording => {
                pen.circle((10.0, 10.0), 7.2);
                pen.circle((10.0, 10.0), 1.4); // with the dot, this is a bigger dot
                pen.dot((10.0, 10.0));
            }
            Icon::Pause => {
                pen.rounded((4.5, 4.0), (3.5, 12.0));
                pen.rounded((12.0, 4.0), (3.5, 12.0));
            }
            Icon::Microphone | Icon::MicrophoneOff => {
                let top = arc((7.2, 6.0), (12.8, 6.0), 2.8);
                let bottom = arc((12.8, 9.5), (7.2, 9.5), 2.8);
                pen.closed(&[top, bottom].concat());
                pen.line(&arc((15.5, 9.5), (4.5, 9.5), 5.5));
                pen.line(&[(10.0, 15.0), (10.0, 17.5)]);
                if self == Icon::MicrophoneOff {
                    pen.line(&[(3.5, 3.0), (16.5, 17.0)]);
                }
            }
            Icon::Shrink => {
                // Two arrows that point at each other.
                pen.line(&[(16.5, 3.5), (11.5, 8.5)]);
                pen.line(&[(11.5, 4.0), (11.5, 8.5), (16.0, 8.5)]);
                pen.line(&[(3.5, 16.5), (8.5, 11.5)]);
                pen.line(&[(8.5, 16.0), (8.5, 11.5), (4.0, 11.5)]);
            }
            Icon::Share => {
                // An arrow that leaves a box.
                pen.line(&[(10.0, 12.0), (10.0, 3.0)]);
                pen.line(&[(6.5, 6.5), (10.0, 3.0), (13.5, 6.5)]);
                pen.line(&[
                    (6.0, 9.5),
                    (4.0, 9.5),
                    (4.0, 17.0),
                    (16.0, 17.0),
                    (16.0, 9.5),
                    (14.0, 9.5),
                ]);
            }
            Icon::Download => {
                pen.line(&[(10.0, 3.0), (10.0, 12.0)]);
                pen.line(&[(6.5, 8.5), (10.0, 12.0), (13.5, 8.5)]);
                pen.line(&[(4.0, 13.5), (4.0, 17.0), (16.0, 17.0), (16.0, 13.5)]);
            }
            Icon::Warning => {
                pen.closed(&[(10.0, 3.0), (18.0, 16.8), (2.0, 16.8)]);
                pen.line(&[(10.0, 8.2), (10.0, 11.6)]);
                pen.dot((10.0, 14.2));
            }
        }
        pen.0
    }
}

/// A place on the grid: how far from the left, and how far from the top.
type Point = (f32, f32);

/// The corners of a star, from the top one.
fn star() -> Vec<Point> {
    let tenth = TAU / 10.0;
    let far = [8.0, 3.6]; // the tips, and the corners between them
    let corners = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    let corners = corners.iter().zip(far.iter().cycle());
    let corners = corners.map(|(corner, far)| {
        (vec2(10.0, 10.8) + Vec2::angled(corner * tenth - TAU / 4.0) * *far).into()
    });
    corners.collect()
}

/// Points on a part of a circle, clockwise from one place to another.
fn arc(from: Point, to: Point, radius: f32) -> Vec<Point> {
    let (from, to) = (Vec2::from(from), Vec2::from(to));
    let between = to - from;
    // The middle of the circle is this far from the middle of the straight line between the two.
    let away = (radius * radius - between.length_sq() / 4.0)
        .max(0.0)
        .sqrt();
    let middle = (from + to) / 2.0 + vec2(-between.y, between.x).normalized() * away;
    let radius = (from - middle).length();
    let start = (from - middle).angle();
    let turn = ((to - middle).angle() - start).rem_euclid(TAU);
    [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0]
        .map(|part| (middle + Vec2::angled(start + turn * part) * radius).into())
        .to_vec()
}

/// How round the corners of a box are.
const ROUND: f32 = 2.0;

/// One part of an icon.
enum Part {
    Line(Vec<Point>),
    /// A line that ends where it began.
    Closed(Vec<Point>),
    /// A filled shape with these corners. From the first point, you must be able to see all of them.
    Filled(Point, Vec<Point>),
    /// A box with round corners: its top left corner, and its size.
    Rounded(Point, Point),
    /// A circle: its middle, and its radius.
    Circle(Point, f32),
    Dot(Point),
}

impl Part {
    /// How far `place` is from the edge of this part. Below zero is inside of it.
    fn distance(&self, place: Pos2) -> f32 {
        let line = |distance: f32| distance.abs() - LINE / 2.0;
        let closed = |points: &[Point]| {
            let last = [points[points.len() - 1], points[0]];
            to_line(place, points).min(to_line(place, &last))
        };
        match self {
            Part::Line(points) => line(to_line(place, points)),
            Part::Closed(points) => line(closed(points)),
            Part::Filled(_, corners) if is_inside(place, corners) => -closed(corners),
            Part::Filled(_, corners) => closed(corners),
            Part::Rounded(corner, size) => {
                let half = Vec2::from(*size) / 2.0;
                let past = (place - (Pos2::from(*corner) + half)).abs() - half + Vec2::splat(ROUND);
                line(past.max(Vec2::ZERO).length() + past.max_elem().min(0.0) - ROUND)
            }
            Part::Circle(middle, radius) => line(place.distance(Pos2::from(*middle)) - radius),
            Part::Dot(middle) => place.distance(Pos2::from(*middle)) - 1.0,
        }
    }
}

/// Whether `place` is inside of the shape with these corners. Then a line from there to the right goes
/// through its sides an odd number of times.
fn is_inside(place: Pos2, corners: &[Point]) -> bool {
    let next = corners.iter().cycle().skip(1);
    let sides = corners.iter().zip(next).filter(|((x, y), (to_x, to_y))| {
        (*y > place.y) != (*to_y > place.y) && place.x < x + (to_x - x) * (place.y - y) / (to_y - y)
    });
    sides.count() % 2 == 1
}

/// How far `place` is from the nearest point of a line.
fn to_line(place: Pos2, points: &[Point]) -> f32 {
    let distance = |ends: &[Point]| {
        let (from, to) = (Pos2::from(ends[0]), Pos2::from(ends[1]));
        let way = to - from;
        // How much of the way from one end to the other is closest.
        let part = ((place - from).dot(way) / way.length_sq().max(f32::EPSILON)).clamp(0.0, 1.0);
        place.distance(from + way * part)
    };
    points
        .windows(2)
        .map(distance)
        .fold(f32::INFINITY, f32::min)
}

/// Collects the parts of an icon.
#[derive(Default)]
struct Pen(Vec<Part>);

impl Pen {
    fn line(&mut self, points: &[Point]) {
        self.0.push(Part::Line(points.to_vec()));
    }

    fn closed(&mut self, points: &[Point]) {
        self.0.push(Part::Closed(points.to_vec()));
    }

    fn filled(&mut self, middle: Point, corners: &[Point]) {
        self.0.push(Part::Filled(middle, corners.to_vec()));
    }

    fn rounded(&mut self, corner: Point, size: Point) {
        self.0.push(Part::Rounded(corner, size));
    }

    fn circle(&mut self, middle: Point, radius: f32) {
        self.0.push(Part::Circle(middle, radius));
    }

    fn dot(&mut self, middle: Point) {
        self.0.push(Part::Dot(middle));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_have_the_color_only_on_the_lines() {
        let (color, background) = (Color32::WHITE, Color32::BLACK);
        let pixels = Icon::Pause.pixels(20, color, background);
        assert_eq!(pixels.len(), 400);
        let at = |x: usize, y: usize| pixels[y * 20 + x];
        assert_eq!(at(10, 10), background); // between the two bars
        assert_eq!(at(0, 0), background);
        assert_eq!(at(4, 10), color); // the left side of the first bar
    }

    #[test]
    fn a_distance_is_from_the_edge_of_the_line() {
        let far = |part: &Part, x, y| part.distance(pos2(x, y));
        let line = Part::Line(vec![(0.0, 0.0), (10.0, 0.0)]);
        assert!((far(&line, 5.0, 3.0) - 2.2).abs() < 0.001); // the line is 1.6 thick
        assert!((far(&line, 13.0, 0.0) - 2.2).abs() < 0.001); // past its end
        let closed = Part::Closed(vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        assert!(far(&closed, 5.0, 5.0) < 0.0); // on the way back to where it began
        let filled = Part::Filled((8.0, 2.0), vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        assert!((far(&filled, 8.0, 3.0) + 2.0).abs() < 0.001); // inside
        assert!((far(&filled, 13.0, 5.0) - 3.0).abs() < 0.001);
        let circle = Part::Circle((0.0, 0.0), 5.0);
        assert!((far(&circle, 0.0, 0.0) - 4.2).abs() < 0.001);
        let rounded = Part::Rounded((0.0, 0.0), (10.0, 10.0));
        assert!((far(&rounded, 5.0, 5.0) - 4.2).abs() < 0.001);
        assert!(far(&rounded, 5.0, 0.0) < 0.0); // on its top side
        assert!(far(&rounded, 0.0, 0.0) > 0.0); // its corner is cut off
    }

    #[test]
    fn an_arc_goes_clockwise_from_one_end_to_the_other() {
        // Half a circle around (0, 0), from the top over the right to the bottom.
        let points = arc((0.0, -2.0), (0.0, 2.0), 2.0);
        for (point, expected) in [
            (points[0], (0.0, -2.0)),
            (points[4], (2.0, 0.0)),
            (points[8], (0.0, 2.0)),
        ] {
            let distance = Pos2::from(point).distance(Pos2::from(expected));
            assert!(distance < 0.001, "{point:?} is not {expected:?}");
        }
    }
}
