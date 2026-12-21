//! What the pointer hits in the last frame a [`View`] drew, and what a
//! click, a drag or a key does to the row selection (T1032) and to a
//! column's width (T1034).

use super::View;
use crate::{Rect, RowId, add_or, sub_or};

/// The narrowest a column whose width was set by hand is drawn (T1034);
/// there is no widest.
pub const MIN_HAND_WIDTH: usize = 3;

/// What a click on the header line hit (T1034).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeaderHit {
    /// Column `n`'s header cell: a click sorts by it.
    Cell(usize),
    /// The border to the right of column `n`'s header cell (the gap
    /// after it): a drag resizes the column, a double click fits it.
    Border(usize),
}

/// How a click or a key changes the row selection (T1032).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Gesture {
    /// A plain click: just this row.
    Only,
    /// Shift+click, a drag or Shift+arrows: the rows from the anchor to
    /// this one, in the order shown.
    Extend,
    /// Ctrl+click (Cmd+click in the GUIs on macOS): add or remove this row.
    Toggle,
}

/// Where the last frame drew things.
#[derive(Debug, Clone, Default)]
pub(super) struct Geometry {
    /// The whole grid: checkbox column, header line and rows.
    frame: Rect,
    /// Each drawn column: its index, the x of its first cell and its width.
    spans: Vec<(usize, u16, u16)>,
    /// The display width of each column's header text, marker included.
    headers: Vec<usize>,
}

impl Geometry {
    /// The geometry of a frame drawn in `frame`, its columns from
    /// `columns.x`, the `visible` columns at `widths`.
    pub(super) fn new(
        frame: Rect,
        columns: Rect,
        visible: &[usize],
        widths: &[usize],
        headers: Vec<usize>,
    ) -> Self {
        let mut spans = Vec::new();
        let mut x = columns.x;
        for &c in visible {
            let width = widths.get(c).copied().unwrap_or(1);
            let drawn = u16::try_from(width).unwrap_or(u16::MAX);
            spans.push((c, x, drawn));
            // GRID-F4: a step past the right edge stops at the edge.
            x = x
                .checked_add(drawn)
                .and_then(|x| x.checked_add(1))
                .unwrap_or(u16::MAX)
                .min(columns.right());
        }
        Geometry {
            frame,
            spans,
            headers,
        }
    }

    /// Whether `(x, y)` is inside the frame.
    fn contains(&self, x: u16, y: u16) -> bool {
        x >= self.frame.x && x < self.frame.right() && y >= self.frame.y && y < self.frame.bottom()
    }
}

impl View {
    /// The shown data row drawn on line `y`, when `(x, y)` is on a row of
    /// the last frame (the checkbox column included, the header line not).
    #[must_use]
    pub fn row_at(&self, x: u16, y: u16) -> Option<usize> {
        let g = &self.geometry;
        if !g.contains(x, y) {
            return None;
        }
        let line = usize::from(y.checked_sub(g.frame.y)?.checked_sub(1)?);
        let row = self.visible_rows.start.checked_add(line)?;
        self.visible_rows.contains(&row).then_some(row)
    }

    /// Where shown row `row` starts on screen in the last frame: its first
    /// column and its line, for a menu opened from the keyboard (T1033).
    #[must_use]
    pub fn row_position(&self, row: usize) -> Option<(u16, u16)> {
        if !self.visible_rows.contains(&row) {
            return None;
        }
        let line = u16::try_from(row.checked_sub(self.visible_rows.start)?).ok()?;
        let y = self.geometry.frame.y.checked_add(1)?.checked_add(line)?;
        Some((self.geometry.frame.x, y))
    }

    /// The row a drag held at line `y` reaches, over `count` shown rows:
    /// the row on that line, or, past the top or bottom edge of the rows,
    /// the one just outside them, so the cursor following it scrolls the
    /// grid one row per drag event or tick (as the editor does, T581).
    #[must_use]
    pub fn drag_row(&self, y: u16, count: usize) -> Option<usize> {
        let last = count.checked_sub(1)?;
        let top = self.geometry.frame.y.checked_add(1)?;
        let rows = &self.visible_rows;
        let row = if y < top {
            sub_or(rows.start, 1, 0)
        } else {
            let line = usize::from(y.checked_sub(top)?);
            let at = add_or(rows.start, line, usize::MAX);
            if at >= rows.end { rows.end } else { at }
        };
        Some(row.min(last))
    }

