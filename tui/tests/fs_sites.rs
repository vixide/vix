//! Guard for remote workspaces (T1081): a workspace file is read and written
//! through `vix_authority::current()`, because in a remote workspace the same
//! path on this machine is another file, or none. Code that uses `std::fs`, a
//! `Path` probe or a disk function of `vix-fileops` reaches this machine's
//! disk instead, so every file that does has a row in [`LOCAL`] saying how
//! many such calls it has and why they stay here. A new call fails the test
//! until it goes through the authority or the row says why not.
//!
//! This is a text scan, not a type check: comments, strings and test code are
//! skipped, and `is_dir()` on an authority's own `FileStat` counts too, with
//! that as its reason. Owning spec: `crates/vix-authority/spec/index.md`.

use super::code_lints::{Source, is_ident, library_sources, line_of};

/// The crates that *are* the local disk: any number of calls.
const ENGINES: &[&str] = &["crates/vix-authority/", "crates/vix-fileops/"];

/// `(file, calls, why they stay on this machine)`, sorted by file.
const LOCAL: &[(&str, usize, &str)] = &[
    (
        "crates/vix-acp/src/policy.rs",
        3,
        "containment of a coding agent, which runs on this machine",
    ),
    (
        "crates/vix-action-catalog/src/lib.rs",
        1,
        "reads this repository's own sources for the generated docs",
    ),
    (
        "crates/vix-ai-agents/src/conversation.rs",
        10,
        "the user's saved conversations",
    ),
    (
        "crates/vix-db/src/keys.rs",
        3,
        "the DB workbench runs here, and so do its exports",
    ),
    (
        "crates/vix-db/src/panels.rs",
        2,
        "the DB workbench runs here: import and run file",
    ),
    (
        "crates/vix-db/src/store.rs",
        1,
        "the DB workbench runs here: whether its own store exists (T1145)",
    ),
    (
        "crates/vix-db/src/table_export.rs",
        7,
        "the DB workbench runs here: table export",
    ),
    (
        "crates/vix-editor/src/editor.rs",
        1,
        "`is_file()` of the authority's own `FileStat`",
    ),
    (
        "crates/vix-editor/src/editor/disk.rs",
        1,
        "`is_dir()` of the authority's own `FileStat`",
    ),
    (
        "crates/vix-format-tool/src/prettier.rs",
        1,
        "looks along this machine's `PATH`",
    ),
    (
        "crates/vix-git/src/index_refresh.rs",
        14,
        "the Git index, only when the authority is local",
    ),
    (
        "crates/vix-git/src/lib.rs",
        1,
        "`gpg-agent.conf` in the user's GnuPG home",
    ),
    (
        "crates/vix-git/src/program.rs",
        1,
        "looks along this machine's `PATH`",
    ),
    (
        "crates/vix-jupyter/src/discover.rs",
        3,
        "kernels installed here; refused in a remote workspace",
    ),
    (
        "crates/vix-jupyter/src/runtime_dir.rs",
        4,
        "private files of a kernel that runs here",
    ),
    (
        "crates/vix-keybindings/src/user_bindings.rs",
        4,
        "the user's configuration",
    ),
    (
        "crates/vix-large-file/src/index.rs",
        1,
        "the large-file viewer, refused in a remote workspace",
    ),
    (
        "crates/vix-large-file/src/search.rs",
        1,
        "the large-file viewer, refused in a remote workspace",
    ),
    (
        "crates/vix-large-file/src/source.rs",
        3,
        "the large-file viewer, refused in a remote workspace",
    ),
    (
        "crates/vix-lsp-core/src/file_ops.rs",
        4,
        "the watched-file scan of a local workspace; a remote one is listed through the authority",
    ),
    (
        "crates/vix-lsp/src/uri.rs",
        1,
        "Windows only: the spelling of a local path in a `file://` URI",
    ),
    (
        "crates/vix-macros/src/lib.rs",
        2,
        "the user's configuration",
    ),
    (
        "crates/vix-matrix-protocol/src/net.rs",
        4,
        "finds the Matrix helper program here and opens its log",
    ),
    (
        "crates/vix-mcp-server/src/lib.rs",
        2,
        "the MCP server is its own process beside the files it serves",
    ),
    (
        "crates/vix-mcp-server/src/request_log.rs",
        4,
        "the MCP server is its own process beside the files it serves",
    ),
    (
        "crates/vix-mcp-server/src/suggest.rs",
        3,
        "the MCP server is its own process beside the files it serves",
    ),
    (
        "crates/vix-mcp-server/src/workspace.rs",
        8,
        "the MCP server is its own process beside the files it serves",
    ),
    (
        "crates/vix-project-env/src/lib.rs",
        8,
        "the environment of local commands; not looked for in a remote workspace",
    ),
    (
        "crates/vix-script/src/catalog.rs",
        4,
        "translations of the scripts below",
    ),
    (
        "crates/vix-script/src/discovery.rs",
        2,
        "scripts: the user's, and a local workspace's (T714)",
    ),
    (
        "crates/vix-script/src/lib.rs",
        1,
        "scripts: the user's, and a local workspace's (T714)",
    ),
    (
        "crates/vix-script/src/plugins.rs",
        25,
        "plugins installed in the user's configuration",
    ),
    (
        "crates/vix-session/src/lib.rs",
        3,
        "the user's saved sessions",
    ),
    (
        "crates/vix-settings-bundle/src/apply.rs",
        5,
        "the user's configuration",
    ),
    (
        "crates/vix-settings-bundle/src/lib.rs",
        5,
        "the user's configuration",
    ),
    (
        "crates/vix-settings/src/layers.rs",
        1,
        "settings: the user's, and a local workspace's (T714)",
    ),
    (
        "crates/vix-snippets/src/lib.rs",
        7,
        "the user's configuration",
    ),
    (
        "crates/vix-spellcheck/src/lib.rs",
        14,
        "dictionaries installed here",
    ),
    (
        "crates/vix-terminal/src/forward/socket.rs",
        6,
        "the socket for `vix` run inside Vix's own terminal",
    ),
    (
        "crates/vix-terminal/src/integration.rs",
        3,
        "shell integration files in the user's cache",
    ),
    (
        "crates/vix-theme-model/src/theme_files.rs",
        2,
        "the user's themes",
    ),
    (
        "crates/vix-undo-store/src/hot_exit.rs",
        19,
        "unsaved text and its writers' lock files (T1122), kept for the user here",
    ),
    (
        "crates/vix-undo-store/src/lib.rs",
        3,
        "undo history, kept for the user here",
    ),
    (
        "crates/vix-undo-store/src/local_history.rs",
        11,
        "Local History, kept for the user here",
    ),
    (
        "crates/vix-undo-store/src/retention.rs",
        8,
        "the sweep of this machine's undo and Local History stores (T1144)",
    ),
    (
        "crates/vix-undo-store/src/revert_journal.rs",
        2,
        "the undo record of a multi-file edit, kept for the user here",
    ),
    (
        "tui/src/app.rs",
        6,
        "the personal dictionary and the contacts folder; `is_symlink()` of the authority's `FileStat`",
    ),
    (
        "tui/src/app/acp.rs",
        8,
        "an ACP agent runs on this machine, and only in a local workspace",
    ),
    (
        "tui/src/app/crash_report.rs",
        2,
        "crash reports in the user's state folder",
    ),
    (
        "tui/src/app/disk_watch.rs",
        1,
        "`is_dir()` of the authority's own `FileStat`",
    ),
    (
        "tui/src/app/emacs_lock.rs",
        5,
        "Emacs's lock, only when the authority is local",
    ),
    (
        "tui/src/app/grid_export.rs",
        2,
        "methods of the authority's own `FileStat`",
    ),
    ("tui/src/app/hl7.rs", 1, "the user's TLS certificates"),
    (
        "tui/src/app/hot_exit.rs",
        1,
        "unsaved text, kept for the user here",
    ),
    (
        "tui/src/app/hot_exit/ownership.rs",
        1,
        "unsaved text, kept for the user here",
    ),
    (
        "tui/src/app/hot_exit/recover.rs",
        1,
        "unsaved text, kept for the user here",
    ),
    (
        "tui/src/app/im.rs",
        6,
        "chat history and drafts, kept for the user here",
    ),
    (
        "tui/src/app/im/clear.rs",
        1,
        "IM history files, kept for the user here",
    ),
    ("tui/src/app/info_panels.rs", 1, "the contacts folder"),
    (
        "tui/src/app/jupyter.rs",
        1,
        "kernels installed here; refused in a remote workspace",
    ),
    (
        "tui/src/app/jupyter/results.rs",
        1,
        "an image shown from a private temporary folder",
    ),
    (
        "tui/src/app/jupyter/start.rs",
        1,
        "a kernel's program on this machine",
    ),
    (
        "tui/src/app/mcp_suggestions.rs",
        4,
        "the suggestion queue, only when the authority is local",
    ),
    (
        "tui/src/app/native_agents/worktree.rs",
        10,
        "native agents are refused in a remote workspace",
    ),
    (
        "tui/src/app/note_links.rs",
        1,
        "`is_symlink()` of the authority's `FileStat`",
    ),
    (
        "tui/src/app/note_links/follow.rs",
        1,
        "`is_dir()` of the authority's own `FileStat`",
    ),
    (
        "tui/src/app/notebook.rs",
        2,
        "an image shown from a private temporary folder",
    ),
    ("tui/src/app/picker_panels.rs", 2, "the user's themes"),
    (
        "tui/src/app/project_settings.rs",
        1,
        "project settings are read only in a local workspace (T714)",
    ),
    ("tui/src/app/session.rs", 1, "the user's settings file"),
    (
        "tui/src/app/settings_store.rs",
        1,
        "the user's settings file",
    ),
    (
        "tui/src/app/terminal.rs",
        1,
        "the shell of a local terminal",
    ),
    (
        "tui/src/app/trust.rs",
        2,
        "project settings of a local workspace (T714); a language server's program here",
    ),
    (
        "tui/src/app/trust/files.rs",
        5,
        "the project files trust covers, in a local workspace, as their loaders read them (T948)",
    ),
    (
        "tui/src/app/tutor.rs",
        4,
        "the tutorial's copies in the temporary folder",
    ),
    ("tui/src/cli.rs", 2, "the command line's own argument"),
    (
        "tui/src/crash.rs",
        5,
        "crash reports in the user's state folder",
    ),
    (
        "tui/src/entry.rs",
        2,
        "`vix --notebook-text`: the file named on the command line",
    ),
    (
        "tui/src/forward_cli.rs",
        3,
        "`vix` run inside Vix's terminal names a local file",
    ),
    (
        "tui/src/frame_signal.rs",
        1,
        "a test signal file named by the environment",
    ),
    ("tui/src/graphics_probe.rs", 1, "`/dev/tty`"),
    (
        "tui/src/mcp.rs",
        5,
        "the MCP server is its own process beside the files it serves",
    ),
    (
        "tui/src/mcp_suggest.rs",
        2,
        "the MCP server is its own process beside the files it serves",
    ),
    (
        "tui/src/playback/headless.rs",
        1,
        "a playback file named on the command line",
    ),
    ("tui/src/playback/player.rs", 3, "a playback's own files"),
    (
        "tui/src/profile.rs",
        1,
        "the profile report named on the command line",
    ),
    (
        "tui/src/stall.rs",
        4,
        "the stall log in the user's state folder",
    ),
];

