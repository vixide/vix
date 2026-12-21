//! Shell integration on a [`Terminal`] (T1038): its commands, as the
//! OSC 133 marks the shell printed place them, jumping between them, and
//! selecting or copying one command's output.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use crate::{Command, CommandStatus, Selection, ShellMarks, Terminal, add_or, sub_or};

impl Terminal {
    /// Lock the marks. Taken after the parser's lock wherever both are
    /// held (the reader thread does the same), so the two never deadlock.
    fn lock_marks(&self) -> std::sync::MutexGuard<'_, ShellMarks> {
        self.marks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The commands the shell has marked that the terminal still holds,
    /// oldest first.
    #[must_use]
    pub fn commands(&self) -> Vec<Command> {
        let _parser = self.lock();
        self.lock_marks().commands().copied().collect()
    }

    /// The marks to draw beside the view: (view row, status) for each
    /// prompt on the rows shown whose command ran.
    #[must_use]
    pub fn command_marks(&self) -> Vec<(u16, CommandStatus)> {
        let parser = self.lock();
        let screen = parser.screen();
        let marks = self.lock_marks();
        let top = marks.line_of_row(screen, 0);
        let (rows, _) = screen.size();
        marks
            .commands()
            .filter_map(|c| {
                let row = u16::try_from(c.prompt.checked_sub(top)?).ok()?;
                (row < rows.get()).then_some((row, c.status()?))
            })
            .collect()
    }

    /// Scroll the view to the previous (`forward` false) or next command
    /// that ran, from the one jumped to last, else from the live prompt.
    /// Past the last command the view returns to the live screen. Returns
    /// whether there was a command to go to.
    pub fn jump_command(&mut self, forward: bool) -> bool {
        let from = self.command_at;
        let target = {
            let _parser = self.lock();
            let marks = self.lock_marks();
            let mut ran = marks.commands().filter(|c| c.status().is_some());
            if forward {
                from.and_then(|from| ran.find(|c| c.prompt > from))
            } else {
                let from = from.unwrap_or(usize::MAX);
                ran.filter(|c| c.prompt < from).last()
            }
            .map(|c| c.prompt)
        };
        match target {
            Some(line) => {
                self.show_line(line);
                self.command_at = Some(line);
                true
            }
            None if forward && from.is_some() => {
                self.scroll_to_bottom();
                false
            }
            None => false,
        }
    }

    /// Select the output of the command jumped to last, else of the last
    /// command that ran, scrolling the view to its prompt. The
    /// selection is in view coordinates, so output taller than the view is
    /// selected as far as the view shows it ([`Terminal::copy_output`]
    /// copies all of it). Returns whether there was output to select.
    pub fn select_output(&mut self) -> bool {
        let Some((prompt, first, last)) = self.output_lines() else {
            return false;
        };
        self.show_line(prompt);
        let parser = self.lock();
        let screen = parser.screen();
        let (rows, cols) = screen.size();
        let marks = self.lock_marks();
        let top = marks.line_of_row(screen, 0);
        let bottom = add_or(top, usize::from(rows.get()), usize::MAX);
        let row = |line: usize| u16::try_from(sub_or(line, top, 0)).unwrap_or(u16::MAX);
        let head = row(last.min(sub_or(bottom, 1, 0)));
        let selection = Selection {
            anchor: (row(first), 0),
            head: (
                head,
                sub_or(usize::from(cols.get()), 1, 0)
                    .try_into()
                    .unwrap_or(0),
            ),
        };
        drop(marks);
        drop(parser);
        self.selection = Some(selection);
        true
    }

    /// The whole output of the command jumped to last, else of the last
    /// command that ran (as far as the scrollback still holds it), or
    /// `None` when there is none or it printed nothing.
    #[must_use]
    pub fn copy_output(&self) -> Option<String> {
        let (_, first, last) = self.output_lines()?;
        let mut parser = self.lock();
        let scrolled = self.lock_marks().scrolled();
        Some(crate::lines_text(&mut parser, scrolled, first, last))
    }

