//! #2400 (TLK-05, TLK-06 and HOST-04, Host): the redial rules stay
//! the monitor's. A pass counts once on its relay's backoff however many
//! candidates failed, and a plugin's `ready` skips a wait only as those
//! rules allow. The plugins are the stand-ins in memory and the clock the
//! test's, as in the rest of this program.
use super::*;
use climon2_monitor::Clock as _;
use std::{io::Write, net::TcpListener, time::Instant};

/// The wait for a plugin's next turn, as the links' clock hears it kept.
const PLUGIN: &str = "plugin wait";
/// The wait to dial a relay again, as the links' clock hears it kept.
const REDIAL: &str = "redial wait";
/// How long the link code waits for a peer that says nothing at all: its
/// bound on the opening reply.
const SILENT: Duration = Duration::from_secs(10);

impl Hub {
    /// Steps the monitor until `relay` is to be dialled again at `next`,
    /// its last pass having ended for `why`.
    fn redials(&mut self, relay: &TestRelay, why: &'static str, next: Instant) {
        self.until(relay, LinkState::Redialling { why, next });
    }

    /// Moves the clock on to `then`.
    fn moves_to(&self, then: Instant) {
        let left = then.checked_duration_since(self.clock.now());
        self.clock.advance(left.expect("the clock is not past it"));
    }

    /// Waits until what the plugins said by now was read, and moves the
    /// clock on a millisecond to see that.
    fn reads(&self) {
        self.clock.advance(MILLISECOND);
        self.clock.waits(PLUGIN);
    }

    /// Waits until what the plugins said by now was read and a relay that
    /// waits to be dialled again then waited on, and moves the clock on two
    /// milliseconds to see that.
    fn still_waits(&self) {
        self.reads();
        self.clock.advance(MILLISECOND);
        self.clock.waits(REDIAL);
    }

    /// How many passes asked the plugin `name`.
    fn passes(&self, name: &str) -> usize {
        self.plugins.sent(name, "resolve").len()
    }
}

/// An address that answers every connection with bytes that are not a
/// relay's.
fn garbling() -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.write_all(&[0xa5; 256]);
            // Read to the end: closed with bytes unread, the connection is
            // reset, which may drop what was written.
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        }
    });
    address
}

