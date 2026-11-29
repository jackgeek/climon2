//! #504 and #505 (spec #488): the Pair and Fault layers of LOSS-01,
//! LOSS-02, LOSS-04, LOSS-05, LOSS-06, LOSS-07 and LOSS-09. A packaged hub monitor and a
//! packaged relay, real session daemons behind it, lose their link in each
//! way the on-path proxy, a stand-in relay or a kill can make: both ends
//! notice within 15 seconds, the relay leaves every session so none ends,
//! the hub monitor keeps its rows' history and redials by itself, and the
//! relay takes the hub monitor's new connection in place of a half-dead
//! one, and the hub monitor takes control back by itself only of the
//! selected session it controlled that nobody controls since.
//! Expectations come from the link loss (#198), authority (#197) and
//! keepalive (#477) resolutions.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::{Advertisement, Link, Next, RelayClose, RelayEnd, RelayRecord, Session};
use climon2_test_term::Terminal;
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use support::{
    Package, TIMEOUT,
    library::archive,
    pair::{
        RelayHome, host_name, hub_monitor, hub_monitor_in, hub_monitor_with, leave, links_file,
        lists, pair_piped, strip,
    },
    proxy::{Direction, Proxy},
    remote::*,
    stand_in::{Script, StandInRelay},
};

const RECONNECTING: &str = "Reconnecting...";

/// What a [`Cutting`] proxy drops: everything on one connection, or one
/// direction of it.
type Cut = Arc<Mutex<Option<(usize, Option<Direction>)>>>;

/// How a [`Cutting`] proxy is made.
type Made = fn(std::net::SocketAddr, Box<support::proxy::Tamper>) -> Proxy;

/// A proxy to `relay` that drops what the test names.
struct Cutting {
    proxy: Proxy,
    cut: Cut,
}

impl Cutting {
    fn new(relay: &RelayHome) -> Self {
        Self::made(relay, Proxy::tampering)
    }

    /// As [`Cutting::new`], but holding the relay's side of a connection
    /// open after the hub monitor closes its side.
    fn holding(relay: &RelayHome) -> Self {
        Self::made(relay, Proxy::holding)
    }

    fn made(relay: &RelayHome, proxy: Made) -> Self {
        let cut: Cut = Arc::default();
        let cutting = Arc::clone(&cut);
        let tamper = move |chunk: support::proxy::Chunk, bytes: &[u8]| {
            let dropped = match *cutting.lock().unwrap() {
                Some((connection, None)) => connection == chunk.connection,
                Some((connection, Some(direction))) => {
                    (connection, direction) == (chunk.connection, chunk.direction)
                }
                None => false,
            };
            [bytes.to_vec(), Vec::new()][usize::from(dropped)].clone()
        };
        Self {
            proxy: proxy(relay.listen(), Box::new(tamper)),
            cut,
        }
    }

    /// From now on drops `direction` of `connection`, or all of it.
    fn cut(&self, connection: usize, direction: Option<Direction>) {
        *self.cut.lock().unwrap() = Some((connection, direction));
    }
}

/// The keys of the hub monitors `relay` remembers.
fn remembered_keys(relay: &RelayHome) -> Vec<String> {
    let file = links_file(&relay.package, "hub-monitors.json").unwrap();
    let records = file["hub_monitors"].as_array().unwrap();
    let key = |record: &serde_json::Value| record["public_key"].as_str().unwrap().to_owned();
    records.iter().map(key).collect()
}

/// Escape, then a focus report, which settles the lone Escape at once.
const ESCAPE: &str = "\x1b\x1b[I";

/// Selects the one row titled `title` in `terminal`'s selector, until its
/// top row names it. An Enter the selector did not act on is tried again
/// from a fresh selector, closed with Escape first.
fn chosen(terminal: &mut Terminal, title: &str) {
    for _ in 0..5 {
        if terminal.screen().contains('╟') {
            terminal.send(ESCAPE).unwrap();
            hides(terminal, "╟");
        }
        enter(terminal, title);
        let settled = terminal.wait_for_screen(Duration::from_secs(3), |screen| {
            let top = screen.lines().next().unwrap_or_default();
            top.starts_with(title) && !screen.contains('╟')
        });
        if settled.is_ok() {
            return;
        }
    }
    panic!("{title} never chosen:\n{}", terminal.screen());
}

