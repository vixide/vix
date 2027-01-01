//! The thin TUI side of the shared grid (`vix-data-grid`, T1029): the host
//! styles, and a scrollbar beside the rows showing where the view is in the
//! whole row count.

use ratatui::prelude::*;
use vix_data_grid::{Highlight, Look, SelectionCount, Summary};

use crate::app::App;
use crate::geo::Geo;
use crate::theme;
use crate::ui::draw_scrollbar;

/// The theme's grid styles: base cells, `header` for the header row, and
/// the selection in reversed video.
pub(in crate::ui) fn look(highlight: Highlight, header: Style) -> Look {
    Look {
        base: theme::base(),
        header,
        selected: theme::selected(),
        highlight,
    }
}

/// " N of M selected" (T1031) with its leading gap, or nothing.
fn selection_note(count: SelectionCount) -> String {
    let note = vix_data_grid::selected(count);
    if note.is_empty() {
        note
    } else {
        format!("{note}  ")
    }
}

/// A status line: the position and selection count, the selection summary
/// (T1180) and `info`. What is being typed (`typing`) comes before the
/// summary and a key hint after it, so a narrow line cuts what matters less.
fn status_line(
    pos: String,
    summary: Option<&Summary>,
    info: String,
    typing: bool,
) -> Line<'static> {
    let summary = summary.map_or_else(String::new, |s| format!("{}  ", s.text()));
    let rest = if typing {
        [format!("{info}  "), summary]
    } else {
        [summary, info]
    };
    let mut spans = vec![Span::styled(pos, theme::dim())];
    spans.extend(rest.map(|text| Span::styled(text, theme::dim())));
    Line::from(spans)
}

/// The table editor's status line: position, how many rows are selected,
/// their summary, then the filter being typed, the edit notice, or the key
/// hint.
pub(in crate::ui) fn table_status_line(
    grid: &crate::edit_table::Grid,
    summary: Option<&Summary>,
) -> Line<'static> {
    let info = if grid.is_finding() {
        format!("/{}", grid.find_buffer())
    } else if grid.is_editing() {
        t!("ui.edit_table_editing").to_string()
    } else {
        t!("ui.edit_table_hint").to_string()
    };
    let pos = format!(
        " r{}/{} c{}/{}  {}",
        grid.row().plus(1),
        grid.row_count(),
        grid.col().plus(1),
        grid.col_count(),
        selection_note(grid.selection_count()),
    );
    status_line(pos, summary, info, grid.is_finding() || grid.is_editing())
}

/// Column View's status line: field position, how many rows are selected,
/// their summary, then the filter being typed, an edit notice, or the key
/// hint.
pub(in crate::ui) fn column_view_status_line(
    view: &crate::column_view::ColumnView,
    summary: Option<&Summary>,
) -> Line<'static> {
    let info = if view.is_filtering() {
        format!("/{}", view.filter())
    } else if view.is_editing() {
        t!("ui.column_view_editing").to_string()
    } else if view.is_editing_allowed() {
        format!(
            "{}: {}",
            t!("ui.column_view_editing_allowed"),
            view.edit_buffer()
        )
    } else {
        t!("ui.column_view_hint").to_string()
    };
    let pos = format!(
        " r{}/{} c{}/{}  {}",
        view.row().plus(1),
        view.row_count(),
        view.col().plus(1),
        view.col_count(),
        selection_note(view.selection_count()),
    );
    let typing = view.is_filtering() || view.is_editing() || view.is_editing_allowed();
    status_line(pos, summary, info, typing)
}

/// Draw a grid of `rows` data rows into `area` (its header on the first
/// line): `render` draws the grid into the rect it is given and returns its
/// first visible row. When the rows overflow the body, the last column of
/// the body holds a scrollbar placed by that row in the whole row count.
pub(in crate::ui) fn draw_grid(
    frame: &mut Frame,
    area: Rect,
    rows: usize,
    render: impl FnOnce(&mut Buffer, Rect) -> usize,
) {
    let body = usize::from(area.height.minus(1));
    let overflow = rows > body && area.width > 1;
    let grid_area = if overflow {
        Rect {
            width: area.width.minus(1),
            ..area
        }
    } else {
        area
    };
    let first = render(frame.buffer_mut(), grid_area);
    if overflow {
        let bar = Rect {
            x: area.right().minus(1),
            y: area.y.plus(1),
            width: 1,
            height: area.height.minus(1),
        };
        draw_scrollbar(frame, bar, first, rows.minus(body));
    }
}

#[cfg(test)]
mod summary_tests;

/// Render-test helpers shared by the three grids' tests (T1028).
/// Export Selected Rows' path prompt or overwrite question (T1052), drawn
/// over the grid it was asked from (the `GridQuestion` overlay).
pub(in crate::ui) fn draw_grid_question(app: &App, frame: &mut Frame, area: Rect) {
    if app.prompt.is_some() {
        crate::ui::search::draw_prompt(app, frame, area);
    } else {
        crate::ui::dialogs::draw_confirm(app, frame, area);
    }
}
#[cfg(test)]
pub(crate) mod test_support {
    use ratatui::buffer::Buffer;
    use vix_data_grid::display_width;

    /// Each line of `buf` as it is shown: the blank cell a wide character
    /// covers is skipped, so display columns can be measured on the text.
    pub(crate) fn shown(buf: &Buffer) -> Vec<String> {
        (0..buf.area.height)
            .map(|y| {
                let mut line = String::new();
                let mut x = 0u16;
                while x < buf.area.width {
                    let symbol = buf[(x, y)].symbol();
                    line.push_str(symbol);
                    x += u16::try_from(display_width(symbol).max(1)).unwrap();
                }
                line
            })
            .collect()
    }

    /// The display column at which each needle first appears on a line of
    /// its own, searching from the top.
    pub(crate) fn columns_of(lines: &[String], needles: &[&str]) -> Vec<Option<usize>> {
        needles
            .iter()
            .map(|n| {
                lines
                    .iter()
                    .find_map(|l| l.find(n).map(|i| display_width(&l[..i])))
            })
            .collect()
    }

    /// Assert every needle starts at the same display column.
    pub(crate) fn assert_aligned(lines: &[String], needles: &[&str]) {
        let at = columns_of(lines, needles);
        assert!(
            at.iter().all(|c| c.is_some() && *c == at[0]),
            "not aligned: {at:?} in {lines:#?}"
        );
    }
}
