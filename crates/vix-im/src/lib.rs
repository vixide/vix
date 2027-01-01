//! The pure core of Vix's IM menu (spec: `spec/instant-message`).
//!
//! Conversations and their messages, presence and notification policy,
//! `@nick` mentions under IRC case mapping, unread tracking in an
//! [`Inbox`], slash-command parsing ([`parse_input`]), code references in
//! message text ([`find_refs`], [`resolve_in_root`]), the received-text
//! sanitizer ([`sanitize()`]), threads anchored to lines ([`Thread`], [`reanchor`]) and
//! JSONL history ([`history`]).
//!
//! Nothing here does I/O, starts a thread or reads the clock: the App owns
//! sockets, files and time, and hands this crate plain values. Nothing here
//! returns user-facing text either; results are enums the App translates.
//!
//! # Layout
//!
//! This file holds the data model ([`Message`], [`Conversation`], [`Inbox`])
//! and the notification policy ([`should_notify`]); each submodule is one
//! self-contained pure concern, re-exported at the crate root. The App side
//! (IRC transport, Cowork bridge, panel rendering) lives in the App shell (`tui/src/app/im*.rs`); the
//! full behavior is specified in `crates/vix-im/spec/index.md` and the
//! repo-level `spec/instant-message`.
//!
//! # Example
//!
//! ```
//! use vix_im::{CaseMapping, Conversation, ConversationId, ConversationKind};
//! use vix_im::{Delivery, Inbox, Message};
//!
//! let mut inbox = Inbox::new("ana", CaseMapping::Rfc1459);
//! let room = ConversationId::new("irc:libera:#vix");
//! inbox.add(Conversation::new(room.clone(), ConversationKind::Room, "#vix"));
//! let delivery = inbox.push(&room, Message::text("bo", 0, "hi @ana"));
//! assert_eq!(delivery, Delivery::Unread { mention: true });
//! assert_eq!(inbox.total_unread(), 1);
//! ```

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

pub mod command;
pub mod history;
pub mod mention;
pub mod reference;
pub mod sanitize;
pub mod thread;

use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub use command::{Command, CommandError, Input, parse_input};
pub use mention::{CaseMapping, find_mentions, mentions};
pub use reference::{CodeRef, CodeRefMatch, find_refs, parse_ref, resolve_in_root};
pub use sanitize::{sanitize, sanitize_multiline};
pub use thread::{Anchor, Thread, reanchor};

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// What a conversation is with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ConversationKind {
    /// The people in the current Cowork session.
    Session,
    /// An IRC channel (later, a Matrix room).
    Room,
    /// One other person.
    Direct,
    /// Local notes to yourself; works with no connection at all.
    Notes,
}

/// A conversation's identity, chosen by the App (for example
/// `irc:libera:#vix`). Two conversations in one [`Inbox`] never share one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ConversationId(pub String);

impl ConversationId {
    /// Wrap an id.
    #[must_use]
    pub fn new(id: impl Into<String>) -> ConversationId {
        ConversationId(id.into())
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a message carries besides its body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum MessageKind {
    /// Ordinary text.
    Text,
    /// An action, from `/me` (shown as `* author body`).
    Action,
    /// Shared code: a selection from a file.
    Snippet {
        /// The language id for highlighting (`rust`), possibly empty.
        language: String,
        /// The file, relative to the sender's workspace root.
        path: String,
        /// The first line, 1-based.
        start_line: u32,
        /// The last line, 1-based.
        end_line: u32,
        /// The code itself; may span lines.
        code: String,
    },
    /// A shared cursor position.
    Location {
        /// The file, relative to the sender's workspace root.
        path: String,
        /// The line, 1-based.
        line: u32,
        /// The column, 1-based.
        column: u32,
    },
    /// A join, a leave, an error: from the system, not a person.
    System,
}

/// One message in a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Who sent it (a nick, a verified Cowork identity, or empty for
    /// [`MessageKind::System`]).
    pub author: String,
    /// When it was sent, in milliseconds since the Unix epoch, UTC. The App
    /// shows it in the user's locale and time zone.
    pub time_utc: i64,
    /// The text.
    pub body: String,
    /// What else it carries.
    pub kind: MessageKind,
}

impl Message {
    /// A [`MessageKind::Text`] message.
    #[must_use]
    pub fn text(author: impl Into<String>, time_utc: i64, body: impl Into<String>) -> Message {
        Message {
            author: author.into(),
            time_utc,
            body: body.into(),
            kind: MessageKind::Text,
        }
    }

