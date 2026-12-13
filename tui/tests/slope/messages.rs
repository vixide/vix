//! Drawing a frame with the Messages dock open costs the same with 2,000
//! messages as with 16,000: a long session's messages must not slow every
//! frame down.

use super::{Class, check};
use ratatui::{Terminal, backend::TestBackend};
use vix::app::App;
use vix::settings::Settings;

/// An app with `n` messages and the Messages dock shown.
fn with_messages(n: usize) -> App {
    let scratch = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-slope-messages-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).expect("scratch directory");
    let mut settings = Settings::default();
    settings.panels.show_messages = true;
    let mut app = App::new(scratch, settings);
    for i in 0..n {
        app.messages
            .info(format!("message {i}: something happened in a long session"));
    }
    app
}

#[test]
fn a_frame_does_not_slow_down_as_messages_pile_up() {
    let verdict = check("messages dock", Class::Constant, 2_000, |n| {
        let mut app = with_messages(n);
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).expect("test terminal");
        move || {
            for _ in 0..20 {
                terminal.draw(|f| vix::ui::draw(&mut app, f)).expect("draw");
            }
        }
    });
    if let Err(e) = verdict {
        panic!("{e}");
    }
}
