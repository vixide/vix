//! Reload Settings reads the theme in use again (T1128). The live theme is
//! process-global and every `App::new` writes it, so the scenario runs in a
//! process of its own, as `menu_bar_locale` does.

use std::path::Path;
use std::process::Command;

use ratatui::style::Color;
use vix::app::App;
use vix::settings::Settings;
use vix::theme::{Region, region_fg};

/// Set in the process that runs the scenario.
const CHILD_VAR: &str = "VIX_THEME_RELOAD_CHILD";

/// A theme called `name` whose editor text is `[red, 2, 3]`.
fn theme_json(name: &str, red: u8) -> String {
    format!(r#"{{ "name": "{name}", "editor": {{ "foreground": [{red}, 2, 3] }} }}"#)
}

/// Write `text` to the theme file and reload.
fn reload_with(app: &mut App, file: &Path, text: &str) {
    std::fs::write(file, text).unwrap();
    app.run_action("vix.reload_settings");
}

fn editor_is(red: u8) -> bool {
    region_fg(Region::Editor) == Color::Rgb(red, 2, 3)
}

fn body(dir: &Path) {
    assert!(vix_fileops::user_dirs::is_isolated());
    let themes = Settings::themes_dir().unwrap();
    std::fs::create_dir_all(&themes).unwrap();
    let theme = themes.join("t1128-mine.json");
    let config = dir.join("config.toml");
    std::fs::write(&config, "theme = \"t1128-mine\"\n").unwrap();
    let mut app = App::new(dir.to_path_buf(), Settings::default())
        .with_session_path(dir.join("session.toml"))
        .with_settings_path(&config);

    reload_with(&mut app, &theme, &theme_json("t1128-mine", 1));
    assert!(editor_is(1), "the chosen theme applies");
    reload_with(&mut app, &theme, &theme_json("t1128-mine", 4));
    assert!(editor_is(4), "the same name, edited, applies again");

    let before = app.messages.items.len();
    reload_with(&mut app, &theme, "{ \"name\": ");
    assert!(editor_is(4), "a broken edit keeps the colors");
    assert_eq!(app.messages.items.len(), before + 1);
    let said = &app.messages.items.last().unwrap().text;
    assert!(said.contains("t1128-mine.json"), "{said}");
    reload_with(&mut app, &theme, &theme_json("t1128-mine", 5));
    assert!(editor_is(5), "a mended theme applies");

    // A user theme over a bundled one of the same name, broken: the colors
    // stay rather than falling back to the bundled theme's.
    let over = themes.join("t1128-nord.json");
    std::fs::write(&config, "theme = \"Nord\"\n").unwrap();
    reload_with(&mut app, &over, &theme_json("Nord", 9));
    assert!(editor_is(9), "the override applies");
    reload_with(&mut app, &over, "{");
    assert!(editor_is(9), "a broken override keeps the colors");

    // A broken file that is not the theme in use is not this reload's news.
    std::fs::remove_file(&over).unwrap();
    std::fs::remove_file(&theme).unwrap();
    app.run_action("vix.reload_settings");
    std::fs::write(&theme, "{").unwrap();
    app.run_action("vix.reload_settings");
    let before = app.messages.items.len();
    app.run_action("vix.reload_settings");
    assert_eq!(
        app.messages.items.len(),
        before,
        "quiet for a bundled theme"
    );
}

#[test]
fn reload_settings_reads_an_edited_theme_and_keeps_colors_on_a_broken_one() {
    if let Some(dir) = std::env::var_os(CHILD_VAR) {
        body(Path::new(&dir));
        return;
    }
    let base =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-theme-reload-{}", std::process::id()));
    let (home, config) = (base.join("home"), base.join("config"));
    for dir in [&home, &config] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let name = "reload_settings_reads_an_edited_theme_and_keeps_colors_on_a_broken_one";
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &crate::test_path(module_path!(), name),
            "--test-threads=1",
        ])
        .current_dir(&home)
        .env(CHILD_VAR, &home)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &config)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("APPDATA", &config)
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
