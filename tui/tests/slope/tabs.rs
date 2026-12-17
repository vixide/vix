//! Drawing a frame and typing a key cost the same with 50 tabs open as
//! with 400: a session that keeps opening files must not slow every frame.

use super::{Class, check};
use ratatui::{Terminal, backend::TestBackend};
use vix::app::App;
use vix::settings::Settings;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

/// An app with `n` small tabs open, the last one active.
fn with_tabs(n: usize) -> App {
    let scratch =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-slope-tabs-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).expect("scratch directory");
    let mut app = App::new(scratch, Settings::default());
    for i in 0..n {
        app.editor
            .new_tab_with_content(&format!("tab {i}\nsecond line\n"));
    }
    app
}

#[test]
fn a_frame_and_a_key_do_not_slow_down_as_tabs_pile_up() {
    let verdict = check("open tabs", Class::Constant, 50, |n| {
        let mut app = with_tabs(n);
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).expect("test terminal");
        move || {
            for _ in 0..20 {
                app.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
                terminal.draw(|f| vix::ui::draw(&mut app, f)).expect("draw");
            }
        }
    });
    if let Err(e) = verdict {
        panic!("{e}");
    }
}