/// Calls that reach this machine's disk, as they appear in code: a leading
/// `.` is a method, anything else a path or a function.
const MARKERS: &[&str] = &[
    "File::open(",
    "File::create(",
    "File::create_new(",
    "File::options(",
    "OpenOptions::new(",
    "dunce::canonicalize(",
    ".exists()",
    ".try_exists()",
    ".is_file()",
    ".is_dir()",
    ".is_symlink()",
    ".metadata()",
    ".symlink_metadata()",
    ".canonicalize()",
    ".read_dir()",
    ".read_link()",
];

/// The disk functions of `vix-fileops`, also when imported by name.
const FILEOPS: &[&str] = &[
    "copy_recursive",
    "move_path",
    "remove_path",
    "trash_path",
    "write_atomic",
    "write_atomic_within",
    "write_in_place_with_recovery",
    "unique_copy_name",
    "is_unwritable",
    "read_text_guarded",
    "stream_text_guarded",
    "write_text_in_file_encoding",
    "read_to_string_guarded",
];

/// The offsets of the disk calls in `src`'s code, outside test items.
fn disk_calls(src: &Source) -> Vec<usize> {
    let code = &src.masked.code;
    let text = String::from_utf8_lossy(code);
    let byte_before = |at: usize| at.checked_sub(1).and_then(|b| code.get(b)).copied();
    let mut found = Vec::new();
    for m in MARKERS {
        found.extend(
            text.match_indices(m)
                .map(|(at, _)| at)
                .filter(|&at| m.starts_with('.') || !byte_before(at).is_some_and(is_ident)),
        );
    }
    // `fs::name(`, whatever the function.
    for (at, _) in text.match_indices("fs::") {
        let name = text[at + 4..].bytes().take_while(|&b| is_ident(b)).count();
        if !byte_before(at).is_some_and(is_ident)
            && name > 0
            && code.get(at + 4 + name) == Some(&b'(')
        {
            found.push(at);
        }
    }
    for name in FILEOPS {
        for (at, _) in text.match_indices(name) {
            let definition = text[..at].trim_end().ends_with("fn");
            if !byte_before(at).is_some_and(|b| is_ident(b) || b == b'.')
                && code.get(at + name.len()) == Some(&b'(')
                && !definition
            {
                found.push(at);
            }
        }
    }
    found.retain(|&at| !src.in_test(at));
    found.sort_unstable();
    found.dedup();
    found
}

