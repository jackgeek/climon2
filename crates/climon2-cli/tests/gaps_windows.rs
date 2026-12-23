//! The Pair and Fault layers of LOSS-06 and LOSS-08 on Windows, and
//! CMD-02's host-name address (#550; spec #488): what the hub monitor does
//! with control across a link gap, and what dials a waiting relay at once,
//! under the Windows Terminal model. Expectations are the Unix suites'
//! (`climon2-e2e`'s `loss`, `commands` and `links_dialog`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    Next, RelayClose, RelayEnd,
    proxy::{Chunk, Direction, Proxy},
    stand_in::{StandInRelay, archive},
};
use climon2_test_term::{HostModel, Terminal, give_up, release_timing};
use serde_json::{Value, json};
use std::{
    env,
    sync::{Arc, Mutex},
};
use support::{
    drawer,
    hub::{Hub, LINKS, escape, hub_size, in_box, lists, names},
    pair::{RELAYED, RelayHome, host_name, links_file, says, times},
    remote::*,
    still::StillLinks,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
const RECONNECTING: &str = "Reconnecting...";
/// The hub monitor's start of a non-controller placeholder: what a
/// selected session it does not control shows.
const PLACEHOLDER: &str = "This session is ";
/// The release every packaged program of this build names.
const RELEASE: &str = env!("CARGO_PKG_VERSION");
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";

/// A relay, and a hub with the monitor settings `monitor`, paired with it
/// and knowing it as `yak`.
fn linked(monitor: Value) -> Option<(Hub, RelayHome)> {
    let mut relay = RelayHome::start(MODEL)?;
    let hub = Hub::new(monitor)?;
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
    hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
    Some((hub, relay))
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
        let cut: Cut = Arc::default();
        let cutting = Arc::clone(&cut);
        let proxy = Proxy::tampering(relay.listen(), move |chunk: Chunk, bytes: &[u8]| {
            let dropped = match *cutting.lock().unwrap() {
                Some((connection, None)) => connection == chunk.connection,
                Some((connection, Some(direction))) => {
                    (connection, direction) == (chunk.connection, chunk.direction)
                }
                None => false,
            };
            [bytes.to_vec(), Vec::new()][usize::from(dropped)].clone()
        });
        Self { proxy, cut }
    }

    /// From now on drops `direction` of `connection`.
    fn cut(&self, connection: usize, direction: Direction) {
        *self.cut.lock().unwrap() = Some((connection, Some(direction)));
    }
}

/// Selects the one row titled `title` in `terminal`'s large sessions
/// drawer, until its top row names it. An Enter the drawer did not act on
/// is tried again from a freshly opened drawer, closed with Escape first.
fn chosen(terminal: &mut Terminal, title: &str) {
    let open = |screen: &str| drawer::large(screen).is_some();
    climon2_test_term::give_up::retrying(&format!("{title} chosen"), |again| {
        if again {
            if open(&terminal.screen()) {
                escape(terminal);
                drawer::wait_closed(terminal);
            }
            enter(terminal, title);
        }
        let screen = terminal.screen();
        let top = screen.lines().next().unwrap_or_default();
        (names(top, title) && !open(&screen)).then_some(())
    });
}

/// Waits until `terminal` no longer shows `text`.
fn hides(terminal: &mut Terminal, text: &str) {
    let gone = terminal.wait_for_screen(|screen| !screen.contains(text));
    assert!(gone.is_ok(), "{text:?} still shown:\n{}", terminal.screen());
}

/// A hub monitor's settings that wait 5 seconds before each redial, so the
/// gap is long enough for what a test does in it.
fn gapped() -> Value {
    json!({"limits": {"retry": {"initial_ms": 5000, "cap_ms": 5000, "jitter_percent": 0}}})
}

