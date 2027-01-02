//! Where everything goes in **My clips...**: cards next to each other, under the name of their day.
//!
//! This file only does the math. `clips_window.rs` draws it.

use eframe::egui::{Rangef, Rect, Vec2, pos2, vec2};
use std::ops::Range;

/// The space between two cards.
const GAP: f32 = 16.0;
/// The space under the last row of a day.
const DAY_GAP: f32 = 24.0;
/// How narrow a card may get before a row has one less.
const NARROWEST: f32 = 260.0;
/// The height of the name of a day, with the space under it.
const DAY_NAME: f32 = 44.0;
/// The part of a card under its picture: the name, the game and the buttons.
pub const ABOUT: f32 = 112.0;

/// One line of the grid. Its place is counted from the top left of the whole list.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// The name of a day. The numbers are its clips.
    Day { place: Rect, clips: Range<usize> },
    /// Cards next to each other. The numbers are their clips.
    Cards { top: f32, clips: Range<usize> },
}

/// The places of all rows.
#[derive(Debug)]
pub struct Grid {
    rows: Vec<Row>,
    /// The size of one card. The picture at its top is as wide as the card, in 16:9.
    pub card: Vec2,
    /// How high the whole list is.
    pub height: f32,
}

impl Grid {
    /// Puts clips in a list that is this `width`. `days` has the number of the day of every clip,
    /// and the clips of one day are next to each other.
    pub fn new(width: f32, days: &[u64]) -> Grid {
        let mut columns: u8 = 1;
        while card_width(width, columns + 1) >= NARROWEST && columns < 100 {
            columns += 1;
        }
        let card = card_width(width, columns).floor();
        let card = vec2(card, picture_height(card) + ABOUT);
        let (mut rows, mut top, mut first) = (Vec::new(), 0.0, 0);
        for day in days.chunk_by(|a, b| a == b) {
            let clips = first..first + day.len();
            if first > 0 {
                top += DAY_GAP - GAP; // the last row already has a gap under it
            }
            let place = Rect::from_min_size(pos2(0.0, top), vec2(width, DAY_NAME));
            rows.push(Row::Day {
                place,
                clips: clips.clone(),
            });
            top += DAY_NAME;
            for start in clips.clone().step_by(usize::from(columns)) {
                let clips = start..clips.end.min(start + usize::from(columns));
                rows.push(Row::Cards { top, clips });
                top += card.y + GAP;
            }
            first = clips.end;
        }
        Grid {
            rows,
            card,
            height: top,
        }
    }

    /// The rows you can see when this part of the list is in the window.
    pub fn visible(&self, part: Rangef) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(move |row| {
            let place = match row {
                Row::Day { place, .. } => place.y_range(),
                Row::Cards { top, .. } => Rangef::new(*top, top + self.card.y),
            };
            place.intersects(part)
        })
    }

    /// The places of the cards in a row that starts at `top`, from left to right.
    pub fn places(&self, top: f32) -> impl Iterator<Item = Rect> {
        let step = self.card.x + GAP;
        let lefts = std::iter::successors(Some(0.0), move |left| Some(left + step));
        lefts.map(move |left| Rect::from_min_size(pos2(left, top), self.card))
    }
}

/// How wide a card gets when a row of this `width` has so many.
fn card_width(width: f32, columns: u8) -> f32 {
    let columns = f32::from(columns);
    (width - GAP * (columns - 1.0)) / columns
}

/// The height of a 16:9 picture.
pub fn picture_height(width: f32) -> f32 {
    (width * 9.0 / 16.0).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_day_starts_a_new_row() {
        // 3 cards fit next to each other. 4 clips from one day, and 2 from the day before.
        let grid = Grid::new(850.0, &[9, 9, 9, 9, 8, 8]);
        assert_eq!(grid.card.x, 272.0);
        let clips = grid.rows.iter().map(|row| match row {
            Row::Day { clips, .. } => ("day", clips.clone()),
            Row::Cards { clips, .. } => ("cards", clips.clone()),
        });
        assert_eq!(
            clips.collect::<Vec<_>>(),
            [
                ("day", 0..4),
                ("cards", 0..3),
                ("cards", 3..4),
                ("day", 4..6),
                ("cards", 4..6),
            ]
        );
    }

    #[test]
    fn the_number_of_cards_follows_the_window() {
        let in_a_row = |width| match &Grid::new(width, &[1; 20]).rows[1] {
            Row::Cards { clips, .. } => clips.len(),
            Row::Day { .. } => 0,
        };
        assert_eq!(in_a_row(380.0), 1);
        assert_eq!(in_a_row(535.0), 1);
        assert_eq!(in_a_row(536.0), 2);
        assert_eq!(in_a_row(850.0), 3);
        assert_eq!(in_a_row(1900.0), 6);
        assert_eq!(in_a_row(10.0), 1); // while the window opens
    }

    #[test]
    fn nothing_overlaps_and_only_what_you_see_is_drawn() {
        let days: Vec<u64> = (0..300).map(|clip| 1000 - clip / 7).collect();
        let grid = Grid::new(850.0, &days);
        let mut end = 0.0;
        for row in &grid.rows {
            let (top, bottom) = match row {
                Row::Day { place, .. } => (place.top(), place.bottom()),
                Row::Cards { top, .. } => (*top, top + grid.card.y),
            };
            assert!(top >= end, "{row:?} starts before {end}");
            end = bottom;
        }
        assert!(grid.height >= end);
        let cards = grid.visible(Rangef::new(5000.0, 5600.0));
        let cards = cards.filter(|row| matches!(row, Row::Cards { .. }));
        assert!((2..=4).contains(&cards.count()));
    }

    #[test]
    fn cards_stay_inside_the_list() {
        let grid = Grid::new(850.0, &[1; 3]);
        let places: Vec<_> = grid.places(36.0).take(3).collect();
        assert_eq!(places[0].left(), 0.0);
        assert_eq!(places[1].left(), places[0].right() + GAP);
        assert!(places[2].right() <= 850.0);
    }

    #[test]
    fn no_clips_need_no_space() {
        let grid = Grid::new(850.0, &[]);
        assert_eq!(grid.height, 0.0);
        assert_eq!(grid.visible(Rangef::new(0.0, 500.0)).count(), 0);
    }
}
