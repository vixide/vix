use super::*;

const NO_LINES: [String; 0] = [];

fn config(sasl: bool) -> Config {
    Config {
        nick: "ana".into(),
        user: "ana".into(),
        realname: "Ana".into(),
        channels: vec!["#vix".into()],
        sasl: sasl.then(|| Sasl {
            user: "ana".into(),
            password: Password::new("hunter2".into()),
        }),
    }
}

#[test]
fn password_is_redacted() {
    let c = config(true);
    let shown = format!("{c:?}");
    assert!(!shown.contains("hunter2"), "{shown}");
    assert!(shown.contains("<redacted>"));
}

#[test]
fn registration_with_sasl() {
    let mut c = Client::new(config(true));
    let s = c.start().unwrap();
    assert_eq!(s.send, vec!["CAP LS 302", "NICK ana", "USER ana 0 * Ana"]);
    let s = c.handle_line(":srv CAP * LS * :multi-prefix sasl=PLAIN,EXTERNAL");
    assert_eq!(s.send, NO_LINES);
    let s = c.handle_line(":srv CAP * LS :server-time account-tag away-notify");
    assert_eq!(s.send, vec!["CAP REQ :server-time sasl account-tag"]);
    let s = c.handle_line(":srv CAP ana ACK :server-time sasl account-tag");
    assert_eq!(s.send, vec!["AUTHENTICATE PLAIN"]);
    let s = c.handle_line("AUTHENTICATE +");
    // base64("\0ana\0hunter2")
    assert_eq!(s.send, vec!["AUTHENTICATE AGFuYQBodW50ZXIy"]);
    assert!(format!("{c:?}").find("hunter2").is_none());
    let s = c.handle_line(":srv 903 ana :SASL authentication successful");
    assert_eq!(s.send, vec!["CAP END"]);
    let s = c.handle_line(":srv 001 ana :Welcome");
    assert_eq!(s.events, vec![Event::Connected { nick: "ana".into() }]);
    assert_eq!(s.send, vec!["JOIN #vix"]);
    assert!(c.is_registered());
}

#[test]
fn sasl_not_requested_without_credentials_or_plain() {
    let mut c = Client::new(config(false));
    let _ = c.start().unwrap();
    let s = c.handle_line("CAP * LS :sasl message-tags");
    assert_eq!(s.send, vec!["CAP REQ message-tags"]);
    let mut c = Client::new(config(true));
    let _ = c.start().unwrap();
    let s = c.handle_line("CAP * LS :sasl=EXTERNAL");
    assert_eq!(s.send, vec!["CAP END"]);
}

#[test]
fn sasl_failure_reports_and_ends_cap() {
    let mut c = Client::new(config(true));
    let _ = c.start().unwrap();
    let _ = c.handle_line("CAP * LS :sasl");
    let _ = c.handle_line("CAP * ACK :sasl");
    let _ = c.handle_line("AUTHENTICATE +");
    let s = c.handle_line(":srv 904 ana :SASL authentication failed");
    assert_eq!(s.send, vec!["CAP END"]);
    assert!(matches!(
        s.events[0],
        Event::Error {
            kind: ErrorKind::SaslFailed,
            ..
        }
    ));
}

#[test]
fn nak_and_no_cap_server() {
    let mut c = Client::new(config(false));
    let _ = c.start().unwrap();
    let _ = c.handle_line("CAP * LS :server-time");
    assert_eq!(
        c.handle_line("CAP * NAK :server-time").send,
        vec!["CAP END"]
    );
    // A server that ignores CAP and welcomes directly.
    let mut c = Client::new(config(false));
    let _ = c.start().unwrap();
    let s = c.handle_line(":srv 001 ana :hi");
    assert!(c.is_registered());
    assert_eq!(s.send, vec!["JOIN #vix"]);
}

#[test]
fn nick_in_use_appends_underscore() {
    let mut c = Client::new(config(false));
    let _ = c.start().unwrap();
    let s = c.handle_line(":srv 433 * ana :Nickname is already in use");
    assert_eq!(s.send, vec!["NICK ana_"]);
    let s = c.handle_line(":srv 433 * ana_ :Nickname is already in use");
    assert_eq!(s.send, vec!["NICK ana__"]);
    let s = c.handle_line(":srv 001 ana__ :Welcome");
    assert_eq!(c.nick(), "ana__");
    assert!(matches!(s.events[0], Event::Connected { .. }));
    // After registration, 433 is an error, not a retry.
    let s = c.handle_line(":srv 433 ana__ bob :Nickname is already in use");
    assert_eq!(s.send, NO_LINES);
    assert!(matches!(
        s.events[0],
        Event::Error {
            kind: ErrorKind::NickInUse,
            ..
        }
    ));
}

