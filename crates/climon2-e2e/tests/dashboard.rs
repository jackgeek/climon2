//! #510 (spec #488): the Pair layer of the relay dashboard, RLY-04, RLY-05
//! and STO-07 while a hub monitor is linked. A packaged hub monitor links to
//! a packaged relay over loopback, with a real session daemon behind it.
//! The relay's screen shows the hub monitor it remembers as linked, its
//! stop asks first, defaulting to Cancel, and forgetting the linked hub
//! monitor closes its link now. Expectations come from the relay interface
//! resolution (#408, RT2, RT6, RT12-13), the storage resolution (#407,
//! items 7 and 8) and the Close page.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use support::{
    Package,
    pair::{RelayHome, fingerprint, host_name, hub_monitor, leave, links_file, pair, says},
};

const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
/// What forgetting does, as the forget boxes say it.
const FORGETTING: &str = "Forgetting closes its link now. It needs a new PIN to pair again.";
/// How the hub monitor's log says a relay forgot it.
const NOT_PAIRED: &str = "why=\"the relay no longer remembers this monitor\"";
/// The lines one dial answered "not paired" gives the hub monitor's log:
/// how its link ended, and that the relay is not dialled again.
const ONE_DIAL: usize = 2;

/// Today in UTC, as `2026-11-28`.
fn today() -> String {
    let output = std::process::Command::new("date")
        .args(["-u", "+%Y-%m-%d"])
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Waits until the relay's screen no longer shows `text`.
fn hides(relay: &RelayHome, text: &str) {
    let deadline = std::time::Instant::now() + support::TIMEOUT;
    while relay.screen().contains(text) {
        assert!(
            std::time::Instant::now() < deadline,
            "{text:?} still shown:\n{}",
            relay.screen()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// RLY-04, RLY-05 and STO-07 at the Pair layer: while a hub monitor is
/// linked the remembered pane shows it as linked, by the name it suggested
/// and its fingerprint. Stop asks, naming it and saying that sessions keep
/// running and the link closes, with Cancel chosen: Enter keeps the relay
/// and the link. The forget box lists it with its pairing day and last
/// link; forgetting it once sure deletes its record and closes its link
/// now as "not paired", and the relay listens again.
#[test]
fn rly_05_stop_asks_while_linked_and_forgetting_closes_the_link() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    let monitor = hub_monitor(&hub);
    let name = host_name();
    relay.wait_for(&format!(" Linked with {name}"));
    relay.wait_for(LINKED);
    let relays = links_file(&hub, "relays.json").unwrap();
    let print = fingerprint(relays["relays"][0]["public_key"].as_str().unwrap());
    relay.wait_for(&format!("│{name} · linked"));
    relay.wait_for(&format!("│  {print}"));

    relay.press("s");
    relay.wait_for("┌ Stop the relay? ");
    relay.wait_for(&format!("│ {name} is linked."));
    relay.wait_for("│ Sessions keep running, and the link closes.");
    relay.wait_for("│ [ Cancel ]     Stop");
    relay.press("\r");
    hides(&relay, "┌ Stop the relay? ");
    assert!(relay.screen().contains(&format!(" Linked with {name}")));

    relay.press("f");
    let today = today();
    relay.wait_for(&format!(
        "│ > {name} · paired {today} · last linked {today}"
    ));
    relay.wait_for(&format!("│     {print}"));
    relay.wait_for(FORGETTING);
    relay.press("\r");
    relay.wait_for(&format!("│ Are you sure you want to forget {name}?"));
    relay.press("\x1b[C");
    relay.wait_for("│   Cancel     [ Forget ]");
    relay.press("\r");
    relay.wait_for(&format!(" forgot {name} {print}"));
    relay.wait_for(&format!(" link to {name} ended: not paired"));
    relay.wait_for(" Listening");
    relay.wait_for(" · 0 hub monitors remembered");
    relay.wait_for("│None yet: p pairs a hub monitor");
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
    assert!(remembered["hub_monitors"].as_array().unwrap().is_empty());
    // The hub monitor has heard its link end before it is asked to leave:
    // one asked first would judge the departure of a client the forget
    // ended (#947), as log_03 and home_11 wait for the cut.
    says(&hub, "monitor", NOT_PAIRED, ONE_DIAL);
    leave(monitor);
    relay.stop();
    hub.assert_clean();
}