/// Waits until `terminal` no longer shows `text`.
fn hides(terminal: &mut Terminal, text: &str) {
    let gone = terminal.wait_for_screen(TIMEOUT, |screen| !screen.contains(text));
    assert!(gone.is_ok(), "{text:?} still shown:\n{}", terminal.screen());
}

/// How long `wait` takes.
fn timed(wait: impl FnOnce()) -> Duration {
    let started = Instant::now();
    wait();
    started.elapsed()
}

/// A silence noticed when the silence threshold says: at most 15 seconds
/// after the last unit heard, which came at most 5 seconds before the cut.
fn within_15_seconds(noticed: Duration) {
    let (least, most) = (Duration::from_secs(9), Duration::from_secs(17));
    assert!(
        noticed >= least && noticed <= most,
        "noticed after {noticed:?}"
    );
}

/// LOSS-01 and LOSS-05 at the Pair and Fault layers, with LOSS-09's
/// screen (K1-4, L8, U19-20): the proxy stops carrying the relay's bytes,
/// and the hub monitor, hearing nothing, loses the link within 15 seconds;
/// its session keeps its history read-only under `Reconnecting...`, and
/// what is typed meanwhile never arrives. The relay learns of it as the
/// connection closes, shows that it waits for the hub monitor, and takes
/// the redial. Then the proxy stops carrying the hub monitor's bytes and
/// the relay loses the link within 15 seconds. Neither drop forgets
/// anyone.
#[test]
fn loss_01_a_link_silent_one_way_is_lost_within_15_seconds_by_either_end() {
    let (hub, mut relay) = linked(&["yak"]);
    let remembered = remembered_keys(&relay);
    watched(&relay.package, "Alpha");
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = hub_monitor(&hub);
    lists(
        &mut monitor,
        &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
    );
    chosen(&mut monitor, "Alpha");
    shows(&mut monitor, "SIZE 29 120");
    let linked = format!(" Linked with {}", host_name());
    relay.wait_for(&linked);

    cutting.cut(0, Some(Direction::ToHub));
    within_15_seconds(timed(|| shows(&mut monitor, RECONNECTING)));
    assert!(monitor.screen().contains("SIZE 29 120"), "history kept");
    monitor.send("in the gap").unwrap();
    relay.wait_for(&format!(" Link lost, waiting for {}", host_name()));
    relay.wait_for(&linked);
    chosen(&mut monitor, "Alpha");
    hides(&mut monitor, RECONNECTING);

    cutting.cut(1, Some(Direction::ToRelay));
    let lost = format!(" Link lost, waiting for {}", host_name());
    within_15_seconds(timed(|| relay.wait_for(&lost)));
    shows(&mut monitor, RECONNECTING);
    relay.wait_for(&linked);
    let got = fs::read(relay.package.isolation.home().join("Alpha.got")).unwrap_or_default();
    assert!(!String::from_utf8_lossy(&got).contains("gap"), "{got:?}");
    assert_eq!(remembered_keys(&relay), remembered, "nobody is forgotten");
    assert_eq!(cutting.proxy.carried().len(), 3, "one redial after each");

    leave(monitor);
    finish(&relay.package);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}

/// Three sessions on the relay's machine that the hub monitor controls:
/// Alpha with a local attachment that had control, Beta with a local
/// monitor that had control, and Gamma, an ordinary session with no other
/// client.
struct Controlled {
    attach: Terminal,
    local: Terminal,
    ids: Vec<String>,
}

impl Controlled {
    fn new(relay: &RelayHome) -> Self {
        let alpha = watched(&relay.package, "Alpha");
        let beta = watched(&relay.package, "Beta");
        let gamma = ordinary(&relay.package, "Gamma");
        // The local monitor first, since its first selection may acquire
        // Alpha: the attachment then had control of Alpha last.
        let mut local = local_monitor(&relay.package);
        local.send("\x1ds").unwrap();
        lists(&mut local, &[&["Alpha"], &["Beta"], &["Gamma"], &[RELAYED]]);
        chosen(&mut local, "Beta");
        local.send("\x1b\x1b[I").unwrap();
        shows(&mut local, "SIZE 27 110");
        let mut attach = relay.package.command("c2");
        attach.args(["attach", &alpha]);
        let mut attach = Terminal::spawn(attach, 24, 80).unwrap();
        shows(&mut attach, "SIZE 24 80");
        Self {
            attach,
            local,
            ids: vec![alpha, beta, gamma],
        }
    }

