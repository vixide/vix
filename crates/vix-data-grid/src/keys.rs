//! The one key table every grid uses (T1030): the Table Editor, Column View
//! and the database results grid all read their moving, paging, sorting,
//! filtering, finding, column-width, copying and row-selection keys from
//! [`KEYS`], and [`moved`] moves a cursor the same way in each.

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use crate::{add_or, sub_or};

/// A command from the shared key table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GridCommand {
    /// One row up.
    Up,
    /// One row down.
    Down,
    /// One column left.
    Left,
    /// One column right.
    Right,
    /// A page of rows up.
    PageUp,
    /// A page of rows down.
    PageDown,
    /// The first row.
    FirstRow,
    /// The last row.
    LastRow,
    /// The first column.
    FirstColumn,
    /// The last column.
    LastColumn,
    /// Cycle the sort on the cursor's column: ascending, descending, off.
    Sort,
    /// Type a filter: only the rows with a cell containing it are shown.
    Filter,
    /// The next cell containing the filter text.
    FindNext,
    /// The previous cell containing the filter text.
    FindPrevious,
    /// Widen the cursor's column by one.
    Widen,
    /// Narrow the cursor's column by one.
    Narrow,
    /// Copy the cursor's cell.
    CopyCell,
    /// Copy the selected rows (the cursor's row when none is selected) as
    /// tab-separated text.
    CopyRows,
    /// Select or clear the cursor's row (T1031).
    ToggleRow,
    /// Select every visible row, or clear them when all are selected (T1031).
    ToggleAll,
    /// Move one row up, extending the selection from its anchor row (T1032).
    ExtendUp,
    /// Move one row down, extending the selection from its anchor row (T1032).
    ExtendDown,
    /// Move a page up, extending the selection from its anchor row (T1032).
    ExtendPageUp,
    /// Move a page down, extending the selection from its anchor row (T1032).
    ExtendPageDown,
    /// Add the cursor's column as the next sort key, or cycle it (T1034).
    AddSort,
    /// Fit the cursor's column to its widest cell (T1034).
    FitColumn,
    /// Open the grid's context menu at the cursor's row (T1033).
    ContextMenu,
}

impl GridCommand {
    /// Whether this is a Shift move that extends the row selection (T1032).
    #[must_use]
    pub fn is_extend(self) -> bool {
        matches!(
            self,
            GridCommand::ExtendUp
                | GridCommand::ExtendDown
                | GridCommand::ExtendPageUp
                | GridCommand::ExtendPageDown
        )
    }
}

/// One key of the table: a key code and the modifiers it needs. A
/// character key matches with or without Shift (the character says it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Binding {
    /// The key.
    pub code: KeyCode,
    /// The modifiers held (Shift ignored for a character).
    pub modifiers: KeyModifiers,
}

impl Binding {
    /// A key with no modifier.
    const fn key(code: KeyCode) -> Self {
        Binding {
            code,
            modifiers: KeyModifiers::NONE,
        }
    }

    /// A character key.
    const fn char(c: char) -> Self {
        Binding::key(KeyCode::Char(c))
    }

    /// A key held with Ctrl.
    const fn ctrl(code: KeyCode) -> Self {
        Binding {
            code,
            modifiers: KeyModifiers::CONTROL,
        }
    }

    /// A key held with Shift.
    const fn shift(code: KeyCode) -> Self {
        Binding {
            code,
            modifiers: KeyModifiers::SHIFT,
        }
    }

    /// Whether `key` is this binding.
    #[must_use]
    pub fn matches(&self, key: &KeyEvent) -> bool {
        let held = key.modifiers.difference(KeyModifiers::SHIFT);
        match (self.code, key.code) {
            (KeyCode::Char(a), KeyCode::Char(b)) => a == b && held == self.modifiers,
            (a, b) => a == b && key.modifiers == self.modifiers,
        }
    }

