//! One pass over a relay's candidates (#2398; resolution #901): the
//! addresses it may be reached at, each connected to and linked with in
//! turn, with a connect bound and a handshake deadline of its own.
//!
//! A relay whose record names a transport plugin has its candidates from
//! that plugin, asked afresh at every pass (#2399): nothing a plugin said
//! is kept from one pass to the next, and nothing of it is stored. The
//! plugin's words are only places to dial: what answers there still has
//! to complete the handshake with the key pinned for the relay.
use super::*;
use crate::redial::Outcome;
use climon2_core::monitor_status::Through;
use climon2_plugin_host::HostPort;
use std::sync::mpsc::{Receiver, RecvTimeoutError};

/// One address a pass tries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    address: String,
    /// How a link made there is reached, for a relay whose record names a
    /// plugin.
    reached: Option<Reached>,
}

/// The addresses a pass tries for a relay stored at `stored` whose plugin
/// `contributed` these candidates: those alone, in the plugin's order.
/// When it contributed none, the stored address, if it is a host and a
/// port to dial as it is; an address only a plugin can use is never
/// dialled (#901, items 1 to 3).
pub(crate) fn dialled(stored: &str, contributed: &[HostPort]) -> Vec<(String, Through)> {
    if contributed.is_empty() {
        let dialable = HostPort::typed(stored).map(|_| (stored.to_owned(), Through::Stored));
        return dialable.into_iter().collect();
    }
    let given = contributed.iter().map(HostPort::to_string);
    given
        .map(|address| (address.clone(), Through::Candidate(address)))
        .collect()
}

/// The candidates a plugin answered with on `answer`, waited for one
/// tick: none when the monitor's plugins are gone, and nothing while the
/// answer is still to come.
fn answered(answer: &Receiver<Vec<HostPort>>) -> Option<Vec<HostPort>> {
    match answer.recv_timeout(TICK) {
        Ok(candidates) => Some(candidates),
        Err(RecvTimeoutError::Disconnected) => Some(Vec::new()),
        Err(RecvTimeoutError::Timeout) => None,
    }
}

impl Linking {
    /// The addresses this pass over `relay` tries, in order: the stored
    /// one alone, or for a relay whose record names a transport plugin
    /// what [`dialled`] makes of that plugin's answer. Nothing once the
    /// monitor stops or the store withdraws the relay while the plugin is
    /// waited for.
    pub(super) fn candidates(&self, relay: &Relay) -> Option<Vec<Candidate>> {
        let Some(plugin) = &relay.transport else {
            self.release();
            let address = relay.address.clone();
            let reached = None;
            return Some(vec![Candidate { address, reached }]);
        };
        let ready = self.held_by(plugin);
        let contributed = self.resolved(relay, plugin, &ready)?;
        let dialled = dialled(&relay.address, &contributed).into_iter();
        let candidate = |(address, through)| {
            let plugin = plugin.clone();
            let reached = Some(Reached { plugin, through });
            Candidate { address, reached }
        };
        Some(dialled.map(candidate).collect())
    }

    /// What `plugin` answers when asked where `relay` can be dialled, with
    /// its stored address and its user's name for it and nothing else:
    /// no candidates when it contributes nothing or the monitor's plugins
    /// are gone. The host's plugin code bounds the wait. A wait the
    /// monitor's stop or the store ends, as [`Linking::abandon`] says, is
    /// left where it stands, with nothing given, and an answer that comes
    /// later is never used. The relay still uses the plugin then: the next
    /// turn, which reads the record again, asks again or releases the path
    /// (#2401).
    fn resolved(&self, relay: &Relay, plugin: &PluginName, ready: &Ready) -> Option<Vec<HostPort>> {
        let (address, label) = (&relay.address, &relay.name);
        let transports = &self.transports;
        // One said before this question asked for no more than it does. One
        // said from now on tells of something newer, and is kept for the
        // wait after this pass (#2400).
        ready.take();
        let answer = transports.resolve(plugin, self.number, address, label, ready);
        loop {
            if let Some(candidates) = answered(&answer) {
                return Some(candidates);
            }
            if self.abandon(relay) {
                return None;
            }
        }
    }

