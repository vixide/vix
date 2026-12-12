//! T994: user-facing text names actions, not keys. A key spelled in a
//! catalog string (`Ctrl+O`, `Alt+Enter`, `C-c`, `^S`) is right in one
//! keymap and wrong in the others, so a hint gets the active keymap's key
//! from `vix_keybindings::key_for` and passes it as a placeholder instead.
//!
//! This test reads every English catalog string and fails on one that spells
//! a modified key, unless the string is listed below: [`ALLOWED`] for text
//! that is right in every keymap, [`NOT_YET`] for the strings T994 has still
//! to convert, a list that may only shrink (a listed key that no longer spells
//! a key fails too, so the list is trimmed as they are fixed).

use std::collections::BTreeSet;

use regex::Regex;

use crate::i18n_keys::catalog_entries;

/// Strings that spell a key and are right to, with the reason.
const ALLOWED: &[(&str, &str)] = &[
    (
        "prompt.rebind_key",
        "shows the key syntax to type (\"e.g. C-S-k\"), not a key to press",
    ),
    (
        "status.emacs_universal",
        "shown only in the Emacs keymap, after C-u itself was typed",
    ),
    (
        "msg.db_ai_ready",
        "the DB workbench (vix-db `key_workbench`) reads this key itself, before any keymap sees it",
    ),
    (
        "msg.db_running",
        "the DB workbench (vix-db `execute`, busy keys) reads this key itself, before any keymap sees it",
    ),
    (
        "prompt.org_capture_review",
        "the prompt (`App::prompt_key`, Alt+Enter) reads this key itself, before any keymap sees it",
    ),
    (
        "prompt.org_close_note",
        "the prompt (`App::prompt_key`, Alt+Enter) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.agent_conversation_hint",
        "the agent conversation (`App::native_agent_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.agent_decision",
        "the agent conversation (`App::native_agent_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.agent_handoff_preview",
        "the agent conversation (`App::native_agent_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.agent_queue_active",
        "the agent conversation (`App::native_agent_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.agent_queue_keys",
        "the agent queue list (`native_agents/queue.rs`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.agent_queue_paused",
        "the agent conversation (`App::native_agent_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.ai_panel_hint",
        "the AI panel (`App::ai_panel_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.column_view_hint",
        "Column View (vix-column-view `handle_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.commit_hint",
        "the commit prompt (`App::prompt_key`, Alt+Enter) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.db_hint",
        "the DB workbench (vix-db `key_workbench`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.db_query_running",
        "the DB workbench (vix-db `execute`, busy keys) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.db_results_empty",
        "the DB workbench (vix-db `key_workbench`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.db_saved_empty",
        "the DB workbench (vix-db `workbench_ctrl_chord`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.edit_bytes_hint",
        "the byte editor (vix-edit-bytes `handle_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.edit_outline_hint",
        "the outline editor (vix-edit-outline `handle_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.edit_sql_hint",
        "the SQL editor (vix-edit-sql `handle_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.edit_table_hint",
        "the table editor (vix-edit-table `handle_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.edit_value_hint",
        "the value editor (vix-edit-value `handle_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.file_browser_hint",
        "the file browser (`file_browser_input::command_for`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.git_graph_hint",
        "the Git graph (`App::git_graph_browse_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.git_rebase_hint",
        "the rebase overlay (`App::git_rebase_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.notebook_hint",
        "the notebook (`App::notebook_key`) reads this key itself, before any keymap sees it",
    ),
    (
        "menu.item.cowork.terminal.help",
        "the shared terminal (`App::cowork_terminal_key`, Ctrl+]) reads this key itself, before any keymap sees it",
    ),
    (
        "menu.item.lsp.open_link.help",
        "Ctrl/Cmd+click is a mouse gesture the editor reads itself (`open_link_at_mouse`); no keymap binds clicks",
    ),
    (
        "status.cowork_terminal_can_type",
        "the shared terminal (`App::cowork_terminal_key`, Ctrl+]) reads this key itself, before any keymap sees it",
    ),
    (
        "status.cowork_terminal_read_only",
        "the shared terminal (`App::cowork_terminal_key`, Ctrl+]) reads this key itself, before any keymap sees it",
    ),
    (
        "status.hierarchy_n",
        "the hierarchy list in workspace search (`app/hierarchy.rs`, Alt+D) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.cowork_terminal_input",
        "the shared terminal (`App::cowork_terminal_key`, Ctrl+]) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.cowork_terminal_read_only",
        "the shared terminal (`App::cowork_terminal_key`, Ctrl+]) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.terminal",
        "the terminal (`App::terminal_key`, Ctrl+]) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.terminal_scrolled",
        "the terminal (`App::terminal_key`, Shift+End) reads this key itself, before any keymap sees it",
    ),
    (
        "ui.theme_editor_hint",
        "the theme editor (`App::theme_editor_key`) reads this key itself, before any keymap sees it",
    ),
];

