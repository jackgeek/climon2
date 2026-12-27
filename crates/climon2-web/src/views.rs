//! The connections of web views: each a socket on which a paired browser
//! signed in ([`crate::visitors`]). They are no visitors' any more: they
//! do not count among the visitors, and no visitor takes one's place.
//!
//! A web view has [`HELLO_WITHIN`] from its sign-in to say `hello`, and is
//! told nothing before. From then on it is told what the monitor shows
//! ([`crate::telling`]) and pinged ([`crate::heartbeat`]). What the
//! protocol does not allow, or not yet, closes its socket with 4007
//! and takes no effect: a message that is not as the protocol has it
//! ([`crate::hello`]), one that is too long ([`crate::socket`]), and a
//! request that breaks the rule of all requests ([`crate::asked`]). One
//! that is late or silent is let go without a close code, which its page
//! takes for a lost connection.
//!
//! No web view makes the web monitor wait or hold more than a bounded
//! amount. A message is made only once the one before it has been handed
//! to the connection, so at most one waits, of
//! [`crate::socket::MESSAGE_MOST`] bytes at most, with a pointer to each
//! row the web view was told of. Of its session's bytes no more is sent
//! than its window has room for ([`window`]), and what waits behind them
//! is bounded too ([`crate::showing`]). So a `ping` is never behind more
//! than a window of bytes, and a browser that draws slowly is not let go
//! while something comes from it at least every 15 seconds: an `ack` for
//! each message it drew is enough. There are [`seats::MOST`] web views at
//! most ([`seats`]).
//!
//! A web view starts, approves and cancels the pairing of its own paired
//! browser and of no other place, and is shown that pairing alone
//! ([`crate::pairing`]). Only a connection that signed in and said `hello`
//! is read for a request, so one that is no paired browser starts
//! nothing.
//!
//! A web view turns the notifications of its own paired browser on and
//! off, and of no other: a request names no browser, and acts for the one
//! whose connection it came on ([`crate::push::Subscribers`]).
//!
//! A web view adds a passkey with a challenge that its own connection was
//! given, for the address its paired browser was paired at ([`passkeys`]).
use crate::{
    access::Access,
    asked::{Answer, Code, Refusal, Requests},
    board::Shown,
    browsers::Paired,
    clock::Now,
    heartbeat::Heartbeat,
    hello::{self, Hello, Message, PreferenceSet},
    library::Keys,
    pairing::Starter,
    passkeys::Passkeys,
    policy::{Seen, Violations},
    preferences::{Choice, Preferences},
    push::Subscribers,
    records,
    setup::Setup,
    showing::{Exchange, Said},
    site::Site,
    socket::{Heard, Socket, close},
    telling::Told,
    visitors::Signed,
};
use climon2_platform::waiting::{Interest, Watch};
use serde_json::Value;
use std::{iter::repeat_n, net::TcpStream, sync::Arc, time::Duration};

mod annotating;
mod binding;
mod browsers;
mod copying;
mod counted;
mod deleting;
mod ending;
mod lingering;
mod linking;
mod memory;
mod notifications;
mod pairing;
mod passkeys;
mod pasting;
mod policy;
mod pulling;
mod remembering;
mod revoking;
mod seats;
mod showing;
mod stopping;
mod toasts;
mod window;
mod withdrawing;

pub(crate) use browsers::Arrived;
#[cfg(test)]
pub(crate) use ending::{Carried, Drawn, Reason};
pub(crate) use ending::{Counters, Ended};
pub(crate) use lingering::GRACE;
use pairing::{approves, starts};
pub(crate) use pasting::PASTE_MOST;
pub(crate) use revoking::Revoking;
use seats::Seat;
pub(crate) use seats::{MOST, Why};

/// The most messages read from one web view, and the most written to it,
/// before the others get their turn.
const TURN_MESSAGES: usize = 16;

/// How long a web view has from its sign-in to say `hello` (resolution
/// #1134, M25).
pub(crate) const HELLO_WITHIN: Duration = Duration::from_secs(10);

/// The most bytes of a session on their way to one web view (resolution
/// #1134, M19).
pub(crate) const UNACKNOWLEDGED_BYTES_MOST: usize = window::UNACKNOWLEDGED_MOST;

/// How long a browser has to answer the close of its socket.
pub(crate) const CLOSE_WITHIN: Duration = Duration::from_secs(10);

const PING: &str = "{\"type\":\"ping\"}";
const PONG: &str = "{\"type\":\"pong\"}";
const INPUT_DISCARDED: &str = "{\"type\":\"input_discarded\"}";

/// What every web view of a turn is told, and when, and what it may
/// change.
pub(crate) struct News<'a> {
    /// The turn's time.
    pub(crate) now: Now,
    /// The newest state of the monitor.
    pub(crate) shown: &'a Arc<Shown>,
    /// Where a web view asks for a session, and is told what it shows.
    pub(crate) lines: &'a Exchange,
    pub(crate) setup: &'a Setup,
    /// The keys of the commands, which a web view may change.
    pub(crate) keys: &'a mut Keys,
    pub(crate) preferences: &'a mut Preferences,
    /// The paired browsers, of which a web view may revoke one.
    pub(crate) revoking: &'a mut Revoking,
    /// The pairing under way, which a web view may start, approve and
    /// cancel for its own paired browser.
    pub(crate) site: &'a mut Site,
    /// Who is subscribed to notifications, which a web view may change
    /// for its own paired browser.
    pub(crate) notifications: &'a mut Subscribers,
    /// The passkeys, to which a web view may add one.
    pub(crate) passkeys: &'a Passkeys,
    /// Who can get in, which notes each change that a web view makes.
    pub(crate) access: &'a mut Access,
    /// The newest `browsers` message: the list of paired browsers and
    /// passkeys, with who is connected.
    pub(crate) browsers: &'a str,
    /// What the web views reported of their content security policy
    /// since the last whole minute.
    pub(crate) violations: &'a mut Violations,
}

/// The paired browser of a web view.
#[derive(Debug)]
struct Member {
    paired: Paired,
    /// It as the place that starts a pairing.
    place: Starter,
}

/// How far a web view's connection has come.
#[derive(Debug)]
enum Stage {
    /// It signed in, and has `until` then to say `hello`. The one it said
    /// waits for the web view to be given its seat ([`seats`]).
    Greeting {
        until: Duration,
        hello: Option<Box<Hello>>,
    },
    /// It said `hello`.
    Open(Box<Open>),
    /// Its socket was closed, and its browser has until then to answer.
    Closing(Duration),
}

/// A web view that said `hello`.
#[derive(Debug)]
struct Open {
    /// Its place among the web views there may be. None once its page is
    /// back on another connection, which has it now.
    seat: Option<Seat>,
    heartbeat: Heartbeat,
    /// Whether its last `ping` is still to be answered. Several before the
    /// answer are one.
    asked: bool,
    /// Its requests. Nothing more is read from the web view until the
    /// last one's `result` is said.
    requests: Requests,
    told: Told,
    /// The passkey it began, which it may add.
    passkey: passkeys::Begun,
    /// The session it shows.
    shows: showing::Shows,
    /// The paste it began, whose text has not come whole yet.
    paste: Option<pasting::Begun>,
    /// The latest snapshot that it asked for.
    copying: Option<copying::Run>,
    /// Its latest request for a session's clipboard copy.
    pulling: Option<pulling::Run>,
    /// The number of its `relay_pair` whose pairing runs (`linking`).
    pairing: Option<u64>,
    /// The cases of a policy violation it reported.
    violations: Seen,
    /// How often it was told that its session could not take its input.
    discarded: usize,
}

/// What a web view is said next.
enum Next {
    /// A text message.
    Text(String),
    /// A binary message: bytes of the session it shows.
    Bytes(Vec<u8>),
}

/// One web view's connection.
#[derive(Debug)]
struct View {
    stream: TcpStream,
    socket: Socket,
    browser: Member,
    /// When its connection was accepted, in seconds since the Unix epoch.
    since: u64,
    /// Which challenge it answered ([`Signed::challenge`]).
    challenge: u64,
    stage: Stage,
    /// When its connection was accepted, on the web monitor's clock.
    accepted: Duration,
    /// The close code that the web monitor closed its socket with.
    closed: Option<u16>,
    /// What came from it and what it was sent (`ending`).
    received: ending::Carried,
    sent: ending::Carried,
    /// What it was sent of its sessions before it was closed.
    drawn: ending::Drawn,
    /// How many notifications its paired browser had been sent when it
    /// signed in.
    notified: u64,
}

impl Stage {
    /// Whether the time it has is up at `now`.
    fn late(&self, now: Duration) -> bool {
        matches!(self, Self::Greeting { until, .. } | Self::Closing(until) if now >= *until)
    }

    /// Whether it has given nothing for too long at `now`.
    fn silent(&self, now: Duration) -> bool {
        matches!(self, Self::Open(open) if open.heartbeat.silent(now))
    }

    /// Whether the library's thread keeps nothing for it any more, because
    /// its page is back on another connection.
    fn left(&self) -> bool {
        matches!(self, Self::Open(open) if !open.shows.line().kept())
    }

    /// Something came at `now`.
    fn heard(&mut self, now: Duration) {
        if let Self::Open(open) = self {
            open.heartbeat.heard(now);
        }
    }

    /// Whether nothing more is read from the web view for now: it said
    /// `hello` and has no seat yet, or no room in the monitor's memory, it
    /// has a `result` to come, or as many of its asks wait for the library's
    /// thread as may.
    fn owes(&self) -> bool {
        match self {
            Self::Greeting { hello, .. } => hello.is_some(),
            Self::Open(open) => open.requests.owes() || !open.shows.line().takes_more(),
            Self::Closing(_) => false,
        }
    }

    /// Whether something of its session waits that its window has room
    /// for.
    fn waits(&self) -> bool {
        matches!(self, Self::Open(open) if open.shows.waits())
    }

    /// Takes the message `text`, which came in the turn of `news`. False
    /// when the protocol does not allow it now.
    fn takes(&mut self, text: &str, browser: &Member, news: &mut News<'_>) -> bool {
        match (self, hello::read(text)) {
            // What a browser sent before it read the close is discarded.
            (Self::Closing(_), _) => true,
            (Self::Greeting { hello, .. }, Some(Message::Hello(said))) => {
                *hello = Some(Box::new(said));
                true
            }
            (Self::Open(open), Some(message)) => open.takes(message, browser, news),
            _ => false,
        }
    }

    /// Whether the protocol allows what was `heard` from a web view of
    /// `browser` in the turn of `news`. What it allows is done.
    fn allows(&mut self, heard: &Heard, browser: &Member, news: &mut News<'_>) -> bool {
        match heard {
            Heard::Said(text) => self.takes(text, browser, news),
            Heard::Bytes(bytes) => self.types(bytes, news.now.monotonic),
            Heard::TooLong => false,
            _ => true,
        }
    }

    /// Takes the binary message `bytes`, which came at `now`. False when the protocol does not
    /// allow it: before `hello`, and what [`showing::Shows::typed`]
    /// refuses.
    fn types(&mut self, bytes: &[u8], now: Duration) -> bool {
        match self {
            // What a browser sent before it read the close is discarded.
            Self::Closing(_) => true,
            Self::Open(open) => {
                open.seat.iter_mut().for_each(|seat| seat.typed(now));
                open.shows.typed(bytes)
            }
            Self::Greeting { .. } => false,
        }
    }
}

/// Makes the choice of `value` for the preference `name`, and says
/// whether it is saved. None when there is no such choice: then nothing
/// is changed.
fn chooses(name: &str, value: Value, preferences: &mut Preferences) -> Option<Answer> {
    let saved = preferences.choose(Choice::of(name, value)?);
    Some(saved.map_err(|text| Refusal {
        code: Code::NotSaved,
        text: Some(text),
    }))
}

impl Open {
    /// A web view that said `hello` at `now`, asks for its session on
    /// `line` and has `seat`.
    fn at(now: Duration, line: crate::showing::Line, seat: Seat) -> Self {
        Self {
            seat: Some(seat),
            heartbeat: Heartbeat::from(now),
            asked: false,
            requests: Requests::default(),
            told: Told::default(),
            passkey: passkeys::Begun::default(),
            shows: showing::Shows::on(line),
            paste: None,
            copying: None,
            pulling: None,
            pairing: None,
            violations: Seen::default(),
            discarded: 0,
        }
    }

