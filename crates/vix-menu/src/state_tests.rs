//! The filter on a menu built here, the first selectable item, menu help
//! and the open/close state (a mutation pass found them unchecked).
//! Not tested here: `set_theme_names` and `set_action_filter`, which set
//! process-wide state once, before the first `menus()`; a test cannot set
//! them without racing every other test in the binary.

use super::*;

static LEAVES: &[Item] = &[
    Item::leaf("l.c", "c.keep", ""),
    Item::leaf("l.d", "b.drop", ""),
];
static DROPPED: &[Item] = &[Item::leaf("l.e", "b.gone", "")];
static ITEMS: &[Item] = &[
    Item::leaf("l.a", "a.keep", ""),
    SEP,
    Item::leaf("l.b", "a.also", ""),
    Item::sub("l.s", LEAVES),
    Item::sub("l.t", DROPPED),
    SEP,
    Item::leaf("l.x", "b.x", ""),
];

fn keep(action: &str) -> bool {
    !action.starts_with("b.")
}

#[test]
fn the_filter_keeps_a_separator_between_kept_items_and_filters_submenus() {
    let out = filter_items(ITEMS, keep);
    let actions: Vec<&str> = out.iter().map(|i| i.action).collect();
    assert_eq!(
        actions,
        ["a.keep", SEPARATOR, "a.also", ""],
        "the emptied submenu and the trailing run go"
    );
    let sub = out
        .get(3)
        .and_then(|i| i.submenu)
        .expect("the submenu with a kept leaf stays");
    let kept: Vec<&str> = sub.iter().map(|i| i.action).collect();
    assert_eq!(kept, ["c.keep"], "its rejected leaf is gone too");
    assert_eq!(out.get(3).map(|i| i.label), Some("l.s"));
}

#[test]
fn the_first_selectable_item_skips_leading_separators() {
    static LEADING: &[Item] = &[SEP, SEP, Item::leaf("l.z", "z", "")];
    assert_eq!(first_selectable(LEADING), 2);
    assert_eq!(first_selectable(ITEMS), 0);
    assert_eq!(first_selectable(&[]), 0);
}

#[test]
fn every_top_menu_has_help_and_all_menus_are_the_unfiltered_bar() {
    let all = all_menus();
    assert!(all.iter().any(|m| m.name == "menu.file"));
    let with_help: Vec<String> = all.iter().filter_map(MenuDef::help).collect();
    assert!(!with_help.is_empty(), "the top menus have hover help");
    let distinct: std::collections::BTreeSet<&String> = with_help.iter().collect();
    assert!(
        distinct.len() > 1,
        "each menu has its own help, not one shared text"
    );
    for h in &with_help {
        assert!(
            !h.trim().is_empty() && !h.starts_with("menu."),
            "a translation, not a key: {h:?}"
        );
    }
}

#[test]
fn a_menu_opens_in_range_and_closes() {
    let mut m = Menu::default();
    assert!(!m.is_open());
    m.open_index(m.defs().len());
    assert!(!m.is_open(), "one past the last menu opens nothing");
    m.open_index(0);
    assert!(m.is_open());
    assert_eq!(m.open, Some(0));
    assert!(!m.submenu_open(), "a menu opens with no submenu open");
    m.close();
    assert!(!m.is_open());
    m.toggle();
    assert!(m.is_open(), "toggle opens the first menu");
    m.toggle();
    assert!(!m.is_open());
}
