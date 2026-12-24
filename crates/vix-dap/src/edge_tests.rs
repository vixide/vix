//! A plain breakpoint, the function-breakpoint capability and request
//! numbering (a mutation pass found them unchecked in this crate; the
//! survivors left are the adapter process's life: `Drop`, `set_workdir`,
//! `busy`, `start_launch_with`, the reader and writer threads and
//! `spawn_adapter`, which the App's mock-adapter tests in
//! `tui/tests/integration/debugger.rs` drive end to end).

use super::*;
use serde_json::json;
#[cfg(unix)]
use std::sync::mpsc::channel;

#[test]
fn a_breakpoint_is_plain_only_with_no_condition_hit_count_or_log() {
    assert!(SourceBreakpoint::new(3).is_plain());
    let mut cond = SourceBreakpoint::new(3);
    cond.condition = Some("x > 1".into());
    assert!(!cond.is_plain(), "a condition");
    let mut hits = SourceBreakpoint::new(3);
    hits.hit_condition = Some("5".into());
    assert!(!hits.is_plain(), "a hit count");
    let mut log = SourceBreakpoint::new(3);
    log.log_message = Some("x={x}".into());
    assert!(!log.is_plain(), "a log message");
}

#[test]
fn function_breakpoints_follow_the_adapters_capability() {
    assert!(!Capabilities::default().supports_function_breakpoints());
    let caps = Capabilities::from_json(&json!({ "supportsFunctionBreakpoints": true }));
    assert!(caps.supports_function_breakpoints());
    assert!(!caps.supports_set_variable(), "only what was advertised");
}

/// A session over an adapter that has already exited, with the writer's
/// receiving end so a test can read what was sent.
#[cfg(unix)]
fn session(configured: bool) -> (Session, std::sync::mpsc::Receiver<Vec<u8>>) {
    let adapter = DebugAdapter::new("true", vec![], vec!["true".into()]);
    let mut child = spawn_adapter(&adapter, None).unwrap();
    let _ = child.wait();
    let (_tx, rx) = channel();
    let (wtx, wrx) = channel();
    let s = Session {
        child,
        writer: wtx,
        rx,
        seq: 1,
        pending: HashMap::new(),
        start_request: ("launch", json!({})),
        breakpoints: HashMap::new(),
        function_breakpoints: Vec::new(),
        instruction_breakpoints: Vec::new(),
        data_breakpoints: Vec::new(),
        configured,
        thread_id: Some(1),
        frame_id: None,
        stopped: true,
        capabilities: Capabilities::default(),
    };
    (s, wrx)
}

/// What was sent to the adapter, each message as text.
#[cfg(unix)]
fn sent(wrx: &std::sync::mpsc::Receiver<Vec<u8>>) -> Vec<String> {
    wrx.try_iter()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .collect()
}

#[cfg(unix)]
#[test]
fn requests_are_numbered_from_one_up_and_remembered() {
    let (mut s, wrx) = session(false);
    s.request("threads", &json!({}), Pending::Threads);
    s.request("stackTrace", &json!({ "threadId": 1 }), Pending::StackTrace);
    assert_eq!(s.seq, 3, "the next request is the third");
    assert!(
        s.pending.contains_key(&1) && s.pending.contains_key(&2),
        "{:?}",
        s.pending.keys().collect::<Vec<_>>()
    );
    let sent = sent(&wrx);
    assert_eq!(sent.len(), 2);
    assert!(
        sent[0].contains("\"seq\":1") && sent[0].contains("\"threads\""),
        "{}",
        sent[0]
    );
    assert!(
        sent[1].contains("\"seq\":2") && sent[1].contains("\"stackTrace\""),
        "{}",
        sent[1]
    );
}

#[cfg(unix)]
#[test]
fn the_execution_commands_reach_the_adapter_for_the_stopped_thread() {
    let (s, wrx) = session(true);
    let mut dap = Dap::new();
    dap.session = Some(s);
    assert!(dap.capabilities().is_some(), "a session has capabilities");
    dap.continue_();
    dap.step_out();
    dap.pause();
    dap.set_breakpoints("/src/a.rs", &[SourceBreakpoint::new(4)]);
    let sent = sent(&wrx);
    for (i, command) in [
        "\"continue\"",
        "\"stepOut\"",
        "\"pause\"",
        "\"setBreakpoints\"",
    ]
    .iter()
    .enumerate()
    {
        assert!(
            sent.get(i).is_some_and(|m| m.contains(command)),
            "{command} in {sent:?}"
        );
    }
    assert!(sent[0].contains("\"threadId\":1"), "{}", sent[0]);
    assert!(
        Dap::new().capabilities().is_none(),
        "no session, no capabilities"
    );
}

#[cfg(unix)]
#[test]
fn a_response_without_a_request_seq_matches_no_request() {
    let (mut s, _wrx) = session(true);
    s.request("threads", &json!({}), Pending::Threads);
    let mut dap = Dap::new();
    dap.session = Some(s);
    let mut events = Vec::new();
    dap.handle(
        &json!({ "type": "response", "success": true, "body": { "threads": [] } }),
        &mut events,
    );
    assert!(
        dap.session.as_ref().unwrap().pending.contains_key(&1),
        "request 1 still waits for its own answer"
    );
}
