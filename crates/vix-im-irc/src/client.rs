//! The client state machine: registration (`CAP LS 302`, SASL PLAIN, `NICK`,
//! `USER`), channel joins, `PING`/`PONG`, and turning server lines into
//! [`Event`]s and App [`Command`]s into lines. Pure: no sockets, no clock.
//!
//! Feed it with [`Client::start`], then [`Client::handle_line`] for every
//! line received and [`Client::command`] for every App request; each returns
//! a [`Step`] holding the lines to send (without CRLF) and the events to
//! report.

use std::fmt;

use base64::Engine as _;
use zeroize::Zeroize as _;

use crate::codec::{Line, server_time_millis};
use crate::ctcp;
use crate::isupport::{CaseMapping, Isupport};
use crate::split::{self, MAX_LINE, TextError};

/// IRCv3 capabilities this client asks for when the server offers them.
pub const WANTED_CAPS: [&str; 4] = ["server-time", "message-tags", "sasl", "account-tag"];

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// A secret that never shows in `Debug` output and is wiped from memory when
/// dropped.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    /// Wrap a password supplied by the caller (for example from an
    /// environment variable). It is used once, for SASL, then wiped.
    #[must_use]
    pub fn new(secret: String) -> Password {
        Password(secret)
    }
}

impl fmt::Debug for Password {
    /// Never prints the secret: `Debug` output (logs, panics, test failures) shows only `Password(<redacted>)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(<redacted>)")
    }
}

impl Drop for Password {
    /// Zeroize the password bytes on drop so the secret does not linger in freed memory.
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// SASL PLAIN credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sasl {
    /// The account name (authentication identity).
    pub user: String,
    /// The account password; its `Debug` output is redacted.
    pub password: Password,
}

/// Who to register as and what to join.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The nick to ask for; `_` is appended while the server says it is in use.
    pub nick: String,
    /// The user (ident) name sent in `USER`.
    pub user: String,
    /// The real name sent in `USER`.
    pub realname: String,
    /// Channels to join once registered.
    pub channels: Vec<String>,
    /// SASL PLAIN credentials, used only when the server offers `sasl`.
    pub sasl: Option<Sasl>,
}

/// A request from the App.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    /// Join a channel (queued until registration completes).
    Join(String),
    /// Leave a channel, with an optional reason.
    Part {
        /// The channel.
        channel: String,
        /// The part message.
        reason: Option<String>,
    },
    /// Send a message to a channel or nick. Line breaks start new messages;
    /// long text is split to fit the line limit.
    Privmsg {
        /// The channel or nick.
        target: String,
        /// The message text.
        text: String,
    },
    /// Send a CTCP `ACTION` (`/me`).
    Action {
        /// The channel or nick.
        target: String,
        /// The action text.
        text: String,
    },
    /// Change nick.
    Nick(String),
    /// Query (`None`) or set a channel's topic.
    Topic {
        /// The channel.
        channel: String,
        /// The new topic, or `None` to ask for the current one.
        topic: Option<String>,
    },
    /// Leave the server, with an optional reason.
    Quit(Option<String>),
}

/// What kind of problem an [`Event::Error`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The nick asked for after registration is taken (`433`).
    NickInUse,
    /// SASL authentication failed or was aborted (`902`, `904`-`908`).
    SaslFailed,
    /// The server sent an error numeric (`400`-`599`).
    Numeric(u16),
    /// The server sent `ERROR` (it is about to close the connection).
    Server,
    /// An App command was refused before sending (bad name, empty text,
    /// not registered yet).
    InvalidCommand,
}

