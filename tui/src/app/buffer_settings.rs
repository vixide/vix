//! The settings each buffer keeps a copy of: indent and display, from the
//! settings, the language's overrides (T627), `.editorconfig` and modelines.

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

use std::path::Path;

use super::App;
use crate::editor::Flags;
use crate::editor_core::code::LineEnding;
use crate::settings::Settings;

impl App {
    /// Put changed editor settings into effect (T1141): the flags and indent
    /// new buffers start with, and every open buffer's own copies. Nothing is
    /// touched when none of them changed, so a buffer keeps what it has.
    pub(super) fn apply_editor_settings(&mut self, old: &Settings) {
        let new = &self.settings;
        if old.indent_string() == new.indent_string()
            && display_flags(old) == display_flags(new)
            && old.languages == new.languages
            && old.typing.auto_pair == new.typing.auto_pair
            && old.typing.editorconfig == new.typing.editorconfig
            && old.editor_visual.rainbow_brackets == new.editor_visual.rainbow_brackets
            && old.prose.prose_soft_wrap == new.prose.prose_soft_wrap
        {
            return;
        }
        let flags = display_flags(new);
        self.editor
            .flags
            .remove(display_flags_mask().difference(flags));
        self.editor.flags.insert(flags);
        self.editor.indent = new.indent_string();
        let auto_pair = new.typing.auto_pair;
        let rainbow = new.editor_visual.rainbow_brackets;
        let indent = new.indent_string();
        for tab in &mut self.editor.tabs {
            tab.editor.set_indent(Some(indent.clone()));
            tab.editor
                .show_line_numbers(flags.contains(Flags::LINE_NUMBERS));
            tab.editor
                .set_relative_line_numbers(flags.contains(Flags::RELATIVE_LINE_NUMBERS));
            tab.editor
                .show_whitespace(flags.contains(Flags::SHOW_WHITESPACE));
            tab.editor.set_soft_wrap(flags.contains(Flags::SOFT_WRAP));
            tab.editor.set_auto_pair(auto_pair);
            tab.editor.set_rainbow_brackets(rainbow);
        }
        // What each buffer's language, `.editorconfig` and modeline say wins.
        let active = self.editor.active;
        for index in 0..self.editor.tabs.len() {
            self.editor.active = index;
            let path = self.editor.tabs.get(index).and_then(|t| t.path.clone());
            self.apply_editorconfig_indent(path.as_deref().unwrap_or(Path::new("")));
        }
        self.editor.active = active;
    }

    /// Apply the active tab's per-buffer settings: its language's overrides
    /// (T627) for indent and display, then the `.editorconfig` indent
    /// (style/size) for `path`, when `EditorConfig` support is enabled and
    /// the file's config specifies one.
    pub(super) fn apply_editorconfig_indent(&mut self, path: &Path) {
        let settings = self.buffer_settings();
        let auto_pair = settings.typing.auto_pair;
        let rainbow = settings.editor_visual.rainbow_brackets;
        let relative = settings.gutter.relative_line_numbers;
        // Only a language override touches indent and display: otherwise the
        // tab keeps what the editor gave it (and any View toggle since).
        let language = matches!(settings, std::borrow::Cow::Owned(_)).then(|| {
            (
                settings.indent_string(),
                settings.gutter.line_numbers,
                settings.gutter.show_whitespace,
                settings.editor_visual.soft_wrap,
            )
        });
        let prose_wrap = settings.prose.prose_soft_wrap;
        drop(settings);
        let modeline = self.active_modeline();
        let ec_indent = self
            .settings
            .typing
            .editorconfig
            .then(|| crate::editorconfig::resolve(path).indent_string())
            .flatten();
        let ending = self.editorconfig_line_ending(path);
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        tab.editor.set_preferred_line_ending(ending);
        tab.editor.set_auto_pair(auto_pair);
        tab.editor.set_rainbow_brackets(rainbow);
        tab.editor.set_relative_line_numbers(relative);
        if let Some((indent, numbers, whitespace, wrap)) = language {
            tab.editor.set_indent(Some(indent));
            tab.editor.show_line_numbers(numbers);
            tab.editor.show_whitespace(whitespace);
            tab.editor.set_soft_wrap(wrap);
        } else if prose_wrap && matches!(tab.editor.code_ref().lang(), "markdown" | "org") {
            // Prose reads better wrapped than scrolled sideways.
            tab.editor.set_soft_wrap(true);
        }
        if let Some(indent) = ec_indent {
            tab.editor.set_indent(Some(indent));
        }
        // The file's own modelines win over its .editorconfig.
        if let Some(indent) = modeline.indent_string() {
            tab.editor.set_indent(Some(indent));
        }
        if let Some(wrap) = modeline.soft_wrap {
            tab.editor.set_soft_wrap(wrap);
        }
    }

    /// The `.editorconfig` `end_of_line` for `path`, when `EditorConfig`
    /// support is on and the file's config names one (T1123).
    pub(super) fn editorconfig_line_ending(&self, path: &Path) -> Option<LineEnding> {
        self.settings
            .typing
            .editorconfig
            .then(|| crate::editorconfig::end_of_line(path))
            .flatten()
            .and_then(LineEnding::from_break)
    }
}

/// The editor-wide display flags `settings` asks for.
fn display_flags(settings: &Settings) -> Flags {
    let mut flags = Flags::empty();
    flags.set(Flags::LINE_NUMBERS, settings.gutter.line_numbers);
    flags.set(
        Flags::RELATIVE_LINE_NUMBERS,
        settings.gutter.relative_line_numbers,
    );
    flags.set(Flags::SHOW_WHITESPACE, settings.gutter.show_whitespace);
    flags.set(Flags::SOFT_WRAP, settings.editor_visual.soft_wrap);
    flags
}

/// Every flag [`display_flags`] decides.
fn display_flags_mask() -> Flags {
    Flags::LINE_NUMBERS | Flags::RELATIVE_LINE_NUMBERS | Flags::SHOW_WHITESPACE | Flags::SOFT_WRAP
}
