//! The results grid over the shared grid view (`vix-data-grid`, T1029):
//! `DbCells` reads the filtered, sorted rows with staged values in place,
//! and colors rows by their staged change or plan mark.

use std::borrow::Cow;

use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};
use vix_data_grid::{ColumnWidth, Cursor, CursorRow, GridSource, Highlight, Look, RowId, SortMark};

use super::super::edit_surfaces::data_grid;
use super::super::trunc;
use crate::app::App;
use crate::theme;

/// The workbench's results pane: headers, filtered rows, and a row count.
/// The shared grid (`vix-data-grid`, T1029) sizes, scrolls and draws it,
/// reading only the rows on screen.
pub(super) fn draw_db_results(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(b) = app.db.as_mut() else {
        return;
    };
    let focused = b.focus == crate::db::Pane::Results;
    // The selected rows' summary (T1180), along the pane's bottom border.
    let summary = b.selection_summary().map(|s| format!(" {} ", s.text()));
    let filtered = b.shown_rows();
    let filter_note = if b.grid.filter.is_empty() && !b.grid.filtering {
        String::new()
    } else {
        format!("/{} ", b.grid.filter)
    };
    let server_note = b
        .server_filter()
        .map_or_default(|clause| format!("WHERE {} ", trunc(clause, 40)));
    // "N of M selected" (T1031), the rows a filter hides counted apart.
    let ids: Vec<RowId> = filtered
        .iter()
        .filter_map(|r| RowId::try_from(*r).ok())
        .collect();
    let selected = vix_data_grid::selected(b.grid_view().selection().count(&ids));
    let selected = if selected.is_empty() {
        selected
    } else {
        format!("\u{2014} {selected} ")
    };
    let title = format!(
        " {} \u{2014} {} {server_note}{filter_note}{selected}",
        t!("ui.db_results"),
        t!("msg.db_rows", count = filtered.len())
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(focused))
        .title(title)
        .title_bottom(summary.unwrap_or_default());
    let body = block.inner(area);
    frame.render_widget(block, area);
    if b.grid.headers.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                t!("ui.db_results_empty").to_string(),
                theme::dim(),
            ))),
            body,
        );
        return;
    }
    // The grid's `scroll`/`col_off` mirror the view's offsets both ways, so
    // code that moves them (a column step, a staged insert) is honored.
    let mut view = std::mem::take(b.grid_view_mut());
    view.set_row_scroll(b.grid.scroll);
    view.set_col_scroll(b.grid.col_off);
    {
        let cells = DbCells {
            b,
            filtered: &filtered,
            marks: b.plan_marks(),
            revision: results_revision(b),
        };
        let highlight = if focused {
            Highlight::Row
        } else {
            Highlight::None
        };
        let look = Look {
            base: Style::default(),
            ..data_grid::look(highlight, theme::title(false))
        };
        data_grid::draw_grid(frame, body, filtered.len(), |buf, rect| {
            view.render(&cells, &look, rect, buf);
            view.row_scroll()
        });
    }
    b.grid.scroll = view.row_scroll();
    b.grid.col_off = view.col_scroll();
    *b.grid_view_mut() = view;
}

/// A number that changes when the results grid shows different rows: a new
/// result set (`Grid::set` moves in rows allocated while the old ones were
/// still alive, so their address differs), streamed rows (the length), a
/// filter, a sort or a staged edit. The grid's fields are public, so it
/// cannot count its own changes; this derives one.
fn results_revision(b: &crate::db::Browser) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    b.grid.rows.as_ptr().addr().hash(&mut h);
    b.grid.rows.len().hash(&mut h);
    b.grid.headers.hash(&mut h);
    b.grid.filter.hash(&mut h);
    for key in b.results_sort_keys() {
        (key.col, key.ascending).hash(&mut h);
    }
    b.edits.len().hash(&mut h);
    h.finish()
}

/// The results grid as `vix-data-grid` reads it: the filtered, sorted rows,
/// with staged values in place of loaded ones.
struct DbCells<'a> {
    /// The workbench.
    b: &'a crate::db::Browser,
    /// Indices into `grid.rows`, in display order.
    filtered: &'a [usize],
    /// `EXPLAIN` plan marks per row (T776), looked up once per frame.
    marks: Option<&'a [crate::db::results::Mark]>,
    /// See [`results_revision`].
    revision: u64,
}