/// Something the App should show or act on.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// Registration finished (`001`); `nick` is the nick the server gave us.
    Connected {
        /// Our nick.
        nick: String,
    },
    /// We joined `channel`.
    Joined {
        /// The channel.
        channel: String,
    },
    /// We left `channel` (by `PART` or `KICK`).
    Parted {
        /// The channel.
        channel: String,
        /// The part or kick reason, if any.
        reason: Option<String>,
    },
    /// Someone else joined a channel we are in.
    UserJoined {
        /// The channel.
        channel: String,
        /// Their nick.
        nick: String,
    },
    /// Someone else left a channel (by `PART` or `KICK`).
    UserParted {
        /// The channel.
        channel: String,
        /// Their nick.
        nick: String,
        /// The reason, if any.
        reason: Option<String>,
    },
    /// Someone else quit the server.
    UserQuit {
        /// Their nick.
        nick: String,
        /// The quit reason, if any.
        reason: Option<String>,
    },
    /// A `PRIVMSG` (or CTCP `ACTION`). The text is raw: the App sanitizes it
    /// before storing or drawing it.
    Message {
        /// The channel, or our own nick for a direct message.
        target: String,
        /// The sender's nick (unverified unless `from_account` is set).
        from: String,
        /// The sender's account as confirmed by the server's `account` tag.
        from_account: Option<String>,
        /// The message text (without CTCP framing).
        text: String,
        /// Whether this was a `/me` action.
        is_action: bool,
        /// The server's `server-time`, in UTC milliseconds since the epoch;
        /// `None` when the server sent none (the App uses its own clock).
        time: Option<i64>,
    },
    /// A `NOTICE`.
    Notice {
        /// The channel, our nick, or `*` before registration.
        target: String,
        /// The sender's nick or the server name.
        from: String,
        /// The notice text (raw; the App sanitizes it).
        text: String,
        /// The server's `server-time` in UTC milliseconds, if sent.
        time: Option<i64>,
    },
    /// A channel topic (on join, on query, or when someone changes it).
    Topic {
        /// The channel.
        channel: String,
        /// The topic, or `None` when the channel has none.
        topic: Option<String>,
        /// Who changed it, when this is a live change.
        set_by: Option<String>,
    },
    /// The member list of a channel (all `353` lines up to `366`), with
    /// status prefixes (`@`, `+`, ...) removed.
    Names {
        /// The channel.
        channel: String,
        /// The nicks.
        nicks: Vec<String>,
    },
    /// A nick changed; `is_self` when it was ours.
    NickChanged {
        /// The old nick.
        old: String,
        /// The new nick.
        new: String,
        /// Whether it was our own nick.
        is_self: bool,
    },
    /// Something went wrong; the connection may still be usable.
    Error {
        /// The kind of problem.
        kind: ErrorKind,
        /// The server's text or a short description (never a credential).
        detail: String,
    },
    /// The connection ended.
    Disconnected {
        /// Why (the server's `ERROR` text, an I/O error, or a quit).
        reason: String,
    },
    /// The server declared how its nicks and channel names compare.
    CaseMapping {
        /// Its `CASEMAPPING`.
        mapping: CaseMapping,
    },
}

/// The result of one input: lines to send (without CRLF) and events.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Step {
    /// Lines to write to the server, in order, each without its CRLF.
    pub send: Vec<String>,
    /// Events for the App, in order.
    pub events: Vec<Event>,
}

impl Step {
    /// Wipe every outgoing wire line in `send` (e.g. base64 SASL
    /// `AUTHENTICATE` payloads or `PASS` / `NickServ` credentials) in place.
    pub fn zeroize_send(&mut self) {
        for line in &mut self.send {
            line.zeroize();
        }
        self.send.clear();
    }
}

impl Step {
    /// Queue one outgoing protocol line (already without its CRLF).
    ///
    /// Encoding can only fail on a programming error (every name was validated or
    /// came from the server), so a failure silently drops the line instead of
    /// sending something malformed.
    fn line(&mut self, command: &str, params: &[&str]) {
        // Every name in an outgoing line was checked or came from the
        // server's own lines, so this only fails on a bug; drop the line
        // rather than send a broken one.
        if let Ok(wire) = Line::new(command, params).to_wire() {
            self.send.push(wire);
        }
    }

    /// Queue one [`Event`] for the App.
    fn event(&mut self, event: Event) {
        self.events.push(event);
    }
}

/// Where the connection handshake currently is. It normally advances `Idle -> CapLs -> CapReq -> (Sasl) -> Registering -> Registered`; `001` forces `Registered` from any phase because a server without CAP support welcomes us without any negotiation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Before [`Client::start`].
    Idle,
    /// Collecting `CAP LS` replies.
    CapLs,
    /// Waiting for `CAP ACK`/`NAK`.
    CapReq,
    /// Running SASL.
    Sasl,
    /// `CAP END` sent (or no CAP support); waiting for `001`.
    Registering,
    /// Registered.
    Registered,
    /// Quit sent or `ERROR` received.
    Closed,
}

