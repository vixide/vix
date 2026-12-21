//! Measure restoring a large session (T1039): 50 files of 1 MiB each
//! (50 MiB in all: Rust, Markdown, JSON, TOML and plain text), restored with
//! `App::apply_session` the way a start without file arguments does, against
//! opening one of them. For each it prints the time from `App::new` to the
//! first drawn frame and the resident memory the process gained, the median
//! of five fresh runs, each in its own child process so memory does not
//! carry over.
//!
//! Run with:
//! `cargo run --profile bench --example session_restore_cost -p vix-tui -- [FILES] [KIB_PER_FILE]`
//!
//! Default: 50 files of 1024 KiB.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ratatui::{Terminal, backend::TestBackend};
use vix::app::App;
use vix::session::WorkspaceSession;
use vix::settings::Settings;

const RUNS: usize = 5;
const KINDS: [&str; 5] = ["rs", "md", "json", "toml", "txt"];

fn rss() -> u64 {
    vix_system_information_panel::resident_memory().unwrap_or(0)
}

/// One file of about `bytes` bytes in the language of `ext`.
fn body(ext: &str, n: usize, bytes: usize) -> String {
    let mut out = String::with_capacity(bytes + 128);
    let mut i = 0usize;
    while out.len() < bytes {
        match ext {
            "rs" => writeln!(
                out,
                "pub fn item_{n}_{i}(x: u64) -> u64 {{ x.wrapping_mul({i}) + {n} }}"
            ),
            "md" => writeln!(
                out,
                "## Section {i}\n\nSome *text* about item {n}.{i} with a [link](x{i}).\n"
            ),
            "json" => writeln!(
                out,
                "{{\"id\": {i}, \"name\": \"item {n}.{i}\", \"tags\": [\"a\", \"b\"]}},"
            ),
            "toml" => writeln!(out, "[item_{i}]\nname = \"item {n}.{i}\"\nvalue = {i}\n"),
            _ => writeln!(
                out,
                "line {i} of file {n}: plain words, nothing to parse here"
            ),
        }
        .unwrap();
        i += 1;
    }
    if ext == "json" {
        out.insert(0, '[');
        out.push_str("{}]\n");
    }
    out
}

/// One run in this process: `all` restores every file, else opens the
/// first. Prints "ms kib tabs".
fn child(dir: &Path, files: &[PathBuf], all: bool) {
    let before = rss();
    let start = Instant::now();
    let mut app = App::new(dir.to_path_buf(), Settings::default())
        .with_session_path(dir.join("session.toml"));
    if all {
        let ws = WorkspaceSession {
            root: dir.display().to_string(),
            files: files.iter().map(|p| p.display().to_string()).collect(),
            active: files.len() / 2,
            cursors: vec![0; files.len()],
            scrolls: vec![0; files.len()],
            ..WorkspaceSession::default()
        };
        app.apply_session(&ws);
    } else {
        app.open_initial(&files[0]);
    }
    let mut terminal = Terminal::new(TestBackend::new(160, 48)).unwrap();
    terminal
        .draw(|frame| vix::ui::draw(&mut app, frame))
        .unwrap();
    let ms = start.elapsed().as_secs_f64() * 1e3;
    let kib = rss().saturating_sub(before) >> 10;
    println!("{ms:.1} {kib} {}", app.editor.tabs.len());
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let [_, mode, dir, rest @ ..] = args.as_slice()
        && (mode == "--child-one" || mode == "--child-all")
    {
        let files: Vec<PathBuf> = rest.iter().map(PathBuf::from).collect();
        child(Path::new(dir), &files, mode == "--child-all");
        return;
    }
    let count: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(50);
    let kib: usize = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(1024);
    // `plain` as the third argument writes plain text only, so no file is
    // parsed for highlighting: the difference is what parsing costs.
    let plain = args.get(3).is_some_and(|a| a == "plain");
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-session-restore-cost-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut total = 0usize;
    let files: Vec<PathBuf> = (0..count)
        .map(|n| {
            let ext = if plain { "txt" } else { KINDS[n % KINDS.len()] };
            let text = body(ext, n, kib << 10);
            total += text.len();
            let path = dir.join(format!("file{n}.{ext}"));
            std::fs::write(&path, text).unwrap();
            path
        })
        .collect();
    println!(
        "{count} files, {:.1} MiB",
        f64::from(u32::try_from(total >> 10).unwrap()) / 1024.0
    );
    println!(
        "| Start | Time to first frame | Memory gained | Tabs |\n| ----- | ------------------- | ------------- | ---- |"
    );
    let exe = std::env::current_exe().unwrap();
    for (name, mode) in [
        ("Open one file", "--child-one"),
        ("Restore every file", "--child-all"),
    ] {
        let mut ms = Vec::new();
        let mut kib = Vec::new();
        let mut tabs = String::new();
        for _ in 0..RUNS {
            let out = std::process::Command::new(&exe)
                .arg(mode)
                .arg(&dir)
                .args(&files)
                .output()
                .unwrap();
            let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let mut parts = line.split(' ');
            ms.push(
                parts
                    .next()
                    .and_then(|p| p.parse().ok())
                    .unwrap_or(f64::NAN),
            );
            kib.push(
                parts
                    .next()
                    .and_then(|p| p.parse::<f64>().ok())
                    .unwrap_or(f64::NAN),
            );
            tabs = parts.next().unwrap_or("?").to_string();
        }
        println!(
            "| {name} | {:.1} ms | {:.1} MiB | {tabs} |",
            median(ms),
            median(kib) / 1024.0
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
