//! Shell integration (T1038): the startup options and environment that make
//! zsh, bash and fish print the OSC 133 marks [`crate::ShellMarks`] reads,
//! and OSC 7 with their directory, for one terminal session.
//!
//! Nothing the user owns is edited. The scripts are written under a directory
//! Vix owns (its state directory) and handed to the shell the way it takes
//! them: zsh reads its startup files from `ZDOTDIR`, pointed at Vix's own
//! files, which load the user's own (from their `ZDOTDIR`, else `HOME`) and
//! give `ZDOTDIR` back; bash runs Vix's script with `--init-file` in place
//! of `~/.bashrc`, and the script loads `~/.bashrc` first; fish runs it with
//! `-C` after its own configuration (fish 4 prints the marks itself).

use std::ffi::{OsStr, OsString};
use std::path::Path;

/// The shells Vix knows how to integrate with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Shell {
    /// zsh.
    Zsh,
    /// bash.
    Bash,
    /// fish.
    Fish,
}

impl Shell {
    /// The shell `program` is, by its file name (`/bin/zsh`, `bash.exe`,
    /// `-zsh`); `None` for any other program.
    #[must_use]
    pub fn of(program: &OsStr) -> Option<Shell> {
        let name = Path::new(program).file_stem()?.to_str()?;
        match name.trim_start_matches('-') {
            "zsh" => Some(Shell::Zsh),
            "bash" => Some(Shell::Bash),
            "fish" => Some(Shell::Fish),
            _ => None,
        }
    }
}

/// What to add to a shell's command line and environment to integrate it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Integration {
    /// Arguments to put before any others.
    pub args: Vec<OsString>,
    /// Environment variables to set for the shell.
    pub env: Vec<(OsString, OsString)>,
}

/// The zsh files: (name written, contents).
const ZSH: &[(&str, &str)] = &[
    (".zshenv", include_str!("shell/zshenv.zsh")),
    (".zprofile", include_str!("shell/zprofile.zsh")),
    (".zshrc", include_str!("shell/zshrc.zsh")),
    ("vix-integration.zsh", include_str!("shell/integration.zsh")),
];

/// The bash script, run with `--init-file`.
const BASH: &str = include_str!("shell/integration.bash");

/// The fish script, run with `-C`.
const FISH: &str = include_str!("shell/integration.fish");

/// Write `shell`'s integration scripts under `dir` (a directory Vix owns;
/// created, owner-only on Unix) and say how to start the shell with them.
/// `zdotdir` is the user's own `ZDOTDIR`, if set, so zsh still reads the
/// user's files from there.
///
/// # Errors
/// Returns an error when the scripts cannot be written.
pub fn prepare(shell: Shell, dir: &Path, zdotdir: Option<&OsStr>) -> std::io::Result<Integration> {
    let mut out = Integration::default();
    match shell {
        Shell::Zsh => {
            let zsh = dir.join("zsh");
            create_dir(&zsh)?;
            for (name, text) in ZSH {
                write_if_changed(&zsh.join(name), text)?;
            }
            out.env.push(("ZDOTDIR".into(), zsh.into_os_string()));
            if let Some(user) = zdotdir {
                out.env
                    .push(("VIX_USER_ZDOTDIR".into(), user.to_os_string()));
            }
        }
        Shell::Bash => {
            create_dir(dir)?;
            let script = dir.join("integration.bash");
            write_if_changed(&script, BASH)?;
            out.args.push("--init-file".into());
            out.args.push(script.into_os_string());
        }
        Shell::Fish => {
            create_dir(dir)?;
            let script = dir.join("integration.fish");
            write_if_changed(&script, FISH)?;
            out.args.push("-C".into());
            let mut source = OsString::from("source ");
            source.push(fish_quote(&script.to_string_lossy()));
            out.args.push(source);
        }
    }
    Ok(out)
}

/// `text` as one single-quoted fish word.
fn fish_quote(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// Create `dir` and its parents, owner-only on Unix.
fn create_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Write `text` to `path` unless it already holds exactly that (several
/// terminals, or several Vix processes, share the files).
fn write_if_changed(path: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::read(path).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(());
    }
    // Written beside it and renamed, so a shell starting meanwhile never
    // reads half a file.
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(format!(".{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shells_are_known_by_their_file_name() {
        for (program, shell) in [
            ("/bin/zsh", Some(Shell::Zsh)),
            ("-zsh", Some(Shell::Zsh)),
            ("/usr/local/bin/bash", Some(Shell::Bash)),
            ("bash.exe", Some(Shell::Bash)),
            ("/opt/homebrew/bin/fish", Some(Shell::Fish)),
            ("/bin/sh", None),
            ("ssh", None),
            ("cmd.exe", None),
        ] {
            assert_eq!(Shell::of(OsStr::new(program)), shell, "{program}");
        }
    }

    #[test]
    fn each_shell_gets_its_scripts_and_options_and_nothing_of_the_users_is_touched() {
        let dir = std::env::temp_dir().join(format!("vix-t1038-prepare-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let zsh = prepare(Shell::Zsh, &dir, Some(OsStr::new("/home/u/zdot"))).unwrap();
        assert_eq!(zsh.args, Vec::<OsString>::new());
        assert_eq!(
            zsh.env,
            [
                ("ZDOTDIR".into(), dir.join("zsh").into_os_string()),
                ("VIX_USER_ZDOTDIR".into(), "/home/u/zdot".into()),
            ]
        );
        for (name, text) in ZSH {
            assert_eq!(
                std::fs::read_to_string(dir.join("zsh").join(name)).unwrap(),
                *text
            );
        }
        let plain = prepare(Shell::Zsh, &dir, None).unwrap();
        assert_eq!(plain.env.len(), 1, "no user ZDOTDIR to hand on");

        let bash = prepare(Shell::Bash, &dir, None).unwrap();
        assert_eq!(
            bash.args.first().map(OsString::as_os_str),
            Some(OsStr::new("--init-file"))
        );
        assert_eq!(bash.env, Vec::<(OsString, OsString)>::new());
        assert!(
            BASH.contains(". ~/.bashrc"),
            "the user's own rc file is still read"
        );

        let fish = prepare(Shell::Fish, &dir, None).unwrap();
        assert_eq!(
            fish.args.first().map(OsString::as_os_str),
            Some(OsStr::new("-C"))
        );
        let source = fish.args.get(1).unwrap().to_string_lossy().into_owned();
        assert!(
            source.starts_with("source '") && source.ends_with("integration.fish'"),
            "{source}"
        );
        // Writing again changes nothing (the files are shared).
        prepare(Shell::Bash, &dir, None).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("zsh"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0, "owner-only");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fish_word_survives_quotes_and_backslashes() {
        assert_eq!(fish_quote("/a b/c"), "'/a b/c'");
        assert_eq!(fish_quote("it's\\x"), "'it\\'s\\\\x'");
    }

    #[test]
    fn write_if_changed_replaces_different_text() {
        let dir = std::env::temp_dir().join(format!("vix-wic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f");
        write_if_changed(&path, "one").unwrap();
        write_if_changed(&path, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        write_if_changed(&path, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
