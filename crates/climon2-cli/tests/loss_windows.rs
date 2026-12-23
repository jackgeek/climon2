//! The Pair and Fault layers of LOSS-01, LOSS-02, LOSS-04, LOSS-05,
//! LOSS-07 and LOSS-09 on Windows (#550; spec #488). A packaged hub monitor
//! and a packaged relay, real session daemons behind it, lose their link in
//! each way the on-path proxy, a stand-in relay or `TerminateProcess` can
//! make, under the Windows Terminal model: both ends notice within 15
//! seconds, the relay leaves every session so none ends, the hub monitor
//! keeps its rows' history and redials by itself, and the relay takes the
//! hub monitor's new connection in place of a half-dead one. Expectations
//! are the Unix suite's (`climon2-e2e`'s `loss`).
//!
//! No check here bounds real elapsed time from above, so none fails on a
//! slow machine. In a test build both ends' hook clocks stand still from
//! before each process starts ([`Clocks`]), and the 15 seconds of silence
//! and the 60 seconds before a refusing relay is dialled again are checked
//! to the millisecond on those clocks. A release archive has no hooks:
//! there each check only waits for the loss or the redial, and the
//! release-timing suite holds, between the marks the scenarios set, that it
//! came no sooner than it may and that the backoff's redials came on time
//! (`xtask/src/release_timing/bounds.rs`, #1820).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    Advertisement, Link, Next, RelayClose, RelayEnd, RelayRecord, Session,
    proxy::{Chunk, Direction, Proxy},
    stand_in::{Script, StandInRelay},
};
use climon2_test_term::{HostModel, Terminal, hook_clock::StillClock, release_timing};
use serde_json::{Value, json};
use std::{
    env, fs,
    sync::{Arc, Mutex},
};
use support::{
    drawer,
    hub::{Hub, escape, hub_size, lists, names, strip},
    pair::{RELAYED, RelayHome, host_name, links_file, logged, outside},
    remote::*,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
const RECONNECTING: &str = "Reconnecting...";

/// The silence threshold of link revision 1.
const SILENCE: u64 = 15_000;
/// Further than any wait of the default backoff, whose cap is 8 seconds.
const PAST_BACKOFF: u64 = 30_000;

/// Whether the binaries under test are a release archive's, which have no
/// test hooks.
fn archive() -> bool {
    env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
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

    /// What names the hub monitor's links' clock to it.
    fn hub_hook(&self) -> Vec<(&str, &str)> {
        hook("CLIMON2_MONITOR_LINK_CLOCK", self.hub.as_ref())
    }

    /// What names the relay's clock to it.
    fn relay_hook(&self) -> Vec<(&str, &str)> {
        hook("CLIMON2_RELAY_CLOCK", self.relay.as_ref())
    }
}

/// The hook variable `name` naming `clock`'s file, if there is a clock.
fn hook<'a>(name: &'a str, clock: Option<&'a StillClock>) -> Vec<(&'a str, &'a str)> {
    let file = clock.map(|clock| clock.file().to_str().unwrap());
    file.map(|file| (name, file)).into_iter().collect()
}

/// Waits until what `log` gives holds `line`.
fn logs(log: impl Fn() -> String, line: &str) {
    let reached = climon2_test_term::give_up::poll_for(|| (log().contains(line)).then_some(()));
    assert!(
        reached.is_some(),
        "never logged {line:?}. The monitor and the relay under test must have \
             their test hooks: build them with `cargo test --locked -p \
             climon2-monitor-tui -p climon2-relay --no-run`. `cargo build -p` builds \
             them without hooks.\n{}",
        support::evidence()
    );
}

/// What a test build's log says once a link's thread, with its clock
/// standing still `at` milliseconds past its origin, has evaluated the
/// timers of `what` and they have not run out (`hook_clock::kept`).
fn kept(what: &str, at: u64) -> String {
    format!("test hook: {what} kept at {at} ms on a clock standing still")
}

/// When the link last heard a unit, as the last line in `log` that says a
/// link's thread kept the link at `at` milliseconds past its clock's
/// origin says (`hook_clock::link_kept`).
fn last_heard(log: &str, at: u64) -> Option<u64> {
    let said = format!("test hook: link kept at {at} ms, last heard at ");
    let (_, rest) = log.rsplit_once(&said)?;
    rest.split(' ').next()?.parse().ok()
}