    /// Takes `message` of a web view of `browser`. False when it is not
    /// allowed after `hello`, and for a request that is a protocol
    /// violation: then nothing is changed. Every request is answered
    /// through [`Requests::answers`], which holds what all requests share.
    fn takes(&mut self, message: Message, browser: &Member, news: &mut News<'_>) -> bool {
        let now = news.now.monotonic;
        let seat = self.seat.iter_mut();
        seat.for_each(|seat| seat.hears(&message, now));
        let requested = self.requested(message, browser, news);
        requested.map_or_else(|taken| taken, |other| self.heard(&other))
    }

    /// Takes `message` when it is a request, of whichever family: gives
    /// whether it was taken, as an error, and otherwise the message back.
    fn requested(
        &mut self,
        message: Message,
        browser: &Member,
        news: &mut News<'_>,
    ) -> Result<Message, bool> {
        let message = self
            .shows(message)
            .and_then(|message| self.reports(message, browser, news))
            .and_then(|message| self.pastes(message))
            .and_then(|message| self.pulls(message))
            .and_then(|message| self.copies(message))
            .and_then(|message| self.annotates(message))
            .and_then(|message| self.deletes(message))
            .and_then(|message| self.toasts(message))
            .and_then(|message| self.taps(message, news))
            .and_then(|message| self.binds(message, news))
            .and_then(|message| self.links(message, browser))
            .and_then(|message| self.settles(message, browser, news))?;
        let message = self.pairs(message, browser, news)?;
        let message = self.gives_key(message, news)?;
        let message = self.notifies(message, browser, news)?;
        let requests = &mut self.requests;
        self.passkey.keeps(message, requests, browser, news)
    }

    /// Takes `message` when it is no request: a `ping` is to be answered,
    /// a `pong` and an `acted` say nothing more, and anything else is not allowed after
    /// `hello`.
    fn heard(&mut self, message: &Message) -> bool {
        match message {
            Message::Ping {} => {
                self.asked = true;
                true
            }
            Message::Pong {} | Message::Acted {} => true,
            _ => false,
        }
    }

    /// Takes `message` when it changes what all web views share: a
    /// preference, or who is paired. Gives whether it was taken, as an
    /// error, and otherwise the message back.
    fn settles(
        &mut self,
        message: Message,
        browser: &Member,
        news: &mut News<'_>,
    ) -> Result<Message, bool> {
        match message {
            Message::PreferenceSet(PreferenceSet { id, name, value }) => {
                let line = self.shows.line();
                let chooses = || {
                    let chosen = chooses(&name, value, news.preferences);
                    toasts::unsaved(line, chosen.as_ref());
                    chosen
                };
                Err(self.requests.answers(id, chooses))
            }
            Message::BrowserRename { id, browser, name } => {
                let renames = || Some(news.revoking.renames(&browser, &name));
                Err(self.requests.answers(id, renames))
            }
            Message::BrowserRevoke {
                id,
                browser: revoked,
            } => {
                let by = &browser.paired.browser;
                let revokes = || Some(news.revoking.revokes(&revoked, by, news.access));
                Err(self.requests.answers(id, revokes))
            }
            other => Ok(other),
        }
    }

    /// Takes `message` when it is a request of a pairing that the web
    /// view's `browser` starts. Gives whether it was taken, as an error,
    /// and otherwise the message back.
    fn pairs(
        &mut self,
        message: Message,
        browser: &Member,
        news: &mut News<'_>,
    ) -> Result<Message, bool> {
        let told = &mut self.told;
        match message {
            Message::PairingStart { id, address } => {
                let starts = || starts(&address, browser, news, told);
                Err(self.requests.answers(id, starts))
            }
            Message::PairingApprove { id, name } => {
                let approves = || Some(approves(&name, browser, news));
                Err(self.requests.answers(id, approves))
            }
            // With none of its own under way it is as the request wants.
            Message::PairingCancel { id } => Err(self.requests.answers(id, || {
                news.site.cancel(&browser.place);
                Some(Ok(()))
            })),
            other => Ok(other),
        }
    }

    /// Takes `message` when it asks for the key that a browser subscribes
    /// to notifications with. Gives whether it was taken, as an error, and
    /// otherwise the message back.
    fn gives_key(&mut self, message: Message, news: &mut News<'_>) -> Result<Message, bool> {
        match message {
            Message::NotificationsKey { id } => {
                let key = || Some(notifications::key(news));
                Err(self.requests.gives(id, ["key"], key))
            }
            other => Ok(other),
        }
    }

    /// Takes `message` when it is a request that changes the notifications
    /// of the web view's `browser`, or one that turns another browser's
    /// off ([`Self::silences`]). Gives whether it was taken, as an
    /// error, and otherwise the message back.
    fn notifies(
        &mut self,
        message: Message,
        browser: &Member,
        news: &mut News<'_>,
    ) -> Result<Message, bool> {
        match message {
            Message::NotificationsOn {
                id,
                endpoint,
                key,
                secret,
                renewal,
            } => {
                let subscription = (endpoint.as_str(), key.as_str(), secret.as_str());
                let turns_on = || notifications::turns_on(subscription, renewal, browser, news);
                Err(self.requests.answers(id, turns_on))
            }
            Message::NotificationsOff { id } => {
                let turns_off = || Some(notifications::turns_off(browser, news));
                Err(self.requests.answers(id, turns_off))
            }
            Message::NotificationsHideNames { id, hide } => {
                let hides = || Some(notifications::hides(hide, browser, news));
                Err(self.requests.answers(id, hides))
            }
            other => self.silences(other, news),
        }
    }

    /// Takes `message` when it turns the notifications of a paired browser
    /// off, which any web view may ask of any. Gives whether it was taken,
    /// as an error, and otherwise the message back.
    fn silences(&mut self, message: Message, news: &mut News<'_>) -> Result<Message, bool> {
        match message {
            Message::BrowserMute { id, browser } => {
                let mutes = || Some(notifications::mutes(&browser, news));
                Err(self.requests.answers(id, mutes))
            }
            other => Ok(other),
        }
    }

    /// The next message for the web view of `browser`. None when there is
    /// nothing to say. What it draws of its session comes last: a `show`
    /// and its bytes follow everything else there is to tell.
    fn next(&mut self, browser: &Member, news: &News<'_>) -> Option<Next> {
        let told = self.next_text(browser, news).map(Next::Text);
        told.or_else(|| self.shows.next().map(drawn))
    }

    /// The `result` that is still to be said to the web view of `browser`.
    fn answers(&mut self, browser: &Member, news: &News<'_>) -> Option<String> {
        self.answered(browser, news);
        self.requests.result()
    }

    /// The `input_discarded` message, when its session could not take some
    /// of its input since it was last told so.
    fn discards(&mut self) -> Option<String> {
        self.shows.line().discarded()?;
        self.discarded += 1;
        Some(INPUT_DISCARDED.to_owned())
    }

    /// The next text message for the web view of `browser` that is not
    /// about what it draws.
    fn next_text(&mut self, browser: &Member, news: &News<'_>) -> Option<String> {
        if std::mem::take(&mut self.asked) {
            return Some(PONG.to_owned());
        }
        if self.heartbeat.pings(news.now.monotonic) {
            return Some(PING.to_owned());
        }
        let input = self.acknowledges().or_else(|| self.discards());
        let result = input.or_else(|| self.answers(browser, news));
        // A page that is back is told no state before it is known how its
        // session stands: it would show its sessions list for a moment.
        if result.is_some() || self.shows.line().comes() {
            return result;
        }
        let offered = news.notifications.is_offered();
        let setup = || news.setup.message(&browser.paired, offered);
        let pairing = news.site.standing(&browser.place, news.now);
        let selection = self.shows.line().selection();
        let availability = self.shows.line().availability();
        let toast = self.shows.line().toast();
        let lists = [
            &selection,
            news.keys.message(),
            &availability,
            news.preferences.message(),
            news.browsers,
            &toast,
        ];
        let told = self.told.next(news.shown, lists, &pairing, setup);
        // A bell rings for a toast that the web view was told of before.
        // After everything else there is to tell: a copy and a snapshot
        // are long. The copy goes first: its user waits for it.
        told.or_else(|| self.shows.line().bell())
            .or_else(|| self.paired())
            .or_else(|| self.pulled())
            .or_else(|| self.copied())
    }
}

/// What is said of a session, as the message that says it.
fn drawn(said: Said) -> Next {
    match said {
        Said::Show { message, .. } => Next::Text(message),
        Said::Bytes(bytes) => Next::Bytes(bytes),
    }
}

impl View {
    /// The web view of a connection that signed in at `now`. Its
    /// connection was accepted as long before the date of `now` as before
    /// its time. Its paired browser had been sent `notified` notifications
    /// by then.
    fn of(signed: Signed, now: Now, notified: u64) -> Self {
        let Signed {
            stream,
            socket,
            browser,
            since,
            challenge,
        } = signed;
        let ago = now.monotonic.saturating_sub(since);
        let place = Starter::browser(&browser.browser);
        Self {
            stream,
            socket,
            browser: Member {
                paired: browser,
                place,
            },
            since: now.wall.saturating_sub(ago).as_secs(),
            challenge,
            stage: Stage::Greeting {
                until: now.monotonic + HELLO_WITHIN,
                hello: None,
            },
            accepted: since,
            closed: None,
            received: ending::Carried::default(),
            sent: ending::Carried::default(),
            drawn: ending::Drawn::default(),
            notified,
        }
    }

    /// The first half of a turn: lets a late one go, and reads what it
    /// sent when it is `ready`. False when its connection is over.
    fn reached(&mut self, ready: bool, news: &mut News<'_>) -> bool {
        !self.stage.late(news.now.monotonic) && self.is_there(ready, news)
    }

    /// Reads what it sent when it is `ready`. False when its connection is
    /// over or was silent for too long. One that seems silent is read
    /// first, so that a web monitor that stood still for a while finds what
    /// came meanwhile. One whose page is back on another connection is over
    /// too: nothing is kept for it any more.
    fn is_there(&mut self, ready: bool, news: &mut News<'_>) -> bool {
        let now = news.now.monotonic;
        let read = ready || self.stage.silent(now);
        !self.stage.left() && (!read || self.listens(news)) && !self.stage.silent(now)
    }

    /// Reads what it sent, a turn's worth at most and nothing after a
    /// request until that has its `result`. False when its connection is
    /// over.
    fn listens(&mut self, news: &mut News<'_>) -> bool {
        for _ in 0..TURN_MESSAGES {
            match self.hear() {
                Heard::Over => return false,
                Heard::Nothing => return true,
                heard => self.hears(&heard, news),
            }
        }
        true
    }

    /// What it sent next: nothing while it has a `result` to come.
    fn hear(&mut self) -> Heard {
        if self.stage.owes() {
            return Heard::Nothing;
        }
        self.socket.hear(&self.stream)
    }

    /// Something came in the turn of `news`: what the protocol does not
    /// allow closes the socket.
    fn hears(&mut self, heard: &Heard, news: &mut News<'_>) {
        self.received.hears(heard);
        self.stage.heard(news.now.monotonic);
        if !self.stage.allows(heard, &self.browser, news) {
            records::protocol_violation(&self.browser.paired);
            self.closes(close::VIOLATION, news.now.monotonic);
        }
    }

    /// Closes its socket with `code` at `now`: from then on it is told
    /// nothing, and what it sends is discarded.
    fn closes(&mut self, code: u16, now: Duration) {
        // One whose close cannot be written is over at its next write.
        self.socket.close(&self.stream, code);
        self.closed = Some(code);
        self.ends_by(now + CLOSE_WITHIN);
    }

    /// Closes its socket with `code` at `now`, unless it is closed already.
    fn parts(&mut self, code: u16, now: Duration) {
        if !matches!(self.stage, Stage::Closing(_)) {
            self.closes(code, now);
        }
    }

    /// Writes what waits, then what there is to say, one message at a time
    /// and no more than the browser takes. False when its connection is
    /// over.
    fn speaks(&mut self, news: &News<'_>) -> bool {
        self.socket.flush(&self.stream) && repeat_n((), TURN_MESSAGES).all(|()| self.says(news))
    }

