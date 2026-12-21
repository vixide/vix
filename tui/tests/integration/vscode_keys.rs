//! VS Code keys the editor handles itself, so no keymap table lists them
//! and `keymap_upstream` cannot see them: each is proven here under both
//! VS Code keymaps (rows of `spec/vscode-migration`).
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;

#[test]
fn alt_up_and_alt_down_move_the_line_in_both_vs_code_keymaps() {
    for keymap in ["vscode-macos", "vscode-windows"] {
        let mut app = app_at(Path::new("."));
        app.settings.keymap = keymap.to_string();
        type_str(&mut app, "aaa\nbbb\nccc"); // cursor on line 2
        app.on_key(alt(KeyCode::Up));
        assert_eq!(
            app.editor.active_tab().unwrap().lines(),
            vec!["aaa", "ccc", "bbb"],
            "{keymap}: Alt+Up"
        );
        app.on_key(alt(KeyCode::Up));
        assert_eq!(
            app.editor.active_tab().unwrap().lines(),
            vec!["ccc", "aaa", "bbb"],
            "{keymap}: again"
        );
        app.on_key(alt(KeyCode::Down));
        assert_eq!(
            app.editor.active_tab().unwrap().lines(),
            vec!["aaa", "ccc", "bbb"],
            "{keymap}: Alt+Down"
        );
    }
}
