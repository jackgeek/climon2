//! The hub end's messages (#905, items 19 to 21; #901, items 7 to 9): the
//! host asks its plugin where a relay can be dialled, tells it when the
//! relay's path is no longer needed, and hears that asking again is worth
//! it. What the host does with the candidates is its caller's.
use super::{Event, Host, State};
use crate::{
    Code, Fault, HostPort, Pipes, Role,
    envelope::{self, Id},
};
use climon2_platform::randomness;
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};

/// How long a plugin has to answer `resolve` (#901, item 8).
pub const RESOLVE_WITHIN: Duration = Duration::from_secs(30);

/// The most candidates of one answer the host reads.
pub const MOST_CANDIDATES: usize = 4;

/// The caller's own number for a relay. It is never sent: the plugin knows
/// the relay by a handle drawn for its process. The caller has no reason to
/// hand this crate the relay's key, and must not.
pub type RelayNumber = u64;

/// Where a plugin says a relay can be dialled.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Candidates {
    /// The candidates the host can dial, in the plugin's order: at most
    /// [`MOST_CANDIDATES`], and possibly none.
    pub addresses: Vec<HostPort>,
    /// Whether the answer held a candidate outside its shape, which was
    /// dropped.
    pub unusable: bool,
}

/// Why a plugin contributes nothing to a relay's pass.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Unresolved {
    /// It answered with an error, `not-ready` among them, or with a result
    /// that has no list of candidates, which reads as `internal`.
    Refused(Fault),
    /// It did not answer within [`RESOLVE_WITHIN`].
    Late,
    /// It stopped being loaded before it answered.
    Gone,
}

/// A relay's path as the plugin holds it, from the first `resolve` until
/// `release`.
struct Path {
    /// The relay's name in this plugin process, drawn at random.
    handle: String,
    /// The `resolve` that has no answer yet.
    open: Option<Open>,
}

#[derive(Clone, Copy)]
struct Open {
    id: Id,
    /// The last moment an answer to it counts.
    until: Duration,
}

/// The paths one plugin process holds.
#[derive(Default)]
pub(super) struct Paths(BTreeMap<RelayNumber, Path>);

impl Paths {
    fn waits(&self, relay: RelayNumber) -> bool {
        self.0.get(&relay).is_some_and(|path| path.open.is_some())
    }

    /// The handle of `relay`'s path, drawn now if it has none. There is
    /// none to give when the operating system gives no random number.
    fn handle(&mut self, relay: RelayNumber) -> Option<String> {
        if let Some(path) = self.0.get(&relay) {
            return Some(path.handle.clone());
        }
        Some(format!("{:016x}", randomness::u64().ok()?))
    }

    /// Takes the open `resolve` that `id` answers, with its relay.
    fn answered(&mut self, id: Id) -> Option<(RelayNumber, Open)> {
        self.take(|open| open.id == id).pop()
    }

    /// Takes every open `resolve` that is `over`, with its relay.
    fn take(&mut self, over: impl Fn(&Open) -> bool) -> Vec<(RelayNumber, Open)> {
        let paths = self.0.iter_mut();
        let taken =
            paths.filter_map(|(relay, path)| Some((*relay, path.open.take_if(|open| over(open))?)));
        taken.collect()
    }
}

/// What `resolve` carries, and nothing else of the relay.
#[derive(Serialize)]
struct Resolve<'a> {
    relay: &'a str,
    address: &'a str,
    label: &'a str,
}

/// What `release` carries.
#[derive(Serialize)]
struct Release<'a> {
    relay: &'a str,
}

impl<P: Pipes> Host<P> {
    /// Asks the plugin, at the time `now`, where `relay` can be dialled.
    /// `address` is the relay's stored address as it is, and `label` the
    /// user's name for the relay.
    ///
    /// Whether an [`Event::Resolved`] for `relay` will come: within
    /// [`RESOLVE_WITHIN`], if the caller goes on taking turns. None will
    /// from a plugin that is not loaded or does not serve the hub end. A
    /// relay whose last question is still open is not asked about again:
    /// the event that comes answers that one. A caller that no longer wants
    /// the answer to it, or whose `address` has changed since, releases the
    /// relay first.
    #[must_use]
    pub fn resolve(
        &mut self,
        now: Duration,
        relay: RelayNumber,
        address: &str,
        label: &str,
    ) -> bool {
        self.paths.waits(relay) || self.ask_after(now, relay, address, label).is_some()
    }

