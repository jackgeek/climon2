//! The transport toasts (toasts.md, "Transport toasts"; TLK-15, #2407): a
//! prompt of a transport plugin starts waiting, a plugin becomes `Not
//! loaded` or `Failed`, and a relay enters `No transport`. Nothing else a
//! plugin does raises one. Pure: it compares what the monitor library lists
//! at one moment with what was told before.
//!
//! A cause is told once, however often it is looked at again. A plugin
//! decides when it prompts and fails, so what it can raise is bounded: one
//! toast in [`PAUSE`] for each of the two causes that are a plugin's, and
//! one for each relay's. A cause that begins sooner is told once the pause
//! is over, if it lasts until then. What a plugin says is in none of them.
use climon2_monitor::{Condition, PublicKey, RelayView, SessionState, Toasting, toast::Kind};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// How long after a toast no other is raised for the same cause of the
/// same plugin or relay.
pub(super) const PAUSE: Duration = Duration::from_secs(5 * 60);

/// Whether something needs the user at one moment.
enum Need<T> {
    /// It does, for this cause.
    Is(T),
    /// It does no longer.
    Over,
    /// Nothing says yet, as while a plugin starts again: what was told
    /// still stands.
    Unsettled,
}

/// One thing that can need the user, and what was told of it.
#[derive(Debug)]
struct Told<T> {
    /// The cause told, until it is over.
    cause: Option<T>,
    /// When a toast was last raised.
    at: Option<Instant>,
}

impl<T> Default for Told<T> {
    fn default() -> Self {
        Self {
            cause: None,
            at: None,
        }
    }
}

impl<T: PartialEq> Told<T> {
    /// Whether to raise a toast at `now`, when things stand as `need` says.
    /// A cause that begins within the pause stays untold, to be raised
    /// later.
    fn raised(&mut self, need: Need<T>, now: Instant) -> bool {
        match need {
            Need::Is(cause) => self.cause.as_ref() != Some(&cause) && self.raise(cause, now),
            Need::Over => {
                self.cause = None;
                false
            }
            Need::Unsettled => false,
        }
    }

    fn raise(&mut self, cause: T, now: Instant) -> bool {
        let paused = |at| now.saturating_duration_since(at) < PAUSE;
        if self.at.is_some_and(paused) {
            return false;
        }
        (self.cause, self.at) = (Some(cause), Some(now));
        true
    }
}

/// What was told of one plugin.
#[derive(Debug, Default)]
struct Plugin {
    asks: Told<()>,
    /// `Not loaded` or `Failed`.
    trouble: Told<Condition>,
}

impl Plugin {
    /// The toasts it raises at `now`, as `relay`, one that is reached
    /// through it, lists it: each the state it says.
    fn heard(&mut self, relay: &RelayView, now: Instant) -> impl Iterator<Item = Condition> {
        let asks = if relay.offers.answer {
            Need::Is(())
        } else {
            Need::Over
        };
        let asks = self.asks.raised(asks, now);
        let state = relay.transport.as_ref().and_then(|plugin| plugin.state);
        let trouble = self.trouble.raised(trouble(state), now);
        let asks = asks.then_some(Condition::SignInNeeded);
        asks.into_iter().chain(state.filter(|_| trouble))
    }
}

/// Whether a plugin in `state` cannot be used. Only one that is up is out
/// of trouble: a plugin that is looked at again, or starts again, passes
/// other states on its way back to the same trouble.
fn trouble(state: Option<Condition>) -> Need<Condition> {
    match state {
        Some(trouble @ (Condition::NotLoaded | Condition::Failed)) => Need::Is(trouble),
        Some(Condition::Up) => Need::Over,
        _ => Need::Unsettled,
    }
}

/// Whether `relay` shows `No transport`. Dialling it and its user's
/// disconnect say nothing about its transport.
fn lacking(relay: &RelayView) -> Need<()> {
    match relay.value {
        Some(SessionState::NoTransport) => Need::Is(()),
        Some(SessionState::Dialling | SessionState::LinkDisconnected) => Need::Unsettled,
        _ => Need::Over,
    }
}

/// Whether `relay` shows `No transport`, or will once it is next dialled:
/// nothing but its plugin, which is not loaded, can use its address.
fn left_without(relay: &RelayView) -> bool {
    let settled = [SessionState::LinkDisconnected, SessionState::PairAgain];
    let dialled = relay.value.is_some_and(|state| !settled.contains(&state));
    let unloaded = relay
        .transport
        .as_ref()
        .is_some_and(|plugin| plugin.state == Some(Condition::NotLoaded) && !plugin.dials_stored);
    dialled && unloaded
}

/// What was told of every relay and every plugin that a relay names.
#[derive(Debug, Default)]
pub(super) struct Needs {
    relays: BTreeMap<PublicKey, Told<()>>,
    plugins: BTreeMap<String, Plugin>,
}

