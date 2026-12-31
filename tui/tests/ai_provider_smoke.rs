//! End-to-end smoke test for T124's direct HTTP AI providers: drives a real
//! `App` through the public `ai.summarize` action against a mock HTTP
//! server, proving the whole path -- `Settings::ai_provider` dispatch,
//! `App::spawn_ai_http`, `vix_ai_core::complete`, a real socket, and the
//! reply landing in a new editor tab -- not just the pure per-provider
//! functions `crates/vix-ai-core`'s own unit tests already cover, or
//! `crates/vix-ai-core/tests/http_smoke.rs`'s direct (App-free) exercise of
//! `complete` alone.

#![cfg(feature = "ai")]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use ratatui::layout::Rect;
use vix::app::App;
use vix::settings::Settings;

/// Accept one connection, drain its request (headers via `\r\n\r\n`, body via
/// `Content-Length` -- same minimal parser as `vix-ai-core`'s own HTTP smoke
/// test), and reply with a canned Ollama-shaped `/api/generate` success body.
fn serve_one_ollama_reply(listener: TcpListener) {
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        read_request(&mut stream);
        let body = r#"{"response":"mock summary","done":true}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
    });
}

fn read_request(stream: &mut TcpStream) -> serde_json::Value {
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).unwrap();
        assert_ne!(n, 0, "incomplete request");
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let header_text = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let content_length: usize = header_text
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().unwrap_or(0))
        })
        .unwrap_or(0);
    while buf.len() < header_end + content_length {
        let n = stream.read(&mut chunk).unwrap();
        assert_ne!(n, 0, "incomplete request");
        buf.extend_from_slice(&chunk[..n]);
    }
    serde_json::from_slice(&buf[header_end..header_end + content_length]).unwrap()
}

#[test]
fn ai_summarize_via_a_configured_http_provider_lands_in_a_new_tab() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let endpoint = format!("http://{}/api/generate", listener.local_addr().unwrap());
    serve_one_ollama_reply(listener);

    let root = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-ai-provider-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("notes.txt");
    std::fs::write(&file, "Some text to summarize.\n").unwrap();

    let settings = {
        let mut s = Settings::default();
        s.ai_provider = "ollama".to_string();
        s.ai_endpoint = endpoint;
        s
    };

    let session_path = vix_fileops::user_dirs::temp_dir().join(format!(
        "vix-ai-provider-smoke-session-{}.toml",
        std::process::id()
    ));
    let mut app = App::new(root.clone(), settings).with_session_path(session_path);
    app.layout.editor = Rect::new(0, 0, 80, 24);
    app.open_initial(&file);
    let tabs_before = app.editor.tabs.len();

    app.run_action("ai.summarize");

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && app.editor.tabs.len() == tabs_before {
        app.poll_ai_replace();
        std::thread::sleep(Duration::from_millis(20));
    }

    let _ = std::fs::remove_dir_all(&root);

    assert_eq!(
        app.editor.tabs.len(),
        tabs_before + 1,
        "the reply should have opened in a new tab"
    );
    assert_eq!(
        app.editor.active_tab().map(|t| t.editor.get_content()),
        Some("mock summary".to_string())
    );
}