    /// A [`MessageKind::Action`] message.
    #[must_use]
    pub fn action(author: impl Into<String>, time_utc: i64, body: impl Into<String>) -> Message {
        Message {
            kind: MessageKind::Action,
            ..Message::text(author, time_utc, body)
        }
    }

    /// A [`MessageKind::System`] message.
    #[must_use]
    pub fn system(time_utc: i64, body: impl Into<String>) -> Message {
        Message {
            kind: MessageKind::System,
            ..Message::text(String::new(), time_utc, body)
        }
    }

    /// Sanitize every received string in place: author, body, and the
    /// snippet's or location's fields (a snippet's code keeps its lines).
    pub fn sanitize(&mut self) {
        self.author = sanitize(&self.author);
        self.body = sanitize(&self.body);
        match &mut self.kind {
            MessageKind::Snippet {
                language,
                path,
                code,
                ..
            } => {
                *language = sanitize(language);
                *path = sanitize(path);
                *code = sanitize_multiline(code);
            }
            MessageKind::Location { path, .. } => *path = sanitize(path),
            MessageKind::Text | MessageKind::Action | MessageKind::System => {}
        }
    }

    /// The code reference Enter should open on this message: a location's
    /// or snippet's own place, else the first reference in the body.
    #[must_use]
    pub fn code_ref(&self) -> Option<CodeRef> {
        match &self.kind {
            MessageKind::Location { path, line, column } => Some(CodeRef {
                path: path.clone(),
                line: *line,
                column: Some(*column),
                end_line: None,
            }),
            MessageKind::Snippet {
                path,
                start_line,
                end_line,
                ..
            } => Some(CodeRef {
                path: path.clone(),
                line: *start_line,
                column: None,
                end_line: (end_line > start_line).then_some(*end_line),
            }),
            MessageKind::Text | MessageKind::Action | MessageKind::System => find_refs(&self.body)
                .into_iter()
                .next()
                .map(|m| m.reference),
        }
    }
}

/// Your availability, as set by `/status` or the IM menu. It gates
/// notifications only (see [`should_notify`]); it never hides messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Presence {
    /// Around and happy to be notified.
    #[default]
    Available,
    /// Away from the keyboard; notifications still count.
    Away,
    /// Do not disturb: no notifications at all.
    Busy,
}

impl Presence {
    /// Parse `available`, `away` or `busy` (any ASCII case).
    ///
    /// ```
    /// use vix_im::Presence;
    /// assert_eq!(Presence::parse("BUSY"), Some(Presence::Busy));
    /// assert_eq!(Presence::parse("lunch"), None);
    /// ```
    #[must_use]
    pub fn parse(text: &str) -> Option<Presence> {
        match text.to_ascii_lowercase().as_str() {
            "available" => Some(Presence::Available),
            "away" => Some(Presence::Away),
            "busy" => Some(Presence::Busy),
            _ => None,
        }
    }

    /// The setting value (`available`, `away`, `busy`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Presence::Available => "available",
            Presence::Away => "away",
            Presence::Busy => "busy",
        }
    }
}

/// Which messages notify (raise the status-bar marker).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum NotifyPolicy {
    /// Every unread message.
    All,
    /// Only mentions of you and direct messages (the default).
    #[default]
    Mentions,
    /// Nothing.
    Off,
}

impl NotifyPolicy {
    /// The setting value (`all`, `mentions`, `off`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            NotifyPolicy::All => "all",
            NotifyPolicy::Mentions => "mentions",
            NotifyPolicy::Off => "off",
        }
    }
}

impl FromStr for NotifyPolicy {
    type Err = ();

