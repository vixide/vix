//! The demo workspace's `org/draft.org` (T1017): its prose counts and word
//! goals are what the File Information panel shows for it.

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

#[test]
fn the_demo_draft_counts_prose_against_its_goals() -> Result {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tui/examples/demo-workspace/org/draft.org"
    );
    let text = std::fs::read_to_string(path)?;
    let lines: Vec<&str> = text.split('\n').collect();
    let at = |title: &str| {
        lines
            .iter()
            .position(|l| l.starts_with(title))
            .ok_or(format!("no heading {title}"))
    };
    let (first, second) = (at("* Plain")?, at("* What")?);
    assert_eq!(vix_org::file_word_goal(&text), Some(300));
    assert_eq!(vix_org::heading_word_goal(&text, first + 5), Some(120));
    assert_eq!(vix_org::heading_word_goal(&text, second + 5), Some(80));
    // Neither the comment, the table nor the source block is prose.
    let count = vix_org::prose_count(&text);
    let without = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with('|') && !l.starts_with("echo"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        count,
        vix_org::prose_count(&without),
        "excluded parts add nothing"
    );
    assert!(
        count.words > 80 && count.words < 300,
        "short of the file's goal: {count:?}"
    );
    Ok(())
}
