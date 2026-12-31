//! End-to-end smoke test: `vix_ai_core::complete` against a real (local) HTTP
//! server, not just the pure per-provider request/response functions the
//! unit tests already cover in `src/*.rs` -- this is the one place that
//! actually exercises `ureq` over a socket: headers really sent, a JSON body
//! really posted, and a non-2xx status still parsed as a real response
//! rather than treated as a transport failure.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use vix_ai_core::Provider;

/// Accept exactly one connection, read one HTTP request off it (headers via
/// `\r\n\r\n`, body via `Content-Length`), reply with `status_line`/`body`,
/// and return the request's body text.
fn serve_one(listener: &TcpListener, status_line: &str, body: &str) -> String {
    let (mut stream, _) = listener.accept().expect("a connection");
    let request = read_request(&mut stream);
    let response = format!(
        "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(response.as_bytes())
        .expect("write response");
    request
}

/// Read one HTTP/1.1 request's body off `stream`: headers up to the blank
/// line, then exactly `Content-Length` more bytes.
fn read_request(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).expect("read headers");
        assert_ne!(n, 0, "connection closed before headers completed");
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
        let n = stream.read(&mut chunk).expect("read body");
        assert_ne!(n, 0, "connection closed before body completed");
        buf.extend_from_slice(&chunk[..n]);
    }
    String::from_utf8_lossy(&buf[header_end..header_end + content_length]).to_string()
}

#[test]
fn a_successful_response_round_trips_over_a_real_socket() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let endpoint = format!("http://{}/api/generate", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        serve_one(
            &listener,
            "HTTP/1.1 200 OK",
            r#"{"response":"mock summary","done":true}"#,
        )
    });

    let reply = vix_ai_core::complete(
        Provider::Ollama,
        &endpoint,
        "llama3.2",
        "",
        "Summarize this.",
        "some input text",
    );

    let request_body = server.join().expect("server thread");
    assert_eq!(reply.expect("a reply"), "mock summary");
    // The request really carried the instruction/input this call was given.
    assert!(request_body.contains("\"system\":\"Summarize this.\""));
    assert!(request_body.contains("\"prompt\":\"some input text\""));
}

#[test]
fn a_non_2xx_status_is_still_parsed_as_a_real_error_message() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let endpoint = format!("http://{}/api/generate", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        serve_one(
            &listener,
            "HTTP/1.1 404 Not Found",
            r#"{"error":"model 'llama3.2' not found"}"#,
        )
    });

    let reply = vix_ai_core::complete(
        Provider::Ollama,
        &endpoint,
        "llama3.2",
        "",
        "Summarize this.",
        "some input text",
    );

    server.join().expect("server thread");
    // T673: the provider's own error arrives as `AiError::Api`.
    assert!(
        matches!(&reply, Err(vix_ai_core::AiError::Api(m)) if m == "model 'llama3.2' not found"),
        "{reply:?}"
    );
}

#[test]
fn headers_carry_the_resolved_api_key() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().unwrap();
    let endpoint = format!("http://{addr}/v1/chat/completions");
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("a connection");
        let mut buf = Vec::new();
        let mut chunk = [0_u8; 4096];
        // Just enough to capture the header block for the assertion below.
        let n = stream.read(&mut chunk).expect("read");
        buf.extend_from_slice(&chunk[..n]);
        let body = r#"{"choices":[{"message":{"content":"ok"}}]}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        String::from_utf8_lossy(&buf).to_string()
    });

    let _ = vix_ai_core::complete(
        Provider::OpenAi,
        &endpoint,
        "gpt-4o-mini",
        "sk-test-key",
        "Be terse.",
        "hi",
    );

    let request_text = server.join().expect("server thread");
    assert!(
        request_text
            .to_ascii_lowercase()
            .contains("authorization: bearer sk-test-key"),
        "{request_text}"
    );
}

#[test]
fn l4_non_json_and_transport_errors_are_surfaced() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let endpoint = format!("http://{}/api/generate", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || serve_one(&listener, "HTTP/1.1 200 OK", "not-json"));

    let reply = vix_ai_core::complete(Provider::Ollama, &endpoint, "m", "", "sys", "hi");
    server.join().expect("server thread");
    assert!(
        matches!(reply, Err(vix_ai_core::AiError::NotJson(_))),
        "{reply:?}"
    );

    // Transport error: server accepts and closes immediately without replying.
    let drop_listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let drop_endpoint = format!(
        "http://{}/api/generate",
        drop_listener.local_addr().unwrap()
    );
    let drop_server = std::thread::spawn(move || {
        let _ = drop_listener.accept();
    });
    let reply = vix_ai_core::complete(Provider::Ollama, &drop_endpoint, "m", "", "sys", "hi");
    drop_server.join().expect("drop server");
    assert!(
        matches!(reply, Err(vix_ai_core::AiError::Transport(_))),
        "{reply:?}"
    );
}

