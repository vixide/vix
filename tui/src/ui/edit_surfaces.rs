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

/// The bottom status/hint line: position, plus the find query, edit notice, or hint.
fn table_status_line(grid: &crate::edit_table::Grid) -> Line<'static> {
    let info = if grid.is_finding() {
        format!("/{}", grid.find_buffer())
    } else if grid.is_editing() {
        t!("ui.edit_table_editing").to_string()
    } else {
        t!("ui.edit_table_hint").to_string()
    };
    let pos = format!(
        " r{}/{} c{}/{}  ",
        grid.row().plus(1),
        grid.row_count(),
        grid.col().plus(1),
        grid.col_count(),
    );
    Line::from(vec![
        Span::styled(pos, theme::dim()),
        Span::styled(info, theme::dim()),
    ])
}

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
    frame.render_widget(Paragraph::new(table_status_line(grid)), chunk(&chunks, 2));

    app.layout.edit_table = chunk(&chunks, 1);
}

/// The bottom status/hint line: field position, plus the allowed-value edit
/// notice, the raw-value edit notice, or the key hint.
fn column_view_status_line(view: &crate::column_view::ColumnView) -> Line<'static> {
    let info = if view.is_editing() {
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
        " r{}/{} c{}/{}  ",
        view.row().plus(1),
        view.row_count(),
        view.col().plus(1),
        view.col_count(),
    );
    Line::from(vec![
        Span::styled(pos, theme::dim()),
        Span::styled(info, theme::dim()),
    ])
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
    frame.render_widget(
        Paragraph::new(column_view_status_line(view)),
        chunk(&chunks, 2),
    );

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