    /// What `(x, y)` hits on the last frame's header line.
    #[must_use]
    pub fn header_at(&self, x: u16, y: u16) -> Option<HeaderHit> {
        let g = &self.geometry;
        if !g.contains(x, y) || y != g.frame.y {
            return None;
        }
        g.spans.iter().find_map(|&(col, left, width)| {
            let right = left.checked_add(width)?;
            if x >= left && x < right {
                Some(HeaderHit::Cell(col))
            } else if x == right {
                Some(HeaderHit::Border(col))
            } else {
                None
            }
        })
    }

    /// Set column `col`'s width by hand (a dragged border, T1034): at least
    /// [`MIN_HAND_WIDTH`], with no maximum. The widen and narrow keys then
    /// move this width.
    pub fn set_width(&mut self, col: usize, width: usize) {
        if self.hand.len() <= col {
            self.hand.resize(add_or(col, 1, col), None);
        }
        if let Some(w) = self.hand.get_mut(col) {
            *w = Some(width.max(MIN_HAND_WIDTH));
        }
        if let Some(a) = self.adjust.get_mut(col) {
            *a = 0;
        }
    }

    /// The width column `col` would fit its widest cell at: the widest of
    /// its header and the cells measured since the last revision (the
    /// first [`crate::SAMPLE_ROWS`] rows and those shown, T1029), at least
    /// [`MIN_HAND_WIDTH`].
    #[must_use]
    pub fn natural_width(&self, col: usize) -> usize {
        let cells = self.measured.get(col).copied().unwrap_or(0);
        let header = self.geometry.headers.get(col).copied().unwrap_or(0);
        cells.max(header).max(MIN_HAND_WIDTH)
    }

    /// Fit column `col` to its widest cell (a double-clicked border or `=`,
    /// T1034), as a width set by hand.
    pub fn fit_width(&mut self, col: usize) {
        let width = self.natural_width(col);
        self.set_width(col, width);
    }

    /// The width each column was given by hand: a dragged or fitted width,
    /// or, for a column the widen and narrow keys moved, the width the last
    /// frame drew it at; `None` for a column left to measure itself. This
    /// is what a host keeps across a reload (T1034).
    #[must_use]
    pub fn hand_widths(&self) -> Vec<Option<usize>> {
        let cols = self.widths.len().max(self.hand.len());
        (0..cols)
            .map(|c| match self.hand.get(c).copied().flatten() {
                Some(w) => Some(w),
                None if self.width_adjustment(c) != 0 => self.widths.get(c).copied(),
                None => None,
            })
            .collect()
    }

    /// Give the columns the widths `widths` set by hand (from
    /// [`View::hand_widths`] of an earlier view of the same file or query).
    pub fn set_hand_widths(&mut self, widths: &[Option<usize>]) {
        self.hand = widths
            .iter()
            .map(|w| w.map(|w| w.max(MIN_HAND_WIDTH)))
            .collect();
        self.adjust.clear();
    }

    /// The row the selection extends from (T1032), by id.
    #[must_use]
    pub fn anchor(&self) -> Option<RowId> {
        self.anchor
    }

    /// Set the row the selection extends from.
    pub fn set_anchor(&mut self, anchor: Option<RowId>) {
        self.anchor = anchor;
    }

    /// Change the selection by `gesture` at shown row `row`, the shown
    /// rows' ids being `ids` in order (T1032). `Only` and `Toggle` move
    /// the anchor to the row; `Extend` selects from the anchor (or, with
    /// none or a hidden one, from `row`) through `row`, and nothing else.
    pub fn select_rows(&mut self, gesture: Gesture, row: usize, ids: &[RowId]) {
        let Some(&id) = ids.get(row) else {
            return;
        };
        match gesture {
            Gesture::Only => {
                self.selection.replace([id]);
                self.anchor = Some(id);
            }
            Gesture::Toggle => {
                self.selection.toggle(id);
                self.anchor = Some(id);
            }
            Gesture::Extend => {
                let from = self
                    .anchor
                    .and_then(|a| ids.iter().position(|i| *i == a))
                    .unwrap_or(row);
                if self.anchor.is_none() {
                    self.anchor = Some(id);
                }
                let (lo, hi) = (from.min(row), from.max(row));
                let range = ids.get(lo..=hi).unwrap_or_default();
                self.selection.replace(range.iter().copied());
            }
        }
    }
}

#[cfg(test)]
#[path = "hits_tests.rs"]
mod tests;
