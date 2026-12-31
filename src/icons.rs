//! Small pictures made of lines, for the windows. We draw them ourselves, so they have the colors
//! of the look and stay sharp at every size.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, vec2};
use std::f32::consts::TAU;

/// The icons are drawn on a square of this size, and then made as big as they need to be.
const GRID: f32 = 20.0;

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
}

impl Icon {
    /// Draws the icon in the square `place`.
    #[expect(clippy::too_many_lines, reason = "it is only one icon after the other")]
    pub fn draw(self, painter: &Painter, place: Rect, color: Color32) {
        let pen = Pen {
            painter,
            corner: place.min,
            scale: place.width() / GRID,
            color,
        };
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
        }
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

/// Draws lines on the grid of an icon.
struct Pen<'a> {
    painter: &'a Painter,
    corner: Pos2,
    scale: f32,
    color: Color32,
}

impl Pen<'_> {
    fn stroke(&self) -> Stroke {
        Stroke::new(1.6 * self.scale, self.color)
    }

    fn at(&self, (x, y): Point) -> Pos2 {
        self.corner + vec2(x, y) * self.scale
    }

    fn line(&self, points: &[Point]) {
        let points = points.iter().map(|&point| self.at(point)).collect();
        self.painter.line(points, self.stroke());
    }

    /// A line that ends where it began.
    fn closed(&self, points: &[Point]) {
        let points = points.iter().map(|&point| self.at(point)).collect();
        let line = eframe::egui::Shape::closed_line(points, self.stroke());
        self.painter.add(line);
    }

    /// Fills the shape with these corners. From `middle`, you must be able to see all of them.
    fn filled(&self, middle: Point, corners: &[Point]) {
        let mut shape = Mesh::default();
        shape.colored_vertex(self.at(middle), self.color);
        for &corner in corners.iter().chain(corners.first()) {
            shape.colored_vertex(self.at(corner), self.color);
        }
        for (number, _) in (1..).zip(corners) {
            shape.add_triangle(0, number, number + 1);
        }
        self.painter.add(shape);
    }

    /// A box with round corners.
    fn rounded(&self, corner: Point, size: Point) {
        let place = Rect::from_min_size(self.at(corner), Vec2::from(size) * self.scale);
        let round = 2.0 * self.scale;
        self.painter
            .rect_stroke(place, round, self.stroke(), StrokeKind::Middle);
    }

    fn circle(&self, middle: Point, radius: f32) {
        self.painter
            .circle_stroke(self.at(middle), radius * self.scale, self.stroke());
    }

    fn dot(&self, middle: Point) {
        self.painter
            .circle_filled(self.at(middle), self.scale, self.color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
