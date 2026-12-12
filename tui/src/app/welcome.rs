//! The welcome panel and the first message a new session shows, which
//! names the keys of the active keymap rather than one keymap's (T994).

use super::{App, Messages, WelcomePanel};

impl App {
    /// Open the welcome panel with the localized welcome text.
    pub(super) fn open_welcome(&mut self) {
        self.welcome = Some(WelcomePanel::open(self.welcome_lines()));
    }

    /// The welcome text from the i18n catalog for the active keymap, split
    /// into lines.
    pub(super) fn welcome_lines(&self) -> Vec<String> {
        body(&self.settings.keymap)
            .lines()
            .map(|line| line.trim_end().to_string())
            .collect()
    }
}

/// How a person reaches `action` in `keymap`: its key (a chord or leader
/// sequence included), or, when the keymap binds none, its menu path
/// (`File → Save` in Vi), so the text never names another keymap's key.
fn reach(keymap: &str, action: &str) -> String {
    vix_keybindings::key_hint(keymap, action)
        .or_else(|| vix_menu::menu_path(action))
        .unwrap_or_else(|| action.to_string())
}

/// The welcome panel's text for `keymap` (T994): every key it names is that
/// keymap's, and the menu-bar mnemonic sentence is left out where the keymap
/// takes `Alt+F` for itself (Emacs's forward-word).
pub(super) fn body(keymap: &str) -> String {
    let mnemonics = if vix_keybindings::lookup(keymap, "", "A-f").is_some() {
        String::new()
    } else {
        t!("welcome.mnemonics").to_string()
    };
    t!(
        "welcome.body",
        menus = reach(keymap, "view.toggle_menu"),
        mnemonics = mnemonics,
        open = reach(keymap, "file.open"),
        save = reach(keymap, "file.save"),
        close = reach(keymap, "file.close"),
        explorer = reach(keymap, "view.explorer"),
        focus = reach(keymap, "view.toggle_explorer_focus"),
        palette = reach(keymap, "tools.palette"),
        help = reach(keymap, "help.shortcuts")
    )
    .to_string()
}

/// Post the first messages of a session for `keymap`: [`message`], then
/// [`hint`] when the keymap has its keys.
pub(super) fn greet(messages: &mut Messages, keymap: &str) {
    messages.advice(message(keymap));
    if let Some(hint) = hint(keymap) {
        messages.info(hint);
    }
}

/// The second message: the explorer's and focus keys in `keymap`, or
/// `None` when the keymap binds either to no single key (Emacs, Vi), where
/// naming another keymap's keys would point at the wrong commands.
pub(super) fn hint(keymap: &str) -> Option<String> {
    let explorer = vix_keybindings::key_for(keymap, "view.explorer")?;
    let focus = vix_keybindings::key_for(keymap, "view.toggle_explorer_focus")?;
    Some(
        t!(
            "msg.welcome_hint",
            explorer = vix_keybindings::key_label(explorer),
            focus = vix_keybindings::key_label(focus)
        )
        .to_string(),
    )
}

/// The first message: the command palette's and help's keys in `keymap`
/// (a keymap id), or, when the keymap has no single key for the palette,
/// where to find it in the menus.
pub(super) fn message(keymap: &str) -> String {
    let help = vix_keybindings::key_hint(keymap, "help.shortcuts").unwrap_or_else(|| "F1".into());
    match vix_keybindings::key_hint(keymap, "tools.palette") {
        Some(palette) => t!("msg.welcome", palette = palette, help = help).to_string(),
        None => t!("msg.welcome_no_palette_key", help = help).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{body, hint, message};

    /// T994: each keymap's welcome names its own palette key.
    #[test]
    fn the_welcome_names_the_active_keymaps_keys() {
        assert_eq!(
            message("apple"),
            t!("msg.welcome", palette = "Ctrl+P", help = "F1").to_string()
        );
        assert_eq!(
            message("emacs"),
            t!("msg.welcome", palette = "Alt+X", help = "F1").to_string()
        );
        assert_eq!(
            message("vscode-macos"),
            t!("msg.welcome", palette = "Ctrl+Shift+P", help = "F1").to_string()
        );
        assert_eq!(
            message("vi"),
            t!("msg.welcome_no_palette_key", help = "F1").to_string()
        );
        assert_eq!(
            message("spacemacs"),
            t!("msg.welcome", palette = "SPC SPC", help = "F1").to_string(),
            "the leader sequence, not a lone Space"
        );
        assert_ne!(message("emacs"), message("apple"), "two keymaps, two keys");
    }

    /// T994: the welcome panel names each keymap's own keys, chords and
    /// leader sequences, a menu path where the keymap has no key, and the
    /// Alt mnemonics only where Alt+F reaches the menu bar.
    #[test]
    fn the_welcome_panel_names_the_active_keymaps_keys() {
        let mnemonics = t!("welcome.mnemonics").to_string();
        let apple = body("apple");
        for key in [
            "Ctrl+O", "Ctrl+S", "Ctrl+W", "Ctrl+B", "Ctrl+E", "Ctrl+P", "F10", "F1",
        ] {
            assert!(apple.contains(key), "apple names {key}");
        }
        assert!(apple.contains(&mnemonics));
        let emacs = body("emacs");
        assert!(emacs.contains("Ctrl+X Ctrl+F"), "{emacs}");
        assert!(emacs.contains("Ctrl+X Ctrl+S"), "{emacs}");
        assert!(emacs.contains("Alt+X"), "{emacs}");
        assert!(
            !emacs.contains(&mnemonics),
            "Alt+F is forward-word in Emacs"
        );
        assert!(!emacs.contains("Ctrl+O"), "{emacs}");
        let vi = body("vi");
        let save = vix_menu::menu_path("file.save").expect("File → Save exists");
        assert!(vi.contains(&save), "{vi}");
        assert!(body("spacemacs").contains("SPC f f"));
        assert!(!apple.contains("%{"), "every placeholder is filled");
        assert!(!vi.contains("%{"), "every placeholder is filled");
        assert_ne!(apple, emacs, "two keymaps, two texts");
    }

    /// T994: switching the keymap from the View menu's action changes the
    /// key the welcome panel names for one action, in the same app.
    #[test]
    fn switching_keymaps_changes_the_key_the_welcome_names() {
        let mut settings = crate::settings::Settings::default();
        settings.keymap = "apple".into();
        let mut app = crate::app::cov4::app_with(&crate::app::cov4::temp("t994-switch"), settings);
        let open_line = |app: &crate::app::App| {
            app.welcome_lines()
                .into_iter()
                .find(|l| l.contains("Ctrl+O") || l.contains("Ctrl+X Ctrl+F"))
                .unwrap_or_default()
        };
        let before = open_line(&app);
        assert!(before.contains("Ctrl+O"), "{before}");
        app.run_action("view.keymap:emacs");
        assert_eq!(app.settings.keymap, "emacs");
        let after = open_line(&app);
        assert!(after.contains("Ctrl+X Ctrl+F"), "{after}");
        assert!(!after.contains("Ctrl+O"), "{after}");
    }

    /// T994: the explorer hint names the keymap's own keys, and a keymap
    /// without them gets no hint instead of another keymap's keys.
    #[test]
    fn the_explorer_hint_names_the_keymaps_keys_or_is_left_out() {
        assert_eq!(
            hint("apple"),
            Some(t!("msg.welcome_hint", explorer = "Ctrl+B", focus = "Ctrl+E").to_string())
        );
        assert!(hint("vscode-macos").is_some());
        assert_eq!(hint("emacs"), None);
        assert_eq!(hint("vi"), None);
    }
}