/// The link through `cutting`'s connection `connection` goes silent to the
/// hub monitor, which loses it and closes it; the relay leaves every
/// session at once, and `during` runs in the gap before the hub monitor's
/// redial links again. The proxy refuses the redials until `during` is
/// over, so the gap lasts as long as `during` takes, however slow the
/// machine.
fn gap(
    relay: &mut RelayHome,
    monitor: &mut Terminal,
    cutting: &Cutting,
    connection: usize,
    during: impl FnOnce(&RelayHome),
) {
    cutting.proxy.refuse(true);
    cutting.cut(connection, Direction::ToHub);
    shows(monitor, RECONNECTING);
    relay.wait_for(&format!(" Link lost, waiting for {}", host_name()));
    during(relay);
    cutting.proxy.refuse(false);
    relay.wait_for(&format!(" Linked with {}", host_name()));
    hides(monitor, RECONNECTING);
}

/// How many times `hub`'s monitor has settled whether to take control of
/// the session `id` back, as a new client of it opened: its test build logs
/// each (`hooks::take_back`).
fn settles(hub: &Hub, id: &str) -> usize {
    let line = format!("test hook: take-back settled session={id} ");
    hub.general_logs().matches(&line).count()
}

/// Waits until `hub`'s monitor has settled whether to take control of the
/// session `id` back more than `before` times ([`settles`]): it settles
/// that once, as the session's new client opens after the reconnect, so
/// the monitor does nothing more by itself after that. A release archive
/// has no hook: there the release-timing suite holds `mark` for 2 seconds
/// (`xtask/src/release_timing/bounds.rs`).
fn settled(hub: &Hub, id: &str, before: usize, mark: &str) {
    if env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
        release_timing::hold(mark);
        return;
    }
    let what = format!("the take-back of {id} settled");
    give_up::wait_for(&what, || (settles(hub, id) > before).then_some(()));
}

fn rows() -> [&'static [&'static str]; 3] {
    [
        &["Running", "yak", "Alpha"],
        &["Running", "yak", "Beta"],
        &["yak", RELAYED],
    ]
}

/// Detaches the client in `terminal` from session `id`, once its
/// restoration is over.
fn detach(relay: &RelayHome, terminal: &mut Terminal, title: &str, id: &str) {
    past_restoration(relay, terminal, title, "LIVE-detach");
    terminal.send("\x1dd").unwrap();
    shows(terminal, &format!("climon2: detached from session {id}"));
}

/// LOSS-06 at the Pair and Fault layers (L9): the hub monitor controls
/// Beta, then Alpha, which stays selected. The link drops; the relay leaves
/// both, so neither has a controller. Once the link is back the hub monitor
/// takes control of Alpha again by itself, and not of Beta, which was not
/// selected. Then the link drops again and a local client takes control of
/// Alpha during the gap: after the reconnect the hub monitor, which shows
/// Alpha, takes control of it again all the same (owner decision,
/// 2026-12-22), and the local client shows that the session is viewed
/// elsewhere.
#[test]
fn loss_06_only_the_selected_session_is_taken_back_whoever_took_it() {
    support::pair::outside(|| {
        let Some((hub, mut relay)) = linked(gapped()) else {
            return;
        };
        let alpha = watched(&relay, "Alpha");
        let beta = watched(&relay, "Beta");
        let cutting = Cutting::new(&relay);
        hub.ran(&[
            "monitor",
            "edit",
            "yak",
            "--address",
            &cutting.proxy.address().to_string(),
        ]);
        let mut monitor = hub.monitor(MODEL);
        lists(&mut monitor, &rows());
        for title in ["Beta", "Alpha"] {
            chosen(&mut monitor, title);
            shows(&mut monitor, &hub_size());
        }
        controlled_until(&relay, &alpha, true);
        // Beta was yielded when the hub monitor came to show Alpha (#1312).
        controlled_until(&relay, &beta, false);

        let before = settles(&hub, &beta);
        gap(&mut relay, &mut monitor, &cutting, 0, |relay| {
            controlled_until(relay, &alpha, false);
            assert!(!controlled(relay, &beta));
        });
        controlled_until(&relay, &alpha, true);
        settled(&hub, &beta, before, "loss-06 beta settled");
        assert!(!controlled(&relay, &beta), "Beta was not selected");
        assert!(
            !monitor.screen().contains(PLACEHOLDER),
            "{}",
            monitor.screen()
        );

        let mut local = None;
        gap(&mut relay, &mut monitor, &cutting, 1, |relay| {
            controlled_until(relay, &alpha, false);
            let mut attached = attach(relay, &alpha);
            shows(&mut attached, "SIZE 24 80");
            local = Some(attached);
        });
        let mut local = local.unwrap();
        // The hub monitor takes Alpha back from the local client, as Alpha's
        // new client opens.
        shows(&mut local, VIEWED_ELSEWHERE);
        shows(&mut monitor, &hub_size());
        assert!(
            !monitor.screen().contains(PLACEHOLDER),
            "{}",
            monitor.screen()
        );
        assert!(controlled(&relay, &alpha), "the hub monitor's");

        hub.leave(monitor);
        drop(local);
        drop(cutting);
        relay.stop();
    });
}