#[test]
fn nicklen_bounds_retry() {
    let mut c = Client::new(config(false));
    let _ = c.start().unwrap();
    let _ = c.handle_line(":srv 005 * NICKLEN=3 :are supported");
    let s = c.handle_line(":srv 433 * ana :in use");
    assert_eq!(s.send, vec!["NICK an_"]);
    let s = c.handle_line(":srv 433 * an_ :in use");
    assert_eq!(s.send, vec!["NICK an-"]);
}

fn registered() -> Client {
    let mut c = Client::new(config(false));
    let _ = c.start().unwrap();
    let _ = c.handle_line("CAP * LS :server-time account-tag message-tags");
    let _ = c.handle_line("CAP * ACK :server-time account-tag message-tags");
    let _ = c.handle_line(":srv 001 ana :Welcome");
    c
}

#[test]
fn cap_edge_cases() {
    let mut c = Client::new(config(false));
    let _ = c.start().unwrap();
    // An empty LS (no caps parameter) requests nothing.
    assert_eq!(c.handle_line("CAP * LS").send, vec!["CAP END"]);
    let mut c = registered();
    let _ = c.handle_line("CAP ana ACK :-account-tag");
    assert!(!c.enabled_caps().iter().any(|x| x == "account-tag"));
    // Retries stop after MAX_NICK_RETRIES; then 433 is an error.
    let mut c = Client::new(config(false));
    let _ = c.start().unwrap();
    for _ in 0..MAX_NICK_RETRIES {
        assert_eq!(c.handle_line(":srv 433 * x :in use").send.len(), 1);
    }
    let s = c.handle_line(":srv 433 * x :in use");
    assert_eq!(s.send, NO_LINES);
    assert!(matches!(
        s.events[0],
        Event::Error {
            kind: ErrorKind::NickInUse,
            ..
        }
    ));
}

#[test]
fn ping_pong() {
    let mut c = registered();
    assert_eq!(c.handle_line("PING :abc def").send, vec!["PONG :abc def"]);
    assert_eq!(c.handle_line("PING x").send, vec!["PONG x"]);
}

#[test]
fn messages_and_actions() {
    let mut c = registered();
    let s = c
        .handle_line("@time=2024-01-02T03:04:05.000Z;account=bobacct :bob!b@h PRIVMSG #vix :hello");
    assert_eq!(
        s.events,
        vec![Event::Message {
            target: "#vix".into(),
            from: "bob".into(),
            from_account: Some("bobacct".into()),
            text: "hello".into(),
            is_action: false,
            time: server_time_millis("2024-01-02T03:04:05.000Z"),
        }]
    );
    let s = c.handle_line(":bob!b@h PRIVMSG ana :\u{1}ACTION waves\u{1}");
    assert_eq!(
        s.events,
        vec![Event::Message {
            target: "ana".into(),
            from: "bob".into(),
            from_account: None,
            text: "waves".into(),
            is_action: true,
            time: None,
        }]
    );
    // CTCP VERSION is ignored and never answered.
    let s = c.handle_line(":bob!b@h PRIVMSG ana :\u{1}VERSION\u{1}");
    assert_eq!(s, Step::default());
}

#[test]
fn account_tag_ignored_unless_acked() {
    let mut c = Client::new(config(false));
    let _ = c.start().unwrap();
    let _ = c.handle_line(":srv 001 ana :Welcome");
    let s = c.handle_line("@account=fake :bob!b@h PRIVMSG #vix :hi");
    assert!(matches!(
        &s.events[0],
        Event::Message {
            from_account: None,
            ..
        }
    ));
}

#[test]
fn membership_topic_names_nick() {
    let mut c = registered();
    assert_eq!(
        c.handle_line(":Ana!a@h JOIN #vix").events,
        vec![Event::Joined {
            channel: "#vix".into()
        }]
    );
    assert_eq!(
        c.handle_line(":bob!b@h JOIN :#vix").events,
        vec![Event::UserJoined {
            channel: "#vix".into(),
            nick: "bob".into()
        }]
    );
    assert_eq!(
        c.handle_line(":srv 332 ana #vix :The topic").events,
        vec![Event::Topic {
            channel: "#vix".into(),
            topic: Some("The topic".into()),
            set_by: None
        }]
    );
    assert_eq!(
        c.handle_line(":srv 353 ana = #vix :@ana +bob").events,
        Vec::<Event>::new()
    );
    let _ = c.handle_line(":srv 353 ana = #vix :carol");
    assert_eq!(
        c.handle_line(":srv 366 ana #vix :End of /NAMES list")
            .events,
        vec![Event::Names {
            channel: "#vix".into(),
            nicks: vec!["ana".into(), "bob".into(), "carol".into()]
        }]
    );
    assert_eq!(
        c.handle_line(":bob!b@h PART #vix :bye").events,
        vec![Event::UserParted {
            channel: "#vix".into(),
            nick: "bob".into(),
            reason: Some("bye".into())
        }]
    );
    assert_eq!(
        c.handle_line(":op!o@h KICK #vix ana :out").events,
        vec![Event::Parted {
            channel: "#vix".into(),
            reason: Some("out".into())
        }]
    );
    let s = c.handle_line(":ana!a@h NICK :anna");
    assert_eq!(
        s.events,
        vec![Event::NickChanged {
            old: "ana".into(),
            new: "anna".into(),
            is_self: true
        }]
    );
    assert_eq!(c.nick(), "anna");
    assert!(matches!(
        c.handle_line(":bob!b@h QUIT :gone").events[0],
        Event::UserQuit { .. }
    ));
    let s = c.handle_line("ERROR :Closing link");
    assert!(matches!(
        s.events[0],
        Event::Error {
            kind: ErrorKind::Server,
            ..
        }
    ));
}

