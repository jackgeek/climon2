//! #504 (LOSS-07, LOSS-08): when the hub monitor dials a relay again,
//! through the monitor library's own interface. Each monitor here runs its
//! links on a clock the test moves by hand, so every wait is proven
//! exactly however long it is; relays made from the link code listen on
//! loopback, link, refuse or merely accept, as each test says.

mod common;

use climon2_link::{PublicKey, RelayClose};
use climon2_monitor::{Action, Change, LinkState, Linking, Monitor};
use common::*;
use std::{sync::Arc, time::Duration};

/// No jitter, a first delay of 1 second and a cap of 8.
const STEADY: &str =
    "monitor.limits.retry = { initial_ms = 1000, cap_ms = 8000, jitter_percent = 0 }";
/// The wait a relay's link keeps until it is to be dialled again.
const REDIAL: &str = "redial wait";
const SECOND: Duration = Duration::from_secs(1);
const MILLISECOND: Duration = Duration::from_millis(1);

/// A monitor that remembers one relay, on a clock the test moves.
struct Dialling {
    _directory: climon2_test_home::TempHome,
    root: std::path::PathBuf,
    monitor: Monitor,
    clock: Manual,
    relay: TestRelay,
    stored: climon2_core::pairing::Relay,
    /// The monitor's key for the relay.
    own: PublicKey,
}

impl Dialling {
    fn new(config: &str) -> Self {
        Self::logging(config, "info")
    }

    /// [`Dialling::new`], the monitor logging what `filter` lets through.
    fn logging(config: &str, filter: &str) -> Self {
        let (directory, root) = home();
        let relay = TestRelay::new();
        let (stored, own) = record(&relay, "buildbox");
        remember(&root, std::slice::from_ref(&stored));
        let clock = Manual::new();
        let monitor = started_logging(&root, config, Arc::new(clock.clone()), filter);
        Self {
            _directory: directory,
            root,
            monitor,
            clock,
            relay,
            stored,
            own: own.public(),
        }
    }

    fn key(&self) -> PublicKey {
        self.relay.identity.public()
    }

    /// Steps the monitor until its link to the relay is `state`.
    fn until(&mut self, state: LinkState) {
        let key = self.key();
        let reached = give_up::poll_for(|| {
            if self.monitor.link_state(&key) == Some(state) {
                return Some(());
            }
            self.monitor.step(&climon2_monitor::System, &Fake);
            None
        });
        assert!(reached.is_some(), "{:?}", self.monitor.link_state(&key));
    }

    /// Steps the monitor until the relay is to be dialled again `wait`
    /// from now on the links' clock, after `why`.
    fn redials_in(&mut self, wait: Duration, why: &'static str) {
        let next = climon2_monitor::Clock::now(&self.clock) + wait;
        self.until(LinkState::Redialling { why, next });
    }

    /// The relay is dialled once the clock reaches `wait` from now, and
    /// not a millisecond before; that dial fails.
    fn dialled_after(&mut self, wait: Duration) {
        self.redials_in(wait, "link lost");
        self.clock.advance(wait - MILLISECOND);
        self.clock.waits(REDIAL);
        assert!(!self.relay.dialled_yet(), "no dial before {wait:?}");
        self.clock.advance(MILLISECOND);
        self.relay.dialled();
    }

    /// Renames the relay `name` from the monitor's links dialog, and
    /// steps the monitor until it shows the name: its latest look holds
    /// every change stored before the rename (#776).
    fn renamed(&mut self, name: &str) {
        let rename = Change::Edit(climon2_monitor::links::Edits {
            name: Some(name.to_owned()),
            ..Default::default()
        });
        let rename = Action::Link(Linking::Relay(self.key(), rename));
        self.monitor.act(rename, now(), &Fake);
        let reached = give_up::poll_for(|| {
            if self.monitor.relays()[0].name == name {
                return Some(());
            }
            self.monitor.step(&climon2_monitor::System, &Fake);
            None
        });
        assert!(reached.is_some(), "never renamed {name}");
    }

