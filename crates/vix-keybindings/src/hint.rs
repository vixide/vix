//! Naming an action's key in the active keymap, for hints in the UI (T994):
//! text names an action and asks for its key here, instead of spelling a key
//! that another keymap binds to something else.

use crate::{SHARED, TABLES};

/// The key token `keymap_id` binds to `action_id` at the top level (its own
/// table first, then the [`SHARED`] bindings every keymap has), or `None`
/// when no single key runs it there (a chord, a mode, or the menus only).
///
/// # Examples
/// ```
/// use vix_keybindings::key_for;
/// assert_eq!(key_for("emacs", "tools.palette"), Some("A-x"));
/// assert_eq!(key_for("vscode-macos", "tools.palette"), Some("C-S-p"));
/// assert_eq!(key_for("vi", "help.shortcuts"), Some("F1"));
/// ```
#[must_use]
pub fn key_for(keymap_id: &str, action_id: &str) -> Option<&'static str> {
    TABLES
        .iter()
        .find(|t| t.keymap_id == keymap_id)
        .and_then(|t| t.contexts.iter().find(|c| c.name.is_empty()))
        .and_then(|c| c.bindings.iter().find(|b| b.action_id == action_id))
        .or_else(|| SHARED.iter().find(|b| b.action_id == action_id))
        .map(|b| b.key_token)
}

/// The key `keymap_id` binds to `action_id`, as a person reads it: the
/// keymap's own top-level key, else a key every keymap shares, else a
/// chord or leader sequence (`Ctrl+X Ctrl+F` in Emacs, `Space f` in
/// Helix). Spacemacs's top level is its `SPC` leader, so its sequences are
/// named with the leader (`SPC f f`, `SPC SPC`). `None` when the keymap
/// binds no key to the action (it is reached from the menus or the palette).
///
/// # Examples
/// ```
/// use vix_keybindings::key_hint;
/// assert_eq!(key_hint("apple", "file.open").as_deref(), Some("Ctrl+O"));
/// assert_eq!(key_hint("emacs", "file.open").as_deref(), Some("Ctrl+X Ctrl+F"));
/// assert_eq!(key_hint("spacemacs", "file.open").as_deref(), Some("SPC f f"));
/// assert_eq!(key_hint("vi", "file.save"), None);
/// ```
#[must_use]
pub fn key_hint(keymap_id: &str, action_id: &str) -> Option<String> {
    let table = TABLES.iter().find(|t| t.keymap_id == keymap_id);
    let contexts = table.map_or(&[][..], |t| t.contexts);
    let top = contexts
        .iter()
        .find(|c| c.name.is_empty())
        .and_then(|c| c.bindings.iter().find(|b| b.action_id == action_id));
    if let Some(binding) = top {
        return Some(if keymap_id == SPACEMACS {
            leader_label(binding.key_token)
        } else {
            key_label(binding.key_token)
        });
    }
    if let Some(binding) = SHARED.iter().find(|b| b.action_id == action_id) {
        return Some(key_label(binding.key_token));
    }
    contexts
        .iter()
        .filter(|c| !c.name.is_empty())
        .find_map(|c| {
            let binding = c.bindings.iter().find(|b| b.action_id == action_id)?;
            let prefix: Vec<String> = c.name.split(' ').map(key_label).collect();
            Some(format!(
                "{} {}",
                prefix.join(" "),
                key_label(binding.key_token)
            ))
        })
}

/// The keymap whose top-level table is a leader's sequences, not keys.
const SPACEMACS: &str = "spacemacs";

/// A Spacemacs leader sequence as typed: `SPC`, then each key (`ff` is
/// `SPC f f`, `" "` is `SPC SPC`).
fn leader_label(sequence: &str) -> String {
    let keys: Vec<String> = sequence
        .chars()
        .map(|c| {
            if c == ' ' {
                "SPC".to_string()
            } else {
                c.to_string()
            }
        })
        .collect();
    format!("SPC {}", keys.join(" "))
}

