//! The `IntelliJ` keymaps' dispatch (macOS and Windows).

use vix_input::{KeyCode, KeyEvent};

use crate::app::App;

impl App {
    /// `IntelliJ` IDEA keymap dispatch (`Ctrl` stands in for `Cmd` on
    /// macOS), looked up in `vix-keybindings`' `"intellij-macos"`/
    /// `"intellij-windows"` tables (T104d — two genuinely different
    /// tables this time, unlike VS Code's shared one; see
    /// `crates/vix-keybindings/src/intellij.rs`). Editing chords (undo/
    /// cut/copy/paste/select-all) fall through to the editor widget.
    /// Returns true if consumed.
    pub(super) fn intellij_key(&mut self, key: KeyEvent, win: bool) -> bool {
        // `Ctrl+Alt+L`/`Ctrl+Alt+O` are a single keystroke's modifier
        // combination, not a chord prefix, so `encode_alt: true` folds
        // them into this same lookup rather than a separate context.
        let Some(token) = Self::ctrl_token(&key, true).or_else(|| Self::intellij_alt_token(&key))
        else {
            return false;
        };
        let keymap_id = if win {
            "intellij-windows"
        } else {
            "intellij-macos"
        };
        if let Some(action) = vix_keybindings::lookup(keymap_id, "", &token) {
            self.run_action(action);
            return true;
        }
        false
    }

    /// The token of `Alt` with `Enter`, `Insert` or a digit (T944). `Alt` with
    /// a letter stays a menu mnemonic, and with an arrow one of the keys every
    /// keymap shares.
    fn intellij_alt_token(key: &KeyEvent) -> Option<String> {
        let plain_alt = Self::alt(key) && !Self::ctrl(key) && !Self::shift(key);
        let ours = match key.code {
            KeyCode::Enter | KeyCode::Insert => true,
            KeyCode::Char(c) => c.is_ascii_digit(),
            _ => false,
        };
        (plain_alt && ours).then(|| crate::macros::encode_key(*key))
    }
}

#[cfg(test)]
mod tests {
    use crate::app::cov4::{app_at, temp};
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};

    const CTRL: KeyModifiers = KeyModifiers::CONTROL;
    const ALT: KeyModifiers = KeyModifiers::ALT;
    const SHIFT: KeyModifiers = KeyModifiers::SHIFT;

    /// The keys T944 added reach the table: a key in it that no token function
    /// builds would do nothing.
    #[test]
    fn every_kind_of_added_key_runs_its_action() {
        let dir = temp("intellij-keys");
        std::fs::write(dir.join("a.txt"), "one\n  two\nthree\n").unwrap();
        for id in ["intellij-macos", "intellij-windows"] {
            let mut app = app_at(&dir);
            app.settings.keymap = id.to_string();
            app.open_path(&dir.join("a.txt"), false);
            let mut press = |code, mods| {
                app.on_key(KeyEvent::new(code, mods));
                (
                    app.status.clone(),
                    app.editor.active_tab().unwrap().text(),
                    app.focus,
                )
            };
            // Ctrl+Shift with a letter: Join Lines.
            let joined = press(KeyCode::Char('J'), CTRL | SHIFT).1;
            assert!(joined.starts_with("one two\n"), "{id}: {joined}");
            // Alt+Enter asks for code actions rather than typing a new line.
            assert_eq!(press(KeyCode::Enter, ALT).1, joined, "{id}");
            // Ctrl+K is the editor's own Delete Line, in both.
            let deleted = press(KeyCode::Char('k'), CTRL).1;
            assert_eq!(joined.split_once('\n').unwrap().1, deleted, "{id}");
            // Alt+1 goes to the project files, in the Windows keymap only.
            let focus = press(KeyCode::Char('1'), ALT).2;
            assert_eq!(
                focus == crate::app::Focus::Explorer,
                id == "intellij-windows",
                "{id}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn alt_with_other_keys_is_left_to_the_menus_and_the_shared_keys() {
        let token = |code, mods| super::App::intellij_alt_token(&KeyEvent::new(code, mods));
        assert_eq!(token(KeyCode::Enter, ALT).as_deref(), Some("A-Enter"));
        assert_eq!(token(KeyCode::Insert, ALT).as_deref(), Some("A-Insert"));
        assert_eq!(token(KeyCode::Char('1'), ALT).as_deref(), Some("A-1"));
        assert_eq!(token(KeyCode::Char('f'), ALT), None);
        assert_eq!(token(KeyCode::Up, ALT), None);
        assert_eq!(token(KeyCode::Enter, ALT | SHIFT), None);
        assert_eq!(token(KeyCode::Enter, KeyModifiers::NONE), None);
    }
}
