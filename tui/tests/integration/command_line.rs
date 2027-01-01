// What `App::start` does with the command line: files with a position, and
// `--diff`. The same path every front end takes (`tui/src/app/event_loop.rs`).

use clap::Parser as _;

use crate::integration::common::{
    App, Path, PathBuf, Rect, Settings, app_at, draw_frame, fs, isolated_session_path, unique_dir,
};

/// An app rooted at `dir`, started with the command line `args` before
/// anything was drawn, as the terminal and the desktop front ends do.
fn started(dir: &Path, args: &[&str]) -> App {
    let mut settings = Settings::default();
    settings.startup.show_welcome_dialog = false;
    let mut app = App::new(dir.to_path_buf(), settings).with_session_path(isolated_session_path());
    let cli = vix::cli::Cli::parse_from(std::iter::once("vix").chain(args.iter().copied()));
    app.start(&cli).unwrap();
    app.welcome = None; // What's New, on a session's first start
    app
}

/// A fresh folder, canonical so paths compare equal to what the app reports.
fn folder(tag: &str) -> PathBuf {
    dunce::canonicalize(unique_dir(tag)).unwrap()
}

/// `name` in `dir` as a command-line argument.
fn arg(dir: &Path, name: &str) -> String {
    dir.join(name).to_string_lossy().into_owned()
}

/// Each tab's file name and its 1-based cursor.
fn tabs(app: &App) -> Vec<(String, (usize, usize))> {
    app.editor
        .tabs
        .iter()
        .filter_map(|t| {
            let name = t.path.as_ref()?.file_name()?.to_string_lossy().into_owned();
            Some((name, t.cursor_1based()))
        })
        .collect()
}

