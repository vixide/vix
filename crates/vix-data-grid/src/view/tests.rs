use super::*;
use std::cell::RefCell;
use std::collections::BTreeSet;

/// A grid over owned rows that records which rows were read.
struct Table {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    revision: u64,
    cursor: Option<Cursor>,
    edit: Option<String>,
    sort: Option<SortMark>,
    reads: RefCell<BTreeSet<usize>>,
    cell_calls: RefCell<usize>,
    checks: bool,
}

impl Table {
    fn new(headers: &[&str], rows: Vec<Vec<String>>) -> Self {
        Table {
            headers: headers.iter().map(ToString::to_string).collect(),
            rows,
            revision: 0,
            cursor: Some(Cursor {
                row: CursorRow::Data(0),
                col: 0,
            }),
            edit: None,
            sort: None,
            reads: RefCell::default(),
            cell_calls: RefCell::default(),
            checks: false,
        }
    }

    fn numbered(n: usize, cols: usize) -> Self {
        let headers: Vec<String> = (0..cols).map(|c| format!("h{c}")).collect();
        let refs: Vec<&str> = headers.iter().map(String::as_str).collect();
        Table::new(
            &refs,
            (0..n)
                .map(|r| (0..cols).map(|c| format!("r{r}c{c}")).collect())
                .collect(),
        )
    }

    /// The rows read since the last call.
    fn take_reads(&self) -> BTreeSet<usize> {
        std::mem::take(&mut self.reads.borrow_mut())
    }

    fn at(&mut self, row: usize) {
        self.cursor = Some(Cursor {
            row: CursorRow::Data(row),
            col: self.cursor.map_or(0, |c| c.col),
        });
    }
}

impl GridSource for Table {
    fn row_count(&self) -> usize {
        self.rows.len()
    }
    fn col_count(&self) -> usize {
        self.headers.len()
    }
    fn header(&self, col: usize) -> Cow<'_, str> {
        Cow::Borrowed(self.headers.get(col).map_or("", String::as_str))
    }
    fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        self.reads.borrow_mut().insert(row);
        *self.cell_calls.borrow_mut() += 1;
        Cow::Borrowed(
            self.rows
                .get(row)
                .and_then(|r| r.get(col))
                .map_or("", String::as_str),
        )
    }
    fn editable(&self) -> bool {
        true
    }
    fn revision(&self) -> u64 {
        self.revision
    }
    fn cursor(&self) -> Option<Cursor> {
        self.cursor
    }
    fn edit_buffer(&self) -> Option<&str> {
        self.edit.as_deref()
    }
    fn sort(&self) -> Option<SortMark> {
        self.sort
    }
    fn checkboxes(&self) -> bool {
        self.checks
    }
    fn row_id(&self, row: usize) -> crate::RowId {
        // Ids that are not positions, as the Table Editor's are not.
        crate::RowId::try_from(row).unwrap() + 100
    }
}

fn look() -> Look {
    Look::default()
}

/// Draw into a `w` x `h` buffer and return its lines, with the blank
/// cell after a wide character dropped so each line reads as shown.
fn draw(view: &mut View, source: &Table, w: u16, h: u16) -> Vec<String> {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    view.render(source, &look(), area, &mut buf);
    (0..h)
        .map(|y| {
            let mut line = String::new();
            let mut x = 0;
            while x < w {
                let symbol = buf[(x, y)].symbol();
                line.push_str(symbol);
                x += u16::try_from(display_width(symbol).max(1)).unwrap();
            }
            line
        })
        .collect()
}

/// The display column where `needle` starts on `line`.
fn column_of(line: &str, needle: &str) -> Option<usize> {
    line.find(needle).map(|i| display_width(&line[..i]))
}

