//! The pointer on a grid (T1032, T1034): clicks, drags and double clicks
//! turned into row selection, sorting and column widths, the same in the
//! terminal and in every GUI (which send the same mouse events).

use std::time::{Duration, Instant};

use vix_input::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use crate::control::{GridControl, select};
use crate::{CheckHit, Gesture, HeaderHit, MIN_HAND_WIDTH};

/// Two clicks on one place within this time are a double click.
pub const DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// What the host does after the pointer acted on a grid.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PointerOutcome {
    /// Not the grid's: offer the event to whatever else is under it.
    Ignored,
    /// The grid took it.
    Handled,
    /// Open the grid's context menu at this screen position.
    Menu {
        /// Column.
        x: u16,
        /// Row.
        y: u16,
    },
    /// The grid took it and leaves this note for the status line.
    Note(String),
}

/// A drag in progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drag {
    /// Selecting rows from the anchor to the pointer.
    Rows,
    /// Resizing column `col` from `width` at pointer column `x`.
    Resize {
        /// The column.
        col: usize,
        /// Where the drag started.
        x: u16,
        /// The column's width then.
        width: usize,
    },
}

/// The pointer's state between events: a drag, the last click (for a
/// double click) and where a held pointer is.
#[derive(Debug, Clone, Default)]
pub struct Pointer {
    /// The drag in progress.
    drag: Option<Drag>,
    /// The last left click: when and where.
    last_click: Option<(Instant, u16, u16)>,
    /// The line the pointer was last on during a row drag.
    held_y: u16,
}

/// Whether `m` holds Ctrl, or Cmd on macOS (the GUIs report it as Super).
fn ctrl(m: KeyModifiers) -> bool {
    m.contains(KeyModifiers::CONTROL)
        || (cfg!(target_os = "macos") && m.contains(KeyModifiers::SUPER))
}

impl Pointer {
    /// A pointer with nothing in progress.
    #[must_use]
    pub fn new() -> Self {
        Pointer::default()
    }

    /// Whether a drag is in progress, so the host ticks it.
    #[must_use]
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Forget a drag (the grid closed).
    pub fn reset(&mut self) {
        self.drag = None;
    }

    /// Act on `mouse` over `grid` at time `now`.
    pub fn on_mouse(
        &mut self,
        grid: &mut dyn GridControl,
        mouse: MouseEvent,
        now: Instant,
    ) -> PointerOutcome {
        let (x, y) = (mouse.column, mouse.row);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => self.press(grid, mouse, now),
            MouseEventKind::Drag(MouseButton::Left) => match self.drag {
                Some(Drag::Rows) => {
                    self.held_y = y;
                    self.drag_rows(grid);
                    PointerOutcome::Handled
                }
                Some(Drag::Resize {
                    col,
                    x: from,
                    width,
                }) => {
                    let width = match x.checked_sub(from) {
                        Some(more) => width.checked_add(usize::from(more)),
                        None => from
                            .checked_sub(x)
                            .and_then(|less| width.checked_sub(usize::from(less))),
                    };
                    grid.set_column_width(col, width.unwrap_or(MIN_HAND_WIDTH));
                    PointerOutcome::Handled
                }
                None => PointerOutcome::Ignored,
            },
            MouseEventKind::Up(MouseButton::Left) => {
                if self.drag.take().is_some() {
                    PointerOutcome::Handled
                } else {
                    PointerOutcome::Ignored
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                let Some(row) = grid.view().row_at(x, y) else {
                    return PointerOutcome::Ignored;
                };
                let id = grid.shown_ids().get(row).copied();
                let kept = id.is_some_and(|id| grid.view().selection().contains(id));
                if kept {
                    grid.set_cursor_row(row);
                } else {
                    select(grid, Gesture::Only, row);
                }
                PointerOutcome::Menu { x, y }
            }
            _ => PointerOutcome::Ignored,
        }
    }

    /// A left press: a checkbox, a header cell or border, or a row.
    fn press(
        &mut self,
        grid: &mut dyn GridControl,
        mouse: MouseEvent,
        now: Instant,
    ) -> PointerOutcome {
        let (x, y) = (mouse.column, mouse.row);
        let double = self.last_click.is_some_and(|(at, cx, cy)| {
            cx == x
                && cy == y
                && now
                    .checked_duration_since(at)
                    .is_some_and(|d| d <= DOUBLE_CLICK)
        });
        self.last_click = Some((now, x, y));
        let shift = mouse.modifiers.contains(KeyModifiers::SHIFT);
        if let Some(hit) = grid.view().check_hit(x, y) {
            let ids = grid.shown_ids();
            match hit {
                CheckHit::Row(n) => {
                    if let Some(id) = ids.get(n) {
                        grid.view_mut().selection_mut().toggle(*id);
                        grid.view_mut().set_anchor(Some(*id));
                    }
                }
                _ => {
                    grid.view_mut().selection_mut().toggle_all(&ids);
                }
            }
            return PointerOutcome::Handled;
        }
        match grid.view().header_at(x, y) {
            Some(HeaderHit::Border(col)) => {
                if double {
                    self.drag = None;
                    grid.fit_column(col);
                } else {
                    let width = grid
                        .view()
                        .widths()
                        .get(col)
                        .copied()
                        .unwrap_or(MIN_HAND_WIDTH);
                    self.drag = Some(Drag::Resize { col, x, width });
                }
                return PointerOutcome::Handled;
            }
            Some(HeaderHit::Cell(col)) => {
                return grid
                    .sort_by(col, shift)
                    .map_or(PointerOutcome::Handled, PointerOutcome::Note);
            }
            _ => {}
        }
        let Some(row) = grid.view().row_at(x, y) else {
            return PointerOutcome::Ignored;
        };
        if ctrl(mouse.modifiers) {
            if !grid.selectable() {
                grid.set_cursor_row(row);
                return PointerOutcome::Note(crate::refused(crate::Refusal::NoSelection));
            }
            select(grid, Gesture::Toggle, row);
            return PointerOutcome::Handled;
        }
        let gesture = if shift {
            Gesture::Extend
        } else {
            Gesture::Only
        };
        select(grid, gesture, row);
        self.drag = Some(Drag::Rows);
        self.held_y = y;
        PointerOutcome::Handled
    }

    /// Extend a row drag to where the pointer is held.
    fn drag_rows(&mut self, grid: &mut dyn GridControl) {
        let count = grid.shown_ids().len();
        if let Some(row) = grid.view().drag_row(self.held_y, count) {
            select(grid, Gesture::Extend, row);
        }
    }

    /// A timer tick while a row drag is held past the top or bottom edge:
    /// one more row, so the grid keeps scrolling (as the editor does,
    /// T581). True when it moved.
    pub fn tick(&mut self, grid: &mut dyn GridControl) -> bool {
        if self.drag != Some(Drag::Rows) {
            return false;
        }
        let before = grid.cursor_row();
        self.drag_rows(grid);
        grid.cursor_row() != before
    }
}

#[cfg(test)]
mod tests;
