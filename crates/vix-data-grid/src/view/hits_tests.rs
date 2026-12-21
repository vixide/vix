//! Hit testing against the last frame drawn away from the screen's corner:
//! the frame's edges, a row's position, a drag past the edges, fitting a
//! column and the widths kept from the keys (a mutation pass found these
//! unchecked in this crate). One mutant stays and is equivalent:
//! `Geometry::contains` with `y <= frame.bottom()` lets the line past the
//! frame through, but no shown row is ever on it (`row_at` finds none) and
//! `header_at` asks for the frame's top line, so no public answer changes.

use std::borrow::Cow;

use crate::{Buffer, Cursor, CursorRow, GridSource, Look, Rect, View};

/// `n` rows of two short columns, the cursor on `at`.
struct Rows {
    n: usize,
    at: usize,
}

impl GridSource for Rows {
    fn row_count(&self) -> usize {
        self.n
    }
    fn col_count(&self) -> usize {
        2
    }
    fn header(&self, col: usize) -> Cow<'_, str> {
        Cow::Owned(format!("h{col}"))
    }
    fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        Cow::Owned(if col == 0 {
            format!("{row}")
        } else {
            "a longer cell".to_string()
        })
    }
    fn editable(&self) -> bool {
        false
    }
    fn revision(&self) -> u64 {
        0
    }
    fn cursor(&self) -> Option<Cursor> {
        Some(Cursor {
            row: CursorRow::Data(self.at),
            col: 0,
        })
    }
}

/// The frame: at (2, 3), 30 wide and 6 high, so a header line and 5 rows.
const AREA: Rect = Rect {
    x: 2,
    y: 3,
    width: 30,
    height: 6,
};

fn drawn(n: usize, at: usize) -> View {
    let mut view = View::new();
    let mut buf = Buffer::empty(Rect::new(0, 0, 40, 12));
    view.render(&Rows { n, at }, &Look::default(), AREA, &mut buf);
    view
}

#[test]
fn a_point_is_on_a_row_only_inside_the_frame() {
    let view = drawn(10, 0);
    assert_eq!(
        view.row_at(2, 4),
        Some(0),
        "the first column of the first row"
    );
    assert_eq!(
        view.row_at(31, 8),
        Some(4),
        "the last column of the last line"
    );
    assert_eq!(view.row_at(1, 4), None, "left of the frame");
    assert_eq!(view.row_at(32, 4), None, "the column past its right edge");
    assert_eq!(view.row_at(5, 9), None, "the line past its bottom");
    assert_eq!(view.row_at(5, 3), None, "the header line is no row");
    assert_eq!(view.row_at(5, 2), None, "above the frame");
}

#[test]
fn a_shown_row_has_a_position_and_a_hidden_one_has_none() {
    let view = drawn(10, 0);
    assert_eq!(view.row_position(0), Some((2, 4)));
    assert_eq!(view.row_position(3), Some((2, 7)));
    assert_eq!(view.row_position(9), None, "below the frame");
    let scrolled = drawn(30, 20);
    let first = (0..30)
        .find(|&r| scrolled.row_position(r).is_some())
        .unwrap();
    assert!(first > 0, "the view scrolled to row 20");
    assert_eq!(scrolled.row_position(first), Some((2, 4)));
    assert_eq!(scrolled.row_position(first - 1), None);
}

#[test]
fn a_drag_past_an_edge_reaches_one_row_beyond_it() {
    let view = drawn(30, 20);
    let first = (0..30).find(|&r| view.row_position(r).is_some()).unwrap();
    assert_eq!(view.drag_row(4, 30), Some(first), "on the first row's line");
    assert_eq!(
        view.drag_row(3, 30),
        Some(first - 1),
        "on the header line: one above"
    );
    assert_eq!(view.drag_row(5, 30), Some(first + 1));
    assert_eq!(
        view.drag_row(11, 30),
        Some(first + 5),
        "below the rows: one below them"
    );
    assert_eq!(
        view.drag_row(11, first + 3),
        Some(first + 2),
        "never past the last row"
    );
    assert_eq!(view.drag_row(4, 0), None, "no rows");
}

#[test]
fn fitting_a_column_keeps_its_natural_width_as_a_hand_width() {
    let mut view = drawn(5, 0);
    assert_eq!(view.hand_widths(), vec![None, None]);
    let natural = view.natural_width(1);
    assert!(natural >= "a longer cell".len(), "{natural}");
    view.fit_width(1);
    assert_eq!(view.hand_widths(), vec![None, Some(natural)]);
}

#[test]
fn a_width_moved_with_the_keys_is_kept_as_drawn() {
    let mut view = View::new();
    view.adjust_width(1, -2);
    let mut buf = Buffer::empty(Rect::new(0, 0, 40, 12));
    view.render(&Rows { n: 5, at: 0 }, &Look::default(), AREA, &mut buf);
    let kept = view.hand_widths();
    assert_eq!(kept.first(), Some(&None), "an untouched column stays unset");
    let narrowed = kept
        .get(1)
        .copied()
        .flatten()
        .expect("the narrowed column is kept");
    assert!(
        narrowed < view.natural_width(1),
        "{narrowed} is narrower than it would fit"
    );
}