#[test]
fn a_cjk_column_keeps_the_next_column_aligned() {
    let source = Table::new(
        &["name", "id"],
        vec![
            vec!["日本語".into(), "1".into()],
            vec!["ab".into(), "2".into()],
            vec!["😀".into(), "3".into()],
        ],
    );
    let lines = draw(&mut View::new(), &source, 40, 5);
    let at: Vec<_> = ["id", "1", "2", "3"]
        .iter()
        .zip(&lines)
        .map(|(n, l)| column_of(l, n))
        .collect();
    assert!(
        at.iter().all(|c| *c == at[0] && c.is_some()),
        "{lines:?} {at:?}"
    );
    assert_eq!(
        at[0],
        Some(7),
        "the CJK column is six columns wide plus its gap"
    );
}

#[test]
fn a_cut_cell_ends_in_an_ellipsis_and_keeps_alignment() {
    let wide = "漢".repeat(20);
    let source = Table::new(&["a", "b"], vec![vec![wide, "x".into()]]);
    let lines = draw(&mut View::new(), &source, 60, 3);
    assert!(lines[1].contains('\u{2026}'), "{lines:?}");
    // 24 columns (the band's maximum) and a gap.
    assert_eq!(column_of(&lines[1], "x"), Some(25), "{lines:?}");
}

#[test]
fn the_checkbox_column_draws_the_three_header_states() {
    let mut source = Table::numbered(3, 2);
    source.checks = true;
    let mut view = View::new();
    let lines = draw(&mut view, &source, 30, 4);
    assert!(lines[0].starts_with("[ ] h0"), "{lines:?}");
    assert!(lines[1].starts_with("[ ] r0c0"), "{lines:?}");
    view.selection_mut().toggle(101);
    let lines = draw(&mut view, &source, 30, 4);
    assert!(lines[0].starts_with("[-] h0"), "partial: {lines:?}");
    assert!(lines[2].starts_with("[x] r1c0"), "{lines:?}");
    assert!(lines[1].starts_with("[ ] r0c0"), "{lines:?}");
    view.selection_mut().toggle_all(&[100, 101, 102]);
    let lines = draw(&mut view, &source, 30, 4);
    assert!(lines[0].starts_with("[x] h0"), "checked: {lines:?}");
    // One-column ballot boxes where the host's font has them.
    let area = Rect::new(0, 0, 30, 4);
    let mut buf = Buffer::empty(area);
    view.set_check_glyphs(crate::CheckGlyphs::Ballot);
    assert_eq!(view.check_glyphs(), crate::CheckGlyphs::Ballot);
    view.render(&source, &look(), area, &mut buf);
    assert_eq!(buf[(0, 0)].symbol(), "\u{2611}");
    assert_eq!(buf[(2, 0)].symbol(), "h");
}

#[test]
fn a_click_on_the_checkbox_column_names_the_header_or_a_row() {
    let mut source = Table::numbered(50, 2);
    source.checks = true;
    source.at(30);
    let mut view = View::new();
    draw(&mut view, &source, 30, 6);
    assert_eq!(view.check_hit(1, 0), Some(CheckHit::Header));
    let first = view.visible_rows().start;
    assert_eq!(view.check_hit(0, 1), Some(CheckHit::Row(first)));
    assert_eq!(view.check_hit(2, 5), Some(CheckHit::Row(first + 4)));
    assert_eq!(view.check_hit(4, 1), None, "past the box column");
    assert_eq!(view.check_hit(0, 6), None, "below the grid");
    source.checks = false;
    draw(&mut view, &source, 30, 6);
    assert_eq!(view.check_hit(0, 0), None, "no column, no box");
}

#[test]
fn widen_and_narrow_adjust_a_column_within_its_band() {
    let source = Table::new(&["name"], vec![vec!["abcdef".into()]]);
    let mut view = View::new();
    draw(&mut view, &source, 40, 3);
    assert_eq!(view.widths(), &[6]);
    view.adjust_width(0, 2);
    draw(&mut view, &source, 40, 3);
    assert_eq!(view.widths(), &[8]);
    view.adjust_width(0, -40);
    draw(&mut view, &source, 40, 3);
    assert_eq!(view.widths(), &[3], "held to the band's minimum");
    assert_eq!(view.width_adjustment(0), -38);
    view.adjust_width(3, 1);
    assert_eq!(view.width_adjustment(3), 1);
}