    /// The key event this binding is, for tests and examples.
    #[must_use]
    pub fn event(&self) -> KeyEvent {
        KeyEvent::new(self.code, self.modifiers)
    }

    /// The key as the keybinding reference writes it (`C-a`, `PageUp`, `k`).
    #[must_use]
    pub fn token(&self) -> String {
        let name = match self.code {
            KeyCode::Char(' ') => "Space".to_string(),
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Up => "Up".to_string(),
            KeyCode::Down => "Down".to_string(),
            KeyCode::Left => "Left".to_string(),
            KeyCode::Right => "Right".to_string(),
            KeyCode::PageUp => "PageUp".to_string(),
            KeyCode::PageDown => "PageDown".to_string(),
            KeyCode::Home => "Home".to_string(),
            KeyCode::End => "End".to_string(),
            KeyCode::F(n) => format!("F{n}"),
            KeyCode::Menu => "Menu".to_string(),
            other => format!("{other:?}"),
        };
        if self.modifiers.contains(KeyModifiers::CONTROL) {
            format!("C-{name}")
        } else if self.modifiers.contains(KeyModifiers::SHIFT) {
            format!("S-{name}")
        } else {
            name
        }
    }
}

/// One row of the key table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct GridKey {
    /// The command.
    pub command: GridCommand,
    /// Its keys, the first the one the reference lists first.
    pub keys: &'static [Binding],
    /// The i18n key of what it does.
    pub label: &'static str,
}

/// The key table every grid uses (T1030), in the order the reference lists
/// it. A grid that cannot do one of these says so in its status line.
pub const KEYS: &[GridKey] = &[
    GridKey {
        command: GridCommand::Up,
        keys: &[Binding::key(KeyCode::Up), Binding::char('k')],
        label: "ui.grid_key_up",
    },
    GridKey {
        command: GridCommand::Down,
        keys: &[Binding::key(KeyCode::Down), Binding::char('j')],
        label: "ui.grid_key_down",
    },
    GridKey {
        command: GridCommand::Left,
        keys: &[Binding::key(KeyCode::Left), Binding::char('h')],
        label: "ui.grid_key_left",
    },
    GridKey {
        command: GridCommand::Right,
        keys: &[Binding::key(KeyCode::Right), Binding::char('l')],
        label: "ui.grid_key_right",
    },
    GridKey {
        command: GridCommand::PageUp,
        keys: &[Binding::key(KeyCode::PageUp)],
        label: "ui.grid_key_page_up",
    },
    GridKey {
        command: GridCommand::PageDown,
        keys: &[Binding::key(KeyCode::PageDown)],
        label: "ui.grid_key_page_down",
    },
    GridKey {
        command: GridCommand::FirstRow,
        keys: &[Binding::char('g'), Binding::ctrl(KeyCode::Home)],
        label: "ui.grid_key_first_row",
    },
    GridKey {
        command: GridCommand::LastRow,
        keys: &[Binding::char('G'), Binding::ctrl(KeyCode::End)],
        label: "ui.grid_key_last_row",
    },
    GridKey {
        command: GridCommand::FirstColumn,
        keys: &[Binding::key(KeyCode::Home)],
        label: "ui.grid_key_first_column",
    },
    GridKey {
        command: GridCommand::LastColumn,
        keys: &[Binding::key(KeyCode::End)],
        label: "ui.grid_key_last_column",
    },
    GridKey {
        command: GridCommand::Sort,
        keys: &[Binding::char('s')],
        label: "ui.grid_key_sort",
    },
    GridKey {
        command: GridCommand::Filter,
        keys: &[Binding::char('/')],
        label: "ui.grid_key_filter",
    },
    GridKey {
        command: GridCommand::FindNext,
        keys: &[Binding::char('n')],
        label: "ui.grid_key_find_next",
    },
    GridKey {
        command: GridCommand::FindPrevious,
        keys: &[Binding::char('N')],
        label: "ui.grid_key_find_previous",
    },
    GridKey {
        command: GridCommand::Widen,
        keys: &[Binding::char('>')],
        label: "ui.grid_key_widen",
    },
    GridKey {
        command: GridCommand::Narrow,
        keys: &[Binding::char('<')],
        label: "ui.grid_key_narrow",
    },
    GridKey {
        command: GridCommand::CopyCell,
        keys: &[Binding::char('y')],
        label: "ui.grid_key_copy_cell",
    },
    GridKey {
        command: GridCommand::CopyRows,
        keys: &[Binding::char('Y')],
        label: "ui.grid_key_copy_rows",
    },
    GridKey {
        command: GridCommand::ToggleRow,
        keys: &[Binding::char(' ')],
        label: "ui.grid_key_toggle_row",
    },
    GridKey {
        command: GridCommand::ToggleAll,
        keys: &[Binding::ctrl(KeyCode::Char('a'))],
        label: "ui.grid_key_toggle_all",
    },
    GridKey {
        command: GridCommand::ExtendUp,
        keys: &[Binding::shift(KeyCode::Up)],
        label: "ui.grid_key_extend_up",
    },
    GridKey {
        command: GridCommand::ExtendDown,
        keys: &[Binding::shift(KeyCode::Down)],
        label: "ui.grid_key_extend_down",
    },
    GridKey {
        command: GridCommand::ExtendPageUp,
        keys: &[Binding::shift(KeyCode::PageUp)],
        label: "ui.grid_key_extend_page_up",
    },
    GridKey {
        command: GridCommand::ExtendPageDown,
        keys: &[Binding::shift(KeyCode::PageDown)],
        label: "ui.grid_key_extend_page_down",
    },
    GridKey {
        command: GridCommand::AddSort,
        keys: &[Binding::char('S')],
        label: "ui.grid_key_add_sort",
    },
    GridKey {
        command: GridCommand::FitColumn,
        keys: &[Binding::char('=')],
        label: "ui.grid_key_fit_column",
    },
    GridKey {
        command: GridCommand::ContextMenu,
        keys: &[Binding::key(KeyCode::Menu), Binding::shift(KeyCode::F(10))],
        label: "ui.grid_key_context_menu",
    },
];

