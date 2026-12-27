//! A pairing the links dialog asks for (#512; #474, items 6 and 7), run
//! off the monitor's thread, since a dial and a pairing run may each take
//! seconds. One runs at a time. Its outcome is the relay paired with and
//! its record, or why it did not pair, as the user reads it.
//!
//! A pairing with a relay to be reached through a transport plugin is
//! dialled where that plugin says (#2405), as a link to it is. It asks the
//! monitor's own process of the plugin, under a number of its own, and
//! starts no other. The plugin is told the address and the user's name for
//! the relay, and nothing else of the pairing.
use super::{LinkClock, Remote};
use crate::{
    Greeting, System,
    links::{self, Planned, warned},
    transports::{Asking, Ready, Standings, Stood},
};
use climon2_core::plugin::{Condition, PluginName, TransportChoice};
use climon2_link::Pin;
use climon2_plugin_host::{HostPort, RESOLVE_WITHIN, RelayNumber};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// What a pairing came to.
pub(crate) type Outcome = Result<crate::Paired, String>;

/// Why a pairing was not started.
const UNDER_WAY: &str = "a pairing is already under way";

/// The wait for a plugin that is not ready, as the links' clock hears it
/// kept.
const PAIRING_WAIT: &str = "pairing wait";

/// How long that wait lasts between two looks.
const TICK: Duration = Duration::from_millis(10);

impl Remote {
    /// Starts pairing with the relay at `address` by `pin`, to be reached
    /// through the plugin `transport` if one is given, unless a pairing is
    /// under way: then its refusal.
    pub(crate) fn pair(
        &mut self,
        address: String,
        pin: Pin,
        transport: Option<PluginName>,
    ) -> Result<(), String> {
        if self.pairing.is_some() {
            return Err(UNDER_WAY.to_owned());
        }
        let (sent, outcome) = mpsc::channel();
        let home = self.home.clone();
        let greeting = self.shared.dialling.greeting;
        let dispatch = self.shared.dispatch.clone();
        let chosen = transport.map_or(TransportChoice::None, TransportChoice::Plugin);
        let route = self.route();
        let started = thread::Builder::new()
            .name("pairing".into())
            .spawn(move || {
                tracing::dispatcher::with_default(&dispatch, || {
                    let planned = links::plan(&home, &address, None, Some(chosen));
                    let planned = planned.map_err(|unpaired| unpaired.to_string());
                    let _ = sent.send(planned.and_then(|it| route.pair(&it, &pin, greeting)));
                });
            });
        started.map_err(|error| error.to_string())?;
        self.pairing = Some(outcome);
        Ok(())
    }

    /// How the next pairing asks a plugin where its relay is.
    fn route(&mut self) -> Route {
        let number = self.numbered;
        self.numbered += 1;
        Route {
            transports: self.shared.transports.clone(),
            standings: self.standings.clone(),
            clock: Arc::clone(&self.clock),
            stopping: Arc::clone(&self.stopping),
            number,
        }
    }

    /// The outcome of the pairing under way, once it has one.
    pub(crate) fn paired(&mut self) -> Option<Outcome> {
        let outcome = match self.pairing.as_ref()?.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("the pairing ended".to_owned()),
        };
        self.pairing = None;
        Some(outcome)
    }
}

/// How one pairing asks the monitor's plugins where its relay is.
struct Route {
    transports: Asking,
    standings: Standings,
    clock: LinkClock,
    /// Raised once the monitor stops.
    stopping: Arc<AtomicBool>,
    /// The pairing's own number for its relay.
    number: RelayNumber,
}

/// What is to be done about a plugin that has given no candidate.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// Ask it again now.
    Ask,
    /// It may have one yet.
    Wait,
    /// It will have none, which this sentence says.
    End(String),
}

