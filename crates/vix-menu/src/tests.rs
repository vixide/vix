//! Unit tests for the menu data and the [`crate::Menu`] state machine.

#[test]
fn filter_drops_rejected_leaves_empty_submenus_and_stray_separators() {
    fn walk(items: &[Item]) {
        for (i, it) in items.iter().enumerate() {
            assert!(!it.action.starts_with("db."), "leaked {}", it.action);
            assert!(
                !(it.action == SEPARATOR && (i == 0 || i + 1 == items.len())),
                "edge separator"
            );
            assert!(
                !(it.action == SEPARATOR && i > 0 && items[i - 1].action == SEPARATOR),
                "doubled separator"
            );
            if let Some(sub) = it.submenu {
                walk(sub);
            }
        }
    }
    fn keep(action: &str) -> bool {
        !action.starts_with("db.")
    }
    let all = build_menus();
    let before: usize = all.len();
    let filtered = filter_menus(all, keep);
    // The whole DB menu goes; nothing else with a surviving leaf does.
    assert_eq!(filtered.len(), before - 1);
    assert!(filtered.iter().all(|m| m.name != "menu.db"));
    for m in &filtered {
        walk(m.items);
    }
}

use super::*;

/// Hover help resolves via the `{label}.help` i18n convention: a real key
/// yields text, a bogus label yields `None`, and separators never have help.
#[test]
fn help_text_present_for_known_absent_for_bogus() {
    assert_eq!(help_text("menu.item.__no_such_item__"), None);
    // `menu.file` / `menu.item.file.new` carry `.help` keys in locales/menu.yml.
    let file = menus()
        .iter()
        .find(|m| m.name == "menu.file")
        .expect("file menu");
    assert!(file.help().is_some(), "top-level menu help present");
    let new = file
        .items
        .iter()
        .find(|it| it.label == "menu.item.file.new")
        .expect("file.new item");
    assert!(new.help().is_some(), "menu item help present");
    assert_eq!(SEP.help(), None, "separators have no help");
}

/// Org → Node's Find/Insert Link/Random/Backlinks entries reuse Org →
/// Roam's exact actions (Run H, T527) and, via `Item::leaf_shared_help`,
/// their exact help text too -- rather than each locale carrying two
/// copies of the same sentence. `locales/menu.yml` has no
/// `menu.item.org.node.find.help` (etc.) entry any more, so this only
/// passes if the item's `help_key` override is actually wired up.
#[test]
fn org_node_items_share_help_text_with_their_org_roam_counterparts() {
    let pairs = [
        ("menu.item.org.node.find", "menu.item.org.roam.node_find"),
        (
            "menu.item.org.node.insert_link",
            "menu.item.org.roam.node_insert",
        ),
        (
            "menu.item.org.node.random",
            "menu.item.org.roam.node_random",
        ),
        (
            "menu.item.org.node.backlinks",
            "menu.item.org.roam.backlinks",
        ),
    ];
    let find_item = |label: &str| -> &Item {
        ORG_ROAM
            .iter()
            .chain(ORG_NODE.iter())
            .find(|it| it.label == label)
            .expect(label)
    };
    for (node_label, roam_label) in pairs {
        let node_help = find_item(node_label).help();
        let roam_help = find_item(roam_label).help();
        assert!(
            node_help.is_some(),
            "{node_label} should resolve shared help text"
        );
        assert_eq!(
            node_help, roam_help,
            "{node_label} and {roam_label} should share identical help text"
        );
        let stale_key = format!("{node_label}.help");
        assert_eq!(
            t!(&stale_key).to_string(),
            stale_key,
            "{stale_key} should no longer exist as its own catalog entry"
        );
    }
}