/// Strings that still spell a key a keymap may bind to something else (T994,
/// `tasks.md`): convert each to a placeholder filled from the active keymap,
/// or move it to [`ALLOWED`] with the reason the key is the same in every
/// keymap (an overlay that reads the key itself), and delete it here.
const NOT_YET: &[&str] = &[
    "welcome.body",
];

/// A modified key as UI text writes one: `Ctrl+X`/`Alt+X`/`Shift+X`/
/// `Cmd+X` (and `Ctrl X`), Emacs `C-x`/`M-x`, and caret `^S`.
fn key_pattern() -> Regex {
    Regex::new(
        r#"(?x)
        (Ctrl|Alt|Shift|Cmd|Option|Meta)\s?\+
        | (^|[\s("'“])Ctrl\ [A-Z0-9\]\[\\/.,;`]
        | (^|[\s("'“])(C|M|S-M|C-M)-\S
        | (^|[\s("'“])\^[A-Z\]]
        "#,
    )
    .expect("the key pattern compiles")
}

/// The English text of every catalog entry that spells a modified key.
fn spelled_keys() -> BTreeSet<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tui/ has a parent")
        .to_path_buf();
    let pattern = key_pattern();
    catalog_entries(&root)
        .into_iter()
        .filter(|(_, locales)| {
            locales
                .get("en")
                .and_then(serde_norway::Value::as_str)
                .is_some_and(|en| pattern.is_match(en))
        })
        .map(|(key, _)| key)
        .collect()
}

#[test]
fn catalog_strings_name_actions_not_keys() {
    let found = spelled_keys();
    let listed: BTreeSet<String> = ALLOWED
        .iter()
        .map(|(key, _)| *key)
        .chain(NOT_YET.iter().copied())
        .map(str::to_string)
        .collect();
    let new: Vec<_> = found.difference(&listed).collect();
    assert!(
        new.is_empty(),
        "these catalog strings spell a key, which another keymap binds to \
         something else; pass the active keymap's key as a placeholder \
         (vix_keybindings::key_for + key_label, T994) or, when the key is the \
         same in every keymap, add it to ALLOWED with the reason: {new:?}"
    );
    let stale: Vec<_> = listed.difference(&found).collect();
    assert!(
        stale.is_empty(),
        "these listed strings no longer spell a key (or are gone); delete \
         them from ALLOWED/NOT_YET in tui/tests/key_hints.rs: {stale:?}"
    );
}

/// The pattern catches each way a key is written, and leaves ranges,
/// placeholders and plain function keys alone.
#[test]
fn the_pattern_finds_keys_and_only_keys() {
    let pattern = key_pattern();
    for planted in [
        "Press Ctrl+O to optimize",
        "Alt+Enter = newline",
        "Ctrl P find any file",
        "run C-c C-c again",
        "M-x to run a command",
        "^S save",
        "Shift+End to follow",
    ] {
        assert!(pattern.is_match(planted), "{planted:?} spells a key");
    }
    for clean in [
        "Press %{palette} for the command palette",
        "A-Z sorts by name",
        "Pages 1-9",
        "F5 run",
        "The control key",
        "x^2 grows",
    ] {
        assert!(!pattern.is_match(clean), "{clean:?} spells no key");
    }
}
