//! #2400 (TLK-05, HOST-03 and HOST-04) at the Pair and Fault layers: when a
//! packaged hub monitor dials a relay, and who it links with, stay its own
//! to decide whatever the relay's plugin says. The plugin is the plugin
//! stand-in as a real program, and what its candidates lead to is a real
//! relay, a link peer stand-in or nothing of climon2's. The backoff runs on
//! the links' clock, which stands still until the scenario moves it, with
//! no jitter; a release archive has no such clock, and there it runs out in
//! real time and only what does not turn on the time is held.
use super::*;
use climon2_test_term::hook_clock::StillClock;
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
};
use support::{
    pair::{pair_piped, times},
    stand_in::StandInRelay,
};

impl Paired {
    /// The hub's monitor, whose backoff goes 1, 2, 4 and then 8 seconds.
    fn monitor_without_jitter(&self) -> Terminal {
        let retry = json!({"initial_ms": 1000, "cap_ms": 8000, "jitter_percent": 0});
        let limits = json!({"limits": {"retry": retry}});
        hub_monitor_in(&self.hub, limits, &self.still.monitor())
    }

    /// The plugin offers `addresses` at every pass.
    fn offers(&self, addresses: &[String]) {
        let offered = Resolve::Candidates(candidates(addresses));
        self.stand_in.next(Behaviour::exact().resolving(offered));
    }

    /// Waits until the hub waited to dial its relay again at `at`
    /// milliseconds on the links' clock.
    fn waits_at(&self, at: u64) {
        let waits = format!("test hook: redial wait kept at {at} ms on a clock standing still");
        says(&self.hub, "monitor", &waits, 1);
    }

    /// Holds that the hub's wait to dial its relay again, which began at
    /// `from` milliseconds on `clock`, takes `wait` and not a millisecond
    /// less: `run` is asked for the `next`th time only then.
    fn waits_out(&self, clock: &StillClock, run: &Run, (from, wait): (u64, u64), next: usize) {
        self.waits_at(from);
        clock.set(from + wait - 1);
        self.waits_at(from + wait - 1);
        assert_eq!(resolves(run).len(), next - 1, "{wait} ms after {from}");
        clock.set(from + wait);
        asked(run, next);
    }
}

/// An address that is nobody's relay. It takes every dial, reads what the
/// hub sends first and answers with `answer`; it then holds the connection
/// until the hub leaves it. Each dial is told to the receiver once it has
/// been read from: the hub has begun its deadline by then.
fn stranger(answer: &'static [u8]) -> (String, mpsc::Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tell, told) = mpsc::channel();
    let serve = move |mut dial: TcpStream, tell: mpsc::Sender<()>| {
        let mut read = [0; 1024];
        if dial.read(&mut read).is_ok_and(|read| read > 0) {
            let _ = tell.send(());
            let _ = dial.write_all(answer);
        }
        while dial.read(&mut read).is_ok_and(|read| read > 0) {}
    };
    thread::spawn(move || {
        for dial in listener.incoming().flatten() {
            let tell = tell.clone();
            thread::spawn(move || serve(dial, tell));
        }
    });
    (address, told)
}

/// Waits for the next dial a [`stranger`] tells of.
fn dialled(dials: &mpsc::Receiver<()>) {
    give_up::wait_for("a dial of an address that is nobody's relay", || {
        dials.try_recv().ok()
    });
}

/// How long, in milliseconds, the hub waits for a peer that says nothing at
/// all: the link's bound on the opening reply.
const SILENT: u64 = 10_000;

/// What a peer that is no relay answers with.
const GARBAGE: &[u8] = &[0xa5; 256];

/// A link peer stand-in that is a relay in every way but its key: it was
/// paired with another hub, which `other` is the home of.
fn another_relay(other: &Package) -> StandInRelay {
    let relay = StandInRelay::advertising(Vec::new());
    let address = relay.address().to_string();
    let output = pair_piped(other, &address, &format!("{}\n", relay.pin()), &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    relay
}

/// TLK-05 at the Pair and Fault layers (R10-12): the four candidates of a
/// pass refuse, answer with garbage, hold another relay's key and never
/// speak. Each moves the pass to the next, in the plugin's order, and the
/// whole pass counts once on the relay's backoff: the waits after two such
/// passes are 1 and 2 seconds.
#[test]
fn tlk_05_a_pass_whose_every_candidate_fails_counts_once_on_the_backoff() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let other = Package::new();
    let (refusing, wrong) = (Refusing::bind(), another_relay(&other));
    let paired_with = wrong.dials();
    let ((garbling, garbled), (silent, unanswered)) = (stranger(GARBAGE), stranger(&[]));
    paired.offers(&[
        refusing.address().to_string(),
        garbling,
        wrong.address().to_string(),
        silent,
    ]);
    let monitor = paired.monitor_without_jitter();
    let run = paired.stand_in.wait_for_run(1);
    let mut at = 0;
    for (pass, wait) in [(1, 1_000), (2, 2_000)] {
        dialled(&garbled);
        dialled(&unanswered);
        assert_eq!(wrong.dials(), paired_with + pass);
        assert_eq!(resolves(&run).len(), pass);
        if let Some(clock) = paired.still.monitor_clock() {
            clock.set(at + SILENT);
            paired.waits_out(clock, &run, (at + SILENT, wait), pass + 1);
        }
        at += SILENT + wait;
    }
    assert_eq!(times(&paired.hub, "monitor", "relay linked"), 0);
    paired.finish(monitor);
    wrong.finish();
    other.assert_clean();
}

