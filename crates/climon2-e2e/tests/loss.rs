//! #504 and #505 (spec #488): the Pair and Fault layers of LOSS-01,
//! LOSS-02, LOSS-04, LOSS-05, LOSS-06, LOSS-07 and LOSS-09. A packaged hub monitor and a
//! packaged relay, real session daemons behind it, lose their link in each
//! way the on-path proxy, a stand-in relay or a kill can make: both ends
//! notice within 15 seconds, the relay leaves every session so none ends,
//! the hub monitor keeps its rows' history and redials by itself, and the
//! relay takes the hub monitor's new connection in place of a half-dead
//! one, and the hub monitor takes control back by itself only of the
//! selected session it controlled, whoever has controlled it since.
//! Expectations come from the link loss (#198), authority (#197) and
//! keepalive (#477) resolutions.
//!
//! The 15 seconds of silence, the backoff before a lost relay is dialled
//! again and the 60 seconds before a refusing relay is are not bounded in
//! real time, so no check of them fails on a slow machine. In a test build both ends' hook clocks stand still from
//! before each process starts ([`Clocks`]), and those times are checked to
//! the millisecond on them. A release archive has no hooks: there a loss is
//! only waited for, and its real-time bounds belong to the release-timing
//! suite (#1820).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::{Advertisement, Link, Next, RelayClose, RelayEnd, RelayRecord, Session};
use climon2_test_term::{Terminal, give_up, hook_clock::StillClock, release_timing};
use serde_json::json;
use std::{
    fs,
    sync::{Arc, Mutex},
};
use support::{
    Package,
    library::archive,
    pair::{
        RelayHome, disconnect, host_name, hub_monitor, hub_monitor_in, hub_size, leave, links_file,
        lists, pair, pair_piped, rename, says, strip, times,
    },
    proxy::{Direction, Proxy},
    remote::*,
    stand_in::{Script, StandInRelay},
};

/// The read-only history tab of a session whose relay is redialled.
const RECONNECTING: &str = "Link lost · Reconnecting... · read-only history";

/// The silence threshold of link revision 1.
const SILENCE: u64 = 15_000;
/// Further than any wait of the default backoff, whose cap is 8 seconds.
const PAST_BACKOFF: u64 = 30_000;

/// What a [`Cutting`] proxy drops: everything on one connection, or one
/// direction of it.
type Cut = Arc<Mutex<Option<(usize, Option<Direction>)>>>;

/// How a [`Cutting`] proxy is made.
type Made = fn(std::net::SocketAddr, Box<support::proxy::Tamper>) -> Proxy;

/// What a [`Cutting`] proxy keeps back rather than send on: one direction
/// of one connection, and what it kept of it so far.
type Kept = Arc<Mutex<Option<(usize, Direction, Vec<u8>)>>>;

/// A proxy to `relay` that drops what the test names, or keeps it back.
struct Cutting {
    proxy: Proxy,
    cut: Cut,
    kept: Kept,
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
        let (cut, kept) = (Cut::default(), Kept::default());
        let (cutting, keeping) = (Arc::clone(&cut), Arc::clone(&kept));
        // Drops what the test names, and keeps back what it names. Each
        // chunk it sends on it marks for the release-timing suite before it
        // sends it ([`took`]): an end hears a unit no sooner than that.
        let tamper = move |chunk: support::proxy::Chunk, bytes: &[u8]| {
            let dropped = match *cutting.lock().unwrap() {
                Some((connection, None)) => connection == chunk.connection,
                Some((connection, Some(direction))) => {
                    (connection, direction) == (chunk.connection, chunk.direction)
                }
                None => false,
            };
            if dropped {
                return Vec::new();
            }
            if let Some((connection, direction, back)) = &mut *keeping.lock().unwrap()
                && (*connection, *direction) == (chunk.connection, chunk.direction)
            {
                back.extend_from_slice(bytes);
                return Vec::new();
            }
            release_timing::mark(&took(chunk));
            bytes.to_vec()
        };
        Self {
            proxy: proxy(relay.listen(), Box::new(tamper)),
            cut,
            kept,
        }
    }

    /// From now on keeps back what `direction` of `connection` carries,
    /// until the test sends it late with [`Cutting::send_kept`].
    fn keep_back(&self, connection: usize, direction: Direction) {
        *self.kept.lock().unwrap() = Some((connection, direction, Vec::new()));
    }

    /// How many bytes the proxy has kept back so far.
    fn kept_back(&self) -> usize {
        let kept = self.kept.lock().unwrap();
        kept.as_ref().map_or(0, |kept| kept.2.len())
    }

    /// Sends on, late, what the proxy kept back, and keeps back no more.
    fn send_kept(&self) {
        // Held until all of it is sent, so nothing newer overtakes it.
        let mut kept = self.kept.lock().unwrap();
        let (connection, direction, bytes) = kept.take().expect("something kept back");
        self.proxy.inject(connection, direction, &bytes);
    }

    /// From now on drops `direction` of `connection`, or all of it.
    fn cut(&self, connection: usize, direction: Option<Direction>) {
        *self.cut.lock().unwrap() = Some((connection, direction));
    }
}

