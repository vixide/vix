//! The structured-editing overlay family: the CSV/TSV table editor, the Org
//! Column View, the SQL snippet library, the prose outline editor, the
//! structured-value (JSON/YAML) editor, the byte (hex) editor, the HTML
//! character picker, and the document-outline panel.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use crate::geo::{Geo, chunk};
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use super::draw_scrollbar;
#[cfg(feature = "sql")]
use super::trunc;
use crate::app::App;
use crate::app::edit_surface::EditSlot;
use crate::theme::{self, icon};
use vix_data_grid::Highlight;

pub(super) mod data_grid;

/// Render the table editor overlay: pinned header, scrolling body with the
/// selected cell highlighted, and a status/hint line.
pub(super) fn draw_edit_table(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(grid) = app.edit.edit_table_mut() else {
        return;
    };
    frame.render_widget(Clear, area);
    let dirty = if grid.is_dirty() { " *" } else { "" };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(
            " {} {}{} ",
            icon::TABLE,
            t!("ui.edit_table"),
            dirty
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(inner);

    // The shared grid draws the pinned header (the table's first row) and
    // the visible rows, and remembers the scroll (T1029).
    let look = data_grid::look(Highlight::Cell, theme::title(true));
    let grid_area = chunk(&chunks, 0).union(chunk(&chunks, 1));
    data_grid::draw_grid(frame, grid_area, grid.row_count().minus(1), |buf, rect| {
        grid.draw(&look, rect, buf);
        grid.view().row_scroll()
    });
    let summary = grid.selection_summary();
    let status = data_grid::table_status_line(grid, summary.as_ref());
    frame.render_widget(Paragraph::new(status), chunk(&chunks, 2));

    app.layout.edit_table = chunk(&chunks, 1);
}

/// Render the interactive Column View overlay: a pinned header row, a
/// scrolling body with the selected field highlighted, and a status/hint line.
pub(super) fn draw_column_view(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(view) = app.edit.column_view_mut() else {
        return;
    };
    frame.render_widget(Clear, area);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} {} ", icon::TABLE, t!("ui.column_view")));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(inner);

    // The shared grid draws the header and the visible rows; the horizontal
    // scroll is remembered between frames (T1029).
    let look = data_grid::look(Highlight::Cell, theme::title(true));
    let grid_area = chunk(&chunks, 0).union(chunk(&chunks, 1));
    data_grid::draw_grid(frame, grid_area, view.row_count(), |buf, rect| {
        view.draw(&look, rect, buf);
        view.view().row_scroll()
    });
    let summary = view.selection_summary();
    let status = data_grid::column_view_status_line(view, summary.as_ref());
    frame.render_widget(Paragraph::new(status), chunk(&chunks, 2));

    app.layout.column_view = chunk(&chunks, 1);
}

/// One rendered outline line: indentation, a fold marker (▾/▸/·), and the text.
fn outline_line(tree: &crate::edit_outline::Tree, i: usize, selected: bool) -> Line<'static> {
    let marker = if tree.has_children(i) {
        if tree.is_collapsed(i) { "▸ " } else { "▾ " }
    } else {
        "· "
    };
    let text = format!("{}{marker}{}", "  ".repeat(tree.level(i)), tree.text(i));
    let style = if selected {
        theme::selected()
    } else {
        theme::base()
    };
    Line::from(Span::styled(text, style))
}