    fn leave(mut self) {
        leave(&mut self.monitor);
    }
}

/// LOSS-07 (K5-6): a lost link, then every redial refused: the delay
/// doubles from `retry.initial_ms` to `retry.cap_ms` and stays there, with
/// no end. A starting monitor dials at once.
#[test]
fn loss_07_redials_back_off_from_the_first_delay_to_the_cap_without_end() {
    let mut dialling = Dialling::new(STEADY);
    let served = dialling.relay.serve(dialling.own);
    dialling.until(LinkState::Linked);
    served.drop_link();
    for wait in [1, 2, 4, 8, 8, 8] {
        dialling.dialled_after(wait * SECOND);
    }
    dialling.leave();
}

/// LOSS-07 (K7): a link that connects and dies at once keeps the delay
/// climbing, and so does one up for just under 15 seconds; the delay
/// starts again from the first only after a link has stayed up 15
/// seconds. That one is lost to silence: the relay here hears the
/// monitor's keepalives, but the monitor's clock alone moved.
#[test]
fn loss_07_the_backoff_starts_again_only_after_a_link_stays_up_15_seconds() {
    let mut dialling = Dialling::new(STEADY);
    let served = dialling.relay.serve(dialling.own);
    dialling.until(LinkState::Linked);
    served.drop_link();
    dialling.redials_in(SECOND, "link lost");

    let served = dialling.relay.serve(dialling.own);
    dialling.clock.advance(SECOND);
    dialling.until(LinkState::Linked);
    served.drop_link();
    dialling.redials_in(2 * SECOND, "link lost");

    let served = dialling.relay.serve(dialling.own);
    dialling.clock.advance(2 * SECOND);
    dialling.until(LinkState::Linked);
    dialling.clock.advance(15 * SECOND - MILLISECOND);
    served.drop_link();
    dialling.redials_in(4 * SECOND, "link lost");

    let served = dialling.relay.serve(dialling.own);
    dialling.clock.advance(4 * SECOND);
    dialling.until(LinkState::Linked);
    dialling.clock.advance(15 * SECOND);
    dialling.redials_in(SECOND, "link lost");
    drop(served);
    dialling.leave();
}

/// LOSS-07 (K8): after on hold, cut, busy, replaced, incompatible and
/// protocol violation the monitor dials every 60 seconds, not a
/// millisecond sooner and with no growth. After the relay stopping or
/// restarting for an upgrade it backs off as after a lost link.
#[test]
fn loss_07_a_refusing_relay_is_redialled_every_60_seconds() {
    let mut dialling = Dialling::new(STEADY);
    let own = dialling.own;
    let refusals = [
        (RelayClose::OnHold, "on hold"),
        (RelayClose::Busy, "busy"),
        (RelayClose::Replaced, "replaced"),
    ];
    let mut first = true;
    for (reason, why) in refusals {
        if !first {
            dialling.clock.advance(60 * SECOND);
        }
        first = false;
        dialling.relay.refuse(own, reason);
        dialling.redials_in(60 * SECOND, why);
    }
    dialling.clock.advance(60 * SECOND);
    dialling.relay.incompatible(own);
    dialling.redials_in(60 * SECOND, "incompatible");
    dialling.clock.advance(60 * SECOND - MILLISECOND);
    dialling.clock.waits(REDIAL);
    assert!(!dialling.relay.dialled_yet(), "not before 60 s");
    dialling.clock.advance(MILLISECOND);

    for (reason, why) in [
        (RelayClose::Cut, "cut"),
        (RelayClose::ProtocolViolation, "protocol violation"),
    ] {
        let served = dialling.relay.serve(own);
        dialling.until(LinkState::Linked);
        served.close(reason);
        dialling.redials_in(60 * SECOND, why);
        dialling.clock.advance(60 * SECOND);
    }

    let served = dialling.relay.serve(own);
    dialling.until(LinkState::Linked);
    served.close(RelayClose::Stopping);
    dialling.redials_in(SECOND, "relay stopping");
    let served = dialling.relay.serve(own);
    dialling.clock.advance(SECOND);
    dialling.until(LinkState::Linked);
    served.close(RelayClose::Restarting);
    dialling.redials_in(2 * SECOND, "relay restarting for an upgrade");
    dialling.leave();
}

