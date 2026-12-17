//! What to say when a Jupyter kernel cannot start (T997, rule 3 of
//! `spec/external-programs`).

use std::path::Path;

use vix_jupyter::LaunchError;
use vix_jupyter::core::KernelSpec;

/// The message for kernel `spec` failing to start with `e`. A kernel program
/// that is not installed is named, where the error said only "No such file
/// or directory": a bare name not on `PATH`, or a path that is no file.
pub(super) fn failed(spec: &KernelSpec, e: &LaunchError) -> String {
    let missing = match e {
        LaunchError::Spawn(io) if io.kind() == std::io::ErrorKind::NotFound => {
            spec.argv.first().filter(|program| !found(program))
        }
        _ => None,
    };
    let error = missing.map_or_else(
        || e.to_string(),
        |program| t!("msg.program_not_installed", program = program).to_string(),
    );
    t!(
        "msg.jupyter_start_failed",
        name = spec.display_name,
        error = error
    )
    .to_string()
}

/// Whether `program` can be run here: a path that is a file, or a bare
/// name on `PATH`.
fn found(program: &str) -> bool {
    let path = Path::new(program);
    if path.components().count() > 1 {
        path.is_file()
    } else {
        vix_fileops::which_on_path(program).is_some()
    }
}