/// Render the SQL snippet-library editor overlay: one row per statement (its
/// kind, then a truncated preview) with the selected row highlighted, an
/// empty-state line when there are none, and a hint line. Records the body rect
/// in `app.layout.edit_sql` for mouse hit-testing.
#[cfg(feature = "sql")]
pub(super) fn draw_edit_sql(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(editor) = app.edit.edit_sql_mut() else {
        return;
    };
    frame.render_widget(Clear, area);
    let dirty = if editor.is_dirty() { " *" } else { "" };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} {}{} ", icon::CODE, t!("ui.edit_sql"), dirty));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);

    let body_h = usize::from(chunk(&chunks, 0).height);
    editor.ensure_visible(body_h);
    let total = editor.len();
    let width = usize::from(chunk(&chunks, 0).width);
    let mut lines: Vec<Line> = Vec::with_capacity(body_h);
    for i in editor.scroll()..editor.scroll().plus(body_h).min(total) {
        let kind = editor.kind(i);
        let preview = editor.preview(i);
        let text = format!(" {kind:8} {}", trunc(&preview, width.minus(11)));
        let line = if i == editor.sel() {
            Line::from(Span::styled(text, theme::selected()))
        } else {
            Line::from(vec![
                Span::styled(format!(" {kind:8} "), theme::dim()),
                Span::raw(trunc(&preview, width.minus(11))),
            ])
        };
        lines.push(line);
    }
    if total == 0 {
        lines.push(Line::from(Span::styled(
            t!("ui.edit_sql_empty").to_string(),
            theme::dim(),
        )));
    }
    frame.render_widget(Paragraph::new(lines), chunk(&chunks, 0));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            t!("ui.edit_sql_hint").to_string(),
            theme::dim(),
        ))),
        chunk(&chunks, 1),
    );

    app.layout.edit_sql = chunk(&chunks, 0);
}

/// Render the prose outline editor overlay.
pub(super) fn draw_edit_outline(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(tree) = app.edit.edit_outline_mut() else {
        return;
    };
    frame.render_widget(Clear, area);
    let dirty = if tree.is_dirty() { " *" } else { "" };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(
            " {} {}{} ",
            icon::LIST,
            t!("ui.edit_outline"),
            dirty
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);

    let body_h = usize::from(chunk(&chunks, 0).height);
    tree.ensure_visible(body_h);
    let vis = tree.visible();
    let start = tree.scroll();
    let mut lines = Vec::with_capacity(body_h);
    for &i in vis.iter().skip(start).take(body_h) {
        lines.push(outline_line(tree, i, i == tree.sel()));
    }
    frame.render_widget(Paragraph::new(lines), chunk(&chunks, 0));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            t!("ui.edit_outline_hint").to_string(),
            theme::dim(),
        ))),
        chunk(&chunks, 1),
    );

    app.layout.edit_outline = chunk(&chunks, 0);
}

/// One rendered row of the structured-value (JSON/YAML) tree.
fn value_line(tree: &crate::edit_value::Tree, i: usize, editing: bool) -> Line<'static> {
    let selected = i == tree.sel();
    let marker = if tree.is_container(i) {
        if tree.is_collapsed(i) { "▸ " } else { "▾ " }
    } else {
        "  "
    };
    let label = tree.label(i);
    let value = if editing && selected {
        tree.edit_buffer()
    } else {
        tree.value(i)
    };
    let head = if label.is_empty() {
        String::new()
    } else if tree.is_container(i) {
        format!("{label} ")
    } else {
        format!("{label}: ")
    };
    let text = format!("{}{marker}{head}{value}", "  ".repeat(tree.depth(i)));
    let style = if selected {
        theme::selected()
    } else {
        theme::base()
    };
    Line::from(Span::styled(text, style))
}

/// Render the structured-value editor overlay (Edit JSON / Edit YAML).
pub(super) fn draw_edit_value(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(tree) = app.edit.edit_value_mut() else {
        return;
    };
    let format = tree.format();
    frame.render_widget(Clear, area);
    let dirty = if tree.is_dirty() { " *" } else { "" };
    let title_key = match format {
        crate::edit_value::Format::Json => "ui.edit_json",
        crate::edit_value::Format::Yaml => "ui.edit_yaml",
    };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} {}{} ", icon::CODE, t!(title_key), dirty));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);

    let body_h = usize::from(chunk(&chunks, 0).height);
    tree.ensure_visible(body_h);
    let editing = tree.is_editing();
    let start = tree.scroll();
    let mut lines = Vec::with_capacity(body_h);
    for i in start..start.plus(body_h).min(tree.row_count()) {
        lines.push(value_line(tree, i, editing));
    }
    frame.render_widget(Paragraph::new(lines), chunk(&chunks, 0));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            t!("ui.edit_value_hint").to_string(),
            theme::dim(),
        ))),
        chunk(&chunks, 1),
    );
    app.layout.edit_value = chunk(&chunks, 0);
}