/// Waits, for minutes at most, until `find` finds something, and gives
/// it; on giving up, shows what `evidence` gives and the logs.
fn found<T>(find: impl Fn() -> Option<T>, evidence: impl Fn() -> String) -> T {
    climon2_test_term::give_up::until(|gave_up| {
        if let Some(found) = find() {
            return Some(found);
        }
        assert!(
            !gave_up,
            "never came:\n{}\nLOGS:\n{}",
            evidence(),
            support::evidence()
        );
        None
    })
}

/// One end notices silence 15 seconds after it last heard a unit, and not
/// before: what `screen` gives shows `loss` then and not sooner. Gives
/// where the end's clock stands once it shows the loss.
///
/// In a test build the end's clock `clock` stands at 0 at the cut. The end
/// can still hear units sent before the cut once its clock has moved on
/// (#807): the proxy took them before it cut, and the end steps what
/// arrives at the reading its clock gives when it steps it. So the
/// scenario counts from the end's own word: the link code's step ends a
/// link that has been silent too long, and the end writes its `link kept`
/// line, which says the reading and when the link last heard a unit, only
/// after a step it made at that very reading left the link established.
/// Set 1 millisecond short of 15 seconds after that, the end must keep the
/// link, and the scenario holds that it still shows the link; set to 15
/// seconds after it, the end must lose the link, unless its line at that
/// reading says it heard a later unit, from which the scenario counts
/// again. A line that keeps the link 15 seconds after the last unit it
/// heard fails the scenario: 15 seconds exactly is the tightest bound the
/// spec states. Each wait gives up after minutes.
///
/// A release archive has no hook, so there the scenario only waits,
/// giving up after minutes, until the loss shows, and the release-timing
/// suite holds that it showed no sooner than 15 seconds after the end can
/// have heard its last unit: when the proxy last took a chunk to send on
/// its way ([`dropping`]), up to the scenario's mark once it showed. It
/// counts from there and not from the cut, since an end that was slow
/// before the cut heard its last unit long before it (#1820).
fn notices_silence(
    clock: Option<&StillClock>,
    log: impl Fn() -> String,
    screen: impl Fn() -> String,
    loss: &str,
) -> u64 {
    let Some(clock) = clock else {
        shows_at_last(screen, loss);
        return 0;
    };
    let mut last = 0;
    loop {
        let short = last + SILENCE - 1;
        clock.set(short);
        let heard = found(|| last_heard(&log(), short), &log);
        if heard > last {
            last = heard;
            continue;
        }
        assert!(
            !screen().contains(loss),
            "lost before the silence threshold"
        );
        let silent = last + SILENCE;
        clock.set(silent);
        let shown = || screen().contains(loss);
        let kept = || last_heard(&log(), silent);
        let Some(heard) = found(
            || shown().then_some(None).or_else(|| kept().map(Some)),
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

/// The hub monitor, whose link ended with its links' clock standing at
/// `at`, dials again. In a test build its backoff waits on that clock, so
/// the scenario moves it past the wait, once the log shows that the
/// monitor waits: moved sooner, the wait would start from the new reading.
/// Gives where the clock stands now.
fn redials(clock: Option<&StillClock>, hub: &Hub, at: u64) -> u64 {
    let Some(clock) = clock else {
        return at;
    };
    logs(|| hub.general_logs(), &kept("redial wait", at));
    clock.set(at + PAST_BACKOFF);
    at + PAST_BACKOFF
}

/// A relay, and a hub with the monitor settings `monitor`, paired with it
/// and knowing it as `yak`; the relay reads `clocks`' relay clock.
fn linked_on(clocks: &Clocks, monitor: Value) -> Option<(Hub, RelayHome)> {
    let relay = RelayHome::start_hooked(MODEL, &clocks.relay_hook())?;
    paired(relay, monitor)
}

/// A relay, and a hub with the monitor settings `monitor`, paired with it
/// and knowing it as `yak`.
fn linked(monitor: Value) -> Option<(Hub, RelayHome)> {
    paired(RelayHome::start(MODEL)?, monitor)
}

/// `relay`, and a hub with the monitor settings `monitor`, paired with it
/// and knowing it as `yak`.
fn paired(mut relay: RelayHome, monitor: Value) -> Option<(Hub, RelayHome)> {
    let hub = Hub::new(monitor)?;
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
    hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
    Some((hub, relay))
}

/// Points `hub`'s relay `yak` at `address`.
fn readdress(hub: &Hub, address: &str) {
    hub.ran(&["monitor", "edit", "yak", "--address", address]);
}

/// What a [`Cutting`] proxy drops: everything on one connection, or one
/// direction of it.
type Cut = Arc<Mutex<Option<(usize, Option<Direction>)>>>;

/// A proxy to the relay that drops what the test names.
struct Cutting {
    proxy: Proxy,
    cut: Cut,
}

impl Cutting {
    fn new(relay: &RelayHome) -> Self {
        let cut = Cut::default();
        let proxy = Proxy::tampering(relay.listen(), dropping(&cut));
        Self { proxy, cut }
    }

    /// As [`Cutting::new`], but holding the relay's side of a connection
    /// open after the hub monitor closes its side.
    fn holding(relay: &RelayHome) -> Self {
        let cut = Cut::default();
        let proxy = Proxy::holding(relay.listen(), dropping(&cut));
        Self { proxy, cut }
    }

    /// From now on drops `direction` of `connection`, or all of it.
    fn cut(&self, connection: usize, direction: Option<Direction>) {
        *self.cut.lock().unwrap() = Some((connection, direction));
    }
}

/// What a [`Cutting`] proxy does with each chunk: it drops what `cut`
/// names, a whole connection or one direction of it. Each chunk it sends
/// on it marks for the release-timing suite before it sends it, as
/// [`took`] names it: an end hears a unit no sooner than the proxy took
/// its last bytes.
fn dropping(cut: &Cut) -> impl FnMut(Chunk, &[u8]) -> Vec<u8> + Send + 'static {
    let cut = Arc::clone(cut);
    move |chunk: Chunk, bytes: &[u8]| {
        let dropped = match *cut.lock().unwrap() {
            Some((connection, None)) => connection == chunk.connection,
            Some((connection, Some(direction))) => {
                (connection, direction) == (chunk.connection, chunk.direction)
            }
            None => false,
        };
        if !dropped {
            release_timing::mark(&took(chunk));
        }
        [bytes.to_vec(), Vec::new()][usize::from(dropped)].clone()
    }
}

/// The release-timing mark of a chunk the proxy sends on: `loss took`, its
/// connection and its way, as `loss took 0 to hub`.
fn took(chunk: Chunk) -> String {
    let way = match chunk.direction {
        Direction::ToHub => "to hub",
        Direction::ToRelay => "to relay",
    };
    format!("loss took {} {way}", chunk.connection)
}

/// The keys of the hub monitors `relay` remembers.
fn remembered_keys(relay: &RelayHome) -> Vec<String> {
    let file = links_file(&relay.home, "hub-monitors.json").unwrap();
    let records = file["hub_monitors"].as_array().unwrap();
    let key = |record: &Value| record["public_key"].as_str().unwrap().to_owned();
    records.iter().map(key).collect()
}

/// Selects the one row titled `title` in a freshly opened large sessions
/// drawer of `terminal`'s, any drawer already open closed with Escape
/// first, and waits until the drawer has closed and the top row names it.
/// [`enter`] presses Enter only once the drawer shows the row Running, and
/// Enter on a listed row always selects it, so the selection is waited
/// for, however long a loaded machine takes to draw it, and never pressed
/// again (#1162).
fn chosen(terminal: &mut Terminal, title: &str) {
    let open = |screen: &str| drawer::large(screen).is_some();
    if open(&terminal.screen()) {
        escape(terminal);
        drawer::wait_closed(terminal);
    }
    enter(terminal, title);
    let settled = terminal.wait_for_screen(|screen| {
        let top = screen.lines().next().unwrap_or_default();
        names(top, title) && !open(screen)
    });
    if settled.is_ok() {
        return;
    }
    panic!(
        "{title} never chosen:\n{}\nLOGS:\n{}",
        terminal.screen(),
        support::evidence()
    );
}

/// Waits until `terminal` no longer shows `text`.
fn hides(terminal: &mut Terminal, text: &str) {
    let gone = terminal.wait_for_screen(|screen| !screen.contains(text));
    assert!(gone.is_ok(), "{text:?} still shown:\n{}", terminal.screen());
}

/// Waits, for minutes at most, until the screen `screen` gives shows
/// `text`.
fn shows_at_last(screen: impl Fn() -> String, text: &str) {
    let reached = climon2_test_term::give_up::poll_for(|| (screen().contains(text)).then_some(()));
    assert!(
        reached.is_some(),
        "{text:?} never shown:\n{}\nLOGS:\n{}",
        screen(),
        support::evidence()
    );
}

/// LOSS-01 and LOSS-05 at the Pair and Fault layers, with LOSS-09's screen
/// (K1-4, L8, U19-20): the proxy stops carrying the relay's bytes, and the
/// hub monitor, hearing nothing, loses the link within 15 seconds; its
/// session keeps its history read-only under `Reconnecting...`, and what is
/// typed meanwhile never arrives. The relay learns of it as the connection
/// closes, shows that it waits for the hub monitor, and takes the redial.
/// Then the proxy stops carrying the hub monitor's bytes and the relay
/// loses the link within 15 seconds. Neither drop forgets anyone. Each
/// end's 15 seconds are held as [`notices_silence`] says.
#[test]
fn loss_01_a_link_silent_one_way_is_lost_within_15_seconds_by_either_end() {
    outside(|| {
        let clocks = Clocks::new();
        let Some((hub, mut relay)) = linked_on(&clocks, json!({})) else {
            return;
        };
        let remembered = remembered_keys(&relay);
        watched(&relay, "Alpha");
        let cutting = Cutting::new(&relay);
        readdress(&hub, &cutting.proxy.address().to_string());
        let mut monitor = hub.monitor_with(MODEL, &clocks.hub_hook());
        lists(
            &mut monitor,
            &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
        );
        chosen(&mut monitor, "Alpha");
        shows(&mut monitor, &hub_size());
        let linked = format!(" Linked with {}", host_name());
        relay.wait_for(&linked);

        // The proxy refuses the redial until the test has seen both
        // ends in the gap: a redial takes about a second, and a screen
        // that lasts a second can be gone before a slow machine looks.
        cutting.proxy.refuse(true);
        cutting.cut(0, Some(Direction::ToHub));
        let at = notices_silence(
            clocks.hub.as_ref(),
            || hub.general_logs(),
            || monitor.screen(),
            RECONNECTING,
        );
        release_timing::mark("loss-01 hub lost");
        assert!(monitor.screen().contains(&hub_size()), "history kept");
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
            || logged(&relay.home, "relay-"),
            || relay.screen(),
            &lost,
        );
        release_timing::mark("loss-01 relay lost");
        shows(&mut monitor, RECONNECTING);
        cutting.proxy.refuse(false);
        redials(clocks.hub.as_ref(), &hub, at);
        relay.wait_for(&linked);
        let got = fs::read_to_string(relay.work().join("Alpha.got")).unwrap_or_default();
        assert!(!got.contains("gap"), "{got:?}");
        assert_eq!(remembered_keys(&relay), remembered, "nobody is forgotten");
        assert_eq!(cutting.proxy.carried().len(), 3, "one redial after each");

        hub.leave(monitor);
        drop(cutting);
        relay.stop();
    });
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
        let alpha = watched(relay, "Alpha");
        let beta = watched(relay, "Beta");
        let gamma = ordinary(relay, "Gamma");
        let mut attach = attach(relay, &alpha);
        shows(&mut attach, "SIZE 24 80");
        // Its restoration can show the size before it is over: the hub
        // monitor takes Alpha over only once the attach shows live
        // output, so the takeover never meets a restoring client.
        past_restoration(relay, &mut attach, "Alpha", "LIVE-attach");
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
        let listed = listed(relay);
        for id in &self.ids {
            assert!(listed.contains(id), "{id} ended: {listed:?}");
        }
    }
}