/// LOSS-07 (K10): a relay that no longer remembers this monitor is never
/// dialled again, and neither is one its user disconnects while it waits,
/// once the monitor's look has read the disconnect.
#[test]
fn loss_07_after_forgotten_or_disconnected_nothing_is_dialled() {
    let mut forgotten = Dialling::new(STEADY);
    forgotten.relay.refuse(forgotten.own, RelayClose::NotPaired);
    forgotten.until(LinkState::Over(
        "the relay no longer remembers this monitor",
    ));
    forgotten.clock.advance(3600 * SECOND);
    assert!(!forgotten.relay.dialled_yet());
    forgotten.leave();

    let mut disconnected = Dialling::new(STEADY);
    disconnected
        .relay
        .refuse(disconnected.own, RelayClose::Busy);
    disconnected.redials_in(60 * SECOND, "busy");
    disconnected.stored.disconnected = true;
    remember(
        &disconnected.root,
        std::slice::from_ref(&disconnected.stored),
    );
    // The store is acted on at the monitor's next look (#788): the clock
    // moves only once that look has the relay disconnected.
    disconnected.until(LinkState::Over("disconnected"));
    disconnected.clock.advance(3600 * SECOND);
    assert!(!disconnected.relay.dialled_yet());
    disconnected.leave();
}

/// LOSS-08 (K11): while the relay waits to be dialled again, Reconnect
/// dials it at once, and so does an edit of its address, which is dialled.
/// Neither resets the backoff, and Reconnect while linked dials nothing
/// more: the link uses it up once its monitor has read it in the store
/// (#776, item 3).
#[test]
fn loss_08_reconnect_and_an_address_edit_dial_at_once() {
    let mut dialling = Dialling::new(STEADY);
    let key = dialling.key();
    let own = dialling.own;
    dialling.relay.refuse(own, RelayClose::Busy);
    dialling.redials_in(60 * SECOND, "busy");
    let reconnect = Action::Link(Linking::Relay(key, Change::Reconnect));
    dialling.monitor.act(reconnect.clone(), now(), &Fake);
    let served = dialling.relay.serve(own);
    dialling.until(LinkState::Linked);
    dialling.monitor.act(reconnect, now(), &Fake);
    dialling.renamed("yak");
    served.drop_link();
    dialling.redials_in(SECOND, "link lost");
    dialling.clock.waits(REDIAL);
    assert!(!dialling.relay.dialled_yet(), "a Reconnect while linked");

    let moved = dialling.relay.moved();
    dialling.stored.address = moved.address.to_string();
    remember(&dialling.root, std::slice::from_ref(&dialling.stored));
    let served = moved.serve(own);
    dialling.until(LinkState::Linked);
    served.drop_link();
    dialling.redials_in(2 * SECOND, "link lost");
    dialling.leave();
}

/// LOSS-08 (K12): a starting monitor dials every relay it was not told to
/// disconnect at once; one that refuses goes back to the 60-second pace
/// after that one dial.
#[test]
fn loss_08_a_starting_monitor_dials_every_relay_at_once() {
    let (_directory, root) = home();
    let (refusing, linking) = (TestRelay::new(), TestRelay::new());
    let (refusing_record, refusing_own) = record(&refusing, "busybox");
    let (linking_record, linking_own) = record(&linking, "laptop");
    remember(&root, &[refusing_record, linking_record]);
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let served = linking.serve(linking_own.public());
    refusing.refuse(refusing_own.public(), RelayClose::OnHold);
    let next = climon2_monitor::Clock::now(&clock) + 60 * SECOND;
    let refused = LinkState::Redialling {
        why: "on hold",
        next,
    };
    let states = |monitor: &Monitor| {
        [
            monitor.link_state(&refusing.identity.public()),
            monitor.link_state(&linking.identity.public()),
        ]
    };
    let reached = give_up::poll_for(|| {
        if states(&monitor) == [Some(refused), Some(LinkState::Linked)] {
            return Some(());
        }
        monitor.step(&climon2_monitor::System, &Fake);
        None
    });
    assert!(reached.is_some(), "{:?}", states(&monitor));
    drop(served);
    leave(&mut monitor);
}

