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
//!
//! While that plugin asks its user something, the pairing waits as long as
//! that takes (#2406): its user opens the question from the form, and may
//! give the pairing up instead.
use super::{LinkClock, Remote};
use crate::{
    Greeting, System,
    links::{self, Planned, warned},
    transports::{Asking, Ready, Standings, Stood},
};
use climon2_core::plugin::{Condition, PluginName, TransportChoice};
use climon2_link::Pin;
use climon2_plugin_host::{HostPort, Prompt, PromptNumber, RESOLVE_WITHIN, RelayNumber};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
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

/// Why a plugin that waits for a sign-in has no candidate.
const SIGN_IN: &str = "sign-in needed";

/// What a pairing its user gave up came to, which nobody is told.
const GIVEN_UP: &str = "the pairing was given up";

/// The pairing under way, as the monitor's thread keeps it.
pub(crate) struct Underway {
    outcome: Receiver<Outcome>,
    /// The plugin it asks where its relay is, if any, and its number there.
    asks: Option<(PluginName, RelayNumber)>,
    phase: Phase,
}

/// How far a pairing is. Its thread and the monitor's both move it on, and
/// each from where it is: one given up is never dialled.
#[derive(Clone, Debug, Default)]
struct Phase {
    at: Arc<Mutex<At>>,
    /// Whether its user has answered what its plugin asked since its thread
    /// last looked, which may be sooner than that saw the prompt.
    answered: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum At {
    /// It asks its plugin where the relay is, if it has one.
    #[default]
    Asking,
    /// So it does, and its user cancelled what the plugin asked them.
    Declined,
    /// Its user gave it up.
    GivenUp,
    /// It dials.
    Dialling,
}

impl Phase {
    fn at(&self) -> At {
        *self.at.lock().expect("no holder panics")
    }

    /// Goes on from asking `to` there: whether it was still asking.
    fn leave(&self, to: At) -> bool {
        let mut at = self.at.lock().expect("no holder panics");
        let asking = *at == At::Asking;
        if asking {
            *at = to;
        }
        asking
    }

    /// Begins to dial, unless its user gave it up: whether it does.
    fn dials(&self) -> bool {
        let mut at = self.at.lock().expect("no holder panics");
        let on = *at != At::GivenUp;
        if on {
            *at = At::Dialling;
        }
        on
    }
}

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
        let route = self.route();
        let (phase, number) = (route.phase.clone(), route.number);
        let asks = transport.clone().map(|name| (name, number));
        let chosen = transport.map_or(TransportChoice::None, TransportChoice::Plugin);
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
        self.pairing = Some(Underway {
            outcome,
            asks,
            phase,
        });
        Ok(())
    }

    /// The prompt that the pairing under way waits on.
    pub(crate) fn pairing_prompt(&self) -> Option<Prompt> {
        let pairing = self.pairing.as_ref()?;
        let (plugin, _) = pairing.asks.as_ref()?;
        let asking = pairing.phase.at() == At::Asking;
        self.standings.prompt(plugin).filter(|_| asking)
    }

    /// The user answered the prompt `number`, or `declined` it. A pairing
    /// that waits on it asks its plugin again, or no more.
    pub(super) fn pairing_answered(&self, number: PromptNumber, declined: bool) {
        let prompt = self.pairing_prompt();
        let its = prompt.is_some_and(|prompt| prompt.number() == number);
        let Some(pairing) = self.pairing.as_ref().filter(|_| its) else {
            return;
        };
        if declined {
            pairing.phase.leave(At::Declined);
        } else {
            pairing.phase.answered.store(true, Ordering::Relaxed);
        }
    }

    /// Gives up the pairing under way while it waits on a prompt: whether
    /// there was one. Its thread ends without a dial, and nobody hears what
    /// it came to.
    pub(crate) fn give_up_pairing(&mut self) -> bool {
        let waits = self.pairing_prompt().is_some();
        let given = |it: &mut Underway| waits && it.phase.leave(At::GivenUp);
        let given = self.pairing.take_if(given);
        let asked = given.as_ref().and_then(|it| it.asks.as_ref());
        if let Some((plugin, number)) = asked {
            self.shared.transports.release(plugin, *number);
        }
        given.is_some()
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
            prompts: self.prompts,
            phase: Phase::default(),
            number,
        }
    }

    /// The outcome of the pairing under way, once it has one.
    pub(crate) fn paired(&mut self) -> Option<Outcome> {
        let outcome = match self.pairing.as_ref()?.outcome.try_recv() {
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
    /// Whether what a plugin asks can be shown.
    prompts: bool,
    phase: Phase,
    /// The pairing's own number for its relay.
    number: RelayNumber,
}

/// What is known of a plugin that has given no candidate.
#[derive(Clone, Copy, Debug)]
struct Known<'a> {
    /// How it stands since it answered.
    stood: Option<&'a Stood>,
    /// Its answer, if it gave one itself.
    empty: Option<&'a warned::Empty>,
    /// Whether what it asks can be shown.
    prompts: bool,
    /// Whether its user cancelled what it asked.
    declined: bool,
    /// Whether something else happened since that makes it worth asking
    /// again: it said `ready`, its transport came up or its prompt ended.
    news: bool,
}

