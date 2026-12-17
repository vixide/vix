//! Where an action sits in the menu bar, for text that names it (T994).

use crate::{Item, menus};

/// Where `action` sits in the menu bar, as a person follows it: the menu
/// and item labels in the active locale joined by ` → `, without a trailing
/// ellipsis (`File → Open`), or `None` when no menu item runs it. A hint
/// names this path when the active keymap binds no key to the action (T994).
///
/// # Examples
/// ```
/// assert_eq!(vix_menu::menu_path("file.open").as_deref(), Some("File → Open"));
/// assert_eq!(vix_menu::menu_path("no.such.action"), None);
/// ```
#[must_use]
pub fn menu_path(action: &str) -> Option<String> {
    fn find(items: &[Item], action: &str, path: &mut Vec<String>) -> bool {
        for item in items {
            if let Some(sub) = item.submenu {
                path.push(item.label());
                if find(sub, action, path) {
                    return true;
                }
                path.pop();
            } else if item.action == action {
                path.push(item.label().trim_end_matches('…').to_string());
                return true;
            }
        }
        false
    }
    menus().iter().find_map(|menu| {
        let mut path = vec![menu.title()];
        find(menu.items, action, &mut path).then(|| path.join(" → "))
    })
}