/// Every menu label that is an i18n key (by convention, prefixed `menu.` —
/// see [`Item::label`]) must actually translate. A few submenus (theme,
/// locale, time zone, …) are built at runtime with the raw display text
/// *as* the label (no `menu.` prefix), since there's nothing to translate;
/// those are intentionally skipped here. rust-i18n returns the key itself
/// for a missing translation, so a `menu.`-prefixed label coming back
/// unchanged means `locales/menu.yml` has no entry for it — or, as happened
/// once, the entry existed but `vix-i18n`'s embedded table was stale
/// because Cargo didn't know a locale-only edit should trigger a rebuild
/// (see `crates/vix-i18n/build.rs`).
#[test]
fn every_menu_label_translates() {
    fn check_items(items: &[Item], path: &mut Vec<&'static str>) {
        for item in items {
            if item.is_separator() {
                continue;
            }
            path.push(item.label);
            if item.label.starts_with("menu.") {
                assert_ne!(
                    item.label(),
                    item.label,
                    "menu label did not translate: {}",
                    path.join(" > ")
                );
            }
            if let Some(sub) = item.submenu {
                check_items(sub, path);
            }
            path.pop();
        }
    }
    for menu in menus() {
        assert_ne!(
            menu.title(),
            menu.name,
            "menu title did not translate: {}",
            menu.name
        );
        let mut path = vec![menu.name];
        check_items(menu.items, &mut path);
    }
}

/// The View → Keymap submenu must stay in sync with the keymap model: one
/// item per keymap, each action `view.keymap:<id>` in list order.
#[test]
fn keymap_submenu_matches_model() {
    let ids: Vec<&str> = VIEW_KEYMAP
        .iter()
        .map(|it| {
            it.action
                .strip_prefix("view.keymap:")
                .expect("keymap action prefix")
        })
        .collect();
    let model: Vec<&str> = vix_keymap_model::KEYMAPS.iter().map(|k| k.id).collect();
    assert_eq!(ids, model);
}

/// Index of the Tools menu and of its Generate item, derived from the live
/// menu so the test is independent of ordering.
fn tools_and_generate() -> (usize, usize) {
    let tools = menus()
        .iter()
        .position(|m| m.name == "menu.tools")
        .expect("tools menu");
    let gen_idx = menus()[tools]
        .items
        .iter()
        .position(|it| it.label == "menu.item.tools.insert")
        .expect("generate item");
    (tools, gen_idx)
}

/// Tools → Insert → UUID offers exactly v1…v8, dispatching the matching
/// `tools.insert.uuid.vN` actions.
#[test]
fn generate_uuid_submenu_lists_all_versions() {
    let actions: Vec<&str> = TOOLS_INSERT_UUID.iter().map(|it| it.action).collect();
    assert_eq!(
        actions,
        (1..=8)
            .map(|n| format!("tools.insert.uuid.v{n}"))
            .collect::<Vec<_>>()
    );
}

/// Keyboard navigation can descend all three levels: Tools → Insert → UUID
/// → "4" and `enter` returns the v4 action; `left` walks back up level by level.
#[test]
fn three_level_navigation_reaches_uuid_leaf() {
    let (tools, gen_idx) = tools_and_generate();
    let mut m = Menu::default();
    m.open_index(tools);
    m.item = Some(gen_idx);
    m.right(); // open Generate
    assert!(m.sub_open && !m.subsub_open);
    // Highlight the UUID submenu row (index 0) and open it.
    m.sub = Some(0);
    m.right();
    assert!(m.subsub_open, "third level should be open");
    // Opening highlights the first version (v1); step down to the 4th.
    assert_eq!(m.subsub, Some(0), "third level highlights its first item");
    for _ in 0..3 {
        m.down();
    }
    assert_eq!(m.enter(), Some("tools.insert.uuid.v4"));
    // Walking left collapses one level at a time.
    m.left();
    assert!(!m.subsub_open && m.sub_open);
    m.left();
    assert!(!m.sub_open);
}

