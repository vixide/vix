use std::path::PathBuf;

use super::{FileTarget, MAX_LINE, MAX_PATHS, Message, ProtocolError, VERSION, decode, encode};

fn abs(name: &str) -> PathBuf {
    std::env::temp_dir().join(name)
}

#[test]
fn every_message_round_trips_with_its_version() {
    let messages = [
        Message::Open {
            files: vec![
                FileTarget::new(abs("a.rs"), Some(12), Some(3)),
                FileTarget::new(abs("b.rs"), None, None),
            ],
            folders: vec![abs("lib")],
            wait: true,
        },
        Message::Ok {
            pid: 42,
            root: abs("ws"),
        },
        Message::Err {
            message: "no".into(),
        },
        Message::Closed,
        Message::Quit,
    ];
    for message in messages {
        let line = encode(&message);
        assert!(!line.contains('\n'), "{line}");
        assert!(line.contains(&format!("\"v\":{VERSION}")), "{line}");
        assert_eq!(decode(&line), Ok(message.clone()));
        assert_eq!(
            decode(&format!("{line}\n")),
            Ok(message),
            "a line break is allowed"
        );
    }
}

#[test]
fn other_versions_and_junk_are_refused() {
    assert_eq!(
        decode(r#"{"v":2,"type":"closed"}"#),
        Err(ProtocolError::Version(2))
    );
    assert_eq!(
        decode(r#"{"type":"closed"}"#),
        Err(ProtocolError::Version(0)),
        "no version"
    );
    for junk in ["", "[]", "nope", r#"{"v":1,"type":"launch"}"#, r#"{"v":1}"#] {
        assert!(
            matches!(decode(junk), Err(ProtocolError::Malformed(_))),
            "{junk}"
        );
    }
    let long = format!(
        r#"{{"v":1,"type":"err","message":"{}"}}"#,
        "x".repeat(MAX_LINE)
    );
    assert_eq!(decode(&long), Err(ProtocolError::TooLong));
    assert!(ProtocolError::TooLong.to_string().contains("bytes"));
}

#[test]
fn an_open_must_name_absolute_paths_within_the_limits() {
    let open = |files: Vec<FileTarget>, folders: Vec<PathBuf>| {
        decode(&encode(&Message::Open {
            files,
            folders,
            wait: false,
        }))
    };
    assert!(matches!(
        open(vec![], vec![]),
        Err(ProtocolError::Invalid(_))
    ));
    assert!(matches!(
        open(vec![FileTarget::new("rel.rs".into(), None, None)], vec![]),
        Err(ProtocolError::Invalid(_))
    ));
    assert!(matches!(
        open(vec![], vec!["rel".into()]),
        Err(ProtocolError::Invalid(_))
    ));
    assert!(matches!(
        open(vec![FileTarget::new(abs("a"), Some(0), None)], vec![]),
        Err(ProtocolError::Invalid(_))
    ));
    assert!(
        matches!(
            open(vec![FileTarget::new(abs("a"), None, Some(2))], vec![]),
            Err(ProtocolError::Invalid(_))
        ),
        "a column needs a line"
    );
    let many = vec![abs("d"); MAX_PATHS + 1];
    assert!(matches!(open(vec![], many), Err(ProtocolError::Invalid(_))));
    assert!(open(vec![], vec![abs("d"); MAX_PATHS]).is_ok());
    assert!(open(vec![FileTarget::new(abs("a"), Some(1), Some(1))], vec![]).is_ok());
}

#[test]
fn a_message_padded_to_exactly_the_limit_decodes() {
    let mut line = encode(&Message::Closed);
    line.extend(std::iter::repeat_n(' ', MAX_LINE - line.len()));
    assert_eq!(decode(&line), Ok(Message::Closed));
    line.push(' ');
    assert_eq!(decode(&line), Err(ProtocolError::TooLong));
}