/// The IRC client state machine. See the module docs.
#[derive(Debug)]
pub struct Client {
    /// The caller's settings. The SASL credentials inside are cleared as soon as the handshake no longer needs them.
    config: Config,
    /// Handshake progress.
    phase: Phase,
    /// Our current nick: the configured one, a retry variant after a collision, or what the server assigned on `001`.
    nick: String,
    /// Server parameters learned from `005` (casemapping, nick length, channel prefixes).
    isupport: Isupport,
    /// Capabilities from `CAP LS` as `(name, optional value)`.
    offered: Vec<(String, Option<String>)>,
    /// Capabilities the server acknowledged (`CAP ACK`), minus any it later disabled.
    enabled: Vec<String>,
    /// Channels requested before registration; joined once `001` arrives.
    pending_joins: Vec<String>,
    /// Per-channel nick lists being accumulated across `353` lines until `366`.
    names: Vec<(String, Vec<String>)>,
    /// How many collisions we have retried; capped at `MAX_NICK_RETRIES`.
    nick_retries: u8,
}

/// How many times registration retries a taken nick before giving up and
/// reporting [`ErrorKind::NickInUse`].
const MAX_NICK_RETRIES: u8 = 5;

/// Bytes kept free on outgoing lines for the `:nick!user@host ` prefix the
/// server adds when it relays our message, so others receive it whole.
fn relay_reserve(nick: &str, user: &str) -> usize {
    // ':' nick '!' '~' user '@' host(<=63) ' '
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "RCA-EXC-2: two live strings plus 68 cannot exceed the address space"
    )]
    let reserve = nick.len() + user.len() + 63 + 5;
    reserve
}

impl Client {
    /// A client that will register as `config` says.
    #[must_use]
    pub fn new(config: Config) -> Client {
        let nick = config.nick.clone();
        let pending_joins = config.channels.clone();
        Client {
            config,
            phase: Phase::Idle,
            nick,
            isupport: Isupport::default(),
            offered: Vec::new(),
            enabled: Vec::new(),
            pending_joins,
            names: Vec::new(),
            nick_retries: 0,
        }
    }

    /// Our current nick.
    #[must_use]
    pub fn nick(&self) -> &str {
        &self.nick
    }

    /// The server's declared `CASEMAPPING`, `NICKLEN` and `CHANTYPES`.
    #[must_use]
    pub fn isupport(&self) -> &Isupport {
        &self.isupport
    }

    /// The capabilities the server acknowledged.
    #[must_use]
    pub fn enabled_caps(&self) -> &[String] {
        &self.enabled
    }

    /// Whether registration has finished (`001` received).
    #[must_use]
    pub fn is_registered(&self) -> bool {
        self.phase == Phase::Registered
    }

    /// Whether `name` is our own nick under the server's case mapping.
    #[must_use]
    pub fn is_me(&self, name: &str) -> bool {
        self.isupport.casemapping.same(name, &self.nick)
    }

    /// The opening lines: `CAP LS 302`, `NICK`, `USER`. The server holds
    /// registration until `CAP END`, which this client sends once capability
    /// negotiation (and SASL) is done.
    ///
    /// # Errors
    /// [`TextError::BadName`] when the configured nick or user name is
    /// unusable (empty, spaces, control characters), so nothing is sent.
    pub fn start(&mut self) -> Result<Step, TextError> {
        split::check_name(&self.config.nick)?;
        split::check_name(&self.config.user)?;
        let mut step = Step::default();
        step.line("CAP", &["LS", "302"]);
        step.line("NICK", &[&self.config.nick]);
        let realname = split::clean_single_line(&self.config.realname);
        let realname = if realname.is_empty() {
            self.config.nick.clone()
        } else {
            realname
        };
        step.line("USER", &[&self.config.user, "0", "*", &realname]);
        self.phase = Phase::CapLs;
        Ok(step)
    }

