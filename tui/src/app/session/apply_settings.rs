//! Putting loaded settings into effect: every value the running editor keeps a
//! copy of is applied again, and the theme is read again from its file when
//! asked, keeping the colors in use when that file is broken (T1128).

use crate::app::{App, Visible};
use crate::settings::Settings;

impl App {
    /// Install `new` as the live settings and re-resolve what was derived from them at startup
    /// (T626): theme, keymap, locale and time zone, each only when its setting changed from `old`
    /// (theme and locale are process-global), the open-size limit (`large_file_mb`), read-only
    /// path globs and the Org TODO keywords, then rebuild the menus.
    pub(in crate::app) fn apply_settings(&mut self, old: &Settings, new: Settings) {
        self.apply_settings_with(old, new, false);
    }

    /// [`App::apply_settings`]; with `reread_theme`, the theme is applied again
    /// from its file even when its name did not change (T1128).
    pub(in crate::app) fn apply_settings_with(
        &mut self,
        old: &Settings,
        new: Settings,
        reread_theme: bool,
    ) {
        self.settings = new;
        self.org_apply_settings();
        self.apply_editor_settings(old);
        self.apply_layout_settings(old);
        self.apply_lsp_settings(old);
        // The editor keeps its own copies of these two (T847).
        self.editor.max_text_bytes = Self::max_text_bytes(&self.settings, self.open_thresholds);
        if old.editor_behavior.read_only_paths != self.settings.editor_behavior.read_only_paths {
            self.editor.read_only_paths =
                vix_fileops::PathPatterns::new(&self.settings.editor_behavior.read_only_paths);
        }
        let themes = Self::available_custom_themes();
        let wanted = Self::effective_theme(&self.settings);
        if (reread_theme || Self::effective_theme(old) != wanted)
            && !self.keep_colors_for_broken_theme(&wanted)
        {
            Self::apply_saved_theme_from(&wanted, &themes);
            self.editor.refresh_theme();
            self.theme_preview = None;
        }
        if old.keymap != self.settings.keymap {
            self.validate_keymap();
            self.reset_keymap_modes();
        }
        if old.locale != self.settings.locale
            && let Some(loc) = crate::locale_model::by_code(&self.settings.locale)
        {
            rust_i18n::set_locale(loc.code);
            self.relocalize_scripts();
        }
        if old.time_zone != self.settings.time_zone {
            let _ = crate::time_zone_model::set_active(&self.settings.time_zone);
        }
        if old.clipboard_provider != self.settings.clipboard_provider {
            crate::clipboard::configure(
                crate::clipboard::Provider::parse(&self.settings.clipboard_provider),
                crate::clipboard::Environment::current(),
            );
        }
        crate::menu::set_theme_names(crate::theme_model::theme_names(&themes));
        crate::menu::set_action_filter(crate::capability::is_available);
    }

    /// The panels and menus whose settings changed. A panel whose setting
    /// did not change keeps what the View menu made of it.
    fn apply_layout_settings(&mut self, old: &Settings) {
        let new = &self.settings;
        let panels = [
            (
                Visible::EXPLORER,
                old.panels.show_explorer,
                new.panels.show_explorer,
            ),
            (
                Visible::MESSAGES,
                old.panels.show_messages,
                new.panels.show_messages,
            ),
            (
                Visible::BOTTOM_DOCK,
                old.panels.show_bottom_dock,
                new.panels.show_bottom_dock,
            ),
            (
                Visible::STATUS_BAR,
                old.secondary_panels.show_status_bar,
                new.secondary_panels.show_status_bar,
            ),
            (
                Visible::BREADCRUMBS,
                old.secondary_panels.show_breadcrumbs,
                new.secondary_panels.show_breadcrumbs,
            ),
            (
                Visible::SCROLLBAR,
                old.viewport.show_scrollbar,
                new.viewport.show_scrollbar,
            ),
        ];
        for (panel, was, shown) in panels {
            if was != shown {
                self.visible.set(panel, shown);
            }
        }
        if old.ai_enabled() != self.settings.ai_enabled() {
            self.menu.ai_hidden = !self.settings.ai_enabled();
        }
    }

    /// Replace the language client when its configuration changed; open
    /// buffers are announced to the new servers as they are next synced.
    fn apply_lsp_settings(&mut self, old: &Settings) {
        if old.lsp_servers == self.settings.lsp_servers
            && old.subsystems.lsp_enabled == self.settings.subsystems.lsp_enabled
        {
            return;
        }
        self.lsp.shutdown();
        self.lsp_synced.clear();
        self.lsp = crate::lsp::Lsp::new(
            self.lsp_allowed(),
            self.settings.lsp_servers.clone(),
            &self.workspace_folders,
        );
        self.add_builtin_lsp_servers();
    }

    /// Whether a broken theme file may be the one for the theme `wanted`, so
    /// the colors in use are to stay; if so, each broken file is reported. A
    /// bundled theme's name is affected only while a user's own theme of that
    /// name is the live one.
    fn keep_colors_for_broken_theme(&mut self, wanted: &str) -> bool {
        use crate::theme_model::{broken_themes, single_color, to_json};
        let Some(dir) = Settings::themes_dir() else {
            return false;
        };
        let broken = broken_themes(&dir);
        if broken.is_empty() {
            return false;
        }
        let wanted = single_color::current_name(wanted);
        let is_wanted = |t: &crate::theme::CustomTheme| t.name.eq_ignore_ascii_case(wanted);
        if crate::theme_model::load_custom_themes(&dir)
            .iter()
            .any(is_wanted)
        {
            return false;
        }
        if let Some(bundled) = crate::app::bundled_themes().into_iter().find(is_wanted) {
            let overridden = crate::theme_model::custom().is_some_and(|live| {
                is_wanted(&live) && to_json(&live).ok() != to_json(&bundled).ok()
            });
            if !overridden {
                return false;
            }
        }
        for (path, error) in broken {
            let text = t!("msg.theme_broken", path = path.display(), error = error);
            self.messages.error(text.to_string());
        }
        true
    }
}
