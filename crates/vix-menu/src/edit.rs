//! The Edit menu; its submenus are in the crate root.

use crate::{
    EDIT_ALIGN, EDIT_DELETE, EDIT_FIND, EDIT_MACRO, EDIT_MODE, EDIT_MOVE, EDIT_SELECT,
    EDIT_SURROUND, EDIT_TRANSPOSE, Item, SEP,
};

/// The Edit menu: undo/redo, clipboard, find/replace, selection, line and case
/// operations, macros, and the structured-editor modes, mostly via submenus.
pub(crate) const EDIT: &[Item] = &[
    Item::leaf("menu.item.edit.undo", "edit.undo", "Ctrl Z"),
    Item::leaf("menu.item.edit.redo", "edit.redo", "Ctrl Shift Z"),
    Item::leaf("menu.item.edit.undo_branch", "edit.undo_branch", ""),
    Item::leaf("menu.item.edit.undo_tree", "edit.undo_tree", ""),
    SEP,
    Item::leaf("menu.item.edit.cut", "edit.cut", "Ctrl X"),
    Item::leaf("menu.item.edit.copy", "edit.copy", "Ctrl C"),
    Item::leaf("menu.item.edit.copy_location", "edit.copy_location", ""),
    Item::leaf(
        "menu.item.edit.copy_with_location",
        "edit.copy_with_location",
        "",
    ),
    Item::leaf("menu.item.edit.paste", "edit.paste", "Ctrl V"),
    Item::leaf(
        "menu.item.edit.paste_from_history",
        "edit.paste_from_history",
        "",
    ),
    SEP,
    Item::sub("menu.item.edit.find_menu", EDIT_FIND),
    Item::leaf(
        "menu.item.edit.structural_replace",
        "edit.structural_replace",
        "",
    ),
    Item::leaf(
        "menu.item.edit.structural_replace_workspace",
        "edit.structural_replace_workspace",
        "",
    ),
    Item::sub("menu.item.edit.select_menu", EDIT_SELECT),
    Item::sub("menu.item.edit.lines_menu", EDIT_MOVE),
    Item::sub("menu.item.edit.surround_menu", EDIT_SURROUND),
    Item::sub("menu.item.edit.align_menu", EDIT_ALIGN),
    Item::sub("menu.item.edit.mode", EDIT_MODE),
    SEP,
    Item::leaf(
        "menu.item.edit.toggle_comment",
        "edit.toggle_comment",
        "Ctrl /",
    ),
    Item::leaf("menu.item.edit.comment_banner", "edit.comment_banner", ""),
    Item::leaf("menu.item.edit.emmet_expand", "edit.emmet_expand", ""),
    Item::leaf("menu.item.edit.toggle_value", "edit.toggle_value", ""),
    Item::sub("menu.item.edit.delete_menu", EDIT_DELETE),
    Item::sub("menu.item.edit.transpose_menu", EDIT_TRANSPOSE),
    Item::leaf("menu.item.edit.wrap", "edit.wrap", ""),
    Item::leaf(
        "menu.item.edit.increment_number",
        "edit.increment_number",
        "",
    ),
    Item::leaf(
        "menu.item.edit.decrement_number",
        "edit.decrement_number",
        "",
    ),
    SEP,
    Item::sub("menu.item.edit.macro", EDIT_MACRO),
];