impl Route {
    /// Pairs as `planned`, dialling where its plugin says if it has one.
    /// With a plugin that says nothing the typed address is dialled, if it
    /// can be, and a failure says of the plugin first why.
    fn pair(&self, planned: &Planned, pin: &Pin, greeting: Greeting) -> Outcome {
        let plugin = planned.plugin();
        let found = plugin.map_or(Ok(Vec::new()), |name| self.found(name, planned));
        let warning = found.as_ref().err().cloned();
        if let Some(warning) = &warning {
            tracing::warn!("{warning}");
        }
        let contributed = found.unwrap_or_default();
        let paired = planned.pair_at(&contributed, pin, greeting, &System);
        if let Some(name) = plugin {
            self.transports.release(name, self.number);
        }
        let failed = |unpaired| match warning {
            Some(warning) => format!("{warning}; {unpaired}"),
            None => format!("{unpaired}"),
        };
        paired.map_err(failed)
    }

    /// The candidates of the plugin `name`, asked until it has some, or why
    /// it has none.
    fn found(&self, name: &PluginName, planned: &Planned) -> Result<Vec<HostPort>, String> {
        let (address, label) = (planned.address(), planned.label());
        let ready = Ready::default();
        let mut until = None;
        loop {
            let up = self.stood(name).is_some_and(|stood| up(&stood));
            ready.take();
            let resolve = &self.transports;
            let answer = resolve.resolve(name, self.number, address, label, &ready);
            let found = answer.recv().unwrap_or_default();
            if !found.is_empty() {
                return Ok(found);
            }
            let until = *until.get_or_insert_with(|| self.clock.now() + RESOLVE_WITHIN);
            self.awaited(name, (&ready, up), until)?;
        }
    }

    /// Waits until the plugin `name`, which gave no candidate, is worth
    /// asking again, or says why it is not: by `until` at the latest. `ready`
    /// is what it said since it was asked, and `up` whether its transport was
    /// up before.
    fn awaited(
        &self,
        name: &PluginName,
        (ready, up): (&Ready, bool),
        until: Instant,
    ) -> Result<(), String> {
        let empty = ready.empty();
        loop {
            let stood = self.stood(name);
            let next = next(name, stood.as_ref(), empty.as_ref(), (ready.said(), up));
            let now = self.clock.now();
            match next {
                Next::End(why) => return Err(why),
                _ if self.over(now, until) => {
                    let why = why(stood.as_ref(), empty.as_ref());
                    return Err(warned::offers_none(name, why));
                }
                Next::Ask => return Ok(()),
                Next::Wait => self.clock.kept(PAIRING_WAIT, now),
            }
            System.pause(TICK);
        }
    }

    /// Whether nothing is waited for any more at the time `now`.
    fn over(&self, now: Instant, until: Instant) -> bool {
        now >= until || self.stopping.load(Ordering::Relaxed)
    }

    fn stood(&self, name: &PluginName) -> Option<Stood> {
        self.standings.latest().remove(name)
    }
}

fn up(stood: &Stood) -> bool {
    stood.condition == Condition::Up
}

/// Why a plugin that stands as `stood` and answered `empty` has no
/// candidate: what it last said of its transport says more.
fn why<'a>(stood: Option<&'a Stood>, empty: Option<&'a warned::Empty>) -> Option<&'a str> {
    let stood = stood.and_then(|stood| stood.why.as_deref());
    stood.or_else(|| empty?.why.as_deref())
}

/// What comes next with the plugin `name`, which stands as `stood` and gave
/// no candidate: `empty` is its answer, if it gave one itself. It said since
/// that it is `ready`, or not, and was `up` before it was asked, or not. How
/// it stands may be a turn behind what it answered, so with no answer of its
/// own only a state in which it gives none ends the wait.
fn next(
    name: &PluginName,
    stood: Option<&Stood>,
    empty: Option<&warned::Empty>,
    (ready, was_up): (bool, bool),
) -> Next {
    let why = why(stood, empty);
    if let Some(ended) = stood.and_then(|stood| ended(name, stood, why)) {
        return Next::End(ended);
    }
    if ready || (!was_up && stood.is_some_and(up)) {
        return Next::Ask;
    }
    match empty {
        Some(empty) if !empty.unready => Next::End(warned::offers_none(name, why)),
        _ => Next::Wait,
    }
}