#[test]
fn edit_macro_submenu_hosts_the_macro_actions() {
    let edit = menus().iter().find(|m| m.name == "menu.edit").unwrap();
    let mac = edit
        .items
        .iter()
        .find(|it| it.label == "menu.item.edit.macro")
        .and_then(|it| it.submenu)
        .expect("Edit has a Macro submenu");
    let actions: Vec<&str> = mac.iter().map(|it| it.action).collect();
    assert_eq!(
        actions,
        vec![
            "macro.record",
            "macro.play",
            "macro.save",
            "macro.play_saved"
        ]
    );
    // The macro items no longer sit directly in the Edit menu.
    assert!(!edit.items.iter().any(|it| it.action == "macro.record"));
}

#[test]
fn edit_mode_submenu_hosts_the_edit_surfaces() {
    let edit = menus().iter().find(|m| m.name == "menu.edit").unwrap();
    let mode = edit
        .items
        .iter()
        .find(|it| it.label == "menu.item.edit.mode")
        .and_then(|it| it.submenu)
        .expect("Edit has a Mode submenu");
    let actions: Vec<&str> = mode.iter().map(|it| it.action).collect();
    assert_eq!(
        actions,
        vec![
            "tools.edit_table",
            "tools.edit_outline",
            "tools.edit_json",
            "tools.edit_yaml",
            "tools.edit_bytes",
            "tools.edit_sql",
            "tools.edit_notebook",
        ]
    );
    // The edit surfaces no longer live in the Tools menu.
    let tools = menus().iter().find(|m| m.name == "menu.tools").unwrap();
    assert!(!tools.items.iter().any(|it| it.action == "tools.edit_table"));
}

#[test]
fn right_highlights_first_submenu_item() {
    let (tools, gen_idx) = tools_and_generate();
    let mut m = Menu::default();
    m.open_index(tools);
    m.item = Some(gen_idx);
    m.right();
    assert!(m.sub_open, "submenu opens");
    assert_eq!(
        m.sub,
        Some(first_selectable(
            menus()[tools].items[gen_idx].submenu.unwrap()
        ))
    );
}

#[test]
fn up_from_first_item_highlights_the_title() {
    let mut m = Menu::default();
    m.open_index(0);
    m.down(); // first item highlighted
    let first = first_selectable(menus()[0].items);
    assert_eq!(m.item, Some(first));
    m.up(); // moves up to the title (nothing highlighted)
    assert_eq!(
        m.item, None,
        "Up from the first item highlights the menu title"
    );
    m.up(); // from the title, Up wraps to the last item
    assert_eq!(m.item, Some(prev_selectable(menus()[0].items, 0)));
}

/// Regression: after descending into a third-level submenu, moving the
/// pointer to a *different* top item (via `highlight_item`) must still let
/// `right` open that item's submenu — a stale `subsub_open` used to block it.
#[test]
fn reanchoring_after_three_levels_reopens_submenu() {
    let (tools, gen_idx) = tools_and_generate();
    let mut m = Menu::default();
    m.open_index(tools);
    m.highlight_item(gen_idx);
    m.right(); // Generate submenu
    m.highlight_sub(0); // UUID row
    m.right(); // third level open
    assert!(m.subsub_open);
    // Move to another top item that has a submenu (find one after Generate).
    let other = menus()[tools]
        .items
        .iter()
        .position(|it| it.has_submenu() && it.label != "menu.item.tools.insert")
        .expect("another submenu item");
    m.highlight_item(other);
    m.right();
    assert!(m.sub_open, "the new item's submenu must open");
    assert!(!m.subsub_open, "no stale third level remains");
}

/// Opens Tools -> Insert and highlights its UUID row, one level short of the
/// third level.
fn at_uuid_row() -> Menu {
    let (tools, gen_idx) = tools_and_generate();
    let mut m = Menu::default();
    m.open_index(tools);
    m.highlight_item(gen_idx);
    m.right();
    m.highlight_sub(0);
    m
}

