//! The pointer over a small grid: clicks, drags past the edges, Shift and
//! Ctrl clicks, the right click, header sorting and border resizing.

use std::borrow::Cow;
use std::time::{Duration, Instant};

use vix_input::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use super::*;
use crate::{
    ActionOutcome, Buffer, Cursor, CursorRow, GridAction, GridSource, Look, Rect, RowId, SortMark,
    Surface, View, add_sort_key, cycle_sort_keys, run,
};

/// Rows of numbers, the cursor and a view, as a grid would hold them.
struct Fake {
    rows: Vec<Vec<String>>,
    row: usize,
    col: usize,
    keys: Vec<SortMark>,
    view: View,
    checks: bool,
}

impl Fake {
    fn new(n: usize) -> Self {
        Fake {
            rows: (0..n)
                .map(|r| vec![format!("{r}"), format!("w{r}")])
                .collect(),
            row: 0,
            col: 0,
            keys: Vec::new(),
            view: View::new(),
            checks: true,
        }
    }

    /// Draw into a 40 by `height` area at (0, 0): header line, then rows.
    fn draw(&mut self, height: u16) {
        let area = Rect::new(0, 0, 40, height);
        let mut buf = Buffer::empty(area);
        let mut view = std::mem::take(&mut self.view);
        view.render(&*self, &Look::default(), area, &mut buf);
        self.view = view;
    }

    fn selected(&self) -> Vec<RowId> {
        self.view.selection().ids().collect()
    }
}

impl GridSource for Fake {
    fn row_count(&self) -> usize {
        self.rows.len()
    }
    fn col_count(&self) -> usize {
        2
    }
    fn header(&self, col: usize) -> Cow<'_, str> {
        Cow::Owned(format!("h{col}"))
    }
    fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        Cow::Borrowed(
            self.rows
                .get(row)
                .and_then(|r| r.get(col))
                .map_or("", String::as_str),
        )
    }
    fn editable(&self) -> bool {
        false
    }
    fn revision(&self) -> u64 {
        0
    }
    fn cursor(&self) -> Option<Cursor> {
        Some(Cursor {
            row: CursorRow::Data(self.row),
            col: self.col,
        })
    }
    fn sort_keys(&self) -> Vec<SortMark> {
        self.keys.clone()
    }
    fn checkboxes(&self) -> bool {
        self.checks
    }
}

impl GridControl for Fake {
    fn surface(&self) -> Surface {
        Surface::TableEditor
    }
    fn view(&self) -> &View {
        &self.view
    }
    fn view_mut(&mut self) -> &mut View {
        &mut self.view
    }
    fn shown_ids(&self) -> Vec<RowId> {
        (0..self.rows.len())
            .filter_map(|r| RowId::try_from(r).ok())
            .collect()
    }
    fn cursor_row(&self) -> Option<usize> {
        Some(self.row)
    }
    fn set_cursor_row(&mut self, row: usize) {
        self.row = row;
    }
    fn selectable(&self) -> bool {
        self.checks
    }
    fn sort_by(&mut self, col: usize, add: bool) -> Option<String> {
        self.col = col;
        self.keys = if add {
            add_sort_key(&self.keys, col)
        } else {
            cycle_sort_keys(&self.keys, col)
        };
        None
    }
    fn headers(&self) -> Vec<String> {
        vec!["h0".into(), "h1".into()]
    }
    fn action_rows(&self) -> Vec<Vec<String>> {
        self.view
            .selection()
            .ids()
            .filter_map(|id| usize::try_from(id).ok())
            .filter_map(|r| self.rows.get(r).cloned())
            .collect()
    }
}

fn ev(kind: MouseEventKind, x: u16, y: u16, modifiers: KeyModifiers) -> MouseEvent {
    MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers,
    }
}

fn down(x: u16, y: u16, m: KeyModifiers) -> MouseEvent {
    ev(MouseEventKind::Down(MouseButton::Left), x, y, m)
}

/// The checkbox column is 4 wide ("[ ] "), so x = 6 is in the first column.
const X: u16 = 6;

