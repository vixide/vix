use super::*;

fn id(s: &str) -> ConversationId {
    ConversationId::new(s)
}

fn inbox() -> Inbox {
    let mut inbox = Inbox::new("Ana", CaseMapping::Rfc1459);
    inbox.add(Conversation::new(
        id("room"),
        ConversationKind::Room,
        "#vix",
    ));
    inbox.add(Conversation::new(id("dm"), ConversationKind::Direct, "bo"));
    inbox.add(Conversation::new(
        id("notes"),
        ConversationKind::Notes,
        "Notes",
    ));
    inbox
}

#[test]
fn notify_rules() {
    use NotifyPolicy::{All, Mentions, Off};
    use Presence::{Available, Away, Busy};
    assert!(should_notify(All, Available, false));
    assert!(should_notify(All, Away, false));
    assert!(should_notify(Mentions, Available, true));
    assert!(!should_notify(Mentions, Available, false));
    assert!(!should_notify(Off, Available, true));
    for policy in [All, Mentions, Off] {
        assert!(!should_notify(policy, Busy, true));
    }
}

#[test]
fn settings_values() {
    for p in [NotifyPolicy::All, NotifyPolicy::Mentions, NotifyPolicy::Off] {
        assert_eq!(p.as_str().parse(), Ok(p));
    }
    assert!("loud".parse::<NotifyPolicy>().is_err());
    for p in [Presence::Available, Presence::Away, Presence::Busy] {
        assert_eq!(Presence::parse(p.as_str()), Some(p));
    }
    assert_eq!(NotifyPolicy::default(), NotifyPolicy::Mentions);
}

#[test]
fn duplicate_ids_rejected() {
    let mut inbox = inbox();
    assert!(!inbox.add(Conversation::new(id("room"), ConversationKind::Room, "x")));
    assert_eq!(inbox.conversations().len(), 3);
    assert!(inbox.remove(&id("notes")).is_some());
    assert!(inbox.get(&id("notes")).is_none());
}

#[test]
fn unread_and_mentions() {
    let mut inbox = inbox();
    let room = id("room");
    assert_eq!(
        inbox.push(&room, Message::text("bo", 1, "hi all")),
        Delivery::Unread { mention: false }
    );
    assert_eq!(
        inbox.push(&room, Message::text("cy", 2, "@ana look at a.rs:3")),
        Delivery::Unread { mention: true }
    );
    let c = inbox.get(&room).unwrap();
    assert_eq!((c.unread, c.first_unread, c.mentioned), (2, Some(0), true));
    assert_eq!(inbox.total_unread(), 2);
    assert!(inbox.has_mention());
    assert!(inbox.mark_read(&room));
    assert_eq!(inbox.total_unread(), 0);
    assert!(!inbox.has_mention());
    assert!(!inbox.mark_read(&id("nope")));
}

#[test]
fn own_and_system_messages_are_read() {
    let mut inbox = inbox();
    let room = id("room");
    inbox.push(&room, Message::text("bo", 1, "hi"));
    assert_eq!(
        inbox.push(&room, Message::system(2, "cy joined")),
        Delivery::Read
    );
    assert_eq!(inbox.get(&room).unwrap().unread, 1);
    // Your own reply (nick compared under the case mapping) reads it.
    assert_eq!(
        inbox.push(&room, Message::text("ANA", 3, "@ana me")),
        Delivery::Read
    );
    assert_eq!(inbox.get(&room).unwrap().unread, 0);
}

#[test]
fn direct_messages_are_mentions() {
    let mut inbox = inbox();
    assert_eq!(
        inbox.push(&id("dm"), Message::text("bo", 1, "psst")),
        Delivery::Unread { mention: true }
    );
    assert!(Delivery::Unread { mention: true }.notifies(NotifyPolicy::Mentions, Presence::Away));
    assert!(!Delivery::Read.notifies(NotifyPolicy::All, Presence::Available));
}

#[test]
fn blocked_and_missing() {
    let mut inbox = inbox();
    inbox.set_blocked(["Spam[mer]"]);
    assert!(inbox.is_blocked("spam{mer}"));
    assert_eq!(
        inbox.push(&id("room"), Message::text("SPAM{MER}", 1, "@ana buy")),
        Delivery::Blocked
    );
    assert_eq!(inbox.get(&id("room")).unwrap().messages.len(), 0);
    assert_eq!(
        inbox.push(&id("gone"), Message::text("bo", 1, "x")),
        Delivery::NoConversation
    );
}

#[test]
fn pushed_text_is_sanitized() {
    let mut inbox = inbox();
    inbox.push(
        &id("room"),
        Message::text("b\u{1b}]0;x\u{7}o", 1, "a\u{202e}b\tc"),
    );
    let m = &inbox.get(&id("room")).unwrap().messages[0];
    assert_eq!((m.author.as_str(), m.body.as_str()), ("bo", "ab    c"));
}

#[test]
fn limit_keeps_first_unread_in_step() {
    let mut inbox = inbox();
    inbox.set_message_limit(3);
    let room = id("room");
    inbox.push(&room, Message::text("ana", 0, "mine"));
    for t in 1..=4 {
        inbox.push(&room, Message::text("bo", t, "x"));
    }
    let c = inbox.get(&room).unwrap();
    assert_eq!(c.messages.len(), 3);
    assert_eq!(c.first_unread, Some(0));
    assert_eq!(c.messages[0].time_utc, 2);
}

#[test]
fn next_unread_prefers_mentions_and_wraps() {
    let mut inbox = inbox();
    assert_eq!(inbox.next_unread(None), None);
    inbox.push(&id("room"), Message::text("bo", 1, "hi"));
    inbox.push(&id("notes"), Message::text("bo", 1, "hi"));
    assert_eq!(inbox.next_unread(None), Some(&id("room")));
    assert_eq!(inbox.next_unread(Some(&id("room"))), Some(&id("notes")));
    assert_eq!(inbox.next_unread(Some(&id("notes"))), Some(&id("room")));
    inbox.push(&id("dm"), Message::text("bo", 1, "psst"));
    assert_eq!(inbox.next_unread(Some(&id("notes"))), Some(&id("dm")));
}

#[test]
fn message_code_refs() {
    assert_eq!(
        Message::text("a", 0, "see x/a.rs:3 and b.rs:4").code_ref(),
        Some(CodeRef::new("x/a.rs", 3))
    );
    let loc = Message {
        kind: MessageKind::Location {
            path: "a.rs".into(),
            line: 2,
            column: 5,
        },
        ..Message::text("a", 0, "")
    };
    assert_eq!(loc.code_ref().unwrap().to_string(), "a.rs:2:5");
    let snip = Message {
        kind: MessageKind::Snippet {
            path: "b.rs".into(),
            start_line: 3,
            end_line: 7,
            language: "rust".into(),
            code: "let x = 1;".into(),
        },
        ..Message::text("a", 0, "")
    };
    assert_eq!(snip.code_ref().unwrap().end_line, Some(7));
    assert_eq!(Message::system(0, "hi").code_ref(), None);
}

#[test]
fn conversation_topic_and_clear() {
    let mut c = Conversation::new(id("r"), ConversationKind::Room, "#v\u{1b}[1mix");
    assert_eq!(c.title, "#vix");
    c.set_topic(Some("rel\u{2066}ease"));
    assert_eq!(c.topic.as_deref(), Some("release"));
    c.messages.push(Message::text("a", 0, "x"));
    c.unread = 1;
    c.clear();
    assert!(c.messages.is_empty() && c.unread == 0);
}