/// The rows of a relay running Alpha, Beta and Gamma beside the session its
/// home started with, each connected.
fn running() -> [&'static [&'static str]; 4] {
    [
        &["Running", "yak", "Alpha"],
        &["Running", "yak", "Beta"],
        &["Running", "yak", "Gamma"],
        &["yak", RELAYED],
    ]
}

/// LOSS-02 at the Pair and Fault layers (L1-3; ADR 0019, #1312): however
/// the link ends, here lost to silence and then closed by a stopping hub
/// monitor, the relay leaves every session it holds for the hub monitor at
/// once, and no session ends. The hub monitor controls only the session it
/// shows: Alpha when the link is lost, whose local attachment has control
/// again afterwards, and Gamma, the ordinary session with nobody else,
/// when the hub monitor stops, which runs on detached. Each stream ended
/// with its link. The relay's 15
/// seconds are held as [`notices_silence`] says; in a test build the hub
/// monitor's clock stands still too, so it is the relay that ends the link.
#[test]
fn loss_02_every_ending_leaves_each_session_to_its_succession() {
    outside(|| {
        let clocks = Clocks::new();
        let Some((hub, mut relay)) = linked_on(&clocks, json!({})) else {
            return;
        };
        let mut controlled = Controlled::new(&relay);
        let cutting = Cutting::new(&relay);
        readdress(&hub, &cutting.proxy.address().to_string());
        let mut monitor = hub.monitor_with(MODEL, &clocks.hub_hook());
        lists(&mut monitor, &running());
        controlled.alpha_taken_by(&mut monitor);

        // The proxy refuses the redial until the test has seen what
        // the relay did with its sessions while the link was down.
        cutting.proxy.refuse(true);
        cutting.cut(0, None);
        let lost = format!(" Link lost, waiting for {}", host_name());
        notices_silence(
            clocks.relay.as_ref(),
            || logged(&relay.home, "relay-"),
            || relay.screen(),
            &lost,
        );
        release_timing::mark("loss-02 relay lost");
        controlled.left(&relay);
        let log = logged(&relay.home, "relay-");
        let ended = log.matches("session stream ended").count();
        assert!(ended >= 4, "every stream ended with its link: {log}");
        cutting.proxy.refuse(false);
        redials(clocks.hub.as_ref(), &hub, 0);

        relay.wait_for(&format!(" Linked with {}", host_name()));
        monitor.send("\x1dg").unwrap();
        lists(&mut monitor, &running());
        chosen(&mut monitor, "Gamma");
        shows(&mut monitor, &hub_size());
        controlled_until(&relay, &controlled.ids[2], true);
        hub.leave(monitor);
        // Gamma, which only the hub monitor had open, has no controller
        // any more and runs on with the others.
        controlled_until(&relay, &controlled.ids[2], false);
        controlled.all_run(&relay);

        drop(controlled);
        drop(cutting);
        relay.stop();
    });
}