    /// The hub monitor takes control of each, from whoever had it.
    fn taken_by(&mut self, monitor: &mut Terminal) {
        for title in ["Alpha", "Beta", "Gamma"] {
            chosen(monitor, title);
            shows(monitor, "SIZE 29 120");
        }
        shows(&mut self.attach, VIEWED_ELSEWHERE);
        shows(&mut self.local, VIEWED_ELSEWHERE);
    }

    /// Each has been left to its succession: control went back to the
    /// local attachment and to the local monitor, which show the session
    /// at their own sizes again, and every session runs on, Gamma with no
    /// client at all.
    fn left(&mut self, relay: &RelayHome) {
        shows(&mut self.attach, "SIZE 24 80");
        shows(&mut self.local, "SIZE 27 110");
        let listed = listed(&relay.package);
        for id in &self.ids {
            assert!(listed.contains(id), "{id} ended: {listed:?}");
        }
    }

    fn finish(mut self, relay: &RelayHome) {
        self.local.send("\x1dx").unwrap();
        assert_eq!(self.local.wait_exit(TIMEOUT).unwrap(), 0);
        finish(&relay.package);
        assert_eq!(self.attach.wait_exit(TIMEOUT).unwrap(), 0);
    }
}

/// The rows of a relay running Alpha, Beta and Gamma beside the session
/// its home started with, each connected.
fn running() -> [&'static [&'static str]; 4] {
    [
        &["Running", "yak", "Alpha"],
        &["Running", "yak", "Beta"],
        &["Running", "yak", "Gamma"],
        &["Idle", "yak", RELAYED],
    ]
}

/// LOSS-02 at the Pair and Fault layers (L1-3): however the link ends,
/// here lost to silence and then closed by a stopping hub monitor, the
/// relay leaves every session it holds for the hub monitor at once. No
/// session ends: control passes to the local attachment, the local
/// monitor's passive connection is promoted, and the ordinary session
/// with nobody else runs on detached, as it would not had the relay gone
/// without leaving. The relay holds no instance through the gap: each
/// stream ended with its link.
#[test]
fn loss_02_every_ending_leaves_each_session_to_its_succession() {
    let (hub, mut relay) = linked(&["yak"]);
    let mut controlled = Controlled::new(&relay);
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &running());
    controlled.taken_by(&mut monitor);

    cutting.cut(0, None);
    within_15_seconds(timed(|| {
        relay.wait_for(&format!(" Link lost, waiting for {}", host_name()));
    }));
    controlled.left(&relay);
    let log = logged(&relay.package, "relay-");
    let ended = log.matches("session stream ended").count();
    assert!(ended >= 4, "every stream ended with its link: {log}");

    relay.wait_for(&format!(" Linked with {}", host_name()));
    monitor.send("\x1ds").unwrap();
    lists(&mut monitor, &running());
    controlled.taken_by(&mut monitor);
    leave(monitor);
    controlled.left(&relay);

    controlled.finish(&relay);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}

/// LOSS-04 at the Pair and Fault layers (L6): a relay killed outright
/// leaves nothing. The ordinary session whose only participant it was
/// ends, as it does when a monitor is killed; the headless session and the
/// session with a local attachment are unaffected, the attachment taking
/// its session back.
#[test]
fn loss_04_a_killed_relay_ends_only_the_ordinary_session_it_alone_held() {
    let (hub, mut relay) = linked(&["yak"]);
    let alpha = watched(&relay.package, "Alpha");
    let headless = watched(&relay.package, "Beta");
    let gamma = ordinary(&relay.package, "Gamma");
    let mut attach = relay.package.command("c2");
    attach.args(["attach", &alpha]);
    let mut attach = Terminal::spawn(attach, 24, 80).unwrap();
    shows(&mut attach, "SIZE 24 80");
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &running());
    for title in ["Alpha", "Beta", "Gamma"] {
        chosen(&mut monitor, title);
        shows(&mut monitor, "SIZE 29 120");
    }
    shows(&mut attach, VIEWED_ELSEWHERE);

    relay.kill();
    shows(&mut attach, "SIZE 24 80");
    let deadline = Instant::now() + TIMEOUT;
    while listed(&relay.package).contains(&gamma) {
        assert!(Instant::now() < deadline, "the ordinary session ran on");
        thread::sleep(Duration::from_millis(50));
    }
    let listed = listed(&relay.package);
    assert!(
        listed.contains(&alpha) && listed.contains(&headless),
        "{listed:?}"
    );

    leave(monitor);
    finish(&relay.package);
    assert_eq!(attach.wait_exit(TIMEOUT).unwrap(), 0);
    relay.start_again();
    relay.stop();
    hub.assert_clean();
}

