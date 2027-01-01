//! The pieces of a clip in the Trim window. **Split** makes them, and **Remove part** takes one out.

use crate::timeline::SHORTEST;

/// Pieces shorter than this can't be seen, so they don't count.
const NOTHING: f64 = 0.05;

/// A part of the clip, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub from: f64,
    pub to: f64,
    /// Whether it was taken out.
    pub gone: bool,
}

impl Piece {
    pub fn length(self) -> f64 {
        self.to - self.from
    }
}

/// All the pieces of a clip, one after the other. At first, it is only one.
#[derive(Debug, Clone, PartialEq)]
pub struct Pieces(Vec<Piece>);

impl Pieces {
    pub fn new(length: f64) -> Pieces {
        Pieces(vec![Piece {
            from: 0.0,
            to: length,
            gone: false,
        }])
    }

    /// What is left of the pieces between the `start` and the `end` of the new clip.
    pub fn between(&self, start: f64, end: f64) -> Vec<Piece> {
        let inside = self.0.iter().map(|piece| Piece {
            from: piece.from.max(start),
            to: piece.to.min(end),
            gone: piece.gone,
        });
        inside.filter(|piece| piece.length() > NOTHING).collect()
    }

    /// Cuts the piece at this moment in two.
    pub fn split(&mut self, at: f64) {
        let Some(number) = self.number_at(at) else {
            return;
        };
        let second = Piece {
            from: at,
            ..self.0[number]
        };
        self.0[number].to = at;
        self.0.insert(number + 1, second);
    }

    /// If the piece at this moment is taken out: from when until when the clip may go on after it, and
    /// where it goes on now. `None` if nothing comes after it. `start` and `end` are those of the
    /// new clip.
    pub fn may_go_on(&self, at: f64, start: f64, end: f64) -> Option<(f64, f64, f64)> {
        let number = self.number_at(at)?;
        let (piece, next) = (self.0[number], self.0.get(number + 1)?);
        // Something has to be left of both, also if only a part of them is in the new clip.
        let last = if piece.to < end {
            next.to.min(end)
        } else {
            next.to
        };
        Some((piece.from.max(start) + SHORTEST, last - SHORTEST, piece.to))
    }

    /// Takes out the piece at this moment. The next one starts at `goes_on` then, if there is one.
    pub fn remove(&mut self, at: f64, goes_on: Option<f64>) {
        let Some(number) = self.number_at(at) else {
            return;
        };
        self.0[number].gone = true;
        if let Some(goes_on) = goes_on
            && let [piece, next, ..] = &mut self.0[number..]
        {
            (piece.to, next.from) = (goes_on, goes_on);
        }
    }

    pub fn put_back(&mut self, at: f64) {
        if let Some(number) = self.number_at(at) {
            self.0[number].gone = false;
        }
    }

    /// Which piece this moment is in. Where two pieces meet, it is the second one.
    fn number_at(&self, at: f64) -> Option<usize> {
        self.0.iter().rposition(|piece| piece.from <= at)
    }
}

/// The parts of the new clip, from and to in seconds. Pieces that belong together are one part.
pub fn kept(pieces: &[Piece]) -> Vec<(f64, f64)> {
    let mut parts: Vec<(f64, f64)> = Vec::new();
    for piece in pieces.iter().filter(|piece| !piece.gone) {
        match parts.last_mut() {
            Some((_, to)) if (*to - piece.from).abs() < 1e-9 => *to = piece.to,
            _ => parts.push((piece.from, piece.to)),
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> Pieces {
        let mut pieces = Pieces::new(30.0);
        pieces.split(20.0);
        pieces.split(10.0);
        pieces
    }

    #[test]
    fn a_split_alone_changes_nothing_in_the_new_clip() {
        let pieces = three().between(5.0, 30.0);
        assert_eq!(pieces.len(), 3);
        assert_eq!(kept(&pieces), [(5.0, 30.0)]);
    }

    #[test]
    fn a_removed_piece_ends_where_the_clip_can_go_on() {
        let mut pieces = three();
        let may_go_on = |at| pieces.may_go_on(at, 12.0, 25.0);
        assert_eq!(may_go_on(15.0), Some((12.5, 24.5, 20.0)));
        assert_eq!(may_go_on(25.0), None); // the last one
        pieces.remove(12.0, Some(20.6));
        assert_eq!(
            kept(&pieces.between(5.0, 30.0)),
            [(5.0, 10.0), (20.6, 30.0)]
        );
        pieces.put_back(15.0);
        assert_eq!(kept(&pieces.between(0.0, 30.0)), [(0.0, 30.0)]);
    }

    #[test]
    fn the_start_and_the_end_can_be_in_a_removed_piece() {
        let mut pieces = three();
        pieces.remove(12.0, Some(20.0));
        assert_eq!(kept(&pieces.between(15.0, 30.0)), [(20.0, 30.0)]);
        assert_eq!(kept(&pieces.between(5.0, 15.0)), [(5.0, 10.0)]);
        assert_eq!(kept(&pieces.between(12.0, 15.0)), []);
        assert_eq!(pieces.between(9.99, 15.0).len(), 1); // too short to see
    }
}