/// A key token as a person reads it: `C-S-p` is `Ctrl+Shift+P`, `A-x` is
/// `Alt+X`, `F1` stays `F1`, `" "` is `Space`. A typed sequence (`gd`) or a
/// lone symbol (`?`) is shown as it is.
///
/// # Examples
/// ```
/// use vix_keybindings::key_label;
/// assert_eq!(key_label("C-S-p"), "Ctrl+Shift+P");
/// assert_eq!(key_label("A-x"), "Alt+X");
/// assert_eq!(key_label("?"), "?");
/// ```
#[must_use]
pub fn key_label(token: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = token;
    loop {
        let modifier = [
            ("C-", "Ctrl"),
            ("A-", "Alt"),
            ("S-", "Shift"),
            ("M-", "Meta"),
            ("s-", "Cmd"),
        ]
        .into_iter()
        .find(|(prefix, _)| rest.len() > prefix.len() && rest.starts_with(prefix));
        let Some((prefix, name)) = modifier else {
            break;
        };
        parts.push(name);
        rest = rest.strip_prefix(prefix).unwrap_or(rest);
    }
    let key = match rest {
        " " => "Space".to_string(),
        k if !parts.is_empty() && k.chars().count() == 1 => k.to_uppercase(),
        k => k.to_string(),
    };
    if parts.is_empty() {
        key
    } else {
        format!("{}+{key}", parts.join("+"))
    }
}

#[cfg(test)]
mod tests {
    use super::{key_for, key_hint, key_label};

    #[test]
    fn labels_read_as_people_say_them() {
        assert_eq!(key_label("C-p"), "Ctrl+P");
        assert_eq!(key_label("C-S-p"), "Ctrl+Shift+P");
        assert_eq!(key_label("A-Down"), "Alt+Down");
        assert_eq!(key_label("S-F5"), "Shift+F5");
        assert_eq!(key_label("C-]"), "Ctrl+]");
        assert_eq!(key_label(" "), "Space");
        assert_eq!(key_label("gd"), "gd");
        assert_eq!(key_label("-"), "-", "a lone dash is a key, not a modifier");
        assert_eq!(key_label("C--"), "Ctrl+-");
    }

    /// T994: the palette has a different key per keymap, help is shared, and
    /// an action with no key at the top level has none here.
    #[test]
    fn the_key_comes_from_the_active_keymap() {
        assert_eq!(key_for("vscode-macos", "tools.palette"), Some("C-S-p"));
        assert_eq!(key_for("emacs", "tools.palette"), Some("A-x"));
        assert_eq!(key_for("ttt", "tools.palette"), Some("C-p"));
        for keymap in ["vi", "emacs", "helix", "vscode-macos"] {
            assert_eq!(key_for(keymap, "help.shortcuts"), Some("F1"), "{keymap}");
        }
        assert_eq!(key_for("vscode-macos", "no.such.action"), None);
        assert_eq!(key_for("no-such-keymap", "help.shortcuts"), Some("F1"));
    }

    /// T994: a hint names top-level keys, shared keys, chords and leader
    /// sequences, and nothing for an action the keymap leaves unbound.
    #[test]
    fn hints_name_keys_chords_and_leader_sequences() {
        let hint = |keymap, action| key_hint(keymap, action);
        assert_eq!(hint("apple", "file.save").as_deref(), Some("Ctrl+S"));
        assert_eq!(hint("vi", "help.shortcuts").as_deref(), Some("F1"));
        assert_eq!(hint("emacs", "file.save").as_deref(), Some("Ctrl+X Ctrl+S"));
        assert_eq!(hint("emacs", "file.close").as_deref(), Some("Ctrl+X k"));
        assert_eq!(hint("helix", "file.open").as_deref(), Some("Space f"));
        assert_eq!(
            hint("spacemacs", "tools.palette").as_deref(),
            Some("SPC SPC")
        );
        assert_eq!(hint("spacemacs", "file.save").as_deref(), Some("SPC f s"));
        assert_eq!(hint("vi", "file.open"), None);
        assert_eq!(hint("apple", "no.such.action"), None);
    }
}
