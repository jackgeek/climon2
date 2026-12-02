//! Several monitors of one hub home over real links (#708; spec #705): the
//! relay's links on loopback, with a stand-in hub monitor built from the
//! link code's own hub end for each linked monitor. Each states a monitor
//! instance of its own, as the monitors of one climon2 home do. Expectations
//! come from the relay admission resolution (#684, A2-A10) and the link
//! revision 1 resolution (#687, R5-R7).

use super::*;
use std::sync::atomic::AtomicUsize;

/// How long a wait for an effect lasts before the test gives up: a slow
/// machine is never why one of these tests fails.
const GENEROUS: Duration = Duration::from_secs(300);

fn instance(byte: u8) -> MonitorInstance {
    MonitorInstance::from_bytes([byte; 16])
}

fn left() -> Link<HubClose, RelayClose> {
    Link::Ended(Ended::Left(HubClose::Disconnected))
}

/// How many of `shown`'s event lines end with `text`.
fn lines(shown: &Shown, text: &str) -> usize {
    let ends = |line: &&String| line.ends_with(text);
    shown.events.iter().filter(ends).count()
}

impl Running {
    /// The monitor `byte` of the hub home with `own` links, named
    /// "laptop", and holds its link.
    fn monitor(&self, own: &StaticKey, byte: u8) -> Holding {
        let holding = self.hold_as(own.clone(), "laptop", instance(byte));
        let linked = holding.established.recv_timeout(GENEROUS);
        linked.expect("the monitor links");
        holding
    }

    /// `count` monitors of the hub home with `own`, from 1, each holding
    /// its link.
    fn monitors(&self, own: &StaticKey, count: u8) -> Vec<Holding> {
        (1..=count).map(|byte| self.monitor(own, byte)).collect()
    }

    /// The monitor `byte` of the hub home with `own` dials, and leaves as
    /// "hub monitor disconnected" if it is admitted; how its link ended.
    fn dials(&self, own: &StaticKey, byte: u8) -> Link<HubClose, RelayClose> {
        let hello = Hello::new("9.9.9", "laptop", LARGEST_RECORD).unwrap();
        let hello = hello.from_monitor(instance(byte));
        let relay = self.identity.public();
        let mut hub = HubEnd::dialling(Revisions::published(), own.clone(), relay, hello);
        let leave = |hub: &mut HubEnd| {
            let linked = matches!(hub.link(), Link::Established(_));
            let left = linked && hub.close(HubClose::Disconnected).is_ok();
            Ok([Next::Wait, Next::Step][usize::from(left)])
        };
        drive(&mut hub, &mut self.dial(), &mut System, leave).unwrap();
        hub.link().clone()
    }