    /// Parse `all`, `mentions` or `off` (any ASCII case).
    fn from_str(text: &str) -> Result<NotifyPolicy, ()> {
        match text.to_ascii_lowercase().as_str() {
            "all" => Ok(NotifyPolicy::All),
            "mentions" => Ok(NotifyPolicy::Mentions),
            "off" => Ok(NotifyPolicy::Off),
            _ => Err(()),
        }
    }
}

/// Whether a new unread message should notify. Busy silences everything;
/// otherwise the policy decides. Notifying never opens or focuses anything:
/// it only raises the status-bar marker.
///
/// `is_mention` is true for an `@nick` mention or any direct message (see
/// [`Delivery::Unread`]).
///
/// ```
/// use vix_im::{should_notify, NotifyPolicy, Presence};
/// assert!(should_notify(NotifyPolicy::Mentions, Presence::Away, true));
/// assert!(!should_notify(NotifyPolicy::All, Presence::Busy, true));
/// ```
#[must_use]
pub fn should_notify(policy: NotifyPolicy, presence: Presence, is_mention: bool) -> bool {
    match (presence, policy) {
        (Presence::Busy, _) | (_, NotifyPolicy::Off) => false,
        (_, NotifyPolicy::All) => true,
        (_, NotifyPolicy::Mentions) => is_mention,
    }
}

/// A named stream of messages with its unread state.
///
/// The unread fields are maintained by [`Inbox::push`] and
/// [`Conversation::mark_read`]; mutate `messages` directly only in tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    /// Its identity.
    pub id: ConversationId,
    /// What it is with.
    pub kind: ConversationKind,
    /// The name to show (`#vix`, a nick, a session name).
    pub title: String,
    /// The messages, oldest first.
    pub messages: Vec<Message>,
    /// How many messages arrived since it was last read.
    pub unread: usize,
    /// The index of the first unread message, if any.
    pub first_unread: Option<usize>,
    /// Whether an unread message mentions you.
    pub mentioned: bool,
    /// The room topic, if it has one.
    pub topic: Option<String>,
}

impl Conversation {
    /// An empty conversation.
    #[must_use]
    pub fn new(
        id: ConversationId,
        kind: ConversationKind,
        title: impl Into<String>,
    ) -> Conversation {
        Conversation {
            id,
            kind,
            title: sanitize(&title.into()),
            messages: Vec::new(),
            unread: 0,
            first_unread: None,
            mentioned: false,
            topic: None,
        }
    }

    /// Set (sanitized) or clear the topic.
    pub fn set_topic(&mut self, topic: Option<&str>) {
        self.topic = topic.map(sanitize);
    }

    /// Clear the unread count, marker and mention.
    pub fn mark_read(&mut self) {
        self.unread = 0;
        self.first_unread = None;
        self.mentioned = false;
    }

    /// Remove every message (the `/clear` command, Clear History).
    pub fn clear(&mut self) {
        self.messages.clear();
        self.mark_read();
    }
}

/// What [`Inbox::push`] did with a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Delivery {
    /// No conversation has that id; nothing was stored.
    NoConversation,
    /// The author is blocked; nothing was stored.
    Blocked,
    /// Stored, and not unread: your own message, or a system message.
    Read,
    /// Stored and counted as unread.
    Unread {
        /// It mentions you (or is a direct message to you).
        mention: bool,
    },
}

impl Delivery {
    /// Whether this delivery should notify, under `policy` and `presence`.
    #[must_use]
    pub fn notifies(self, policy: NotifyPolicy, presence: Presence) -> bool {
        match self {
            Delivery::Unread { mention } => should_notify(policy, presence, mention),
            Delivery::NoConversation | Delivery::Blocked | Delivery::Read => false,
        }
    }
}

/// The default cap on stored messages per conversation; bounds memory for
/// long-lived channels. Change it per inbox with [`Inbox::set_message_limit`].
pub const DEFAULT_MESSAGE_LIMIT: usize = 5_000;