/// T730: with `ai = "off"` the same configured provider is never contacted.
/// The in-process fake listens, and after every AI action has been tried it
/// has still accepted no connection.
#[test]
fn ai_off_never_contacts_the_configured_http_provider() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let endpoint = format!("http://{}/api/generate", listener.local_addr().unwrap());
    listener.set_nonblocking(true).expect("nonblocking");

    let root =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-ai-off-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("notes.txt");
    std::fs::write(&file, "Some text to summarize.\n").unwrap();

    let settings = {
        let mut s = Settings::default();
        s.ai = "off".to_string();
        s.ai_provider = "ollama".to_string();
        s.ai_endpoint = endpoint;
        s
    };
    let session_path = vix_fileops::user_dirs::temp_dir().join(format!(
        "vix-ai-off-smoke-session-{}.toml",
        std::process::id()
    ));
    let mut app = App::new(root.clone(), settings).with_session_path(session_path);
    app.layout.editor = Rect::new(0, 0, 80, 24);
    app.open_initial(&file);
    let tabs_before = app.editor.tabs.len();

    for action in [
        "ai.summarize",
        "ai.explain",
        "ai.define",
        "ai.annotate",
        "ai.improve",
        "ai.generate_doc_comment",
        "ai.edit_with_instruction",
        "ai.chat",
    ] {
        app.run_action(action);
        assert!(!app.ai_replace_running(), "{action} started a request");
    }

    let deadline = Instant::now() + Duration::from_millis(500);
    let mut contacted = false;
    while Instant::now() < deadline {
        app.poll_ai_replace();
        if listener.accept().is_ok() {
            contacted = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(&root);

    assert!(
        !contacted,
        "the provider must never be contacted with AI off"
    );
    assert_eq!(app.editor.tabs.len(), tabs_before, "no reply tab opened");
}

fn wait_for_reply(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.ai_replace_running() {
        assert!(Instant::now() < deadline, "AI worker timed out");
        app.poll_ai_replace();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn fixture(tag: &str, provider: &str) -> (App, TcpListener, std::path::PathBuf) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let root = vix_fileops::user_dirs::temp_dir().join(format!("vix-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut settings = Settings::default();
    settings.ai_provider = provider.into();
    settings.ai_endpoint = format!("http://{}/test", listener.local_addr().unwrap());
    settings.ai_api_key_command = "echo fixture".into();
    settings.misc.ai_diff_review = false;
    let mut app = App::new(root.clone(), settings).with_session_path(root.join("session.toml"));
    app.layout.editor = Rect::new(0, 0, 80, 24);
    (app, listener, root)
}

fn reply(
    listener: &TcpListener,
    status: &str,
    body: &str,
) -> std::sync::mpsc::Receiver<serde_json::Value> {
    let listener = listener.try_clone().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_request(&mut stream);
        stream.write_all(response.as_bytes()).unwrap();
        tx.send(request).unwrap();
    });
    rx
}

#[test]
fn chat_sends_the_question_last_with_the_original_roles() {
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};
    let (mut app, listener, root) = fixture("ai-roles", "openai");
    app.run_action("ai.chat");
    let mut expected = Vec::new();
    for question in ["first", "next"] {
        let request = reply(
            &listener,
            "200 OK",
            r#"{"choices":[{"message":{"content":"answer"},"finish_reason":"stop"}]}"#,
        );
        for key in question.chars().map(KeyCode::Char).chain([KeyCode::Enter]) {
            app.on_key(KeyEvent::new(key, KeyModifiers::NONE));
        }
        wait_for_reply(&mut app);
        expected.push(serde_json::json!({"role":"user","content":question}));
        let body = request.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(body["messages"], serde_json::json!(expected));
        expected.push(serde_json::json!({"role":"assistant","content":"answer"}));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_or_incomplete_improvements_leave_the_file_clean() {
    for (provider, status, body, reason) in [
        (
            "anthropic",
            "200 OK",
            r#"{"content":[{"type":"text","text":"partial"}],"stop_reason":"max_tokens"}"#,
            "incomplete",
        ),
        (
            "openai",
            "200 OK",
            r#"{"choices":[{"message":{"content":"partial"},"finish_reason":"length"}]}"#,
            "incomplete",
        ),
        (
            "ollama",
            "200 OK",
            r#"{"response":"partial","done":true,"done_reason":"length"}"#,
            "incomplete",
        ),
        (
            "ollama",
            "503 Unavailable",
            r#"{"response":"error","done":true}"#,
            "503",
        ),
    ] {
        let (mut app, listener, root) = fixture("ai-partial", provider);
        let file = root.join("original.txt");
        std::fs::write(&file, "original").unwrap();
        app.open_initial(&file);
        let request = reply(&listener, status, body);
        app.run_action("ai.improve");
        wait_for_reply(&mut app);
        let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
        let input = match provider {
            "ollama" => &sent["prompt"],
            "openai" => &sent["messages"][1]["content"],
            _ => &sent["messages"][0]["content"],
        };
        assert_eq!(input, "original");
        let tab = app.editor.active_tab().unwrap();
        assert_eq!(tab.text(), "original");
        assert!(!tab.dirty);
        assert!(app.ai_diff_review().is_none());
        assert!(app.status.contains(reason), "{}", app.status);
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// Finding 10 of the 31 December audit: the longest reply Anthropic may send
/// was a constant 4,096 tokens, too short to rewrite a longer file.
#[test]
fn the_reply_limit_is_a_setting_and_its_default_fits_a_whole_file() {
    let finished = [
        (
            "anthropic",
            r#"{"content":[{"type":"text","text":"new"}],"stop_reason":"end_turn"}"#,
        ),
        (
            "openai",
            r#"{"choices":[{"message":{"content":"new"},"finish_reason":"stop"}]}"#,
        ),
        ("ollama", r#"{"response":"new","done":true}"#),
    ];
    let limit = |provider: &str, sent: &serde_json::Value| match provider {
        "anthropic" => sent["max_tokens"].clone(),
        "openai" => sent["max_completion_tokens"].clone(),
        _ => sent["options"]["num_predict"].clone(),
    };
    for (provider, body) in finished {
        for (configured, expected) in [
            (0, (provider == "anthropic").then_some(16_000)),
            (1234, Some(1234)),
        ] {
            let (mut app, listener, root) = fixture("ai-limit", provider);
            let text = format!("ai_max_tokens = {configured}");
            let from_file: toml::Value = toml::from_str(&text).unwrap();
            app.settings = merged(&app.settings, &from_file);
            let file = root.join("original.txt");
            std::fs::write(&file, "original").unwrap();
            app.open_initial(&file);
            let request = reply(&listener, "200 OK", body);
            app.run_action("ai.improve");
            wait_for_reply(&mut app);
            let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(
                limit(provider, &sent),
                serde_json::json!(expected),
                "{provider} with ai_max_tokens = {configured}"
            );
            std::fs::remove_dir_all(root).unwrap();
        }
    }
}

/// `settings` with the keys of `over` on top, as a config file sets them.
fn merged(settings: &Settings, over: &toml::Value) -> Settings {
    let mut all = toml::Value::try_from(settings).unwrap();
    for (key, value) in over.as_table().unwrap() {
        all.as_table_mut()
            .unwrap()
            .insert(key.clone(), value.clone());
    }
    all.try_into().unwrap()
}