/// One rendered hex-dump row: offset, hex byte pairs, and the ASCII gutter.
fn bytes_line(hex: &crate::edit_bytes::Hex, row: usize) -> Line<'static> {
    use crate::edit_bytes::COLS;
    let off = row.times(COLS);
    let mut spans = vec![Span::styled(format!("{off:08x}  "), theme::dim())];
    for col in 0..COLS {
        let idx = off.plus(col);
        if idx < hex.len() {
            let style = if idx == hex.cursor() {
                theme::selected()
            } else {
                theme::base()
            };
            spans.push(Span::styled(format!("{:02x} ", hex.byte(idx)), style));
        } else {
            spans.push(Span::raw("   "));
        }
    }
    spans.push(Span::raw(" "));
    for col in 0..COLS {
        let idx = off.plus(col);
        if idx < hex.len() {
            let b = hex.byte(idx);
            let ch = if (0x20..0x7f).contains(&b) {
                char::from(b)
            } else {
                '.'
            };
            let style = if idx == hex.cursor() {
                theme::selected()
            } else {
                theme::dim()
            };
            spans.push(Span::styled(ch.to_string(), style));
        }
    }
    Line::from(spans)
}

/// Render the byte (hex) editor overlay.
pub(super) fn draw_edit_bytes(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(hex) = app.edit.edit_bytes_mut() else {
        return;
    };
    frame.render_widget(Clear, area);
    let dirty = if hex.is_dirty() { " *" } else { "" };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(
            " {} {}{} ",
            icon::TABLE,
            t!("ui.edit_bytes"),
            dirty
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);

    let body_h = usize::from(chunk(&chunks, 0).height);
    hex.ensure_visible(body_h);
    let start = hex.scroll();
    let mut lines = Vec::with_capacity(body_h);
    for row in start..start.plus(body_h).min(hex.rows()) {
        lines.push(bytes_line(hex, row));
    }
    frame.render_widget(Paragraph::new(lines), chunk(&chunks, 0));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            t!("ui.edit_bytes_hint").to_string(),
            theme::dim(),
        ))),
        chunk(&chunks, 1),
    );
    app.layout.edit_bytes = chunk(&chunks, 0);
}

/// Render the HTML character-entity picker overlay.
pub(super) fn draw_html_panel(app: &mut App, frame: &mut Frame, area: Rect) {
    let entities = crate::html_character_picker::entities();
    let total = entities.len();
    let Some(p) = app.html_panel.as_mut() else {
        return;
    };
    let width = 46u16.min(area.width);
    let max_rows = area.height.minus(4).max(1);
    let rows = u16::try_from(total).unwrap_or(u16::MAX).min(max_rows);
    let height = rows.plus(4).min(area.height);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(3)),
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} {} ", icon::TABLE, t!("ui.html")));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(inner);

    let header = Line::from(Span::styled(t!("ui.html_header").to_string(), theme::dim()));
    frame.render_widget(Paragraph::new(header), chunk(&chunks, 0));

    let view_h = usize::from(chunk(&chunks, 1).height);
    p.ensure_visible(view_h);
    let mut lines: Vec<Line> = Vec::with_capacity(view_h);
    for (i, e) in entities
        .get(p.scroll..p.scroll.plus(view_h).min(total))
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let text = format!("  {:2}  {:26}  {}", e.glyph, e.name, e.code);
        let idx = p.scroll.plus(i);
        if idx == p.selected {
            lines.push(Line::from(Span::styled(text, theme::selected())));
        } else {
            lines.push(Line::from(Span::raw(text)));
        }
    }
    // Reserve a one-column gutter for the scrollbar when the table overflows.
    let show_bar = total > view_h && chunk(&chunks, 1).width > 1;
    let row_area = if show_bar {
        Rect {
            width: chunk(&chunks, 1).width.minus(1),
            ..chunk(&chunks, 1)
        }
    } else {
        chunk(&chunks, 1)
    };
    frame.render_widget(Paragraph::new(lines), row_area);
    if show_bar {
        let sb_area = Rect {
            x: chunk(&chunks, 1).x.plus(chunk(&chunks, 1).width).minus(1),
            ..chunk(&chunks, 1)
        };
        draw_scrollbar(frame, sb_area, p.selected, total.minus(1));
    }

    let hint = Line::from(Span::styled(t!("ui.html_hint").to_string(), theme::dim()));
    frame.render_widget(Paragraph::new(hint), chunk(&chunks, 2));

    app.layout.html_panel = Rect {
        x: chunk(&chunks, 1).x,
        y: chunk(&chunks, 1).y,
        width: row_area.width,
        height: u16::try_from(view_h)
            .unwrap_or(u16::MAX)
            .min(chunk(&chunks, 1).height),
    };
}