/// `enter` on a submenu parent opens the next level without choosing an
/// action and with nothing highlighted; `selected_action` is `None` on parents.
#[test]
fn enter_on_parents_opens_each_level_with_no_action() {
    let (tools, gen_idx) = tools_and_generate();
    let mut m = Menu::default();
    assert_eq!(m.enter(), None, "closed menu has nothing to enter");
    assert_eq!(m.selected_action(), None);
    m.open_index(tools);
    assert_eq!(m.enter(), None, "nothing highlighted");
    m.highlight_item(gen_idx);
    assert_eq!(
        m.selected_action(),
        None,
        "a submenu parent is not an action"
    );
    assert_eq!(m.enter(), None);
    assert!(m.submenu_open() && m.sub.is_none());
    m.highlight_sub(0);
    assert_eq!(m.selected_action(), None);
    assert_eq!(m.enter(), None);
    assert!(m.subsubmenu_open() && m.subsub.is_none());
    assert_eq!(m.selected_action(), None, "nothing highlighted at level 3");
    assert_eq!(m.enter(), None);
    m.subsub = Some(3);
    assert_eq!(m.selected_action(), Some("tools.insert.uuid.v4"));
    assert_eq!(m.enter(), Some("tools.insert.uuid.v4"));
}

/// Up/Down inside the third level wrap around the UUID list, and `right`
/// at the deepest level is a no-op.
#[test]
fn third_level_up_down_wrap_and_right_is_noop() {
    let mut m = at_uuid_row();
    m.right();
    assert_eq!(m.subsub, Some(0));
    m.up();
    assert_eq!(m.subsub, Some(7), "up from the first wraps to v8");
    m.down();
    assert_eq!(m.subsub, Some(0), "down from the last wraps to v1");
    m.right();
    assert!(
        m.subsub_open && m.subsub == Some(0),
        "right does nothing here"
    );
    m.subsub = None;
    m.down();
    assert_eq!(
        m.subsub,
        Some(0),
        "down with nothing highlighted picks the first"
    );
    assert_eq!(m.subsubmenu_items().map(<[Item]>::len), Some(8));
    assert_eq!(
        m.submenu_items().map(<[Item]>::len),
        Some(TOOLS_INSERT.len())
    );
}

/// Second-level Up/Down, with and without a highlighted row, and `right`
/// on a leaf row of the second level leaves the menu where it is.
#[test]
fn second_level_up_down_from_nothing() {
    let (tools, gen_idx) = tools_and_generate();
    let mut m = Menu::default();
    m.open_index(tools);
    m.highlight_item(gen_idx);
    m.right();
    let sub = m.submenu_items().expect("submenu");
    m.sub = None;
    m.down();
    assert_eq!(m.sub, Some(first_selectable(sub)));
    m.sub = None;
    m.up();
    assert_eq!(m.sub, Some(prev_selectable(sub, 0)));
    // A submenu row without its own third-level submenu: `right` leaves the state alone.
    let found_leaf = menus().iter().enumerate().find_map(|(mi, menu)| {
        menu.items.iter().enumerate().find_map(|(ii, it)| {
            let sub_items = it.submenu?;
            let leaf_idx = sub_items
                .iter()
                .position(|s| !s.has_submenu() && !s.is_separator())?;
            Some((mi, ii, leaf_idx))
        })
    });
    let (mi, ii, leaf_idx) = found_leaf.expect("at least one submenu has a leaf item");
    m.open_index(mi);
    m.highlight_item(ii);
    m.right();
    m.highlight_sub(leaf_idx);
    m.right();
    assert!(!m.subsub_open);

    // Defensive no-op paths when sub_open/subsub_open are set without a backing submenu.
    m.sub_open = true;
    m.item = None;
    m.subsub_open = false;
    m.up();
    m.down();
    m.type_ahead('a');
    m.subsub_open = true;
    m.sub = None;
    m.up();
    m.down();
    m.type_ahead('a');
}