impl Needs {
    /// The toasts that `relays`, as listed at `now`, raise.
    pub(super) fn heard(&mut self, relays: &[RelayView], now: Instant) -> Vec<Toasting> {
        self.forget(relays);
        let mut toasts = Vec::new();
        for relay in relays {
            if self
                .relays
                .entry(relay.relay)
                .or_default()
                .raised(lacking(relay), now)
            {
                let state = SessionState::NoTransport;
                toasts.push(Toasting::Link(relay.name.clone(), state));
            }
        }
        for relay in relays {
            toasts.extend(self.of_plugin(relay, relays, now));
        }
        toasts
    }

    /// The toasts the plugin that `relay` names raises, `relays` being all
    /// there are. That it is not loaded is said by each relay this leaves
    /// without a transport, which says more, and by the plugin only if it
    /// leaves none so: one cause is told once.
    fn of_plugin(
        &mut self,
        relay: &RelayView,
        relays: &[RelayView],
        now: Instant,
    ) -> Vec<Toasting> {
        let Some(name) = named(relay) else {
            return Vec::new();
        };
        let plugin = self.plugins.entry(name.to_owned()).or_default();
        let mut same = relays.iter().filter(|other| named(other) == Some(name));
        if same.any(left_without) {
            plugin.trouble.cause = Some(Condition::NotLoaded);
        }
        let raised = plugin.heard(relay, now);
        raised.map(|state| said(name, state)).collect()
    }

    /// Forgets the relays that are not among `relays`, and the plugins that
    /// none of those names.
    fn forget(&mut self, relays: &[RelayView]) {
        self.relays
            .retain(|key, _| relays.iter().any(|relay| relay.relay == *key));
        self.plugins
            .retain(|name, _| relays.iter().any(|relay| named(relay) == Some(name)));
    }
}

/// The plugin `relay` is reached through, if its record names one.
fn named(relay: &RelayView) -> Option<&str> {
    let plugin = relay.transport.as_ref()?;
    Some(&plugin.name)
}