/// LOSS-06 at the Pair and Fault layers: a local client takes control of
/// Alpha from the hub monitor and holds it through the drop, then detaches
/// during the gap, so nobody controls Alpha at the reconnect. The hub
/// monitor, which was not its controller at the drop, shows the placeholder
/// and takes nothing.
#[test]
fn loss_06_a_session_not_controlled_at_the_drop_recovers_passively() {
    support::pair::outside(|| {
        let Some((hub, mut relay)) = linked(gapped()) else {
            return;
        };
        let alpha = watched(&relay, "Alpha");
        watched(&relay, "Beta");
        let cutting = Cutting::new(&relay);
        hub.ran(&[
            "monitor",
            "edit",
            "yak",
            "--address",
            &cutting.proxy.address().to_string(),
        ]);
        let mut monitor = hub.monitor(MODEL);
        lists(&mut monitor, &rows());
        chosen(&mut monitor, "Alpha");
        shows(&mut monitor, &hub_size());
        let mut local = attach(&relay, &alpha);
        shows(&mut local, "SIZE 24 80");
        shows(&mut monitor, PLACEHOLDER);

        let before = settles(&hub, &alpha);
        gap(&mut relay, &mut monitor, &cutting, 0, |relay| {
            detach(relay, &mut local, "Alpha", &alpha);
            controlled_until(relay, &alpha, false);
        });
        shows(&mut monitor, PLACEHOLDER);
        settled(&hub, &alpha, before, "loss-06 passive settled");
        assert!(
            monitor.screen().contains(PLACEHOLDER),
            "{}",
            monitor.screen()
        );
        assert!(!controlled(&relay, &alpha));

        hub.leave(monitor);
        drop(local);
        drop(cutting);
        relay.stop();
    });
}

/// LOSS-08 (K11) and CMD-02 (CM9) by command: while a relay waits to be
/// dialled again, an edit of its address dials at once, to a host name
/// resolved at that dial.
#[test]
fn loss_08_an_address_edit_by_command_dials_at_once() {
    support::pair::outside(|| {
        // It waits an hour to dial again, so no slow machine sees it link
        // before the test is done with it: linking again proves the dial.
        let slow = json!({"limits": {"retry":
                {"initial_ms": 3_600_000, "cap_ms": 3_600_000, "jitter_percent": 0}}});
        let Some((hub, mut relay)) = linked(slow) else {
            return;
        };
        let mut monitor = hub.monitor(MODEL);
        lists(&mut monitor, &[&["yak", RELAYED]]);
        relay.wait_for(LINKED);
        // The pairing command's first link, then the monitor's.
        let linked = 2;
        says(&relay.home, "relay", "linked to ", linked);
        relay.restart(|| ());
        says(&hub.home, "monitor", "why=\"relay stopping\"", 1);

        let named = format!("localhost:{}", relay.listen().port());
        let output = hub.c2(&["m", "e", "yak", "--address", &named], "");
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
        relay.wait_for(LINKED);
        says(&relay.home, "relay", "linked to ", linked + 1);
        let relays = links_file(&hub.home, "relays.json").unwrap();
        assert_eq!(relays["relays"][0]["address"], named.as_str());
        hub.leave(monitor);
        relay.stop();
    });
}

