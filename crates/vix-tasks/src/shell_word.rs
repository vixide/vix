//! Putting a name or path that a repository chose into a command line, so the
//! shell reads it as one word (T1142).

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

/// Whether the workspace's commands run under a POSIX shell (else `cmd.exe`).
pub(crate) fn posix() -> bool {
    vix_authority::current().shell_is_posix()
}

/// `value` in quotes. `None` when the shell cannot be given it: `cmd.exe` has
/// no quoting that holds a double quote, `%`, `!` or a line break.
pub(crate) fn quoted(posix: bool, value: &str) -> Option<String> {
    if posix {
        return Some(format!("'{}'", value.replace('\'', "'\\''")));
    }
    if value.contains(['"', '%', '!', '\r', '\n']) {
        return None;
    }
    // Backslashes before the closing quote are doubled for the program's own
    // reading of its arguments.
    let slashes: String = value.chars().rev().take_while(|&c| c == '\\').collect();
    Some(format!("\"{value}{slashes}\""))
}

/// `value` as it is when no shell reads any of it specially, else [`quoted`].
pub(crate) fn word(posix: bool, value: &str) -> Option<String> {
    let plain = !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || "_-./:@+,=".contains(c) || (!posix && c == '\\'));
    if plain {
        Some(value.to_string())
    } else {
        quoted(posix, value)
    }
}

/// A file path as an argument: one that looks like an option gets `./`.
pub(crate) fn path(posix: bool, path: &str) -> Option<String> {
    if path.starts_with('-') {
        word(posix, &format!("./{path}"))
    } else {
        word(posix, path)
    }
}

/// A task's name as an argument; `None` for one that would read as an option.
pub(crate) fn task(name: &str) -> Option<String> {
    if name.starts_with('-') {
        return None;
    }
    word(posix(), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_stay_as_they_are() {
        for value in ["build", "build:prod", "tests/a_b.py::test_x", "@scope/x"] {
            assert_eq!(word(true, value).as_deref(), Some(value));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_posix_shell_reads_the_value_back_as_one_word() {
        for value in [
            "a b",
            "it's",
            "$(echo x)",
            "a;b|c&d",
            "`x`",
            "new\nline",
            "",
        ] {
            let line = format!("printf %s {}", word(true, value).unwrap());
            let out = std::process::Command::new("sh")
                .args(["-c", &line])
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout), value);
        }
    }

    #[test]
    fn cmd_gets_double_quotes_or_nothing() {
        assert_eq!(word(false, "a & b").as_deref(), Some("\"a & b\""));
        assert_eq!(word(false, r"a b\").as_deref(), Some(r#""a b\\""#));
        for value in [r#"say "x""#, "%PATH%", "wow!", "a\nb"] {
            assert_eq!(word(false, value), None, "{value}");
        }
    }
}