/// Every conversation, with who you are and who you have blocked.
///
/// The inbox is the single owner of unread bookkeeping: all message arrival
/// goes through [`Inbox::push`], which sanitizes, filters blocked authors,
/// classifies the message as read/unread/mention and enforces the size cap.
/// Fields are private so those invariants (for example `first_unread` staying
/// in step with trimming) cannot be bypassed.
#[derive(Debug, Clone)]
pub struct Inbox {
    /// Conversations in the order added (the order the panel lists them).
    conversations: Vec<Conversation>,
    /// Your current nick; messages from it count as your own.
    nick: String,
    /// How nicks compare (blocked list, own-nick test, mention matching).
    mapping: CaseMapping,
    /// Mappings that differ from `mapping`, by conversation id prefix.
    scoped: Vec<(String, CaseMapping)>,
    /// Blocked nicks, compared under `mapping` rather than stored folded so
    /// a later `set_case_mapping` stays correct.
    blocked: Vec<String>,
    /// Per-conversation message cap, always at least 1.
    limit: usize,
}

impl Inbox {
    /// An empty inbox for `nick`, comparing nicks under `mapping`.
    #[must_use]
    pub fn new(nick: impl Into<String>, mapping: CaseMapping) -> Inbox {
        Inbox {
            conversations: Vec::new(),
            nick: nick.into(),
            mapping,
            scoped: Vec::new(),
            blocked: Vec::new(),
            limit: DEFAULT_MESSAGE_LIMIT,
        }
    }

    /// Your nick.
    #[must_use]
    pub fn nick(&self) -> &str {
        &self.nick
    }

    /// Change your nick (after `/nick` is accepted).
    pub fn set_nick(&mut self, nick: impl Into<String>) {
        self.nick = nick.into();
    }

    /// The case mapping nicks compare under.
    #[must_use]
    pub fn case_mapping(&self) -> CaseMapping {
        self.mapping
    }

    /// Use the case mapping a server declared.
    pub fn set_case_mapping(&mut self, mapping: CaseMapping) {
        self.mapping = mapping;
    }

    /// Replace the blocked-nick list.
    pub fn set_blocked<I, S>(&mut self, nicks: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.blocked = nicks.into_iter().map(Into::into).collect();
    }

    /// Compare nicks under `mapping` in every conversation whose id starts
    /// with `prefix` (one server's rooms), whatever [`Inbox::case_mapping`] is.
    pub fn set_case_mapping_for(&mut self, prefix: impl Into<String>, mapping: CaseMapping) {
        let prefix = prefix.into();
        self.scoped.retain(|(p, _)| *p != prefix);
        self.scoped.push((prefix, mapping));
    }

    /// The case mapping nicks compare under in conversation `id`.
    #[must_use]
    pub fn case_mapping_for(&self, id: &ConversationId) -> CaseMapping {
        self.scoped
            .iter()
            .find(|(prefix, _)| id.as_str().starts_with(prefix.as_str()))
            .map_or(self.mapping, |&(_, mapping)| mapping)
    }

    /// Whether `nick` is blocked (under the case mapping).
    #[must_use]
    pub fn is_blocked(&self, nick: &str) -> bool {
        self.blocked.iter().any(|b| self.mapping.nick_eq(b, nick))
    }

    /// Cap stored messages per conversation (at least 1); the oldest go
    /// first.
    pub fn set_message_limit(&mut self, limit: usize) {
        self.limit = limit.max(1);
    }

    /// Add a conversation. `false` (and nothing changes) if one with the
    /// same id is already here.
    pub fn add(&mut self, conversation: Conversation) -> bool {
        if self.get(&conversation.id).is_some() {
            return false;
        }
        self.conversations.push(conversation);
        true
    }

    /// Remove a conversation, returning it.
    pub fn remove(&mut self, id: &ConversationId) -> Option<Conversation> {
        let at = self.index_of(id)?;
        Some(self.conversations.remove(at))
    }

    /// Every conversation, in the order added.
    #[must_use]
    pub fn conversations(&self) -> &[Conversation] {
        &self.conversations
    }

    /// The position of a conversation.
    #[must_use]
    pub fn index_of(&self, id: &ConversationId) -> Option<usize> {
        self.conversations.iter().position(|c| &c.id == id)
    }

    /// A conversation by id.
    #[must_use]
    pub fn get(&self, id: &ConversationId) -> Option<&Conversation> {
        self.conversations.iter().find(|c| &c.id == id)
    }