/// The release-timing mark of a chunk a [`Cutting`] proxy sends on:
/// `loss took`, its connection and its way, as `loss took 0 to hub`.
fn took(chunk: support::proxy::Chunk) -> String {
    let way = match chunk.direction {
        Direction::ToHub => "to hub",
        Direction::ToRelay => "to relay",
    };
    format!("loss took {} {way}", chunk.connection)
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

/// Selects the one row titled `title` in a freshly opened large sessions
/// drawer of `terminal`'s, any drawer already open closed with Escape
/// first, and waits until the drawer has closed and the top row names it.
/// [`enter`] presses Enter only once the drawer shows the row Running, and
/// Enter on a listed row always selects it, so the selection is waited
/// for, however long a loaded machine takes to draw it, and never pressed
/// again (#1162).
fn chosen(terminal: &mut Terminal, title: &str) {
    let open = |screen: &str| support::drawer::large(screen).is_some();
    if open(&terminal.screen()) {
        terminal.send(ESCAPE).unwrap();
        support::drawer::wait_closed(terminal);
    }
    enter(terminal, title);
    give_up::wait_for(&format!("{title} chosen"), || {
        let screen = terminal.screen();
        let top = screen.lines().next().unwrap_or_default();
        (support::names(top, title) && !open(&screen)).then_some(())
    });
}

/// Waits until `terminal` no longer shows `text`.
fn hides(terminal: &mut Terminal, text: &str) {
    let gone = terminal.wait_for_screen(|screen| !screen.contains(text));
    assert!(gone.is_ok(), "{text:?} still shown:\n{}", terminal.screen());
}

/// The hook clocks of a scenario's hub monitor and relay in a test build,
/// each standing still from before its process starts: from then on a
/// link's time passes only when the scenario sets a clock, so a link's
/// last unit was heard at exactly 0 and every wait on a clock is exact.
/// Against a release archive there are none, and time is real.
struct Clocks {
    hub: Option<StillClock>,
    relay: Option<StillClock>,
    _folder: tempfile::TempDir,
}

impl Clocks {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let still =
            |name: &str| (!archive()).then(|| StillClock::stopped(folder.path().join(name)));
        Self {
            hub: still("hub-clock"),
            relay: still("relay-clock"),
            _folder: folder,
        }
    }

    /// What names the hub monitor's links' clock to it: nothing against a
    /// release archive, which has no hook to read it.
    fn hub_hook(&self) -> Vec<(&str, &str)> {
        if archive() {
            return Vec::new();
        }
        hook("CLIMON2_MONITOR_LINK_CLOCK", self.hub.as_ref())
    }

    /// What names the relay's clock to it: nothing against a release
    /// archive.
    fn relay_hook(&self) -> Vec<(&str, &str)> {
        if archive() {
            return Vec::new();
        }
        hook("CLIMON2_RELAY_CLOCK", self.relay.as_ref())
    }
}

/// The hook variable `name` naming `clock`'s file, if there is a clock.
fn hook<'a>(name: &'a str, clock: Option<&'a StillClock>) -> Vec<(&'a str, &'a str)> {
    let file = clock.map(|clock| clock.file().to_str().unwrap());
    file.map(|file| (name, file)).into_iter().collect()
}

/// A relay that reads `clocks`' relay clock, and a hub paired with it that
/// knows it as `yak`.
fn linked_on(clocks: &Clocks) -> (Package, RelayHome) {
    let hub = Package::new();
    let mut relay = RelayHome::start_with(&clocks.relay_hook());
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    (hub, relay)
}

/// Waits, with give-up code, until what `log` gives holds `line`.
fn logs(log: impl Fn() -> String, line: &str) {
    give_up::wait_for(&format!("{line:?} logged"), || {
        log().contains(line).then_some(())
    });
}

/// What a test build's log says once a link's thread, with its clock
/// standing still `at` milliseconds past its origin, has evaluated the
/// timers of `what` and they have not run out (`hook_clock::kept`).
fn kept(what: &str, at: u64) -> String {
    format!("test hook: {what} kept at {at} ms on a clock standing still")
}

/// What a test build's log says once a link's thread, with its clock
/// standing still `at` milliseconds past its origin, has evaluated the
/// link's silence and kept it, having last heard a unit at `heard`
/// (`hook_clock::link_kept`).
fn kept_link(at: u64, heard: u64) -> String {
    format!("test hook: link kept at {at} ms, last heard at {heard} ms, on a clock standing still")
}

/// Waits, for minutes at most, until the screen `screen` gives shows `text`.
fn shows_at_last(screen: impl Fn() -> String, text: &str) {
    let reached = climon2_test_term::give_up::poll_for(|| (screen().contains(text)).then_some(()));
    assert!(reached.is_some(), "{text:?} never shown:\n{}", screen());
}

/// One end notices silence 15 seconds after it last heard a unit, and not
/// before: what `screen` gives shows `loss` then and not sooner. Gives
/// where the end's clock stands once it shows the loss.
///
/// In a test build the end's clock `clock` stands at 0 at the cut. The end
/// can still hear units sent before the cut once its clock has moved on
/// (#807): the proxy took them before it cut, and the end steps what
/// arrives at the reading its clock gives when it steps it. So the
/// scenario counts from the end's own word: its `link kept` line, written
/// only after a step at that very reading left the link established, says
/// the reading and when the link last heard a unit. Set 1 millisecond
/// short of 15 seconds after that, the end must keep the link, and
/// `before` runs once it has; set to 15 seconds after it, the end must
/// lose the link, unless its line at that reading says it heard a later
/// unit, from which the scenario counts again. A line that keeps the link
/// 15 seconds after the last unit it heard fails the scenario: 15 seconds
/// exactly is the bound the spec states. Each wait gives up after minutes.
///
/// A release archive has no hook, so there the scenario only waits, giving
/// up after minutes, for the loss to show, and the release-timing suite
/// holds that it showed no sooner than 15 seconds after the end can have
/// heard its last unit: the last chunk [`Cutting`] took that way, up to
/// the scenario's mark once it showed (#1820).
fn notices_silence(
    clock: Option<&StillClock>,
    log: impl Fn() -> String,
    screen: impl Fn() -> String,
    loss: &str,
    before: impl FnMut(),
) -> u64 {
    notices_silence_after(0, clock, log, screen, loss, before)
}

/// As [`notices_silence`], with the end's clock standing at `at` at the
/// cut, where it heard its last unit before it: a link the end dialled
/// again once its clock had moved on.
fn notices_silence_after(
    at: u64,
    clock: Option<&StillClock>,
    log: impl Fn() -> String,
    screen: impl Fn() -> String,
    loss: &str,
    mut before: impl FnMut(),
) -> u64 {
    let Some(clock) = clock else {
        shows_at_last(screen, loss);
        return at;
    };
    let mut last = at;
    loop {
        let short = last + SILENCE - 1;
        clock.set(short);
        let heard = found(|| last_heard(&log(), short), &log);
        if heard > last {
            last = heard;
            continue;
        }
        before();
        assert!(
            !screen().contains(loss),
            "lost before the silence threshold"
        );
        let silent = last + SILENCE;
        clock.set(silent);
        let shown = || screen().contains(loss);
        let Some(heard) = found(
            || {
                shown()
                    .then_some(None)
                    .or_else(|| last_heard(&log(), silent).map(Some))
            },
            &screen,
        ) else {
            return silent;
        };
        assert!(
            heard > last,
            "kept {SILENCE} ms after the last unit, at {last} ms"
        );
        last = heard;
    }
}