/// What is to be done about a plugin that has given no candidate.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// Ask it again now.
    Ask,
    /// It may have one yet.
    Wait,
    /// It may have one once its user has dealt with its prompt, however long
    /// that takes.
    Prompted,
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
        let paired = self.phase.dials().then(|| {
            let warning = found.as_ref().err().cloned();
            if let Some(warning) = &warning {
                tracing::warn!("{warning}");
            }
            let contributed = found.unwrap_or_default();
            let paired = planned.pair_at(&contributed, pin, greeting, &System);
            paired.map_err(|unpaired| match warning {
                Some(warning) => format!("{warning}; {unpaired}"),
                None => format!("{unpaired}"),
            })
        });
        if let Some(name) = plugin {
            self.transports.release(name, self.number);
        }
        paired.unwrap_or_else(|| Err(GIVEN_UP.to_owned()))
    }

    /// The candidates of the plugin `name`, asked until it has some, or why
    /// it has none.
    fn found(&self, name: &PluginName, planned: &Planned) -> Result<Vec<HostPort>, String> {
        let (address, label) = (planned.address(), planned.label());
        let ready = Ready::default();
        let mut until = None;
        while self.phase.at() != At::GivenUp {
            let up = self.stood(name).is_some_and(|stood| up(&stood));
            ready.take();
            let resolve = &self.transports;
            let answer = resolve.resolve(name, self.number, address, label, &ready);
            let found = answer.recv().unwrap_or_default();
            if !found.is_empty() {
                return Ok(found);
            }
            let first = || self.clock.now() + RESOLVE_WITHIN;
            let until = until.get_or_insert_with(first);
            self.awaited(name, (&ready, up), until)?;
        }
        Err(GIVEN_UP.to_owned())
    }

    /// Waits until the plugin `name`, which gave no candidate, is worth
    /// asking again, or says why it is not: by `until` at the latest, which
    /// an open prompt puts off. `ready` is what it said since it was asked,
    /// and `up` whether its transport was up before.
    fn awaited(
        &self,
        name: &PluginName,
        (ready, was_up): (&Ready, bool),
        until: &mut Instant,
    ) -> Result<(), String> {
        let empty = ready.empty();
        let mut prompted = false;
        loop {
            // Read first: a prompt that puts the deadline off is then seen
            // by any look that finds it passed.
            let now = self.clock.now();
            if self.phase.answered.swap(false, Ordering::Relaxed) {
                prompted = true;
                *until = now + RESOLVE_WITHIN;
            }
            let stood = self.stood(name);
            let stood = stood.as_ref();
            let phase = self.phase.at();
            let known = Known {
                stood,
                empty: empty.as_ref(),
                prompts: self.prompts,
                declined: phase == At::Declined,
                news: ready.said() || prompted || (!was_up && stood.is_some_and(up)),
            };
            match next(name, known) {
                Next::End(why) => return Err(why),
                _ if phase == At::GivenUp || self.stopping.load(Ordering::Relaxed) => {
                    return Err(GIVEN_UP.to_owned());
                }
                Next::Prompted => {
                    prompted = true;
                    *until = now + RESOLVE_WITHIN;
                }
                _ if now >= *until => return Err(known.unhelpful(name)),
                Next::Ask => return Ok(()),
                Next::Wait => self.clock.kept(PAIRING_WAIT, now),
            }
            System.pause(TICK);
        }
    }

    fn stood(&self, name: &PluginName) -> Option<Stood> {
        self.standings.settled().remove(name)
    }
}

fn up(stood: &Stood) -> bool {
    stood.condition == Condition::Up
}

fn waits_for_sign_in(stood: &Stood) -> bool {
    stood.condition == Condition::SignInNeeded
}

impl Known<'_> {
    /// The sentence for a plugin that has no candidate: what it last said of
    /// its transport says more than its answer.
    fn unhelpful(self, name: &PluginName) -> String {
        let stood = self.stood.and_then(|stood| {
            let sign_in = waits_for_sign_in(stood).then_some(SIGN_IN);
            sign_in.or(stood.why.as_deref())
        });
        let why = stood.or_else(|| self.empty?.why.as_deref());
        warned::offers_none(name, why)
    }

    /// The sentence for a plugin that will give no candidate as it stands.
    fn ended(self, name: &PluginName) -> Option<String> {
        let stood = self.stood?;
        match stood.condition {
            Condition::NotLoaded => {
                let why = stood.why.as_deref().unwrap_or_default();
                Some(warned::not_loaded(name, why))
            }
            Condition::Failed | Condition::Restarting => Some(self.unhelpful(name)),
            _ if self.prompts => None,
            _ => {
                let mute = waits_for_sign_in(stood) || stood.prompt.is_some();
                mute.then(|| warned::mute(name))
            }
        }
    }

    /// Whether the plugin may have a candidate later without being asked
    /// anything now: it answered that it is not ready, gave no answer of its
    /// own, or needs a sign-in, which it is about to ask for.
    fn hopeful(self) -> bool {
        self.empty.is_none_or(|empty| empty.unready) || self.stood.is_some_and(waits_for_sign_in)
    }
}

