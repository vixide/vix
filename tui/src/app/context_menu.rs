//! The right-click context menu (T1033): its items come from the surface
//! it opened on, the editor's fixed [`CONTEXT_ITEMS`] or a grid's
//! (`vix_data_grid::MENU`), each an action id run through
//! [`App::run_action`]; an item that cannot apply is shown disabled with
//! its reason. Owning spec: `crates/vix-editor/spec/right-click/index.md`.

use vix_input::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};

use super::{App, CONTEXT_ITEMS, ContextMenu, SEP_ACTION, rect_contains};
use crate::geo::Geo;

/// One row of the open context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContextEntry {
    /// The i18n key of its label.
    pub(crate) label: &'static str,
    /// The action it runs, or [`SEP_ACTION`] for a separator.
    pub(crate) action: &'static str,
    /// The i18n key of why it cannot apply now; `None` when it can.
    pub(crate) reason: Option<&'static str>,
}

impl ContextEntry {
    /// A separator row.
    pub(crate) const SEPARATOR: ContextEntry = ContextEntry {
        label: "menu.separator",
        action: SEP_ACTION,
        reason: None,
    };

    /// Whether this row is a separator.
    pub(crate) fn is_separator(&self) -> bool {
        self.action == SEP_ACTION
    }
}

/// The editor's rows, from [`CONTEXT_ITEMS`].
static EDITOR_ENTRIES: std::sync::LazyLock<Vec<ContextEntry>> = std::sync::LazyLock::new(|| {
    CONTEXT_ITEMS
        .iter()
        .map(|&(label, action)| ContextEntry {
            label,
            action,
            reason: None,
        })
        .collect()
});

impl App {
    /// Open the editor context menu at screen position `(x, y)`.
    pub(crate) fn open_context_menu(&mut self, x: u16, y: u16) {
        self.open_menu_with(EDITOR_ENTRIES.clone(), x, y);
    }

    /// Open a context menu of `entries` at `(x, y)`, the first item that
    /// is not a separator highlighted.
    pub(crate) fn open_menu_with(&mut self, entries: Vec<ContextEntry>, x: u16, y: u16) {
        let selected = entries.iter().position(|e| !e.is_separator()).unwrap_or(0);
        self.context_entries = entries;
        self.context_menu = Some(ContextMenu { selected, x, y });
    }

    /// The rows of the open context menu: the editor's when none were
    /// given (a menu state set directly).
    pub(crate) fn context_entries(&self) -> &[ContextEntry] {
        if self.context_entries.is_empty() {
            &EDITOR_ENTRIES
        } else {
            &self.context_entries
        }
    }

    /// Handle a key in the right-click context menu: Up/Down skip separator rows, Enter runs
    /// the item, Esc closes.
    pub(crate) fn context_menu_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.context_move(false),
            KeyCode::Down => self.context_move(true),
            KeyCode::Enter => self.run_context_selected(),
            KeyCode::Esc => self.context_menu = None,
            _ => {}
        }
    }

    /// Move the context-menu selection to the next/previous non-separator row.
    pub(crate) fn context_move(&mut self, down: bool) {
        let rows: Vec<bool> = self
            .context_entries()
            .iter()
            .map(ContextEntry::is_separator)
            .collect();
        let n = rows.len();
        let Some(cm) = self.context_menu.as_mut() else {
            return;
        };
        let mut i = cm.selected;
        for _ in 0..n {
            i = if down {
                vix_list_state::wrap_down(i, n)
            } else {
                vix_list_state::wrap_up(i, n)
            };
            if self
                .context_entries
                .get(i)
                .is_some_and(|e| !e.is_separator())
            {
                break;
            }
        }
        cm.selected = i;
    }

    /// Handle a mouse event in the context menu: a click outside dismisses it, a click on an
    /// item runs it (separators are inert).
    pub(crate) fn context_menu_mouse(&mut self, mouse: MouseEvent) {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let r = self.layout.context_menu;
        if !rect_contains(r, mouse.column, mouse.row) {
            self.context_menu = None; // click outside dismisses
            return;
        }
        let row = usize::from(mouse.row.minus(r.y.plus(1))); // +1 for the top border
        if self
            .context_entries
            .get(row)
            .is_some_and(|e| !e.is_separator())
        {
            if let Some(cm) = self.context_menu.as_mut() {
                cm.selected = row;
            }
            self.run_context_selected();
        }
    }

    /// Run the highlighted context-menu action and close the menu; a
    /// disabled item says why in the status line instead.
    pub(crate) fn run_context_selected(&mut self) {
        let entry = self
            .context_menu
            .as_ref()
            .and_then(|cm| self.context_entries().get(cm.selected).copied());
        self.context_menu = None;
        match entry {
            Some(e) if e.is_separator() => {}
            Some(ContextEntry {
                reason: Some(reason),
                ..
            }) => self.status = t!(reason).to_string(),
            Some(e) => self.run_action(e.action),
            None => {}
        }
    }
}