/// When the link last heard a unit, as the last line in `log` that says
/// it kept the link at `at` says.
fn last_heard(log: &str, at: u64) -> Option<u64> {
    let said = format!("test hook: link kept at {at} ms, last heard at ");
    let (_, rest) = log.rsplit_once(&said)?;
    rest.split(' ').next()?.parse().ok()
}

/// Waits, for minutes at most, until `find` finds something, and gives
/// it; on giving up, shows what `evidence` gives.
fn found<T>(find: impl Fn() -> Option<T>, evidence: impl Fn() -> String) -> T {
    climon2_test_term::give_up::until(|gave_up| {
        if let Some(found) = find() {
            return Some(found);
        }
        assert!(!gave_up, "never came:\n{}", evidence());
        None
    })
}

/// The hub monitor, whose link ended with its links' clock standing at
/// `at`, dials again. In a test build its backoff waits on that clock, so
/// the scenario moves it past the wait, once the log shows that the
/// monitor waits: moved sooner, the wait would start from the new reading.
/// Gives where the clock stands now.
fn redials(clock: Option<&StillClock>, hub: &Package, at: u64) -> u64 {
    let Some(clock) = clock else {
        return at;
    };
    logs(|| logged(hub, "monitor"), &kept("redial wait", at));
    clock.set(at + PAST_BACKOFF);
    at + PAST_BACKOFF
}