    fn ask_after(
        &mut self,
        now: Duration,
        relay: RelayNumber,
        address: &str,
        label: &str,
    ) -> Option<()> {
        if !(self.at_hub_end() && self.loaded()) {
            return None;
        }
        let handle = self.paths.handle(relay)?;
        let params = Resolve {
            relay: &handle,
            address,
            label,
        };
        let id = self.ask("resolve", &params);
        let until = now + RESOLVE_WITHIN;
        let open = Some(Open { id, until });
        self.paths.0.insert(relay, Path { handle, open });
        Some(())
    }

    /// Tells the plugin that `relay`'s path is no longer needed. No
    /// [`Event::Resolved`] comes for it any more, and the next
    /// [`Host::resolve`] names the relay by another handle. A relay the
    /// plugin holds no path for is not mentioned to it.
    pub fn release(&mut self, relay: RelayNumber) {
        let Some(path) = self.paths.0.remove(&relay) else {
            return;
        };
        if let Some(open) = path.open {
            self.open.remove(&open.id);
        }
        if self.loaded() {
            let relay = &path.handle;
            self.write(&envelope::notice("release", &Release { relay }));
        }
    }

    /// The event for an answer to the open request `id`: a relay's, if it
    /// was a `resolve`. One read after its bound is late, however long the
    /// host took to come back to the pipe.
    pub(super) fn answered(&mut self, id: Id, answer: Result<Value, Fault>) -> Event {
        let Some((relay, open)) = self.paths.answered(id) else {
            return Event::Answered { id, answer };
        };
        let answer = if self.now > open.until {
            Err(Unresolved::Late)
        } else {
            candidates(answer).map_err(Unresolved::Refused)
        };
        Event::Resolved { relay, answer }
    }

    /// Ends each question whose bound has come. A plugin that is not loaded
    /// any more answers none, and its paths and their handles went with it.
    pub(super) fn end_questions(&mut self, events: &mut Vec<Event>) {
        let (loaded, now) = (self.loaded(), self.now);
        let over = self.paths.take(|open| !loaded || now >= open.until);
        for (relay, open) in over {
            self.open.remove(&open.id);
            let why = if loaded {
                Unresolved::Late
            } else {
                Unresolved::Gone
            };
            events.push(Event::Resolved {
                relay,
                answer: Err(why),
            });
        }
        if !loaded {
            self.paths = Paths::default();
        }
    }

    /// A `ready` notice, which only the hub end has: in another role it is
    /// a notification the host does not know.
    pub(super) fn ready(&self) -> Option<Event> {
        self.at_hub_end().then_some(Event::Ready)
    }

    fn at_hub_end(&self) -> bool {
        self.started.serving.role() == Role::Hub
    }

    fn loaded(&self) -> bool {
        matches!(self.state, State::Loaded(_))
    }
}

/// A result without the list the contract requires is a failure of the
/// plugin's.
const NO_LIST: Fault = Fault {
    code: Code::Internal,
    says: None,
};

/// The first [`MOST_CANDIDATES`] candidates of `answer`, each kept or
/// dropped by its shape. Any further ones are not looked at.
fn candidates(answer: Result<Value, Fault>) -> Result<Candidates, Fault> {
    let answer = answer?;
    let given = answer.get("candidates").and_then(Value::as_array);
    let given = given.ok_or(NO_LIST)?.iter().take(MOST_CANDIDATES);
    let read: Vec<Option<HostPort>> = given.map(HostPort::read).collect();
    Ok(Candidates {
        unusable: read.iter().any(Option::is_none),
        addresses: read.into_iter().flatten().collect(),
    })
}