/// TLK-05 (R10-12): of four candidates one refuses, one sends garbage, one
/// holds another key and one never speaks. Each moves the pass on, in the
/// plugin's order, and each whole pass is one failed dial on the relay's
/// backoff, which goes 1, 2 and 4 seconds however many failed.
#[test]
fn tlk_05_a_pass_whose_every_candidate_fails_counts_once_on_the_backoff() {
    let (relay, wrong, silent) = (TestRelay::new(), TestRelay::new(), TestRelay::new());
    let refusing = climon2_test_net::Refusing::bind();
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    let order = [
        refusing.address(),
        garbling(),
        wrong.address,
        silent.address,
    ];
    plugins.script("foo", &[Says::dial(&order)]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    for (before, wait) in [1, 2, 4].into_iter().enumerate() {
        let served = wrong.serve(own);
        let unanswered = silent.unanswered();
        assert_eq!(served.ended(), Link::Ended(Ended::Failed));
        hub.clock.advance(SILENT);
        unanswered.left();
        hub.lost(&relay, wait * SECOND);
        assert_eq!(hub.passes("foo"), before + 1);
        hub.clock.advance(wait * SECOND);
    }
    hub.leave();
}

/// A hub whose one relay, reached through the plugin `foo`, has nothing to
/// dial: each pass ends as it begins, one failed dial. Its first has.
fn waiting() -> (Hub, TestRelay, Instant) {
    let relay = TestRelay::new();
    let (hub, _own) = contributing(&relay, TRANSPORT_ADDRESS, Nothing::NotReady);
    let mut hub = hub;
    let start = hub.clock.now();
    hub.redials(&relay, "link lost", start + SECOND);
    (hub, relay, start)
}

/// TLK-06 (R14-15): `ready` starts a pass at once, a millisecond into a
/// wait. A hundred more change nothing until the moment that wait would
/// have ended; then one skips the wait under way. The backoff goes on
/// through both, 1, 2, 4 and 8 seconds, and a wait nothing skips is kept
/// to its end.
#[test]
fn tlk_06_ready_skips_the_wait_once_and_never_resets_the_backoff() {
    let (mut hub, relay, start) = waiting();
    let lost = "link lost";
    hub.moves_to(start + MILLISECOND);
    hub.plugins.ready("foo", 1);
    let second = start + MILLISECOND + 2 * SECOND;
    hub.redials(&relay, lost, second);
    assert_eq!(hub.passes("foo"), 2);

    hub.plugins.ready("foo", 100);
    hub.still_waits();
    hub.moves_to(start + SECOND - 3 * MILLISECOND);
    hub.plugins.ready("foo", 100);
    hub.still_waits();
    assert_eq!(hub.passes("foo"), 2, "a wait was skipped twice");
    let skipped = hub.logged("relay dialled early");
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert!(skipped[0].contains("relay=\"buildbox\""), "{skipped:?}");

    hub.moves_to(start + SECOND);
    hub.plugins.ready("foo", 1);
    hub.redials(&relay, lost, start + 5 * SECOND);
    assert_eq!(hub.passes("foo"), 3);

    hub.moves_to(start + 5 * SECOND - MILLISECOND);
    hub.clock.waits(REDIAL);
    assert_eq!(hub.passes("foo"), 3);
    hub.moves_to(start + 5 * SECOND);
    hub.redials(&relay, lost, start + 13 * SECOND);
    assert_eq!(hub.passes("foo"), 4);
    hub.leave();
}

/// TLK-06 (R14): the plugin cannot answer yet, and says `ready` while the
/// monitor dials the stored address, where nothing answers. That dial has
/// its whole 10 seconds, and the plugin is asked again as it fails.
#[test]
fn tlk_06_ready_said_during_a_dial_that_fails_skips_the_wait_after_it() {
    let relay = TestRelay::new();
    let stored_at = relay.address.to_string();
    let (stored, own) = through(&relay, "buildbox", &stored_at, "foo");
    let elsewhere = relay.moved();
    let plugins = Plugins::default();
    let script = [Says::Error("not-ready"), Says::dial(&[elsewhere.address])];
    plugins.script("foo", &script);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let unanswered = relay.unanswered();
    hub.plugins.ready("foo", 1);
    hub.reads();
    assert_eq!(hub.passes("foo"), 1, "asked beside a dial");
    let served = elsewhere.serve(own);
    hub.clock.advance(SILENT - MILLISECOND);
    unanswered.left();
    hub.until(&relay, LinkState::Linked);
    assert_eq!(hub.passes("foo"), 2);
    served.drop_link_if_up();
    hub.leave();
}

/// The monitor shows that it dials a relay whose wait `ready` skipped, and
/// not still the moment that wait was to end.
#[test]
fn a_relay_whose_wait_was_skipped_is_shown_as_dialled() {
    let relay = TestRelay::new();
    let (stored, _own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::Error("not-ready"), Says::Silent]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    hub.lost(&relay, SECOND);
    hub.plugins.ready("foo", 1);
    hub.sent("foo", "resolve", 2);
    hub.until(&relay, LinkState::Dialling);
    hub.leave();
}

/// TLK-06 (R15): `ready` does nothing to a relay that is linked: the link
/// stays, and the wait after it is not shorter for it.
#[test]
fn tlk_06_ready_does_nothing_while_linked() {
    let relay = TestRelay::new();
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[relay.address])]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);
    hub.plugins.ready("foo", 100);
    hub.reads();
    assert_eq!(hub.logged("relay link ended"), [""; 0]);

    served.drop_link();
    hub.lost(&relay, SECOND);
    hub.still_waits();
    assert_eq!(hub.passes("foo"), 1, "asked while linked, or at once after");
    assert_eq!(hub.logged("relay dialled early"), [""; 0]);
    hub.leave();
}

/// TLK-06 (R15, K8): `ready` does nothing at the slow pace. A relay that
/// answered busy is dialled again a minute later, and not a millisecond
/// sooner.
#[test]
fn tlk_06_ready_does_nothing_on_the_slow_pace() {
    let relay = TestRelay::new();
    let (stored, own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[relay.address])]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    relay.refuse(own, RelayClose::Busy);
    let next = hub.clock.now() + 60 * SECOND;
    hub.redials(&relay, "busy", next);
    hub.plugins.ready("foo", 100);
    hub.still_waits();
    hub.moves_to(next - MILLISECOND);
    hub.clock.waits(REDIAL);
    assert_eq!(hub.passes("foo"), 1);
    hub.moves_to(next);
    hub.sent("foo", "resolve", 2);
    hub.leave();
}

