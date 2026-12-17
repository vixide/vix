//! Org → TODO Keywords: stepping a headline's keyword through the file's
//! `#+TODO` sets as Org's `S-` and `C-S-` arrows do (T1010).

use crate::Item;

/// The TODO Keywords submenu of the Org menu.
pub(crate) const ORG_TODO_KEYWORDS: &[Item] = &[
    Item::leaf("menu.item.org.todo.next", "org.todo.next", ""),
    Item::leaf("menu.item.org.todo.previous", "org.todo.previous", ""),
    Item::leaf("menu.item.org.todo.next_set", "org.todo.next_set", ""),
    Item::leaf(
        "menu.item.org.todo.previous_set",
        "org.todo.previous_set",
        "",
    ),
];