    /// Says the next message, if there is one and the one before it is
    /// written. False when its connection is over.
    fn says(&mut self, news: &News<'_>) -> bool {
        let Stage::Open(open) = &mut self.stage else {
            return true;
        };
        if self.socket.unsent() {
            return true;
        }
        match open.next(&self.browser, news) {
            Some(Next::Text(text)) => {
                self.sent.takes(text.len());
                self.socket.say(&self.stream, text)
            }
            Some(Next::Bytes(bytes)) => {
                self.sent.takes(bytes.len());
                self.socket.send(&self.stream, bytes)
            }
            None => true,
        }
    }

    /// What it is waited on for: what it sends, and room while something
    /// waits to be written to it. While it has a `result` to come, or as
    /// many asks wait as may, nothing it sends is read, so it is waited
    /// on for room alone, and for nothing when nothing waits to be
    /// written: what its browser sends meanwhile wakes no wait. The
    /// answer is found in the loop's next turn, which a tick brings.
    fn interest(&self) -> Option<Interest> {
        wanted(!self.stage.owes(), self.socket.unsent())
    }

    /// Its slot of a wait, which is idle while it is waited on for
    /// nothing.
    fn watch(&self) -> Watch<'_> {
        let watching = |interest| Watch::new(&self.stream, interest);
        self.interest().map_or_else(Watch::idle, watching)
    }

    /// Whether it is to be attended to without waiting for its
    /// connection: its socket may hold a message that is to be read now,
    /// or something of its session waits that its connection has room
    /// for.
    fn held(&self) -> bool {
        let read = self.socket.may_hold_more() && !self.stage.owes();
        read || (self.stage.waits() && !self.socket.unsent())
    }
}

/// What a connection is waited on for when what it sends `reads` now and
/// something `writes` that waits to be written to it. Nothing when
/// neither.
fn wanted(reads: bool, writes: bool) -> Option<Interest> {
    match (reads, writes) {
        (true, true) => Some(Interest::ReadWrite),
        (true, false) => Some(Interest::Read),
        (false, true) => Some(Interest::Write),
        (false, false) => None,
    }
}

/// Every web view's connection, in the order they signed in.
#[derive(Debug, Default)]
pub(crate) struct Views {
    views: Vec<View>,
    /// The lines of web views whose connections were lost, for their
    /// grace.
    lingering: lingering::Lingering,
    /// When the pages were used whose web views are gone.
    uses: seats::Uses,
    /// The paired browser of each web view that was displaced, or found no
    /// room in the monitor's memory, and that nobody was told of yet.
    displaced: Vec<(Paired, Why)>,
    /// The web views that ended, and that nobody was told of yet.
    ended: Vec<Ended>,
}

impl Views {
    /// Takes the connections that signed in at `now`, and gives each as
    /// it arrived: with the web views its paired browser has from then on.
    /// `notifications` says what each browser was sent until now.
    pub(crate) fn admit(
        &mut self,
        signed: Vec<Signed>,
        now: Now,
        notifications: &Subscribers,
    ) -> Vec<Arrived> {
        let arrived = signed.into_iter().map(|signed| {
            let notified = notifications.sent_to(&signed.browser.id());
            self.views.push(View::of(signed, now, notified));
            self.arrived()
        });
        arrived.collect()
    }