/// LOSS-04 at the Pair and Fault layers (L6): a relay killed outright with
/// `TerminateProcess` leaves nothing. The ordinary session whose only
/// participant it was ends, as it does when a monitor is killed; the
/// kept session and the session with a local attachment are
/// unaffected, the attachment taking its session back. An ordinary session
/// the hub monitor had yielded runs on (ADR 0019).
#[test]
fn loss_04_a_killed_relay_ends_only_the_ordinary_session_it_alone_held() {
    outside(|| {
        let Some((hub, mut relay)) = linked(json!({})) else {
            return;
        };
        let alpha = watched(&relay, "Alpha");
        let kept = watched(&relay, "Beta");
        let gamma = ordinary(&relay, "Gamma");
        let mut attach = attach(&relay, &alpha);
        shows(&mut attach, "SIZE 24 80");
        // Its restoration can show the size before it is over: the hub
        // monitor takes Alpha over only once the attach shows live
        // output, so the takeover never meets a restoring client.
        past_restoration(&relay, &mut attach, "Alpha", "LIVE-attach");
        let mut monitor = hub.monitor(MODEL);
        lists(&mut monitor, &running());
        // The hub monitor controls only what it shows (ADR 0019, #1312),
        // so the relay is killed twice: while it shows Alpha, having
        // yielded Beta and Gamma, and then while it shows Gamma.
        for title in ["Beta", "Gamma", "Alpha"] {
            chosen(&mut monitor, title);
            shows(&mut monitor, &hub_size());
        }
        shows(&mut attach, VIEWED_ELSEWHERE);
        controlled_until(&relay, &gamma, false);

        relay.kill();
        shows(&mut attach, "SIZE 24 80");
        let all = listed(&relay);
        assert!(
            all.contains(&alpha) && all.contains(&kept) && all.contains(&gamma),
            "a yielded ordinary session runs on: {all:?}"
        );

        relay.start_again();
        monitor.send("\x1dg").unwrap();
        lists(&mut monitor, &running());
        chosen(&mut monitor, "Gamma");
        shows(&mut monitor, &hub_size());
        controlled_until(&relay, &gamma, true);
        relay.kill();
        let reached = climon2_test_term::give_up::poll_for(|| {
            (!listed(&relay).contains(&gamma)).then_some(())
        });
        assert!(reached.is_some(), "the ordinary session ran on");
        let listed = listed(&relay);
        assert!(
            listed.contains(&alpha) && listed.contains(&kept),
            "{listed:?}"
        );

        hub.leave(monitor);
        drop(attach);
        relay.start_again();
        relay.stop();
    });
}

