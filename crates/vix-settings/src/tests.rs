use super::{
    AutoSave, CompletionSettings, EditorBehaviorSettings, GutterSettings, PanelSettings,
    SaveSettings, SecondaryPanelSettings, Settings, SubsystemSettings, TypingSettings,
    ViewportSettings, cmd_double_quote, sh_single_quote, unquote_placeholders,
};
use crate::EntryType;

/// The accessibility keys: an old config (none of them) gets the terminal
/// cursor following the focus and screen-reader mode off; each cursor
/// mode survives a save and reload.
#[test]
fn accessibility_defaults_and_cursor_modes_round_trip() {
    use super::TerminalCursor;
    let old: Settings = toml::from_str("time_zone = \"UTC\"\n").unwrap();
    assert_eq!(old.accessibility.terminal_cursor, TerminalCursor::Follow);
    assert!(old.accessibility.terminal_cursor.follows_focus());
    assert!(!old.accessibility.screen_reader);
    for (name, mode) in [
        ("follow", TerminalCursor::Follow),
        ("steady", TerminalCursor::Steady),
        ("hidden", TerminalCursor::Hidden),
    ] {
        let src = format!("terminal_cursor = \"{name}\"\nscreen_reader = true\n");
        let s: Settings = toml::from_str(&src).unwrap();
        assert_eq!(s.accessibility.terminal_cursor, mode);
        assert!(s.accessibility.screen_reader);
        let again: Settings = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
        assert_eq!(again.accessibility.terminal_cursor, mode);
    }
    assert!(!TerminalCursor::Hidden.follows_focus());
}

/// T797: a config written before the first-weekday setting keeps the
/// Monday start, and a chosen day survives a save and reload.
#[test]
fn calendar_first_weekday_defaults_to_monday_and_round_trips() {
    let old: Settings = toml::from_str("time_zone = \"UTC\"\n").unwrap();
    assert_eq!(old.calendar_first_weekday, "monday");
    for day in [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ] {
        let src = format!("calendar_first_weekday = \"{day}\"\n");
        let s: Settings = toml::from_str(&src).unwrap();
        let again: Settings = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
        assert_eq!(again.calendar_first_weekday, day);
    }
}

/// T781: a legacy config (no `[db_environments]` table) loads with every
/// connection `local`, and survives a save and reload unchanged.
#[test]
fn legacy_db_connections_load_as_local_and_round_trip() {
    let src = "[[db_connections]]\nname = \"app\"\nkind = \"sqlite\"\nfile = \"a.db\"\n";
    let s: Settings = toml::from_str(src).unwrap();
    assert_eq!(s.db_connections[0].name, "app");
    assert!(s.db_environments.is_empty());
    assert_eq!(
        s.db_environments.get("app").copied().unwrap_or_default(),
        crate::Environment::Local
    );
    let saved = toml::to_string(&s).unwrap();
    let again: Settings = toml::from_str(&saved).unwrap();
    assert_eq!(again.db_connections, s.db_connections);
    assert!(again.db_environments.is_empty());
    assert!(
        again.db_mcp_shared.is_empty(),
        "nothing is shared by default"
    );
}

/// T584: the DB, debug-adapter and org-capture sections are plain data owned by
/// this crate, so a config carrying every one of them survives a load → save
/// round trip unchanged even in a build that omits those capabilities.
#[test]
fn config_with_every_capability_section_round_trips() {
    let src = r#"
[[db_connections]]
name = "prod"
kind = "postgres"
host = "db.example.com"
port = "5433"
user = "admin"
database = "app"
writable = true
password_command = "pass show db/prod"
ssh_host = "jump.example.com"
sslmode = "verify-full"

[db_environments]
prod = "production"

[db_mcp_shared]
prod = true

[[debug_adapters]]
adapter_id = "codelldb"
extensions = ["rs", "c"]
command = ["codelldb", "--port", "0"]

[debug_adapters.launch]
program = "{program}"

[debug_adapters.attach]
processId = "4242"

[[org_capture_templates]]
key = "j"
description = "Journal"
entry_type = "check-item"
target = "file+datetree:journal.org"
template = "- [ ] %^{What}"
prepend = true
empty_lines = 1
immediate_finish = true
clock_in = true
"#;
    let first: Settings = toml::from_str(src).unwrap();
    assert_eq!(first.db_connections[0].host, "db.example.com");
    assert_eq!(first.debug_adapters[0].launch["program"], "{program}");
    assert_eq!(first.debug_adapters[0].attach["processId"], "4242");
    assert_eq!(
        first.org_capture_templates[0].entry_type,
        EntryType::CheckItem
    );
    let saved = toml::to_string(&first).unwrap();
    let second: Settings = toml::from_str(&saved).unwrap();
    assert_eq!(toml::to_string(&second).unwrap(), saved);
    assert_eq!(second.db_connections, first.db_connections);
    assert_eq!(
        second.db_environments.get("prod"),
        Some(&crate::Environment::Production)
    );
    assert_eq!(second.db_mcp_shared.get("prod"), Some(&true));
    assert_eq!(second.org_capture_templates, first.org_capture_templates);
    assert_eq!(
        second.debug_adapters[0].command,
        first.debug_adapters[0].command
    );
    assert_eq!(
        second.debug_adapters[0].attach,
        first.debug_adapters[0].attach
    );
}