/// LOSS-01 and LOSS-05 at the Pair and Fault layers, with LOSS-09's
/// screen (K1-4, L8, U19-20): the proxy stops carrying the relay's bytes,
/// and the hub monitor, hearing nothing, loses the link within 15 seconds;
/// its session keeps its history read-only, the control slot saying so,
/// under the tab `Link lost · Reconnecting... · read-only history`, and
/// what is typed meanwhile never arrives. The relay learns of it as the
/// connection closes, shows that it waits for the hub monitor, and takes
/// the redial. Then the proxy stops carrying the hub monitor's bytes and
/// the relay loses the link within 15 seconds. Neither drop forgets
/// anyone. Each end's 15 seconds are held as [`notices_silence`] says.
#[test]
fn loss_01_a_link_silent_one_way_is_lost_within_15_seconds_by_either_end() {
    let clocks = Clocks::new();
    let (hub, mut relay) = linked_on(&clocks);
    let remembered = remembered_keys(&relay);
    watched(&relay.package, "Alpha");
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = hub_monitor_in(&hub, json!({}), &clocks.hub_hook());
    lists(
        &mut monitor,
        &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
    );
    chosen(&mut monitor, "Alpha");
    shows(&mut monitor, &hub_size());
    let linked = format!(" Linked with {}", host_name());
    relay.wait_for(&linked);

    // The proxy refuses the redial until the test has seen both ends in
    // the gap: a redial takes about a second, and a screen that lasts a
    // second can be gone before a slow machine looks.
    cutting.proxy.refuse(true);
    cutting.cut(0, Some(Direction::ToHub));
    let at = notices_silence(
        clocks.hub.as_ref(),
        || logged(&hub, "monitor"),
        || monitor.screen(),
        RECONNECTING,
        || {},
    );
    release_timing::mark("loss-01 hub lost");
    assert!(monitor.screen().contains(&hub_size()), "history kept");
    assert!(monitor.row(0).contains(" Read-only "), "{}", monitor.row(0));
    monitor.send("in the gap").unwrap();
    let lost = format!(" Link lost, waiting for {}", host_name());
    relay.wait_for(&lost);
    cutting.proxy.refuse(false);
    let at = redials(clocks.hub.as_ref(), &hub, at);
    relay.wait_for(&linked);
    chosen(&mut monitor, "Alpha");
    hides(&mut monitor, RECONNECTING);

    cutting.proxy.refuse(true);
    cutting.cut(1, Some(Direction::ToRelay));
    notices_silence(
        clocks.relay.as_ref(),
        || logged(&relay.package, "relay-"),
        || relay.screen(),
        &lost,
        || {},
    );
    release_timing::mark("loss-01 relay lost");
    shows(&mut monitor, RECONNECTING);
    cutting.proxy.refuse(false);
    redials(clocks.hub.as_ref(), &hub, at);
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

/// SEL-07 (Monitor), LOSS-05 and REC-02 (#1483): a session the hub monitor
/// showed keeps its history read-only once its user disconnects its relay,
/// under a tab that says it is not reconnecting and why, the control slot
/// reading `Read-only` and the error slot naming the relay and the reason.
#[test]
fn sel_07_a_disconnected_relays_history_says_it_is_not_reconnecting() {
    let clocks = Clocks::new();
    let (hub, relay) = linked_on(&clocks);
    watched(&relay.package, "Alpha");
    let mut monitor = hub_monitor_in(&hub, json!({}), &clocks.hub_hook());
    lists(
        &mut monitor,
        &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
    );
    chosen(&mut monitor, "Alpha");
    shows(&mut monitor, &hub_size());
    disconnect(&hub, 0, true);
    let tab = " Disconnected · Not reconnecting: yak: disconnected · read-only history ";
    shows(&mut monitor, tab);
    let screen = monitor.screen();
    let lines: Vec<_> = screen.lines().collect();
    assert!(lines[1].starts_with(tab), "{screen}");
    assert!(lines[2].starts_with(&hub_size()), "history kept: {screen}");
    for slot in ["Disconnected", "Read-only", "yak: disconnected"] {
        assert!(lines[0].contains(slot), "{slot}: {screen}");
    }
    leave(monitor);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// #807: units the hub monitor sent before the cut that the relay hears
/// only once its clock has moved on are units heard then, and the relay
/// loses the link 15 seconds after the last of them, not 15 seconds after
/// the cut. The proxy keeps back what the hub monitor sends, then cuts
/// that way, and sends what it kept once the relay has kept the link at
/// 14.999 seconds. In a test build only: it needs the relay's clock.
#[test]
fn loss_01_units_sent_before_the_cut_and_heard_late_move_the_silence_on() {
    if archive() {
        return;
    }
    let clocks = Clocks::new();
    let (hub, mut relay) = linked_on(&clocks);
    watched(&relay.package, "Alpha");
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = hub_monitor_in(&hub, json!({}), &clocks.hub_hook());
    lists(
        &mut monitor,
        &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
    );
    chosen(&mut monitor, "Alpha");
    shows(&mut monitor, &hub_size());
    // Keys typed before the restoration is ready are discarded.
    shows(&mut monitor, "Controlling");
    relay.wait_for(&format!(" Linked with {}", host_name()));

    cutting.proxy.refuse(true);
    cutting.keep_back(0, Direction::ToRelay);
    monitor.send("late").unwrap();
    let reached = climon2_test_term::give_up::poll_for(|| (cutting.kept_back() != 0).then_some(()));
    assert!(reached.is_some(), "the hub monitor sent nothing");
    cutting.cut(0, Some(Direction::ToRelay));
    let lost = format!(" Link lost, waiting for {}", host_name());
    let late = kept_link(SILENCE - 1, SILENCE - 1);
    let mut kept_back = true;
    let at = notices_silence(
        clocks.relay.as_ref(),
        || logged(&relay.package, "relay-"),
        || relay.screen(),
        &lost,
        || {
            if std::mem::take(&mut kept_back) {
                cutting.send_kept();
                logs(|| logged(&relay.package, "relay-"), &late);
            }
        },
    );
    assert_eq!(at, 2 * SILENCE - 1, "lost 15 seconds after the late units");

    // The relay closing the link reaches the hub monitor a moment later.
    // A monitor left before then sends its Leave on a link that ends under
    // it, and fails its exit as the lifecycle says it must (#1006), so the
    // test leaves only once the hub monitor has lost the link too.
    shows(&mut monitor, RECONNECTING);
    leave(monitor);
    finish(&relay.package);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}

/// Three sessions on the relay's machine: Alpha with a local attachment
/// that had control, Beta, a kept session, and Gamma, an ordinary session
/// with no other client. The hub monitor controls the one it shows, and
/// has yielded the others (ADR 0019, #1312).
struct Controlled {
    attach: Terminal,
    ids: Vec<String>,
}

impl Controlled {
    fn new(relay: &RelayHome) -> Self {
        let alpha = watched(&relay.package, "Alpha");
        let beta = watched(&relay.package, "Beta");
        let gamma = ordinary(&relay.package, "Gamma");
        let mut attach = relay.package.command("c2");
        attach.args(["attach", &alpha]);
        let mut attach = Terminal::spawn(attach, 24, 80).unwrap();
        shows(&mut attach, "SIZE 24 80");
        Self {
            attach,
            ids: vec![alpha, beta, gamma],
        }
    }

    /// The hub monitor takes control of Alpha from its local attachment.
    fn alpha_taken_by(&mut self, monitor: &mut Terminal) {
        chosen(monitor, "Alpha");
        shows(monitor, &hub_size());
        shows(&mut self.attach, VIEWED_ELSEWHERE);
    }

    /// Every session runs on, and Alpha's local attachment has control
    /// again and shows the session at its own size.
    fn left(&mut self, relay: &RelayHome) {
        shows(&mut self.attach, "SIZE 24 80");
        self.all_run(relay);
    }

    fn all_run(&self, relay: &RelayHome) {
        let listed = listed(&relay.package);
        for id in &self.ids {
            assert!(listed.contains(id), "{id} ended: {listed:?}");
        }
    }

    fn finish(mut self, relay: &RelayHome) {
        finish(&relay.package);
        assert_eq!(self.attach.wait_exit().unwrap(), 0);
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

/// LOSS-02 at the Pair and Fault layers (L1-3; ADR 0019, #1312): however
/// the link ends, here lost to silence and then closed by a stopping hub
/// monitor, the relay leaves every session it holds for the hub monitor at
/// once, and no session ends. The hub monitor controls only the session it
/// shows: Alpha when the link is lost, whose local attachment has control
/// again afterwards, and Gamma, the ordinary session with nobody else,
/// when the hub monitor stops, which runs on detached, as it would not had
/// the relay gone without leaving. The relay holds no instance through the
/// gap: each stream ended with its link.
#[test]
fn loss_02_every_ending_leaves_each_session_to_its_succession() {
    let clocks = Clocks::new();
    let (hub, mut relay) = linked_on(&clocks);
    let mut controlled = Controlled::new(&relay);
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = hub_monitor_in(&hub, json!({}), &clocks.hub_hook());
    lists(&mut monitor, &running());
    controlled.alpha_taken_by(&mut monitor);

    // The proxy refuses the redial until the test has seen what the relay
    // did with its sessions while the link was down. In a test build the
    // hub monitor's clock stands still too, so it is the relay that ends
    // the link, as [`notices_silence`] says.
    cutting.proxy.refuse(true);
    cutting.cut(0, None);
    let lost = format!(" Link lost, waiting for {}", host_name());
    notices_silence(
        clocks.relay.as_ref(),
        // Either end may notice first: once the hub monitor has, it closes
        // the connection, and the relay shows the loss.
        || logged(&relay.package, "relay-"),
        || relay.screen(),
        &lost,
        || {},
    );
    release_timing::mark("loss-02 relay lost");
    controlled.left(&relay);
    // Every stream ended with its link. The relay logs a stream's end only
    // once its client's run has returned, which can come after the session
    // has passed control on: the succession above says nothing about the
    // log, so the test waits for it (#1075).
    says(&relay.package, "relay-", "session stream ended", 4);
    cutting.proxy.refuse(false);
    redials(clocks.hub.as_ref(), &hub, 0);

    relay.wait_for(&format!(" Linked with {}", host_name()));
    monitor.send("\x07").unwrap();
    lists(&mut monitor, &running());
    chosen(&mut monitor, "Gamma");
    shows(&mut monitor, &hub_size());
    controlled_until(&relay.package, &controlled.ids[2], true);
    leave(monitor);
    says(&relay.package, "relay-", "session stream ended", 8);
    // Gamma, which only the hub monitor had open, has no controller any
    // more and runs on with the others.
    controlled_until(&relay.package, &controlled.ids[2], false);
    controlled.all_run(&relay);

    controlled.finish(&relay);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}

/// LOSS-04 at the Pair and Fault layers (L6): a relay killed outright
/// leaves nothing. The ordinary session whose only participant it was
/// ends, as it does when a monitor is killed; the kept session and the
/// session with a local attachment are unaffected, the attachment taking
/// its session back. An ordinary session the hub monitor had yielded runs
/// on (ADR 0019).
#[test]
fn loss_04_a_killed_relay_ends_only_the_ordinary_session_it_alone_held() {
    let (hub, mut relay) = linked(&["yak"]);
    let alpha = watched(&relay.package, "Alpha");
    let kept = watched(&relay.package, "Beta");
    let gamma = ordinary(&relay.package, "Gamma");
    let mut attach = relay.package.command("c2");
    attach.args(["attach", &alpha]);
    let mut attach = Terminal::spawn(attach, 24, 80).unwrap();
    shows(&mut attach, "SIZE 24 80");
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &running());
    // The hub monitor controls only what it shows (ADR 0019, #1312), so
    // the relay is killed twice: while it shows Alpha, having yielded
    // Beta and Gamma, and then while it shows Gamma.
    for title in ["Beta", "Gamma", "Alpha"] {
        chosen(&mut monitor, title);
        shows(&mut monitor, &hub_size());
    }
    shows(&mut attach, VIEWED_ELSEWHERE);
    controlled_until(&relay.package, &gamma, false);

    relay.kill();
    shows(&mut attach, "SIZE 24 80");
    let all = listed(&relay.package);
    assert!(
        all.contains(&alpha) && all.contains(&kept) && all.contains(&gamma),
        "a yielded ordinary session runs on: {all:?}"
    );

    relay.start_again();
    monitor.send("\x07").unwrap();
    lists(&mut monitor, &running());
    chosen(&mut monitor, "Gamma");
    shows(&mut monitor, &hub_size());
    controlled_until(&relay.package, &gamma, true);
    relay.kill();
    let reached = climon2_test_term::give_up::poll_for(|| {
        (!listed(&relay.package).contains(&gamma)).then_some(())
    });
    assert!(reached.is_some(), "the ordinary session ran on");
    let listed = listed(&relay.package);
    assert!(
        listed.contains(&alpha) && listed.contains(&kept),
        "{listed:?}"
    );

    leave(monitor);
    finish(&relay.package);
    assert_eq!(attach.wait_exit().unwrap(), 0);
    relay.start_again();
    relay.stop();
    hub.assert_clean();
}

/// LOSS-07 at the Pair layer, the harness's side (#1821): a hub monitor
/// may redial a relay started again, and link, before the test first looks
/// at the relay's screen, so its Listening screen is gone by then. The
/// relay starting again still holds, and the hub monitor lists its session
/// again. The pause holds the test until the relay shows the link, as a
/// loaded machine may.
#[test]
fn loss_07_a_relay_redialled_before_the_test_looks_has_started_again() {
    let (hub, mut relay) = linked(&["yak"]);
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["Idle", "yak", RELAYED]]);
    relay.kill();
    lists(&mut monitor, &[&["Link lost", "yak", RELAYED]]);
    relay.start_again_after(|terminal| {
        terminal.wait_for_text(" Linked with ").unwrap();
    });
    lists(&mut monitor, &[&["Idle", "yak", RELAYED]]);

    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// Waits, with give-up code, until `proxy` has accepted `count` dials.
fn dialled(proxy: &Proxy, count: usize) {
    give_up::wait_for(&format!("{count} dials accepted"), || {
        (proxy.accepted().len() >= count).then_some(())
    });
}

/// Moves the hub monitor's links' `clock` to `at`, where the monitor's
/// next dial is due, having held that it does not dial a millisecond
/// sooner: then waits for that dial, the `dials`th the proxy accepts, and
/// for the monitor to take its failure and wait again at `at`.
///
/// The link's thread writes its `redial wait kept` line at `at - 1` only
/// when it has compared that very reading with the moment of the next dial
/// and found it not yet come. A monitor that dialled at that reading
/// writes the line too, once it waits for the dial after, but only after
/// the proxy accepted its dial: so the proxy has accepted none by then.
/// The line at `at` shows that the monitor took this dial's failure, so the
/// clock is never moved before the next wait starts from `at`.
fn redials_at(hub: &Package, proxy: &Proxy, clock: &StillClock, (dials, at): (usize, u64)) {
    clock.set(at - 1);
    logs(|| logged(hub, "monitor"), &kept("redial wait", at - 1));
    assert_eq!(proxy.accepted().len(), dials - 1, "sooner than {at} ms");
    clock.set(at);
    dialled(proxy, dials);
    logs(|| logged(hub, "monitor"), &kept("redial wait", at));
}

/// LOSS-07 at the Pair and Fault layers (K5-6): with the relay gone, every
/// redial fails, and the hub monitor dials again after 1, 2, 4 and then 4
/// seconds, its configured backoff with no jitter, from its own start
/// without end; once the relay is back it links by itself.
///
/// In a test build the hub monitor's links' clock stands still from before
/// the monitor starts, so the loss comes at 0 and each wait is exact: the
/// monitor dials at 1, 3, 7, 11 and 15 seconds of that clock and never a
/// millisecond sooner (#1456). A release archive has no hook, so there the
/// scenario waits, giving up only after minutes, for the five redials.
#[test]
fn loss_07_a_lost_relay_is_redialled_by_the_backoff_until_it_returns() {
    let clocks = Clocks::new();
    let (hub, mut relay) = linked(&["yak"]);
    let proxy = Proxy::faithful(relay.listen());
    readdress(&hub, &proxy.address().to_string());
    let retry = json!({"limits": {"retry":
        {"initial_ms": 1000, "cap_ms": 4000, "jitter_percent": 0}}});
    let mut monitor = hub_monitor_in(&hub, retry, &clocks.hub_hook());
    lists(&mut monitor, &[&["Idle", "yak", RELAYED]]);
    relay.kill();
    match &clocks.hub {
        Some(clock) => {
            // The monitor took the loss at 0 and waits for its first redial.
            logs(|| logged(&hub, "monitor"), &kept("redial wait", 0));
            for dial in [(2, 1_000), (3, 3_000), (4, 7_000), (5, 11_000), (6, 15_000)] {
                redials_at(&hub, &proxy, clock, dial);
            }
            relay.start_again();
            clock.set(19_000);
        }
        None => {
            dialled(&proxy, 6);
            relay.start_again();
        }
    }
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
/// stand-in sets `closed`.
fn closes_busy(closed: &Arc<Mutex<bool>>) -> Script {
    let closed = Arc::clone(closed);
    let mut unsaid = Some(busy_session());
    Box::new(move |end: &mut RelayEnd| {
        let shut = *closed.lock().unwrap();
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
        *closed.lock().unwrap() = true;
        Next::Step
    })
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
/// seconds that `wanted` takes.
fn attempted(monitor: &mut Terminal, wanted: impl Fn(u64) -> bool) {
    let said = |screen: &str| next_attempt(screen).is_some_and(&wanted);
    if monitor.wait_for_screen(said).is_err() {
        panic!("the strip never said so:\n{}", monitor.screen());
    }
}

/// The strip says a wait of a minute: at most 60 seconds, and seen within
/// 5 seconds of its start.
fn a_minute(seconds: u64) -> bool {
    (55..=60).contains(&seconds)
}

/// LOSS-07 at the Pair and Fault layers (K8): a relay that closes its link
/// as busy, then refuses every link as busy, is dialled every 60 seconds,
/// never sooner and with no growth. Its row stays, on hold, and the strip
/// over it says it is retried every minute.
///
/// In a test build the hub monitor's links' clock stands still from before
/// the monitor starts, so the refusal comes at 0 and each wait is exact.
/// With the clock 1 millisecond short of the minute the monitor must not
/// dial. Its log shows that it did not: the link's thread writes its
/// `redial wait kept` line only when it has compared that very reading
/// with the moment of the next dial and found it not yet come. A monitor
/// that dialled at that reading writes the line too, once it waits for
/// the dial after, but only after the proxy accepted its dial: so the
/// scenario also holds that the proxy has accepted none by then. With the
/// clock at the minute it must dial; the wait for that gives up after
/// minutes. Further minutes go the same way, so the wait does not grow:
/// each starts once the log shows the monitor waiting at the minute it
/// dialled, so the clock is never moved before it took the refusal.
/// 60 seconds exactly is the bound the spec states.
///
/// A release archive has no hook, so there the scenario holds only the
/// refusal and its strip; that the monitor does not redial on the backoff
/// is held in real time by the release-timing suite, which holds the
/// scenario 4 seconds once it has seen the refusal (#1820).
#[test]
fn loss_07_a_refusing_relay_is_redialled_every_60_seconds() {
    let hub = Package::new();
    let closed = Arc::new(Mutex::new(false));
    let closing = Arc::clone(&closed);
    let stand_in = StandInRelay::refusing_after(2, RelayClose::Busy, move || closes_busy(&closing));
    let proxy = Proxy::faithful(stand_in.address());
    let address = proxy.address().to_string();
    let output = pair_piped(&hub, &address, &format!("{}\n", stand_in.pin()), &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let clocks = Clocks::new();
    let retry = json!({"limits": {"retry": {"jitter_percent": 0}}});
    let mut monitor = hub_monitor_in(&hub, retry, &clocks.hub_hook());
    // The pairing, its first link and the monitor's first, which the
    // stand-in closes as busy once the monitor lists its session.
    lists(&mut monitor, &[&["stand-in", "busy-cmd"]]);
    monitor.send("busy-cmd").unwrap();
    lists(&mut monitor, &[&["On hold", "stand-in", "busy-cmd"]]);
    attempted(&mut monitor, a_minute);
    assert!(*closed.lock().unwrap(), "the stand-in closed as busy");
    assert_eq!(proxy.accepted().len(), 3);
    // Against a release archive the scenario holds only the refusal, and,
    // when the release-timing suite runs it, that 4 seconds on the monitor
    // has not redialled on the backoff, whose first delays are 1 and 2
    // seconds (#1820).
    if archive() {
        release_timing::hold("loss-07 refused");
        assert_eq!(proxy.accepted().len(), 3, "no redial on the backoff");
    }
    if let Some(clock) = &clocks.hub {
        for dial in [(4, 60_000), (5, 120_000), (6, 180_000)] {
            // The monitor took this refusal at the minute and waits for the
            // next one (#956): the strip can still show the last refusal's
            // wait, and a clock moved before the monitor took this one
            // would start its wait from there.
            redials_at(&hub, &proxy, clock, dial);
            attempted(&mut monitor, a_minute);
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
    let clocks = Clocks::new();
    let (hub, mut relay) = linked_on(&clocks);
    let cutting = Cutting::holding(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = hub_monitor_in(&hub, json!({}), &clocks.hub_hook());
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(&format!(" Linked with {}", host_name()));

    cutting.cut(0, Some(Direction::ToHub));
    // In a test build the hub monitor's clock, standing still, is moved to
    // the silence threshold past the last unit it heard, which can be a
    // unit the proxy took before the cut and the hub monitor steps after
    // the clock moved (#807, #865), and then past its redial wait; the
    // relay's stands still throughout, so the relay never finds the link
    // silent. Against a release archive both run in real time.
    if let Some(clock) = &clocks.hub {
        let log = || logged(&hub, "monitor");
        let at = notices_silence(Some(clock), log, log, REDIAL_WAITS, || {});
        redials(Some(clock), &hub, at);
    }
    let superseded = "hub monitor's link superseded by its own new connection";
    logs(|| logged(&relay.package, "relay-"), superseded);
    assert!(!relay.screen().contains("Link lost"), "{}", relay.screen());

    leave(monitor);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}

/// The start of what a test build's hub monitor logs once it waits to
/// redial a relay whose link it lost ([`kept`]): it never waits before.
const REDIAL_WAITS: &str = "test hook: redial wait kept at ";

/// The hub monitor's start of a take control screen: what a
/// selected session it does not control shows.
const TAKE_CONTROL_SCREEN: &str = "This session is ";

/// A hub monitor that waits 5 seconds before each redial, reading
/// `clocks`' hub clock.
fn gapped(hub: &support::Package, clocks: &Clocks) -> Terminal {
    let retry = json!({"limits": {"retry":
        {"initial_ms": 5000, "cap_ms": 5000, "jitter_percent": 0}}});
    hub_monitor_in(hub, retry, &clocks.hub_hook())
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
    let reached =
        climon2_test_term::give_up::poll_for(|| (controlled(package, id) == wanted).then_some(()));
    assert!(reached.is_some(), "{id} controlled is not {wanted}");
}

/// The link through `cutting`'s connection `connection` goes silent to
/// the hub monitor, which loses it and closes it; the relay leaves every
/// session at once, and `during` runs in the gap, given the relay's
/// machine, before the hub monitor's redial links again: the proxy
/// refuses every redial until `during` has returned. In a test build the
/// hub monitor's clock stands at `at`, where it heard the link's last
/// unit before the cut; it is moved to the silence threshold past the last
/// unit the hub monitor says it heard, which can be a unit the proxy took
/// before the cut and the hub monitor steps after the clock moved (#807,
/// #992), as [`notices_silence`] says, and past the redial wait once
/// `during` has run. Gives where that clock stands afterwards.
fn gap(
    (clocks, at): (&Clocks, u64),
    (hub, relay): (&Package, &mut RelayHome),
    monitor: &mut Terminal,
    (cutting, connection): (&Cutting, usize),
    during: impl FnOnce(&support::Package),
) -> u64 {
    cutting.proxy.refuse(true);
    cutting.cut(connection, Some(Direction::ToHub));
    let at = notices_silence_after(
        at,
        clocks.hub.as_ref(),
        || logged(hub, "monitor"),
        || monitor.screen(),
        RECONNECTING,
        || {},
    );
    release_timing::mark("loss gap hub lost");
    relay.wait_for(&format!(" Link lost, waiting for {}", host_name()));
    during(&relay.package);
    cutting.proxy.refuse(false);
    let at = redials(clocks.hub.as_ref(), hub, at);
    relay.wait_for(&format!(" Linked with {}", host_name()));
    hides(monitor, RECONNECTING);
    at
}

fn rows() -> [&'static [&'static str]; 3] {
    [
        &["Running", "yak", "Alpha"],
        &["Running", "yak", "Beta"],
        &["Idle", "yak", RELAYED],
    ]
}

/// LOSS-06 at the Pair and Fault layers (L9): the hub monitor controls
/// Beta, then Alpha, which stays selected, and yields Beta as it leaves
/// it. The link drops; the relay leaves both, so neither has a controller. Once the link is back the
/// hub monitor takes control of Alpha again by itself, and not of Beta,
/// which was not selected. Then the link drops again and a local client
/// takes control of Alpha during the gap: after the reconnect the hub
/// monitor, which shows Alpha, takes control of it again all the same
/// (owner decision, 2026-12-22), and the local client shows that the
/// session is viewed elsewhere.
#[test]
fn loss_06_only_the_selected_session_is_taken_back_whoever_took_it() {
    let clocks = Clocks::new();
    let (hub, mut relay) = linked_on(&clocks);
    let alpha = watched(&relay.package, "Alpha");
    let beta = watched(&relay.package, "Beta");
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = gapped(&hub, &clocks);
    lists(&mut monitor, &rows());
    for title in ["Beta", "Alpha"] {
        chosen(&mut monitor, title);
        shows(&mut monitor, &hub_size());
    }
    controlled_until(&relay.package, &alpha, true);
    // Beta was yielded when the hub monitor came to show Alpha (#1312).
    controlled_until(&relay.package, &beta, false);

    let at = gap(
        (&clocks, 0),
        (&hub, &mut relay),
        &mut monitor,
        (&cutting, 0),
        |machine| {
            controlled_until(machine, &alpha, false);
            assert!(!controlled(machine, &beta));
        },
    );
    // The hub monitor takes back at most the one session selected at the
    // drop, once, as its new client opens (`reacquire.rs`): with Alpha taken
    // back, nothing else is taken by itself.
    controlled_until(&relay.package, &alpha, true);
    assert!(!controlled(&relay.package, &beta), "Beta was not selected");
    assert!(
        !monitor.screen().contains(TAKE_CONTROL_SCREEN),
        "{}",
        monitor.screen()
    );

    let mut attach = None;
    gap(
        (&clocks, at),
        (&hub, &mut relay),
        &mut monitor,
        (&cutting, 1),
        |machine| {
            controlled_until(machine, &alpha, false);
            let mut command = machine.command("c2");
            command.args(["attach", &alpha]);
            let mut local = Terminal::spawn(command, 24, 80).unwrap();
            shows(&mut local, "SIZE 24 80");
            attach = Some(local);
        },
    );
    let mut attach = attach.unwrap();
    // The hub monitor takes Alpha back from the local client, as Alpha's
    // new client opens.
    shows(&mut attach, VIEWED_ELSEWHERE);
    shows(&mut monitor, &hub_size());
    assert!(
        !monitor.screen().contains(TAKE_CONTROL_SCREEN),
        "{}",
        monitor.screen()
    );
    assert!(controlled(&relay.package, &alpha), "the hub monitor's");

    leave(monitor);
    finish(&relay.package);
    assert_eq!(attach.wait_exit().unwrap(), 0);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}

/// `c2 attach` to the [`watched`] session `id` on `package`'s machine, once
/// it shows the session at its own size: it took control of it.
fn attached(package: &Package, id: &str) -> Terminal {
    let mut command = package.command("c2");
    command.args(["attach", id]);
    let mut local = Terminal::spawn(command, 24, 80).unwrap();
    shows(&mut local, "SIZE 24 80");
    local
}

/// The order the scenario below must not leave open (#2379): the hub
/// monitor shows and controls Alpha already when its user presses Enter on
/// it, so its screen says nothing of that request, which the proxy keeps
/// back. A local client that takes control meanwhile loses it once the
/// request arrives, as the last takeover wins. A key typed after the Enter
/// arrives only once the request has ([`settled`]): a local client that
/// takes control then keeps it. In a test build only: on clocks that move,
/// the relay would find a link silent whose units are kept back too long.
#[test]
fn loss_06_an_enter_still_on_its_way_takes_control_as_it_arrives() {
    if archive() {
        return;
    }
    let clocks = Clocks::new();
    let (hub, relay) = linked_on(&clocks);
    let alpha = watched(&relay.package, "Alpha");
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = hub_monitor_in(&hub, json!({}), &clocks.hub_hook());
    lists(
        &mut monitor,
        &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
    );
    chosen(&mut monitor, "Alpha");
    settled(
        &relay.package,
        &mut monitor,
        ("Alpha", &hub_size()),
        ("a", b"a"),
    );

    let enter_kept_back = |monitor: &mut Terminal| {
        cutting.keep_back(0, Direction::ToRelay);
        chosen(monitor, "Alpha");
        shows(monitor, &hub_size());
        give_up::wait_for("the Enter's request kept back", || {
            (cutting.kept_back() != 0).then_some(())
        });
    };
    enter_kept_back(&mut monitor);
    let mut local = attached(&relay.package, &alpha);
    shows(&mut monitor, VIEWED_ELSEWHERE);
    cutting.send_kept();
    shows(&mut local, VIEWED_ELSEWHERE);
    shows(&mut monitor, &hub_size());
    shows(&mut monitor, "   Controlling");

    enter_kept_back(&mut monitor);
    monitor.send("b").unwrap();
    received_by(&relay.package, "Alpha", b"a");
    cutting.send_kept();
    received_by(&relay.package, "Alpha", b"ab");
    local.send(TAKE_CONTROL).unwrap();
    shows(&mut local, "SIZE 24 80");
    shows(&mut monitor, VIEWED_ELSEWHERE);
    past_restoration(&relay.package, &mut local, "Alpha", "LIVE-local");
    local.send("c").unwrap();
    received_by(&relay.package, "Alpha", b"abc");

    leave(monitor);
    finish(&relay.package);
    assert_eq!(local.wait_exit().unwrap(), 0);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}

/// LOSS-06 at the Pair and Fault layers: a local client takes control of
/// Alpha from the hub monitor and holds it through the drop, then
/// detaches during the gap, so nobody controls Alpha at the reconnect.
/// The hub monitor, which was not its controller at the drop, shows the
/// take control screen and takes nothing.
#[test]
fn loss_06_a_session_not_controlled_at_the_drop_recovers_passively() {
    let clocks = Clocks::new();
    let (hub, mut relay) = linked_on(&clocks);
    let alpha = watched(&relay.package, "Alpha");
    watched(&relay.package, "Beta");
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = gapped(&hub, &clocks);
    lists(&mut monitor, &rows());
    chosen(&mut monitor, "Alpha");
    settled(
        &relay.package,
        &mut monitor,
        ("Alpha", &hub_size()),
        ("k", b"k"),
    );
    let mut local = attached(&relay.package, &alpha);
    shows(&mut monitor, TAKE_CONTROL_SCREEN);

    gap(
        (&clocks, 0),
        (&hub, &mut relay),
        &mut monitor,
        (&cutting, 0),
        |machine| {
            support::detach(&mut local, &alpha);
            controlled_until(machine, &alpha, false);
        },
    );
    // As in the scenario above, the take control screen once the new client is
    // open says that nothing is taken by itself.
    shows(&mut monitor, TAKE_CONTROL_SCREEN);
    assert!(
        monitor.screen().contains(TAKE_CONTROL_SCREEN),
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

/// What the relay logs for each session it yields as its link ends.
const YIELDED: &str = "session yielded as its link ended";

/// LOSS-02 at the Pair and Fault layers (ADR 0019, #1312): a local
/// monitor on the relay's machine shows Beta, so its connection to Alpha
/// is a passive one, and the hub monitor controls Alpha. The link drops.
/// The relay yields Alpha, once, before it leaves it, and Alpha has no
/// controller through the gap. Once the link is back, the hub monitor
/// takes control of Alpha again, which it shows.
///
/// A Leave alone would promote the local monitor's passive connection,
/// which that monitor would yield at once (CTL-04), so the session has no
/// controller afterwards either way. What tells the two apart here is the
/// relay's record of its Yield; that a Yield promotes nobody is the
/// session daemon's rule, and that the relay leaves only once its Yield is
/// answered is proven at the Relay layer (`streams.rs`, `tests::parting`).
#[test]
fn loss_02_a_relay_yields_the_session_it_controls_before_it_leaves_it() {
    let clocks = Clocks::new();
    let (hub, mut relay) = linked_on(&clocks);
    let alpha = watched(&relay.package, "Alpha");
    let beta = watched(&relay.package, "Beta");
    let mut local = local_monitor(&relay.package);
    local.send("\x07").unwrap();
    lists(&mut local, &[&["Alpha"], &["Beta"], &[RELAYED]]);
    chosen(&mut local, "Beta");
    local.send("\x1b\x1b[I").unwrap();
    shows(&mut local, "SIZE 27 110");
    controlled_until(&relay.package, &alpha, false);
    let cutting = Cutting::new(&relay);
    readdress(&hub, &cutting.proxy.address().to_string());
    let mut monitor = gapped(&hub, &clocks);
    lists(&mut monitor, &rows());
    chosen(&mut monitor, "Alpha");
    shows(&mut monitor, &hub_size());
    controlled_until(&relay.package, &alpha, true);

    gap(
        (&clocks, 0),
        (&hub, &mut relay),
        &mut monitor,
        (&cutting, 0),
        |machine| {
            says(machine, "relay-", YIELDED, 1);
            // Every stream ended, so the relay has left Alpha.
            says(machine, "relay-", "session stream ended", 3);
            controlled_until(machine, &alpha, false);
            assert!(controlled(machine, &beta), "the local monitor's");
        },
    );
    controlled_until(&relay.package, &alpha, true);
    shows(&mut monitor, &hub_size());
    assert_eq!(times(&relay.package, "relay-", YIELDED), 1);

    leave(monitor);
    local.send("\x1dx").unwrap();
    assert_eq!(local.wait_exit().unwrap(), 0);
    finish(&relay.package);
    drop(cutting);
    relay.stop();
    hub.assert_clean();
}
