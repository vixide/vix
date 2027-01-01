//! The command-line modes that do their work and exit, for a front end that is
//! not the terminal `vix` ([`crate::entry::run`] runs them itself): `--mcp`,
//! `--remote-agent`, `--doctor`, the settings bundle flags and `--plugin`.

use crate::cli::Cli;

/// Run the mode `cli` asks for, if it asks for one, and return the process's
/// exit status; `None` means the front end should go on to its window.
///
/// A failed server ends the process itself, as in the terminal `vix`.
#[must_use]
pub fn run(cli: &Cli) -> Option<i32> {
    if crate::entry::run_early_modes_with(cli, false) {
        return Some(0);
    }
    if !(cli.doctor
        || cli.export_settings.is_some()
        || cli.import_settings.is_some()
        || cli.plugin.is_some())
    {
        return None;
    }
    // As in the terminal: a configuration that does not load is the defaults.
    let settings = crate::settings::Settings::try_load().unwrap_or_default();
    rust_i18n::set_locale(cli.locale.as_deref().unwrap_or(&settings.locale));
    if let Some(ok) = crate::entry::run_post_settings_modes(cli, &settings) {
        return Some(i32::from(!ok));
    }
    let args = cli.plugin.as_ref()?;
    Some(i32::from(!crate::entry::run_plugin_command_report(args)))
}