    /// The prompt line and the first and last line of the output of the
    /// command jumped to last, else of the last command that ran.
    fn output_lines(&self) -> Option<(usize, usize, usize)> {
        let parser = self.lock();
        let marks = self.lock_marks();
        let now = marks.cursor(parser.screen());
        let mut ran = marks.commands().filter(|c| c.status().is_some());
        let command = match self.command_at {
            Some(at) => ran.find(|c| c.prompt == at),
            None => ran.last(),
        }?;
        let (first, last) = command.output_lines(now)?;
        Some((command.prompt, first, last))
    }

    /// Scroll the view so absolute line `line` is its top row, or to the
    /// live screen when the line is on it.
    fn show_line(&mut self, line: usize) {
        self.selection = None;
        let mut parser = self.lock();
        let scrolled = self.lock_marks().scrolled();
        parser
            .screen_mut()
            .set_scrollback(sub_or(scrolled, line, 0));
    }
}

#[cfg(test)]
#[cfg(unix)] // its tests run `cat` on a PTY
mod tests {
    use super::*;

    impl Terminal {
        /// Feed `bytes` as if the shell printed them.
        fn feed(&self, bytes: &[u8]) {
            let mut parser = self.lock();
            self.lock_marks().process(&mut parser, bytes);
        }
    }

    /// A 4x20 terminal (a quiet `cat` on a PTY) that has shown two
    /// commands, the second failed, and a live prompt: lines 0-2 are
    /// `$ one`, `1a`, `1b`, then `$ two`, `2a` and `$ `.
    fn session() -> Terminal {
        let none: &[&str] = &[];
        let term = Terminal::open_command("cat", none, std::path::Path::new("/"), 4, 20, 100)
            .expect("cat on a PTY");
        term.feed(b"\x1b]133;A\x07$ one\r\n\x1b]133;C\x071a\r\n1b\r\n\x1b]133;D;0\x07");
        term.feed(b"\x1b]133;A\x07$ two\r\n\x1b]133;C\x072a\r\n\x1b]133;D;1\x07");
        term.feed(b"\x1b]133;A\x07$ ");
        term
    }

    #[test]
    fn the_marks_beside_the_view_are_the_prompts_on_it() {
        let term = session();
        assert_eq!(term.commands().len(), 3);
        assert_eq!(term.command_marks(), [(1, CommandStatus::Failed(1))]);
    }

    #[test]
    fn jumping_walks_the_commands_and_returns_to_the_live_screen() {
        let mut term = session();
        assert!(!term.jump_command(true), "nothing after the live prompt");
        assert!(term.jump_command(false));
        assert_eq!(term.scroll_offset(), 0, "`$ two` is on the live screen");
        assert!(term.jump_command(false));
        assert_eq!(term.scroll_offset(), 2);
        assert_eq!(term.row_text(0), "$ one");
        assert_eq!(
            term.command_marks(),
            [(0, CommandStatus::Succeeded), (3, CommandStatus::Failed(1))]
        );
        assert!(!term.jump_command(false), "nothing before the first");
        assert!(term.jump_command(true));
        assert_eq!(term.scroll_offset(), 0);
        assert!(!term.jump_command(true));
        assert_eq!(term.command_at, None);
        // Scrolling by hand starts again from the live prompt.
        term.jump_command(false);
        term.scroll_by(1);
        assert!(term.jump_command(false));
        assert_eq!(term.copy_output().as_deref(), Some("2a"));
    }

    #[test]
    fn a_commands_output_is_selected_and_copied() {
        let mut term = session();
        assert_eq!(
            term.copy_output().as_deref(),
            Some("2a"),
            "the last command"
        );
        term.jump_command(false);
        term.jump_command(false);
        assert_eq!(term.copy_output().as_deref(), Some("1a\n1b"));
        assert!(term.select_output());
        let selection = term.selection().expect("selected");
        assert_eq!(selection.ordered(), ((1, 0), (2, 19)));
        assert_eq!(term.copy_text().trim_end(), "1a\n1b");
    }

    #[test]
    fn without_marks_there_is_nothing_to_jump_to_or_copy() {
        let none: &[&str] = &[];
        let mut term = Terminal::open_command("cat", none, std::path::Path::new("/"), 4, 20, 100)
            .expect("cat on a PTY");
        term.feed(b"plain\r\n");
        assert!(!term.jump_command(false));
        assert!(!term.select_output());
        assert_eq!(term.copy_output(), None);
        assert_eq!(term.command_marks(), []);
    }

