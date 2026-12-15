//! Tools → Notes: views over the project's Markdown notes that a Markdown
//! language server does not give (T1043, T1045; `crates/vix-roam/spec/index.md`,
//! "Markdown notes").

use crate::Item;

/// The Notes submenu of the Tools menu.
pub(crate) const TOOLS_NOTES: &[Item] = &[
    Item::leaf("menu.item.tools.notes.backlinks", "notes.backlinks", ""),
    Item::leaf(
        "menu.item.tools.notes.link_mention",
        "notes.link_mention",
        "",
    ),
    Item::leaf(
        "menu.item.tools.notes.health_check",
        "notes.health_check",
        "",
    ),
];