/// Render the document-outline panel (a table-of-contents sidebar over the
/// current buffer's headings/symbols — distinct from the prose outline
/// editor's own `edit_outline` overlay above).
pub(super) fn draw_outline(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(o) = app.outline.as_mut() else {
        return;
    };
    let n = o.len();
    let width = 48u16.min(area.width);
    let max_rows = area.height.minus(3).max(1);
    let rows = u16::try_from(n).unwrap_or(u16::MAX).min(max_rows);
    let height = rows.plus(3).min(area.height);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(4)),
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} {} ", icon::CODE, t!("ui.outline")));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);

    let view_h = usize::from(chunk(&chunks, 0).height);
    o.ensure_visible(view_h);
    let mut lines: Vec<Line> = Vec::with_capacity(view_h);
    for (idx, e) in o.entries.iter().enumerate().skip(o.scroll).take(view_h) {
        let kind = if e.kind.is_empty() {
            String::new()
        } else {
            format!("{:<7} ", e.kind)
        };
        let text = format!("  {kind}{}", e.name);
        if idx == o.selected {
            lines.push(Line::from(Span::styled(text, theme::selected())));
        } else {
            lines.push(Line::from(vec![
                Span::styled(format!("  {kind}"), theme::dim()),
                Span::raw(e.name.clone()),
            ]));
        }
    }
    frame.render_widget(Paragraph::new(lines), chunk(&chunks, 0));

    let hint = Line::from(Span::styled(
        t!("ui.outline_hint").to_string(),
        theme::dim(),
    ));
    frame.render_widget(Paragraph::new(hint), chunk(&chunks, 1));

    app.layout.outline = Rect {
        x: chunk(&chunks, 0).x,
        y: chunk(&chunks, 0).y,
        width: chunk(&chunks, 0).width,
        height: u16::try_from(view_h)
            .unwrap_or(u16::MAX)
            .min(chunk(&chunks, 0).height),
    };
}

/// The first line of `text` (no ending; a lone CR ends it too, T1036), cut to
/// `max` characters: a conflict side's preview in [`draw_conflict_list`].
/// Empty for an empty side (valid: one branch deleted the lines).
fn preview_line(text: &str, max: usize) -> String {
    let first = text.split(['\r', '\n']).next().unwrap_or("");
    let truncated: String = first.chars().take(max).collect();
    if first.chars().count() > max {
        format!("{truncated}…")
    } else {
        truncated
    }
}