#[test]
fn idle_frames_read_only_the_visible_rows() {
    let mut source = Table::numbered(10_000, 5);
    let mut view = View::new();
    draw(&mut view, &source, 80, 11);
    let first = source.take_reads();
    assert_eq!(
        first.len(),
        SAMPLE_ROWS,
        "the sample covers the 10 visible rows"
    );
    for _ in 0..3 {
        draw(&mut view, &source, 80, 11);
        assert_eq!(source.take_reads(), (0..10).collect(), "an idle frame");
    }
    // Scroll to the middle and the end: only the window is read.
    source.at(5_000);
    draw(&mut view, &source, 80, 11);
    assert_eq!(source.take_reads(), (4_991..5_001).collect());
    assert_eq!(view.visible_rows(), 4_991..5_001);
    source.at(9_999);
    draw(&mut view, &source, 80, 11);
    assert_eq!(source.take_reads(), (9_990..10_000).collect());
    assert_eq!(view.row_scroll(), 9_990);
    // Paging back up a window reads that window.
    source.at(9_980);
    draw(&mut view, &source, 80, 11);
    assert_eq!(source.take_reads(), (9_980..9_990).collect());
}

#[test]
fn a_new_revision_samples_again() {
    let mut source = Table::numbered(1_000, 2);
    let mut view = View::new();
    draw(&mut view, &source, 40, 6);
    source.take_reads();
    source.revision += 1;
    draw(&mut view, &source, 40, 6);
    assert_eq!(source.take_reads().len(), SAMPLE_ROWS);
}

#[test]
fn widths_widen_as_wider_cells_scroll_in_and_never_shrink_while_scrolling() {
    let mut rows: Vec<Vec<String>> = (0..200).map(|r| vec![format!("{r}"), "x".into()]).collect();
    rows[150][0] = "a much wider cell".into();
    let mut source = Table::new(&["n", "x"], rows);
    let mut view = View::new();
    draw(&mut view, &source, 60, 6);
    assert_eq!(view.widths()[0], 3, "header and sample: the minimum");
    source.at(150);
    draw(&mut view, &source, 60, 6);
    assert_eq!(view.widths()[0], 17, "widened by the visible row");
    source.at(0);
    draw(&mut view, &source, 60, 6);
    assert_eq!(view.widths()[0], 17, "scrolling back does not narrow it");
    // An edit is a new revision: the widths are measured afresh.
    source.revision += 1;
    draw(&mut view, &source, 60, 6);
    assert_eq!(view.widths()[0], 3);
}

#[test]
fn the_horizontal_scroll_is_remembered_and_follows_the_cursor() {
    let mut source = Table::numbered(3, 12);
    let mut view = View::new();
    source.cursor = Some(Cursor {
        row: CursorRow::Data(0),
        col: 11,
    });
    draw(&mut view, &source, 30, 4);
    let scrolled = view.col_scroll();
    assert!(scrolled > 0);
    assert!(view.visible_cols().contains(&11));
    // Moving left inside the visible columns keeps the offset.
    source.cursor = Some(Cursor {
        row: CursorRow::Data(0),
        col: scrolled + 1,
    });
    draw(&mut view, &source, 30, 4);
    assert_eq!(view.col_scroll(), scrolled, "remembered");
    // Moving left of it scrolls back.
    source.cursor = Some(Cursor {
        row: CursorRow::Data(0),
        col: 0,
    });
    draw(&mut view, &source, 30, 4);
    assert_eq!(view.col_scroll(), 0);
}