    /// A wait slot for each web view, in order: for what it sends, and
    /// for room to write what waits to be written to it.
    pub(crate) fn watches(&self) -> impl Iterator<Item = Watch<'_>> {
        self.views.iter().map(View::watch)
    }

    /// For each web view, in the order of [`Self::watches`]: whether it
    /// is to be attended to without waiting for its connection, because
    /// its socket may hold a message that was read already.
    pub(crate) fn held(&self) -> impl Iterator<Item = bool> {
        self.views.iter().map(View::held)
    }

    /// Gives each web view its turn: one whose slot of `ready`, in the
    /// order of [`Self::watches`], says so is read, and each is told what
    /// is new in `news`. A preference that one changes is told to those
    /// after it in the same turn, and to those before it in the next. A
    /// browser that one revokes has its every web view closed before
    /// that one is told that it was done.
    /// A browser that one renames is known by its new name to every web
    /// view before that one is told that it was done. Lets go of those
    /// whose connections are over: each ended (`ending`), and the line of
    /// one whose connection was lost is kept for its grace (`lingering`).
    pub(crate) fn attend(&mut self, ready: &[bool], news: &mut News<'_>) {
        self.lingering.turn(news.now.monotonic);
        let mut ready = ready.iter().copied();
        let mut stay = Vec::with_capacity(self.views.len());
        for index in 0..self.views.len() {
            let reached = self.reaches(index, ready.next().unwrap_or_default(), news);
            self.revoked(news);
            self.renamed(news);
            stay.push(reached && self.views[index].speaks(news));
        }
        let mut stay = stay.into_iter();
        let over = self
            .views
            .extract_if(.., |_| !stay.next().unwrap_or_default());
        for view in over.collect::<Vec<_>>() {
            self.ends(&view, news.now.monotonic, news.notifications);
            self.leaves(&view);
            self.lingering.lost(view, news.now.monotonic);
        }
    }

    /// How many web views are connected.
    pub(crate) fn len(&self) -> usize {
        self.views.len()
    }

    /// The paired browser of each connection: one that signed in uses
    /// its pairing, whatever it said since.
    pub(crate) fn paired(&self) -> impl Iterator<Item = &Paired> {
        self.views.iter().map(|view| &view.browser.paired)
    }

    /// The paired browser of each connection, as the place that starts
    /// a pairing: one that signed in is there, whatever it said since.
    pub(crate) fn places(&self) -> impl Iterator<Item = &Starter> {
        self.views.iter().map(|view| &view.browser.place)
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from the web view protocol, its close
    // codes and the acceptance documents' WMSG-01 and WLOSS-01.
    use super::*;
    use crate::{
        board::tests::{row, shown},
        hello::tests::HELLO,
        library::keys_in,
        passkeys::tests::counted,
        preferences::tests::preferences_in,
        push::tests::{Kept, offered},
        request::Addresses,
        showing::Room,
        signin::tests::{HERE, paired_at},
        site::tests::{LIFE, zeros},
        socket::{
            MESSAGE_MOST,
            tests::{browser, closing, connected, framed, rest, roomy},
        },
    };
    use climon2_core::config::web::WebConfig;
    use climon2_test_term::give_up;
    use serde_json::json;
    use std::io::{Read, Write};
    pub(super) use tungstenite::Message as Frame;
    use tungstenite::WebSocket;

    mod wmsg {
        // WMSG-02 and WMSG-03 of the web monitor acceptance documents, at
        // Contract: what every message of a web view is held to, whatever it
        // says, and that the message of each action of the monitor library is
        // read.
        // Each expectation is written from those rows and from the web view
        // protocol's Framing, Requests and Errors sections.
        use super::{AT, FIRST, Frame, HERE, Hall, MILLI, SECOND, WALL, quiet, said, set, told};
        use crate::{
            asked::{Code, tests::CODES},
            browsers,
            clock::Now,
            hello::tests::knows,
            key::tests::{
                BASE_POINT, DOUBLED, ID_OF_DOUBLED, PASSKEY_OF_DOUBLED, text as key_text,
            },
            library::tests::actions::{Asked, messages},
            pairing::Starter,
            passkeys::tests::passkey,
            push::{
                Subscribers,
                tests::{KEY_FILE, SUBSCRIPTION, SUBSCRIPTIONS_FILE},
            },
            request::{Addresses, Post, Posting},
            signin::tests::paired_at,
            site::Site,
            socket::{
                MESSAGE_MOST,
                tests::{closing, framed},
            },
            views::{Stage, passkeys::Begun},
        };
        use climon2_test_term::{browser_passkey::Device, give_up};
        use serde_json::{Value, json};
        use std::{
            collections::BTreeMap,
            io::{Read, Write},
            net::TcpStream,
        };
        use tungstenite::WebSocket;

        /// `message`, a JSON object, with spaces before its end until it is
        /// `bytes` long. It says what it said.
        fn padded(message: &Value, bytes: usize) -> String {
            let text = message.to_string();
            let body = text.strip_suffix('}').unwrap();
            format!("{body}{}}}", " ".repeat(bytes - text.len()))
        }

        /// The browser of the web view at `index` sends `messages`, and a turn
        /// reads what that web view sent and no other's.
        fn sends(hall: &mut Hall, index: usize, mut browser: &TcpStream, messages: Vec<Frame>) {
            browser.write_all(&framed(messages)).unwrap();
            give_up::wait_for("the messages to arrive", || {
                hall.arrived(index).then_some(())
            });
            let ready: Vec<bool> = (0..hall.views.len()).map(|at| at == index).collect();
            hall.turn(&ready, AT);
        }

        /// Two web views that said `hello`, and what the preferences are.
        fn two(hall: &mut Hall) -> [WebSocket<TcpStream>; 2] {
            let first = hall.opened();
            let stream = hall.signs_in();
            sends(hall, 1, &stream, vec![Frame::text(super::HELLO)]);
            let mut second = super::browser(stream);
            assert_eq!(FIRST.map(|_| said(&mut second)), FIRST);
            [first, second]
        }

        /// WMSG-02 (W4, B): a message of 65,536 bytes is taken and does what it
        /// says.
        #[test]
        fn wmsg_02_a_message_at_the_limit_is_accepted() {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            let request =
                json!({ "type": "preference_set", "id": 1, "name": "bell", "value": true });
            let most = padded(&request, MESSAGE_MOST);
            assert_eq!(most.len(), 65_536);
            hall.sent(browser.get_ref(), vec![Frame::text(most)], AT);
            // The end of so long a message may arrive after that turn.
            give_up::wait_for("the answer to arrive", || {
                hall.turn(&[true], AT);
                (!quiet(browser.get_ref())).then_some(())
            });
            assert_eq!(told(&mut browser)["id"], 1);
            assert_eq!(told(&mut browser)["bell"], true);
            assert_eq!(hall.views.len(), 1);
        }

        /// WMSG-02 (B, M21, W4): a message of one byte over 65,536, an unknown
        /// type, an unknown and a missing field, a value out of range, invalid
        /// JSON and a request number that does not rise each close the socket
        /// with 4007. Nothing of the message takes effect, though it asks for
        /// what an allowed one may. The other web view is told nothing of it,
        /// stays, and is answered as before.
        #[test]
        fn wmsg_02_each_violation_closes_with_4007_takes_no_effect_and_leaves_others_alone() {
            // The request that each case is one change of.
            let ask = |id: &str| {
                format!(r#"{{"type":"preference_set","id":{id},"name":"bell","value":true}}"#)
            };
            let whole = ask("6");
            let with = |part: &str, other: &str| {
                assert!(whole.contains(part), "{part}");
                whole.replacen(part, other, 1)
            };
            let over = padded(&serde_json::from_str(&whole).unwrap(), MESSAGE_MOST + 1);
            let violations: Vec<(&str, String)> = vec![
                ("one byte over", over),
                ("an unknown type", with("preference_set", "preference_put")),
                ("no type", with(r#""type":"preference_set","#, "")),
                ("an unknown field", with("}", r#","session":null}"#)),
                ("a missing field", with(r#","value":true"#, "")),
                ("no number", with(r#""id":6,"#, "")),
                ("a value out of range", with("true", r#""on""#)),
                ("a number out of range", ask("-1")),
                ("a number past the largest", ask("18446744073709551616")),
                ("a number that is not whole", ask("6.5")),
                ("invalid JSON", with("}", "")),
                ("no object", format!("[{whole}]")),
                ("a number that stays", ask("5")),
                ("a number that goes backwards", ask("4")),
            ];
            for (name, violation) in violations {
                let mut hall = Hall::new();
                let [mut other, mut wrong] = two(&mut hall);
                let earlier = set(5, "sidebar", json!("closed"));
                sends(&mut hall, 1, wrong.get_ref(), vec![earlier]);
                assert_eq!(told(&mut wrong)["id"], 5, "{name}");
                assert_eq!(said(&mut wrong), "preferences", "{name}");
                hall.turn(&[false, false], AT);
                assert_eq!(said(&mut other), "preferences", "{name}");
                let before = hall.preferences.message().to_owned();

                // The browser sends it whole, reads the close, which is the
                // next thing it is told, and leaves.
                let sent = framed(vec![Frame::text(violation)]);
                let leaving = std::thread::spawn(move || {
                    wrong.get_mut().write_all(&sent).unwrap();
                    let mut closed = [0; 4];
                    wrong.get_mut().read_exact(&mut closed).unwrap();
                    closed
                });
                give_up::wait_for("the close", || {
                    hall.turn(&[true, true], AT);
                    leaving.is_finished().then_some(())
                });
                assert_eq!(leaving.join().unwrap()[..], closing(4007), "{name}");
                give_up::wait_for("the web view to be let go", || {
                    hall.turn(&[true, true], AT);
                    (hall.views.len() == 1).then_some(())
                });
                assert_eq!(hall.preferences.message(), before, "{name}");

                assert!(quiet(other.get_ref()), "{name}");
                hall.sent(other.get_ref(), vec![set(1, "bell", json!(true))], AT);
                assert_eq!(told(&mut other)["id"], 1, "{name}");
                assert_eq!(told(&mut other)["bell"], true, "{name}");
            }
        }

        /// WMSG-02 (W4): a browser that goes on sending after a message that was
        /// too long, and never leaves, is told the close, has 10 seconds on the
        /// web monitor's clock, and is let go then. Nothing it sends meanwhile is
        /// read as a message.
        #[test]
        fn wmsg_02_a_browser_that_stays_after_a_message_too_long_is_let_go_at_10_seconds() {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            let ping = json!({ "type": "ping" });
            let long = Frame::text(padded(&ping, MESSAGE_MOST + 1));
            let after = set(1, "bell", json!(true));
            let before = hall.preferences.message().to_owned();
            let sent = framed(vec![long, after.clone()]);
            let mut stream = browser.get_ref().try_clone().unwrap();
            let sending = std::thread::spawn(move || stream.write_all(&sent).unwrap());
            // The connection can hold all of it unread, so a writer that is
            // done says nothing of what was read: the close does. It is looked
            // for only then, as `quiet` would make the writer's side not wait.
            give_up::wait_for("all of it to be sent and the close to arrive", || {
                hall.turn(&[true], AT + SECOND);
                (sending.is_finished() && !quiet(browser.get_ref())).then_some(())
            });
            sending.join().unwrap();
            let Frame::Close(Some(frame)) = browser.read().unwrap() else {
                panic!("no close");
            };
            assert_eq!((u16::from(frame.code), frame.reason.as_str()), (4007, ""));
            hall.sent(browser.get_ref(), vec![after], AT + SECOND);
            hall.turn(&[true], AT + 11 * SECOND - MILLI);
            assert_eq!(hall.views.len(), 1, "a millisecond before");
            assert_eq!(hall.preferences.message(), before);
            hall.turn(&[true], AT + 11 * SECOND);
            assert_eq!(hall.views.len(), 0);
        }

        /// WMSG-02 (W4): a browser that goes on sending after a message that the
        /// protocol does not allow has the 10 seconds from that message and no
        /// more: what it sends meanwhile is not done, and gives it no more time.
        #[test]
        fn wmsg_02_a_browser_that_goes_on_after_a_violation_gets_no_more_time() {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            let before = hall.preferences.message().to_owned();
            let unknown = Frame::text(json!({ "type": "no_such" }).to_string());
            hall.sent(browser.get_ref(), vec![unknown], AT + SECOND);
            let Frame::Close(Some(frame)) = browser.read().unwrap() else {
                panic!("no close");
            };
            assert_eq!(u16::from(frame.code), 4007);
            let after = set(1, "bell", json!(true));
            hall.sent(browser.get_ref(), vec![after], AT + 6 * SECOND);
            hall.turn(&[true], AT + 11 * SECOND - MILLI);
            assert_eq!(hall.views.len(), 1, "a millisecond before");
            assert_eq!(hall.preferences.message(), before);
            hall.turn(&[true], AT + 11 * SECOND);
            assert_eq!(hall.views.len(), 0);
        }

        /// A way a request can fail: the code of its `result`, and what makes
        /// it fail so.
        type Fails = (&'static str, fn(&mut Hall));

        /// One request that is built: its type, itself with the number `id`,
        /// what must be so before it can be done, and each way it can fail, as
        /// the code of its `result` and what makes it fail so.
        struct Built {
            kind: &'static str,
            request: fn(u64) -> Value,
            before: fn(&mut Hall),
            fails: Vec<Fails>,
        }

        /// The paired browser of the web view that [`Hall::opened`] gives, as
        /// the place that starts a pairing.
        fn place() -> Starter {
            Starter::browser(&paired_at(HERE, "Phone").browser)
        }

        /// The paired browser of the one web view started a pairing, and a
        /// browser entered its code.
        fn a_browser_waits(hall: &mut Hall) {
            let now = Now {
                monotonic: AT,
                wall: WALL,
            };
            let started = hall.site.start(place(), None, HERE, now).unwrap();
            let (code, _) = started.expect("this address");
            let body = json!({ "code": code.text(), "key": key_text(BASE_POINT), "name": "New" });
            let body = body.to_string();
            let posting = Posting {
                post: Post::Pair,
                address: HERE.to_owned(),
                length: body.len(),
            };
            hall.site.post(&posting, body.as_bytes(), now);
        }

        /// The fetch of the one web view's `clipboard_pull` with the number
        /// `id` came to `pulled`.
        fn fetched(hall: &mut Hall, id: u64, pulled: Result<crate::copy::Copy, Code>) {
            let view = hall.lines.asked()[0].view;
            let pulled = pulled.map_err(|code| crate::asked::Refusal { code, text: None });
            hall.lines.pulled(view, id, pulled);
        }

        /// The pairing with a relay that the one web view's `relay_pair`
        /// with the number `id` asks for came to `paired`.
        fn relay_paired(hall: &mut Hall, id: u64, paired: Result<Vec<crate::asked::Field>, Code>) {
            let view = hall.lines.asked()[0].view;
            let paired = paired.map_err(|code| crate::asked::Refusal { code, text: None });
            hall.lines.paired(view, id, paired);
        }

        /// Every request that is built so far. A ticket that builds one adds it
        /// here: [`wmsg_03_every_request_has_exactly_one_result`] fails for one
        /// that is read and is not listed.
        fn built() -> Vec<Built> {
            // What the thread that owns the monitor library answers is
            // given in its place by the test.
            vec![
                Built {
                    kind: "session_select",
                    request: |id| json!({ "type": "session_select", "id": id, "session": "0b7c" }),
                    before: |hall| hall.answers = Some(Ok(())),
                    fails: vec![("gone", |hall| hall.answers = Some(Err(Code::Gone)))],
                },
                Built {
                    kind: "attention_jump",
                    request: |id| json!({ "type": "attention_jump", "id": id }),
                    before: |hall| hall.answers = Some(Ok(())),
                    fails: vec![("unavailable", |hall| {
                        hall.answers = Some(Err(Code::Unavailable))
                    })],
                },
                Built {
                    kind: "session_take_control",
                    request: |id| json!({ "type": "session_take_control", "id": id, "session": "0b7c" }),
                    before: |hall| hall.answers = Some(Ok(())),
                    fails: vec![("unavailable", |hall| {
                        hall.answers = Some(Err(Code::Unavailable))
                    })],
                },
                Built {
                    kind: "session_acknowledge",
                    request: |id| json!({ "type": "session_acknowledge", "id": id, "session": "0b7c" }),
                    before: |hall| hall.answers = Some(Ok(())),
                    fails: vec![("unavailable", |hall| {
                        hall.answers = Some(Err(Code::Unavailable))
                    })],
                },
                Built {
                    kind: "session_delete",
                    request: |id| json!({ "type": "session_delete", "id": id, "session": "0b7c", "offer": "remove" }),
                    before: |hall| hall.answers = Some(Ok(())),
                    fails: vec![
                        ("gone", |hall| hall.answers = Some(Err(Code::Gone))),
                        ("conflict", |hall| hall.answers = Some(Err(Code::Conflict))),
                    ],
                },
                Built {
                    kind: "annotations_set",
                    request: |id| json!({ "type": "annotations_set", "id": id, "session": "0b7c", "name": "api" }),
                    before: |hall| hall.answers = Some(Ok(())),
                    fails: vec![
                        ("gone", |hall| hall.answers = Some(Err(Code::Gone))),
                        ("unavailable", |hall| {
                            hall.answers = Some(Err(Code::Unavailable))
                        }),
                    ],
                },
                Built {
                    kind: "paste",
                    request: |id| json!({ "type": "paste", "id": id, "session": "0b7c", "restoration": 1 }),
                    before: |hall| {
                        hall.answers = Some(Ok(()));
                        a_session_is_shown(hall);
                    },
                    fails: vec![("unavailable", |hall| {
                        hall.answers = Some(Err(Code::Unavailable))
                    })],
                },
                // The copy, or why there is none, waits under the number
                // that the request then has: 3 when it is done, and one
                // more for each way it fails.
                Built {
                    kind: "clipboard_pull",
                    request: |id| json!({ "type": "clipboard_pull", "id": id, "session": "0b7c" }),
                    before: |hall| fetched(hall, 3, Ok(crate::copy::tests::copy("a copy"))),
                    fails: vec![
                        ("gone", |hall| fetched(hall, 4, Err(Code::Gone))),
                        ("no_copy", |hall| fetched(hall, 5, Err(Code::NoCopy))),
                        ("ended", |hall| fetched(hall, 6, Err(Code::Ended))),
                        ("unreachable", |hall| {
                            fetched(hall, 7, Err(Code::Unreachable))
                        }),
                        ("not_arrived", |hall| {
                            fetched(hall, 8, Err(Code::NotArrived))
                        }),
                        ("too_large", |hall| fetched(hall, 9, Err(Code::TooLarge))),
                        ("not_text", |hall| fetched(hall, 10, Err(Code::NotText))),
                        ("abandoned", |hall| fetched(hall, 11, Err(Code::Abandoned))),
                    ],
                },
                Built {
                    kind: "snapshot_take",
                    request: |id| json!({ "type": "snapshot_take", "id": id, "session": "0b7c" }),
                    before: |hall| {
                        let view = hall.lines.asked()[0].view;
                        let rows = crate::snapshot::tests::rows(1, "text");
                        hall.lines.copy(view, "0b7c", std::sync::Arc::new(rows));
                        hall.answers = Some(Ok(()));
                    },
                    fails: vec![
                        ("unavailable", |hall| {
                            hall.answers = Some(Err(Code::Unavailable))
                        }),
                        ("too_large", |hall| hall.answers = Some(Err(Code::TooLarge))),
                        ("no_room", |hall| hall.answers = Some(Err(Code::NoRoom))),
                    ],
                },
                Built {
                    kind: "binding_set",
                    request: |id| json!({ "type": "binding_set", "id": id, "command": "exit", "key": "Ctrl+A", "replace": false }),
                    before: |_| {},
                    fails: vec![
                        ("conflict", |hall| {
                            hall.keys.binds("palette", "Ctrl+A", true);
                        }),
                        ("not_saved", bindings_unwritable),
                    ],
                },
                Built {
                    kind: "binding_remove",
                    request: |id| json!({ "type": "binding_remove", "id": id, "command": "exit", "key": "X" }),
                    before: |_| {},
                    fails: vec![("not_saved", bindings_unwritable)],
                },
                Built {
                    kind: "binding_reset",
                    request: |id| json!({ "type": "binding_reset", "id": id, "command": null }),
                    before: |_| {},
                    fails: vec![("not_saved", |hall| {
                        hall.keys.binds("exit", "Ctrl+A", true);
                        bindings_unwritable(hall);
                        hall.keys.binds("exit", "Ctrl+X", true);
                    })],
                },
                Built {
                    kind: "preference_set",
                    request: |id| json!({ "type": "preference_set", "id": id, "name": "bell", "value": true }),
                    before: |_| {},
                    fails: vec![("not_saved", |hall| {
                        let file = hall.home.path().join(climon2_core::layout::WEB_PREFERENCES);
                        std::fs::create_dir(file).unwrap();
                    })],
                },
                Built {
                    kind: "relay_pair",
                    request: |id| json!({ "type": "relay_pair", "id": id, "relay": null, "address": "yak.lan:7222", "pin": "1234-5678" }),
                    before: |hall| {
                        let paired = ["relay", "name", "suggested", "fingerprint"]
                            .map(|field| (field, json!("x")));
                        let known = [("known", json!(false))];
                        relay_paired(hall, 3, Ok(paired.into_iter().chain(known).collect()));
                    },
                    fails: vec![
                        ("busy", |hall| relay_paired(hall, 4, Err(Code::Busy))),
                        ("invalid", |hall| relay_paired(hall, 5, Err(Code::Invalid))),
                        ("unavailable", |hall| {
                            relay_paired(hall, 6, Err(Code::Unavailable))
                        }),
                        ("gone", |hall| relay_paired(hall, 7, Err(Code::Gone))),
                    ],
                },
                Built {
                    kind: "relay_edit",
                    request: |id| json!({ "type": "relay_edit", "id": id, "relay": "07".repeat(32), "name": "yak", "address": null }),
                    before: |hall| hall.answers = Some(Ok(())),
                    fails: vec![
                        ("gone", |hall| hall.answers = Some(Err(Code::Gone))),
                        ("invalid", |hall| hall.answers = Some(Err(Code::Invalid))),
                    ],
                },
                Built {
                    kind: "relay_disconnect",
                    request: |id| json!({ "type": "relay_disconnect", "id": id, "relay": "07".repeat(32) }),
                    before: |hall| hall.answers = Some(Ok(())),
                    fails: vec![
                        ("gone", |hall| hall.answers = Some(Err(Code::Gone))),
                        ("unavailable", |hall| {
                            hall.answers = Some(Err(Code::Unavailable))
                        }),
                    ],
                },
                Built {
                    kind: "relay_reconnect",
                    request: |id| json!({ "type": "relay_reconnect", "id": id, "relay": "07".repeat(32) }),
                    before: |hall| hall.answers = Some(Ok(())),
                    fails: vec![
                        ("gone", |hall| hall.answers = Some(Err(Code::Gone))),
                        ("unavailable", |hall| {
                            hall.answers = Some(Err(Code::Unavailable))
                        }),
                    ],
                },
                Built {
                    kind: "relay_forget",
                    request: |id| json!({ "type": "relay_forget", "id": id, "relay": "07".repeat(32) }),
                    before: |hall| hall.answers = Some(Ok(())),
                    fails: vec![("unavailable", |hall| {
                        hall.answers = Some(Err(Code::Unavailable))
                    })],
                },
                Built {
                    kind: "pairing_start",
                    request: |id| json!({ "type": "pairing_start", "id": id, "address": HERE }),
                    before: |_| {},
                    // The system gives no randomness for a code.
                    fails: vec![("unavailable", |hall| {
                        let dry = |_: &mut [u8]| Err(std::io::Error::other("dry"));
                        hall.site = Site::new(
                            hall.home.path(),
                            Addresses::new(7280, &[]),
                            dry,
                            crate::site::tests::LIFE,
                        );
                    })],
                },
                Built {
                    kind: "pairing_approve",
                    request: |id| json!({ "type": "pairing_approve", "id": id, "name": "Mine" }),
                    before: a_browser_waits,
                    fails: vec![
                        // No browser waits, and the one that waits cannot be saved.
                        ("unavailable", |hall| assert!(hall.site.cancel(&place()))),
                        ("unavailable", |hall| {
                            crate::key_files::owner_only_file_anew(
                                hall.home.path().join("browsers.json"),
                                "damaged",
                            );
                        }),
                    ],
                },
                Built {
                    kind: "pairing_cancel",
                    request: |id| json!({ "type": "pairing_cancel", "id": id }),
                    before: a_browser_waits,
                    fails: Vec::new(),
                },
                Built {
                    kind: "browser_rename",
                    request: |id| {
                        let (browser, name) = (ID_OF_DOUBLED, "Desk");
                        json!({ "type": "browser_rename", "id": id, "browser": browser, "name": name })
                    },
                    // Another browser is paired.
                    before: |hall| {
                        let laptop = crate::pairing::tests::browser(DOUBLED, "Laptop");
                        browsers::add(hall.home.path(), &laptop, AT).unwrap();
                    },
                    fails: vec![
                        ("gone", |hall| {
                            browsers::remove(hall.home.path(), ID_OF_DOUBLED, &mut || false)
                                .unwrap();
                        }),
                        ("unavailable", |hall| {
                            crate::key_files::owner_only_file_anew(
                                hall.home.path().join("browsers.json"),
                                "{",
                            );
                        }),
                    ],
                },
                Built {
                    kind: "browser_revoke",
                    request: |id| json!({ "type": "browser_revoke", "id": id, "browser": ID_OF_DOUBLED }),
                    // Another browser is paired.
                    before: |hall| {
                        let laptop = crate::pairing::tests::browser(DOUBLED, "Laptop");
                        browsers::add(hall.home.path(), &laptop, AT).unwrap();
                    },
                    fails: vec![
                        ("gone", |hall| {
                            browsers::remove(hall.home.path(), ID_OF_DOUBLED, &mut || false)
                                .unwrap();
                        }),
                        ("unavailable", |hall| {
                            crate::key_files::owner_only_file_anew(
                                hall.home.path().join("browsers.json"),
                                "{",
                            );
                        }),
                    ],
                },
                Built {
                    kind: "browser_mute",
                    request: |id| {
                        let phone = paired_at(HERE, "Phone").browser.key.browser_id();
                        json!({ "type": "browser_mute", "id": id, "browser": phone })
                    },
                    before: subscribed,
                    // Nobody has that ID, not offered, and not written.
                    fails: vec![
                        ("gone", |hall| {
                            let phone = paired_at(HERE, "Phone").browser.key.browser_id();
                            browsers::remove(hall.home.path(), &phone, &mut || false).unwrap();
                        }),
                        ("unavailable", not_offered),
                        ("unavailable", unwritable),
                    ],
                },
                Built {
                    kind: "passkey_begin",
                    request: |id| json!({ "type": "passkey_begin", "id": id }),
                    before: |_| {},
                    // 32 are kept, and a file that holds no passkeys.
                    fails: vec![("full", passkeys_full), ("unavailable", passkeys_damaged)],
                },
                Built {
                    kind: "passkey_add",
                    request: |id| VERIFYING.create(&CHALLENGE, HERE).request(id, "Key"),
                    before: a_passkey_is_begun,
                    fails: vec![("full", passkeys_full), ("unavailable", passkeys_damaged)],
                },
                Built {
                    kind: "passkey_revoke",
                    request: |id| json!({ "type": "passkey_revoke", "id": id, "passkey": PASSKEY_OF_DOUBLED }),
                    before: a_passkey_is_kept,
                    fails: vec![
                        ("gone", |hall| {
                            hall.passkeys
                                .remove(PASSKEY_OF_DOUBLED, &mut || false)
                                .unwrap();
                        }),
                        ("unavailable", passkeys_damaged),
                    ],
                },
                Built {
                    kind: "notifications_key",
                    request: |id| json!({ "type": "notifications_key", "id": id }),
                    before: |_| {},
                    // Not offered, and a key file that holds no key.
                    fails: vec![
                        ("unavailable", not_offered),
                        ("unavailable", |hall| {
                            std::fs::write(hall.home.path().join(KEY_FILE), "damaged").unwrap();
                        }),
                    ],
                },
                Built {
                    kind: "notifications_on",
                    request: |id| subscribe(id, SUBSCRIPTION[0]),
                    before: |_| {},
                    // Not offered, and a file that cannot be replaced.
                    fails: vec![("unavailable", not_offered), ("unavailable", unwritable)],
                },
                Built {
                    kind: "notifications_off",
                    request: |id| json!({ "type": "notifications_off", "id": id }),
                    before: subscribed,
                    fails: vec![("unavailable", not_offered), ("unavailable", unwritable)],
                },
                Built {
                    kind: "notifications_hide_names",
                    request: |id| json!({ "type": "notifications_hide_names", "id": id, "hide": true }),
                    before: subscribed,
                    // Not offered, not on in this browser, and not written.
                    fails: vec![
                        ("unavailable", not_offered),
                        ("unavailable", |hall| {
                            let phone = paired_at(HERE, "Phone").browser;
                            hall.notifications.turn_off(&phone).unwrap();
                        }),
                        ("unavailable", unwritable),
                    ],
                },
            ]
        }

        /// The one web view was sent a `show`, with the number 1.
        fn a_session_is_shown(hall: &mut Hall) {
            let view = hall.lines.asked()[0].view;
            let mut show = crate::showing::tests::show(1, b"");
            show.message = json!({ "type": "show" }).to_string();
            hall.lines.show(view, show);
            hall.turn(&[false], AT);
        }

        /// What follows `request`, when it goes on in another message.
        fn goes_on(request: &Value) -> Option<Frame> {
            let (id, text) = (&request["id"], "x");
            let part = json!({ "type": "part", "id": id, "number": 0, "text": text, "last": true });
            (request["type"] == "paste").then(|| Frame::text(part.to_string()))
        }

        /// The device these tests' passkeys are made by, and the challenge
        /// they are made for.
        const VERIFYING: Device = Device {
            verifies_user: true,
        };
        const CHALLENGE: [u8; 32] = [7; 32];

        /// The one web view was given [`CHALLENGE`] for a passkey.
        fn a_passkey_is_begun(hall: &mut Hall) {
            hall.passkeys.begin().unwrap();
            let Stage::Open(open) = &mut hall.views.views[0].stage else {
                panic!("it said hello");
            };
            open.passkey = Begun::given(CHALLENGE, AT);
        }

        /// One passkey is kept, with the passkey ID [`PASSKEY_OF_DOUBLED`].
        fn a_passkey_is_kept(hall: &mut Hall) {
            hall.passkeys.begin().unwrap();
            hall.passkeys.add(passkey(&[1], "Key")).unwrap();
        }

        /// As many passkeys are kept as may be.
        fn passkeys_full(hall: &mut Hall) {
            hall.passkeys.begin().unwrap();
            for count in 0..32 {
                hall.passkeys.add(passkey(&[count], "Key")).unwrap();
            }
        }

        /// The file of passkeys holds none.
        fn passkeys_damaged(hall: &mut Hall) {
            std::fs::write(hall.home.path().join(crate::passkeys::FILE), "{").unwrap();
        }

        /// The request `id` that turns notifications on, sent to `endpoint`.
        fn subscribe(id: u64, endpoint: &str) -> Value {
            let [_, key, secret] = SUBSCRIPTION;
            json!({ "type": "notifications_on", "id": id, "endpoint": endpoint, "key": key,
                "secret": secret, "renewal": false })
        }

        /// Notifications are not offered.
        fn not_offered(hall: &mut Hall) {
            hall.notifications = Subscribers::none("They are not offered here.");
        }

        /// The paired browser of the one web view has notifications on.
        fn subscribed(hall: &mut Hall) {
            let phone = paired_at(HERE, "Phone").browser;
            // A subscription is kept for a browser that is paired.
            if !browsers::read(hall.home.path())
                .unwrap()
                .iter()
                .any(|paired| paired.browser == phone)
            {
                browsers::add(hall.home.path(), &phone, AT).unwrap();
            }
            let [endpoint, key, secret] = SUBSCRIPTION;
            let turned = hall
                .notifications
                .turn_on(&phone, (endpoint, key, secret), false);
            assert_eq!(turned, Some(Ok(())));
        }

        /// The keys are the defaults, and their file cannot be written: a
        /// folder is in its place.
        fn bindings_unwritable(hall: &mut Hall) {
            hall.keys.resets(None);
            let file = hall.home.path().join(climon2_core::layout::KEYBINDINGS);
            let _ = std::fs::remove_file(&file);
            std::fs::create_dir(&file).unwrap();
        }

        /// The file of subscriptions cannot be replaced: a folder that is
        /// not empty is in its place.
        fn unwritable(hall: &mut Hall) {
            let file = hall.home.path().join(SUBSCRIPTIONS_FILE);
            let _ = std::fs::remove_file(&file);
            std::fs::create_dir(&file).unwrap();
            std::fs::write(file.join("kept"), "x").unwrap();
        }

        /// A request that is refused for what it says: its type, itself with
        /// the number `id`, and the code of its `result`.
        type Said = (&'static str, fn(u64) -> Value, &'static str);

        /// The requests that are refused for what they say, whatever the web
        /// monitor holds: the type, the request with the number `id`, and
        /// the code of its `result`.
        fn refused_as_said() -> Vec<Said> {
            vec![
                // A name of 65 characters.
                (
                    "annotations_set",
                    |id| {
                        let name = "n".repeat(65);
                        json!({ "type": "annotations_set", "id": id, "session": "0b7c", "name": name })
                    },
                    "invalid",
                ),
                // A key that moves between areas, and the key of a command
                // that a setting decides.
                (
                    "binding_set",
                    |id| json!({ "type": "binding_set", "id": id, "command": "exit", "key": "Tab", "replace": true }),
                    "invalid",
                ),
                (
                    "binding_remove",
                    |id| json!({ "type": "binding_remove", "id": id, "command": "session.take_control", "key": "T" }),
                    "invalid",
                ),
                // No passkey was begun on its connection.
                (
                    "passkey_add",
                    |id| VERIFYING.create(&CHALLENGE, HERE).request(id, "Key"),
                    "invalid",
                ),
                (
                    "notifications_on",
                    |id| subscribe(id, "http://push.example.net/push/one"),
                    "push_host",
                ),
                // Nothing of the name is left.
                (
                    "browser_rename",
                    |id| {
                        let (browser, name) = (ID_OF_DOUBLED, " \u{7} ");
                        json!({ "type": "browser_rename", "id": id, "browser": browser, "name": name })
                    },
                    "invalid",
                ),
            ]
        }

        /// The requests whose `result` holds fields of its own when it was
        /// done, and those fields. The `result` of every other request,
        /// and of these when they were not done, holds its type, its
        /// number and its error, and nothing else.
        const GIVES: [(&str, &[&str]); 4] = [
            ("snapshot_take", &["older_omitted"]),
            (
                "relay_pair",
                &["relay", "name", "suggested", "fingerprint", "known"],
            ),
            ("passkey_begin", &["challenge", "user", "exclude"]),
            ("notifications_key", &["key"]),
        ];

        /// The types in the first column of the table under `heading` of the
        /// protocol's document, which ends at the next heading.
        fn listed(heading: &str) -> Vec<&'static str> {
            let document = include_str!("../../../docs/for-humans/protocol/web-view/README.md");
            let (_, table) = document.split_once(heading).unwrap();
            let (table, _) = table.split_once("\n#").unwrap();
            let cells = table.lines().filter_map(|line| line.strip_prefix("| "));
            let cells = cells.filter_map(|row| row.split_once(" |"));
            let ticked = cells.flat_map(|(cell, _)| cell.split('`').skip(1).step_by(2));
            ticked.collect()
        }

        /// Everything `browser` was told that it has not read, by type, but
        /// the answers to its own pings. It asks twice whether the web monitor
        /// is there, a turn each, and what came before the second answer is
        /// everything: a web view is told what waits for it in one turn.
        fn all(
            hall: &mut Hall,
            browser: &mut WebSocket<TcpStream>,
        ) -> BTreeMap<String, Vec<Value>> {
            let mut all = BTreeMap::<String, Vec<Value>>::new();
            for _ in 0..2 {
                let ping = Frame::text(json!({ "type": "ping" }).to_string());
                hall.sent(browser.get_ref(), vec![ping], AT);
                loop {
                    let message = told(browser);
                    let kind = message["type"].as_str().unwrap().to_owned();
                    if kind == "pong" {
                        break;
                    }
                    all.entry(kind).or_default().push(message);
                }
            }
            all
        }

        /// WMSG-03 (B, W10): every request that is built is sent once with
        /// success and once with each error it can have. Each time it gets
        /// exactly one `result`, with its number and an error that is null or of
        /// the closed list. A report gets none. Every request of the protocol
        /// that the web monitor reads is among those sent.
        #[test]
        fn wmsg_03_every_request_has_exactly_one_result() {
            let codes = CODES.map(|(_, word)| word);
            let built = built();
            // What `request`, sent to a web view of `hall`, got as its one
            // `result`, which has the code `code` or no error.
            let answered = |hall: &mut Hall,
                            browser: &mut WebSocket<TcpStream>,
                            request: Value,
                            code: &str| {
                let kind = request["type"].as_str().unwrap().to_owned();
                let mut sent = vec![Frame::text(request.to_string())];
                sent.extend(goes_on(&request));
                hall.sent(browser.get_ref(), sent, AT);
                let mut told = all(hall, browser);
                let results = told.remove("result").unwrap_or_default();
                assert_eq!(results.len(), 1, "{kind} {code}: {results:?}");
                let result = &results[0];
                assert_eq!(result["id"], request["id"], "{kind} {code}");
                let error = &result["error"];
                let mut members = vec!["type", "id", "error"];
                if code.is_empty() {
                    assert_eq!(*error, Value::Null, "{kind}");
                    // A request that gives fields of its own has each of
                    // them, and no other `result` holds anything but its
                    // type, number and error.
                    let gives = GIVES.iter().find(|(gives, _)| *gives == kind);
                    members.extend(gives.map_or(&[][..], |(_, fields)| fields));
                } else {
                    assert_eq!(error["code"], *code, "{kind}");
                    assert!(codes.contains(&code), "{kind} {code}");
                    let text = &error["text"];
                    assert!(text.is_null() || text.is_string(), "{kind} {code}");
                    assert_eq!(error.as_object().unwrap().len(), 2, "{kind} {code}");
                }
                let held: Vec<&str> = result
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(String::as_str)
                    .collect();
                members.sort_unstable();
                assert_eq!(held, members, "{kind} {code}");
                assert!(
                    members
                        .iter()
                        .all(|member| *member == "error" || !result[*member].is_null())
                );
                assert_eq!(hall.views.len(), 1, "{kind} {code}");
            };
            for Built {
                kind,
                request,
                before,
                fails,
            } in &built
            {
                let none: Fails = ("", |_| {});
                for (id, (code, fail)) in (3..).zip([none].iter().chain(fails)) {
                    let mut hall = Hall::new();
                    let mut browser = hall.opened();
                    before(&mut hall);
                    fail(&mut hall);
                    let request = request(id);
                    assert_eq!(request["type"], *kind);
                    answered(&mut hall, &mut browser, request, code);
                }
            }
            for (kind, request, code) in refused_as_said() {
                assert!(built.iter().any(|built| built.kind == kind), "{kind}");
                let request = request(7);
                assert_eq!(request["type"], kind);
                let mut hall = Hall::new();
                let mut browser = hall.opened();
                answered(&mut hall, &mut browser, request, code);
            }

            let kinds: Vec<_> = built.iter().map(|built| built.kind).collect();
            let requests = listed("\n### Requests\n");
            assert_eq!(requests.len(), 31, "{requests:?}");
            let read: Vec<_> = requests.into_iter().filter(|kind| knows(kind)).collect();
            assert_eq!(read, kinds, "each request that is read is sent here");

            // A report has no `result`: here the two that are read after `hello`,
            // a `pong` and the pings that find out.
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            let pong = Frame::text(json!({ "type": "pong" }).to_string());
            hall.sent(browser.get_ref(), vec![pong], AT);
            assert_eq!(all(&mut hall, &mut browser), BTreeMap::new());
        }

        /// Whether the web monitor takes a binary message from a web view that
        /// said `hello`.
        fn takes_bytes() -> bool {
            let mut hall = Hall::new();
            let browser = hall.opened();
            let view = hall.lines.asked()[0].view;
            hall.lines.show(view, crate::showing::tests::show(1, b""));
            hall.turn(&[false], AT);
            let bytes = Frame::binary(vec![0, 0, 0, 1, 0, b'a']);
            hall.sent(browser.get_ref(), vec![bytes], AT);
            hall.turn(&[true], AT + 10 * SECOND);
            hall.views.len() == 1 && hall.lines.asked()[0].asks.len() == 1
        }

        /// WMSG-03 (B, LB, W10): each message that carries an action of the
        /// monitor library is a request or a report of the protocol, as the
        /// library's own list says, and is read by the web monitor.
        #[test]
        fn wmsg_03_every_message_of_an_action_is_read() {
            let requests = listed("\n### Requests\n");
            let reports = listed("\n### Reports\n");
            let mut unread = Vec::new();
            for asked in messages() {
                let read = match asked {
                    Asked::Request(kind) => {
                        assert!(requests.contains(&kind), "{kind} is no request");
                        knows(kind)
                    }
                    Asked::Report(kind) => {
                        assert!(reports.contains(&kind), "{kind} is no report");
                        knows(kind)
                    }
                    Asked::Bytes => takes_bytes(),
                    Asked::Never => continue,
                };
                if !read {
                    unread.push(asked);
                }
            }
            assert_eq!(unread, [], "the web monitor reads every message");
        }
    }

    /// When these tests' web views sign in.
    pub(super) const AT: Duration = Duration::from_secs(50);
    pub(super) const MILLI: Duration = Duration::from_millis(1);
    pub(super) const SECOND: Duration = Duration::from_secs(1);

    impl View {
        /// How many sessions need attention, as this open web view was told
        /// last.
        fn attention(&self) -> u64 {
            let Stage::Open(open) = &self.stage else {
                panic!("a web view that is not open");
            };
            let monitor: serde_json::Value = serde_json::from_str(open.told.monitor()).unwrap();
            monitor["attention"].as_u64().unwrap()
        }
    }

    /// Web views, and what the monitor shows them.
    pub(super) struct Hall {
        pub(super) views: Views,
        pub(super) shown: Arc<Shown>,
        pub(super) setup: Setup,
        pub(super) keys: Keys,
        pub(super) preferences: Preferences,
        pub(super) site: Site,
        pub(super) revoking: Revoking,
        /// Who is subscribed to notifications, which are offered.
        pub(super) notifications: Subscribers,
        /// What carries the notifications, and keeps them.
        pub(super) carried: Kept,
        /// The passkeys, with random bytes that count up from 1.
        pub(super) passkeys: Passkeys,
        /// Who can get in, and the changes that the web views made.
        pub(super) access: Access,
        /// The `browsers` message that the web views are told.
        pub(super) browsers: String,
        pub(super) home: Home,
        /// Where the web views ask for their sessions.
        pub(super) lines: Exchange,
        /// What a web view that wants room in the monitor's memory finds, in
        /// place of that thread, when so many have it.
        pub(super) room: fn(usize) -> Room,
        /// What each request that the library's thread answers is answered at the end of its turn,
        /// in place of the thread that owns the monitor library. With
        /// none, a test reads what the web views asked itself.
        pub(super) answers: Option<Result<(), Code>>,
        /// What the web views reported of their policy.
        pub(super) violations: Violations,
    }

    /// The `web` folder of a test's own home, which only its user can
    /// reach, as the web monitor's is.
    pub(super) struct Home {
        _parent: tempfile::TempDir,
        web: std::path::PathBuf,
    }

    impl Home {
        fn new() -> Self {
            let parent = tempfile::tempdir().unwrap();
            let web = parent.path().join("web");
            climon2_platform::private::private_directory(&web).unwrap();
            Self {
                _parent: parent,
                web,
            }
        }

        pub(super) fn path(&self) -> &std::path::Path {
            &self.web
        }
    }

    /// The date of these tests' turns.
    pub(super) const WALL: Duration = Duration::from_secs(1_797_498_720);

    impl Hall {
        pub(super) fn new() -> Self {
            let home = Home::new();
            let (notifications, carried) = offered(home.path());
            Self {
                notifications,
                carried,
                preferences: preferences_in(home.path()),
                keys: keys_in(home.path()),
                site: Site::new(home.path(), Addresses::new(7280, &[]), zeros, LIFE),
                passkeys: Passkeys::of(home.path(), counted),
                access: Access::default(),
                revoking: Revoking::of(home.path()),
                browsers: LISTED.to_owned(),
                home,
                lines: Exchange::default(),
                room: |_| Room::Held,
                answers: None,
                violations: Violations::default(),
                views: Views::default(),
                shown: shown(0, &[]),
                setup: Setup::of(&WebConfig::parse(b"").unwrap()),
            }
        }

        /// A web view that signs in at [`AT`]: its browser's end.
        pub(super) fn signs_in(&mut self) -> TcpStream {
            self.signs_in_as(paired_at(HERE, "Phone"), AT)
        }

        /// A web view of `paired` that signs in at `now`: its browser's
        /// end.
        pub(super) fn signs_in_as(&mut self, paired: Paired, now: Duration) -> TcpStream {
            self.answers(0, paired, now)
        }

        /// As [`Self::signs_in_as`], in answer to the challenge with this
        /// number.
        pub(super) fn answers(
            &mut self,
            challenge: u64,
            paired: Paired,
            now: Duration,
        ) -> TcpStream {
            let (browser, stream) = connected();
            let signed = Signed {
                stream,
                socket: Socket::after(Vec::new()),
                browser: paired,
                since: now,
                challenge,
            };
            let now = Now {
                monotonic: now,
                wall: WALL,
            };
            self.views.admit(vec![signed], now, &self.notifications);
            browser
        }

        /// A turn as the web monitor's loop makes it: what is due of a
        /// pairing, then the web views, then whether a pairing's paired
        /// browser is still there.
        pub(super) fn turn(&mut self, ready: &[bool], now: Duration) {
            self.attend(ready, now);
            // What a web view sent behind its `hello` is read once it has
            // room, which is found between two turns of the loop.
            if self.lines.grants(self.room) {
                let held: Vec<bool> = self.views.held().collect();
                self.attend(&held, now);
            }
            // The answer is told in the loop's next turn, which comes
            // because the web view's connection has room.
            if self.answer() {
                self.attend(&vec![false; ready.len()], now);
            }
        }

        fn attend(&mut self, ready: &[bool], now: Duration) {
            let now = Now {
                monotonic: now,
                wall: WALL,
            };
            self.site.turn(now);
            let mut news = News {
                now,
                shown: &self.shown,
                lines: &self.lines,
                setup: &self.setup,
                keys: &mut self.keys,
                preferences: &mut self.preferences,
                site: &mut self.site,
                revoking: &mut self.revoking,
                notifications: &mut self.notifications,
                passkeys: &self.passkeys,
                access: &mut self.access,
                browsers: &self.browsers,
                violations: &mut self.violations,
            };
            self.views.attend(ready, &mut news);
            self.site.attended(self.views.places(), now);
        }

        /// Answers each `session_select`, `session_take_control`, `paste`,
        /// `annotations_set` and `session_delete` that was asked, when the test said how ([`Self::answers`]).
        /// Whether there was one.
        fn answer(&self) -> bool {
            let Some(answers) = self.answers else {
                return false;
            };
            let answers = || answers.map_err(|code| Refusal { code, text: None });
            let mut answered = false;
            for asked in self.lines.asked() {
                use crate::showing::Ask;
                let answered_later = asked.asks.iter();
                let answered_later = answered_later.filter(|ask| matches!(ask, Ask::Request(_)));
                answered_later.for_each(|_| {
                    self.lines.answer(asked.view, answers());
                    answered = true;
                });
            }
            answered
        }

        /// Whether the web view at `index` has something to read.
        pub(super) fn arrived(&self, index: usize) -> bool {
            let mut watches: Vec<_> = self.views.watches().collect();
            let waited = climon2_platform::waiting::wait(&mut watches, Duration::ZERO);
            waited.is_ok() && watches[index].ready()
        }

        /// Whether something has come from the browser of the web view at
        /// `index`, whether or not the web view is waited on for it.
        pub(super) fn reached(&self, index: usize) -> bool {
            let stream = &self.views.views[index].stream;
            let mut watches = [Watch::new(stream, Interest::Read)];
            let waited = climon2_platform::waiting::wait(&mut watches, Duration::ZERO);
            waited.is_ok() && watches[0].ready()
        }

        /// The one web view's browser sends `messages`, and a turn at `now`
        /// reads them.
        pub(super) fn sent(
            &mut self,
            mut browser: &TcpStream,
            messages: Vec<Frame>,
            now: Duration,
        ) {
            browser.write_all(&framed(messages)).unwrap();
            give_up::wait_for("the messages to arrive", || self.arrived(0).then_some(()));
            self.turn(&[true], now);
        }

        /// A web view that said `hello` at [`AT`] and has read everything
        /// it was told at once: its browser's side of the socket.
        pub(super) fn opened(&mut self) -> WebSocket<TcpStream> {
            let stream = self.signs_in();
            self.sent(&stream, vec![Frame::text(HELLO)], AT);
            let mut browser = browser(stream);
            assert_eq!(FIRST.map(|_| said(&mut browser)), FIRST);
            browser
        }
    }

    /// What a web view is told after its `hello`, in this order.
    pub(super) const FIRST: [&str; 9] = [
        "setup",
        "monitor",
        "sessions",
        "selection",
        "bindings",
        "availability",
        "preferences",
        "browsers",
        "pairing",
    ];

    /// The `browsers` message that these tests' web views are told until
    /// a test puts another in its place: nobody is listed.
    pub(super) const LISTED: &str = "{\"type\":\"browsers\",\"browsers\":[],\"passkeys\":[]}";

    /// The type of the next message the web monitor sent.
    pub(super) fn said(browser: &mut WebSocket<TcpStream>) -> String {
        told(browser)["type"].as_str().unwrap().to_owned()
    }

    /// The next message the web monitor sent.
    pub(super) fn told(browser: &mut WebSocket<TcpStream>) -> serde_json::Value {
        let message = browser.read().unwrap();
        serde_json::from_str(message.to_text().unwrap()).unwrap()
    }

    /// The request `id` to set the preference `name` to `value`.
    pub(super) fn set(id: u64, name: &str, value: serde_json::Value) -> Frame {
        let set = json!({ "type": "preference_set", "id": id, "name": name, "value": value });
        Frame::text(set.to_string())
    }

    /// Nothing has been sent to `browser` that it has not read.
    pub(super) fn quiet(browser: &TcpStream) -> bool {
        browser.set_nonblocking(true).unwrap();
        let read = browser.peek(&mut [0]);
        browser.set_nonblocking(false).unwrap();
        matches!(read, Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    }

    /// WMSG-01 (B, M25): a web view is told nothing before its `hello`,
    /// then every state message once, and then only what changes.
    #[test]
    fn wmsg_01_a_web_view_is_told_the_state_after_its_hello_and_then_what_changes() {
        let mut hall = Hall::new();
        assert_eq!(hall.views.len(), 0);
        let stream = hall.signs_in();
        hall.turn(&[true], AT);
        hall.turn(&[false], AT + 9 * SECOND);
        assert!(quiet(&stream), "nothing before hello");
        assert_eq!(hall.views.len(), 1);
        drop(stream);

        let mut hall = Hall::new();
        let mut browser = hall.opened();
        hall.turn(&[true], AT + SECOND);
        assert!(quiet(browser.get_ref()), "each once");
        // What changes is told though the web view sent nothing.
        hall.shown = shown(1, &[row("a", "A")]);
        hall.turn(&[false], AT + SECOND);
        assert_eq!(
            [(); 2].map(|()| said(&mut browser)),
            ["monitor", "sessions"]
        );
        assert!(quiet(browser.get_ref()));
    }

    /// WMSG-01 (M25): a web view has 10 seconds from its sign-in to say
    /// `hello`. A millisecond before, it is taken. At 10 seconds the
    /// connection has ended, with no close code, and a `hello` that has
    /// arrived by then is not read.
    #[test]
    fn wmsg_01_a_web_view_has_10_seconds_to_say_hello() {
        let mut hall = Hall::new();
        let stream = hall.signs_in();
        hall.turn(&[false], AT + 10 * SECOND - MILLI);
        hall.sent(&stream, vec![Frame::text(HELLO)], AT + 10 * SECOND - MILLI);
        assert_eq!(said(&mut browser(stream)), "setup");
        // It has said hello: that time no longer runs.
        hall.turn(&[false], AT + 10 * SECOND);
        assert_eq!(hall.views.len(), 1);

        for ready in [true, false] {
            let mut hall = Hall::new();
            let mut stream = hall.signs_in();
            stream.write_all(&framed(vec![Frame::text(HELLO)])).unwrap();
            give_up::wait_for("the hello to arrive", || hall.arrived(0).then_some(()));
            hall.turn(&[ready], AT + 10 * SECOND);
            assert_eq!(hall.views.len(), 0, "ready: {ready}");
            assert_eq!(rest(&stream), b"", "ready: {ready}");
        }
    }

    /// WMSG-01 (B): a message out of turn closes the socket with 4007: any
    /// but `hello` first, a second `hello`, a `sign_in` again, one that is
    /// no message and a binary one. Nothing follows the close, and what
    /// the browser sent after it is discarded.
    #[test]
    fn wmsg_01_a_message_out_of_turn_closes_with_4007() {
        let before = ["{\"type\":\"ping\"}", "{\"type\":\"pong\"}", "hello", ""].map(Frame::text);
        let before = Vec::from_iter(before.into_iter().chain([Frame::binary(HELLO)]));
        for message in before {
            let mut hall = Hall::new();
            let stream = hall.signs_in();
            let sent = vec![message.clone(), Frame::text(HELLO)];
            hall.sent(&stream, sent, AT);
            hall.shown = shown(1, &[]);
            hall.turn(&[true], AT + 9 * SECOND);
            assert_eq!(hall.views.len(), 1, "it may still answer the close");
            hall.turn(&[true], AT + 10 * SECOND);
            assert_eq!(hall.views.len(), 0);
            assert_eq!(rest(&stream), closing(4007), "{message:?}");
        }
        let after = [
            Frame::text(HELLO),
            Frame::text("{\"type\":\"sign_in\"}"),
            Frame::text("{\"type\":\"ping\",\"more\":1}"),
            Frame::binary(HELLO.as_bytes().to_vec()),
        ];
        for message in after {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            let held = crate::log::tests::Held::with_room(usize::MAX);
            crate::log::tests::logged(&held, |_| {
                hall.sent(browser.get_ref(), vec![message.clone()], AT + SECOND);
            });
            // WLOG-01 (D2): it is one record with the browser, and
            // nothing of what was sent.
            let phone = paired_at(HERE, "Phone");
            let violation = format!("protocol violation browser=\"Phone\" id={}", phone.id());
            let log = held.text();
            let records: Vec<&str> = log.lines().collect();
            assert_eq!(records.len(), 1, "{log}");
            assert!(records[0].ends_with(&violation), "{log}");
            let closed = browser.read().unwrap();
            let Frame::Close(Some(frame)) = closed else {
                panic!("{message:?}: {closed:?}");
            };
            assert_eq!((u16::from(frame.code), frame.reason.as_str()), (4007, ""));
            // The browser answers the close, and is let go at once.
            let _ = browser.flush();
            give_up::wait_for("the answer to the close", || {
                hall.turn(&[true], AT + SECOND);
                (hall.views.len() == 0).then_some(())
            });
        }
    }

    /// WLOSS-01 (L11-13): a web view is pinged at 5, 10 and 15 seconds
    /// after its `hello`, and not a millisecond before, whatever else it is
    /// told. One that answers stays, with no traffic but that.
    #[test]
    fn wloss_01_a_web_view_is_pinged_every_5_seconds_and_stays_while_it_answers() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        for seconds in [5, 10, 15, 20, 25] {
            let at = AT + seconds * SECOND;
            hall.turn(&[false], at - MILLI);
            assert!(quiet(browser.get_ref()), "{seconds} seconds");
            hall.turn(&[false], at);
            assert_eq!(said(&mut browser), "ping");
            let pong = vec![Frame::text("{\"type\":\"pong\"}")];
            hall.sent(browser.get_ref(), pong, at);
            assert!(quiet(browser.get_ref()), "a pong has no answer");
        }
        assert_eq!(hall.views.len(), 1);
    }

    /// WLOSS-01 (L12): a web view that gives nothing for 15 seconds is let
    /// go without a close code, and not at 14.999. Anything it sends
    /// counts, a frame that is no message among it.
    #[test]
    fn wloss_01_a_web_view_is_given_up_at_15_seconds_of_silence() {
        let pong = Frame::text("{\"type\":\"pong\"}");
        for last in [pong, Frame::Pong(vec![].into())] {
            let mut hall = Hall::new();
            let browser = hall.opened();
            let heard = AT + 7 * SECOND;
            hall.sent(browser.get_ref(), vec![last], heard);
            hall.turn(&[false], heard + 15 * SECOND - MILLI);
            assert_eq!(hall.views.len(), 1);
            hall.turn(&[false], heard + 15 * SECOND);
            assert_eq!(hall.views.len(), 0);
            // Two pings and no close.
            let ping = framed_ping();
            assert_eq!(rest(browser.get_ref()), [&ping[..], &ping].concat());
        }
    }

    /// The `ping` message as a server frames it.
    pub(super) fn framed_ping() -> Vec<u8> {
        let text = b"{\"type\":\"ping\"}";
        [&[0x81, text.len() as u8][..], text].concat()
    }

    /// A web monitor that stood still past the bound finds what came
    /// meanwhile before it judges: a web view that did answer stays, even
    /// when the turn's wait did not say so.
    #[test]
    fn a_web_view_that_answered_while_the_web_monitor_stood_still_stays() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        browser.send(Frame::text("{\"type\":\"pong\"}")).unwrap();
        give_up::wait_for("the pong to arrive", || hall.arrived(0).then_some(()));
        hall.turn(&[false], AT + 60 * SECOND);
        assert_eq!(hall.views.len(), 1);
        assert_eq!(said(&mut browser), "ping", "one, though many were due");
        assert!(quiet(browser.get_ref()));
        hall.turn(&[false], AT + 75 * SECOND);
        assert_eq!(hall.views.len(), 0);
    }

    /// The web view's own `ping` is answered with a `pong`, several before
    /// the answer with one.
    #[test]
    fn a_web_views_ping_is_answered() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let ping = || Frame::text("{\"type\":\"ping\"}");
        hall.sent(browser.get_ref(), vec![ping(), ping()], AT);
        assert_eq!(said(&mut browser), "pong");
        assert!(quiet(browser.get_ref()));
        hall.sent(browser.get_ref(), vec![ping()], AT);
        assert_eq!(said(&mut browser), "pong");
    }

    /// WPREF-01 (C28): a request has its `result` and then every web view
    /// has the new preferences, once. One that changes nothing has its
    /// `result` alone.
    #[test]
    fn wpref_01_a_changed_preference_is_told_to_every_web_view() {
        let mut hall = Hall::new();
        let mut other = hall.opened();
        let stream = hall.signs_in();
        let mut changing = &stream;
        let asked = vec![Frame::text(HELLO), set(0, "bell", json!(true))];
        changing.write_all(&framed(asked)).unwrap();
        give_up::wait_for("the request to arrive", || hall.arrived(1).then_some(()));
        hall.turn(&[false, true], AT);
        let mut changing = browser(stream);
        let result = json!({ "type": "result", "id": 0, "error": null });
        assert_eq!(told(&mut changing), result);
        assert_eq!(FIRST.map(|_| said(&mut changing)), FIRST);
        assert!(quiet(other.get_ref()), "it was attended to before");
        hall.turn(&[false, false], AT);
        let preferences = told(&mut other);
        assert_eq!(preferences["type"], "preferences");
        assert_eq!(preferences["bell"], true);
        assert!(quiet(other.get_ref()) && quiet(changing.get_ref()));

        hall.sent(other.get_ref(), vec![set(9, "bell", json!(true))], AT);
        assert_eq!(told(&mut other)["id"], 9);
        assert!(quiet(other.get_ref()));
    }

    /// WPREF-03 (F19): a choice that cannot be saved is answered with
    /// `not_saved` and why, and every web view has it all the same.
    #[test]
    fn wpref_03_a_choice_that_cannot_be_saved_is_answered_not_saved() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let home = hall.home.path();
        std::fs::create_dir(home.join(climon2_core::layout::WEB_PREFERENCES)).unwrap();
        hall.sent(browser.get_ref(), vec![set(1, "bell", json!(true))], AT);
        let result = told(&mut browser);
        assert_eq!(
            (&result["type"], &result["id"]),
            (&json!("result"), &json!(1))
        );
        assert_eq!(result["error"]["code"], "not_saved");
        let why = result["error"]["text"].as_str().unwrap();
        assert!(
            why.starts_with("cannot read web-preferences.toml: "),
            "{why}"
        );
        assert_eq!(told(&mut browser)["bell"], true);
    }

    /// Requests sent at once are answered in their order, one a turn, so
    /// that one web view has one write a turn at most. While one is owed
    /// its `result` nothing it sent is waited for, and the turn after does
    /// not wait either.
    #[test]
    fn requests_sent_at_once_are_answered_one_a_turn() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let widths = |ids: std::ops::Range<u64>| {
            let one = |id| set(id, "sidebar_width", json!(100 + id));
            ids.map(one).collect::<Vec<_>>()
        };
        hall.sent(browser.get_ref(), widths(1..4), AT);
        for id in 1..4 {
            assert_eq!(told(&mut browser)["id"], id);
            assert_eq!(told(&mut browser)["sidebar_width"], 100 + id);
            assert!(quiet(browser.get_ref()), "{id}");
            assert_eq!(hall.views.held().collect::<Vec<_>>(), [true]);
            hall.turn(&[true], AT);
        }
        assert_eq!(hall.views.held().collect::<Vec<_>>(), [false]);
        assert!(quiet(browser.get_ref()));
    }

    /// A request that names no preference or a value it may not have, or
    /// whose number does not rise, closes the socket and changes nothing.
    #[test]
    fn a_request_the_protocol_does_not_allow_closes_and_changes_nothing() {
        for wrong in [
            set(6, "version", json!(2)),
            set(6, "bell", json!("on")),
            set(5, "bell", json!(true)),
            set(4, "bell", json!(true)),
        ] {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            hall.sent(
                browser.get_ref(),
                vec![set(5, "sidebar", json!("closed"))],
                AT,
            );
            assert_eq!(
                [(); 2].map(|()| said(&mut browser)),
                ["result", "preferences"]
            );
            let before = hall.preferences.message().to_owned();
            hall.sent(browser.get_ref(), vec![wrong], AT);
            hall.turn(&[false], AT + 10 * SECOND);
            assert_eq!(rest(browser.get_ref()), closing(close::VIOLATION));
            assert_eq!(hall.preferences.message(), before);
        }
    }

    /// A connection is waited on for what is read from it now and for
    /// room while something waits to be written, and for nothing else.
    #[test]
    fn a_connection_is_waited_on_only_for_what_can_be_done_with_it() {
        assert_eq!(wanted(true, true), Some(Interest::ReadWrite));
        assert_eq!(wanted(true, false), Some(Interest::Read));
        assert_eq!(wanted(false, true), Some(Interest::Write));
        assert_eq!(wanted(false, false), None);
    }

    /// A browser that takes nothing holds one message at most, however
    /// much changes: it is waited on for room, others are told meanwhile,
    /// and once it takes what waited it is told the newest state alone.
    #[test]
    fn a_browser_that_takes_nothing_holds_one_message_and_slows_no_other() {
        let mut hall = Hall::new();
        let slow = hall.signs_in();
        hall.sent(&slow, vec![Frame::text(HELLO)], AT);
        let mut slow = browser(slow);
        assert_eq!(FIRST.map(|_| said(&mut slow)), FIRST);
        let quick = hall.signs_in();
        roomy(&quick);
        let mut other = &quick;
        other.write_all(&framed(vec![Frame::text(HELLO)])).unwrap();
        give_up::wait_for("the hello to arrive", || hall.arrived(1).then_some(()));
        hall.turn(&[false, true], AT);
        let mut quick = browser(quick);
        assert_eq!(FIRST.map(|_| said(&mut quick)), FIRST);

        // More than the system holds between the two ends: none of it goes
        // out whole while its browser reads nothing.
        let long = |says: u64| says.to_string().repeat(MESSAGE_MOST / 2);
        // Changes until the slow one is told nothing of three in a row. The
        // system may take what waited later than the change that filled it,
        // so what the slow one is told of is noted at every turn.
        let mut change = 0;
        let mut noted: Vec<u64> = Vec::new();
        while noted.last().is_none_or(|noted| change < noted + 3) {
            change += 1;
            hall.shown = shown(change as usize, &[row("a", &long(change))]);
            let reading = std::thread::spawn(move || {
                let types = [(); 2].map(|()| said(&mut quick));
                (quick, types)
            });
            give_up::wait_for("the quick one to be told", || {
                hall.turn(&[false, false], AT);
                let told = hall.views.views[0].attention();
                if noted.last() != Some(&told) {
                    noted.push(told);
                }
                reading.is_finished().then_some(())
            });
            let (back, types) = reading.join().unwrap();
            quick = back;
            assert_eq!(types, ["monitor", "sessions"]);
            assert_eq!(hall.views.views[1].interest(), Some(Interest::Read));
        }
        assert_eq!(hall.views.len(), 2);
        assert_eq!(hall.views.views[0].interest(), Some(Interest::ReadWrite));

        // It is told what was noted, whose last message waited, then the
        // newest, and nothing of the two changes between.
        let last = long(change);
        roomy(slow.get_ref());
        let reading = std::thread::spawn(move || {
            let mut counts = Vec::new();
            loop {
                let message = slow.read().unwrap();
                let message = serde_json::from_str(message.to_text().unwrap());
                let message: serde_json::Value = message.unwrap();
                counts.extend(message["attention"].as_u64());
                if message["rows"][0]["name"] == last.as_str() {
                    return counts;
                }
            }
        });
        give_up::wait_for("the slow one to be told", || {
            hall.turn(&[false, false], AT);
            reading.is_finished().then_some(())
        });
        noted.push(change);
        assert_eq!(reading.join().unwrap(), noted);
    }

    /// The web views are attended to in their order: one that is not ready
    /// is not read, and one that closes its socket or leaves is let go
    /// while the others stay.
    #[test]
    fn a_web_view_that_leaves_is_let_go_and_the_others_stay() {
        let mut hall = Hall::new();
        let first = hall.signs_in();
        let mut second = hall.signs_in();
        let third = hall.signs_in();
        second.write_all(&framed(vec![Frame::Close(None)])).unwrap();
        give_up::wait_for("the close to arrive", || hall.arrived(1).then_some(()));
        hall.turn(&[true, false, true], AT);
        assert_eq!(hall.views.len(), 3, "it is not ready");
        hall.turn(&[false, true, false], AT);
        assert_eq!(hall.views.len(), 2);
        drop(first);
        give_up::wait_for("the end to arrive", || hall.arrived(0).then_some(()));
        hall.turn(&[true, false], AT);
        assert_eq!(hall.views.len(), 1);
        // The one that stays is the third.
        drop(hall);
        assert_eq!(rest(&third), b"");
    }

    /// A web view that sends what is no WebSocket is let go: here a frame
    /// of a kind that does not exist.
    #[test]
    fn a_web_view_that_sends_no_websocket_is_let_go() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        browser
            .get_mut()
            .write_all(&[0x83, 0x80, 0, 0, 0, 0])
            .unwrap();
        give_up::wait_for("the frame to arrive", || hall.arrived(0).then_some(()));
        hall.turn(&[true], AT);
        assert_eq!(hall.views.len(), 0);
    }

    /// A web view whose browser is gone is over at the next thing said to
    /// it, whatever it was, and at what is left of the last.
    #[test]
    fn a_web_view_that_cannot_be_written_to_is_over() {
        let mut hall = Hall::new();
        let browser = hall.opened();
        let view = &hall.views.views[0];
        view.stream.shutdown(std::net::Shutdown::Write).unwrap();
        hall.shown = shown(1, &[]);
        hall.turn(&[false], AT);
        assert_eq!(hall.views.len(), 0);
        drop(browser);
    }

    /// More messages than a turn reads are read in the next turns, and a
    /// socket that may hold more says so.
    #[test]
    fn a_turn_reads_16_messages_at_most() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let ping = |at: u8| Frame::Ping(vec![at].into());
        hall.sent(browser.get_ref(), (0..20).map(ping).collect(), AT);
        assert_eq!(hall.views.held().collect::<Vec<_>>(), [true]);
        let mut pongs = [0; 48];
        browser.get_mut().read_exact(&mut pongs).unwrap();
        assert!(quiet(browser.get_ref()));
        hall.turn(&[true], AT);
        assert_eq!(hall.views.held().collect::<Vec<_>>(), [false]);
        browser.get_mut().read_exact(&mut [0; 12]).unwrap();
    }
}