/// LOSS-07 at the Pair and Fault layers (K5-6): with the relay gone, every
/// redial fails, and the hub monitor dials again after 1, 2, 4 and then 4
/// seconds, its configured backoff with no jitter, from its own start
/// without end; once the relay is back it links by itself.
#[test]
fn loss_07_a_lost_relay_is_redialled_by_the_backoff_until_it_returns() {
    let (hub, mut relay) = linked(&["yak"]);
    let proxy = Proxy::faithful(relay.listen());
    readdress(&hub, &proxy.address().to_string());
    let retry = json!({"limits": {"retry":
        {"initial_ms": 1000, "cap_ms": 4000, "jitter_percent": 0}}});
    let mut monitor = hub_monitor_in(&hub, retry, &[]);
    lists(&mut monitor, &[&["Idle", "yak", RELAYED]]);
    relay.kill();
    let deadline = Instant::now() + Duration::from_secs(30);
    while proxy.accepted().len() < 6 {
        assert!(Instant::now() < deadline, "{:?}", proxy.accepted());
        thread::sleep(Duration::from_millis(50));
    }
    let accepted = proxy.accepted();
    let gaps: Vec<_> = accepted[1..6]
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .collect();
    for (gap, wait) in gaps.iter().zip([2, 4, 4, 4]) {
        let wait = Duration::from_secs(wait);
        let early = Duration::from_millis(50);
        assert!(
            *gap + early >= wait && *gap < wait + Duration::from_secs(1),
            "{gaps:?}"
        );
    }
    relay.start_again();
    lists(&mut monitor, &[&["Idle", "yak", RELAYED]]);

    leave(monitor);
    drop(proxy);
    relay.stop();
    hub.assert_clean();
}