/// TLK-05 at the Pair layer (R13, K8): the first candidate leads to the
/// paired relay, which another hub's monitor is linked to, so it answers
/// busy. That ends the pass at once, and the candidate after it, which
/// leads there too, is never dialled. The relay is asked about again only a
/// minute later.
#[test]
fn tlk_05_the_relays_own_answer_ends_the_pass_and_sets_the_slow_pace() {
    let mut paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let other = Package::new();
    let pin = paired.relay.mint();
    let relay = paired.relay.listen().to_string();
    let output = pair_piped(&other, &relay, &format!("{pin}\n"), &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    rename(&other, &["yak"]);
    let theirs = StillLinks::new(&other);
    let mut linked = hub_monitor_in(&other, json!({}), &theirs.monitor());
    lists(&mut linked, &[&["Idle", "yak", RELAYED]]);

    let next = Proxy::faithful(paired.relay.listen());
    paired.offers(&[relay, next.address().to_string()]);
    let monitor = paired.monitor_without_jitter();
    let run = paired.stand_in.wait_for_run(1);
    says(&paired.hub, "monitor", "why=\"busy\"", 1);
    if let Some(clock) = paired.still.monitor_clock() {
        paired.waits_out(clock, &run, (0, 60_000), 2);
    }
    assert_eq!(next.accepted(), Vec::<usize>::new());
    leave(linked);
    drop(next);
    paired.finish(monitor);
    other.assert_clean();
}

/// Every file of the hub's link store, as text.
fn store(hub: &Package) -> String {
    let files = fs::read_dir(links(hub)).unwrap();
    let paths = files.map(|file| file.unwrap().path());
    let read = |path| String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned();
    paths.filter(|path| path.is_file()).map(read).collect()
}

/// HOST-03 at the Pair and Fault layers (T14, T19, R12): a candidate leads
/// to a link peer stand-in with a key of its own, and the plugin claims, in
/// fields the contract does not have, that the relay there is verified and
/// what its key is. The handshake with the pinned key refuses it. Nothing
/// is pinned or stored, and the pass moves on: to nothing at first, and in
/// the next pass to the paired relay, which links.
#[test]
fn host_03_a_plugins_word_verifies_nothing_and_stores_nothing() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let other = Package::new();
    let (wrong, last) = (
        another_relay(&other),
        Proxy::faithful(paired.relay.listen()),
    );
    let paired_with = wrong.dials();
    let identity = wrong.identity();
    let key: String = identity
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let silent = Behaviour::exact().resolving(Resolve::Silent);
    paired.stand_in.next(silent);
    let before = paired.record_file();
    let mut monitor = paired.monitor_without_jitter();
    let run = paired.stand_in.wait_for_run(1);
    // Answers the `count`th question with `addresses`, and the claims.
    let claims = |count: usize, addresses: &[String]| {
        let mut offered = candidates(addresses);
        for candidate in offered.as_array_mut().unwrap() {
            candidate["verified"] = json!(true);
            candidate["relay_public_key"] = json!(key);
        }
        let id = &asked(&run, count)["id"];
        run.send(&json!({"jsonrpc": "2.0", "id": id, "result": {
            "candidates": offered, "verified": true, "paired": true,
            "relay_public_key": key}}));
    };
    let refusing = Refusing::bind();
    claims(
        1,
        &[wrong.address().to_string(), refusing.address().to_string()],
    );
    if let Some(clock) = paired.still.monitor_clock() {
        paired.waits_out(clock, &run, (0, 1_000), 2);
    }
    asked(&run, 2);
    assert_eq!(wrong.dials(), paired_with + 1);
    assert_eq!(times(&paired.hub, "monitor", "relay linked"), 0);
    assert_eq!(paired.record_file(), before);
    assert!(!holds(&store(&paired.hub), &key), "a key was stored");

    claims(
        2,
        &[wrong.address().to_string(), last.address().to_string()],
    );
    paired.linked(&mut monitor);
    assert_eq!((wrong.dials(), last.accepted().len()), (paired_with + 2, 1));
    let pinned = &paired.record_file()["relays"][0]["relay_public_key"];
    assert_eq!(pinned, &before["relays"][0]["relay_public_key"]);
    assert!(!holds(&store(&paired.hub), &key), "a key was stored");
    drop(last);
    paired.finish(monitor);
    wrong.finish();
    other.assert_clean();
}