    /// Handle one line received from the server. Unparseable lines are
    /// ignored.
    #[must_use]
    pub fn handle_line(&mut self, raw: &str) -> Step {
        let mut step = Step::default();
        let Ok(line) = Line::parse(raw) else {
            return step;
        };
        match line.command.as_str() {
            "PING" => step.line(
                "PONG",
                &line.params.iter().map(String::as_str).collect::<Vec<_>>(),
            ),
            "CAP" => self.on_cap(&line, &mut step),
            "AUTHENTICATE" => self.on_authenticate(&line, &mut step),
            "903" => self.end_cap(&mut step),
            "902" | "904" | "905" | "906" | "907" | "908" => {
                if self.phase == Phase::Sasl {
                    step.event(Event::Error {
                        kind: ErrorKind::SaslFailed,
                        detail: line.params.last().map_or_else(String::new, Clone::clone),
                    });
                    self.end_cap(&mut step);
                }
            }
            "001" => self.on_welcome(&line, &mut step),
            "005" => {
                let tokens = line.params.get(1..).map_or(&[][..], |t| t);
                let before = self.isupport.casemapping;
                self.isupport.apply(tokens);
                let mapping = self.isupport.casemapping;
                if mapping != before {
                    step.event(Event::CaseMapping { mapping });
                }
            }
            "433" if self.phase != Phase::Registered && self.nick_retries < MAX_NICK_RETRIES => {
                self.retry_nick(&mut step);
            }
            "332" => step.event(Event::Topic {
                channel: line.param(1).to_string(),
                topic: Some(line.param(2).to_string()),
                set_by: None,
            }),
            "331" => step.event(Event::Topic {
                channel: line.param(1).to_string(),
                topic: None,
                set_by: None,
            }),
            "353" => self.on_names(&line),
            "366" => self.on_end_names(&line, &mut step),
            "JOIN" => self.on_join(&line, &mut step),
            "PART" => self.on_part(&line, &mut step),
            "KICK" => self.on_kick(&line, &mut step),
            "QUIT" => step.event(Event::UserQuit {
                nick: line.source_nick().to_string(),
                reason: line.params.first().cloned().filter(|r| !r.is_empty()),
            }),
            "NICK" => self.on_nick(&line, &mut step),
            "TOPIC" => step.event(Event::Topic {
                channel: line.param(0).to_string(),
                topic: Some(line.param(1).to_string()).filter(|t| !t.is_empty()),
                set_by: Some(line.source_nick().to_string()),
            }),
            "PRIVMSG" => self.on_privmsg(&line, &mut step),
            "NOTICE" => step.event(Event::Notice {
                target: line.param(0).to_string(),
                from: line.source_nick().to_string(),
                text: line.param(1).to_string(),
                time: Self::time_of(&line),
            }),
            "ERROR" => {
                self.phase = Phase::Closed;
                step.event(Event::Error {
                    kind: ErrorKind::Server,
                    detail: line.param(0).to_string(),
                });
            }
            numeric => Self::on_other(numeric, &line, &mut step),
        }
        step
    }

    /// Turn an App command into lines. A refused command yields an
    /// [`Event::Error`] of kind [`ErrorKind::InvalidCommand`] and sends
    /// nothing. Our own messages are not echoed back as events: the App
    /// records what it sent.
    #[must_use]
    pub fn command(&mut self, command: Command) -> Step {
        let mut step = Step::default();
        if let Err(e) = self.try_command(command, &mut step) {
            step.send.clear();
            step.event(Event::Error {
                kind: ErrorKind::InvalidCommand,
                detail: e.to_string(),
            });
        }
        step
    }

    /// Validate and execute one [`Command`], queueing wire lines into `step`.
    ///
    /// Before registration (`001`) `JOIN`s are parked in `pending_joins` and sent
    /// after the welcome; every other command fails with
    /// [`TextError::NotRegistered`].
    fn try_command(&mut self, command: Command, step: &mut Step) -> Result<(), TextError> {
        let registered = self.phase == Phase::Registered;
        match command {
            Command::Join(channel) => {
                split::check_name(&channel)?;
                if registered {
                    step.line("JOIN", &[&channel]);
                } else {
                    self.pending_joins.push(channel);
                }
            }
            Command::Part { channel, reason } => {
                split::check_name(&channel)?;
                Self::need_registered(registered)?;
                match reason.map(|r| split::clean_single_line(&r)) {
                    Some(r) if !r.is_empty() => step.line("PART", &[&channel, &r]),
                    _ => step.line("PART", &[&channel]),
                }
            }
            Command::Privmsg { target, text } => {
                Self::need_registered(registered)?;
                step.send.extend(split::privmsg_lines(
                    &target,
                    &text,
                    false,
                    self.max_line(),
                )?);
            }
            Command::Action { target, text } => {
                Self::need_registered(registered)?;
                step.send
                    .extend(split::privmsg_lines(&target, &text, true, self.max_line())?);
            }
            Command::Nick(nick) => {
                split::check_name(&nick)?;
                if !registered {
                    nick.clone_into(&mut self.nick);
                }
                step.line("NICK", &[&nick]);
            }
            Command::Topic { channel, topic } => {
                split::check_name(&channel)?;
                Self::need_registered(registered)?;
                match topic {
                    // An empty string clears the topic, so it is sent as `:`.
                    Some(t) => step.line("TOPIC", &[&channel, &split::clean_single_line(&t)]),
                    None => step.line("TOPIC", &[&channel]),
                }
            }
            Command::Quit(reason) => {
                match reason.map(|r| split::clean_single_line(&r)) {
                    Some(r) if !r.is_empty() => step.line("QUIT", &[&r]),
                    _ => step.line("QUIT", &[]),
                }
                self.phase = Phase::Closed;
            }
        }
        Ok(())
    }