#[test]
fn ai_switch_defaults_on_and_fails_closed() {
    let mut s = Settings::default();
    assert_eq!(s.ai, "on");
    assert!(s.ai_enabled());
    s.ai = " ON ".to_string();
    assert!(s.ai_enabled());
    for off in ["off", "OFF", "", "no", "of"] {
        s.ai = off.to_string();
        assert!(!s.ai_enabled(), "{off:?} should turn AI off");
    }
    let parsed: Settings = toml::from_str("ai = \"off\"\n").expect("parse");
    assert!(!parsed.ai_enabled());
}

#[test]
fn t124_ai_provider_defaults_to_cli_with_no_http_config() {
    let s = Settings::default();
    assert_eq!(s.ai_provider, "cli");
    assert_eq!(s.ai_endpoint, "");
    assert_eq!(s.ai_model, "");
    assert_eq!(s.ai_api_key_command, "");
}

/// `ai_command_line` quotes with `sh_single_quote` on Unix, `cmd_double_quote`
/// on Windows (T547) — same function `ai_command_line` itself picks by, so
/// these tests check the platform-appropriate quoting rather than assume one.
fn quote(s: &str) -> String {
    #[cfg(windows)]
    {
        cmd_double_quote(s)
    }
    #[cfg(not(windows))]
    {
        sh_single_quote(s)
    }
}

/// A template that quotes a placeholder itself must not undo the
/// quoting: `claude -p "{prompt}"` would put the single-quoted prompt
/// inside double quotes, where `$(…)` still runs.
#[test]
fn a_template_quoting_its_own_placeholders_is_still_safe() {
    let evil = "$(touch /tmp/pwned) `id` \" ' ;";
    for template in [
        "claude -p \"{prompt}\" \"{file}\"",
        "claude -p '{prompt}' '{file}'",
        "claude -p {prompt} {file}",
    ] {
        let s = Settings {
            ai_command: template.to_string(),
            ..Settings::default()
        };
        assert_eq!(
            s.ai_command_line(evil, "/tmp/in.txt"),
            format!("claude -p {} {}", quote(evil), quote("/tmp/in.txt")),
            "{template}"
        );
    }
    assert_eq!(
        unquote_placeholders("a \"x{prompt}\" b"),
        "a \"x{prompt}\" b"
    );
}

#[test]
fn default_ai_command_quotes_prompt_and_stdin_file() {
    let s = Settings::default();
    assert_eq!(
        s.ai_command_line("Summarize this text.", "/tmp/in.txt"),
        format!(
            "claude -p {} < {}",
            quote("Summarize this text."),
            quote("/tmp/in.txt")
        )
    );
}

#[test]
fn custom_ai_command_with_file_placeholder_substitutes_quoted_path() {
    let s = Settings {
        ai_command: "codex exec {prompt} {file}".to_string(),
        ..Settings::default()
    };
    assert_eq!(
        s.ai_command_line("Explain this text.", "/tmp/in.txt"),
        format!(
            "codex exec {} {}",
            quote("Explain this text."),
            quote("/tmp/in.txt")
        )
    );
}

#[test]
fn empty_ai_command_falls_back_to_default() {
    let s = Settings {
        ai_command: "   ".to_string(),
        ..Settings::default()
    };
    assert_eq!(
        s.ai_command_line("Define this text.", "/tmp/in.txt"),
        format!(
            "claude -p {} < {}",
            quote("Define this text."),
            quote("/tmp/in.txt")
        )
    );
}