/// LOSS-07 at the Pair and Fault layers (K5-6): with the relay killed,
/// every redial fails, and the hub monitor dials again after 1, 2, 4 and
/// then 4 seconds, its configured backoff with no jitter, without end; once
/// the relay is back it links by itself.
///
/// In a test build the hub monitor's links' clock stands still from before
/// the monitor starts, so the loss comes at 0 and each wait is exact: the
/// monitor dials at 1, 3, 7, 11 and 15 seconds of that clock and never a
/// millisecond sooner, as [`redials_at`] holds. Windows takes about two
/// seconds to give up on a refused connection; the clock stands still
/// meanwhile, and each wait starts once the log shows the monitor took
/// the failure.
///
/// A release archive has no hook, so there the scenario only waits, giving
/// up after minutes, for the five redials, and the release-timing suite
/// holds each gap between the proxy's accepts of the 2nd to the 6th
/// (`proxy accepted`): no more than 50 ms short of 2, 4, 4 and 4 seconds,
/// and less than 3 seconds, a refusal's give-up, longer (#1820).
#[test]
fn loss_07_a_lost_relay_is_redialled_by_the_backoff_until_it_returns() {
    outside(|| {
        let clocks = Clocks::new();
        let retry = json!({"limits": {"retry":
                {"initial_ms": 1000, "cap_ms": 4000, "jitter_percent": 0}}});
        let Some((hub, mut relay)) = linked(retry) else {
            return;
        };
        let proxy = Proxy::faithful(relay.listen());
        readdress(&hub, &proxy.address().to_string());
        let mut monitor = hub.monitor_with(MODEL, &clocks.hub_hook());
        lists(&mut monitor, &[&["yak", RELAYED]]);
        relay.kill();
        match &clocks.hub {
            Some(clock) => {
                // The monitor took the loss at 0 and waits for its first
                // redial.
                logs(|| hub.general_logs(), &kept("redial wait", 0));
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
        lists(&mut monitor, &[&["yak", RELAYED]]);

        hub.leave(monitor);
        drop(proxy);
        relay.stop();
    });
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
        working_directory: b"C:\\".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// A link the busy stand-in takes: once established it advertises
/// [`busy_session`], and it closes as busy once the hub monitor has sent
/// anything after that: then `closed` is set.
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
        release_timing::mark("loss-07 refused as busy");
        *closed.lock().unwrap() = true;
        Next::Step
    })
}