/// The toast that says the plugin `name` is in `state`, in climon2's own
/// words.
fn said(name: &str, state: Condition) -> Toasting {
    let state = state.to_string().to_lowercase();
    Toasting::Notice(Kind::Transport, format!("transport {name}: {state}"))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{DIALLED, relay};
    use super::*;
    use climon2_monitor::TransportView;

    const LINKED: Option<SessionState> = None;
    const LOST: Option<SessionState> = Some(SessionState::LinkLost);
    const LACKING: Option<SessionState> = Some(SessionState::NoTransport);
    const DIALLING: Option<SessionState> = Some(SessionState::Dialling);
    const NOT_LOADED: Option<Condition> = Some(Condition::NotLoaded);

    /// The relay `byte`, its link in `state`, reached through the plugin
    /// `foo`, which is in `plugin` and says something nobody else would.
    fn through(byte: u8, state: Option<SessionState>, plugin: Option<Condition>) -> RelayView {
        let mut relay = relay(byte, ["", "yak", "oak"][usize::from(byte)], DIALLED);
        relay.value = state;
        relay.transport = Some(TransportView {
            name: "foo".to_owned(),
            state: plugin,
            why: Some("the plugin failed; the plugin says \"spcaf\"".to_owned()),
            linked_through: None,
            dials_stored: false,
        });
        relay
    }

    /// [`through`], at a stored address that is dialled while the plugin is
    /// not loaded.
    fn dialable(byte: u8, state: Option<SessionState>, plugin: Option<Condition>) -> RelayView {
        let mut relay = through(byte, state, plugin);
        relay.transport.as_mut().unwrap().dials_stored = plugin == NOT_LOADED;
        relay
    }

    /// The same relay, its plugin asking something.
    fn asking(mut relay: RelayView) -> RelayView {
        relay.offers.answer = true;
        relay
    }

    /// What was told, on a clock the test moves.
    struct Heard(Needs, Instant);

    impl Heard {
        fn new() -> Self {
            Self(Needs::default(), climon2_platform::clock::epoch())
        }

        /// The toasts `relays` raise now, as they read.
        fn of(&mut self, relays: &[RelayView]) -> Vec<String> {
            let toasts = self.0.heard(relays, self.1);
            let read = toasts.into_iter().map(|toast| match toast {
                Toasting::Link(name, SessionState::NoTransport) => format!("[{name}] No transport"),
                Toasting::Notice(Kind::Transport, text) => text,
                other => panic!("{other:?} is no transport toast"),
            });
            read.collect()
        }

        fn moved(&mut self, on: Duration) {
            self.1 += on;
        }
    }

    const NONE: [&str; 0] = [];
    const ASKS: [&str; 1] = ["transport foo: sign-in needed"];
    const FAILED: [&str; 1] = ["transport foo: failed"];
    const UNLOADED: [&str; 1] = ["transport foo: not loaded"];
    const NEEDS: [&str; 1] = ["[yak] No transport"];

    /// TLK-15 (pure supplement): of the seven states of a plugin only
    /// `Failed` and `Not loaded` raise a toast, once each, and
    /// `Sign-in needed` raises one only as a prompt starts waiting. None
    /// says anything of the plugin's but its name.
    #[test]
    fn tlk_15_only_a_state_that_needs_the_user_raises_a_toast() {
        let quiet = [
            Condition::Starting,
            Condition::SignInNeeded,
            Condition::Up,
            Condition::Retrying,
            Condition::Restarting,
        ];
        let quiet = quiet.map(Some).into_iter().chain([None]);
        let mut heard = Heard::new();
        for state in quiet.clone() {
            assert_eq!(heard.of(&[dialable(1, LOST, state)]), NONE, "{state:?}");
        }
        let asks = asking(through(1, LOST, Some(Condition::SignInNeeded)));
        assert_eq!(heard.of(std::slice::from_ref(&asks)), ASKS);
        assert_eq!(heard.of(&[asks]), NONE);
        for (trouble, said) in [
            (Condition::Failed, FAILED),
            (Condition::NotLoaded, UNLOADED),
        ] {
            let mut heard = Heard::new();
            let trouble = dialable(1, LOST, Some(trouble));
            assert_eq!(heard.of(std::slice::from_ref(&trouble)), said);
            assert_eq!(heard.of(&[trouble]), NONE);
            for state in quiet.clone() {
                assert_eq!(heard.of(&[dialable(1, LOST, state)]), NONE, "{state:?}");
            }
        }
        // A relay with no plugin raises none.
        assert_eq!(Heard::new().of(&[relay(1, "yak", DIALLED)]), NONE);
    }

    /// #2407: a relay enters `No transport` from being linked, from a lost
    /// link, from being dialled at the monitor's start, and also when it is
    /// first listed so. Each is one toast, however often it is looked at
    /// again, and whether its user disconnects and reconnects it meanwhile.
    #[test]
    fn a_relay_that_enters_no_transport_raises_one_toast() {
        for before in [LINKED, LOST, DIALLING, Some(SessionState::LinkDisconnected)] {
            let mut heard = Heard::new();
            assert_eq!(heard.of(&[through(1, before, None)]), NONE, "{before:?}");
            assert_eq!(heard.of(&[through(1, LACKING, NOT_LOADED)]), NEEDS);
        }
        let mut heard = Heard::new();
        assert_eq!(heard.of(&[through(1, LACKING, NOT_LOADED)]), NEEDS);
        for state in [LACKING, DIALLING, Some(SessionState::LinkDisconnected)] {
            heard.moved(PAUSE);
            assert_eq!(heard.of(&[through(1, state, None)]), NONE, "{state:?}");
            assert_eq!(heard.of(&[through(1, LACKING, NOT_LOADED)]), NONE);
        }
        heard.moved(PAUSE);
        assert_eq!(heard.of(&[through(1, LINKED, Some(Condition::Up))]), NONE);
        assert_eq!(heard.of(&[through(1, LACKING, NOT_LOADED)]), NEEDS, "again");
    }

    /// #2407: a plugin that is looked at again every minute, and is still
    /// not loaded, raises no second toast.
    #[test]
    fn a_plugin_looked_at_every_minute_is_told_once() {
        let mut heard = Heard::new();
        assert_eq!(heard.of(&[dialable(1, LOST, NOT_LOADED)]), UNLOADED);
        for _ in 0..20 {
            heard.moved(Duration::from_secs(60));
            for state in [None, Some(Condition::Starting), NOT_LOADED] {
                assert_eq!(heard.of(&[dialable(1, LOST, state)]), NONE);
            }
        }
        // It failed in another way, and then was up between.
        assert_eq!(
            heard.of(&[dialable(1, LOST, Some(Condition::Failed))]),
            FAILED
        );
        assert_eq!(heard.of(&[dialable(1, LINKED, Some(Condition::Up))]), NONE);
        heard.moved(PAUSE);
        assert_eq!(heard.of(&[dialable(1, LOST, NOT_LOADED)]), UNLOADED);
    }

    /// #2407: one cause raises one toast. A plugin not loaded that leaves a
    /// relay with no transport is told by the relay alone, also when the
    /// relay is yet to be dialled as the plugin is first seen so; and the
    /// relay forgotten, not by the plugin then either.
    #[test]
    fn a_missing_plugin_is_told_by_the_relay_it_leaves_without_a_transport() {
        for before in [DIALLING, LOST] {
            let mut heard = Heard::new();
            assert_eq!(heard.of(&[through(1, before, NOT_LOADED)]), NONE);
            assert_eq!(heard.of(&[through(1, LACKING, NOT_LOADED)]), NEEDS);
            assert_eq!(heard.of(&[through(1, LACKING, NOT_LOADED)]), NONE);
        }
        let mut heard = Heard::new();
        let other = || dialable(2, LOST, NOT_LOADED);
        assert_eq!(heard.of(&[other(), through(1, LACKING, NOT_LOADED)]), NEEDS);
        assert_eq!(heard.of(&[other()]), NONE);
        // A relay that is not to be dialled is left without nothing.
        for state in [
            LINKED,
            Some(SessionState::LinkDisconnected),
            Some(SessionState::PairAgain),
        ] {
            let relays = [through(1, state, NOT_LOADED), other()];
            assert_eq!(Heard::new().of(&relays), UNLOADED, "{state:?}");
        }
    }

    /// #2407: a plugin that two relays name is told once, each relay it
    /// leaves without a transport by itself.
    #[test]
    fn two_relays_of_a_plugin_raise_its_toast_once() {
        let mut heard = Heard::new();
        let both = [1, 2].map(|byte| asking(through(byte, LOST, Some(Condition::Failed))));
        assert_eq!(heard.of(&both), [ASKS, FAILED].concat());
        assert_eq!(heard.of(&both), NONE);
        let both = [1, 2].map(|byte| through(byte, LACKING, NOT_LOADED));
        assert_eq!(
            heard.of(&both),
            ["[yak] No transport", "[oak] No transport"]
        );
    }

    /// #2407: a plugin that asks, takes that back and asks again without
    /// end, and that fails and is up again as often, raises one toast of
    /// each kind in five minutes. What it does within them is not lost: it
    /// is told once they are over, if it still needs the user then.
    #[test]
    fn a_plugin_cannot_raise_toast_after_toast() {
        let mut heard = Heard::new();
        let up = || dialable(1, LOST, Some(Condition::Up));
        let trouble = || asking(dialable(1, LOST, Some(Condition::Failed)));
        let second = Duration::from_secs(1);
        let mut raised = Vec::new();
        for _ in 0..PAUSE.as_secs() {
            for relay in [trouble(), up(), trouble()] {
                raised.extend(heard.of(&[relay]));
            }
            assert_eq!(heard.of(&[up()]), NONE);
            heard.moved(second);
        }
        assert_eq!(raised, [ASKS, FAILED].concat());

        assert_eq!(heard.of(&[trouble()]), [ASKS, FAILED].concat());
        assert_eq!(heard.of(&[up()]), NONE);
        heard.moved(PAUSE - second);
        assert_eq!(heard.of(&[trouble()]), NONE, "too soon");
        heard.moved(second);
        assert_eq!(
            heard.of(&[trouble()]),
            [ASKS, FAILED].concat(),
            "told later"
        );
        assert_eq!(heard.of(&[up()]), NONE);
        assert_eq!(heard.of(&[trouble()]), NONE);
        assert_eq!(heard.of(&[up()]), NONE);
        heard.moved(PAUSE);
        assert_eq!(heard.of(&[up()]), NONE, "it needs nobody any more");
    }

    /// #2407: a relay that comes and goes is told as seldom.
    #[test]
    fn a_relay_that_keeps_losing_its_transport_is_told_once_in_five_minutes() {
        let mut heard = Heard::new();
        let mut raised = Vec::new();
        for _ in 0..100 {
            raised.extend(heard.of(&[through(1, LACKING, NOT_LOADED)]));
            raised.extend(heard.of(&[through(1, LOST, Some(Condition::Up))]));
        }
        assert_eq!(raised, NEEDS);
        assert_eq!(heard.of(&[through(1, LACKING, NOT_LOADED)]), NONE);
        heard.moved(PAUSE);
        assert_eq!(heard.of(&[through(1, LACKING, NOT_LOADED)]), NEEDS);
    }

    /// What was told of a relay, or of a plugin no relay names any more,
    /// goes with it.
    #[test]
    fn what_was_told_goes_with_its_relay_and_its_plugin() {
        let mut heard = Heard::new();
        let relays = [asking(through(1, LACKING, NOT_LOADED))];
        assert_eq!(heard.of(&relays), [NEEDS, ASKS].concat());
        assert_eq!(heard.of(&[relay(1, "yak", DIALLED)]), NONE);
        assert_eq!((heard.0.relays.len(), heard.0.plugins.len()), (1, 0));
        assert_eq!(heard.of(&[]), NONE);
        assert_eq!(heard.0.relays.len(), 0);
        assert_eq!(heard.of(&relays), [NEEDS, ASKS].concat());
    }
}
