//! The question the workbench asks before staged changes or an open transaction
//! would be lost (T1163, T1165), drawn over whatever view is showing.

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

use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};

use crate::db::Question;
use crate::theme;

/// The question's own words.
fn text(asked: Question) -> String {
    match asked {
        Question::DiscardStaged => t!("ui.db_discard_question"),
        Question::OpenTransaction { unknown: true, .. } => t!("ui.db_tx_question_unknown"),
        _ => t!("ui.db_tx_question"),
    }
    .to_string()
}

/// The keys that answer it.
pub(super) fn keys(asked: Question) -> String {
    match asked {
        Question::DiscardStaged => t!("ui.db_discard_keys"),
        Question::OpenTransaction {
            can_commit: true, ..
        } => t!("ui.db_tx_keys"),
        _ => t!("ui.db_tx_rollback_keys"),
    }
    .to_string()
}

/// Draw the question as a box in the middle of `area`.
pub(super) fn draw(asked: Question, frame: &mut Frame, area: Rect) {
    let lines = vec![
        Line::from(Span::styled(text(asked), theme::title(true))),
        Line::from(keys(asked)),
    ];
    // Two borders, and room for each line to wrap once on a narrow screen.
    let rect = area.centered(Constraint::Length(64), Constraint::Length(6));
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true));
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }).block(block),
        rect,
    );
}
