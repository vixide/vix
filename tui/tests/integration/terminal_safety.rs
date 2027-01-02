//! Nothing in an opened workspace reaches the terminal as a control character.
//!
//! A terminal answers some control sequences by sending bytes on its input,
//! which arrive as key presses (the primitive behind Vim's
//! GHSA-f7c2-f595-5frh). So no file, file name or search hit may put a control
//! character into a screen cell. Spec: `spec/security`.

use super::common::*;
use ratatui::{Terminal, backend::TestBackend};

/// `ESC`, C1 and other controls in the sequences that make a terminal reply,
/// set its title or write its clipboard. `MARK` shows the text was drawn.
const HOSTILE: &str = "MARK \x1b[6n \u{9b}6n \u{9d}52;c;?\x07 \u{90}$qm\u{9c} \x1bP$qm\x1b\\ \x05 \u{9a} \x1b]0;t\x07 \x1b[>c \x7f end";

/// Draw `app`, fail on any cell holding a control character, and return the text.
fn checked_screen(app: &mut App, what: &str) -> String {
    let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal.draw(|f| vix::ui::draw(app, f)).unwrap();
    let cells = terminal.backend().buffer().content();
    for (i, cell) in cells.iter().enumerate() {
        assert!(
            !cell.symbol().chars().any(char::is_control),
            "{what}: cell {i} holds {:?}",
            cell.symbol()
        );
    }
    cells.iter().map(ratatui::buffer::Cell::symbol).collect()
}

#[test]
fn hostile_files_put_no_control_character_on_screen() {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-test-terminal-safety-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let files = [
        ("plain.txt", format!("{HOSTILE}\n")),
        ("code.rs", format!("// {HOSTILE}\nfn main() {{}}\n")),
        ("doc.md", format!("# {HOSTILE}\n\n- {HOSTILE}\n")),
        ("notes.org", format!("#+TITLE: {HOSTILE}\n* {HOSTILE}\n")),
        ("data.csv", format!("a,b\n\"{HOSTILE}\",2\n")),
        // A file name is repository content too; Windows refuses this one.
        #[cfg(unix)]
        ("MARK\x1b[6n\u{9b}6n.txt", format!("{HOSTILE}\n")),
    ];
    for (name, text) in &files {
        fs::write(dir.join(name), text).unwrap();
    }
    let mut app = app_at(&dir);
    for (name, _) in &files {
        app.open_initial(&dir.join(name));
        let screen = checked_screen(&mut app, name);
        assert!(screen.contains("MARK"), "{name:?} was not drawn");
        app.run_action("view.soft_wrap");
        checked_screen(&mut app, name);
        app.run_action("view.soft_wrap");
    }
    let _ = fs::remove_dir_all(&dir);
}
