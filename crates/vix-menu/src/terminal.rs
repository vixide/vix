//! Tools → Terminal: the integrated terminals (T631) and their commands
//! (T1038; `crates/vix-terminal/spec/index.md`).

use crate::Item;

/// Tools → Terminal (T631): several integrated terminals as tabs.
pub(crate) const TOOLS_TERMINAL: &[Item] = &[
    Item::leaf("menu.item.terminal.toggle", "tools.terminal", ""),
    Item::leaf("menu.item.terminal.new", "terminal.new", ""),
    Item::leaf("menu.item.terminal.next", "terminal.next", ""),
    Item::leaf("menu.item.terminal.prev", "terminal.prev", ""),
    Item::leaf("menu.item.terminal.copy", "terminal.copy", ""),
    Item::leaf(
        "menu.item.terminal.send_selection",
        "terminal.send_selection",
        "",
    ),
    Item::leaf("menu.item.terminal.restart", "terminal.restart", ""),
    Item::leaf(
        "menu.item.terminal.toggle_capture",
        "terminal.toggle_capture",
        "",
    ),
    Item::leaf(
        "menu.item.terminal.prev_command",
        "terminal.prev_command",
        "Ctrl Up",
    ),
    Item::leaf(
        "menu.item.terminal.next_command",
        "terminal.next_command",
        "Ctrl Down",
    ),
    Item::leaf(
        "menu.item.terminal.select_output",
        "terminal.select_output",
        "",
    ),
    Item::leaf("menu.item.terminal.copy_output", "terminal.copy_output", ""),
    Item::leaf("menu.item.terminal.close", "terminal.close", ""),
];
