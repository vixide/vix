//! The terminal front end's scripted session (T1037; `spec/test`,
//! "Scripted sessions"): `vix --script FILE` builds the same App the
//! terminal loop does and plays the script against it on an offscreen
//! screen of `--size` cells (ratatui's `TestBackend`), so it needs no
//! terminal: CI, an agent or a test runs it with nothing attached. Each step
//! runs the App's own handlers, then [`App::tick`] and [`crate::ui::draw`],
//! the calls the terminal loop makes, before the next step starts.
//!
//! A scripted session does not opt into the system clipboard, the OS
//! keyring or the crash-report hook, never queries a terminal, and with
//! `--config-dir` never touches the user's folders.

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

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use vix_input::KeyEvent;

use super::player::{Host, play};
use super::script::parse;
use crate::app::{App, AppFlags};
use crate::cli::{Cli, Options, ScreenSize};
use crate::settings::Settings;

/// The exit status of a script whose steps all passed.
pub const EXIT_PASSED: i32 = 0;

/// The exit status of a script with a failed step (or an App that could
/// not start).
pub const EXIT_FAILED: i32 = 1;

/// The exit status of a script that cannot be read or parsed.
pub const EXIT_BAD_SCRIPT: i32 = 2;

/// An App on an offscreen screen: the terminal front end's [`Host`].
pub struct Headless {
    /// The App being driven.
    app: App,
    /// The offscreen screen it draws on.
    term: Terminal<TestBackend>,
    /// The screen's size.
    size: ScreenSize,
}

impl Headless {
    /// Put `app` on an offscreen screen of `size` and draw its first frame.
    ///
    /// # Errors
    ///
    /// None today: an offscreen screen cannot fail. The `Result` matches
    /// [`Host::frame`].
    pub fn new(app: App, size: ScreenSize) -> Result<Headless, String> {
        let Ok(term) = Terminal::new(TestBackend::new(size.width, size.height));
        let mut host = Headless { app, term, size };
        host.frame()?;
        Ok(host)
    }

    /// The App.
    #[must_use]
    pub fn app(&self) -> &App {
        &self.app
    }

    /// The App, to change.
    pub fn app_mut(&mut self) -> &mut App {
        &mut self.app
    }

    /// Take the App back.
    #[must_use]
    pub fn into_app(self) -> App {
        self.app
    }
}

impl Host for Headless {
    fn press(&mut self, key: KeyEvent) {
        self.app.on_key(key);
    }

    fn run_action(&mut self, id: &str) -> bool {
        if !known_action(id) {
            return false;
        }
        self.app.run_action(id);
        true
    }

    fn quit(&mut self) {
        self.app.run_action("file.quit");
    }

    fn ended(&self) -> bool {
        self.app.flags.contains(AppFlags::SHOULD_QUIT)
    }

    fn frame(&mut self) -> Result<(), String> {
        self.app.tick();
        let app = &mut self.app;
        // An offscreen screen cannot fail to draw.
        let Ok(_) = self.term.draw(|frame| crate::ui::draw(app, frame));
        // There is no shell to suspend to.
        self.app.flags.remove(AppFlags::SUSPEND_REQUESTED);
        Ok(())
    }

