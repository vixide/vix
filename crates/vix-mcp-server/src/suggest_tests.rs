//! `suggest_edit` end to end over a fake host (T1053): a queued suggestion,
//! a stale hash, a refused path (secret, outside, host-refused) and the tool
//! absent without `with_suggestions`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{Host, HostError, Server, Table};

/// A host that refuses suggestions to `locked.txt`.
struct Fake;

impl Host for Fake {
    fn open_buffers(&self, _root: &Path) -> Vec<PathBuf> {
        Vec::new()
    }

    fn sqlite_schema(&self, _path: &Path) -> Option<Result<Vec<Table>, HostError>> {
        None
    }

    fn suggestion_refused(&self, _root: &Path, path: &Path) -> Option<String> {
        path.ends_with("locked.txt")
            .then(|| "read-only path".to_string())
    }
}

/// A workspace with `a.txt` (three lines), `locked.txt` and `.env`, and a
/// server over it (suggestions on when `suggest`), initialized.
fn server(name: &str, suggest: bool) -> (Server<Fake>, PathBuf, PathBuf) {
    let root = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-mcp-suggest-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    fs::write(root.join("locked.txt"), "x\n").unwrap();
    fs::write(root.join(".env"), "SECRET=1\n").unwrap();
    let queue = root.join(".vix/suggestions");
    let mut s = Server::new(&root, Fake, "1").unwrap();
    if suggest {
        s = s.with_suggestions(queue.clone());
    }
    s.handle(&json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {}}));
    (s, root, queue)
}

fn call(s: &mut Server<Fake>, tool: &str, args: &Value) -> Value {
    s.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}}))
        .unwrap()
}

fn hash_of(s: &mut Server<Fake>, path: &str) -> String {
    call(s, "read_buffer", &json!({"path": path}))["result"]["structuredContent"]["hash"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn a_suggestion_is_queued_and_the_file_left_alone() {
    let (mut s, root, queue) = server("queued", true);
    let hash = hash_of(&mut s, "a.txt");
    let edits = json!([{"start_line": 2, "end_line": 2, "text": "TWO\n"}, {"start_line": 4, "end_line": 3, "text": "four\n"}]);
    let reply = call(
        &mut s,
        "suggest_edit",
        &json!({"path": "a.txt", "hash": hash, "edits": edits}),
    );
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let name = reply["result"]["structuredContent"]["queued"]
        .as_str()
        .unwrap();
    let queued: Value =
        serde_json::from_str(&fs::read_to_string(queue.join(name)).unwrap()).unwrap();
    assert_eq!(queued["path"], "a.txt");
    assert_eq!(queued["base_hash"], hash.as_str());
    assert_eq!(queued["text"], "one\nTWO\nthree\nfour\n");
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).unwrap(),
        "one\ntwo\nthree\n",
        "never written"
    );
    let listed = s
        .handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
        .unwrap();
    assert!(listed.to_string().contains("\"suggest_edit\""));
}

#[test]
fn a_stale_hash_asks_to_read_again() {
    let (mut s, root, queue) = server("stale", true);
    let hash = hash_of(&mut s, "a.txt");
    fs::write(root.join("a.txt"), "changed\n").unwrap();
    let reply = call(
        &mut s,
        "suggest_edit",
        &json!({"path": "a.txt", "hash": hash, "edits": [{"start_line": 1, "end_line": 1, "text": "x\n"}]}),
    );
    assert_eq!(reply["result"]["isError"], true);
    assert!(
        reply.to_string().contains("call read_buffer again"),
        "{reply}"
    );
    assert!(!queue.exists());
}

#[test]
fn refused_paths_and_bad_edits_queue_nothing() {
    let (mut s, root, queue) = server("refused", true);
    let edit = |path: &str, hash: &str| json!({"path": path, "hash": hash, "edits": [{"start_line": 1, "end_line": 1, "text": "y\n"}]});
    let locked = crate::suggest::content_hash("x\n");
    for (args, why) in [
        (edit(".env", "0"), "secret"),
        (edit("../outside.txt", "0"), "outside"),
        (edit("locked.txt", &locked), "read-only path"),
    ] {
        let reply = call(&mut s, "suggest_edit", &args);
        assert_eq!(reply["result"]["isError"], true, "{why}: {reply}");
    }
    assert!(
        call(&mut s, "suggest_edit", &edit("locked.txt", &locked))
            .to_string()
            .contains("read-only path")
    );
    let hash = crate::suggest::content_hash(&fs::read_to_string(root.join("a.txt")).unwrap());
    let overlap = json!({"path": "a.txt", "hash": hash, "edits": [{"start_line": 1, "end_line": 2, "text": ""}, {"start_line": 2, "end_line": 3, "text": ""}]});
    assert!(
        call(&mut s, "suggest_edit", &overlap)
            .to_string()
            .contains("overlap")
    );
    let past = json!({"path": "a.txt", "hash": hash, "edits": [{"start_line": 2, "end_line": 9, "text": ""}]});
    assert_eq!(
        call(&mut s, "suggest_edit", &past)["result"]["isError"],
        true
    );
    assert!(!queue.exists());
}

#[test]
fn without_the_flag_there_is_no_tool() {
    let (mut s, _root, queue) = server("off", false);
    let listed = s
        .handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
        .unwrap();
    assert!(!listed.to_string().contains("suggest_edit"));
    let reply = call(
        &mut s,
        "suggest_edit",
        &json!({"path": "a.txt", "hash": "0", "edits": []}),
    );
    assert!(reply.get("error").is_some(), "an unknown tool: {reply}");
    assert!(!queue.exists());
}

#[test]
fn the_hash_is_fnv1a_of_the_bytes() {
    assert_eq!(crate::suggest::content_hash(""), "cbf29ce484222325");
    // The published FNV-1a 64 test vectors.
    assert_eq!(crate::suggest::content_hash("a"), "af63dc4c8601ec8c");
    assert_eq!(crate::suggest::content_hash("foobar"), "85944171f73967e8");
    assert_ne!(
        crate::suggest::content_hash("a"),
        crate::suggest::content_hash("b")
    );
}

#[test]
fn lines_out_of_range_and_the_size_cap_are_refused() {
    let (mut s, root, queue) = server("ranges", true);
    let hash = crate::suggest::content_hash(&fs::read_to_string(root.join("a.txt")).unwrap());
    let one = |start: u64, end: u64, text: &str| json!({"path": "a.txt", "hash": hash, "edits": [{"start_line": start, "end_line": end, "text": text}]});
    for (args, why) in [
        (one(0, 1, "x\n"), "line 0"),
        (one(3, 1, "x\n"), "end before start - 1"),
    ] {
        assert_eq!(
            call(&mut s, "suggest_edit", &args)["result"]["isError"],
            true,
            "{why}"
        );
    }
    assert!(!queue.exists());
    // Exactly at the cap is queued; a byte over it is refused.
    let cap = crate::suggest::MAX_SUGGESTION_BYTES;
    let rest = "one\ntwo\n".len(); // lines 1 and 2 are kept
    let fits = format!("{}\n", "y".repeat(cap - rest - 1));
    assert_eq!(
        call(&mut s, "suggest_edit", &one(3, 3, &fits))["result"]["isError"],
        false
    );
    let over = format!("{}\n", "y".repeat(cap - rest));
    let reply = call(&mut s, "suggest_edit", &one(3, 3, &over));
    assert!(reply.to_string().contains("byte limit"), "{reply}");
    assert_eq!(cap, 1024 * 1024);
}
