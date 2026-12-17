//! The demo workspace's `org/tasks.org` is written as Emacs Org writes it
//! (checked with Org 9.8.7: aligning its table and tags and updating its
//! cookies leaves it unchanged); these hold Vix to the same, and to what the
//! file tells a reader to try.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

/// The example file.
fn tasks() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tui/examples/demo-workspace/org/tasks.org"
    );
    std::fs::read_to_string(path).expect("tui/examples/demo-workspace/org/tasks.org")
}

/// The 0-based line of the headline whose text contains `title`.
fn line_of(text: &str, title: &str) -> usize {
    text.split('\n')
        .position(|l| l.starts_with('*') && l.contains(title))
        .expect(title)
}

#[test]
fn the_cookies_and_tags_are_already_as_vix_writes_them() {
    let text = tasks();
    assert_eq!(
        vix_org::update_statistics(&text),
        text,
        "every cookie is current"
    );
    for (i, line) in text.split('\n').enumerate() {
        if line.starts_with('*') && line.ends_with(':') {
            let tags = vix_org::get_tags(&text, i).unwrap();
            assert_eq!(
                vix_org::set_tags(&text, i, &tags).as_deref(),
                Some(text.as_str()),
                "{line}"
            );
        }
    }
}

#[test]
fn cycling_follows_the_files_keywords_and_the_repeater_repeats() {
    let text = tasks();
    let at = line_of(&text, "Water the plants");
    // TODO, NEXT, WAITING, then done: the repeater moves the date a week.
    let mut now = text;
    for _ in 0..3 {
        now = vix_org::cycle_todo_at(&now, at, "2026-12-17 Thu 09:00").unwrap();
    }
    let lines: Vec<&str> = now.split('\n').collect();
    assert!(
        lines[at].starts_with("* TODO Water the plants"),
        "{}",
        lines[at]
    );
    assert_eq!(lines[at + 1], "SCHEDULED: <2026-12-24 Thu +1w>");
    assert!(
        now.contains("- State \"DONE\"       from \"WAITING\""),
        "{now}"
    );
}
