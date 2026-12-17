//! The demo workspace's `org/tasks.org` table is aligned as Emacs Org
//! aligns it, so aligning it again in Vix changes nothing.

#![allow(clippy::expect_used, reason = "tests fail loudly on a broken fixture")]

#[test]
fn the_demo_tasks_table_is_already_aligned() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tui/examples/demo-workspace/org/tasks.org"
    );
    let text = std::fs::read_to_string(path).expect("tasks.org");
    let line = text
        .split('\n')
        .position(|l| l.starts_with("| Item"))
        .expect("the table");
    assert_eq!(
        vix_org_table::align(&text, line).as_deref(),
        Some(text.as_str())
    );
}
