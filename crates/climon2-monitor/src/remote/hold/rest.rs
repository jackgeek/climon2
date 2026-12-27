//! How a relay's link thread waits: for its record to change, for the
//! moment to dial again, or for a reconnect, and what it tells the
//! monitor of each wait (#776, #789, #817). A relay's transport plugin may
//! end one of these waits, and only as [`Skips`] allows (#2400).
use super::*;

impl Linking {
    /// The relay's record says it waits for a reconnect or a new
    /// pairing: the monitor hears that it is not dialled, once for each
    /// wait, however its record came to say so (#789). A test's clock
    /// hears of every such turn, at the reading the thread takes then, so
    /// that a scenario knows the thread looked at its record at a time
    /// past any backoff and still did not dial (#1797).
    pub(super) fn waiting_for(&self) {
        self.clock.kept("record wait", self.clock.now());
        if self.told.replace(Some(Told::NotDialling)) == Some(Told::NotDialling) {
            return;
        }
        self.tell(Heard::Reported(self.relay, Report::NotDialling));
    }

    /// The relay is dialled: when its link waited for a reconnect or a
    /// new pairing, or a Reconnect ended its wait, the monitor hears
    /// that it dials now. Its link's thread is the one witness of every
    /// such dial: the store's watcher misses a disconnect and a
    /// reconnect that are both stored between two of its looks (#733).
    /// A wait begins when the thread first reads it, at a turn or when it
    /// withdraws a dial or a link, so a reconnect stored before the next
    /// turn still ends a wait that was told (#817).
    pub(super) fn leaves_wait(&self) {
        if self.told.take().is_some() | self.woke.take() {
            self.tell(Heard::Reported(self.relay, Report::Dialling));
        }
    }

    /// A reconnect stored while a dial or a link was under way asks for
    /// nothing: only one stored while the relay waits dials at once
    /// (#776, item 3). The counter is taken as the snapshot has it.
    pub(super) fn used_up(&self) {
        if let Some(current) = self.current() {
            self.reconnects.set(current.reconnects);
        }
    }

    /// The wait after `ending`, for a pass at `next` if there is to be
    /// one, begins. A `ready` its plugin said since the pass before it asked
    /// its question still counts (#2400).
    pub(super) fn waits(&self, ending: Ending, next: Option<Instant>) {
        self.skips.borrow_mut().waits(ending, next);
    }

    /// Waits until `next` on the links' clock, if ever, or until the
    /// relay is to be dialled at once: a reconnect, an edit of its address,
    /// its record gone from the snapshot, or its plugin's `ready`. A
    /// stopping monitor, or the roster telling the thread to end, ends the
    /// wait.
    pub(super) fn rest(&self, next: Option<Instant>, relay: &Relay) {
        while !self.rested(next, relay) {
            let due = || next.is_some_and(|next| self.due(next));
            let looks = || self.over() || self.said_ready(Ready::said) || due();
            self.snapshots.after(self.seen.get(), looks);
        }
    }

    /// Whether the wait for `next` is over: the monitor stops, the
    /// thread is told to end, the relay's plugin skipped the wait, the
    /// moment has come, a reconnect was stored, or the snapshot's record
    /// changed.
    pub(super) fn rested(&self, next: Option<Instant>, relay: &Relay) -> bool {
        let skipped = self.skipped(relay);
        let due = next.is_some_and(|next| self.due(next));
        self.over() || skipped || due || self.woken() || self.changed(relay)
    }

    /// Whether the plugin that holds the relay's path said `ready` and
    /// that ends the wait under way, as [`Skips`] says. The monitor then
    /// hears that the relay is dialled, as it does of a reconnect. A
    /// `ready` that ends nothing is used up all the same.
    fn skipped(&self, relay: &Relay) -> bool {
        let said = self.said_ready(Ready::take);
        let skipped = said && self.skips.borrow_mut().ready(self.clock.now());
        if skipped {
            self.woke.set(true);
            tracing::info!(
                relay = relay.name,
                "relay dialled early: its transport plugin is ready"
            );
        }
        skipped
    }

    /// What `asked` gives of the `ready` of the plugin that holds the
    /// relay's path: nothing was said when none holds one.
    pub(super) fn said_ready(&self, asked: impl Fn(&Ready) -> bool) -> bool {
        self.path
            .borrow()
            .as_ref()
            .is_some_and(|path| asked(&path.ready))
    }

    /// Whether the moment `next` has come on the links' clock.
    pub(super) fn due(&self, next: Instant) -> bool {
        let now = self.clock.now();
        let due = now >= next;
        if !due {
            self.clock.kept("redial wait", now);
        }
        due
    }

    /// Whether a reconnect asked for a dial at once: the snapshot's
    /// reconnects counter is not the one last taken, which it takes; a
    /// record gone from the snapshot asks nothing. A
    /// reconnect raised it, or a new pairing started it afresh, which
    /// dials at once anyway (#776, items 3 and 4). The monitor then hears
    /// that it dials.
    pub(super) fn woken(&self) -> bool {
        let taken = self.reconnects.get();
        let seen = self.current().map_or(taken, |current| current.reconnects);
        let woken = self.reconnects.replace(seen) != seen;
        self.woke.set(self.woke.get() | woken);
        self.asked.set(self.asked.get() | woken);
        woken
    }

