//! Who may link, and who is linked (#506; resolution #197, U4-15): the
//! relay's consent, decided in one place for every connection. A
//! remembered hub monitor links with no prompt while the relay accepts
//! links. One hub monitor is linked at a time: another is refused as busy,
//! and the same one's new connection supersedes its old one. Cutting the
//! link puts the relay on hold, refusing everyone until its user accepts
//! links again. A new pairing lifts a hold, replaces the current link and
//! admits only the newly paired hub monitor until it links or the
//! handshake deadline passes.
//!
//! Each connection is known by its number. A connection that must close
//! is given the reason by [`Authority::order`], which it asks between two
//! steps. The screen reads [`Authority::shown`]: what is linked and the
//! timestamped event lines (U13, U15).

use climon2_core::SessionId;
use climon2_link::{Ended, HubClose, Link, PublicKey, RelayClose, Time};
use std::{
    collections::{BTreeMap, VecDeque},
    net::SocketAddr,
    time::Duration,
};

/// How long a newly paired hub monitor has the relay to itself (U11): the
/// handshake deadline.
pub(crate) const RESERVED: Duration = Duration::from_secs(30);
/// How many event lines are kept, newest last.
const EVENTS: usize = 32;

/// The relay's consent and what it shows of its links.
pub(crate) struct Authority {
    consent: Consent,
    /// Connections that must close now, and why.
    orders: BTreeMap<u64, RelayClose>,
    stopping: bool,
    events: VecDeque<String>,
}

/// Whether the relay accepts links, and from whom.
enum Consent {
    Accepting {
        /// The hub monitor linked now.
        linked: Option<Holder>,
        /// A newly paired hub monitor, the only one admitted until then.
        reserved: Option<(PublicKey, Time)>,
    },
    /// Every remembered hub monitor is refused (U8).
    OnHold,
}

impl Consent {
    /// Accepting links, with none held and nobody reserved.
    const OPEN: Self = Self::Accepting {
        linked: None,
        reserved: None,
    };
}

/// The connection that holds the link.
struct Holder {
    connection: u64,
    key: PublicKey,
    /// How it is shown, once its Hello has named it.
    shown: Option<Linked>,
    sessions: Vec<Open>,
}

/// The hub monitor linked now, as the screen shows it (U13).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Linked {
    pub(crate) name: String,
    pub(crate) fingerprint: String,
    /// Where its connection comes from, which nothing authenticates.
    pub(crate) address: SocketAddr,
    /// When it linked, in seconds since the Unix epoch.
    pub(crate) since: u64,
}

/// A session the linked hub monitor has a session stream open to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Open {
    pub(crate) id: SessionId,
    /// Whether the hub monitor's client controls it.
    pub(crate) controls: bool,
}

/// The state the relay's links are in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// No hub monitor is linked.
    Listening,
    /// A hub monitor is linked, with the sessions it has open.
    Linked(Linked, Vec<Open>),
    /// The relay refuses every hub monitor.
    OnHold,
}

/// What the screen shows of the relay's links.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) state: State,
    /// Timestamped event lines, oldest first.
    pub(crate) events: Vec<String>,
}

impl Authority {
    /// A relay its user has just started: it accepts links (U9).
    pub(crate) fn new() -> Self {
        Self {
            consent: Consent::OPEN,
            orders: BTreeMap::new(),
            stopping: false,
            events: VecDeque::new(),
        }
    }

    /// The Hello of the remembered hub monitor `hub` arrived at `now` on
    /// `connection`: the reason it is refused, or none, and it holds the
    /// link. The same hub monitor's older connection is told to close.
    pub(crate) fn admit(
        &mut self,
        connection: u64,
        hub: PublicKey,
        now: Time,
    ) -> Option<RelayClose> {
        let Consent::Accepting { linked, reserved } = &mut self.consent else {
            return Some(RelayClose::OnHold);
        };
        if let Some((newly, until)) = *reserved
            && newly != hub
            && now < until
        {
            return Some(RelayClose::Replaced);
        }
        if let Some(holder) = linked.take() {
            if holder.key != hub {
                *linked = Some(holder);
                return Some(RelayClose::Busy);
            }
            self.orders
                .insert(holder.connection, RelayClose::Superseded);
        }
        *reserved = None;
        *linked = Some(Holder {
            connection,
            key: hub,
            shown: None,
            sessions: Vec::new(),
        });
        None
    }

    /// The hub monitor that holds the link on `connection` named itself:
    /// it is shown as `linked`, and an event line at `wall` records it
    /// (U15). Nothing rings and nothing is written into a session.
    pub(crate) fn linked(&mut self, connection: u64, linked: Linked, wall: u64) {
        let line = format!(
            "linked to {} {} from {}",
            linked.name, linked.fingerprint, linked.address
        );
        let Some(holder) = self.holder(connection) else {
            return;
        };
        holder.shown = Some(linked);
        self.event(wall, &line);
    }

