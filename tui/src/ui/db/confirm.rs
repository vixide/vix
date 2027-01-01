//! The confirmations of the DB overlay (T781, T1170): why it asks, Cancel
//! (which has the focus) and Run, then every statement in full, scrollable.

use crate::geo::Geo;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthChar as _;

use super::super::focus_cursor::FocusAt;
use crate::app::App;
use crate::theme;

/// `text` as display lines at most `width` columns wide; nothing is left out.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for source in text.lines() {
        let mut line = String::new();
        let mut used = 0usize;
        for c in source.replace('\t', "    ").chars() {
            let w = c.width().unwrap_or(0);
            if used.plus(w) > width && !line.is_empty() {
                out.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(c);
            used = used.plus(w);
        }
        out.push(line);
    }
    out
}

/// Draw one confirmation and return `scroll` clamped to what there is to
/// scroll.
fn draw(
    frame: &mut Frame,
    area: Rect,
    title: Line<'static>,
    why: &[String],
    statements: &[String],
    scroll: usize,
) -> usize {
    let width = usize::from(area.width).minus(2).max(1);
    let mut lines = vec![title];
    for reason in why {
        for text in wrap(reason, width) {
            lines.push(Line::from(format!(" {text}")));
        }
    }
    let buttons = lines.len();
    lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled(
            format!("[ {} ]", t!("ui.db_confirm_cancel")),
            theme::selected(),
        ),
        Span::raw("  "),
        Span::styled(format!("[ {} ]", t!("ui.db_confirm_run")), theme::base()),
    ]));
    lines.push(Line::default());

    let body: Vec<String> = statements.iter().flat_map(|s| wrap(s, width)).collect();
    let mut height = usize::from(area.height).minus(lines.len());
    let cut = body.len() > height;
    if cut {
        height = height.minus(1); // the "more lines" note
    }
    let scroll = scroll.min(body.len().minus(height));
    lines.extend(
        body.iter()
            .skip(scroll)
            .take(height)
            .map(|text| Line::from(format!(" {text}"))),
    );
    if cut {
        let hidden = body.len().minus(height);
        lines.push(Line::from(Span::styled(
            format!(" {}", t!("ui.db_confirm_more", count = hidden)),
            theme::dim(),
        )));
    }
    frame.render_widget(Paragraph::new(lines), area);
    let row = u16::try_from(buttons).unwrap_or(u16::MAX);
    frame.focus_at((
        area.x.plus(1.min(area.width.minus(1))),
        area.y.plus(row.min(area.height.minus(1))),
    ));
    scroll
}

/// The write/DDL confirmation of the workbench.
pub(super) fn draw_db_confirm(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(b) = app.db.as_mut() else {
        return;
    };
    // Every pending statement in full (T781): on production in particular the
    // user approves exactly the SQL that will run.
    let env = b.active_environment();
    let title = Line::from(vec![
        Span::styled(format!(" {} ", t!("ui.db_confirm")), theme::title(true)),
        Span::styled(
            crate::db::environment::badge(env),
            crate::db::environment::style(env),
        ),
    ]);
    let (why, statements) = (b.pending_reasons(), b.pending_statements());
    b.view_scroll = draw(frame, area, title, &why, &statements, b.view_scroll);
}

/// The schema compare's run confirmation (T785).
pub(super) fn draw_db_compare_confirm(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(b) = app.db.as_mut() else {
        return;
    };
    let Some(c) = b.compare() else {
        return;
    };
    let statements: Vec<String> = c.plan().runnable().into_iter().map(String::from).collect();
    let title = Line::from(Span::styled(
        format!(
            " {}",
            t!(
                "ui.db_compare_confirm",
                count = statements.len(),
                name = c.target_name()
            )
        ),
        theme::title(true),
    ));
    let mut why = Vec::new();
    if let Some(env) = c.target_environment() {
        why.push(t!("ui.db_compare_confirm_env", env = env).to_string());
    }
    why.push(t!("ui.db_compare_confirm_note").to_string());
    b.view_scroll = draw(frame, area, title, &why, &statements, b.view_scroll);
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn wrapping_keeps_every_character() {
        assert_eq!(wrap("abcdef\n\ngh", 4), ["abcd", "ef", "", "gh"]);
        assert_eq!(wrap("你好吗", 4), ["你好", "吗"]);
        assert_eq!(wrap("a\tb", 10), ["a    b"]);
    }
}