#[test]
fn commands() {
    let mut c = Client::new(config(false));
    let _ = c.start().unwrap();
    // Before registration: joins queue, messages are refused.
    assert_eq!(c.command(Command::Join("#rust".into())).send, NO_LINES);
    let s = c.command(Command::Privmsg {
        target: "#vix".into(),
        text: "hi".into(),
    });
    assert_eq!(s.send, NO_LINES);
    assert!(matches!(
        s.events[0],
        Event::Error {
            kind: ErrorKind::InvalidCommand,
            ..
        }
    ));
    let s = c.handle_line(":srv 001 ana :Welcome");
    assert_eq!(s.send, vec!["JOIN #vix", "JOIN #rust"]);

    let s = c.command(Command::Privmsg {
        target: "#vix".into(),
        text: "hello\r\nQUIT :pwned".into(),
    });
    assert_eq!(
        s.send,
        vec!["PRIVMSG #vix :hello", "PRIVMSG #vix :QUIT :pwned"]
    );
    let s = c.command(Command::Action {
        target: "#vix".into(),
        text: "waves".into(),
    });
    assert_eq!(s.send, vec!["PRIVMSG #vix :\u{1}ACTION waves\u{1}"]);
    let s = c.command(Command::Join("#a\r\nQUIT".into()));
    assert_eq!(s.send, NO_LINES);
    assert_eq!(s.events.len(), 1);
    let s = c.command(Command::Nick("bad nick".into()));
    assert_eq!(s.send, NO_LINES);
    let s = c.command(Command::Topic {
        channel: "#vix".into(),
        topic: Some("new\ntopic".into()),
    });
    assert_eq!(s.send, vec!["TOPIC #vix :new topic"]);
    let s = c.command(Command::Topic {
        channel: "#vix".into(),
        topic: None,
    });
    assert_eq!(s.send, vec!["TOPIC #vix"]);
    let s = c.command(Command::Part {
        channel: "#vix".into(),
        reason: Some("bye".into()),
    });
    assert_eq!(s.send, vec!["PART #vix bye"]);
    assert_eq!(
        c.command(Command::Nick("anna".into())).send,
        vec!["NICK anna"]
    );
    assert_eq!(c.command(Command::Quit(None)).send, vec!["QUIT"]);
}

#[test]
fn long_messages_leave_room_for_the_relay_prefix() {
    let mut c = registered();
    let text = "é".repeat(1000);
    let s = c.command(Command::Privmsg {
        target: "#vix".into(),
        text: text.clone(),
    });
    assert!(s.send.len() > 2);
    let mut joined = String::new();
    for l in &s.send {
        // Fits 512 even after the server prepends ":ana!~ana@<63-byte host> ".
        assert!(l.len() + 2 + relay_reserve("ana", "ana") <= MAX_LINE);
        joined.push_str(&l["PRIVMSG #vix :".len()..]);
    }
    assert_eq!(joined, text);
}

#[test]
fn start_refuses_bad_config() {
    let mut cfg = config(false);
    cfg.nick = "a\r\nb".into();
    assert_eq!(Client::new(cfg).start(), Err(TextError::BadName));
}

#[test]
fn casemapped_self_detection() {
    let mut c = registered();
    let _ = c.handle_line(":srv 005 ana CASEMAPPING=rfc1459 :are supported");
    let mut cfg = config(false);
    cfg.nick = "a[b]".into();
    let mut c2 = Client::new(cfg);
    let _ = c2.start().unwrap();
    let _ = c2.handle_line(":srv 001 a[b] :hi");
    assert_eq!(
        c2.handle_line(":A{B}!x@h JOIN #vix").events,
        vec![Event::Joined {
            channel: "#vix".into()
        }]
    );
    assert!(c.is_me("ANA"));
}