    fn screen(&self) -> String {
        let buffer = self.term.backend().buffer();
        buffer
            .content()
            .chunks(usize::from(self.size.width).max(1))
            .map(|row| {
                let text: String = row.iter().map(ratatui::buffer::Cell::symbol).collect();
                text.trim_end().to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn state(&self) -> String {
        self.app
            .script_state_json(self.size.width, self.size.height)
    }

    fn idle(&mut self, at_most: Duration) {
        std::thread::sleep(at_most.min(self.app.poll_interval()));
    }
}

/// Whether `id` is an action id [`App::run_action`] knows: a menu item's,
/// one in `vix-action-catalog` (plain or with a dynamic suffix), or a
/// command palette entry's.
#[must_use]
pub fn known_action(id: &str) -> bool {
    /// Whether a menu item (at any depth) runs `id`.
    fn in_menu(items: &[crate::menu::Item], id: &str) -> bool {
        items
            .iter()
            .any(|it| it.submenu.map_or(it.action == id, |sub| in_menu(sub, id)))
    }
    !id.is_empty()
        && (crate::menu::menus().iter().any(|m| in_menu(m.items, id))
            || vix_action_catalog::title_key(id).is_some()
            || vix_action_catalog::dynamic_title_key(id).is_some()
            || crate::palette::COMMANDS.iter().any(|(_, a)| *a == id)
            || vix_action_catalog::dispatch_scan::DYNAMIC_PREFIXES
                .iter()
                .any(|p| id.len() > p.len() && id.starts_with(p)))
}

/// `vix --script`: play [`Options::script`] (at [`Options::size`], else
/// [`ScreenSize::DEFAULT`]) and return [`run_script`]'s exit status and
/// stderr report, which the `vix` entry point prints; `None` (nothing done)
/// without a script.
pub fn run_cli(cli: &mut Cli, options: &Options) -> Option<(i32, String)> {
    let path = options.script.as_ref()?;
    Some(run_script(
        cli,
        path,
        options.size.unwrap_or(ScreenSize::DEFAULT),
    ))
}

/// Play the script at `path` against a new App started from `cli`, on a
/// screen of `size`: the exit status ([`EXIT_PASSED`], [`EXIT_FAILED`],
/// [`EXIT_BAD_SCRIPT`]) and what to print on stderr (empty when it
/// passed): `FILE:LINE: message`, then the last screen, each row after
/// `| `.
pub fn run_script(cli: &mut Cli, path: &Path, size: ScreenSize) -> (i32, String) {
    let shown = path.display();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            let message = t!("msg.script_unreadable", error = e);
            return (EXIT_BAD_SCRIPT, format!("{shown}: {message}\n"));
        }
    };
    let script = match parse(&text) {
        Ok(script) => script,
        Err(e) => return (EXIT_BAD_SCRIPT, format!("{shown}:{}: {}\n", e.line, e.kind)),
    };
    let base = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let started = catch_unwind(AssertUnwindSafe(|| start_app(cli, size)));
    let mut host = match started {
        Ok(Ok(host)) => host,
        Ok(Err(e)) => return (EXIT_FAILED, format!("{shown}: {e}\n")),
        Err(_) => {
            let message = t!("msg.script_panic", message = "");
            return (EXIT_FAILED, format!("{shown}: {message}\n"));
        }
    };
    let outcome = play(&script, &mut host, &base);
    let screen = host.screen();
    let mut app = host.into_app();
    let _ = catch_unwind(AssertUnwindSafe(|| app.on_exit()));
    match outcome {
        Ok(()) => (EXIT_PASSED, String::new()),
        Err(failure) => {
            let mut report = format!("{shown}:{}: {}\n", failure.line, failure.kind);
            for row in screen.lines() {
                report.push_str("| ");
                report.push_str(row);
                report.push('\n');
            }
            (EXIT_FAILED, report)
        }
    }
}

/// Load the settings, set the locale, build the App for the workspace
/// `cli` names, start it as the terminal front end does, and draw its first
/// frame.
fn start_app(cli: &mut Cli, size: ScreenSize) -> Result<Headless, String> {
    let (settings, load_error) = match Settings::try_load() {
        Ok(settings) => (settings, None),
        Err(e) => (Settings::default(), Some(e.to_string())),
    };
    let locale = cli
        .locale
        .clone()
        .unwrap_or_else(|| settings.locale.clone());
    rust_i18n::set_locale(&locale);
    let root = cli
        .take_workspace_dir()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let mut app = App::new(root, settings);
    app.notice_interrupted_saves();
    if let Some(e) = load_error {
        app.warn_settings_load_failed(&e);
    }
    app.start(cli).map_err(|e| e.to_string())?;
    Headless::new(app, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::player::{Failure, FailureKind};
    use crate::test_scratch::Scratch;

    fn host(dir: &Path) -> Headless {
        let app = App::new(dir.to_path_buf(), Settings::default())
            .with_session_path(dir.join("session.toml"));
        Headless::new(
            app,
            ScreenSize {
                width: 90,
                height: 24,
            },
        )
        .unwrap()
    }

    #[test]
    fn a_script_drives_the_real_app_and_reads_its_screen_and_state() {
        let scratch = Scratch::new("play-app");
        let dir = scratch.path();
        let mut h = host(dir);
        assert_eq!(h.screen().lines().count(), 24);
        let script = parse(
            "type \"one\\ntwo\"\nwait-for two\nscreenshot out/screen.txt\nstate out/state.json\n",
        )
        .unwrap();
        play(&script, &mut h, dir).unwrap();
        let tab = h.app().editor.active_tab().unwrap();
        assert_eq!(tab.editor.get_content(), "one\ntwo");
        let screen = std::fs::read_to_string(dir.join("out/screen.txt")).unwrap();
        assert!(screen.lines().any(|l| l.contains("two")), "{screen}");
        assert!(
            screen.lines().all(|l| l == l.trim_end()),
            "rows are trimmed"
        );
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("out/state.json")).unwrap())
                .unwrap();
        assert_eq!(state["version"], crate::app::script_state::STATE_VERSION);
        assert_eq!(state["size"]["width"], 90);
        assert_eq!(state["cursor"]["line"], 2);
        assert_eq!(state["cursor"]["column"], 4);
        assert_eq!(state["tabs"][0]["dirty"], true);
        assert_eq!(state["focus"], "editor");
        assert_eq!(state["prompt"], serde_json::Value::Null);

        // An action that opens a prompt shows in the state.
        play(
            &parse("action file.open_path\ntype x").unwrap(),
            &mut h,
            dir,
        )
        .unwrap();
        let state: serde_json::Value = serde_json::from_str(&h.state()).unwrap();
        assert_eq!(state["prompt"]["kind"], "open");
        assert_eq!(state["prompt"]["input"], "x");
        assert!(
            state["overlays"]
                .as_array()
                .unwrap()
                .contains(&"prompt".into())
        );
        play(&parse("key esc").unwrap(), &mut h, dir).unwrap();

        // Quitting with an unsaved buffer asks first, so `quit` fails …
        let e = play(&parse("quit").unwrap(), &mut h, dir).unwrap_err();
        assert_eq!(
            e,
            Failure {
                line: 1,
                kind: FailureKind::QuitRefused
            }
        );
        // … and quitting a clean session ends it.
        let mut h = host(dir);
        play(&parse("quit").unwrap(), &mut h, dir).unwrap();
        assert!(h.ended());
        let e = play(&parse("type x").unwrap(), &mut h, dir).unwrap_err();
        assert_eq!(e.kind, FailureKind::Ended);
        h.app_mut().on_exit();
    }