/// TLK-06 (R15): `ready` is for every relay that uses the plugin that
/// sent it, and for no other relay.
#[test]
fn tlk_06_ready_reaches_only_the_relays_of_the_plugin_that_sent_it() {
    let [alder, birch, cedar] = [(); 3].map(|()| TestRelay::new());
    let of = |relay, name, plugin| through(relay, name, TRANSPORT_ADDRESS, plugin).0;
    let records = [
        of(&alder, "alder", "foo"),
        of(&birch, "birch", "foo"),
        of(&cedar, "cedar", "bar"),
    ];
    let mut hub = Hub::prepared(&records, &["foo", "bar"], Plugins::default(), |_| {});
    let (start, lost) = (hub.clock.now(), "link lost");
    for relay in [&alder, &birch, &cedar] {
        hub.redials(relay, lost, start + SECOND);
    }
    hub.plugins.ready("bar", 100);
    hub.redials(&cedar, lost, start + 2 * SECOND);
    hub.still_waits();
    assert_eq!((hub.passes("foo"), hub.passes("bar")), (2, 2));

    let then = hub.clock.now();
    hub.plugins.ready("foo", 1);
    for relay in [&alder, &birch] {
        hub.redials(relay, lost, then + 2 * SECOND);
    }
    assert_eq!((hub.passes("foo"), hub.passes("bar")), (4, 2));
    hub.leave();
}

/// HOST-04 (T19, R15): a plugin that says `ready` without end has its
/// relay dialled no more than once for each delay of the backoff beside
/// the pass that delay is for. A wait is skipped, and the next one only
/// once the skipped one would have ended, so passes that fail at once come
/// at 0, 0, 1, 2, 5, 10, 13 and 18 seconds, and no others. What the plugin
/// reports meanwhile changes nothing.
#[test]
fn host_04_a_flood_of_ready_adds_one_pass_for_each_delay_and_no_more() {
    let (mut hub, relay, start) = waiting();
    let lost = "link lost";
    hub.plugins.floods("foo");
    let mut next = 2;
    hub.redials(&relay, lost, start + next * SECOND);
    let mut passes = 2;
    for (at, then) in [(1, 5), (2, 10), (5, 13), (10, 18), (13, 21), (18, 26)] {
        hub.moves_to(start + at * SECOND - 2 * MILLISECOND);
        hub.reads();
        hub.clock.waits(REDIAL);
        assert_eq!(hub.passes("foo"), passes, "before {at} seconds");
        hub.moves_to(start + at * SECOND);
        hub.redials(&relay, lost, start + then * SECOND);
        passes += 1;
        assert_eq!(hub.passes("foo"), passes, "at {at} seconds");
        assert!(at < next, "the delay under way was not yet over");
        next = then;
    }
    hub.leave();
}

/// HOST-04 (T19, R6): the dial bounds are the monitor's. While a candidate
/// that never answers is waited for, a flood of `ready` starts no other
/// dial and asks nothing: the candidate has its 10 seconds, the next one
/// has its own, and only then is the pass over.
#[test]
fn host_04_a_flood_of_ready_cuts_no_dial_short_and_starts_none_beside_it() {
    let (relay, first, second) = (TestRelay::new(), TestRelay::new(), TestRelay::new());
    let (stored, _own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let plugins = Plugins::default();
    let silent = Says::dial(&[first.address, second.address]);
    plugins.script("foo", &[silent, Says::Error("not-ready")]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let start = hub.clock.now();
    let unanswered = first.unanswered();
    hub.plugins.floods("foo");
    hub.moves_to(start + SILENT - 2 * MILLISECOND);
    hub.reads();
    assert_eq!(hub.passes("foo"), 1);
    assert!(!first.dialled_yet() && !second.dialled_yet());
    hub.moves_to(start + SILENT);
    unanswered.left();
    let unanswered = second.unanswered();
    hub.moves_to(start + 2 * SILENT - 2 * MILLISECOND);
    hub.reads();
    assert_eq!(hub.passes("foo"), 1);
    hub.moves_to(start + 2 * SILENT);
    unanswered.left();
    // The wait after the pass, of 1 second, is skipped, and the one after
    // that, of 2, is not.
    hub.redials(&relay, "link lost", start + 2 * SILENT + 2 * SECOND);
    assert_eq!(hub.passes("foo"), 2);
    hub.leave();
}
