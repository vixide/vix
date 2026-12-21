//! The trust probe (T1059, step 1): which actions start a program in an
//! untrusted workspace. Every id `App::run_action` can dispatch runs once on
//! a fresh App in the action sweep's sandbox (`action_sweep.rs`), over a
//! workspace that asks for things to run (a task, an `.envrc`, npm scripts,
//! a Prettier config, a Makefile) and that nobody has trusted. The sandbox's
//! `PATH` holds, besides `git` and the fake `docker`, a logging stand-in
//! for each program in [`SHIMS`] that records its name and arguments and
//! does nothing. After each action the probe waits briefly for background
//! starts and writes `target/trust-probe.tsv`: one line per action that
//! started any stand-in, with what it started.
//!
//! It asserts nothing and is ignored: it is a measuring tool, run by hand
//! with `cargo test -p vix-tui --test main trust_probe:: -- --ignored`, and
//! its findings are in `spec/security` ("Which actions start programs").
//! Only what an action starts without a prompt being answered
//! is seen; a start behind a prompt or a key is not.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use vix_action_catalog::dispatch_scan::every_dispatchable_action_id;

use super::action_sweep::{
    PROBE_LOG_VAR, SKIP, in_sandbox_with, make_git_history, make_workspace, new_app, workspace_root,
};

/// The programs given a logging stand-in: shells, build tools, language
/// toolchains and servers, formatters, environment loaders, network tools,
/// coding agents, database clients, openers and editors.
const SHIMS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "fish",
    "env",
    "make",
    "just",
    "cargo",
    "rustc",
    "rust-analyzer",
    "rustfmt",
    "npm",
    "npx",
    "node",
    "pnpm",
    "yarn",
    "deno",
    "bun",
    "python",
    "python3",
    "pip",
    "uv",
    "jupyter",
    "prettier",
    "eslint",
    "direnv",
    "mise",
    "asdf",
    "nix",
    "curl",
    "wget",
    "ssh",
    "claude",
    "codex",
    "gemini",
    "opencode",
    "ollama",
    "gopls",
    "go",
    "clangd",
    "pyright-langserver",
    "typescript-language-server",
    "ruff",
    "black",
    "lldb-dap",
    "psql",
    "sqlite3",
    "mysql",
    "open",
    "xdg-open",
    "gh",
    "glab",
    "jj",
    "code",
    "emacs",
    "vim",
    "nvim",
    "tmux",
];

/// Files that ask for something to run, beside the sweep's workspace.
fn ask_to_run(root: &Path) {
    let files = [
        (".envrc", "export PROBE=1\n"),
        (
            "package.json",
            "{\"name\": \"probe\", \"scripts\": {\"build\": \"node build.js\", \"test\": \"node test.js\"}}\n",
        ),
        (".prettierrc.js", "module.exports = {};\n"),
        ("Makefile", "build:\n\techo build\n"),
        (
            ".vix/run.toml",
            "[[task]]\nname = \"probe\"\ncommand = \"make build\"\n",
        ),
    ];
    for (name, body) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
}

/// The stand-ins started since the log was last read, and the log emptied.
fn started(log: &Path) -> BTreeSet<String> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let _ = std::fs::write(log, "");
    text.lines()
        .map(|line| line.chars().take(80).collect::<String>())
        .collect()
}

fn probe(progress: &Path) {
    let log = std::path::PathBuf::from(std::env::var_os(PROBE_LOG_VAR).unwrap());
    let base =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-trust-probe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("ws");
    make_workspace(&root);
    ask_to_run(&root);
    make_git_history(&root);
    let session = base.join("session.toml");
    let ids = every_dispatchable_action_id(&workspace_root()).unwrap();
    let mut report = String::from("action\tstarted\n");
    let settle = Duration::from_millis(100);
    let mut app = new_app(&root, &session);
    std::thread::sleep(settle);
    let at_start = started(&log);
    writeln!(
        report,
        "(App::new)\t{}",
        at_start.into_iter().collect::<Vec<_>>().join(" | ")
    )
    .unwrap();
    for id in ids.iter().filter(|id| !SKIP.contains(&id.as_str())) {
        std::fs::write(progress, id).unwrap();
        app = new_app(&root, &session);
        std::thread::sleep(settle);
        let _ = started(&log);
        app.run_action(id);
        app.poll_command();
        std::thread::sleep(settle);
        app.poll_command();
        let ran = started(&log);
        if !ran.is_empty() {
            writeln!(
                report,
                "{id}\t{}",
                ran.into_iter().collect::<Vec<_>>().join(" | ")
            )
            .unwrap();
        }
    }
    drop(app);
    let out = workspace_root().join("target").join("trust-probe.tsv");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(&out, report).unwrap();
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
#[ignore = "a measuring tool, run by hand (T1059)"]
fn which_actions_start_programs_in_an_untrusted_workspace() {
    in_sandbox_with(
        module_path!(),
        "which_actions_start_programs_in_an_untrusted_workspace",
        SHIMS,
        probe,
    );
}