/// The table row whose cells are `cells`, padded as the dialog pads them
/// on a hub monitor's host 300 wide: the dialog takes 80% of it, and its
/// ADDRESS column what the others leave.
fn table_row(cells: &[&str]) -> String {
    let widths = [20, 12, 14, 171, 11];
    let padded: Vec<_> = cells
        .iter()
        .zip(widths)
        .map(|(cell, width)| format!("{cell:width$}"))
        .collect();
    padded.join("  ").trim_end().to_owned()
}

/// Waits until the links dialog's table row reads `cells`.
fn row(monitor: &mut Terminal, cells: &[&str]) {
    in_box(monitor, LINKS, &[&table_row(cells)]);
}

/// LOSS-08 at the Monitor and Pair layers (#477, item 11): with a minute's
/// backoff, a relay waiting to be dialled again links at once when its
/// address is edited to one that reaches it, and again when Reconnect is
/// pressed after it comes back. A starting monitor dials every relay it was
/// not told to disconnect at once, and a refusing one only once in the
/// minute after. In a test build the links' clocks stand still
/// ([`StillLinks`]), so that minute never runs out.
#[test]
fn loss_08_an_address_edit_and_reconnect_dial_at_once() {
    support::pair::outside(|| {
        let slow = json!({"limits": {"retry":
                {"initial_ms": 60000, "cap_ms": 60000, "jitter_percent": 0}}});
        let still = StillLinks::new(archive());
        let Some(mut relay) = still.relay(MODEL) else {
            return;
        };
        let hub = Hub::new(slow).unwrap();
        let proxy = Proxy::faithful(relay.listen());
        let pin = relay.mint();
        hub.pair(&proxy.address().to_string(), &pin);
        hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
        let held = StandInRelay::refusing_after(1, RelayClose::OnHold, || {
            Box::new(|_: &mut RelayEnd| Next::Wait)
        });
        hub.pair(&held.address().to_string(), held.pin());
        hub.ran(&["monitor", "edit", "stand-in", "--name", "held"]);
        let mut monitor = hub.framed_with(MODEL, &still.monitor());
        // The links dialog does not open over the large sessions drawer
        // the monitor starts with (KEY-04, #851).
        escape(&mut monitor);
        drawer::wait_closed(&mut monitor);
        monitor.send("\x1dl").unwrap();
        in_box(&mut monitor, LINKS, &["P Pair"]);
        let proxied = proxy.address().to_string();
        row(&mut monitor, &["yak", "Linked", RELEASE, &proxied]);
        row(&mut monitor, &["held", "On hold"]);
        // Its pairing's first link, then the starting monitor's dial.
        let reached = climon2_test_term::give_up::poll_for(|| (held.dials() >= 2).then_some(()));
        assert!(reached.is_some(), "{}", held.dials());

        // The proxy takes no more dials, and the relay's link is lost;
        // the relay comes back where the proxy never reaches.
        drop(proxy);
        relay.kill();
        row(&mut monitor, &["yak", "Link lost", RELEASE, &proxied]);
        relay.start_again();
        in_box(
            &mut monitor,
            LINKS,
            &["link lost; redialling, next attempt in "],
        );
        monitor.send("e\t").unwrap();
        in_box(
            &mut monitor,
            LINKS,
            &["Edit the relay", &format!("Address {proxied}")],
        );
        monitor.send("\x7f".repeat(proxied.len())).unwrap();
        let address = relay.listen().to_string();
        monitor.send(format!("{address}\r")).unwrap();
        row(&mut monitor, &["yak", "Linked", RELEASE, &address]);

        relay.kill();
        row(&mut monitor, &["yak", "Link lost", RELEASE, &address]);
        relay.start_again();
        monitor.send("r").unwrap();
        row(&mut monitor, &["yak", "Linked", RELEASE, &address]);
        assert_eq!(held.dials(), 2, "the refusing relay waits its minute");
        assert_eq!(times(&hub.home, "monitor", "relay linked"), 3);

        escape(&mut monitor);
        hub.leave(monitor);
        held.finish();
        relay.stop();
    });
}