    /// Whether the snapshot no longer holds `relay` as it was dialled:
    /// its address was edited, it is disconnected or forgotten, the
    /// relay forgot the home (M5), or the home paired with it again
    /// (M3). Each ends the wait at once.
    pub(super) fn changed(&self, relay: &Relay) -> bool {
        self.withdrawn(relay).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use crate::{monitor::Clock, remote::tests::Still};
    use std::{
        sync::{Mutex, mpsc},
        time::SystemTime,
    };

    /// Owner decision on #512, #789: a relay whose record waits for it
    /// to change is told to the monitor as not dialling once for each
    /// wait, whatever it waits for; one that leaves its wait is told as
    /// dialling, and its next wait is told again.
    #[test]
    fn a_waiting_relay_is_told_once_for_each_wait() {
        let (linking, heard, _directory) = linking();
        let relay = PublicKey::from_bytes([3; 32]);
        let waits = || {
            linking.waiting_for();
            told(&heard)
        };
        assert_eq!(waits(), [Heard::Reported(relay, Report::NotDialling)]);
        assert_eq!(waits(), []);
        linking.leaves_wait();
        assert_eq!(told(&heard), [Heard::Reported(relay, Report::Dialling)]);
        linking.leaves_wait();
        assert_eq!(told(&heard), [], "told once");
        assert_eq!(waits(), [Heard::Reported(relay, Report::NotDialling)]);
    }

    /// LOSS-08 (#477, item 11; #789; #776, item 3): a reconnect that
    /// ends a wait to dial again, read as a raised counter in the
    /// snapshot, is told to the monitor as dialling, once; a wait that
    /// ends for any other reason tells nothing.
    #[test]
    fn a_reconnect_that_ends_a_wait_is_told_as_dialling() {
        let (linking, heard, _directory) = linking();
        let dialled = waiting(false, false);
        linking.snapshots.publish(vec![dialled.clone()]);
        let past = linking.clock.now();
        assert!(linking.rested(Some(past), &dialled));
        linking.leaves_wait();
        assert_eq!(told(&heard), []);
        linking.snapshots.publish(vec![reconnected(1)]);
        assert!(linking.rested(None, &dialled));
        linking.leaves_wait();
        assert_eq!(
            told(&heard),
            [Heard::Reported(linking.relay, Report::Dialling)]
        );
        linking.leaves_wait();
        assert_eq!(told(&heard), []);
    }

    /// A relay never to be dialled again rests until its record changes,
    /// a reconnect raises its counter, or the thread is told to end; a
    /// wait with a moment ends when it comes. Each new value of the
    /// counter ends one wait (#776, item 3): a raised one, and one a new
    /// pairing started afresh.
    #[test]
    fn a_relay_never_dialled_again_rests_until_something_asks_for_a_dial() {
        let (linking, _heard, _directory) = linking();
        let dialled = waiting(false, false);
        linking.snapshots.publish(vec![dialled.clone()]);
        assert!(!linking.rested(None, &dialled));
        let past = linking.clock.now();
        assert!(linking.rested(Some(past), &dialled));
        assert!(!linking.rested(Some(past + Duration::from_secs(1)), &dialled));
        linking.snapshots.publish(vec![reconnected(2)]);
        assert!(linking.rested(None, &dialled));
        assert!(!linking.rested(None, &dialled), "the reconnect was used up");
        linking.snapshots.publish(vec![reconnected(1)]);
        assert!(linking.rested(None, &dialled));
        assert!(!linking.rested(None, &dialled));
        let moved = Relay {
            address: "127.0.0.1:10".to_owned(),
            ..dialled.clone()
        };
        linking.snapshots.publish(vec![moved]);
        assert!(linking.rested(None, &dialled));
        linking.snapshots.publish(vec![dialled.clone()]);
        linking.ending.store(true, Ordering::Relaxed);
        assert!(linking.rested(None, &dialled));
        linking.ending.store(false, Ordering::Relaxed);
        linking.stopping.store(true, Ordering::Relaxed);
        assert!(linking.rested(None, &dialled));
    }

    /// A clock that stands still and tells of each wait looked at and kept.
    struct Kept(Arc<Still>, Mutex<mpsc::Sender<()>>);

    impl Clock for Kept {
        fn now(&self) -> Instant {
            self.0.now()
        }

        fn wall(&self) -> SystemTime {
            self.0.wall()
        }

        fn kept(&self, _: &'static str, _: Instant) {
            let _ = self.1.lock().unwrap().send(());
        }
    }

    /// #2400: a relay that rests looks for its plugin's `ready`, and for
    /// being told to end, by itself: each ends the wait though the store's
    /// watcher publishes nothing after it, and the clock stands still.
    #[test]
    fn a_wait_ends_for_ready_or_the_roster_with_no_new_look_at_the_store() {
        for ready in [true, false] {
            let (mut linking, _heard, _directory) = linking();
            let (keeps, kept) = mpsc::channel();
            linking.clock = Arc::new(Kept(Still::new(), Mutex::new(keeps)));
            let dialled = waiting(false, false);
            linking.snapshots.publish(vec![dialled.clone()]);
            let said = linking.held_by(&PluginName::parse("foo").unwrap());
            let next = Some(linking.clock.now() + Duration::from_secs(1));
            linking.waits(redial::LOST, next);
            let ending = Arc::clone(&linking.ending);
            let resting = thread::spawn(move || linking.rest(next, &dialled));
            // Once as the rest begins, and then within its wait.
            for _ in 0..2 {
                crate::give_up::received("the wait looked at", &kept);
            }
            if ready {
                said.say();
            } else {
                ending.store(true, Ordering::Relaxed);
            }
            crate::give_up::wait_for("the wait to end", || resting.is_finished().then_some(()));
            resting.join().unwrap();
        }
    }
}