/// What is wrong with `found` (each file's call lines) against `rows`.
fn problems(found: &[(String, Vec<usize>)], rows: &[(&str, usize, &str)]) -> Vec<String> {
    let mut out = Vec::new();
    for (file, lines) in found {
        let allowed = rows.iter().find(|(f, _, _)| f == file).map_or(0, |r| r.1);
        if lines.len() > allowed {
            out.push(format!(
                "{file} has {} direct disk calls, its row allows {allowed}: lines {lines:?}. \
                 Read and write workspace files through vix_authority::current(); for a file \
                 that belongs to this machine, raise its row in LOCAL (tui/tests/fs_sites.rs) \
                 and say why",
                lines.len()
            ));
        }
    }
    for (file, allowed, _) in rows {
        let now = found
            .iter()
            .find(|(f, _)| f == file)
            .map_or(0, |(_, lines)| lines.len());
        if now < *allowed {
            out.push(format!(
                "{file} has {now} direct disk calls, its row says {allowed}: lower or drop the \
                 row in LOCAL (tui/tests/fs_sites.rs)"
            ));
        }
    }
    out
}

#[test]
fn every_direct_disk_call_has_a_reason_to_be_local() {
    let sources = library_sources();
    // A broken test-module filter would quietly scan nothing.
    assert!(sources.len() > 400, "only {} files scanned", sources.len());
    let found: Vec<(String, Vec<usize>)> = sources
        .iter()
        .filter(|src| !ENGINES.iter().any(|e| src.rel.starts_with(e)))
        .map(|src| {
            let lines = disk_calls(src)
                .into_iter()
                .map(|at| line_of(&src.text, at))
                .collect();
            (src.rel.clone(), lines)
        })
        .collect();
    let wrong = problems(&found, LOCAL);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_table_is_sorted_and_gives_reasons() {
    assert!(LOCAL.is_sorted_by(|a, b| a.0 < b.0), "sort LOCAL by file");
    for (file, calls, why) in LOCAL {
        assert!(
            *calls > 0 && why.len() > 5,
            "{file} needs a count and a reason"
        );
    }
}

/// A planted call is found in each of its forms; the authority's own methods,
/// comments, strings and definitions are not.
#[test]
fn the_scan_finds_planted_calls_only() {
    let calls = |text: &str| disk_calls(&Source::of_text("x.rs", text)).len();
    for planted in [
        "let t = std::fs::read_to_string(&p);",
        "fs::write(&p, t)?;",
        "use std::fs::File; fn f() { File::open(p); }",
        "let f = OpenOptions::new().append(true);",
        "if path.exists() {}",
        "let real = dunce::canonicalize(p);",
        "vix_fileops::write_atomic(&p, b)?;",
        "write_atomic(&p, b)?;",
    ] {
        assert_eq!(calls(planted), 1, "{planted}");
    }
    for fine in [
        "auth.exists(&p); auth.read_to_string(&p); auth.write_atomic(&p, b);",
        "// std::fs::read(p)",
        "let s = \"std::fs::read(p)\";",
        "fn write_atomic(p: &Path) {}",
        "use std::fs::File;",
        "#[cfg(test)]\nmod tests { fn f() { std::fs::read(p); } }",
    ] {
        assert_eq!(calls(fine), 0, "{fine}");
    }
    let found = |n: usize| [("a.rs".to_string(), (1..=n).collect::<Vec<_>>())];
    let rows = [("a.rs", 2, "a reason")];
    assert_eq!(problems(&found(2), &rows).len(), 0, "as the row says");
    assert_eq!(problems(&found(3), &rows).len(), 1, "one call too many");
    assert_eq!(problems(&found(1), &rows).len(), 1, "the row is too high");
    assert_eq!(problems(&found(1), &[]).len(), 1, "a file with no row");
}
