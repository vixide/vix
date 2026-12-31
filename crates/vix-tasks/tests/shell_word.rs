//! Quoting repository-chosen names for the shell (T1142). Here rather than in
//! `src/` because a test runs `sh`, and `tui/tests/spawn_sites.rs` keeps
//! child processes out of `src/`. The module is private, so it is compiled
//! into this test.

#[path = "../src/shell_word.rs"]
mod quoting;

use quoting::{path, task, word};

#[test]
fn an_option_like_path_or_task_cannot_become_an_option() {
    assert_eq!(path(true, "-rf").as_deref(), Some("./-rf"));
    assert_eq!(task("--version"), None);
    assert_eq!(task("build").as_deref(), Some("build"));
}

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