    /// The sessions the hub monitor on `connection` has open now.
    pub(crate) fn sessions(&mut self, connection: u64, sessions: Vec<Open>) {
        if let Some(holder) = self.holder(connection) {
            holder.sessions = sessions;
        }
    }

    fn holder(&mut self, connection: u64) -> Option<&mut Holder> {
        let Consent::Accepting {
            linked: Some(holder),
            ..
        } = &mut self.consent
        else {
            return None;
        };
        (holder.connection == connection).then_some(holder)
    }

    /// Why `connection` must close now, if it must.
    pub(crate) fn order(&self, connection: u64) -> Option<RelayClose> {
        if self.stopping {
            return Some(RelayClose::Stopping);
        }
        self.orders.get(&connection).copied()
    }

    /// The link on `connection` ended as `link` says, at `wall`. If it held
    /// the link, nobody does now and an event line says why. A drop sets
    /// no hold and lifts none (U20).
    pub(crate) fn ended(&mut self, connection: u64, link: &Link<RelayClose, HubClose>, wall: u64) {
        self.orders.remove(&connection);
        let Some(holder) = self.holder(connection) else {
            return;
        };
        let line = format!("link to {} ended: {}", name(holder), why(link));
        self.consent = Consent::OPEN;
        self.event(wall, &line);
    }

    /// The relay's user cuts the link at `wall` (U8): it closes and the
    /// relay goes on hold. Whether there was a link to cut: an idle relay
    /// cannot be put on hold (RT11).
    pub(crate) fn cut(&mut self, wall: u64) -> bool {
        if !self.release(RelayClose::Cut, wall) {
            return false;
        }
        self.consent = Consent::OnHold;
        self.event(
            wall,
            "on hold: refusing every hub monitor, keeping every pairing",
        );
        true
    }

    /// The link closes as `reason`, at `wall`, and an event line says so.
    /// Whether a hub monitor held it.
    fn release(&mut self, reason: RelayClose, wall: u64) -> bool {
        let Consent::Accepting {
            linked: Some(holder),
            ..
        } = &mut self.consent
        else {
            return false;
        };
        let line = format!("link to {} ended: {reason}", name(holder));
        self.orders.insert(holder.connection, reason);
        self.consent = Consent::OPEN;
        self.event(wall, &line);
        true
    }

    /// The relay's user accepts links again at `wall` (U9). Whether the
    /// relay was on hold.
    pub(crate) fn accept(&mut self, wall: u64) -> bool {
        if !matches!(self.consent, Consent::OnHold) {
            return false;
        }
        self.consent = Consent::OPEN;
        self.event(wall, "accepting links");
        true
    }

    /// The hub monitor `hub` has just paired, at `now` and `wall` (U11): a
    /// hold is lifted, the current link closes as replaced, and only `hub`
    /// is admitted until it links or [`RESERVED`] passes.
    pub(crate) fn paired(&mut self, hub: PublicKey, now: Time, wall: u64) {
        self.release(RelayClose::Replaced, wall);
        let until = Time::since_start(now.elapsed() + RESERVED);
        self.consent = Consent::Accepting {
            linked: None,
            reserved: Some((hub, until)),
        };
    }

    /// The relay is stopping: every connection closes as "relay stopping".
    pub(crate) fn stop(&mut self) {
        self.stopping = true;
    }

    /// What the screen shows now.
    pub(crate) fn shown(&self) -> Shown {
        Shown {
            state: self.state(),
            events: self.events.iter().cloned().collect(),
        }
    }

    fn state(&self) -> State {
        match &self.consent {
            Consent::OnHold => State::OnHold,
            Consent::Accepting {
                linked:
                    Some(Holder {
                        shown: Some(shown),
                        sessions,
                        ..
                    }),
                ..
            } => State::Linked(shown.clone(), sessions.clone()),
            Consent::Accepting { .. } => State::Listening,
        }
    }

    /// Records `line` at `wall`, keeping the newest [`EVENTS`], and writes
    /// it to the relay's log as well (story 109).
    fn event(&mut self, wall: u64, line: &str) {
        tracing::info!(event = line, "relay link event");
        if self.events.len() == EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(format!("{} {line}", clock(wall)));
    }
}

/// The name the holder's Hello gave, or its key's fingerprint before that.
fn name(holder: &Holder) -> String {
    holder
        .shown
        .as_ref()
        .map_or_else(|| holder.key.fingerprint(), |shown| shown.name.clone())
}

/// Why a link ended: the reason either end gave, or "link lost".
fn why(link: &Link<RelayClose, HubClose>) -> String {
    match link {
        Link::Ended(Ended::Left(reason)) => reason.to_string(),
        Link::Ended(Ended::Closed(reason)) => reason.to_string(),
        _ => "link lost".to_owned(),
    }
}

/// `wall`, in seconds since the Unix epoch, as the time of day in UTC.
pub(crate) fn clock(wall: u64) -> String {
    let day = wall % 86_400;
    format!("{:02}:{:02}:{:02}", day / 3600, day / 60 % 60, day % 60)
}

#[cfg(test)]
mod tests;