    /// `Ok` when the connection is registered, else [`TextError::NotRegistered`].
    fn need_registered(registered: bool) -> Result<(), TextError> {
        if registered {
            Ok(())
        } else {
            Err(TextError::NotRegistered)
        }
    }

    /// The most text one outgoing message may carry: the 512-byte line limit minus what the server will prepend when relaying (our `nick!user@host` prefix, see `relay_reserve`).
    fn max_line(&self) -> usize {
        // A prefix longer than the whole line leaves no room for text.
        sub_or(MAX_LINE, relay_reserve(&self.nick, &self.config.user), 0)
    }

    /// The IRCv3 `server-time` tag of `line` in Unix milliseconds, if present and well formed.
    fn time_of(line: &Line) -> Option<i64> {
        line.tag("time").and_then(server_time_millis)
    }

    /// Handle `CAP` replies. `LS` (possibly spread over several lines; a `*` marker means more follow) accumulates the offered capabilities and, on the last chunk, requests the wanted ones. `ACK` updates the enabled set (a `-name` entry disables one); while a request is outstanding it then starts SASL PLAIN if `sasl` was granted and credentials exist, otherwise ends negotiation. `NAK` ends negotiation so registration still completes without the optional features.
    fn on_cap(&mut self, line: &Line, step: &mut Step) {
        // CAP <target> <sub> [*] :<caps>
        let sub = line.param(1).to_ascii_uppercase();
        let more = line.params.len() > 3 && line.param(2) == "*";
        let caps = if line.params.len() >= 3 {
            line.params.last().map_or("", String::as_str)
        } else {
            ""
        };
        match sub.as_str() {
            "LS" if self.phase == Phase::CapLs => {
                for cap in caps.split(' ').filter(|c| !c.is_empty()) {
                    let (name, value) = match cap.split_once('=') {
                        Some((n, v)) => (n.to_string(), Some(v.to_string())),
                        None => (cap.to_string(), None),
                    };
                    self.offered.push((name, value));
                }
                if !more {
                    self.request_caps(step);
                }
            }
            "ACK" => {
                for cap in caps.split(' ').filter(|c| !c.is_empty()) {
                    // `-name` acknowledges that a capability was disabled.
                    if let Some(gone) = cap.strip_prefix('-') {
                        self.enabled.retain(|c| c != gone);
                    } else if !self.enabled.iter().any(|c| c == cap) {
                        self.enabled.push(cap.to_string());
                    }
                }
                if self.phase == Phase::CapReq {
                    if self.enabled.iter().any(|c| c == "sasl") && self.config.sasl.is_some() {
                        self.phase = Phase::Sasl;
                        step.line("AUTHENTICATE", &["PLAIN"]);
                    } else {
                        self.end_cap(step);
                    }
                }
            }
            "NAK" if self.phase == Phase::CapReq => self.end_cap(step),
            _ => {}
        }
    }

    /// True when the server offered `sasl` and either did not list mechanisms (CAP 3.1) or lists `PLAIN` among them.
    fn sasl_plain_offered(&self) -> bool {
        self.offered.iter().any(|(name, value)| {
            name == "sasl"
                && value
                    .as_deref()
                    .is_none_or(|v| v.split(',').any(|m| m.eq_ignore_ascii_case("PLAIN")))
        })
    }