    #[test]
    fn only_known_action_ids_run() {
        for id in ["file.save", "tools.palette", "hsplit", "view.theme:Dark"] {
            assert!(known_action(id), "{id}");
        }
        // Tools → Terminal is filtered out of the menus without the feature.
        #[cfg(feature = "terminal")]
        assert!(known_action("terminal.new"));
        for id in ["", "no.such", "view.theme:", "file.save "] {
            assert!(!known_action(id), "{id:?}");
        }
        let scratch = Scratch::new("play-unknown");
        let mut h = host(scratch.path());
        assert!(!h.run_action("no.such"));
        assert!(h.run_action("file.new"));
        h.idle(Duration::from_millis(1));
    }

    #[test]
    fn run_script_reports_unreadable_and_unparsable_scripts() {
        let scratch = Scratch::new("play-report");
        let mut cli = <Cli as clap::Parser>::parse_from(["vix"]);
        let missing = scratch.path().join("missing.script");
        let (code, report) = run_script(&mut cli, &missing, ScreenSize::DEFAULT);
        assert_eq!(code, EXIT_BAD_SCRIPT);
        assert!(
            report.starts_with(&format!("{}: ", missing.display())),
            "{report}"
        );
        let bad = scratch.path().join("bad.script");
        std::fs::write(&bad, "\nbogus\n").unwrap();
        let (code, report) = run_script(&mut cli, &bad, ScreenSize::DEFAULT);
        assert_eq!(code, EXIT_BAD_SCRIPT);
        assert!(
            report.starts_with(&format!("{}:2: ", bad.display())),
            "{report}"
        );
        assert_eq!(
            run_cli(&mut cli, &Options::default()),
            None,
            "no script, nothing done"
        );
    }
}
