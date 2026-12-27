//! Putting loaded settings into effect: every value the running editor keeps a
//! copy of is applied again, and the theme is read again from its file when
//! asked, keeping the colors in use when that file is broken (T1128).

use crate::app::App;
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
    pub(super) fn apply_settings_with(
        &mut self,
        old: &Settings,
        new: Settings,
        reread_theme: bool,
    ) {
        self.settings = new;
        self.org_apply_settings();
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