/// What comes next with the plugin `name`, of which this is `known`.
fn next(name: &PluginName, known: Known<'_>) -> Next {
    if let Some(ended) = known.ended(name) {
        return Next::End(ended);
    }
    if known.declined {
        return Next::End(known.unhelpful(name));
    }
    if known.stood.is_some_and(|stood| stood.prompt.is_some()) {
        return Next::Prompted;
    }
    match (known.news, known.hopeful()) {
        (true, _) => Next::Ask,
        (_, true) => Next::Wait,
        _ => Next::End(known.unhelpful(name)),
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
        remote.pairing = Some(Underway {
            outcome,
            asks: None,
            phase: Phase::default(),
        });
        assert!(remote.paired().is_none());
        assert!(remote.pairing.is_some());

        drop(running);
        let ended = remote.paired().expect("the pairing is over");
        assert_eq!(ended.unwrap_err(), "the pairing ended");
        assert!(remote.pairing.is_none());
        assert!(remote.paired().is_none());
    }

    /// #2405: once a pairing dials it can't be given up, and one given up is
    /// never dialled. What its user cancelled ends the asking alone.
    #[test]
    fn a_pairing_is_given_up_only_before_it_dials() {
        let phase = Phase::default();
        assert!(phase.leave(At::Declined));
        assert!(!phase.leave(At::GivenUp));
        assert!(phase.dials());
        assert!(!phase.leave(At::GivenUp));
        assert_eq!(phase.at(), At::Dialling);
        let phase = Phase::default();
        assert!(phase.leave(At::GivenUp));
        assert!(!phase.dials());
        assert_eq!(phase.at(), At::GivenUp);
    }

    /// #2405: what comes next with a plugin that gave no candidate, for a
    /// monitor that shows what it asks and for one that does not.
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
        let starting = stood(Condition::Starting, None);
        let retrying = stood(Condition::Retrying, Some("no network"));
        let up = stood(Condition::Up, None);
        let gone = stood(Condition::NotLoaded, Some("not installed"));
        let failed = stood(Condition::Failed, Some("it gave up"));
        let restarting = stood(Condition::Restarting, None);
        let sign_in = stood(Condition::SignInNeeded, Some("its provider waits"));
        // Each with whether there is news, then whether its user declined.
        let cases = [
            (None, None, (false, false), Next::Wait),
            (None, None, (true, false), Next::Ask),
            (Some(&starting), Some(&unready), (false, false), Next::Wait),
            (Some(&starting), Some(&unready), (true, false), Next::Ask),
            (
                Some(&up),
                Some(&none),
                (false, false),
                end(": it offers no address"),
            ),
            (Some(&up), Some(&none), (true, false), Next::Ask),
            (
                Some(&up),
                Some(&refused),
                (false, false),
                end(": refused; it offers no address"),
            ),
            (
                Some(&retrying),
                Some(&refused),
                (false, false),
                end(": no network; it offers no address"),
            ),
            (
                Some(&starting),
                Some(&unready),
                (true, true),
                end(": not ready yet; it offers no address"),
            ),
            (
                Some(&gone),
                None,
                (true, false),
                end(" not loaded: not installed"),
            ),
            (
                Some(&failed),
                Some(&unready),
                (true, false),
                end(": it gave up; it offers no address"),
            ),
            (
                Some(&restarting),
                None,
                (true, false),
                end(": it offers no address"),
            ),
            (Some(&sign_in), Some(&refused), (false, false), Next::Wait),
            (
                Some(&sign_in),
                Some(&unready),
                (false, true),
                end(": sign-in needed; it offers no address"),
            ),
        ];
        for (at, (stood, empty, (news, declined), comes)) in cases.into_iter().enumerate() {
            let known = Known {
                stood,
                empty,
                prompts: true,
                declined,
                news,
            };
            assert_eq!(next(&foo, known), comes, "case {at}");
        }
        let mute = Known {
            stood: Some(&sign_in),
            empty: Some(&unready),
            prompts: false,
            declined: false,
            news: true,
        };
        let sentence = ": sign-in needed: run c2 monitor pair in a terminal once";
        assert_eq!(next(&foo, mute), end(sentence));
        let quiet = Known {
            stood: Some(&starting),
            ..mute
        };
        assert_eq!(next(&foo, quiet), Next::Ask);
    }
}