/// LOSS-08 (K13): a pending redial keeps the wait it had left while the
/// links' clock stands still, however long that lasts, as across a sleep;
/// nothing treats it specially.
#[test]
fn loss_08_a_pending_redial_keeps_the_wait_it_had_left() {
    let mut dialling = Dialling::new(STEADY);
    let served = dialling.relay.serve(dialling.own);
    dialling.until(LinkState::Linked);
    served.drop_link();
    dialling.redials_in(SECOND, "link lost");
    dialling.clock.advance(SECOND / 2);
    dialling.clock.waits(REDIAL);
    assert!(!dialling.relay.dialled_yet());
    dialling.clock.advance(SECOND / 2 - MILLISECOND);
    dialling.clock.waits(REDIAL);
    assert!(!dialling.relay.dialled_yet());
    dialling.clock.advance(MILLISECOND);
    dialling.relay.dialled();
    dialling.leave();
}

/// A listener on loopback that never accepts, with its queue full, so a
/// dial to it never completes.
#[cfg(target_os = "linux")]
struct Unanswering {
    fd: i32,
    address: std::net::SocketAddr,
    _queued: Vec<std::net::TcpStream>,
}

#[cfg(target_os = "linux")]
impl Unanswering {
    fn new() -> Self {
        use std::{mem, net::Ipv4Addr};
        // SAFETY: plain socket calls on a socket this owns, with a zeroed
        // address of the right length.
        let (fd, port) = unsafe {
            let fd = libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0);
            assert!(fd >= 0);
            let mut address: libc::sockaddr_in = mem::zeroed();
            address.sin_family = libc::AF_INET as libc::sa_family_t;
            address.sin_addr.s_addr = u32::from(Ipv4Addr::LOCALHOST).to_be();
            let length = mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
            let pointer = (&raw mut address).cast::<libc::sockaddr>();
            assert_eq!(libc::bind(fd, pointer, length), 0);
            assert_eq!(libc::listen(fd, 0), 0);
            let mut bound = length;
            assert_eq!(libc::getsockname(fd, pointer, &raw mut bound), 0);
            (fd, u16::from_be(address.sin_port))
        };
        let address = std::net::SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        // Each connect while the accept queue has room completes, and is
        // queued once the listener has taken its last step; once the queue
        // holds more than the listener's backlog, a SYN is dropped.
        let mut queued = Vec::new();
        while let (length, backlog) = queue(fd)
            && length <= backlog
        {
            queued.push(std::net::TcpStream::connect(address).unwrap());
            let connections = queued.len();
            give_up::wait_for("a connection queued", || {
                (queue(fd).0 as usize >= connections).then_some(())
            });
            assert!(connections < 16, "the queue never filled");
        }
        Self {
            fd,
            address,
            _queued: queued,
        }
    }
}

/// How many connections the listening socket `fd` has queued, and its
/// backlog, as Linux's `TCP_INFO` tells them for a listener.
#[cfg(target_os = "linux")]
fn queue(fd: i32) -> (u32, u32) {
    // SAFETY: a zeroed `tcp_info` of the length given, filled in by the
    // kernel for a socket this test owns.
    unsafe {
        let mut info: libc::tcp_info = std::mem::zeroed();
        let mut length = std::mem::size_of::<libc::tcp_info>() as libc::socklen_t;
        let pointer = (&raw mut info).cast::<libc::c_void>();
        let got = libc::getsockopt(
            fd,
            libc::IPPROTO_TCP,
            libc::TCP_INFO,
            pointer,
            &raw mut length,
        );
        assert_eq!(got, 0);
        (info.tcpi_unacked, info.tcpi_sacked)
    }
}