/// Type-ahead steps through rows by first letter at every depth, wrapping,
/// and ignores letters nothing starts with.
#[test]
fn type_ahead_at_each_level() {
    let mut m = Menu::default();
    m.type_ahead('f');
    assert!(!m.is_open(), "closed menu ignores typing");
    m.open_index(0);
    let items = menus()[0].items;
    let first_letter = |it: &Item| it.label().chars().next().unwrap().to_ascii_lowercase();
    let want = items
        .iter()
        .position(|it| {
            !it.is_separator() && first_letter(it) == first_letter(&items[first_selectable(items)])
        })
        .unwrap();
    m.type_ahead(first_letter(&items[first_selectable(items)]));
    assert_eq!(m.item, Some(want));
    let before = m.item;
    m.type_ahead('\u{1}');
    assert_eq!(m.item, before, "no label starts with it");

    // Level 2: UUID row is first among Insert's rows; step by letter.
    let mut m = at_uuid_row();
    let sub = m.submenu_items().unwrap();
    let letter = first_letter(&sub[1]);
    m.sub = None;
    m.type_ahead(letter);
    let hit = m.sub.expect("a row matches");
    assert_eq!(first_letter(&sub[hit]), letter);
    m.type_ahead('\u{1}');
    assert_eq!(m.sub, Some(hit));

    // Level 3: numeric labels; typing a digit highlights it.
    m.sub = Some(0);
    m.right();
    let ss = m.subsubmenu_items().unwrap();
    let digit = ss[4].label().chars().next().unwrap();
    m.subsub = None;
    m.type_ahead(digit);
    let hit = m.subsub.expect("matches a label");
    assert_eq!(ss[hit].label().chars().next(), Some(digit));
    let keep = m.subsub;
    m.type_ahead('\u{1}');
    assert_eq!(m.subsub, keep);
}

/// `toggle` opens the first menu then closes; `close` resets every level
/// and `open_index` out of range is ignored.
#[test]
fn toggle_close_and_open_index_bounds() {
    let mut m = Menu::default();
    m.toggle();
    assert_eq!(m.open, Some(0));
    m.toggle();
    assert!(!m.is_open());
    m.open_index(usize::MAX);
    assert!(!m.is_open(), "out-of-range index is a no-op");
    let mut m = at_uuid_row();
    m.right();
    assert!(m.subsub_open);
    m.close();
    assert!(!m.is_open() && m.item.is_none() && m.sub.is_none() && m.subsub.is_none());
    assert!(!m.sub_open && !m.subsub_open);
    m.left();
    m.right();
    m.up();
    m.down();
    assert!(!m.is_open(), "navigation on a closed menu does nothing");
}

/// `left` / `right` at the top level wrap around the menu bar.
#[test]
fn left_right_wrap_around_the_bar() {
    let n = menus().len();
    let mut m = Menu::default();
    m.open_index(0);
    m.left();
    assert_eq!(m.open, Some(n - 1));
    m.right();
    assert_eq!(m.open, Some(0));
}

/// With AI hidden, the menu bar loses `ai.*` leaves and the AI menu while
/// every other menu survives; `Menu::defs` follows the flag.
#[test]
fn hiding_ai_removes_ai_actions_only() {
    fn any_ai(items: &[Item]) -> bool {
        items
            .iter()
            .any(|it| is_ai_action(it.action) || it.submenu.is_some_and(any_ai))
    }
    assert!(is_ai_action("ai.chat"));
    assert!(!is_ai_action("file.new"));
    let full = menus();
    let lean = menus_without_ai();
    assert!(
        full.iter().any(|m| any_ai(m.items)),
        "baseline has AI items"
    );
    assert!(lean.iter().all(|m| !any_ai(m.items)));
    assert!(lean.len() < full.len());
    assert!(lean.iter().any(|m| m.name == "menu.file"));
    let mut m = Menu::default();
    assert_eq!(m.defs().len(), full.len());
    m.ai_hidden = true;
    assert_eq!(m.defs().len(), lean.len());
}

