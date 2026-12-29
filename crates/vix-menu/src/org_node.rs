//! Org → Node submenu items (org-node operations, T1105).

use crate::{Item, SEP};

/// Org-node commands (fast, ID-based nodes — files *or* subtrees), grouped under
/// Org → Node. Find / Insert Link / Random reuse the shared node infrastructure;
/// the rest are org-node's distinctive operations.
pub(crate) const ORG_NODE: &[Item] = &[
    Item::leaf_shared_help(
        "menu.item.org.node.find",
        "roam.node_find",
        "",
        "menu.item.org.roam.node_find",
    ),
    Item::leaf_shared_help(
        "menu.item.org.node.insert_link",
        "roam.node_insert",
        "",
        "menu.item.org.roam.node_insert",
    ),
    Item::leaf("menu.item.org.node.link_complete", "roam.link_complete", ""),
    Item::leaf(
        "menu.item.org.node.insert_transclusion",
        "node.insert_transclusion",
        "",
    ),
    Item::leaf_shared_help(
        "menu.item.org.node.random",
        "roam.node_random",
        "",
        "menu.item.org.roam.node_random",
    ),
    SEP,
    Item::leaf("menu.item.org.node.nodeify", "node.nodeify", ""),
    Item::leaf(
        "menu.item.org.node.extract_subtree",
        "node.extract_subtree",
        "",
    ),
    SEP,
    Item::leaf_shared_help(
        "menu.item.org.node.backlinks",
        "roam.backlinks",
        "",
        "menu.item.org.roam.backlinks",
    ),
    Item::leaf("menu.item.org.node.dead_links", "node.dead_links", ""),
    Item::leaf("menu.item.org.node.fix_links", "node.fix_links", ""),
    SEP,
    Item::leaf(
        "menu.item.org.node.rename_by_title",
        "node.rename_by_title",
        "",
    ),
    Item::leaf("menu.item.org.node.reset", "node.reset", ""),
];