#[cfg(target_os = "linux")]
impl Drop for Unanswering {
    fn drop(&mut self) {
        // SAFETY: the socket is this one's own.
        unsafe { libc::close(self.fd) };
    }
}

/// LOSS-07 (K9): a dial whose TCP connect has not completed in 10 seconds
/// is a failed dial, after which the backoff's first delay is waited. The
/// 10 seconds pass on the links' clock, which the test moves: the dial is
/// still under way a millisecond short of them, and given up at them.
#[cfg(target_os = "linux")]
#[test]
fn loss_07_a_connect_not_complete_in_10_seconds_is_a_failed_dial() {
    let unanswering = Unanswering::new();
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (mut stored, _) = record(&relay, "buildbox");
    stored.address = unanswering.address.to_string();
    remember(&root, &[stored]);
    let clock = Manual::new();
    let mut monitor = started_on(&root, STEADY, Arc::new(clock.clone()));
    let key = relay.identity.public();
    clock.waits("connect wait");
    clock.advance(Duration::from_millis(9_999));
    clock.waits("connect wait");
    monitor.step(&climon2_monitor::System, &Fake);
    assert_eq!(monitor.link_state(&key), Some(LinkState::Dialling));
    clock.advance(Duration::from_millis(1));
    let failed = LinkState::Redialling {
        why: "link lost",
        next: climon2_monitor::Clock::now(&clock) + SECOND,
    };
    until_link_state(&mut monitor, &key, failed);
    // The links' clock gave it up, not the system's connect timeout.
    let logged = monitor_log(&root);
    assert!(
        logged.contains("error=\"not connected within 10 seconds\""),
        "{logged}"
    );
    leave(&mut monitor);
}

/// R (story 112): a relay that refuses every redial for the same reason
/// is logged once, and again only when its reason changes. "Relay full" is
/// recorded like the other refusals (spec #705, G5; HOME-11).
#[test]
fn a_refusal_is_logged_once_until_its_reason_changes() {
    let mut dialling = Dialling::new(STEADY);
    let own = dialling.own;
    for (reason, why) in [
        (RelayClose::Busy, "busy"),
        (RelayClose::Busy, "busy"),
        (RelayClose::OnHold, "on hold"),
        (RelayClose::Full, "relay full"),
        (RelayClose::Full, "relay full"),
    ] {
        dialling.relay.refuse(own, reason);
        dialling.redials_in(60 * SECOND, why);
        dialling.clock.advance(60 * SECOND);
    }
    let logs = dialling.root.join("logs/general");
    let logged: String = std::fs::read_dir(&logs)
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect();
    let refused = |why: &str| {
        logged
            .lines()
            .filter(|line| line.contains("relay link refused"))
            .filter(|line| line.contains(&format!("why=\"{why}\"")))
            .count()
    };
    let each = (refused("busy"), refused("on hold"), refused("relay full"));
    assert_eq!(each, (1, 1, 1), "{logged}");
    dialling.leave();
}