/// In how many whole seconds the strip over the highlighted row says the
/// stand-in is dialled next, while it says it refused as busy.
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
        let screen = monitor.screen();
        panic!("the strip said {:?}:\n{screen}", strip(&screen));
    }
}

/// The strip says a wait of a minute, seen within 5 seconds of its start.
fn a_minute(seconds: u64) -> bool {
    (55..=60).contains(&seconds)
}

/// Waits, for minutes at most, until `proxy` has accepted `count`
/// connections.
fn dialled(proxy: &Proxy, count: usize) {
    let reached =
        climon2_test_term::give_up::poll_for(|| (proxy.accepted().len() >= count).then_some(()));
    assert!(reached.is_some(), "{:?}", proxy.accepted());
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
fn redials_at(hub: &Hub, proxy: &Proxy, clock: &StillClock, (dials, at): (usize, u64)) {
    clock.set(at - 1);
    logs(|| hub.general_logs(), &kept("redial wait", at - 1));
    assert_eq!(proxy.accepted().len(), dials - 1, "sooner than {at} ms");
    clock.set(at);
    dialled(proxy, dials);
    logs(|| hub.general_logs(), &kept("redial wait", at));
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
/// with the moment of the next dial and found it not yet come, so the
/// line is written because the redial timer was evaluated at 59.999
/// seconds and kept waiting. A monitor that dialled at that reading writes
/// the line too, once it waits for the dial after, but only after the
/// proxy accepted its dial: so the scenario also holds that the proxy has
/// accepted none by then. With the clock at the minute it must dial;
/// the wait for that gives up after minutes. A second minute goes the
/// same way, so the wait does not grow. 60 seconds exactly is the bound
/// the spec states.
///
/// A release archive has no hook, so there the scenario only waits, giving
/// up after minutes, for the next dial, and the strip says a minute again;
/// the release-timing suite holds that the proxy accepted that dial no
/// sooner than 60 seconds after the stand-in closed as busy, so not on the
/// backoff, whose first delays are 1 and 2 seconds (#1820).
#[test]
fn loss_07_a_refusing_relay_is_redialled_every_60_seconds() {
    outside(|| {
        let Some(hub) = Hub::new(json!({"limits": {"retry": {"jitter_percent": 0}}})) else {
            return;
        };
        let clocks = Clocks::new();
        let closed = Arc::new(Mutex::new(false));
        let closing = Arc::clone(&closed);
        let stand_in =
            StandInRelay::refusing_after(2, RelayClose::Busy, move || closes_busy(&closing));
        let proxy = Proxy::faithful(stand_in.address());
        hub.pair(&proxy.address().to_string(), stand_in.pin());
        let mut monitor = hub.monitor_with(MODEL, &clocks.hub_hook());
        // The pairing, its first link and the monitor's first, which
        // the stand-in closes as busy once the monitor lists its
        // session.
        lists(&mut monitor, &[&["stand-in", "busy-cmd"]]);
        monitor.send("busy-cmd").unwrap();
        lists(&mut monitor, &[&["On hold", "stand-in", "busy-cmd"]]);
        attempted(&mut monitor, a_minute);
        assert!(*closed.lock().unwrap(), "the stand-in closed as busy");
        match &clocks.hub {
            Some(clock) => {
                for dial in [(4, 60_000), (5, 120_000)] {
                    redials_at(&hub, &proxy, clock, dial);
                    attempted(&mut monitor, a_minute);
                }
            }
            None => {
                dialled(&proxy, 4);
                attempted(&mut monitor, a_minute);
            }
        }

        monitor.send("\x7f".repeat("busy-cmd".len())).unwrap();
        hub.leave(monitor);
        drop(proxy);
        stand_in.finish();
    });
}

/// LOSS-09 at the Pair and Fault layers (U7): the on-path proxy stops
/// carrying the relay's bytes, and holds the relay's side of the old
/// connection open after the hub monitor, hearing nothing, has given it up.
/// The hub monitor dials again, and the relay takes the new connection in
/// place of the old one, which it closes as superseded by the hub
/// monitor's own new connection, without ever saying it lost a link.
#[test]
fn loss_09_a_new_connection_supersedes_a_half_dead_one() {
    outside(|| {
        let Some((hub, mut relay)) = linked(json!({})) else {
            return;
        };
        let cutting = Cutting::holding(&relay);
        readdress(&hub, &cutting.proxy.address().to_string());
        let mut monitor = hub.monitor(MODEL);
        lists(&mut monitor, &[&["yak", RELAYED]]);
        relay.wait_for(&format!(" Linked with {}", host_name()));

        cutting.cut(0, Some(Direction::ToHub));
        let superseded = "hub monitor's link superseded by its own new connection";
        let reached = climon2_test_term::give_up::poll_for(|| {
            (logged(&relay.home, "relay-").contains(superseded)).then_some(())
        });
        assert!(reached.is_some(), "{}", logged(&relay.home, "relay-"));
        assert!(!relay.screen().contains("Link lost"), "{}", relay.screen());

        hub.leave(monitor);
        drop(cutting);
        relay.stop();
    });
}