impl GridSource for DbCells<'_> {
    fn row_count(&self) -> usize {
        self.filtered.len()
    }

    fn col_count(&self) -> usize {
        self.b.grid.headers.len()
    }

    fn header(&self, col: usize) -> Cow<'_, str> {
        Cow::Borrowed(self.b.grid.headers.get(col).map_or("", String::as_str))
    }

    fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        let Some(&ri) = self.filtered.get(row) else {
            return Cow::Borrowed("");
        };
        Cow::Borrowed(self.b.staged_value(ri, col).unwrap_or_else(|| {
            self.b
                .grid
                .rows
                .get(ri)
                .and_then(|r| r.get(col))
                .map_or("", String::as_str)
        }))
    }

    fn editable(&self) -> bool {
        self.b.editable()
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn cursor(&self) -> Option<Cursor> {
        Some(Cursor {
            row: CursorRow::Data(self.b.grid.sel),
            col: self.b.grid.cur_col,
        })
    }

    fn sort(&self) -> Option<SortMark> {
        self.b.results_sort_keys().first().copied()
    }

    /// Every key, numbered by priority in the header when there are
    /// several (`▲1`, `▼2`), as in the Table Editor (T1034).
    fn sort_keys(&self) -> Vec<SortMark> {
        self.b.results_sort_keys()
    }

    /// The results grid always has the checkbox column (T1031).
    fn checkboxes(&self) -> bool {
        true
    }

    /// A row's id is its place in arrival order, which a sort or a filter
    /// never changes.
    fn row_id(&self, row: usize) -> RowId {
        self.filtered
            .get(row)
            .and_then(|r| RowId::try_from(*r).ok())
            .unwrap_or(RowId::MAX)
    }

    /// A plan tree (rows carrying marks) gets a wider first column so the
    /// indented node titles stay readable.
    fn column_width(&self, col: usize) -> ColumnWidth {
        let wide = self.marks.is_some() && col == 0;
        ColumnWidth::auto(1, if wide { 60 } else { 24 })
    }

    /// A row with staged changes is colored by kind: changed cells of a
    /// modified row bold yellow, a new row bold green, a row staged for
    /// deletion red and struck through. Other rows take the row's plan-tree
    /// mark (T776): the slowest nodes bold red, a far-off row estimate yellow.
    fn cell_style(&self, row: usize, col: usize, selected: bool) -> Option<Style> {
        use crate::db::staging::ChangeKind;
        let ri = *self.filtered.get(row)?;
        let base = if selected {
            theme::selected()
        } else {
            Style::default()
        };
        let style = match self.b.row_change(ri) {
            Some(ChangeKind::Deleted) => base.patch(
                Style::default()
                    .fg(Color::Red)
                    .add_modifier(Modifier::CROSSED_OUT),
            ),
            Some(ChangeKind::Inserted) => base.patch(
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
            Some(ChangeKind::Modified) if self.b.staged_value(ri, col).is_some() => {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            }
            Some(ChangeKind::Modified) => base,
            None => {
                let mark = self
                    .marks
                    .and_then(|m| m.get(ri))
                    .copied()
                    .unwrap_or_default();
                if selected {
                    base
                } else if mark.hot {
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
                } else if mark.warn {
                    Style::default().fg(Color::Yellow)
                } else {
                    base
                }
            }
        };
        Some(style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Browser;
    use crate::db::results::Mark;

    #[test]
    fn plan_marks_and_staged_rows_pick_the_cell_style() {
        // Plan marks color unselected rows: hot red, a misestimate yellow.
        let mut plan = Browser::new(Vec::new());
        plan.grid.set(
            vec!["node".into()],
            vec![vec!["scan".into()], vec!["est".into()]],
        );
        let marks = [
            Mark {
                hot: true,
                warn: false,
            },
            Mark {
                hot: false,
                warn: true,
            },
        ];
        let cells = DbCells {
            b: &plan,
            filtered: &[0, 1],
            marks: Some(&marks),
            revision: 0,
        };
        assert_eq!(cells.cell_style(0, 0, false).unwrap().fg, Some(Color::Red));
        assert_eq!(
            cells.cell_style(1, 0, false).unwrap().fg,
            Some(Color::Yellow)
        );
        assert_eq!(cells.cell_style(1, 0, true), Some(theme::selected()));
        assert_eq!(cells.column_width(0).max, 60, "a plan tree's first column");
        assert_eq!(cells.cell(5, 0), "", "past the end");
    }

    #[test]
    fn several_sort_keys_sort_the_rows_and_are_numbered_in_the_header() {
        let mut b = Browser::new(Vec::new());
        let row = |d: &str, n: &str| vec![d.to_string(), n.to_string()];
        b.grid.set(
            vec!["dept".into(), "name".into()],
            vec![row("ops", "ann"), row("dev", "bob"), row("ops", "cyd")],
        );
        b.sort_results(0, false);
        b.sort_results(1, true);
        b.sort_results(1, true); // the second key descending
        let filtered = b.shown_rows();
        assert_eq!(filtered, vec![1, 2, 0]);
        let cells = DbCells {
            b: &b,
            filtered: &filtered,
            marks: None,
            revision: results_revision(&b),
        };
        let look = data_grid::look(Highlight::None, theme::title(false));
        let mut view = vix_data_grid::View::new();
        let area = Rect::new(0, 0, 40, 5);
        let mut buf = Buffer::empty(area);
        view.render(&cells, &look, area, &mut buf);
        let line = |y: u16| -> String { (0..40).map(|x| buf[(x, y)].symbol()).collect() };
        let header = line(0);
        assert!(header.contains("\u{25b2}1dept"), "{header:?}");
        assert!(header.contains("\u{25bc}2name"), "{header:?}");
        assert!(line(1).contains("bob") && line(2).contains("cyd") && line(3).contains("ann"));
        // A plain sort on one column goes back to one unnumbered key.
        b.sort_results(1, false);
        let filtered = b.shown_rows();
        let cells = DbCells {
            b: &b,
            filtered: &filtered,
            marks: None,
            revision: results_revision(&b),
        };
        let mut buf = Buffer::empty(area);
        view.render(&cells, &look, area, &mut buf);
        let header: String = (0..40).map(|x| buf[(x, 0)].symbol()).collect();
        assert!(
            header.contains("\u{25b2}name") && !header.contains('1'),
            "{header:?}"
        );
    }
}