/// LOG-06 (R14-15): the hub monitor logs changes of link state, not every
/// dial. A link up says how many dials it took; the first failed dial after
/// a loss is INFO and the later ones DEBUG only; each ended link leaves one
/// line of counters with how long it was up.
#[test]
fn log_06_link_changes_are_logged_and_later_failed_dials_only_at_debug() {
    let mut dialling = Dialling::logging(STEADY, "debug");
    let served = dialling.relay.serve(dialling.own);
    dialling.until(LinkState::Linked);
    dialling.clock.advance(3 * SECOND);
    let (to_hub, from_hub) = served.dropped();
    for wait in [1, 2, 4] {
        dialling.dialled_after(wait * SECOND);
    }
    let served = dialling.relay.serve(dialling.own);
    dialling.redials_in(8 * SECOND, "link lost");
    dialling.clock.advance(8 * SECOND);
    dialling.until(LinkState::Linked);
    served.drop_link();
    dialling.redials_in(8 * SECOND, "link lost");
    let logged = monitor_log(&dialling.root);
    let lines = |level: &str, what: &str| -> Vec<String> {
        logged
            .lines()
            .filter(|line| line.contains(&format!(" {level} ")) && line.contains(what))
            .map(str::to_owned)
            .collect()
    };
    let linked = lines("INFO", "relay linked");
    assert_eq!(linked.len(), 2, "{logged}");
    assert!(linked[0].contains("revision=1 dials=1"), "{logged}");
    assert!(linked[1].contains("dials=4"), "{logged}");
    assert_eq!(lines("INFO", "relay dial failed").len(), 1, "{logged}");
    let later = lines("DEBUG", "relay dial failed");
    assert_eq!(later.len(), 2, "{logged}");
    assert!(later[1].contains("dials=3"), "{logged}");
    let counters = lines("INFO", "relay link counters");
    assert_eq!(counters.len(), 2, "{logged}");
    assert!(
        counters[0].contains("up_seconds=3 streams_opened=0"),
        "{logged}"
    );
    assert!(counters[0].ends_with("violations=0"), "{logged}");
    let carried = format!("bytes_to_relay={from_hub} bytes_from_relay={to_hub} ");
    assert!(counters[0].contains(&carried), "{carried}: {logged}");
    for line in &counters {
        assert!(!line.contains("bytes_to_relay=0 "), "{line}");
        assert!(!line.contains("bytes_from_relay=0 "), "{line}");
    }
    dialling.leave();
}

/// LOG-06 (R14): a monitor that starts with its relay unreachable logs its
/// first failed dial at INFO, with the error, and the next at DEBUG only.
#[test]
fn log_06_the_first_failed_dial_after_the_start_is_info() {
    let (_directory, root) = home();
    let relay = TestRelay::new();
    let (mut stored, _) = record(&relay, "buildbox");
    // Held to the end: a port let go could be given to a parallel test's
    // relay, which would answer the dial (#1180).
    let nothing = climon2_test_net::Refusing::bind();
    stored.address = nothing.address().to_string();
    remember(&root, &[stored]);
    let clock = Manual::new();
    let mut monitor = started_logging(&root, STEADY, Arc::new(clock.clone()), "debug");
    let failed = |level: &str| {
        let line = format!(" {level} climon2_monitor::remote::hold: relay dial failed");
        monitor_log(&root).matches(&line).count()
    };
    let reached = give_up::poll_for(|| (failed("INFO") != 0).then_some(()));
    assert!(reached.is_some(), "{}", monitor_log(&root));
    // The line is logged before the redial's time is taken from the
    // clock: the clock moves only once the monitor has that time (#815).
    let key = relay.identity.public();
    let redial = LinkState::Redialling {
        why: "link lost",
        next: climon2_monitor::Clock::now(&clock) + SECOND,
    };
    let reached = give_up::poll_for(|| {
        if monitor.link_state(&key) == Some(redial) {
            return Some(());
        }
        monitor.step(&climon2_monitor::System, &Fake);
        None
    });
    assert!(reached.is_some(), "{:?}", monitor.link_state(&key));
    clock.advance(SECOND);
    let reached = give_up::poll_for(|| (failed("DEBUG") != 0).then_some(()));
    assert!(reached.is_some(), "{}", monitor_log(&root));
    assert_eq!(failed("INFO"), 1, "{}", monitor_log(&root));
    // Each system words a refused connection its own way.
    let refused = if cfg!(unix) {
        "error=\"Connection refused"
    } else {
        "error=\"No connection could be made because the target machine actively refused it"
    };
    assert!(
        monitor_log(&root).contains(refused),
        "{}",
        monitor_log(&root)
    );
    leave(&mut monitor);
}