#[test]
fn a_file_argument_opens_at_its_line_and_column() {
    let dir = folder("start-position");
    fs::write(dir.join("a.txt"), "one\ntwo\nthree\nfour\n").unwrap();
    let app = started(&dir, &[&arg(&dir, "a.txt:3:2")]);
    assert_eq!(tabs(&app), [("a.txt".to_string(), (3, 2))]);
    // The column is optional, and a position past the end stops at the end.
    let app = started(&dir, &[&arg(&dir, "a.txt:2")]);
    assert_eq!(tabs(&app), [("a.txt".to_string(), (2, 1))]);
    let app = started(&dir, &[&arg(&dir, "a.txt:99:99")]);
    assert_eq!(tabs(&app), [("a.txt".to_string(), (5, 1))]);
    let app = started(&dir, &[&arg(&dir, "a.txt")]);
    assert_eq!(tabs(&app), [("a.txt".to_string(), (1, 1))]);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn several_file_arguments_each_keep_their_own_position() {
    let dir = folder("start-positions");
    for name in ["a.txt", "b.txt", "c.txt"] {
        fs::write(dir.join(name), "one\ntwo\nthree\n").unwrap();
    }
    let args = [
        arg(&dir, "a.txt:3:2"),
        arg(&dir, "b.txt"),
        arg(&dir, "c.txt:2"),
    ];
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let app = started(&dir, &args);
    assert_eq!(
        tabs(&app),
        [
            ("a.txt".to_string(), (3, 2)),
            ("b.txt".to_string(), (1, 1)),
            ("c.txt".to_string(), (2, 1)),
        ]
    );
    let active = app.editor.active_tab().and_then(|t| t.path.clone());
    assert_eq!(active, Some(dir.join("c.txt")), "the last one is focused");
    fs::remove_dir_all(&dir).ok();
}

/// A missing file is reported by its own name, not with the position.
#[test]
fn a_position_in_a_missing_file_leaves_the_open_buffer_alone() {
    let dir = folder("start-missing");
    fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    let app = started(&dir, &[&arg(&dir, "a.txt"), &arg(&dir, "gone.txt:3:2")]);
    assert_eq!(tabs(&app), [("a.txt".to_string(), (1, 1))]);
    let said = app.messages.items.last().map(|m| m.text.clone());
    let said = said.unwrap_or_default();
    assert!(
        said.contains("gone.txt") && !said.contains("gone.txt:3"),
        "{said}"
    );
    fs::remove_dir_all(&dir).ok();
}

/// A colon cannot be in a Windows file name.
#[cfg(unix)]
#[test]
fn a_file_really_named_with_a_position_is_opened_as_it_is() {
    let dir = folder("start-literal");
    fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    fs::write(dir.join("a.txt:3:2"), "literal\n").unwrap();
    let app = started(&dir, &[&arg(&dir, "a.txt:3:2")]);
    assert_eq!(tabs(&app), [("a.txt:3:2".to_string(), (1, 1))]);
    fs::remove_dir_all(&dir).ok();
}

/// The position is set before the window has a size; once it has one, the
/// line is on screen and the view is not scrolled sideways for nothing.
#[test]
fn the_position_is_on_screen_once_the_window_has_a_size() {
    use std::fmt::Write as _;
    let dir = folder("start-reveal");
    let mut body = String::new();
    for n in 1..=300 {
        writeln!(body, "line{n} and some more words up to column fifty.").unwrap();
    }
    fs::write(dir.join("long.txt"), body).unwrap();
    let mut app = started(&dir, &[&arg(&dir, "long.txt:200:30")]);
    draw_frame(&mut app, 200, 40);
    app.tick();
    let screen = draw_frame(&mut app, 200, 40);
    assert!(screen.contains("line200 and some more"), "{screen}");
    // A window too narrow for the column scrolls sideways to show it.
    let mut app = started(&dir, &[&arg(&dir, "long.txt:200:45")]);
    app.layout.editor = Rect::new(0, 0, 30, 10);
    app.tick();
    let editor = &app.editor.active_tab().unwrap().editor;
    let (x, y) = (editor.get_offset_x(), editor.get_offset_y());
    assert!(x > 0 && y <= 199 && y + 10 > 199, "{x} {y}");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn diff_opens_both_files_side_by_side_and_editable() {
    // T208's `--diff OLD NEW`, the shape `git difftool` uses (T660).
    let dir = folder("cli-diff");
    fs::write(dir.join("old.txt"), "one\ntwo\nthree\n").unwrap();
    fs::write(dir.join("new.txt"), "one\nTWO\nthree\n").unwrap();
    let app = started(
        &dir,
        &["--diff", &arg(&dir, "old.txt"), &arg(&dir, "new.txt")],
    );
    let names: Vec<String> = tabs(&app).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["old.txt", "new.txt"]);
    assert!(app.editor.split_root.is_some(), "side by side");
    assert!(app.diff_view.is_none(), "not the read-only unified view");
    for tab in app.editor.tabs.iter().filter(|t| t.path.is_some()) {
        assert!(!tab.read_only, "{:?} is editable", tab.path);
        let marks = tab.editor.gutter_marks().map(Vec::len);
        assert_eq!(marks, Some(1), "{:?}: one line differs", tab.path);
    }
    assert_eq!(app.status, t!("status.compare_opened").to_string());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn diff_of_identical_files_says_so() {
    let dir = folder("cli-diff-same");
    fs::write(dir.join("old.txt"), "same\n").unwrap();
    fs::write(dir.join("new.txt"), "same\n").unwrap();
    let app = started(
        &dir,
        &["--diff", &arg(&dir, "old.txt"), &arg(&dir, "new.txt")],
    );
    assert_eq!(app.status, t!("status.diff_identical").to_string());
    assert!(app.diff_view.is_none());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn diff_with_a_missing_file_reports_it_and_compares_nothing() {
    let dir = folder("cli-diff-missing");
    fs::write(dir.join("new.txt"), "here\n").unwrap();
    let app = started(
        &dir,
        &["--diff", &arg(&dir, "missing.txt"), &arg(&dir, "new.txt")],
    );
    assert!(app.editor.split_root.is_none());
    assert!(
        app.messages
            .items
            .iter()
            .any(|m| m.text.contains("missing.txt")
                || m.text.to_lowercase().contains("no such file")
                || m.text.to_lowercase().contains("cannot find")),
        "the failure is reported"
    );
    fs::remove_dir_all(&dir).ok();
}

/// The unified view of two files stays in the API for 3.x (T1143).
#[test]
fn open_diff_files_still_shows_the_unified_view() {
    let dir = folder("unified-diff");
    let (old, new) = (dir.join("old.txt"), dir.join("new.txt"));
    fs::write(&old, "one\ntwo\n").unwrap();
    fs::write(&new, "one\nTWO\n").unwrap();
    let mut app = app_at(&dir);
    app.open_diff_files(&old, &new);
    let view = app.diff_view.as_ref().expect("the overlay opens");
    assert_eq!(view.title, "old.txt ↔ new.txt");
    fs::remove_dir_all(&dir).ok();
}