/// The command `key` is in the shared table, if any.
#[must_use]
pub fn command(key: &KeyEvent) -> Option<GridCommand> {
    KEYS.iter()
        .find(|k| k.keys.iter().any(|b| b.matches(key)))
        .map(|k| k.command)
}

/// The cursor after a moving command, in a grid of `rows` by `cols` shown
/// rows and columns with `page` rows to a page; `None` for a command that
/// does not move it. Movement stops at the first and last row and column.
#[must_use]
pub fn moved(
    command: GridCommand,
    (row, col): (usize, usize),
    (rows, cols): (usize, usize),
    page: usize,
) -> Option<(usize, usize)> {
    let last_row = sub_or(rows, 1, 0);
    let last_col = sub_or(cols, 1, 0);
    let page = page.max(1);
    let to = match command {
        GridCommand::Up | GridCommand::ExtendUp => (sub_or(row, 1, 0), col),
        GridCommand::Down | GridCommand::ExtendDown => {
            (add_or(row, 1, last_row).min(last_row), col)
        }
        GridCommand::Left => (row, sub_or(col, 1, 0)),
        GridCommand::Right => (row, add_or(col, 1, last_col).min(last_col)),
        GridCommand::PageUp | GridCommand::ExtendPageUp => (sub_or(row, page, 0), col),
        GridCommand::PageDown | GridCommand::ExtendPageDown => {
            (add_or(row, page, last_row).min(last_row), col)
        }
        GridCommand::FirstRow => (0, col),
        GridCommand::LastRow => (last_row, col),
        GridCommand::FirstColumn => (row, 0),
        GridCommand::LastColumn => (row, last_col),
        _ => return None,
    };
    Some(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_maps_to_its_command_and_no_key_is_listed_twice() {
        let mut seen = Vec::new();
        for row in KEYS {
            for b in row.keys {
                assert_eq!(command(&b.event()), Some(row.command), "{}", b.token());
                assert!(!seen.contains(b), "{} listed twice", b.token());
                seen.push(*b);
            }
        }
    }

    #[test]
    fn shift_is_ignored_on_characters_but_other_modifiers_are_not() {
        let shifted = KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT);
        assert_eq!(command(&shifted), Some(GridCommand::LastRow));
        let ctrl_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
        assert_eq!(command(&ctrl_s), None, "Ctrl+S saves; it is not a sort");
        let ctrl_home = KeyEvent::new(KeyCode::Home, KeyModifiers::CONTROL);
        assert_eq!(command(&ctrl_home), Some(GridCommand::FirstRow));
        assert_eq!(Binding::ctrl(KeyCode::Char('a')).token(), "C-a");
        assert_eq!(Binding::char(' ').token(), "Space");
        assert_eq!(Binding::shift(KeyCode::F(10)).token(), "S-F10");
        assert_eq!(Binding::key(KeyCode::Menu).token(), "Menu");
        let shift_up = KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT);
        assert_eq!(command(&shift_up), Some(GridCommand::ExtendUp), "not Up");
        let upper_s = KeyEvent::new(KeyCode::Char('S'), KeyModifiers::SHIFT);
        assert_eq!(command(&upper_s), Some(GridCommand::AddSort));
    }

    /// The extending moves are the moves (T1032); `is_extend` names them.
    #[test]
    fn extending_moves_move_like_their_plain_keys() {
        let size = (5, 3);
        assert_eq!(
            moved(GridCommand::ExtendDown, (4, 0), size, 2),
            Some((4, 0))
        );
        assert_eq!(moved(GridCommand::ExtendUp, (2, 1), size, 2), Some((1, 1)));
        assert_eq!(
            moved(GridCommand::ExtendPageDown, (1, 1), size, 2),
            Some((3, 1))
        );
        assert_eq!(
            moved(GridCommand::ExtendPageUp, (1, 1), size, 9),
            Some((0, 1))
        );
        assert!(GridCommand::ExtendUp.is_extend());
        assert!(!GridCommand::Up.is_extend());
    }

    #[test]
    fn moves_stop_at_the_edges() {
        let size = (5, 3);
        assert_eq!(moved(GridCommand::Up, (0, 0), size, 2), Some((0, 0)));
        assert_eq!(moved(GridCommand::Down, (4, 0), size, 2), Some((4, 0)));
        assert_eq!(moved(GridCommand::PageDown, (1, 1), size, 2), Some((3, 1)));
        assert_eq!(moved(GridCommand::PageDown, (4, 1), size, 9), Some((4, 1)));
        assert_eq!(moved(GridCommand::PageUp, (1, 1), size, 9), Some((0, 1)));
        assert_eq!(
            moved(GridCommand::LastColumn, (2, 0), size, 1),
            Some((2, 2))
        );
        assert_eq!(moved(GridCommand::LastRow, (2, 2), size, 1), Some((4, 2)));
        assert_eq!(moved(GridCommand::FirstRow, (2, 2), size, 1), Some((0, 2)));
        assert_eq!(
            moved(GridCommand::FirstColumn, (2, 2), size, 1),
            Some((2, 0))
        );
        assert_eq!(moved(GridCommand::Right, (0, 2), size, 1), Some((0, 2)));
        assert_eq!(moved(GridCommand::Sort, (0, 0), size, 1), None);
        assert_eq!(moved(GridCommand::Down, (0, 0), (0, 0), 1), Some((0, 0)));
    }

    #[test]
    fn left_moves_one_column_and_stops_at_the_first() {
        assert_eq!(moved(GridCommand::Left, (2, 3), (5, 5), 1), Some((2, 2)));
        assert_eq!(moved(GridCommand::Left, (2, 0), (5, 5), 1), Some((2, 0)));
    }
}
