//! Import Settings takes effect in the running editor and survives quitting
//! (T1141). The import writes the user's own settings file, so the scenario
//! runs in a process of its own, with its own user directories.

use std::path::Path;
use std::process::Command;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use vix::app::App;
use vix::settings::Settings;

/// Set in the process that runs the scenario.
const CHILD_VAR: &str = "VIX_IMPORT_SETTINGS_CHILD";

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE).into());
}

fn body(dir: &Path) {
    assert!(vix_fileops::user_dirs::is_isolated());
    let config = Settings::config_path().unwrap();
    let mut mine = Settings::default();
    mine.tab_width = 4;
    mine.save_to(&config).unwrap();
    let mut app = App::new(dir.to_path_buf(), Settings::load_from(&config))
        .with_session_path(dir.join("session.toml"));

    let bundle = dir.join("bundle.json");
    std::fs::write(
        &bundle,
        r#"{ "format": 1, "entries": { "config.toml": "tab_width = 8\n" } }"#,
    )
    .unwrap();
    app.run_action("vix.import_settings");
    for c in bundle.display().to_string().chars() {
        press(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);

    assert_eq!(app.settings.tab_width, 8, "the import is in effect");
    app.on_exit();
    assert_eq!(Settings::load_from(&config).tab_width, 8, "and it stays");
}

#[test]
fn imported_settings_apply_at_once_and_survive_quitting() {
    if let Some(dir) = std::env::var_os(CHILD_VAR) {
        body(Path::new(&dir));
        return;
    }
    let base = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-import-settings-{}", std::process::id()));
    let home = base.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let name = "imported_settings_apply_at_once_and_survive_quitting";
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &crate::test_path(module_path!(), name),
            "--test-threads=1",
        ])
        .current_dir(&home)
        .env(CHILD_VAR, &home)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", base.join("config"))
        .env("APPDATA", base.join("config"))
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&base);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{stderr}"
    );
}