/// The first line of `text` (with its ending stripped), truncated to `max`
/// characters — a one-line preview of a conflict side for
/// [`draw_conflict_list`]. Empty when `text` itself is empty (an empty
/// side is valid, e.g. a conflict where one branch deleted the lines).
fn preview_line(text: &str, max: usize) -> String {
    let first = text.lines().next().unwrap_or("");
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
mod tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};
    use ratatui::{Terminal, backend::TestBackend};
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ch(c: char) -> KeyEvent {
        key(KeyCode::Char(c))
    }

    /// Draw the whole app into a `w` x `h` terminal and return its text,
    /// one string per row.
    fn render(app: &mut App, w: u16, h: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| crate::ui::draw(app, f)).unwrap();
        let buf = terminal.backend().buffer().clone();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect()
    }

    /// The first characters of a (possibly clipped) hint line.
    fn head(text: impl std::fmt::Display) -> String {
        text.to_string().chars().take(10).collect()
    }

    fn any_row(rows: &[String], needle: &str) -> bool {
        rows.iter().any(|r| r.contains(needle))
    }

    /// Draw the whole app and return its lines as shown (T1028).
    fn render_shown(app: &mut App, w: u16, h: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| crate::ui::draw(app, f)).unwrap();
        crate::ui::edit_surfaces::data_grid::test_support::shown(terminal.backend().buffer())
    }

    /// T1028: a column of CJK text beside an ASCII column keeps the ASCII
    /// column aligned in the Table Editor, emoji, a combining mark and a
    /// zero-width-joiner sequence included, and a cut cell ends in "…".
    #[test]
    fn table_editor_measures_cells_by_display_width() {
        let mut app = app_at(&temp("t1028-table"));
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        let csv = format!(
            "名前,idx\n日本語,a1\nab,a2\n😀😀,a3\ne\u{301}e\u{301},a4\n{family},a5\n{},a6\n",
            "漢".repeat(20)
        );
        app.edit
            .open_edit_table(crate::edit_table::Grid::from_text(&csv, false));
        let rows = render_shown(&mut app, 80, 20);
        crate::ui::edit_surfaces::data_grid::test_support::assert_aligned(
            &rows,
            &["idx", "a1", "a2", "a3", "a4", "a5", "a6"],
        );
        assert!(any_row(&rows, "\u{2026}"), "{rows:#?}");
    }

    /// T1028: the same in Org Column View.
    #[test]
    fn column_view_measures_cells_by_display_width() {
        let mut app = app_at(&temp("t1028-cv"));
        let text = "#+COLUMNS: %ITEM %EFFORT\n* 日本語\n:PROPERTIES:\n:EFFORT: e1\n:END:\n* ab\n:PROPERTIES:\n:EFFORT: e2\n:END:\n* 😀 e\u{301}\n:PROPERTIES:\n:EFFORT: e3\n:END:\n";
        app.editor.new_tab_with_content(text);
        app.edit
            .open_column_view(crate::column_view::ColumnView::open(
                text,
                0,
                (2025, 1, 2),
                None,
            ));
        let rows = render_shown(&mut app, 80, 20);
        crate::ui::edit_surfaces::data_grid::test_support::assert_aligned(
            &rows,
            &["EFFORT", "e1", "e2", "e3"],
        );
    }

    #[test]
    fn preview_line_keeps_the_first_line_and_marks_a_cut() {
        assert_eq!(preview_line("short\nsecond", 10), "short");
        assert_eq!(preview_line("abcdefgh", 3), "abc…");
        assert_eq!(preview_line("", 3), "");
    }

    /// The table editor scrolls horizontally to keep the selected column in
    /// view, shows a dirty marker after an edit and the find query while
    /// typing it.
    #[test]
    fn table_editor_scrolls_columns_and_shows_edit_and_find_state() {
        let mut app = app_at(&temp("r3-ui-table"));
        let wide = "x".repeat(20);
        let header: Vec<String> = (0..14).map(|i| format!("{wide}{i}")).collect();
        let csv = format!("{}\n{}\n", header.join(","), header.join(","));
        app.edit
            .open_edit_table(crate::edit_table::Grid::from_text(&csv, false));
        let page = 5;
        {
            let grid = app.edit.edit_table_mut().unwrap();
            for _ in 0..10 {
                grid.handle_key(key(KeyCode::Right), page);
            }
        }
        let rows = render(&mut app, 70, 20);
        assert!(any_row(&rows, &t!("ui.edit_table")), "{rows:?}");
        assert!(!any_row(&rows, &format!("{wide}0 ")), "scrolled past col 0");
        assert!(app.edit.edit_table().unwrap().col_scroll() > 0);
        // Edit a cell: the title gains the dirty marker and the hint changes.
        {
            let grid = app.edit.edit_table_mut().unwrap();
            grid.handle_key(key(KeyCode::Enter), page);
            grid.handle_key(ch('Z'), page);
        }
        let rows = render(&mut app, 70, 20);
        assert!(any_row(&rows, &t!("ui.edit_table_editing")));
        {
            let grid = app.edit.edit_table_mut().unwrap();
            grid.handle_key(key(KeyCode::Enter), page);
            assert!(grid.is_dirty());
            grid.handle_key(ch('/'), page);
            grid.handle_key(ch('q'), page);
        }
        let rows = render(&mut app, 70, 20);
        assert!(any_row(&rows, " *"), "{rows:?}");
        assert!(any_row(&rows, "/q"), "{rows:?}");
    }

    /// An empty table closes without drawing; the other surfaces draw nothing
    /// when closed.
    #[test]
    fn closed_surfaces_draw_nothing() {
        let mut app = app_at(&temp("r3-ui-closed"));
        let before = render(&mut app, 60, 12);
        for f in [
            draw_edit_table,
            draw_column_view,
            draw_edit_outline,
            draw_edit_value,
            draw_edit_bytes,
            draw_outline,
            draw_conflict_list,
            draw_html_panel,
        ] {
            let mut terminal = Terminal::new(TestBackend::new(60, 12)).unwrap();
            terminal
                .draw(|frame| {
                    let area = frame.area();
                    f(&mut app, frame, area);
                })
                .unwrap();
            let buf = terminal.backend().buffer();
            assert!(
                (0..12).all(|y| (0..60).all(|x| buf[(x, y)].symbol() == " ")),
                "a closed surface leaves the frame blank"
            );
        }
        assert_eq!(render(&mut app, 60, 12), before);
    }

    /// The Org Column View shows its header, hint and the edit notices.
    #[test]
    fn column_view_shows_hint_editing_and_allowed_value_notices() {
        let mut app = app_at(&temp("r3-ui-cv"));
        let text = "#+COLUMNS: %25ITEM %TODO %EFFORT\n* TODO Task\n:PROPERTIES:\n:EFFORT: 1h\n:END:\n* Other\n";
        app.editor.new_tab_with_content(text);
        app.editor.active_tab_mut().unwrap().path = Some(app.root.join("x.org"));
        app.edit
            .open_column_view(crate::column_view::ColumnView::open(
                text,
                1,
                (2025, 1, 2),
                Some("x.org".into()),
            ));
        let rows = render(&mut app, 80, 20);
        assert!(any_row(&rows, &head(t!("ui.column_view_hint"))), "{rows:?}");
        assert!(any_row(&rows, "ITEM"));
        // Move to the EFFORT column and start a raw-value edit.
        let mut body = text.to_string();
        {
            let view = app.edit.column_view_mut().unwrap();
            view.handle_key(key(KeyCode::Right), &mut body);
            view.handle_key(key(KeyCode::Right), &mut body);
            view.handle_key(ch('e'), &mut body);
            assert!(view.is_editing());
        }
        let rows = render(&mut app, 160, 20);
        assert!(
            any_row(&rows, &head(t!("ui.column_view_editing"))),
            "{rows:?}"
        );
        // The allowed-values editor on the TODO column.
        {
            let view = app.edit.column_view_mut().unwrap();
            view.handle_key(key(KeyCode::Esc), &mut body);
            view.handle_key(key(KeyCode::Left), &mut body);
            view.handle_key(ch('a'), &mut body);
            assert!(view.is_editing_allowed());
        }
        let rows = render(&mut app, 160, 20);
        assert!(
            any_row(&rows, &head(t!("ui.column_view_editing_allowed"))),
            "{rows:?}"
        );
    }

    /// The SQL statement editor lists statements and a placeholder when empty.
    #[cfg(feature = "sql")]
    #[test]
    fn sql_editor_lists_statements_dirty_marker_and_empty_state() {
        let mut app = app_at(&temp("r3-ui-sql"));
        app.edit.open_edit_sql(crate::edit_sql::Editor::from_text(
            "select 1;\nselect 2;\ninsert into t values (1);\n",
        ));
        let rows = render(&mut app, 70, 20);
        assert!(any_row(&rows, &head(t!("ui.edit_sql_hint"))), "{rows:?}");
        {
            let ed = app.edit.edit_sql_mut().unwrap();
            ed.handle_key(ch('d'), 4);
            assert!(ed.is_dirty());
        }
        let rows = render(&mut app, 70, 20);
        assert!(any_row(&rows, " *"), "{rows:?}");
        for _ in 0..3 {
            app.edit.edit_sql_mut().unwrap().handle_key(ch('d'), 4);
        }
        let rows = render(&mut app, 70, 20);
        assert!(any_row(&rows, &t!("ui.edit_sql_empty")), "{rows:?}");
    }

    /// The outline, JSON/YAML and byte editors mark unsaved edits in the
    /// title; the bytes view scrolls with its cursor.
    #[test]
    fn outline_value_and_byte_editors_mark_unsaved_edits() {
        let mut app = app_at(&temp("r3-ui-edits"));
        app.edit
            .open_edit_outline(crate::edit_outline::Tree::from_text("one\n  child\ntwo\n"));
        let rows = render(&mut app, 70, 20);
        assert!(any_row(&rows, &t!("ui.edit_outline")), "{rows:?}");
        {
            let t = app.edit.edit_outline_mut().unwrap();
            t.handle_key(key(KeyCode::Down), 4);
            t.handle_key(key(KeyCode::Down), 4);
            t.handle_key(key(KeyCode::Tab), 4);
            assert!(t.is_dirty());
        }
        assert!(any_row(&render(&mut app, 70, 20), " *"));
        app.edit.close_edit_outline();

        let tree = crate::edit_value::Tree::from_text(
            "{\"a\": 1, \"b\": [1, 2]}",
            crate::edit_value::Format::Json,
        )
        .unwrap();
        app.edit.open_edit_value(tree);
        let rows = render(&mut app, 70, 20);
        assert!(!any_row(&rows, " *"));
        {
            let t = app.edit.edit_value_mut().unwrap();
            t.handle_key(key(KeyCode::Down), 8);
            t.handle_key(key(KeyCode::Enter), 8);
            t.handle_key(key(KeyCode::Backspace), 8);
            t.handle_key(ch('9'), 8);
            t.handle_key(key(KeyCode::Enter), 8);
            assert!(t.is_dirty());
        }
        assert!(any_row(&render(&mut app, 70, 20), " *"));
        app.edit.close_edit_value();

        app.edit.open_edit_bytes(crate::edit_bytes::Hex::from_bytes(
            (0..=255u8).cycle().take(2000).collect(),
        ));
        {
            let h = app.edit.edit_bytes_mut().unwrap();
            h.handle_key(key(KeyCode::PageDown), 4);
            h.handle_key(ch('f'), 4);
            assert!(h.is_dirty());
        }
        let rows = render(&mut app, 80, 20);
        assert!(any_row(&rows, " *"), "{rows:?}");
        assert!(any_row(&rows, &head(t!("ui.edit_bytes_hint"))));
    }

    /// The HTML entity picker, document outline and conflict list draw their
    /// rows, a scrollbar only when they overflow, and the selected row.
    #[test]
    fn picker_outline_and_conflict_overlays_draw_their_rows() {
        let mut app = app_at(&temp("r3-ui-lists"));
        app.open_html_panel();
        let short = render(&mut app, 80, 12);
        assert!(any_row(&short, &t!("ui.html_header")), "{short:?}");
        let tall = render(&mut app, 80, 400);
        assert!(any_row(&tall, &head(t!("ui.html_hint"))));
        app.html_panel = None;

        app.outline = Some(vix_outline_panel::Outline::new(vec![
            crate::outline_panel::Entry {
                kind: "fn".into(),
                name: "alpha".into(),
                line: 1,
            },
            crate::outline_panel::Entry {
                kind: String::new(),
                name: "Heading".into(),
                line: 5,
            },
        ]));
        let rows = render(&mut app, 80, 20);
        assert!(
            any_row(&rows, "alpha") && any_row(&rows, "Heading"),
            "{rows:?}"
        );
        app.outline = None;

        let long = "y".repeat(80);
        app.conflict_list = Some(vix_conflict_tool::List::new(vec![
            vix_conflict_tool::Conflict {
                start: 0,
                end: 5,
                ours: format!("{long}\nmore\n"),
                theirs: "theirs\n".into(),
            },
            vix_conflict_tool::Conflict {
                start: 6,
                end: 9,
                ours: String::new(),
                theirs: "gone\n".into(),
            },
        ]));
        let rows = render(&mut app, 100, 20);
        assert!(any_row(&rows, "…"), "{rows:?}");
        assert!(any_row(&rows, "gone"));
    }

    #[test]
    fn l2_column_view_overflow_and_narrow_html_panel() {
        use vix_input::{KeyCode, KeyEvent, KeyModifiers};
        let mut text = "#+COLUMNS: %20ITEM %10A %10B %10C\n* Task A\n:PROPERTIES:\n:A: 111111\n:B: 222222\n:C: 333333\n:END:\n".to_string();
        let mut view = crate::column_view::ColumnView::open(&text, 1, (2026, 1, 1), None);
        let right = KeyEvent::new(KeyCode::Right, KeyModifiers::NONE);
        let left = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);
        let _ = view.handle_key(right, &mut text);
        let _ = view.handle_key(right, &mut text);
        let look = data_grid::look(Highlight::Cell, theme::title(true));
        let draw_at = |view: &mut crate::column_view::ColumnView, w: u16| {
            let area = Rect::new(0, 0, w, 4);
            let mut buf = Buffer::empty(area);
            view.draw(&look, area, &mut buf);
            view.view().visible_cols().to_vec()
        };
        // Declared widths 20, 10, 10, 10: a narrow grid scrolls to the cursor.
        let cols = draw_at(&mut view, 15);
        assert!(cols.contains(&2), "{cols:?}");
        // Back on the first column the scroll returns, and a column that does
        // not fit after it is left out.
        let _ = view.handle_key(left, &mut text);
        let _ = view.handle_key(left, &mut text);
        let cols2 = draw_at(&mut view, 22);
        assert_eq!(cols2, vec![0]);

        // HTML panel with narrow width (inner width <= 1 -> no scrollbar) and normal width.
        let mut app = app_at(&temp("l2-html-narrow"));
        app.html_panel = Some(crate::html_character_picker::Panel::open());
        let _ = render(&mut app, 3, 12);
        let _ = render(&mut app, 60, 12);
    }
}