    /// Send `CAP REQ` for the offered subset of `WANTED_CAPS`.
    ///
    /// `sasl` is only requested when credentials are configured and the server
    /// offers the PLAIN mechanism. With nothing to ask for, negotiation ends at once.
    fn request_caps(&mut self, step: &mut Step) {
        let wanted: Vec<&str> = WANTED_CAPS
            .iter()
            .copied()
            .filter(|w| self.offered.iter().any(|(name, _)| name == w))
            .filter(|w| *w != "sasl" || (self.config.sasl.is_some() && self.sasl_plain_offered()))
            .collect();
        if wanted.is_empty() {
            self.end_cap(step);
        } else {
            self.phase = Phase::CapReq;
            step.line("CAP", &["REQ", &wanted.join(" ")]);
        }
    }

    /// Answer the server's `AUTHENTICATE +` prompt with the SASL PLAIN payload.
    ///
    /// The credentials are taken (`Option::take`) so they are used for exactly one
    /// attempt and cannot be replayed on a reconnect.
    fn on_authenticate(&mut self, line: &Line, step: &mut Step) {
        if self.phase != Phase::Sasl || line.param(0) != "+" {
            return;
        }
        let Some(sasl) = self.config.sasl.take() else {
            step.line("AUTHENTICATE", &["*"]);
            return;
        };
        // authzid NUL authcid NUL passwd; authzid empty (same as authcid).
        let mut plain = Vec::new();
        plain.push(0);
        plain.extend_from_slice(sasl.user.as_bytes());
        plain.push(0);
        plain.extend_from_slice(sasl.password.0.as_bytes());
        let mut encoded = base64::engine::general_purpose::STANDARD.encode(&plain);
        plain.zeroize();
        // `sasl` (and its Password) drops here and is wiped.
        drop(sasl);
        for chunk in encoded.as_bytes().chunks(400) {
            // Base64 is ASCII, so every chunk is valid UTF-8.
            step.line("AUTHENTICATE", &[std::str::from_utf8(chunk).unwrap_or("*")]);
        }
        if encoded.len() % 400 == 0 {
            step.line("AUTHENTICATE", &["+"]);
        }
        encoded.zeroize();
    }

    /// Finish capability negotiation with `CAP END` and move on to registration. The SASL password is dropped here, since it is only needed during the handshake.
    fn end_cap(&mut self, step: &mut Step) {
        // The password is needed for one handshake only.
        self.config.sasl = None;
        if matches!(self.phase, Phase::CapLs | Phase::CapReq | Phase::Sasl) {
            step.line("CAP", &["END"]);
            self.phase = Phase::Registering;
        }
    }