#[test]
fn a_click_selects_one_row_and_a_drag_extends_scrolling_past_the_edge() {
    let mut g = Fake::new(20);
    let mut p = Pointer::new();
    let now = Instant::now();
    g.draw(6); // header + 5 rows: 0..5
    assert_eq!(
        p.on_mouse(&mut g, down(X, 2, KeyModifiers::NONE), now),
        PointerOutcome::Handled
    );
    assert_eq!((g.row, g.selected()), (1, vec![1]), "row 1 is on line 2");
    let drag = ev(
        MouseEventKind::Drag(MouseButton::Left),
        X,
        4,
        KeyModifiers::NONE,
    );
    p.on_mouse(&mut g, drag, now);
    assert_eq!(g.selected(), vec![1, 2, 3]);
    // Held below the bottom: one row per event or tick, the view following.
    let below = ev(
        MouseEventKind::Drag(MouseButton::Left),
        X,
        9,
        KeyModifiers::NONE,
    );
    p.on_mouse(&mut g, below, now);
    assert_eq!(g.row, 5, "one past the last shown row");
    g.draw(6);
    assert!(p.tick(&mut g));
    assert_eq!(g.row, 6);
    g.draw(6);
    assert_eq!(g.view.row_scroll(), 2, "the grid scrolled one row per tick");
    assert_eq!(g.selected(), (1..=6).collect::<Vec<_>>());
    let up = ev(
        MouseEventKind::Up(MouseButton::Left),
        X,
        9,
        KeyModifiers::NONE,
    );
    assert_eq!(p.on_mouse(&mut g, up, now), PointerOutcome::Handled);
    assert!(!p.dragging() && !p.tick(&mut g));
    // Above the top edge it goes back up.
    p.on_mouse(&mut g, down(X, 1, KeyModifiers::NONE), now);
    let above = ev(
        MouseEventKind::Drag(MouseButton::Left),
        X,
        0,
        KeyModifiers::NONE,
    );
    p.on_mouse(&mut g, above, now);
    assert_eq!(g.row, 1, "one row above the first shown (row 2)");
}

#[test]
fn shift_extends_from_the_anchor_and_ctrl_toggles_one_row() {
    let mut g = Fake::new(8);
    let mut p = Pointer::new();
    let now = Instant::now();
    g.draw(9);
    p.on_mouse(&mut g, down(X, 2, KeyModifiers::NONE), now);
    p.on_mouse(
        &mut g,
        ev(
            MouseEventKind::Up(MouseButton::Left),
            X,
            2,
            KeyModifiers::NONE,
        ),
        now,
    );
    p.on_mouse(&mut g, down(X, 5, KeyModifiers::SHIFT), now);
    assert_eq!(g.selected(), vec![1, 2, 3, 4]);
    p.on_mouse(&mut g, down(X, 3, KeyModifiers::CONTROL), now);
    assert_eq!(g.selected(), vec![1, 3, 4], "Ctrl removes row 2");
    p.on_mouse(&mut g, down(X, 8, KeyModifiers::CONTROL), now);
    assert_eq!(g.selected(), vec![1, 3, 4, 7], "and adds row 7");
    // Cmd (Super) is Ctrl on macOS only.
    p.on_mouse(&mut g, down(X, 7, KeyModifiers::SUPER), now);
    if cfg!(target_os = "macos") {
        assert_eq!(g.selected(), vec![1, 3, 4, 6, 7]);
    } else {
        assert_eq!(g.selected(), vec![6], "a plain click elsewhere");
    }
    // From the keyboard: Shift moves extend from the anchor.
    g.view.selection_mut().clear();
    g.view.set_anchor(None);
    g.row = 2;
    crate::extend_by_key(&mut g, 2, 3);
    crate::extend_by_key(&mut g, 3, 4);
    assert_eq!((g.row, g.selected()), (4, vec![2, 3, 4]));
    crate::extend_by_key(&mut g, 4, 1);
    assert_eq!(g.selected(), vec![1, 2]);
    // Without a checkbox column Ctrl+click says why and only moves.
    g.checks = false;
    let note = p.on_mouse(&mut g, down(X, 3, KeyModifiers::CONTROL), now);
    assert!(matches!(note, PointerOutcome::Note(_)));
    assert_eq!(g.row, 2);
}

#[test]
fn a_right_click_keeps_a_selected_row_and_selects_an_unselected_one() {
    let mut g = Fake::new(6);
    let mut p = Pointer::new();
    let now = Instant::now();
    g.draw(7);
    p.on_mouse(&mut g, down(X, 1, KeyModifiers::NONE), now);
    p.on_mouse(&mut g, down(X, 3, KeyModifiers::SHIFT), now);
    let right = |y| {
        ev(
            MouseEventKind::Down(MouseButton::Right),
            X,
            y,
            KeyModifiers::NONE,
        )
    };
    assert_eq!(
        p.on_mouse(&mut g, right(2), now),
        PointerOutcome::Menu { x: X, y: 2 }
    );
    assert_eq!(g.selected(), vec![0, 1, 2], "kept");
    p.on_mouse(&mut g, right(5), now);
    assert_eq!(g.selected(), vec![4], "only the clicked row");
    assert_eq!(
        p.on_mouse(&mut g, right(0), now),
        PointerOutcome::Ignored,
        "header"
    );
    // The menu's actions act on the selection.
    p.on_mouse(&mut g, down(X, 2, KeyModifiers::SHIFT), now);
    let Ok(ActionOutcome::Copy(csv, _)) = run(&mut g, GridAction::CopyCsv) else {
        panic!("copies");
    };
    assert_eq!(csv, "h0,h1\n1,w1\n2,w2\n3,w3\n4,w4\n");
    assert_eq!(
        run(&mut g, GridAction::CopySqlInsert),
        Err("ui.grid_reason_results_only")
    );
    run(&mut g, GridAction::ClearSelection).unwrap();
    assert_eq!(g.selected(), Vec::<RowId>::new());
    assert_eq!(
        crate::refusal(&g, GridAction::ClearSelection),
        Some("ui.grid_reason_nothing_selected")
    );
    run(&mut g, GridAction::SelectAll).unwrap();
    assert_eq!(g.selected().len(), 6);
}

