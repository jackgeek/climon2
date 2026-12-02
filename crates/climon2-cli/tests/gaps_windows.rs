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
    stand_in::StandInRelay,
};
use climon2_test_term::{HostModel, Terminal};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use support::{
    TIMEOUT,
    hub::{Hub, escape, in_box, lists},
    pair::{RELAYED, RelayHome, host_name, links_file, says, times},
    remote::*,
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

/// Selects the one row titled `title` in `terminal`'s selector, until its
/// top row names it.
fn chosen(terminal: &mut Terminal, title: &str) {
    for _ in 0..5 {
        if terminal.screen().contains('╟') {
            escape(terminal);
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

/// Waits two seconds, so whatever the hub monitor would do by itself after
/// the reconnect has been done.
fn settle() {
    thread::sleep(Duration::from_secs(2));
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
/// Alpha during the gap: after the reconnect the hub monitor shows the
/// placeholder, and the local client keeps control.
#[test]
fn loss_06_only_the_selected_session_nobody_took_is_taken_back() {
    support::pair::outside(
        "loss_06_only_the_selected_session_nobody_took_is_taken_back",
        || {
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
                shows(&mut monitor, "SIZE 29 120");
            }
            controlled_until(&relay, &alpha, true);
            controlled_until(&relay, &beta, true);

            gap(&mut relay, &mut monitor, &cutting, 0, |relay| {
                controlled_until(relay, &alpha, false);
                assert!(!controlled(relay, &beta));
            });
            controlled_until(&relay, &alpha, true);
            settle();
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
            let local = local.unwrap();
            shows(&mut monitor, PLACEHOLDER);
            settle();
            assert!(
                monitor.screen().contains(PLACEHOLDER),
                "{}",
                monitor.screen()
            );
            assert!(
                !local.screen().contains(VIEWED_ELSEWHERE),
                "{}",
                local.screen()
            );
            assert!(controlled(&relay, &alpha), "the local client's");

            hub.leave(monitor);
            drop(local);
            drop(cutting);
            relay.stop();
        },
    );
}

/// LOSS-06 at the Pair and Fault layers: a local client takes control of
/// Alpha from the hub monitor and holds it through the drop, then detaches
/// during the gap, so nobody controls Alpha at the reconnect. The hub
/// monitor, which was not its controller at the drop, shows the placeholder
/// and takes nothing.
#[test]
fn loss_06_a_session_not_controlled_at_the_drop_recovers_passively() {
    support::pair::outside(
        "loss_06_a_session_not_controlled_at_the_drop_recovers_passively",
        || {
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
            shows(&mut monitor, "SIZE 29 120");
            let mut local = attach(&relay, &alpha);
            shows(&mut local, "SIZE 24 80");
            shows(&mut monitor, PLACEHOLDER);

            gap(&mut relay, &mut monitor, &cutting, 0, |relay| {
                detach(relay, &mut local, "Alpha", &alpha);
                controlled_until(relay, &alpha, false);
            });
            shows(&mut monitor, PLACEHOLDER);
            settle();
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
        },
    );
}

/// LOSS-08 (K11) and CMD-02 (CM9) by command: while a relay waits to be
/// dialled again, an edit of its address dials at once, to a host name
/// resolved at that dial.
#[test]
fn loss_08_an_address_edit_by_command_dials_at_once() {
    support::pair::outside("loss_08_an_address_edit_by_command_dials_at_once", || {
        let slow = json!({"limits": {"retry":
                {"initial_ms": 30000, "cap_ms": 30000, "jitter_percent": 0}}});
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

        let edited = Instant::now();
        let named = format!("localhost:{}", relay.listen().port());
        let output = hub.c2(&["m", "e", "yak", "--address", &named], "");
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
        relay.wait_for(LINKED);
        says(&relay.home, "relay", "linked to ", linked + 1);
        let waited = edited.elapsed();
        assert!(waited < Duration::from_secs(15), "{waited:?}");
        let relays = links_file(&hub.home, "relays.json").unwrap();
        assert_eq!(relays["relays"][0]["address"], named.as_str());
        hub.leave(monitor);
        relay.stop();
    });
}

/// The table row whose cells are `cells`, padded as the dialog pads them.
fn table_row(cells: &[&str]) -> String {
    let widths = [20, 12, 16, 28, 11];
    let padded: Vec<_> = cells
        .iter()
        .zip(widths)
        .map(|(cell, width)| format!("{cell:width$}"))
        .collect();
    padded.join("  ").trim_end().to_owned()
}

/// Waits until the links dialog's table row reads `cells`.
fn row(monitor: &mut Terminal, cells: &[&str]) {
    in_box(monitor, " Links ", &[&table_row(cells)]);
}

/// LOSS-08 at the Monitor and Pair layers (#477, item 11): with a minute's
/// backoff, a relay waiting to be dialled again links at once when its
/// address is edited to one that reaches it, and again when Reconnect is
/// pressed after it comes back. A starting monitor dials every relay it was
/// not told to disconnect at once, and a refusing one only once in the
/// minute after.
#[test]
fn loss_08_an_address_edit_and_reconnect_dial_at_once() {
    support::pair::outside("loss_08_an_address_edit_and_reconnect_dial_at_once", || {
        let slow = json!({"limits": {"retry":
                {"initial_ms": 60000, "cap_ms": 60000, "jitter_percent": 0}}});
        let Some(mut relay) = RelayHome::start(MODEL) else {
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
        let mut monitor = hub.monitor(MODEL);
        monitor.send("\x1dl").unwrap();
        in_box(&mut monitor, " Links ", &["p Pair"]);
        let proxied = proxy.address().to_string();
        row(&mut monitor, &["yak", "Linked", RELEASE, &proxied]);
        row(&mut monitor, &["held", "On hold"]);
        // Its pairing's first link, then the starting monitor's dial.
        let deadline = Instant::now() + TIMEOUT;
        while held.dials() < 2 {
            assert!(Instant::now() < deadline, "{}", held.dials());
            thread::sleep(Duration::from_millis(20));
        }

        // The proxy takes no more dials, and the relay's link is lost;
        // the relay comes back where the proxy never reaches.
        drop(proxy);
        relay.kill();
        row(&mut monitor, &["yak", "Link lost", RELEASE, &proxied]);
        relay.start_again();
        in_box(
            &mut monitor,
            " Links ",
            &["link lost; redialling, next attempt in "],
        );
        monitor.send("e\t").unwrap();
        in_box(
            &mut monitor,
            " Edit the relay ",
            &[&format!("Address  {proxied}")],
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
