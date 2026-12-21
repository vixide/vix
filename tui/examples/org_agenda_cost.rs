//! Measure building the Org agenda views over a large folder (T1018): 500
//! generated `.org` files, about 20 MB, with TODO headings, scheduled and
//! deadline dates spread over four months around today, tags and property
//! drawers. Each view is built through the App as a user opens it (the
//! weekly agenda with `org.agenda`, the day with `d` in it, the global TODO
//! list, stuck projects), five times, and the median, minimum and maximum
//! are printed with the item count. Nothing is cached today: every build
//! walks the workspace and reads and parses every file.
//!
//! Run with:
//! `cargo run --profile bench --example org_agenda_cost -p vix-tui -- [FILES] [KIB_PER_FILE]`
//!
//! Default: 500 files of 40 KiB.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use vix::app::App;
use vix::settings::Settings;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

const RUNS: usize = 5;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// An Org date `offset` days from today, with its weekday.
fn date(offset: i64) -> String {
    let now = jiff::ZonedDateTime::now();
    let today = vix_civil_date::days_from_civil(
        i64::from(now.year()),
        i64::from(now.month()),
        i64::from(now.day()),
    )
    .unwrap();
    let n = today + offset;
    let (y, m, d) = vix_civil_date::civil_from_days(n).unwrap();
    // 1970-01-01 (day 0) was a Thursday.
    let weekday = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        [usize::try_from((n + 3).rem_euclid(7)).unwrap()];
    format!("{y:04}-{m:02}-{d:02} {weekday}")
}

/// One file of about `bytes` bytes: projects with tasks, dates and drawers.
fn org_file(n: usize, bytes: usize) -> String {
    let mut out = format!("#+TITLE: Notes {n}\n#+FILETAGS: :area{}:\n\n", n % 7);
    let mut i = 0usize;
    while out.len() < bytes {
        let offset = i64::try_from((n * 31 + i * 17) % 120).unwrap() - 60;
        let state = ["TODO", "NEXT", "DONE", "WAITING", ""][i % 5];
        writeln!(out, "* {state} Project {n}.{i} :work:p{}:", i % 11).unwrap();
        writeln!(out, ":PROPERTIES:\n:ID: {n}-{i}\n:EFFORT: 1:00\n:END:").unwrap();
        for k in 0..4 {
            let sub = ["TODO", "DONE", "TODO", ""][k];
            writeln!(out, "** {sub} Task {n}.{i}.{k}").unwrap();
            if k % 2 == 0 {
                writeln!(
                    out,
                    "SCHEDULED: <{}>",
                    date(offset + i64::try_from(k).unwrap())
                )
                .unwrap();
            } else {
                writeln!(out, "DEADLINE: <{}>", date(offset + 3)).unwrap();
            }
            for line in 0..6 {
                writeln!(
                    out,
                    "Notes for task {k}, line {line}: plain text with a [[link]] and *emphasis*."
                )
                .unwrap();
            }
        }
        i += 1;
    }
    out
}

/// Time `f` `RUNS` times: median, min, max (ms).
fn time(mut f: impl FnMut()) -> (f64, f64, f64) {
    let mut runs: Vec<f64> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            f();
            ms(start.elapsed())
        })
        .collect();
    runs.sort_by(f64::total_cmp);
    (runs[RUNS / 2], runs[0], runs[RUNS - 1])
}

fn report(name: &str, (median, min, max): (f64, f64, f64), app: &App) {
    println!(
        "| {name} | {median:.1} ms | {min:.1}-{max:.1} ms | {} |",
        app.status
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let files: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(500);
    let kib: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(40);
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-org-agenda-cost-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut total = 0usize;
    for n in 0..files {
        let body = org_file(n, kib << 10);
        total += body.len();
        let path = dir
            .join(format!("area{}", n % 10))
            .join(format!("notes{n}.org"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    let mut app =
        App::new(dir.clone(), Settings::default()).with_session_path(dir.join("session.toml"));
    println!(
        "{files} files, {:.1} MB",
        f64::from(u32::try_from(total).unwrap()) / 1e6
    );
    println!("| View | Median | Range | Status |\n| ---- | ------ | ----- | ------ |");
    let week = time(|| app.run_action("org.agenda"));
    report("Week (`org.agenda`)", week, &app);
    let day = time(|| app.on_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE)));
    report("Day (`d` in the agenda)", day, &app);
    let todo = time(|| app.run_action("org.agenda.todo"));
    report("Global TODO list", todo, &app);
    let stuck = time(|| app.run_action("org.agenda.stuck"));
    report("Stuck projects", stuck, &app);
    // The same views from the files in memory, without the App: reading,
    // the editor buffer and the frame are then not part of the figure.
    let texts: Vec<(String, String)> = (0..files)
        .map(|n| {
            let name = format!("area{}/notes{n}.org", n % 10);
            let text = std::fs::read_to_string(dir.join(&name)).unwrap();
            (name, text)
        })
        .collect();
    let now = jiff::ZonedDateTime::now();
    let today = (
        i64::from(now.year()),
        i64::from(now.month()),
        i64::from(now.day()),
    );
    for (name, days) in [
        ("Week layout alone (`agenda_view_mapped`)", 7),
        ("Day layout alone", 1),
    ] {
        let mut lines = 0;
        let t = time(|| {
            lines = vix_org::agenda_view_mapped(&texts, today, days, today, 100, 14)
                .1
                .len();
        });
        println!(
            "| {name} | {:.1} ms | {:.1}-{:.1} ms | {lines} lines |",
            t.0, t.1, t.2
        );
    }
    let t = time(|| {
        let _ = vix_org::todo_list(&texts);
    });
    println!(
        "| TODO list alone (`todo_list`) | {:.1} ms | {:.1}-{:.1} ms | |",
        t.0, t.1, t.2
    );
    let _ = std::fs::remove_dir_all(&dir);
}