    /// Wait up to 30 s for `done` to hold of `term`'s commands.
    fn wait_for(term: &Terminal, done: impl Fn(&[Command]) -> bool) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            if done(&term.commands()) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        false
    }

    /// The integration a real zsh, bash and fish start with marks each
    /// command, read by the reader thread: the shell's own startup options
    /// and environment, a home of its own (so no one's startup files run).
    /// A shell that is not installed is skipped. Fish 4 prints its own marks
    /// and waits for the answer to its device attributes query before its
    /// first prompt; unanswered, it gives up after 10 seconds and says so.
    #[test]
    fn real_shells_started_with_the_integration_mark_their_commands() {
        use crate::integration::{Shell, prepare};
        let dir = std::env::temp_dir().join(format!("vix-t1038-shells-{}", std::process::id()));
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join(".zshrc"), "PS1='%% '\n").unwrap();
        std::fs::write(home.join(".bashrc"), "PS1='$ '\n").unwrap();
        let fish_config = home.join(".config").join("fish");
        std::fs::create_dir_all(&fish_config).unwrap();
        std::fs::write(
            fish_config.join("config.fish"),
            "set -g fish_greeting\nfunction fish_prompt; printf '$ '; end\n",
        )
        .unwrap();
        for (program, shell, answer) in [
            ("bash", Shell::Bash, "echo vix-$((6*7))\r"),
            ("zsh", Shell::Zsh, "echo vix-$((6*7))\r"),
            ("fish", Shell::Fish, "echo vix-(math '6*7')\r"),
        ] {
            let Some(path) = ["/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"]
                .iter()
                .map(|d| std::path::Path::new(d).join(program))
                .find(|p| p.is_file())
            else {
                continue;
            };
            let integration = prepare(shell, &dir.join("integration"), None).unwrap();
            let mut env = integration.env.clone();
            env.push(("HOME".into(), home.clone().into_os_string()));
            for (key, dir) in [
                ("XDG_CONFIG_HOME", ".config"),
                ("XDG_DATA_HOME", ".local/share"),
            ] {
                env.push((key.into(), home.join(dir).into_os_string()));
            }
            let mut term =
                Terminal::open_command_env(&path, &integration.args, &env, &home, 30, 60, 200)
                    .expect("a shell on a PTY");
            assert!(
                wait_for(&term, |c| !c.is_empty()),
                "{program}: no prompt mark"
            );
            term.send_bytes(b"false\r");
            assert!(
                wait_for(&term, |c| c
                    .iter()
                    .any(|c| c.status() == Some(CommandStatus::Failed(1)))),
                "{program}: {:?}",
                term.commands()
            );
            term.send_bytes(answer.as_bytes());
            assert!(
                wait_for(&term, |c| c
                    .iter()
                    .any(|c| c.status() == Some(CommandStatus::Succeeded))),
                "{program}: {:?}",
                term.commands()
            );
            assert_eq!(term.copy_output().as_deref(), Some("vix-42"), "{program}");
            let screen = term.lock().screen().contents();
            assert!(
                !screen.contains("Device Attribute"),
                "{program} waited for an answer: {screen}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_prompt_just_below_the_view_has_no_mark() {
        let none: &[&str] = &[];
        let mut term = Terminal::open_command("cat", none, std::path::Path::new("/"), 4, 20, 100)
            .expect("cat on a PTY");
        term.feed(b"\x1b]133;A\x07$ a\r\n\x1b]133;C\x07x\r\ny\r\nz\r\n\x1b]133;D;0\x07");
        term.feed(b"\x1b]133;A\x07$ b\r\n\x1b]133;C\x07o\r\n\x1b]133;D;0\x07");
        term.feed(b"\x1b]133;A\x07$ ");
        term.scroll_by(3);
        assert_eq!(term.scroll_offset(), 3);
        assert_eq!(term.row_text(0), "$ a");
        assert_eq!(
            term.command_marks(),
            [(0, CommandStatus::Succeeded)],
            "`$ b` is on row 4, below the view"
        );
    }
}