/// A plugin that says `ready` without end and reports another address with
/// each hundred, until it is dropped.
struct Flood {
    over: Arc<AtomicBool>,
    /// How many hundreds its host has taken.
    said: Arc<AtomicUsize>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Flood {
    fn of(run: Run) -> Self {
        let (over, said) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicUsize::new(0)),
        );
        let (ends, counted) = (Arc::clone(&over), Arc::clone(&said));
        let ready = json!({"jsonrpc": "2.0", "method": "ready"});
        let hundred = format!("{ready}\n").repeat(100);
        let thread = thread::spawn(move || {
            while !ends.load(Ordering::SeqCst) {
                let turn = counted.fetch_add(1, Ordering::SeqCst);
                let state = json!({"jsonrpc": "2.0", "method": "state", "params": {
                    "state": "up", "addresses": [{"host": format!("host-{turn}"), "port": 7222}]}});
                run.say(format!("{hundred}{state}\n").as_bytes());
            }
        });
        Self {
            over,
            said,
            thread: Some(thread),
        }
    }

    /// Waits until the plugin has written more than its pipe and what one
    /// read takes can hold since this was called: its host read some of it.
    fn goes_on(&self) {
        let from = self.said.load(Ordering::SeqCst);
        give_up::wait_for("the flood to go on", || {
            (self.said.load(Ordering::SeqCst) > from + 40).then_some(())
        });
    }
}

impl Drop for Flood {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        let ended = self.thread.take().unwrap().join();
        assert!(ended.is_ok() || thread::panicking(), "the flood broke off");
    }
}

/// HOST-04 at the Fault layer (T19, R6): the plugin's candidate never
/// answers, and the plugin says `ready` without end and keeps changing the
/// address it reports. The candidate keeps its 10 seconds, and nothing else
/// is asked or dialled meanwhile.
#[test]
fn host_04_a_flood_of_ready_cuts_no_dial_short() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let (silent, unanswered) = stranger(&[]);
    paired.offers(&[silent]);
    let monitor = paired.monitor_without_jitter();
    let run = paired.stand_in.wait_for_run(1);
    dialled(&unanswered);
    let flood = Flood::of(paired.stand_in.wait_for_run(1));
    flood.goes_on();
    if let Some(clock) = paired.still.monitor_clock() {
        clock.set(SILENT - 1);
        flood.goes_on();
        assert_eq!(resolves(&run).len(), 1);
        assert!(unanswered.try_recv().is_err(), "dialled twice at once");
        clock.set(SILENT);
        asked(&run, 2);
    }
    drop(flood);
    paired.finish(monitor);
}

/// HOST-04 at the Fault layer (T19, R15): the same flood while every pass
/// fails as it begins. In 15 seconds the backoff alone makes 5 passes: at
/// 0, 1, 3, 7 and 15 seconds. The flood brings no more than one beside each.
/// When exactly each comes is the Host layer's to hold: how soon the
/// monitor reads the flood decides here which of them come.
#[test]
fn host_04_a_flood_of_ready_starts_no_dial_storm() {
    let paired = Paired::new();
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let refusing = Refusing::bind();
    paired.offers(&[refusing.address().to_string()]);
    let monitor = paired.monitor_without_jitter();
    let run = paired.stand_in.wait_for_run(1);
    asked(&run, 1);
    let flood = Flood::of(paired.stand_in.wait_for_run(1));
    // The first wait, of a second, is skipped.
    asked(&run, 2);
    if let Some(clock) = paired.still.monitor_clock() {
        for second in 1..=15 {
            clock.set(second * 1_000);
            // The first skipped wait is over now, so the next is skipped.
            if second == 1 {
                asked(&run, 3);
            }
            flood.goes_on();
        }
        let passes = resolves(&run).len();
        assert!(passes <= 10, "{passes} passes in 15 seconds");
    }
    drop(flood);
    paired.finish(monitor);
}