#[test]
fn the_sort_marker_and_edit_buffer_are_drawn() {
    let mut source = Table::numbered(2, 2);
    source.sort = Some(SortMark {
        col: 1,
        ascending: false,
    });
    source.edit = Some("ty".into());
    let lines = draw(&mut View::new(), &source, 40, 3);
    assert!(lines[0].contains("\u{25bc}h1"), "{lines:?}");
    assert!(lines[1].starts_with("ty   "), "{lines:?}");
    source.sort = Some(SortMark {
        col: 0,
        ascending: true,
    });
    source.cursor = Some(Cursor {
        row: CursorRow::Header,
        col: 1,
    });
    let lines = draw(&mut View::new(), &source, 40, 3);
    assert!(lines[0].starts_with("\u{25b2}h0"), "{lines:?}");
    assert!(lines[0].contains(" ty "), "editing the header: {lines:?}");
}

#[test]
fn highlight_styles_the_cell_or_the_whole_row() {
    let source = Table::numbered(3, 3);
    let selected = Style::new().add_modifier(ratatui_core::style::Modifier::REVERSED);
    let area = Rect::new(0, 0, 30, 4);
    for (highlight, gap_selected) in [(Highlight::Cell, false), (Highlight::Row, true)] {
        let mut buf = Buffer::empty(area);
        let look = Look {
            selected,
            highlight,
            ..Look::default()
        };
        View::new().render(&source, &look, area, &mut buf);
        assert_eq!(buf[(0, 1)].style().add_modifier, selected.add_modifier);
        let gap = buf[(4, 1)].style().add_modifier == selected.add_modifier;
        assert_eq!(gap, gap_selected, "{highlight:?}");
        let second = buf[(5, 1)].style().add_modifier == selected.add_modifier;
        assert_eq!(second, gap_selected, "{highlight:?}");
    }
    let mut buf = Buffer::empty(area);
    let look = Look {
        selected,
        highlight: Highlight::None,
        ..Look::default()
    };
    View::new().render(&source, &look, area, &mut buf);
    assert_ne!(buf[(0, 1)].style().add_modifier, selected.add_modifier);
}

#[test]
fn column_width_rules_bound_fix_and_adjust() {
    let view = View {
        measured: vec![50, 2],
        ..View::default()
    };
    assert_eq!(view.width_of(0, ColumnWidth::auto(3, 24), 4), 24);
    assert_eq!(view.width_of(1, ColumnWidth::auto(3, 24), 1), 3);
    assert_eq!(view.width_of(1, ColumnWidth::auto(1, 24), 1), 2);
    let fixed = ColumnWidth {
        fixed: Some(10),
        delta: -9,
        ..ColumnWidth::auto(3, 40)
    };
    assert_eq!(view.width_of(0, fixed, 4), 3, "floored at the minimum");
    let wider = ColumnWidth {
        delta: 5,
        ..ColumnWidth::auto(3, 40)
    };
    assert_eq!(view.width_of(1, wider, 4), 9);
    let huge = ColumnWidth {
        delta: i32::MIN,
        ..ColumnWidth::auto(3, 40)
    };
    assert_eq!(view.width_of(0, huge, 4), 3);
}

#[test]
fn empty_tiny_and_short_grids_draw_without_panicking() {
    let mut view = View::new();
    let empty = Table::new(&[], Vec::new());
    draw(&mut view, &empty, 10, 3);
    assert_eq!(view.visible_cols(), [0usize; 0]);
    let one = Table::numbered(1, 1);
    draw(&mut view, &one, 1, 1);
    draw(&mut view, &one, 0, 0);
    let mut v = View::new();
    v.follow_row(5, 0, 0);
    assert_eq!(v.row_scroll(), 0);
    v.follow_row(5, 2, 10);
    assert_eq!(v.row_scroll(), 4);
    v.follow_row(9, 20, 10);
    assert_eq!(v.row_scroll(), 0, "everything fits");
    v.set_row_scroll(3);
    v.set_col_scroll(2);
    v.invalidate();
    assert_eq!((v.row_scroll(), v.col_scroll()), (3, 2));
}