/// Render the Conflict overlay (T556, `git.conflict_list`): every merge
/// conflict in the active buffer, each row previewing both sides.
pub(super) fn draw_conflict_list(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(l) = app.conflict_list.as_mut() else {
        return;
    };
    let n = l.len();
    let width = 64u16.min(area.width);
    let max_rows = area.height.minus(3).max(1);
    let rows = u16::try_from(n).unwrap_or(u16::MAX).min(max_rows);
    let height = rows.plus(3).min(area.height);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(4)),
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} {} ", icon::BRANCH, t!("ui.conflict_list")));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);

    let view_h = usize::from(chunk(&chunks, 0).height);
    l.ensure_visible(view_h);
    // Reserve room for the row number and the " → " separator so both
    // previews get a fair, even share of the remaining width.
    let side_width = ((usize::from(chunk(&chunks, 0).width)).minus(9)).quot(2);
    let mut lines: Vec<Line> = Vec::with_capacity(view_h);
    for (idx, c) in l.entries.iter().enumerate().skip(l.scroll).take(view_h) {
        let text = format!(
            "{:>3}: {} → {}",
            idx.plus(1),
            preview_line(&c.ours, side_width),
            preview_line(&c.theirs, side_width)
        );
        if idx == l.selected {
            lines.push(Line::from(Span::styled(text, theme::selected())));
        } else {
            lines.push(Line::from(Span::raw(text)));
        }
    }
    frame.render_widget(Paragraph::new(lines), chunk(&chunks, 0));

    let hint = Line::from(Span::styled(
        t!("ui.conflict_list_hint").to_string(),
        theme::dim(),
    ));
    frame.render_widget(Paragraph::new(hint), chunk(&chunks, 1));

    app.layout.conflict_list = Rect {
        x: chunk(&chunks, 0).x,
        y: chunk(&chunks, 0).y,
        width: chunk(&chunks, 0).width,
        height: u16::try_from(view_h)
            .unwrap_or(u16::MAX)
            .min(chunk(&chunks, 0).height),
    };
}

/// Render the notebook view (T804): each cell's header, source and outputs,
/// the selected cell's header highlighted, and a hint line.
pub(super) fn draw_notebook(app: &mut App, frame: &mut Frame, area: Rect) {
    use crate::app::notebook::RowKind;
    let tab_dirty = app.editor.active_tab().is_some_and(|t| t.dirty);
    let Some(view) = app.notebook.as_mut().filter(|v| v.shown) else {
        return;
    };
    // The status bar stays visible below the view: what `x`, Save and the
    // other keys report goes there.
    let area = Rect {
        height: area.height.minus(1),
        ..area
    };
    frame.render_widget(Clear, area);
    let dirty = if view.dirty || tab_dirty { " *" } else { "" };
    let (major, minor) = view.nb.version();
    let title = t!(
        "ui.notebook_title",
        version = format!("{major}.{minor}"),
        language = view.language(),
        count = view.nb.len()
    );
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} {title}{dirty} ", icon::CODE));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let hint = if view.nb.is_empty() {
        t!("ui.notebook_empty")
    } else if view.split.is_some() {
        t!("ui.notebook_split_hint")
    } else {
        t!("ui.notebook_hint")
    };
    // The key hint wraps between its groups rather than losing its end.
    let (hint, hint_rows) = super::hint_paragraph(&hint, inner.width);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(hint_rows)])
        .split(inner);
    let body = chunk(&chunks, 0);
    let height = usize::from(body.height);
    let width = usize::from(body.width);
    view.ensure_visible(height);
    let sel = view.sel;
    let lines: Vec<Line> = view
        .rows(height)
        .into_iter()
        .map(|row| {
            let style = match row.kind {
                RowKind::Header if row.cell == sel => theme::selected(),
                RowKind::Header => theme::title(false),
                RowKind::Split => theme::selected(),
                RowKind::Source => theme::base(),
                RowKind::Output | RowKind::Note | RowKind::Error => theme::dim(),
            };
            Line::from(Span::styled(super::trunc(&row.text, width), style))
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), body);
    frame.render_widget(hint, chunk(&chunks, 1));
}

#[cfg(test)]
mod tests;