/// Without any runtime theme list the View -> Theme submenu offers the
/// bundled Dark and Light; locale and time-zone submenus dispatch typed ids.
#[test]
fn runtime_submenus_dispatch_prefixed_actions() {
    let theme = theme_submenu();
    assert!(!theme.is_empty());
    assert!(theme.iter().all(|it| it.action.starts_with("view.theme:")));
    let locales = locale_submenu();
    assert_eq!(locales.len(), vix_locale_model::LOCALES.len());
    assert!(
        locales
            .iter()
            .all(|it| it.action.starts_with("view.locale:"))
    );
    let zones = time_zone_submenu();
    assert_eq!(zones.len(), vix_time_zone_model::ZONES.len());
    assert!(
        zones
            .iter()
            .all(|it| it.action.starts_with("view.time_zone:"))
    );
}

/// The ring helpers refuse empty rings.
#[test]
fn ring_helpers_handle_empty_and_wrap() {
    assert_eq!(wrap_next(0, 1, 0), None);
    assert_eq!(wrap_prev(0, 0), None);
    assert_eq!(wrap_prev(0, 3), Some(2));
    assert_eq!(wrap_next(2, 1, 3), Some(0));
    assert_eq!(sub_or(1, 2, 7), 7);
    assert_eq!(sub_or(5, 2, 7), 3);
    assert_eq!(first_selectable(&[]), 0);
    assert_eq!(label_starting(&[], 0, 'a'), None);
}

/// Index of the Edit menu and of its Find item (a submenu of leaves).
fn edit_and_find() -> (usize, usize) {
    let edit = menus()
        .iter()
        .position(|m| m.name == "menu.edit")
        .expect("edit menu");
    let find = menus()[edit]
        .items
        .iter()
        .position(|it| it.label == "menu.item.edit.find_menu")
        .expect("find item");
    (edit, find)
}

/// A runtime-built shared-help leaf behaves like a plain leaf except that
/// its help comes from the other label's `.help` key.
#[test]
fn leaf_shared_help_borrows_the_other_items_help() {
    let shared = Item::leaf_shared_help(
        "menu.item.__no_such_item__",
        "file.new",
        "Ctrl+N",
        "menu.item.file.new",
    );
    assert_eq!(shared.action, "file.new");
    assert_eq!(shared.shortcut, "Ctrl+N");
    assert!(!shared.has_submenu() && !shared.is_separator());
    let own = Item::leaf("menu.item.file.new", "file.new", "");
    assert!(own.help().is_some());
    assert_eq!(shared.help(), own.help());
    assert_eq!(
        Item::leaf("menu.item.__no_such_item__", "file.new", "").help(),
        None,
        "without the override the bogus label has no help"
    );
}

/// The selectable-index helpers step over separators in both directions.
#[test]
fn selectable_helpers_skip_separators() {
    let items = [Item::leaf("a", "a", ""), SEP, SEP, Item::leaf("b", "b", "")];
    assert_eq!(next_selectable(&items, 0), 3);
    assert_eq!(next_selectable(&items, 3), 0, "wraps forward");
    assert_eq!(prev_selectable(&items, 3), 0);
    assert_eq!(prev_selectable(&items, 0), 3, "wraps backward");
}

/// Filtering drops a separator left trailing (or leading) by removed leaves.
#[test]
fn filter_items_trims_edge_separators() {
    const SAMPLE: &[Item] = &[
        SEP,
        Item::leaf("a", "keep.a", ""),
        SEP,
        Item::leaf("x", "drop.x", ""),
    ];
    let out = filter_items(SAMPLE, |a| !a.starts_with("drop."));
    let actions: Vec<&str> = out.iter().map(|it| it.action).collect();
    assert_eq!(actions, vec!["keep.a"]);
}