    /// `plugin` holds the relay's path from now, and says `ready` where
    /// this gives: one another plugin held is released first.
    pub(super) fn held_by(&self, plugin: &PluginName) -> Ready {
        let held = |path: &Path| path.plugin == *plugin;
        if !self.path.borrow().as_ref().is_some_and(held) {
            self.release();
        }
        let begun = || Path {
            plugin: plugin.clone(),
            ready: Ready::default(),
        };
        let mut path = self.path.borrow_mut();
        path.get_or_insert_with(begun).ready.clone()
    }

    /// The relay's path is no longer needed: the plugin that holds one is
    /// told, once.
    pub(super) fn release(&self) {
        if let Some(path) = self.path.take() {
            self.transports.release(&path.plugin, self.number);
        }
    }

    /// One pass over `candidates`, addresses of `relay`: how it ended, and
    /// how long it was linked; nothing when the store withdrew it (#762).
    /// A pass that reaches nothing is a lost link.
    pub(super) fn pass(&self, relay: &Relay, candidates: Vec<Candidate>) -> Outcome {
        redial::pass(candidates, |candidate| self.dial(relay, candidate))
    }

    /// One dial of `relay` at `candidate`, one of the pass under
    /// way. One that does not connect moves the pass on.
    fn dial(&self, relay: &Relay, candidate: Candidate) -> Tried {
        let Candidate { address, reached } = candidate;
        self.reached.replace(reached);
        self.dials.set(self.dials.get() + 1);
        match self.connected(relay, address) {
            Ok(Some(Ok(stream))) => self.link(relay, stream),
            Ok(Some(Err(error))) | Err(error) => {
                self.dial_failed(relay, &error.to_string());
                Tried::Continue(None)
            }
            Ok(None) => Tried::Break(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{linking, waiting};
    use super::*;
    use crate::{
        down::Behind, give_up::wait_for, monitor::Clock, remote::tests::Still, transports::Asking,
    };
    use std::{
        sync::{Mutex, mpsc},
        time::SystemTime,
    };

    const SECOND: Duration = Duration::from_secs(1);

    /// The candidates `named` of a relay whose record names no plugin.
    fn addresses<const N: usize>(named: [&str; N]) -> Vec<Candidate> {
        named.map(|address| candidate(address, None)).to_vec()
    }

    fn candidate(address: &str, reached: Option<Reached>) -> Candidate {
        Candidate {
            address: address.to_owned(),
            reached,
        }
    }

    /// `address` as a pass tries it for a relay whose plugin is `plugin`.
    fn asked_of(plugin: &str, address: &str, through: Through) -> Vec<Candidate> {
        let plugin = PluginName::parse(plugin).unwrap();
        vec![candidate(address, Some(Reached { plugin, through }))]
    }

    fn given(address: &str) -> Through {
        Through::Candidate(address.to_owned())
    }

    /// What each dial does, by its address.
    fn connecting(
        dial: impl Fn(&str) -> io::Result<LinkStream> + Send + Sync + 'static,
    ) -> Connect {
        Arc::new(move |address: &str, bound: Duration| {
            assert_eq!(bound, CONNECT_WAIT, "{address}");
            dial(address)
        })
    }

    /// A relay whose record names no transport has one candidate, its
    /// stored address as it is, and no plugin is asked.
    #[test]
    fn a_relay_with_no_transport_has_its_stored_address_as_its_one_candidate() {
        let (linking, _heard, _directory) = linking();
        let found = linking.candidates(&waiting(false, false));
        assert_eq!(found, Some(addresses(["127.0.0.1:9"])));
        assert!(linking.path.borrow().is_none());
    }

    /// What `asked` was told since last asked, once `count` requests have
    /// come.
    fn requests(asked: &mpsc::Receiver<String>, count: usize) -> Vec<String> {
        let next = |_| crate::give_up::received("a request to the plugins", asked);
        (0..count).map(next).collect()
    }

    /// The record of `waiting(false, false)` reached through `transport`.
    fn through(transport: &str) -> Relay {
        Relay {
            transport: PluginName::parse(transport),
            ..waiting(false, false)
        }
    }

    /// #2399 (spec #2370, Link role): the plugin a relay's record names is
    /// asked by the thread's own number, with the stored address and the
    /// user's name for the relay, and holds the relay's path from then.
    /// A record that names another plugin, or none, releases it, once.
    #[test]
    fn a_relays_path_is_held_by_the_plugin_its_record_names() {
        let (mut linking, _heard, _directory) = linking();
        let offered = || HostPort::typed("100.64.0.7:7420").into_iter().collect();
        let (asking, asked) = Asking::answering(move |_| Some(offered()));
        linking.transports = asking;
        let found = linking.candidates(&through("foo"));
        let dialled = asked_of("foo", "100.64.0.7:7420", given("100.64.0.7:7420"));
        assert_eq!(found, Some(dialled));
        linking.candidates(&through("foo"));
        let resolve = "resolve foo 7 127.0.0.1:9 buildbox";
        assert_eq!(requests(&asked, 2), [resolve, resolve]);

        linking.candidates(&through("bar"));
        let moved = ["release foo 7", "resolve bar 7 127.0.0.1:9 buildbox"];
        assert_eq!(requests(&asked, 2), moved);

        let unnamed = linking.candidates(&waiting(false, false));
        assert_eq!(unnamed, Some(addresses(["127.0.0.1:9"])));
        linking.release();
        linking.candidates(&through("foo"));
        assert_eq!(requests(&asked, 2), ["release bar 7", resolve]);
    }

    /// #2400: a `ready` said before a pass asks its question is used up by
    /// it; one said after skips the wait that follows the pass.
    #[test]
    fn ready_counts_from_the_question_of_the_pass_before_its_wait() {
        for after in [false, true] {
            let (mut linking, _heard, _directory) = linking();
            linking.transports = Asking::answering(|_| Some(Vec::new())).0;
            let relay = through("foo");
            linking.snapshots.publish(vec![relay.clone()]);
            let ready = linking.held_by(relay.transport.as_ref().unwrap());
            if !after {
                ready.say();
            }
            linking.candidates(&relay);
            if after {
                ready.say();
            }
            let next = Some(linking.clock.now() + SECOND);
            linking.waits(redial::LOST, next);
            assert_eq!(linking.rested(next, &relay), after);
        }
    }

    /// #2399: a monitor whose plugins are gone goes on as if nothing were
    /// contributed.
    #[test]
    fn plugins_that_are_gone_contribute_nothing() {
        let (linking, _heard, _directory) = linking();
        let found = linking.candidates(&through("foo"));
        let stored = asked_of("foo", "127.0.0.1:9", Through::Stored);
        assert_eq!(found, Some(stored));
    }

    /// #2399: the wait for a plugin's answer is left once the monitor
    /// stops or the store withdraws the relay, as a dial under way is:
    /// the pass ends there with nothing. #2401: the path stays held until
    /// the next turn reads what the record says now, so that an edited
    /// address does not stop a plugin the relay goes on using.
    #[test]
    fn a_wait_for_a_plugin_is_left_when_the_monitor_stops_or_the_store_withdraws_the_relay() {
        for stops in [false, true] {
            let (mut linking, _heard, _directory) = linking();
            let (asking, asked) = Asking::answering(|_| None);
            linking.transports = asking;
            let relay = through("foo");
            linking.snapshots.publish(vec![relay.clone()]);
            let (snapshots, stopping) = (
                Arc::clone(&linking.snapshots),
                Arc::clone(&linking.stopping),
            );
            let found = thread::scope(|scope| {
                let waiting = scope.spawn(move || linking.candidates(&relay));
                let resolve = "resolve foo 7 127.0.0.1:9 buildbox";
                assert_eq!(requests(&asked, 1), [resolve]);
                assert!(!waiting.is_finished(), "it did not wait for the plugin");
                if stops {
                    stopping.store(true, Ordering::Relaxed);
                } else {
                    snapshots.publish(vec![through("bar")]);
                }
                waiting.join().unwrap()
            });
            assert_eq!(found, None);
            let released: Vec<_> = asked.iter().collect();
            assert_eq!(released, [""; 0]);
        }
    }

    /// TLK-02 (#901, items 1 to 3; #2404): a plugin's candidates are dialled
    /// alone, in its order; with none contributed the stored address is,
    /// when it is a host and a port; an address only a plugin can use is
    /// never dialled.
    #[test]
    fn tlk_02_candidates_alone_or_a_dialable_stored_address_or_nothing() {
        let candidate = |host: &str, port: u16| {
            HostPort::typed(&format!("{host}:{port}")).expect("a host and a port")
        };
        let offered = [candidate("100.64.0.7", 7420), candidate("[::1]", 7)];
        let found = dialled("relay.example:7222", &offered);
        let first = || ("100.64.0.7:7420".to_owned(), given("100.64.0.7:7420"));
        assert_eq!(found, [first(), ("[::1]:7".to_owned(), given("[::1]:7"))]);
        assert_eq!(dialled("tunnel-7f3a.euw", &offered[..1]), [first()]);
        let stored = ("relay.example:7222".to_owned(), Through::Stored);
        assert_eq!(dialled("relay.example:7222", &[]), [stored]);
        for only_a_plugins in ["tunnel-7f3a.euw", "me@buildbox:7222", ""] {
            assert_eq!(dialled(only_a_plugins, &[]), [], "{only_a_plugins}");
        }
    }

    /// #901, items 4 and 10: candidates are tried in order, each only once
    /// the one before it has ended, and a pass in which all of them fail
    /// takes one delay of the backoff.
    #[test]
    fn a_pass_dials_in_order_never_two_at_once_and_counts_once_on_the_backoff() {
        let (mut linking, _heard, _directory) = linking();
        let relay = waiting(false, false);
        linking.snapshots.publish(vec![relay.clone()]);
        let steps = Arc::new(Mutex::new(Vec::new()));
        let taken = Arc::clone(&steps);
        linking.connect = connecting(move |address| {
            let step = |what: &str| taken.lock().unwrap().push(format!("{what} {address}"));
            step("began");
            thread::yield_now();
            step("ended");
            Err(io::Error::other("refused"))
        });
        let start = linking.clock.now();
        for wait in [1, 2, 4] {
            let outcome = linking.pass(&relay, addresses(["a", "b", "c"]));
            let (ending, up) = outcome.expect("nothing withdrew it");
            assert_eq!((ending, up), (redial::LOST, Duration::ZERO));
            assert_eq!(linking.next(ending, up), Some(start + wait * SECOND));
            let in_order = [
                "began a", "ended a", "began b", "ended b", "began c", "ended c",
            ];
            assert_eq!(std::mem::take(&mut *steps.lock().unwrap()), in_order);
        }
        assert_eq!(linking.dials.get(), 9, "each candidate is a dial");
    }

    /// A clock the test moves, which says at what time a wait was looked
    /// at and kept.
    struct Kept {
        still: Arc<Still>,
        looks: Mutex<mpsc::Sender<Instant>>,
    }

    impl Clock for Kept {
        fn now(&self) -> Instant {
            self.still.now()
        }

        fn wall(&self) -> SystemTime {
            self.still.wall()
        }

        fn kept(&self, _: &'static str, now: Instant) {
            let _ = self.looks.lock().unwrap().send(now);
        }
    }

    /// #901, item 6: each candidate has 10 seconds of its own to connect.
    /// The first is given up once they have passed; the second is still
    /// waited for 9 seconds later.
    #[test]
    fn each_candidate_has_its_own_connect_bound() {
        let (mut linking, _heard, _directory) = linking();
        let relay = waiting(false, false);
        linking.snapshots.publish(vec![relay.clone()]);
        let still = Still::new();
        let (looks, looked) = mpsc::channel();
        linking.clock = Arc::new(Kept {
            still: Arc::clone(&still),
            looks: Mutex::new(looks),
        });
        let late = still.now() + 19 * SECOND;
        let looked = Mutex::new(looked);
        let (let_go, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        linking.connect = connecting(move |address| {
            if address == "silent" {
                still.advance(CONNECT_WAIT);
                let _ = held.lock().unwrap().recv();
            } else {
                still.advance(9 * SECOND);
                let looked = looked.lock().unwrap();
                while looked.recv().is_ok_and(|at| at < late) {}
            }
            Err(io::Error::other("refused"))
        });
        let (dispatch, log) = crate::tests::shared_log();
        let outcome = tracing::dispatcher::with_default(&dispatch, || {
            linking.pass(&relay, addresses(["silent", "slow"]))
        });
        drop(let_go);
        assert_eq!(outcome, Some((redial::LOST, Duration::ZERO)));
        let log = log();
        let failed: Vec<_> = log
            .lines()
            .filter(|line| line.contains("relay dial failed"))
            .collect();
        assert_eq!(failed.len(), 2, "{log}");
        assert!(failed[0].contains(NOT_CONNECTED), "{log}");
        assert!(failed[1].contains("refused"), "{log}");
    }

    /// The opening reply of a relay that supports link revision 2 alone.
    const NO_SHARED_REVISION: [u8; 20] =
        [2, 0, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    /// #901, items 6 and 12, and #2399: a candidate that connects and
    /// then says nothing fails at its own deadline, and the pass moves on;
    /// the next has the whole of its own. Its reply, that it shares no
    /// link revision, comes before the handshake and proves nothing, so
    /// the candidate after it is dialled too; when that one fails, the
    /// reply is how the pass ended, at the slow pace.
    #[test]
    fn a_silent_candidate_moves_the_pass_on_and_an_unproven_reply_ends_only_a_pass_that_fails() {
        let (mut linking, _heard, _directory) = linking();
        let relay = waiting(false, false);
        linking.snapshots.publish(vec![relay.clone()]);
        let still = Still::new();
        linking.clock = Arc::clone(&still) as super::super::super::LinkClock;
        linking.greeting = Greeting::starting(16_384);
        let listen = || link_socket::listen("127.0.0.1:0".parse().unwrap()).unwrap();
        let listeners = [listen(), listen()];
        let at = |index: usize| listeners[index].local_address().unwrap().to_string();
        let candidates = addresses([&at(0), &at(1), "no port"]);
        let outcome = thread::scope(|scope| {
            let pass = scope.spawn(move || {
                let outcome = linking.pass(&relay, candidates);
                (outcome, linking.dials.get())
            });
            let mut streams = Vec::new();
            for (listener, passes) in listeners.iter().zip([10, 9]) {
                let accepted = || {
                    assert!(!pass.is_finished(), "the pass ended early");
                    listener.accept(Duration::ZERO).ok()
                };
                let mut stream = wait_for("a connection", accepted);
                let (mut request, mut read) = ([0; 26], 0);
                wait_for("an opening request", || {
                    assert!(!pass.is_finished(), "the pass ended early");
                    read += stream.read(&mut request[read..], Duration::ZERO).ok()?;
                    (read == request.len()).then_some(())
                });
                still.advance(passes * SECOND);
                streams.push(stream);
            }
            streams[1].write_all(&NO_SHARED_REVISION).unwrap();
            pass.join().unwrap()
        });
        let answered = (redial::incompatible(Behind::Monitor), Duration::ZERO);
        assert_eq!(outcome, (Some(answered), 3));
    }

    /// #762: a pass whose relay the store withdraws, or whose monitor
    /// stops, during one candidate ends there with nothing.
    #[test]
    fn a_withdrawn_or_stopped_pass_dials_no_further_candidate() {
        for stops in [false, true] {
            let (mut linking, _heard, _directory) = linking();
            let relay = waiting(false, false);
            linking.snapshots.publish(vec![relay.clone()]);
            let (let_go, held) = mpsc::channel::<()>();
            let held = Mutex::new(held);
            let snapshots = Arc::clone(&linking.snapshots);
            let stopping = Arc::clone(&linking.stopping);
            linking.connect = connecting(move |_| {
                if stops {
                    stopping.store(true, Ordering::Relaxed);
                } else {
                    snapshots.publish(vec![waiting(true, false)]);
                }
                let _ = held.lock().unwrap().recv();
                Err(io::Error::other("let go"))
            });
            assert_eq!(linking.pass(&relay, addresses(["a", "b"])), None);
            assert_eq!(linking.dials.get(), 1);
            drop(let_go);
        }
    }
}