    /// Pick another nickname after a `433` (in use) reply.
    ///
    /// Appends `_`; when the server's `NICKLEN` would be exceeded the last character
    /// is replaced instead so the retry is always legal.
    fn retry_nick(&mut self, step: &mut Step) {
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "RCA-EXC-2: callers retry only while nick_retries < MAX_NICK_RETRIES, so the u8 cannot overflow"
        )]
        {
            self.nick_retries += 1;
        }
        let mut next = format!("{}_", self.nick);
        if let Some(max) = self.isupport.nicklen
            && next.len() > max
        {
            // Out of room: replace the last character instead.
            // NICKLEN is parsed as non-zero (isupport.rs), so max is at least 1.
            let keep = sub_or(max, 1, 0);
            next = self.nick.chars().take(keep).collect();
            next.push('_');
            if next == self.nick {
                next.pop();
                next.push('-');
            }
        }
        step.line("NICK", &[&next]);
        self.nick = next;
    }

    /// Handle `001`: registration is complete. Adopts the nick the server actually assigned, drops any leftover SASL credentials (a server without CAP never needed them), emits [`Event::Connected`] and flushes the parked joins.
    fn on_welcome(&mut self, line: &Line, step: &mut Step) {
        // A server without CAP support goes straight to 001.
        self.config.sasl = None;
        self.phase = Phase::Registered;
        if !line.param(0).is_empty() {
            self.nick = line.param(0).to_string();
        }
        step.event(Event::Connected {
            nick: self.nick.clone(),
        });
        for channel in std::mem::take(&mut self.pending_joins) {
            if split::check_name(&channel).is_ok() {
                step.line("JOIN", &[&channel]);
            }
        }
    }

    /// Accumulate one `353` (`NAMES`) reply chunk for a channel, stripping the membership prefixes (`~&@%+`) so only nicks are kept. The list is emitted on `366`.
    fn on_names(&mut self, line: &Line) {
        // 353 me <type> <channel> :nicks
        let channel = line.param(2).to_string();
        let nicks = line
            .param(3)
            .split(' ')
            .filter(|n| !n.is_empty())
            .map(|n| n.trim_start_matches(['~', '&', '@', '%', '+']).to_string())
            .filter(|n| !n.is_empty());
        if let Some((_, list)) = self.names.iter_mut().find(|(c, _)| *c == channel) {
            list.extend(nicks);
        } else {
            self.names.push((channel, nicks.collect()));
        }
    }

    /// Handle `366` (end of `NAMES`): emit the nicks accumulated for the channel as one [`Event::Names`].
    fn on_end_names(&mut self, line: &Line, step: &mut Step) {
        let channel = line.param(1);
        let at = self.names.iter().position(|(c, _)| c == channel);
        let nicks = at.map_or_default(|i| self.names.swap_remove(i).1);
        step.event(Event::Names {
            channel: channel.to_string(),
            nicks,
        });
    }

    /// A `JOIN`: our own is [`Event::Joined`], anyone else's is [`Event::UserJoined`].
    fn on_join(&self, line: &Line, step: &mut Step) {
        let channel = line.param(0).to_string();
        let who = line.source_nick();
        if self.is_me(who) {
            step.event(Event::Joined { channel });
        } else {
            step.event(Event::UserJoined {
                channel,
                nick: who.to_string(),
            });
        }
    }

    /// A `PART`: our own is [`Event::Parted`], anyone else's is [`Event::UserParted`]; an empty reason is reported as `None`.
    fn on_part(&self, line: &Line, step: &mut Step) {
        let channel = line.param(0).to_string();
        let reason = line.params.get(1).cloned().filter(|r| !r.is_empty());
        let who = line.source_nick();
        if self.is_me(who) {
            step.event(Event::Parted { channel, reason });
        } else {
            step.event(Event::UserParted {
                channel,
                nick: who.to_string(),
                reason,
            });
        }
    }

    /// A `KICK`: when we are the victim it is reported as our own [`Event::Parted`], otherwise the victim leaves as a [`Event::UserParted`].
    fn on_kick(&self, line: &Line, step: &mut Step) {
        // KICK <channel> <nick> [:reason]
        let channel = line.param(0).to_string();
        let victim = line.param(1);
        let reason = line.params.get(2).cloned().filter(|r| !r.is_empty());
        if self.is_me(victim) {
            step.event(Event::Parted { channel, reason });
        } else {
            step.event(Event::UserParted {
                channel,
                nick: victim.to_string(),
                reason,
            });
        }
    }

    /// A `NICK` change; tracks our own new nick so later `is_me` checks stay correct.
    fn on_nick(&mut self, line: &Line, step: &mut Step) {
        let old = line.source_nick().to_string();
        let new = line.param(0).to_string();
        let is_self = self.is_me(&old);
        if is_self {
            self.nick.clone_from(&new);
        }
        step.event(Event::NickChanged { old, new, is_self });
    }

    /// A `PRIVMSG` body: decodes a CTCP `ACTION` (`/me`) and silently ignores any other CTCP request, which is never answered.
    fn on_privmsg(&self, line: &Line, step: &mut Step) {
        let body = line.param(1);
        let (text, is_action) = match ctcp::decode_action(body) {
            Some(text) => (text, true),
            // Other CTCP requests are ignored and never answered.
            None if ctcp::is_ctcp(body) => return,
            None => (body, false),
        };
        let from_account = if self.enabled.iter().any(|c| c == "account-tag") {
            line.tag("account").map(str::to_string)
        } else {
            None
        };
        step.event(Event::Message {
            target: line.param(0).to_string(),
            from: line.source_nick().to_string(),
            from_account,
            text: text.to_string(),
            is_action,
            time: Self::time_of(line),
        });
    }

    /// Turn a numeric error reply (400-599, exactly three digits) into an [`Event::Error`] (`433` becomes [`ErrorKind::NickInUse`], the rest [`ErrorKind::Numeric`]); every other command is ignored.
    fn on_other(command: &str, line: &Line, step: &mut Step) {
        let Ok(code) = command.parse::<u16>() else {
            return;
        };
        if command.len() != 3 || !(400..600).contains(&code) {
            return;
        }
        let kind = if code == 433 {
            ErrorKind::NickInUse
        } else {
            ErrorKind::Numeric(code)
        };
        // Skip our own nick (param 0); the rest names the subject and reason.
        let detail = line.params.get(1..).map_or(&[][..], |t| t).join(" ");
        step.event(Event::Error { kind, detail });
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod cov_tests;