/// Top-level Up/Down step between items, and a top-level leaf is both the
/// selected action and what `enter` returns.
#[test]
fn top_level_leaf_navigation_and_enter() {
    let file = menus()
        .iter()
        .position(|m| m.name == "menu.file")
        .expect("file menu");
    let items = menus()[file].items;
    let mut m = Menu::default();
    m.open_index(file);
    m.down();
    let first = first_selectable(items);
    assert_eq!(m.item, Some(first));
    m.down();
    let second = next_selectable(items, first);
    assert_eq!(m.item, Some(second));
    m.up();
    assert_eq!(
        m.item,
        Some(first),
        "up from the second item returns to the first"
    );
    m.highlight_item(first);
    let action = items[first].action;
    assert!(!items[first].has_submenu());
    assert_eq!(m.selected_action(), Some(action));
    assert_eq!(m.enter(), Some(action));
}

/// Edit -> Find: `right` on a leaf row of the open submenu is a no-op, and
/// that leaf is the selected action and what `enter` returns.
#[test]
fn second_level_leaf_right_noop_and_enter() {
    let (edit, find) = edit_and_find();
    let mut m = Menu::default();
    m.open_index(edit);
    m.highlight_item(find);
    m.right();
    let sub = m.submenu_items().expect("find submenu");
    let leaf = sub
        .iter()
        .position(|it| !it.has_submenu() && !it.is_separator())
        .expect("a leaf row");
    m.highlight_sub(leaf);
    m.down();
    assert_eq!(m.sub, Some(next_selectable(sub, leaf)));
    m.highlight_sub(leaf);
    m.right();
    assert!(m.submenu_open() && !m.subsubmenu_open());
    assert_eq!(m.sub, Some(leaf), "right on a leaf row keeps the highlight");
    let action = sub[leaf].action;
    assert_eq!(m.selected_action(), Some(action));
    assert_eq!(m.enter(), Some(action));
}

/// Type-ahead with a letter no row starts with leaves the highlight alone,
/// whether or not anything was highlighted.
#[test]
fn type_ahead_without_a_match_keeps_the_highlight() {
    let mut m = Menu::default();
    m.open_index(0);
    m.type_ahead('#');
    assert_eq!(m.item, None);
    m.down();
    let before = m.item;
    m.type_ahead('#');
    assert_eq!(m.item, before);
}

/// View → Accessibility holds the accessibility settings: a check item
/// for screen-reader mode, a radio set for the terminal cursor, and the
/// High Contrast theme as a plain command (`spec/accessibility`).
#[test]
fn view_accessibility_has_check_and_radio_items() {
    let view = menus().iter().find(|m| m.name == "menu.view").unwrap();
    let a11y = view
        .items
        .iter()
        .find(|it| it.label == "menu.item.view.accessibility")
        .and_then(|it| it.submenu)
        .expect("View → Accessibility");
    let screen_reader = a11y
        .iter()
        .find(|it| it.action == "view.screen_reader_toggle")
        .unwrap();
    assert_eq!(screen_reader.mark(), Some(Mark::Check));
    let cursor = a11y
        .iter()
        .find(|it| it.label == "menu.item.view.terminal_cursor")
        .and_then(|it| it.submenu)
        .expect("Terminal Cursor ▸");
    let actions: Vec<_> = cursor.iter().map(|it| it.action).collect();
    assert_eq!(
        actions,
        [
            "view.terminal_cursor_follow",
            "view.terminal_cursor_steady",
            "view.terminal_cursor_hidden"
        ]
    );
    assert!(cursor.iter().all(|it| it.mark() == Some(Mark::Radio)));
    let hc = a11y
        .iter()
        .find(|it| it.action == "view.theme_high_contrast")
        .unwrap();
    assert_eq!(hc.mark(), None);
    assert!(
        a11y.iter()
            .chain(cursor)
            .all(|it| it.is_separator() || it.help().is_some())
    );
    assert_eq!(SEP.mark(), None);
}
