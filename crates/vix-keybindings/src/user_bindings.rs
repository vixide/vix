//! Persisted user key binding overrides: `keybindings.toml`, one
//! `[[binding]]` table per rebound key. Mirrors `crates/vix-macros`'
//! `macros.toml` pattern exactly — plain `toml` + `std::fs`, not
//! `confy::load`/`.save()` (that's for `Settings` itself; `confy` is used
//! only to *locate* the config directory, via
//! `vix_settings::Settings::keybindings_path`).
//!
//! ```toml
//! [[binding]]
//! key_token = "C-S-k"
//! action_id = "edit.duplicate_line"
//! ```
//!
//! T104h scope: the file format and load/save round trip
//! (`load`/`upsert`/`remove`). Checking a loaded override against a live
//! `KeyEvent`, conflict detection against other overrides, and reporting
//! a shadowed built-in live in [`crate::overrides`] (T104i) — this module
//! doesn't reference [`crate::lookup`] at all. `remove` was added in
//! T204 for the keybinding editor's "Reset to default".

use std::path::Path;

use serde::{Deserialize, Serialize};

/// One persisted key binding override: `key_token` (`vix-macros` grammar)
/// rebound to `action_id`. Always the top-level (`""`) context — neither
/// this format nor `vix-script`'s `bind_key` has any notion of a chord.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct UserBinding {
    /// The key token being rebound, in `vix-macros`' grammar.
    pub key_token: String,
    /// The `App::run_action`-dispatchable id this key should run instead.
    pub action_id: String,
}

/// The `keybindings.toml` schema: a list of `[[binding]]` tables.
#[derive(Debug, Default, Deserialize, Serialize)]
struct KeyBindingsFile {
    #[serde(default, rename = "binding")]
    bindings: Vec<UserBinding>,
}

/// Load all saved key binding overrides from `path` (empty when missing
/// or unparseable; [`upsert`] and [`remove`] do not rewrite an unparseable
/// file).
#[must_use]
pub fn load(path: &Path) -> Vec<UserBinding> {
    read(path).unwrap_or_default()
}

/// The overrides in `path`: empty when there is no such file, an error when
/// it cannot be read or parsed.
fn read(path: &Path) -> std::io::Result<Vec<UserBinding>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    toml::from_str::<KeyBindingsFile>(&text)
        .map(|f| f.bindings)
        .map_err(|e| {
            let text = format!("{}: {e}", path.display());
            std::io::Error::new(std::io::ErrorKind::InvalidData, text)
        })
}

/// Insert or replace `binding` (by `key_token`) in `path`, creating the
/// file if needed.
///
/// # Errors
/// Returns an error if the file cannot be written or serialized, or if it
/// exists and cannot be read or parsed; it is then left as it is (T1095).
pub fn upsert(path: &Path, binding: UserBinding) -> std::io::Result<()> {
    let mut bindings = read(path)?;
    if let Some(existing) = bindings
        .iter_mut()
        .find(|b| b.key_token == binding.key_token)
    {
        *existing = binding;
    } else {
        bindings.push(binding);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let body = toml::to_string(&KeyBindingsFile { bindings })
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(path, body)
}

/// Remove the override for `key_token` from `path`, if any (added for the
/// T204 keybinding editor's "Reset to default"). A missing file, or a
/// token with no override, is not an error — both leave nothing to
/// remove.
///
/// # Errors
/// Returns an error if the file exists but cannot be read, parsed, written
/// or serialized.
pub fn remove(path: &Path, key_token: &str) -> std::io::Result<()> {
    let mut bindings = read(path)?;
    let before = bindings.len();
    bindings.retain(|b| b.key_token != key_token);
    if bindings.len() == before {
        return Ok(());
    }
    let body = toml::to_string(&KeyBindingsFile { bindings })
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(path, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T1095: a typing error in a hand-edited file must not cost its bindings.
    #[test]
    fn a_file_that_does_not_parse_is_left_alone() {
        let name = format!("vix-keybindings-bad-{}.toml", std::process::id());
        let path = std::env::temp_dir().join(name);
        let broken = "[[binding]]\nkey_token = \"C-k\naction_id = \"file.save\"\n";
        std::fs::write(&path, broken).unwrap();
        let binding = UserBinding {
            key_token: "F5".into(),
            action_id: "file.open".into(),
        };
        let e = upsert(&path, binding).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidData);
        assert!(e.to_string().contains("vix-keybindings-bad"), "{e}");
        assert!(remove(&path, "C-k").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        assert_eq!(load(&path), []);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn load_of_a_missing_file_is_empty() {
        let path = std::env::temp_dir().join(format!(
            "vix-keybindings-missing-{}.toml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        assert_eq!(load(&path), []);
    }

    #[test]
    fn upsert_writes_and_replaces_by_key_token() {
        let path =
            std::env::temp_dir().join(format!("vix-keybindings-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&path);
        upsert(
            &path,
            UserBinding {
                key_token: "C-S-k".into(),
                action_id: "edit.duplicate_line".into(),
            },
        )
        .unwrap();
        upsert(
            &path,
            UserBinding {
                key_token: "C-j".into(),
                action_id: "edit.join_lines".into(),
            },
        )
        .unwrap();
        // Re-saving "C-S-k" replaces rather than duplicates.
        upsert(
            &path,
            UserBinding {
                key_token: "C-S-k".into(),
                action_id: "edit.select_line".into(),
            },
        )
        .unwrap();
        let bindings = load(&path);
        assert_eq!(bindings.len(), 2);
        let b = bindings.iter().find(|b| b.key_token == "C-S-k").unwrap();
        assert_eq!(b.action_id, "edit.select_line");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn remove_deletes_only_the_matching_token() {
        let path =
            std::env::temp_dir().join(format!("vix-keybindings-rm-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&path);
        upsert(
            &path,
            UserBinding {
                key_token: "C-S-k".into(),
                action_id: "edit.duplicate_line".into(),
            },
        )
        .unwrap();
        upsert(
            &path,
            UserBinding {
                key_token: "C-j".into(),
                action_id: "edit.join_lines".into(),
            },
        )
        .unwrap();
        remove(&path, "C-S-k").unwrap();
        let bindings = load(&path);
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].key_token, "C-j");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn remove_of_a_missing_file_or_unknown_token_is_a_no_op() {
        let path = std::env::temp_dir().join(format!(
            "vix-keybindings-rm-missing-{}.toml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        assert!(remove(&path, "C-S-k").is_ok());
        assert!(!path.exists());
    }

    #[test]
    fn load_ignores_unparseable_content() {
        let path = std::env::temp_dir().join(format!(
            "vix-keybindings-garbage-{}.toml",
            std::process::id()
        ));
        std::fs::write(&path, "not valid toml {{{").unwrap();
        assert_eq!(load(&path), []);
        std::fs::remove_file(&path).ok();
    }
}