/// The session the busy stand-in advertises on the hub monitor's first
/// link.
fn busy_session() -> Advertisement {
    let mut id = [0x7b; 16];
    id[6] = 0x40;
    id[8] = 0x80;
    Advertisement::Session(Session {
        id,
        encoding: 1,
        command: b"busy-cmd".to_vec(),
        arguments: Vec::new(),
        working_directory: b"/".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// A link the busy stand-in takes: once established it advertises
/// [`busy_session`], and it closes as busy once the hub monitor has sent
/// anything after that, as it does once it lists the session: then the
/// instant it closed is in `closed`.
fn closes_busy(closed: &Arc<Mutex<Option<Instant>>>) -> Script {
    let closed = Arc::clone(closed);
    let mut unsaid = Some(busy_session());
    Box::new(move |end: &mut RelayEnd| {
        let shut = closed.lock().unwrap().is_some();
        if shut || !matches!(end.link(), Link::Established(_)) {
            return Next::Wait;
        }
        if let Some(advertisement) = unsaid.take() {
            end.send(&RelayRecord::Advertisement(advertisement))
                .unwrap();
            return Next::Step;
        }
        if end.records().is_empty() {
            return Next::Wait;
        }
        end.close(RelayClose::Busy).unwrap();
        *closed.lock().unwrap() = Some(Instant::now());
        Next::Step
    })
}

/// The links' clock in a test build: the system's, moved on by the
/// milliseconds its hook's file holds.
struct LinkClock {
    hook: PathBuf,
    /// Each move: when it was made, and the milliseconds it moved the
    /// clock on by from then.
    moves: Vec<(Instant, u64)>,
}

impl LinkClock {
    /// The links' clock of `hook`, not moved yet.
    fn at(hook: PathBuf) -> Self {
        let clock = Self {
            hook,
            moves: Vec::new(),
        };
        clock.write(0);
        clock
    }

    /// Moves the links' clock on so that it reads `at` milliseconds after
    /// what it read at `from`.
    fn set(&mut self, from: Instant, at: u64) {
        let real = from.elapsed().as_millis() as u64;
        let moved = (self.offset(from) + at).checked_sub(real).unwrap();
        self.moves.push((Instant::now(), moved));
        self.write(moved);
    }

    /// The hook's file holds `moved`, all at once: a monitor never reads it
    /// half written.
    fn write(&self, moved: u64) {
        let written = self.hook.with_extension("new");
        fs::write(&written, moved.to_string()).unwrap();
        fs::rename(written, &self.hook).unwrap();
    }

    /// How far the clock was moved on at `instant`, in milliseconds.
    fn offset(&self, instant: Instant) -> u64 {
        let made = self.moves.iter().rev().find(|(made, _)| *made <= instant);
        made.map_or(0, |(_, moved)| *moved)
    }

    /// The time from `earlier` to `later` on the links' clock.
    fn between(&self, earlier: Instant, later: Instant) -> Duration {
        let moved = self.offset(later) - self.offset(earlier);
        later - earlier + Duration::from_millis(moved)
    }
}

/// In how many whole seconds the strip over the highlighted row says the
/// stand-in is dialled next, while it says the stand-in refused as busy and
/// is retried every minute.
fn next_attempt(screen: &str) -> Option<u64> {
    let said = strip(screen)?;
    let said = said.trim_end();
    let when = said.strip_prefix("○ stand-in: busy; retrying every minute, next attempt ")?;
    if when == "now" {
        return Some(0);
    }
    when.strip_prefix("in ")?.strip_suffix('s')?.parse().ok()
}

/// Waits until the strip says the next attempt comes in a number of
/// seconds that `wanted` takes, and returns when it did.
fn attempted(monitor: &mut Terminal, wanted: impl Fn(u64) -> bool) -> Instant {
    let said = |screen: &str| next_attempt(screen).is_some_and(&wanted);
    if monitor.wait_for_screen(TIMEOUT, said).is_err() {
        panic!("the strip never said so:\n{}", monitor.screen());
    }
    Instant::now()
}

/// The strip says a wait of a minute: at most 60 seconds, and seen within
/// 5 seconds of its start.
fn a_minute(seconds: u64) -> bool {
    (55..=60).contains(&seconds)
}

/// LOSS-07 at the Pair and Fault layers (K8), on the test build's clock
/// hook: a relay that closes its link as busy, then refuses every link as
/// busy, is dialled every 60 seconds, never sooner and with no growth.
/// Its row stays, on hold, and the strip over it says it is retried every
/// minute. The links' clock moves only once that strip says the hub
/// monitor waits its minute, never while a dial is under way: a dial's
/// opening waits on that clock too, and a clock moved on a minute during
/// it ends it as lost. Each wait is measured on the links' clock from the
/// refusal, which comes before the monitor starts its wait, and from the
/// strip's first saying so, which comes after. A release archive has no
/// hook, so there the scenario waits only in real time, within its 15
/// seconds: after the refusal the monitor does not redial on the backoff,
/// whose first delays are 1 and 2 seconds.
#[test]
fn loss_07_a_refusing_relay_is_redialled_every_60_seconds() {
    let hub = Package::new();
    let closed = Arc::new(Mutex::new(None));
    let closing = Arc::clone(&closed);
    let stand_in = StandInRelay::refusing_after(2, RelayClose::Busy, move || closes_busy(&closing));
    let proxy = Proxy::faithful(stand_in.address());
    let address = proxy.address().to_string();
    let output = pair_piped(&hub, &address, &format!("{}\n", stand_in.pin()), &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let hook = hub.isolation.home().join("link-clock");
    let mut clock = LinkClock::at(hook.clone());
    let retry = json!({"limits": {"retry": {"jitter_percent": 0}}});
    let hooked = [("CLIMON2_MONITOR_LINK_CLOCK", hook.to_str().unwrap())];
    let mut monitor = hub_monitor_in(&hub, retry, &hooked);
    let dialled = |count: usize| {
        let deadline = Instant::now() + TIMEOUT;
        while proxy.accepted().len() < count {
            assert!(Instant::now() < deadline, "{:?}", proxy.accepted());
            thread::sleep(Duration::from_millis(20));
        }
        proxy.accepted()[count - 1]
    };
    // The pairing, its first link and the monitor's first, which the
    // stand-in closes as busy once the monitor lists its session.
    lists(&mut monitor, &[&["stand-in", "busy-cmd"]]);
    monitor.send("busy-cmd").unwrap();
    lists(&mut monitor, &[&["On hold", "stand-in", "busy-cmd"]]);
    let mut seen = attempted(&mut monitor, a_minute);
    let mut refused = closed.lock().unwrap().unwrap();
    assert_eq!(proxy.accepted().len(), 3);
    if archive() {
        thread::sleep(Duration::from_secs(4));
        assert_eq!(proxy.accepted().len(), 3, "no redial on the backoff");
    } else {
        for count in 4..=6 {
            clock.set(refused, 60_000 - 1_500);
            attempted(&mut monitor, |seconds| seconds <= 5);
            thread::sleep(Duration::from_millis(500));
            clock.set(refused, 60_000 + 500);
            let redialled = dialled(count);
            let waited = clock.between(refused, redialled);
            assert!(waited >= Duration::from_secs(60), "sooner: {waited:?}");
            let waited = clock.between(seen, redialled);
            assert!(waited < Duration::from_secs(65), "later: {waited:?}");
            seen = attempted(&mut monitor, a_minute);
            refused = redialled;
        }
    }

    monitor.send("\x7f".repeat("busy-cmd".len())).unwrap();
    leave(monitor);
    drop(proxy);
    stand_in.finish();
    hub.assert_clean();
}

/// LOSS-09 at the Pair and Fault layers (U7): the on-path proxy stops
/// carrying the relay's bytes, and holds the relay's side of the old
/// connection open after the hub monitor, hearing nothing, has given it
/// up; the relay heard the hub monitor until then, so it still holds that
/// link. The hub monitor dials again, and the relay takes the new
/// connection in place of the old one, which it closes as superseded by
/// the hub monitor's own new connection, without ever saying it lost a
/// link.
#[test]
fn loss_09_a_new_connection_supersedes_a_half_dead_one() {
    let (hub, mut relay) = linked(&["yak"]);
    let cutting = Cutting::holding(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(&format!(" Linked with {}", host_name()));

    cutting.cut(0, Some(Direction::ToHub));
    let superseded = "hub monitor's link superseded by its own new connection";
    let deadline = Instant::now() + TIMEOUT;
    while !logged(&relay.package, "relay-").contains(superseded) {
        assert!(
            Instant::now() < deadline,
            "{}",
            logged(&relay.package, "relay-")
        );
        thread::sleep(Duration::from_millis(50));
    }
    assert!(!relay.screen().contains("Link lost"), "{}", relay.screen());

    leave(monitor);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}

/// The hub monitor's start of a non-controller placeholder: what a
/// selected session it does not control shows.
const PLACEHOLDER: &str = "This session is ";

/// A hub monitor that waits 5 seconds before each redial, so the gap is
/// long enough for what a test does in it.
fn gapped(hub: &support::Package) -> Terminal {
    let retry = json!({"limits": {"retry":
        {"initial_ms": 5000, "cap_ms": 5000, "jitter_percent": 0}}});
    hub_monitor_with(hub, retry)
}

/// Whether `c2 list` on `package`'s machine says session `id` has a
/// controller.
fn controlled(package: &support::Package, id: &str) -> bool {
    let sessions = package.list();
    let session = sessions
        .iter()
        .find(|session| session["session_id"] == id)
        .unwrap_or_else(|| panic!("{id} is listed: {sessions:?}"));
    session["state"]["controlled"] == true
}

/// Waits until session `id` on `package`'s machine has a controller, or
/// has none, as `wanted` says.
fn controlled_until(package: &support::Package, id: &str, wanted: bool) {
    let deadline = Instant::now() + TIMEOUT;
    while controlled(package, id) != wanted {
        assert!(Instant::now() < deadline, "{id} controlled is not {wanted}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// The link through `cutting`'s connection `connection` goes silent to
/// the hub monitor, which loses it and closes it; the relay leaves every
/// session at once, and `during` runs in the gap, given the relay's
/// machine, before the hub monitor's redial links again.
fn gap(
    relay: &mut RelayHome,
    monitor: &mut Terminal,
    cutting: &Cutting,
    connection: usize,
    during: impl FnOnce(&support::Package),
) {
    cutting.cut(connection, Some(Direction::ToHub));
    shows(monitor, RECONNECTING);
    relay.wait_for(&format!(" Link lost, waiting for {}", host_name()));
    during(&relay.package);
    relay.wait_for(&format!(" Linked with {}", host_name()));
    hides(monitor, RECONNECTING);
}

/// Waits two seconds, so whatever the hub monitor would do by itself
/// after the reconnect has been done.
fn settle() {
    thread::sleep(Duration::from_secs(2));
}

fn rows() -> [&'static [&'static str]; 3] {
    [
        &["Running", "yak", "Alpha"],
        &["Running", "yak", "Beta"],
        &["Idle", "yak", RELAYED],
    ]
}

/// LOSS-06 at the Pair and Fault layers (L9): the hub monitor controls
/// Beta, then Alpha, which stays selected. The link drops; the relay
/// leaves both, so neither has a controller. Once the link is back the
/// hub monitor takes control of Alpha again by itself, and not of Beta,
/// which was not selected. Then the link drops again and a local client
/// takes control of Alpha during the gap: after the reconnect the hub
/// monitor shows the placeholder, and the local client keeps control.
#[test]
fn loss_06_only_the_selected_session_nobody_took_is_taken_back() {
    let (hub, mut relay) = linked(&["yak"]);
    let alpha = watched(&relay.package, "Alpha");
    let beta = watched(&relay.package, "Beta");
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = gapped(&hub);
    lists(&mut monitor, &rows());
    for title in ["Beta", "Alpha"] {
        chosen(&mut monitor, title);
        shows(&mut monitor, "SIZE 29 120");
    }
    controlled_until(&relay.package, &alpha, true);
    controlled_until(&relay.package, &beta, true);

    gap(&mut relay, &mut monitor, &cutting, 0, |machine| {
        controlled_until(machine, &alpha, false);
        assert!(!controlled(machine, &beta));
    });
    controlled_until(&relay.package, &alpha, true);
    settle();
    assert!(!controlled(&relay.package, &beta), "Beta was not selected");
    assert!(
        !monitor.screen().contains(PLACEHOLDER),
        "{}",
        monitor.screen()
    );

    let mut attach = None;
    gap(&mut relay, &mut monitor, &cutting, 1, |machine| {
        controlled_until(machine, &alpha, false);
        let mut command = machine.command("c2");
        command.args(["attach", &alpha]);
        let mut local = Terminal::spawn(command, 24, 80).unwrap();
        shows(&mut local, "SIZE 24 80");
        attach = Some(local);
    });
    let mut attach = attach.unwrap();
    shows(&mut monitor, PLACEHOLDER);
    settle();
    assert!(
        monitor.screen().contains(PLACEHOLDER),
        "{}",
        monitor.screen()
    );
    assert!(
        !attach.screen().contains(VIEWED_ELSEWHERE),
        "{}",
        attach.screen()
    );
    assert!(controlled(&relay.package, &alpha), "the local client's");

    leave(monitor);
    finish(&relay.package);
    assert_eq!(attach.wait_exit(TIMEOUT).unwrap(), 0);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}

/// LOSS-06 at the Pair and Fault layers: a local client takes control of
/// Alpha from the hub monitor and holds it through the drop, then
/// detaches during the gap, so nobody controls Alpha at the reconnect.
/// The hub monitor, which was not its controller at the drop, shows the
/// placeholder and takes nothing.
#[test]
fn loss_06_a_session_not_controlled_at_the_drop_recovers_passively() {
    let (hub, mut relay) = linked(&["yak"]);
    let alpha = watched(&relay.package, "Alpha");
    watched(&relay.package, "Beta");
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = gapped(&hub);
    lists(&mut monitor, &rows());
    chosen(&mut monitor, "Alpha");
    shows(&mut monitor, "SIZE 29 120");
    let mut command = relay.package.command("c2");
    command.args(["attach", &alpha]);
    let mut local = Terminal::spawn(command, 24, 80).unwrap();
    shows(&mut local, "SIZE 24 80");
    shows(&mut monitor, PLACEHOLDER);

    gap(&mut relay, &mut monitor, &cutting, 0, |machine| {
        support::detach(&mut local, &alpha);
        controlled_until(machine, &alpha, false);
    });
    shows(&mut monitor, PLACEHOLDER);
    settle();
    assert!(
        monitor.screen().contains(PLACEHOLDER),
        "{}",
        monitor.screen()
    );
    assert!(!controlled(&relay.package, &alpha));

    leave(monitor);
    finish(&relay.package);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}