#[test]
fn prompt_cannot_inject_shell_commands() {
    let s = Settings::default();
    // A chat message packed with shell metacharacters must remain a single,
    // inert argument — no unescaped `$(`, backtick, `;`, `"`, or `&` breakout.
    let evil = "\"; rm -rf ~; echo $(id) `whoami` & echo %PATH%";
    let cmd = s.ai_command_line(evil, "/tmp/in.txt");
    assert!(cmd.starts_with("claude -p "), "{cmd}");
    assert!(cmd.contains(&quote(evil)), "{cmd}");
}

#[test]
fn sh_single_quote_escapes_embedded_single_quotes() {
    assert_eq!(sh_single_quote("a'b"), "'a'\\''b'");
    assert_eq!(sh_single_quote("plain"), "'plain'");
    assert_eq!(sh_single_quote("$(x)`y`"), "'$(x)`y`'");
}

#[test]
fn cmd_double_quote_escapes_quotes_percents_and_newlines() {
    // An embedded `"` is replaced with `'`, not escaped as `\"` --
    // `cmd.exe`'s own parser toggles quote state on every literal `"`
    // regardless of a preceding backslash, so `\"` would still end the
    // quoted region early (T547, found via real Windows CI).
    assert_eq!(cmd_double_quote(r#"a"b"#), r#""a'b""#);
    assert_eq!(cmd_double_quote("plain"), "\"plain\"");
    assert_eq!(cmd_double_quote("100%"), "\"100%%\"");
    // CRLF becomes two spaces (CR and LF each map to one) -- harmless,
    // just confirms neither survives to be read as a line break.
    assert_eq!(
        cmd_double_quote("line1\nline2\r\nline3"),
        "\"line1 line2  line3\""
    );
    // cmd.exe's own metacharacters are neutralized by the outer quotes
    // alone -- confirm they pass through unescaped (only `"`, `%`, and
    // CR/LF get special handling).
    assert_eq!(cmd_double_quote("a & b | c"), "\"a & b | c\"");
}

#[test]
fn cmd_double_quote_doubles_a_trailing_backslash_run() {
    // T562: a lone trailing `\` must become `\\` (even count) so the
    // *child process's* own argv parser -- which does understand
    // backslash+quote escaping, unlike cmd.exe's own line-scanning --
    // reads the closing quote as a real delimiter, not an escaped
    // literal. Reachable from an ordinary Windows-style path ending in
    // a bare backslash.
    assert_eq!(cmd_double_quote(r"C:\Users\me\"), r#""C:\Users\me\\""#);
    // An even run already survives untouched (already balanced).
    assert_eq!(cmd_double_quote(r"a\\"), r#""a\\\\""#);
    // No trailing backslash at all: nothing to double.
    assert_eq!(cmd_double_quote("plain"), "\"plain\"");
    // A backslash that isn't at the very end is untouched -- only the
    // run immediately before the closing quote matters.
    assert_eq!(cmd_double_quote(r"a\b"), r#""a\b""#);
}

#[test]
#[cfg(unix)]
fn save_to_narrows_the_file_to_owner_only() {
    // config.toml can carry sensitive content (e.g. a custom ai_command
    // template with an embedded API key, T133) -- an explicit-path save
    // must come back owner-only regardless of umask.
    use std::os::unix::fs::PermissionsExt as _;
    let path = std::env::temp_dir().join(format!("vix-settings-mode-{}.toml", std::process::id()));
    let _ = std::fs::remove_file(&path);
    Settings::default().save_to(&path).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    std::fs::remove_file(&path).ok();
}

/// T149: the whole point of `#[serde(flatten)]`-ing the bool groups
/// instead of e.g. nesting them under real TOML tables (`[gutter]`,
/// `[panels]`, …) is that `config.toml`'s on-disk shape doesn't change
/// at all — every setting is still one flat top-level key, exactly as
/// if `Settings` still declared it directly. A config file written by
/// the *old*, pre-T149 schema (flat keys, no group nesting) must still
/// load correctly, with the overridden keys taking effect and every
/// other key (bool or not) falling back to its default via
/// `#[serde(default)]` — including keys that now live in a different
/// Rust struct than the top-level one.
#[test]
fn old_flat_config_format_still_loads_correctly() {
    let path = std::env::temp_dir().join(format!(
        "vix-settings-old-format-{}.toml",
        std::process::id()
    ));
    std::fs::write(
        &path,
        r#"
line_numbers = false
show_welcome_dialog = false
ai_diff_review = false
modal_engine = false
theme = "light"
"#,
    )
    .unwrap();
    let s = Settings::load_from(&path);
    std::fs::remove_file(&path).ok();

    // The five keys present in the old-format file took effect...
    assert!(!s.gutter.line_numbers, "line_numbers override applied");
    assert!(
        !s.startup.show_welcome_dialog,
        "show_welcome_dialog override applied"
    );
    assert!(!s.misc.ai_diff_review, "ai_diff_review override applied");
    assert!(!s.subsystems.modal_engine, "modal_engine override applied");
    assert_eq!(s.theme, "light");
    // ...and every key the old file didn't mention -- in every group,
    // not just the one two keys above happened to touch -- still
    // resolves to its real default, proving `#[serde(default)]`
    // reaches through the flatten boundary correctly.
    assert_eq!(
        s.gutter.show_whitespace,
        GutterSettings::default().show_whitespace
    );
    assert_eq!(
        s.panels.show_explorer,
        PanelSettings::default().show_explorer
    );
    assert_eq!(
        s.secondary_panels.show_status_bar,
        SecondaryPanelSettings::default().show_status_bar
    );
    assert_eq!(
        s.viewport.show_scrollbar,
        ViewportSettings::default().show_scrollbar
    );
    assert_eq!(
        s.save.format_on_save,
        SaveSettings::default().format_on_save
    );
    assert_eq!(
        s.editor_behavior.auto_save,
        EditorBehaviorSettings::default().auto_save
    );
    assert_eq!(s.typing.spellcheck, TypingSettings::default().spellcheck);
    assert_eq!(
        s.subsystems.lsp_enabled,
        SubsystemSettings::default().lsp_enabled
    );
    assert_eq!(
        s.completion.lsp_auto_complete,
        CompletionSettings::default().lsp_auto_complete
    );
    assert!(!s.completion.format_on_type);
    assert!(!s.commit.cleanup_on_commit, "cleanup on commit is opt-in");
}

#[test]
fn try_load_from_distinguishes_a_missing_file_from_a_genuine_parse_error() {
    // T537 (Run H): a missing file must still transparently succeed
    // (confy writes out the default for next time) -- only a real parse
    // failure in a file that exists is a genuine error worth reporting.
    let dir = std::env::temp_dir().join(format!("vix-settings-tryload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let missing = dir.join("does-not-exist.toml");
    assert!(
        Settings::try_load_from(&missing).is_ok(),
        "a missing file is not an error"
    );

    let broken = dir.join("broken.toml");
    std::fs::write(&broken, "theme = [this is not valid toml").unwrap();
    let err = Settings::try_load_from(&broken)
        .expect_err("a real TOML syntax error must be reported, not silently defaulted");
    assert!(
        err.to_string().to_lowercase().contains("toml"),
        "the error names what actually went wrong: {err}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// A full round trip (`Settings::default()` saved, then reloaded)
/// preserves every field — sampled across every group plus a few
/// non-bool fields, not just the ones the test above happened to
/// override.
#[test]
fn default_settings_round_trip_through_toml_is_lossless() {
    let path = std::env::temp_dir().join(format!(
        "vix-settings-round-trip-{}.toml",
        std::process::id()
    ));
    let original = Settings::default();
    original.save_to(&path).unwrap();
    let reloaded = Settings::load_from(&path);
    std::fs::remove_file(&path).ok();

    assert_eq!(reloaded.gutter.line_numbers, original.gutter.line_numbers);
    assert_eq!(
        reloaded.editor_visual.rainbow_brackets,
        original.editor_visual.rainbow_brackets
    );
    assert_eq!(reloaded.panels.show_explorer, original.panels.show_explorer);
    assert_eq!(
        reloaded.secondary_panels.show_breadcrumbs,
        original.secondary_panels.show_breadcrumbs
    );
    assert_eq!(
        reloaded.viewport.show_minimap,
        original.viewport.show_minimap
    );
    assert_eq!(reloaded.misc.preview_tabs, original.misc.preview_tabs);
    assert_eq!(
        reloaded.save.trim_trailing_whitespace,
        original.save.trim_trailing_whitespace
    );
    assert_eq!(
        reloaded.editor_behavior.sticky_scroll,
        original.editor_behavior.sticky_scroll
    );
    assert_eq!(reloaded.typing.auto_pair, original.typing.auto_pair);
    assert_eq!(
        reloaded.startup.restore_session,
        original.startup.restore_session
    );
    assert_eq!(
        reloaded.subsystems.inline_blame,
        original.subsystems.inline_blame
    );
    assert_eq!(reloaded.theme, original.theme);
    assert_eq!(reloaded.tab_width, original.tab_width);
}

#[test]
fn auto_save_loads_old_booleans_and_new_mode_names() {
    let load = |src: &str| {
        toml::from_str::<Settings>(src)
            .unwrap()
            .editor_behavior
            .auto_save
    };
    assert_eq!(load("auto_save = true\n"), AutoSave::Interval);
    assert_eq!(load("auto_save = false\n"), AutoSave::Off);
    assert_eq!(load("auto_save = \"focus_lost\"\n"), AutoSave::FocusLost);
    assert_eq!(load("auto_save = \"interval\"\n"), AutoSave::Interval);
    assert_eq!(load(""), AutoSave::Off);
    assert!(toml::from_str::<Settings>("auto_save = \"sometimes\"\n").is_err());
}

#[test]
fn auto_save_round_trips_as_a_mode_name() {
    let mut s = Settings::default();
    s.editor_behavior.auto_save = AutoSave::FocusLost;
    let saved = toml::to_string(&s).unwrap();
    assert!(saved.contains("auto_save = \"focus_lost\""), "{saved}");
    let back: Settings = toml::from_str(&saved).unwrap();
    assert_eq!(back.editor_behavior.auto_save, AutoSave::FocusLost);
    assert!(back.editor_behavior.auto_save.is_on());
    assert!(!AutoSave::Off.is_on());
}

#[test]
fn ai_command_line_does_not_reexpand_file_placeholder_inside_prompt() {
    let s = Settings::default();
    let line = s.ai_command_line("explain {file} please", "/tmp/in.txt");
    assert_eq!(
        line,
        format!(
            "claude -p {} < {}",
            quote("explain {file} please"),
            quote("/tmp/in.txt")
        )
    );
}

/// Tab's text: a tab for `indent_style = "tabs"`, else that many spaces,
/// at least one.
#[test]
fn indent_string_follows_the_style_and_width() {
    let mut s = Settings {
        indent_style: "spaces".into(),
        tab_width: 3,
        ..Settings::default()
    };
    assert_eq!(s.indent_string(), "   ");
    s.tab_width = 0;
    assert_eq!(s.indent_string(), " ", "a zero width is one space");
    s.indent_style = "tabs".into();
    assert_eq!(s.indent_string(), "\t");
}

/// `{file}` before `{prompt}` in the template: each is replaced where it is.
#[cfg(not(windows))]
#[test]
fn ai_command_line_fills_a_file_placeholder_that_comes_first() {
    let s = Settings {
        ai_command: "tool --in {file} --ask {prompt}".into(),
        ..Settings::default()
    };
    assert_eq!(
        s.ai_command_line("why", "/tmp/x"),
        "tool --in '/tmp/x' --ask 'why'"
    );
}

/// The default read-only paths cover the dependency trees the spec names.
#[test]
fn the_default_read_only_paths_cover_dependency_trees() {
    let paths = Settings::default().editor_behavior.read_only_paths;
    for p in ["~/.cargo/registry/**", "/nix/store/**"] {
        assert!(paths.iter().any(|q| q == p), "{p} in {paths:?}");
    }
    assert!(paths.iter().all(|p| !p.is_empty()));
}

/// The files next to `config.toml` are named for what they hold, and a
/// save loads back (the tests' user folders are throwaway, isolated-user-dirs).
#[test]
fn the_user_files_sit_beside_the_config_and_a_save_loads_back() {
    let config = Settings::config_path().expect("a config path");
    assert_eq!(
        config.file_name().and_then(|n| n.to_str()),
        Some("config.toml")
    );
    let dir = config.parent().expect("a config folder").to_path_buf();
    assert_eq!(Settings::themes_dir(), Some(dir.join("themes")));
    assert_eq!(Settings::scripts_dir(), Some(dir.join("scripts")));
    assert_eq!(
        Settings::plugins_lock_path(),
        Some(dir.join("plugins.lock"))
    );
    assert_eq!(
        Settings::user_dictionary_path(),
        Some(dir.join("user_dictionary.txt"))
    );
    assert_eq!(Settings::macros_path(), Some(dir.join("macros.toml")));
    assert_eq!(
        Settings::keybindings_path(),
        Some(dir.join("keybindings.toml"))
    );
    let data = Settings::data_dir().expect("a data folder");
    assert!(data.components().count() > 1, "{data:?}");
    let s = Settings {
        tab_width: 7,
        ..Settings::default()
    };
    s.save().expect("saved");
    assert_eq!(Settings::try_load().expect("loaded").tab_width, 7);
    assert_eq!(Settings::load().tab_width, 7);
}