fn reply_from(
    provider: Provider,
    status: &'static str,
    body: &'static str,
) -> Result<String, vix_ai_core::AiError> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/test", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || serve_one(&listener, status, body));
    let result = vix_ai_core::complete(provider, &endpoint, "model", "fixture", "edit", "old");
    server.join().unwrap();
    result
}

#[test]
fn a_success_shaped_body_cannot_override_http_failure() {
    let body = r#"{"response":"answer","done":true,"done_reason":"stop"}"#;
    assert_eq!(
        reply_from(Provider::Ollama, "HTTP/1.1 200 OK", body).unwrap(),
        "answer"
    );
    for failed in [body, "gateway unavailable"] {
        let err = reply_from(Provider::Ollama, "HTTP/1.1 503 Unavailable", failed).unwrap_err();
        assert!(err.to_string().contains("503"), "{err}");
    }
}

#[test]
fn limited_replies_never_count_as_complete_edits() {
    for (provider, body) in [
        (
            Provider::Anthropic,
            r#"{"content":[{"type":"text","text":"partial"}],"stop_reason":"max_tokens"}"#,
        ),
        (
            Provider::OpenAi,
            r#"{"choices":[{"message":{"content":"partial"},"finish_reason":"length"}]}"#,
        ),
        (
            Provider::Ollama,
            r#"{"response":"partial","done_reason":"length","done":true}"#,
        ),
        (Provider::Ollama, r#"{"response":"partial","done":false}"#),
    ] {
        assert!(
            matches!(
                reply_from(provider, "HTTP/1.1 200 OK", body),
                Err(vix_ai_core::AiError::Incomplete)
            ),
            "{provider:?}"
        );
    }
}

/// Only a stop reason known to mean "finished", or none, makes a reply whole:
/// a filtered, refused, paused or unknown stop carries text that is not the
/// answer, and an edit command would write it over the file.
#[test]
fn only_a_known_complete_stop_reason_makes_a_reply_whole() {
    let body = |provider, reason: &str| match provider {
        Provider::Anthropic => format!(
            r#"{{"content":[{{"type":"text","text":"one.txt orig"}}],"stop_reason":{reason}}}"#
        ),
        Provider::OpenAi => format!(
            r#"{{"choices":[{{"message":{{"content":"one.txt orig"}},"finish_reason":{reason}}}]}}"#
        ),
        Provider::Ollama => {
            format!(r#"{{"response":"one.txt orig","done":true,"done_reason":{reason}}}"#)
        }
    };
    let ask = |provider, reason: &str| {
        let body: &'static str = Box::leak(body(provider, reason).into_boxed_str());
        reply_from(provider, "HTTP/1.1 200 OK", body)
    };
    for (provider, whole, cut) in [
        (
            Provider::Anthropic,
            &["null", r#""end_turn""#, r#""stop_sequence""#][..],
            &[
                r#""refusal""#,
                r#""tool_use""#,
                r#""pause_turn""#,
                r#""new""#,
            ][..],
        ),
        (
            Provider::OpenAi,
            &["null", r#""stop""#][..],
            &[r#""content_filter""#, r#""tool_calls""#, r#""new""#][..],
        ),
        (
            Provider::Ollama,
            &["null", r#""stop""#][..],
            &[r#""load""#, r#""new""#][..],
        ),
    ] {
        for reason in whole {
            assert_eq!(ask(provider, reason).unwrap(), "one.txt orig", "{reason}");
        }
        for reason in cut {
            let got = ask(provider, reason);
            assert!(got.is_err(), "{provider:?} {reason}: {got:?}");
        }
    }
}

/// Ollama drops the middle of a prompt that does not fit its context, and the
/// start of the text while it writes, telling only its own log. Vix asks for
/// an error instead.
#[test]
fn ollama_is_asked_to_fail_rather_than_cut_the_prompt() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/api/generate", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        serve_one(
            &listener,
            "HTTP/1.1 413 Request Entity Too Large",
            r#"{"error":"the input length exceeds the context length"}"#,
        )
    });
    let got = vix_ai_core::complete(Provider::Ollama, &endpoint, "m", "", "edit", "long");
    let sent = server.join().unwrap();
    assert!(sent.contains(r#""truncate":false"#), "{sent}");
    assert!(sent.contains(r#""shift":false"#), "{sent}");
    assert!(got.unwrap_err().to_string().contains("context length"));
}
