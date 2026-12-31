//! What Vix writes to the user's files, and when (audit of 2026-12-31).
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;

/// An app whose user settings file is `dir/config.toml`, holding
/// `tab_width = 4`.
fn app_with_config(dir: &Path) -> (App, PathBuf) {
    let config = dir.join("config.toml");
    let mut user = Settings::default();
    user.tab_width = 4;
    user.save_to(&config).unwrap();
    let app = App::new(dir.to_path_buf(), Settings::load_from(&config))
        .with_session_path(isolated_session_path())
        .with_settings_path(config.clone());
    (app, config)
}

/// Rewrite the settings file as another program, or another Vix, would.
fn change_outside(config: &Path) {
    let mut other = Settings::load_from(config);
    other.tab_width = 2;
    other.save_to(config).unwrap();
}

/// `path` as the file system names it: the temp dir is a symlink on macOS.
fn canonical(path: Option<&Path>) -> Option<PathBuf> {
    path.and_then(|p| dunce::canonicalize(p).ok())
}

#[test]
fn quitting_keeps_a_settings_change_made_outside_vix() {
    let dir = unique_dir("t1141-outside");
    let (mut app, config) = app_with_config(&dir);
    change_outside(&config);

    app.on_exit();

    assert_eq!(Settings::load_from(&config).tab_width, 2);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn quitting_saves_this_sessions_changes_beside_outside_ones() {
    let dir = unique_dir("t1141-both");
    let (mut app, config) = app_with_config(&dir);
    app.settings.gutter.line_numbers = false;
    change_outside(&config);

    app.on_exit();
    app.on_exit();

    let saved = Settings::load_from(&config);
    assert!(!saved.gutter.line_numbers, "the change made in this Vix");
    assert_eq!(saved.tab_width, 2, "the change made outside it");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_position_after_a_file_argument_opens_the_file_there() {
    let dir = unique_dir("t1141-position");
    let file = dir.join("a.txt");
    fs::write(&file, "one\ntwo\nthree\nfour\n").unwrap();
    let (mut app, _) = app_with_config(&dir);
    app.layout.editor = Rect::new(0, 0, 80, 24);
    let arg = format!("{}:3:2", file.display());
    let cli = <crate::cli::Cli as clap::Parser>::parse_from(["vix", arg.as_str()]);

    app.start(&cli).unwrap();

    let tab = app.editor.active_tab().unwrap();
    assert_eq!(canonical(tab.path.as_deref()), canonical(Some(&file)));
    let cursor = tab.editor.get_cursor();
    assert_eq!(tab.editor.code_ref().point(cursor), (2, 1));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_really_named_with_a_position_is_opened_as_named() {
    let dir = unique_dir("t1141-colon");
    let file = dir.join("a.txt:3");
    // Windows file names cannot hold a colon.
    if fs::write(&file, "literal\n").is_err() {
        return;
    }
    let (mut app, _) = app_with_config(&dir);
    let arg = file.display().to_string();
    let cli = <crate::cli::Cli as clap::Parser>::parse_from(["vix", arg.as_str()]);

    app.start(&cli).unwrap();

    let tab = app.editor.active_tab().unwrap();
    assert_eq!(canonical(tab.path.as_deref()), canonical(Some(&file)));
    assert_eq!(tab.text(), "literal\n");
    fs::remove_dir_all(&dir).ok();
}
