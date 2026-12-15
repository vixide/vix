//! Dock panels along the bottom-strip family: the test-run tree, the debug
//! (DAP) panel, the outline dock (document structure sidebar), and the
//! notifications drawer.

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

use crate::geo::Geo;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, List, ListItem, ListState, Paragraph, Wrap};

use super::{draw_hscrollbar, draw_scrollbar, hslice_spans, span_line_width};
use crate::app::{App, Focus};
use crate::messages::{Level, Message};
use crate::theme::{self, icon};

/// Draw the test-results panel in the right dock, titled with the
/// pass/fail/ignored tally.
pub(super) fn draw_test_panel(app: &mut App, frame: &mut Frame, area: Rect) {
    use crate::test_runner::Status;
    let (pass, fail, ignore) = app
        .test_suite
        .as_ref()
        .map_or((0, 0, 0), crate::test_runner::Suite::tally);
    let outcome = app
        .test_outcome_label()
        .map_or_default(|o| format!("\u{b7} {o} "));
    let block = Block::default()
        .style(theme::region_base(theme::Region::RightDock))
        .borders(Borders::TOP | Borders::LEFT)
        .border_type(BorderType::Rounded)
        .border_style(theme::region_title(theme::Region::RightDock, false))
        .title(format!(
            " {} {} {pass}/{fail}/{ignore} {outcome}",
            icon::CODE,
            t!("ui.tests")
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.layout.test_panel = inner;

    if app.test_cases().is_empty() {
        let hint = Paragraph::new(app.test_panel_hint())
            .style(theme::dim())
            .wrap(Wrap { trim: true });
        frame.render_widget(hint, inner);
        return;
    }
    let view_h = usize::from(inner.height);
    let lines: Vec<Line> = app
        .test_cases()
        .iter()
        .enumerate()
        .take(view_h)
        .map(|(i, r)| {
            let (icon, style) = match r.status {
                Status::Pass => ("\u{2713} ", Style::default().fg(Color::Green)),
                Status::Fail => ("\u{2717} ", Style::default().fg(Color::Red)),
                Status::Ignore => ("\u{25cb} ", theme::dim()),
            };
            let row = Line::from(vec![Span::styled(icon, style), Span::raw(r.label.clone())]);
            if i == app.test_selected {
                row.style(theme::selected())
            } else {
                row
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Draw the debugger (DAP) panel in the right dock: its sections and rows.
pub(super) fn draw_debug_panel(app: &mut App, frame: &mut Frame, area: Rect) {
    use crate::dap::view::{RowKind, Section};
    let focused = app.focus == Focus::Debug;
    let block = Block::default()
        .style(theme::region_base(theme::Region::RightDock))
        .borders(Borders::TOP | Borders::LEFT)
        .border_type(BorderType::Rounded)
        .border_style(theme::region_title(theme::Region::RightDock, focused))
        .title(format!(" {} {} ", icon::CODE, t!("ui.debug")));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.layout.debug_panel = inner;

    if !app.dap.is_active() {
        let hint = Paragraph::new(t!("ui.debug_idle").to_string())
            .style(theme::dim())
            .wrap(Wrap { trim: true });
        frame.render_widget(hint, inner);
        return;
    }
    let rows = app.dap_view.rows();
    let height = usize::from(inner.height);
    // Keep the highlight in view.
    let view = &mut app.dap_view;
    if view.selected < view.scroll {
        view.scroll = view.selected;
    } else if height > 0 && view.selected >= view.scroll.plus(height) {
        view.scroll = view.selected.plus(1).minus(height);
    }
    view.scroll = view.scroll.min(rows.len().minus(1));
    let (scroll, selected) = (view.scroll, view.selected);
    let lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(scroll)
        .take(height)
        .map(|(i, row)| {
            let line = match &row.kind {
                RowKind::Header(section) => Line::from(Span::styled(
                    match section {
                        Section::Threads => t!("ui.debug_threads"),
                        Section::Stack => t!("ui.debug_call_stack"),
                        Section::Variables => t!("ui.debug_variables"),
                        _ => t!("ui.debug_watch"),
                    }
                    .to_string(),
                    theme::title(true).add_modifier(Modifier::BOLD),
                )),
                RowKind::Empty(_) => Line::from(Span::styled("  —", theme::dim())),
                _ => debug_row_line(row),
            };
            if focused && i == selected {
                line.style(theme::selected())
            } else {
                line
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// One thread, frame, variable or watch row: a marker for the current
/// thread/frame or an expander, the name, and its value or location dimmed.
fn debug_row_line(row: &crate::dap::view::Row) -> Line<'static> {
    use crate::dap::view::RowKind;
    let indent = "  ".repeat(row.depth.plus(1));
    let marker = if row.current {
        "\u{25b6} "
    } else if row.expanded {
        "\u{25be} "
    } else if row.expandable {
        "\u{25b8} "
    } else {
        "  "
    };
    let detail = match row.kind {
        RowKind::Node(_) | RowKind::Watch(_) if !row.detail.is_empty() => {
            format!(" = {}", row.detail)
        }
        _ if !row.detail.is_empty() => format!("  {}", row.detail),
        _ => String::new(),
    };
    Line::from(vec![
        Span::raw(format!("{indent}{marker}{}", row.label)),
        Span::styled(detail, theme::dim()),
    ])
}

/// Draw the symbol-outline panel in the right dock.
pub(super) fn draw_outline_dock(app: &mut App, frame: &mut Frame, area: Rect) {
    let block = Block::default()
        .style(theme::region_base(theme::Region::RightDock))
        .borders(Borders::TOP | Borders::LEFT)
        .border_type(BorderType::Rounded)
        .border_style(theme::region_title(theme::Region::RightDock, false))
        .title(format!(" {} {} ", icon::CODE, t!("ui.outline")));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.layout.outline_dock = inner;

    let Some(o) = app.outline_dock.as_mut() else {
        let hint = Paragraph::new(t!("status.outline_empty").to_string())
            .style(theme::dim())
            .wrap(Wrap { trim: true });
        frame.render_widget(hint, inner);
        return;
    };
    let view_h = usize::from(inner.height);
    o.ensure_visible(view_h);
    let mut lines: Vec<Line> = Vec::with_capacity(view_h);
    for (idx, e) in o.entries.iter().enumerate().skip(o.scroll).take(view_h) {
        let kind = if e.kind.is_empty() {
            String::new()
        } else {
            format!("{:<6} ", e.kind)
        };
        if idx == o.selected {
            lines.push(Line::from(Span::styled(
                format!("{kind}{}", e.name),
                theme::selected(),
            )));
        } else {
            lines.push(Line::from(vec![
                Span::styled(kind, theme::dim()),
                Span::raw(e.name.clone()),
            ]));
        }
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Make the URLs in notifications clickable (T628): record the message list's
/// area and every URL the messages carry for the end-of-frame hyperlink pass.
fn register_message_links(app: &mut App, list_area: Rect, urls: Vec<String>) {
    if !app.terminal_caps.hyperlinks {
        return;
    }
    if !urls.is_empty() {
        app.layout.hyperlink_regions.push((list_area, urls));
    }
}

/// One message as the dock shows it: its level's symbol, its text and the
/// close "x".
fn message_row(m: &Message) -> Vec<Span<'static>> {
    let (sym, sym_style) = match m.level {
        Level::Info | Level::Advice => (icon::INFO, Style::default()),
        Level::Warn => (icon::BELL, Style::default()),
        Level::Error => (icon::CLOSE, Style::default()),
    };
    vec![
        Span::styled(format!("{sym} "), sym_style),
        Span::raw(m.text.clone()),
        Span::styled(format!("  {}", icon::CLOSE), theme::dim()),
    ]
}

/// The rows `(start, len)` a list of `total` messages shows in `height` rows
/// with `selected` in view: the first rows until the selection would fall off
/// the bottom, then the rows ending at it (as `ListState` scrolls).
fn message_window(selected: usize, total: usize, height: usize) -> (usize, usize) {
    let start = selected.plus(1).minus(height).min(total.minus(1));
    (start, height.min(total.minus(start)))
}

/// The rows for `len` messages from `start`.
fn message_rows(items: &[Message], start: usize, len: usize) -> Vec<Vec<Span<'static>>> {
    items
        .iter()
        .skip(start)
        .take(len)
        .map(message_row)
        .collect()
}

/// Draw the messages panel in the right dock. The right dock keeps only its top
/// and left borders.
pub(super) fn draw_messages(app: &mut App, frame: &mut Frame, area: Rect) {
    let focused = app.focus == Focus::Messages;
    let block = Block::default()
        .style(theme::region_base(theme::Region::RightDock))
        // The right dock keeps only its top and left borders.
        .borders(Borders::TOP | Borders::LEFT)
        .border_type(BorderType::Rounded)
        .border_style(theme::region_title(theme::Region::RightDock, focused))
        .title(format!(" {} {} ", icon::BELL, t!("ui.messages")));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if app.messages.items.is_empty() {
        let hint = Paragraph::new(t!("ui.no_messages").to_string())
            .style(theme::dim())
            .wrap(Wrap { trim: true });
        frame.render_widget(hint, inner);
        if super::layout_mirrored(app) {
            super::bidi::reflect_rows(
                frame.buffer_mut(),
                inner.x,
                inner.right(),
                inner.y,
                inner.bottom(),
            );
        }
        return;
    }

    // T999: only the rows that can be on screen are built (and measured for
    // the horizontal scrollbar), so a frame costs the same however many
    // messages a long session has collected; it built and cloned every one.
    let total = app.messages.items.len();
    let selected = app.messages.selected;
    let window = |height: usize| message_window(selected, total, height);
    let rows_of = |(start, len)| message_rows(&app.messages.items, start, len);
    let allow_bars = app.settings.viewport.show_scrollbar && inner.width > 1 && inner.height > 1;
    let vbar = allow_bars && total > usize::from(inner.height);
    let text_w = usize::from(inner.width.minus(u16::from(vbar)));
    let content_w = rows_of(window(usize::from(inner.height)))
        .iter()
        .map(|s| span_line_width(s))
        .max()
        .unwrap_or(0);
    let hbar = allow_bars && content_w > text_w;
    let body_h = inner.height.minus(u16::from(hbar));
    let hmax = content_w.minus(text_w);
    app.messages_hmax = hmax;
    app.messages_view.hscroll = app.messages_view.hscroll.min(hmax);
    let off = app.messages_view.hscroll;

    let (start, len) = window(usize::from(body_h));
    app.messages_view.top = start;
    let rows = rows_of((start, len));
    let items: Vec<ListItem> = rows
        .iter()
        .map(|s| ListItem::new(Line::from(hslice_spans(s, off, text_w))))
        .collect();
    let list_area = Rect {
        width: u16::try_from(text_w).unwrap_or(u16::MAX),
        height: body_h,
        ..inner
    };
    let list = List::new(items).highlight_style(theme::selected());
    let mut state = ListState::default();
    state.select(Some(selected.minus(start)));
    frame.render_stateful_widget(list, list_area, &mut state);
    let shown = app.messages.items.iter().skip(start).take(len);
    let urls = super::hyperlink::urls_in(shown.map(|m| m.text.as_str()));
    register_message_links(app, list_area, urls);
    // Mirrored layouts right-align each message, so the close "x" lands on the
    // dock's right edge where `messages_mouse` hits it (T564).
    if super::layout_mirrored(app) {
        super::bidi::reflect_rows(
            frame.buffer_mut(),
            list_area.x,
            list_area.right(),
            list_area.y,
            list_area.bottom(),
        );
    }
    if vbar {
        let sb = Rect {
            x: inner.x.plus(inner.width).minus(1),
            y: inner.y,
            width: 1,
            height: body_h,
        };
        draw_scrollbar(frame, sb, app.messages.selected, total.minus(1));
    }
    app.layout.messages_hscrollbar = if hbar {
        let hb = Rect {
            x: inner.x,
            y: inner.y.plus(inner.height).minus(1),
            width: u16::try_from(text_w).unwrap_or(u16::MAX),
            height: 1,
        };
        draw_hscrollbar(frame, hb, off, hmax);
        hb
    } else {
        Rect::default()
    };
}

#[cfg(test)]
#[path = "tests_r3_docks.rs"]
mod r3_tests;
