//! Takes changes back, and makes them again.

/// How many changes are remembered.
const MOST: usize = 100;

/// Remembers how something was before each change.
pub struct Undo<T> {
    /// How it is now.
    now: T,
    past: Vec<T>,
    future: Vec<T>,
}

impl<T: Clone + PartialEq> Undo<T> {
    pub fn new(now: T) -> Undo<T> {
        Undo {
            now,
            past: Vec::new(),
            future: Vec::new(),
        }
    }

    /// Call this when a change is done. If nothing is different, it does nothing
    /// and gives back `false`.
    pub fn remember(&mut self, now: &T) -> bool {
        if *now == self.now {
            return false;
        }
        if self.past.len() == MOST {
            self.past.remove(0);
        }
        self.past
            .push(std::mem::replace(&mut self.now, now.clone()));
        self.future.clear();
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// How it was before the last change.
    pub fn undo(&mut self) -> Option<T> {
        let before = self.past.pop()?;
        self.future
            .push(std::mem::replace(&mut self.now, before.clone()));
        Some(before)
    }

    /// How it was before the last `undo`.
    pub fn redo(&mut self) -> Option<T> {
        let after = self.future.pop()?;
        self.past
            .push(std::mem::replace(&mut self.now, after.clone()));
        Some(after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_can_be_taken_back_and_made_again() {
        let mut undo = Undo::new(1);
        for now in [2, 2, 3] {
            undo.remember(&now); // the second 2 is no change
        }
        assert_eq!(
            (undo.undo(), undo.undo(), undo.undo()),
            (Some(2), Some(1), None)
        );
        assert_eq!(undo.redo(), Some(2));
        assert!(undo.can_undo() && undo.can_redo());
        undo.remember(&5); // after a new change, there is nothing to make again
        assert!(!undo.can_redo());
        assert_eq!((undo.undo(), undo.undo()), (Some(2), Some(1)));
    }

    #[test]
    fn only_the_newest_changes_are_remembered() {
        let mut undo = Undo::new(0);
        for now in 1..=MOST + 5 {
            undo.remember(&now);
        }
        while undo.undo().is_some() {}
        assert_eq!(undo.now, 5);
    }
}