/// The sentence for a plugin that will give no candidate while it stands as
/// `stood`, for `why`; nothing for one that may.
fn ended(name: &PluginName, stood: &Stood, why: Option<&str>) -> Option<String> {
    match stood.condition {
        Condition::NotLoaded => Some(warned::not_loaded(name, why.unwrap_or_default())),
        Condition::Failed | Condition::Restarting => Some(warned::offers_none(name, why)),
        Condition::SignInNeeded => Some(warned::mute(name)),
        _ => stood.prompt.is_some().then(|| warned::mute(name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::AtomicBool};

    /// A pairing whose thread ended without an outcome ends as "the
    /// pairing ended", and another may start; one still running has no
    /// outcome yet.
    #[test]
    fn a_pairing_that_ends_without_an_outcome_is_over() {
        let mut remote = super::super::tests::holding(Vec::new(), Arc::new(AtomicBool::new(false)));
        let (running, outcome) = mpsc::channel();
        remote.pairing = Some(outcome);
        assert!(remote.paired().is_none());
        assert!(remote.pairing.is_some());

        drop(running);
        let ended = remote.paired().expect("the pairing is over");
        assert_eq!(ended.unwrap_err(), "the pairing ended");
        assert!(remote.pairing.is_none());
        assert!(remote.paired().is_none());
    }

    /// #2405: what comes next with a plugin that gave no candidate. How it
    /// stands may be a turn behind its answer.
    #[test]
    fn a_plugin_with_no_candidate_is_asked_again_waited_for_or_given_up() {
        let foo = PluginName::parse("foo").unwrap();
        let stood = |condition, why: Option<&str>| Stood {
            condition,
            why: why.map(str::to_owned),
            prompt: None,
        };
        let empty = |unready, why: Option<&str>| warned::Empty {
            unready,
            why: why.map(str::to_owned),
        };
        let end = |why: &str| Next::End(format!("transport foo{why}"));
        let (unready, none) = (empty(true, Some("not ready yet")), empty(false, None));
        let refused = empty(false, Some("refused"));
        let (quiet, ready) = ((false, false), (true, false));
        let starting = stood(Condition::Starting, None);
        let retrying = stood(Condition::Retrying, Some("no network"));
        let up = stood(Condition::Up, None);
        let gone = stood(Condition::NotLoaded, Some("not installed"));
        let failed = stood(Condition::Failed, Some("it gave up"));
        let restarting = stood(Condition::Restarting, None);
        let sign_in = stood(Condition::SignInNeeded, None);
        let sentence = ": sign-in needed: run c2 monitor pair in a terminal once";
        let cases = [
            (None, None, quiet, Next::Wait),
            (None, None, ready, Next::Ask),
            (Some(&starting), None, quiet, Next::Wait),
            (Some(&starting), Some(&unready), quiet, Next::Wait),
            (Some(&retrying), Some(&unready), quiet, Next::Wait),
            (Some(&starting), Some(&unready), ready, Next::Ask),
            (Some(&up), Some(&unready), quiet, Next::Ask),
            (Some(&up), Some(&unready), (false, true), Next::Wait),
            (Some(&up), Some(&unready), (true, true), Next::Ask),
            (
                Some(&up),
                Some(&none),
                (false, true),
                end(": it offers no address"),
            ),
            (
                Some(&up),
                Some(&refused),
                (false, true),
                end(": refused; it offers no address"),
            ),
            (
                Some(&retrying),
                Some(&refused),
                quiet,
                end(": no network; it offers no address"),
            ),
            (Some(&gone), None, ready, end(" not loaded: not installed")),
            (
                Some(&failed),
                Some(&unready),
                ready,
                end(": it gave up; it offers no address"),
            ),
            (
                Some(&restarting),
                None,
                quiet,
                end(": it offers no address"),
            ),
            (Some(&sign_in), Some(&unready), ready, end(sentence)),
        ];
        for (at, (stood, empty, said, comes)) in cases.into_iter().enumerate() {
            assert_eq!(next(&foo, stood, empty, said), comes, "case {at}");
        }
    }
}
