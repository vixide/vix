//! A queued MCP suggestion opens for review, a stale one is dropped, and the
//! queue empties as suggestions are taken (T1053).

use crate::app::cov4::temp;

fn queue(root: &std::path::Path, name: &str, path: &str, base: &str, text: &str) {
    let dir = root.join(crate::mcp::suggest::QUEUE_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let body = serde_json::json!({"version": 1, "path": path, "base_hash": base, "text": text});
    std::fs::write(dir.join(name), body.to_string()).unwrap();
}

fn app_at(root: &std::path::Path) -> crate::app::App {
    crate::app::App::new(root.to_path_buf(), crate::settings::Settings::default())
}

#[test]
fn a_queued_suggestion_opens_for_review_and_leaves_the_queue() {
    let root = temp("mcp-intake-open");
    std::fs::write(root.join("a.txt"), "one\ntwo\n").unwrap();
    let base = vix_mcp_server::suggest::content_hash("one\ntwo\n");
    queue(&root, "1-x.json", "a.txt", &base, "one\nTWO\n");
    let mut app = app_at(&root);
    app.mcp_take_suggestion();
    assert!(
        app.ai_diff.is_some(),
        "the suggestion opened for review: {}",
        app.status
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "one\ntwo\n",
        "nothing written"
    );
    assert_eq!(
        std::fs::read_dir(root.join(crate::mcp::suggest::QUEUE_DIR))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn a_stale_suggestion_is_dropped_with_a_note() {
    let root = temp("mcp-intake-stale");
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    queue(&root, "1-x.json", "a.txt", "0000000000000000", "x\n");
    let mut app = app_at(&root);
    app.mcp_take_suggestion();
    assert!(app.ai_diff.is_none());
    assert!(app.status.contains("a.txt"), "{}", app.status);
    assert_eq!(
        std::fs::read_dir(root.join(crate::mcp::suggest::QUEUE_DIR))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn one_review_at_a_time_and_nothing_without_a_queue() {
    let root = temp("mcp-intake-one");
    let mut app = app_at(&root);
    app.mcp_take_suggestion(); // no queue folder: nothing happens
    assert!(app.ai_diff.is_none());
    std::fs::write(root.join("a.txt"), "a\n").unwrap();
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    queue(
        &root,
        "1-a.json",
        "a.txt",
        &vix_mcp_server::suggest::content_hash("a\n"),
        "A\n",
    );
    queue(
        &root,
        "2-b.json",
        "b.txt",
        &vix_mcp_server::suggest::content_hash("b\n"),
        "B\n",
    );
    app.mcp_take_suggestion();
    app.mcp_take_suggestion(); // a review is open: the second waits
    assert!(app.ai_diff.is_some());
    assert_eq!(
        std::fs::read_dir(root.join(crate::mcp::suggest::QUEUE_DIR))
            .unwrap()
            .count(),
        1
    );
}
