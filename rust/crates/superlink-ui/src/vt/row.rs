use super::{Cell, Screen, next_revision};
use std::ops::{Deref, DerefMut};

/// A row keeps its identity when scrolling between the grid and history.
/// All edits pass through DerefMut. Allocate a new identity only if the row
/// is actually displayed again, never once per byte of incoming output.
#[derive(Clone, Default)]
pub(super) struct Row {
    cells: Vec<Cell>,
    stamp: std::cell::Cell<u64>,
}

impl From<Vec<Cell>> for Row {
    fn from(cells: Vec<Cell>) -> Self {
        Self {
            cells,
            stamp: Default::default(),
        }
    }
}

impl Deref for Row {
    type Target = Vec<Cell>;
    fn deref(&self) -> &Self::Target {
        &self.cells
    }
}

impl DerefMut for Row {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.stamp.set(0);
        &mut self.cells
    }
}

impl Screen {
    pub(crate) fn row_stamp(&self, index: usize, offset: usize) -> u64 {
        let absolute = self.absolute_row(index, offset);
        let row = if absolute < self.scrollback.len() {
            &self.scrollback[absolute]
        } else {
            &self.grid[absolute - self.scrollback.len()]
        };
        if row.stamp.get() == 0 {
            row.stamp.set(next_revision());
        }
        row.stamp.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_and_scrolling_preserve_only_unchanged_rows() {
        let mut screen = Screen::new(16, 3);
        let mut parser = vte::Parser::new();
        screen.feed(&mut parser, b"one\r\ntwo\r\nthree");
        let one = screen.row_stamp(0, 0);
        let two = screen.row_stamp(1, 0);
        let three = screen.row_stamp(2, 0);
        screen.feed(&mut parser, b"\r\nfour");
        assert_eq!(one, screen.row_stamp(0, 1));
        assert_eq!(two, screen.row_stamp(0, 0));
        assert_eq!(three, screen.row_stamp(1, 0));
        screen.feed(&mut parser, b"\x1b[2;1H\x1b[2K");
        assert_ne!(three, screen.row_stamp(1, 0));
        assert_eq!(two, screen.row_stamp(0, 0));
        screen.feed(&mut parser, b"\x1b[?1049h");
        assert_ne!(two, screen.row_stamp(0, 0));
        screen.feed(&mut parser, b"\x1b[?1049l");
        assert_eq!(screen.row(0).0.trim(), "two");
        let old = screen.row_stamp(0, 0);
        screen.resize(10, 3);
        assert_ne!(old, screen.row_stamp(0, 0));
    }
}