    /// Waits until what the relay's screen would show is as `wanted` says.
    fn until(&self, wanted: impl Fn(&Shown) -> bool) -> Shown {
        let deadline = Instant::now() + GENEROUS;
        loop {
            let shown = self.links.shown();
            if wanted(&shown) {
                return shown;
            }
            assert!(Instant::now() < deadline, "{shown:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// How each of `linked` ended, once the relay ended it.
fn ended(linked: Vec<Holding>) -> Vec<Link<HubClose, RelayClose>> {
    linked.into_iter().map(Holding::ended).collect()
}

/// HOME-04 (A2, A9) over real links: a monitor that states another monitor
/// instance joins the linked one, whose link stays. When one of them ends
/// the relay is still linked, with an event line and nothing else; only
/// the last one's end leaves it unlinked.
#[test]
fn home_04_another_monitor_instance_joins_and_only_the_last_end_unlinks() {
    let relay = running();
    let (own, _) = relay.pair(relay.mint(), "laptop");
    let first = relay.monitor(&own, 1);
    let second = relay.monitor(&own, 2);
    let linked = "linked to laptop";
    relay.until(|shown| {
        shown
            .events
            .iter()
            .filter(|line| line.contains(linked))
            .count()
            == 2
    });

    assert_eq!(second.let_go(), left(), "it was not superseded");
    let ended = "link to laptop ended: hub monitor disconnected by its user";
    let shown = relay.until(|shown| lines(shown, ended) == 1);
    assert!(matches!(shown.state, State::Linked(..)), "{shown:?}");
    assert_eq!(first.let_go(), left(), "the first link stayed");
    let shown = relay.until(|shown| shown.state == State::Listening);
    assert_eq!(lines(&shown, ended), 2, "{shown:?}");
    assert_eq!(relay.remembered().len(), 1, "one remembered entry");
}

/// HOME-04 (A4, R5, R6) over real links: with 8 monitors of the hub home
/// linked, a ninth is refused with "relay full", and an event line says
/// so. One of the 8 that dials again supersedes its own connection and is
/// not refused. Once one leaves, the ninth links.
#[test]
fn home_04_a_ninth_monitor_is_refused_as_relay_full_until_one_leaves() {
    let relay = running();
    let (own, _) = relay.pair(relay.mint(), "laptop");
    let mut linked = relay.monitors(&own, 8);
    assert_eq!(relay.dials(&own, 9), closed(RelayClose::Full));
    let refused = format!("refused laptop {}: relay full", own.public().fingerprint());
    let shown = relay.until(|shown| lines(shown, &refused) == 1);
    assert!(matches!(shown.state, State::Linked(..)), "{shown:?}");

    let again = relay.monitor(&own, 3);
    let third = linked.remove(2);
    assert_eq!(third.ended(), closed(RelayClose::Superseded));
    assert_eq!(relay.dials(&own, 9), closed(RelayClose::Full), "still 8");

    assert_eq!(linked.remove(0).let_go(), left());
    let ended = "link to laptop ended: hub monitor disconnected by its user";
    relay.until(|shown| lines(shown, ended) == 1);
    let ninth = relay.monitor(&own, 9);
    assert_eq!(relay.dials(&own, 1), closed(RelayClose::Full), "8 again");
    for held in linked.into_iter().chain([again, ninth]) {
        assert_eq!(held.let_go(), left());
    }
}

/// HOME-06 (A7) over real links: a cut closes every link of the hub home
/// as cut, and the hold refuses every one of its monitors; a forget closes
/// every link as "not paired".
#[test]
fn home_06_a_cut_a_hold_and_a_forget_reach_every_linked_monitor() {
    let relay = running();
    let (own, _) = relay.pair(relay.mint(), "laptop");
    let linked = relay.monitors(&own, 3);
    relay.until(|shown| matches!(shown.state, State::Linked(..)));
    relay.links.cut();
    assert_eq!(ended(linked), vec![closed(RelayClose::Cut); 3]);
    for monitor in [1, 2, 4] {
        let refused = relay.dials(&own, monitor);
        assert_eq!(refused, closed(RelayClose::OnHold), "{monitor}");
    }

    relay.links.accept();
    let linked = relay.monitors(&own, 3);
    relay.links.forget(&own.public());
    assert_eq!(ended(linked), vec![closed(RelayClose::NotPaired); 3]);
    assert_eq!(relay.dials(&own, 1), closed(RelayClose::NotPaired));
    assert!(relay.remembered().is_empty());
}

/// HOME-06 (A7) over real links: a relay that stops closes every link of
/// the hub home as "relay stopping", and one that restarts for an upgrade
/// as "restarting for an upgrade".
#[test]
fn home_06_a_stop_and_an_upgrade_restart_close_every_linked_monitor() {
    let stopping = running();
    let (own, _) = stopping.pair(stopping.mint(), "laptop");
    let linked = stopping.monitors(&own, 3);
    drop(stopping.links);
    assert_eq!(ended(linked), vec![closed(RelayClose::Stopping); 3]);

    let restarting = running();
    let (own, _) = restarting.pair(restarting.mint(), "laptop");
    let linked = restarting.monitors(&own, 3);
    let _listener = restarting.links.restart().unwrap();
    assert_eq!(ended(linked), vec![closed(RelayClose::Restarting); 3]);
}

/// HOME-06 (A7, A8) over real links: a new pairing closes every link of
/// the hub home it replaces as replaced. Until its reservation ends the
/// relay admits every monitor of the newly paired home and nobody else,
/// and while at least one of them is linked another hub home is busy.
#[test]
fn home_06_a_new_pairing_replaces_every_link_and_admits_its_whole_home() {
    let relay = running();
    let (old, _) = relay.pair(relay.mint(), "laptop");
    let linked = relay.monitors(&old, 3);
    let (new, _) = relay.pair(relay.mint(), "desktop");
    assert_eq!(ended(linked), vec![closed(RelayClose::Replaced); 3]);
    assert_eq!(relay.dials(&old, 1), closed(RelayClose::Replaced));

    let mut newly = relay.monitors(&new, 2);
    assert_eq!(relay.dials(&old, 1), closed(RelayClose::Busy));
    assert_eq!(newly.remove(0).let_go_as(HubClose::Stopped), {
        Link::Ended(Ended::Left(HubClose::Stopped))
    });
    relay.until(|shown| lines(shown, "ended: hub monitor stopped") == 1);
    assert_eq!(relay.dials(&old, 1), closed(RelayClose::Busy), "one is up");
    assert_eq!(newly.remove(0).let_go(), left());
}

/// A monitor that holds its link and counts the sessions advertised to it.
struct Watching {
    sessions: Arc<AtomicUsize>,
    letting_go: Arc<AtomicBool>,
    held: JoinHandle<Link<HubClose, RelayClose>>,
}

impl Running {
    /// The monitor `byte` of the hub home with `own` links and holds its
    /// link, counting the sessions advertised to it, until it is let go.
    /// It is given once its link's discovery has started, the latest the
    /// relay started.
    fn watching(&self, own: &StaticKey, byte: u8) -> Watching {
        let hello = Hello::new("9.9.9", "laptop", LARGEST_RECORD).unwrap();
        let hello = hello.from_monitor(instance(byte));
        let relay = self.identity.public();
        let mut hub = HubEnd::dialling(Revisions::published(), own.clone(), relay, hello);
        let mut wire = self.dial();
        let sessions = Arc::new(AtomicUsize::new(0));
        let letting_go = Arc::new(AtomicBool::new(false));
        let (told, go) = (Arc::clone(&sessions), Arc::clone(&letting_go));
        let before = self.fed.started();
        let held = thread::spawn(move || {
            let between = |hub: &mut HubEnd| {
                let session = |record: &RelayRecord| {
                    matches!(
                        record,
                        RelayRecord::Advertisement(Advertisement::Session(_))
                    )
                };
                let advertised = hub.records().into_iter().filter(session).count();
                told.fetch_add(advertised, Ordering::Relaxed);
                let linked = matches!(hub.link(), Link::Established(_));
                let leaving = linked && go.load(Ordering::Relaxed);
                let left = leaving && hub.close(HubClose::Disconnected).is_ok();
                Ok([Next::Wait, Next::Step][usize::from(left)])
            };
            drive(&mut hub, &mut wire, &mut System, between).unwrap();
            hub.link().clone()
        });
        let deadline = Instant::now() + GENEROUS;
        while self.fed.started() == before {
            assert!(Instant::now() < deadline, "no discovery started");
            thread::sleep(Duration::from_millis(10));
        }
        Watching {
            sessions,
            letting_go,
            held,
        }
    }

    /// The discovery the relay started `index`th hears of `count` live
    /// sessions, numbered from 0, and of the end of its pass.
    fn finds(&self, index: usize, count: u8) {
        let fed = self.fed.0.lock().unwrap();
        let hear = |heard| fed[index].0.send(heard).unwrap();
        (0..count).for_each(|last| hear(Heard::Found(live(last, "vim"))));
        hear(Heard::Passed { complete: true });
    }
}

impl Watching {
    /// Waits until `count` sessions have been advertised to it.
    fn told(&self, count: usize) {
        let deadline = Instant::now() + GENEROUS;
        while self.sessions.load(Ordering::Relaxed) != count {
            let told = self.sessions.load(Ordering::Relaxed);
            assert!(Instant::now() < deadline, "{told} of {count}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn let_go(self) -> Link<HubClose, RelayClose> {
        self.letting_go.store(true, Ordering::Relaxed);
        self.held.join().unwrap()
    }
}

/// HOME-05 (A6) over real links: the 128 advertised sessions are each
/// connection's own. With 129 live sessions, a linked monitor is told of
/// 128, and so is a second monitor of the same hub home beside it.
#[test]
fn home_05_each_linked_monitor_is_advertised_its_own_128_sessions() {
    let relay = running();
    let (own, _) = relay.pair(relay.mint(), "laptop");
    let first = relay.watching(&own, 1);
    let second = relay.watching(&own, 2);
    relay.finds(0, 129);
    first.told(128);
    assert_eq!(
        second.sessions.load(Ordering::Relaxed),
        0,
        "its own discovery"
    );
    relay.finds(1, 129);
    second.told(128);
    assert_eq!(first.sessions.load(Ordering::Relaxed), 128);
    assert_eq!(second.let_go(), left());
    assert_eq!(first.let_go(), left());
}