#[test]
fn header_clicks_sort_and_borders_resize_and_fit() {
    let mut g = Fake::new(3);
    g.rows[1][1] = "a much wider cell".into();
    let mut p = Pointer::new();
    let t0 = Instant::now();
    g.draw(5);
    let widths = g.view.widths().to_vec();
    // Column 0 starts at x 4; its border is the gap after it.
    let border = 4 + u16::try_from(widths[0]).unwrap();
    assert_eq!(g.view.header_at(4, 0), Some(HeaderHit::Cell(0)));
    assert_eq!(g.view.header_at(border, 0), Some(HeaderHit::Border(0)));
    p.on_mouse(&mut g, down(border + 2, 0, KeyModifiers::NONE), t0);
    assert_eq!(
        g.keys,
        vec![SortMark {
            col: 1,
            ascending: true
        }]
    );
    p.on_mouse(&mut g, down(4, 0, KeyModifiers::SHIFT), t0);
    assert_eq!(g.keys.len(), 2, "Shift+click adds a second key");
    g.draw(5);
    let header: String = {
        let area = Rect::new(0, 0, 40, 5);
        let mut buf = Buffer::empty(area);
        let mut view = std::mem::take(&mut g.view);
        view.render(&g, &Look::default(), area, &mut buf);
        g.view = view;
        (0..40).map(|x| buf[(x, 0)].symbol().to_string()).collect()
    };
    assert!(
        header.contains("\u{25b2}2h0") && header.contains("\u{25b2}1h1"),
        "{header}"
    );
    // Drag the border left past the minimum, then right with no maximum.
    let border = 4 + u16::try_from(g.view.widths()[0]).unwrap();
    p.on_mouse(&mut g, down(border, 0, KeyModifiers::NONE), t0);
    let drag = |x| {
        ev(
            MouseEventKind::Drag(MouseButton::Left),
            x,
            0,
            KeyModifiers::NONE,
        )
    };
    p.on_mouse(&mut g, drag(0), t0);
    g.draw(5);
    assert_eq!(g.view.widths()[0], MIN_HAND_WIDTH);
    p.on_mouse(&mut g, drag(200), t0);
    g.draw(5);
    assert!(
        g.view.widths()[0] > 150,
        "no maximum: {:?}",
        g.view.widths()
    );
    p.on_mouse(
        &mut g,
        ev(
            MouseEventKind::Up(MouseButton::Left),
            200,
            0,
            KeyModifiers::NONE,
        ),
        t0,
    );
    assert_eq!(g.view.hand_widths()[0], g.view.widths().first().copied());
    // A double click on column 1's border fits it to its widest cell.
    g.view.set_col_scroll(1);
    g.col = 1;
    g.draw(5);
    let border = 4 + u16::try_from(g.view.widths()[1]).unwrap();
    p.on_mouse(&mut g, down(border, 0, KeyModifiers::NONE), t0);
    let t1 = t0.checked_add(Duration::from_millis(100)).unwrap();
    p.on_mouse(&mut g, down(border, 0, KeyModifiers::NONE), t1);
    g.draw(5);
    assert_eq!(g.view.widths()[1], "a much wider cell".len());
    // The widen and narrow keys then move the hand-set width, past the band.
    g.view.adjust_width(1, 30);
    g.draw(5);
    assert_eq!(g.view.widths()[1], "a much wider cell".len() + 30);
    // A width set by hand carries over to a new view of the same grid.
    let kept = g.view.hand_widths();
    let mut again = View::new();
    again.set_hand_widths(&kept);
    g.view = again;
    g.draw(5);
    assert_eq!(g.view.widths()[1], "a much wider cell".len() + 30);
}

#[test]
fn a_click_on_a_box_toggles_it_and_the_header_box_toggles_all() {
    let mut g = Fake::new(3);
    let mut p = Pointer::new();
    let now = Instant::now();
    g.draw(5);
    p.on_mouse(&mut g, down(0, 2, KeyModifiers::NONE), now);
    assert_eq!(g.selected(), vec![1]);
    p.on_mouse(&mut g, down(0, 0, KeyModifiers::NONE), now);
    assert_eq!(g.selected(), vec![0, 1, 2]);
    assert_eq!(
        p.on_mouse(&mut g, down(0, 9, KeyModifiers::NONE), now),
        PointerOutcome::Ignored
    );
}