    /// A conversation by id, to change.
    pub fn get_mut(&mut self, id: &ConversationId) -> Option<&mut Conversation> {
        self.conversations.iter_mut().find(|c| &c.id == id)
    }

    /// Store a message in conversation `id`.
    ///
    /// The message is sanitized first. A blocked author's message is
    /// dropped. Your own messages and system messages are stored as read;
    /// anything else raises the unread count (setting the first-unread
    /// marker if it was clear) and is a mention when it `@`-mentions your
    /// nick or the conversation is [`ConversationKind::Direct`].
    pub fn push(&mut self, id: &ConversationId, mut message: Message) -> Delivery {
        // Sanitize before anything else: the block list and mention test must
        // see the same text that will be stored and displayed.
        message.sanitize();
        let mapping = self.case_mapping_for(id);
        if self
            .blocked
            .iter()
            .any(|b| mapping.nick_eq(b, &message.author))
        {
            return Delivery::Blocked;
        }
        let own = mapping.nick_eq(&message.author, &self.nick);
        // Only prose can mention; a snippet's code or a location is not
        // scanned for `@nick` (it would raise false alarms on decorators).
        let mention = !own
            && match message.kind {
                MessageKind::Text | MessageKind::Action => {
                    mentions(&message.body, &self.nick, mapping)
                }
                _ => false,
            };
        let system = matches!(message.kind, MessageKind::System);
        let limit = self.limit;
        let Some(conversation) = self.get_mut(id) else {
            return Delivery::NoConversation;
        };
        let mention = mention || (!own && !system && conversation.kind == ConversationKind::Direct);
        conversation.messages.push(message);
        // Trim oldest-first. `first_unread` is an index, so it must shift down
        // by the same amount (saturating: an unread marker that was trimmed
        // away now points at the oldest kept message).
        let overflow = sub_or(conversation.messages.len(), limit, 0);
        if overflow > 0 {
            conversation.messages.drain(..overflow);
            conversation.first_unread = conversation.first_unread.map(|i| sub_or(i, overflow, 0));
        }
        if own || system {
            // Answering in a conversation reads it.
            if own {
                conversation.mark_read();
            }
            return Delivery::Read;
        }
        conversation.unread = add_or(conversation.unread, 1, usize::MAX);
        // Only the first unread message sets the marker; later ones keep it.
        conversation
            .first_unread
            .get_or_insert(sub_or(conversation.messages.len(), 1, 0));
        conversation.mentioned |= mention;
        Delivery::Unread { mention }
    }

    /// Mark conversation `id` read. `false` if there is no such
    /// conversation.
    pub fn mark_read(&mut self, id: &ConversationId) -> bool {
        self.get_mut(id).map(Conversation::mark_read).is_some()
    }

    /// The next conversation with unread messages after `after` (wrapping
    /// around, and coming back to `after` itself last), or from the start
    /// when `after` is `None` or unknown. Conversations with a mention come
    /// before those without.
    #[must_use]
    pub fn next_unread(&self, after: Option<&ConversationId>) -> Option<&ConversationId> {
        let len = self.conversations.len();
        let start = after
            .and_then(|id| self.index_of(id))
            .map_or(0, |i| add_or(i, 1, usize::MAX));
        // Walk every conversation once starting at `start`, wrapping; `after`
        // itself comes last (k == len - 1). `% len` is safe: with len == 0
        // the range is empty and the closure never indexes.
        let order = || {
            (0..len).filter_map(|k| {
                self.conversations
                    .get(add_or(start, k, usize::MAX).checked_rem(len)?)
            })
        };
        order()
            .find(|c| c.unread > 0 && c.mentioned)
            .or_else(|| order().find(|c| c.unread > 0))
            .map(|c| &c.id)
    }

    /// The unread count over every conversation.
    #[must_use]
    pub fn total_unread(&self) -> usize {
        self.conversations
            .iter()
            .fold(0, |total, c| add_or(total, c.unread, usize::MAX))
    }

    /// Whether any unread message mentions you.
    #[must_use]
    pub fn has_mention(&self) -> bool {
        self.conversations.iter().any(|c| c.mentioned)
    }
}

#[cfg(test)]
mod tests;
