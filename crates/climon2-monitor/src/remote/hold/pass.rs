//! One pass over a relay's candidates (#2398; resolution #901): the
//! addresses it may be reached at, each connected to and linked with in
//! turn, with a connect bound and a handshake deadline of its own.
use super::*;
use crate::redial::Outcome;

/// The addresses a pass over `relay` tries, in order: today the stored one
/// alone.
pub(super) fn candidates(relay: &Relay) -> Vec<String> {
    vec![relay.address.clone()]
}

impl Linking {
    /// One pass over `candidates`, addresses of `relay`: how it ended, and
    /// how long it was linked; nothing when the store withdrew it (#762).
    /// A pass that reaches nothing is a lost link.
    pub(super) fn pass(&self, relay: &Relay, candidates: Vec<String>) -> Outcome {
        redial::pass(candidates, |address| self.dial(relay, address))
    }

    /// One dial of `relay` at `address`, a candidate of the pass under
    /// way. One that does not connect moves the pass on.
    fn dial(&self, relay: &Relay, address: String) -> Tried {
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
    use crate::{down::Behind, give_up::wait_for, monitor::Clock, remote::tests::Still};
    use std::{
        sync::{Mutex, mpsc},
        time::SystemTime,
    };

    const SECOND: Duration = Duration::from_secs(1);

    fn addresses<const N: usize>(named: [&str; N]) -> Vec<String> {
        named.map(str::to_owned).to_vec()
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

    /// Today's list is the stored address, and nothing else.
    #[test]
    fn a_relays_one_candidate_is_its_stored_address() {
        assert_eq!(candidates(&waiting(false, false)), ["127.0.0.1:9"]);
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
        let candidates = vec![at(0), at(1), "no port".to_owned()];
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
