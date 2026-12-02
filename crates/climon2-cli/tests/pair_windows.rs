//! The Pair layer on Windows (#550; spec #488): PAIR-01, PAIR-04, PAIR-07,
//! PAIR-08, PAIR-10 and RLY-02-W. A packaged relay and packaged hub
//! monitors, each in its own climon2 home, over loopback, with a real
//! session daemon behind the relay, under the Windows Terminal model. The
//! on-path proxy watches or edits what crosses, and the link peer stand-in
//! plays a relay that lies. Every home makes the blanket checks (SEC-10)
//! when it goes. Expectations are the Unix suites' (`climon2-e2e`'s `pair`
//! and `authority`).
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    proxy::{Direction, Proxy},
    stand_in::{Defect, StandInRelay},
};
use climon2_test_term::HostModel;
use serde_json::Value;
use std::{process::Output, time::Duration};
use support::{
    TIMEOUT,
    hub::{Hub, lists},
    pair::{
        RELAYED, RelayHome, fingerprint, host_name, interrupter, links_file, messages, outside,
        pair_in_terminal, says, times,
    },
    wait,
};
use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;

/// The opening request's and reply's sizes, and where the purpose stands.
const REQUEST: usize = 26;
const REPLY: usize = 20;
const PURPOSE: usize = 8;
/// The relay's key bar while a hub monitor is linked.
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";

/// Sends a console event when this binary runs as the interrupter.
#[test]
fn climon2_interrupter() {
    interrupter();
}

/// A relay and a hub, or `None` where `pwsh` is missing locally.
fn setup() -> Option<(RelayHome, Hub)> {
    Some((RelayHome::start(MODEL)?, Hub::new(serde_json::json!({}))?))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A failed `pair`: status 125, nothing on stdout, and `reason` on stderr.
fn assert_unpaired(output: &Output, reason: &str) {
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(text(&output.stderr), format!("climon2: error: {reason}\n"));
}

/// `c2 monitor pair <address>` in `hub`'s home with `stdin` on a pipe.
fn pair_piped(hub: &Hub, address: &str, stdin: &str) -> Output {
    hub.c2(&["monitor", "pair", address], stdin)
}

fn relays(hub: &Hub) -> Option<Value> {
    links_file(&hub.home, "relays.json")
}

/// The one relay `hub` remembers.
fn relay_record(hub: &Hub) -> Value {
    let relays = relays(hub).expect("relays.json");
    let [relay] = relays["relays"]
        .as_array()
        .unwrap()
        .clone()
        .try_into()
        .unwrap();
    relay
}

fn hub_monitors(relay: &RelayHome) -> Vec<Value> {
    let file = links_file(&relay.home, "hub-monitors.json").expect("hub-monitors.json");
    file["hub_monitors"].as_array().unwrap().clone()
}

fn identity(relay: &RelayHome) -> Value {
    links_file(&relay.home, "relay-identity.json").expect("relay-identity.json")
}

/// The key fingerprint of `hub`'s key for its first pairing.
fn hub_fingerprint(hub: &Hub) -> String {
    let relays = relays(hub).unwrap();
    fingerprint(relays["relays"][0]["public_key"].as_str().unwrap())
}

/// Pairs `hub` with `relay`, as `c2 monitor pair` does.
fn pair(hub: &Hub, relay: &mut RelayHome) {
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
}

/// How the monitor log says a link to a relay ended, or was refused.
fn why(reason: &str) -> String {
    format!("why=\"{reason}\"")
}

/// A wrong PIN for the PIN `pin`: its last digit moved on by one.
fn wrong(pin: &str) -> String {
    let digits: String = pin.chars().filter(char::is_ascii_digit).collect();
    let last = (digits.as_bytes()[7] - b'0' + 1) % 10;
    format!("{}{last}\n", &digits[..7])
}

/// PAIR-01 at the Pair layer, by command (P1, P4-5, P15-17, P19-23, CM15):
/// the relay mints, `c2 m p` takes the PIN typed with a hyphen at its
/// echoing prompt, and a second hub monitor pipes it with spaces. Pairing is
/// four messages on a connection of its own, then a link connection
/// follows. Each side shows the other's name and fingerprint, the hub
/// monitor only once its first link succeeded. Each hub monitor used a
/// fresh keypair; the relay kept its one identity and evicted no one.
#[test]
fn pair_01_c2_monitor_pair_pairs_and_then_links() {
    outside("pair_01_c2_monitor_pair_pairs_and_then_links", || {
        let Some((mut relay, hub)) = setup() else {
            return;
        };
        let before = identity(&relay);
        let relay_key = before["public_key"].as_str().unwrap().to_owned();
        let proxy = Proxy::faithful(relay.listen());
        let typed = proxy.address().to_string();

        let pin = relay.mint();
        let mut terminal = pair_in_terminal(&hub, MODEL, &typed);
        terminal.send(format!("{pin}\r")).unwrap();
        wait(&mut terminal, &hub.home, "OUTER-STATUS=0");
        let screen = terminal.screen();
        assert!(
            screen.contains(&format!("PIN: {pin}")),
            "the typing echoes: {screen}"
        );
        let paired = format!(
            "paired with {} (key fingerprint {})",
            host_name(),
            fingerprint(&relay_key)
        );
        assert!(screen.contains(&paired), "{screen}");

        let record = relay_record(&hub);
        assert_eq!(record["relay_public_key"], relay_key.as_str());
        assert_eq!(record["address"], typed.as_str(), "the address as typed");
        assert_eq!(record["disconnected"], false);
        assert!(
            record["last_linked_at"].is_u64(),
            "the first link succeeded"
        );
        let hub_key = record["public_key"].as_str().unwrap().to_owned();
        let print = fingerprint(&hub_key);
        relay.wait_for(&format!(" paired with {} {print}", host_name()));
        relay.wait_for(&format!("│  {print}"));
        assert!(!relay.screen().contains(&pin), "the invitation is consumed");
        let remembered = hub_monitors(&relay);
        assert_eq!(remembered.len(), 1);
        assert_eq!(remembered[0]["public_key"], hub_key.as_str());

        let carried = proxy.carried();
        assert_eq!(carried.len(), 2, "a pairing connection, then a link");
        let pairing = &carried[0];
        assert_eq!(pairing.to_relay[PURPOSE], 1, "the first connection pairs");
        assert_eq!(messages(&pairing.to_relay[REQUEST..]).len(), 2);
        assert_eq!(messages(&pairing.to_hub[REPLY..]).len(), 2);
        assert_eq!(carried[1].to_relay[PURPOSE], 2, "the second one links");

        let second = Hub::new(serde_json::json!({})).unwrap();
        let pin = relay.mint();
        let spaced = format!(" {} ", pin.replace('-', " "));
        let output = pair_piped(&second, &relay.listen().to_string(), &format!("{spaced}\n"));
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(text(&output.stdout), format!("{paired}\n"));
        assert!(output.stderr.is_empty(), "no prompt without a terminal");
        let other = relay_record(&second);
        assert_ne!(other["public_key"], hub_key.as_str(), "a fresh keypair");
        let keys: Vec<_> = hub_monitors(&relay)
            .iter()
            .map(|hub| hub["public_key"].clone())
            .collect();
        assert_eq!(keys, [Value::from(hub_key), other["public_key"].clone()]);
        assert_eq!(identity(&relay), before, "one identity, kept");

        drop(proxy);
        relay.stop();
    });
}

/// PAIR-04 by command (P25, CM24): an unreachable address, a relay with no
/// invitation open and a wrong PIN each fail with status 125 and say which;
/// nothing is remembered.
#[test]
fn pair_04_each_failure_is_named_with_125() {
    outside("pair_04_each_failure_is_named_with_125", || {
        let Some((mut relay, hub)) = setup() else {
            return;
        };
        let closed = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().to_string()
        };
        let output = pair_piped(&hub, &closed, "12345678\n");
        assert_eq!(output.status.code(), Some(125), "{output:?}");
        let stderr = text(&output.stderr);
        assert!(
            stderr.starts_with(&format!(
                "climon2: error: cannot reach the relay at {closed}: "
            )),
            "{stderr}"
        );

        let address = relay.listen().to_string();
        let output = pair_piped(&hub, &address, "12345678\n");
        assert_unpaired(
            &output,
            &format!("the relay at {address} has no link invitation open"),
        );

        let pin = relay.mint();
        let output = pair_piped(&hub, &address, &wrong(&pin));
        assert_unpaired(
            &output,
            &format!("pairing with the relay at {address} failed: wrong PIN or interference"),
        );
        assert!(relays(&hub).is_none_or(|relays| relays["relays"] == Value::Array(Vec::new())));
        assert!(
            relay.screen().contains(&pin),
            "the invitation is still open"
        );
        assert!(links_file(&relay.home, "hub-monitors.json").is_none());
        relay.stop();
    });
}

/// PAIR-04 (P25), interference: the on-path proxy edits one byte of the hub
/// monitor's share, and the pairing fails as "wrong PIN or interference".
#[test]
fn pair_04_an_edited_share_fails_the_pairing() {
    outside("pair_04_an_edited_share_fails_the_pairing", || {
        let Some((mut relay, hub)) = setup() else {
            return;
        };
        const EDITED: usize = REQUEST + 2 + 7;
        let proxy = Proxy::tampering(relay.listen(), |chunk, bytes| {
            let mut bytes = bytes.to_vec();
            let range = chunk.offset..chunk.offset + bytes.len();
            if chunk.connection == 0
                && chunk.direction == Direction::ToRelay
                && range.contains(&EDITED)
            {
                bytes[EDITED - chunk.offset] ^= 0x01;
            }
            bytes
        });
        let pin = relay.mint();
        let address = proxy.address().to_string();
        let output = pair_piped(&hub, &address, &format!("{pin}\n"));
        assert_unpaired(
            &output,
            &format!("pairing with the relay at {address} failed: wrong PIN or interference"),
        );
        assert!(relays(&hub).is_none());
        drop(proxy);
        relay.stop();
    });
}

/// PAIR-07 (P20): the hub monitor stops after the relay has verified its
/// confirmation and before its first pinned-key handshake. The on-path
/// proxy carries the pairing and holds back the link that follows, and a
/// Ctrl+C stops `c2 m p` while it waits: it never says "paired" and
/// remembers nothing. The relay consumed the invitation and remembers the
/// hub monitor, which its user can forget.
#[test]
fn pair_07_a_hub_monitor_stopped_before_its_first_link_is_kept_by_the_relay() {
    outside(
        "pair_07_a_hub_monitor_stopped_before_its_first_link_is_kept_by_the_relay",
        || {
            let Some((mut relay, hub)) = setup() else {
                return;
            };
            let proxy = Proxy::tampering(relay.listen(), |chunk, bytes| {
                if chunk.connection == 0 {
                    bytes.to_vec()
                } else {
                    Vec::new()
                }
            });
            let pin = relay.mint();
            let mut terminal = pair_in_terminal(&hub, MODEL, &proxy.address().to_string());
            terminal.send(format!("{pin}\r")).unwrap();
            relay.wait_for(&format!(" paired with {} ", host_name()));
            let deadline = std::time::Instant::now() + TIMEOUT;
            while proxy.carried().len() < 2 {
                assert!(std::time::Instant::now() < deadline, "no link was dialled");
                std::thread::sleep(Duration::from_millis(20));
            }
            terminal.send("\x03").unwrap();
            // The outer `pwsh` hears the Ctrl+C too and drops the rest of
            // its line, so it is asked for the status at its next prompt.
            let prompted = |screen: &str| screen.matches("OUTER> ").count() == 2;
            if terminal.wait_for_screen(TIMEOUT, prompted).is_err() {
                panic!("no prompt again:\n{}", terminal.screen());
            }
            support::enter(&mut terminal, "\"AFTER=$LASTEXITCODE\"");
            wait(&mut terminal, &hub.home, "AFTER=130");
            assert!(
                !terminal.screen().contains("paired with"),
                "{}",
                terminal.screen()
            );
            assert!(relays(&hub).is_none_or(|relays| relays["relays"] == Value::Array(Vec::new())));
            assert!(!relay.screen().contains(&pin), "the invitation is consumed");
            assert_eq!(hub_monitors(&relay).len(), 1);
            relay.press("f");
            relay.wait_for("┌ Forget a hub monitor ");
            relay.press("\x1b");
            // The next key waits until the box has closed: an Escape with a
            // letter right behind it reads as one key, Alt and that letter,
            // which closes nothing and stops nothing.
            relay.wait_for_screen(|screen| !screen.contains("┌ Forget a hub monitor "));
            drop(proxy);
            relay.stop();
        },
    );
}

/// PAIR-10 (P13-14, CM10): with stdin a pipe there is no prompt and one
/// line is read. No flag, environment variable or setting carries a PIN.
/// The address is used and remembered as typed, a host name here, never
/// checked against the relay's hint.
#[test]
fn pair_10_the_pin_comes_only_from_the_prompt_or_stdin() {
    outside(
        "pair_10_the_pin_comes_only_from_the_prompt_or_stdin",
        || {
            let Some((mut relay, hub)) = setup() else {
                return;
            };
            let pin = relay.mint();
            let typed = format!("localhost:{}", relay.listen().port());

            let flagged = hub.c2(&["monitor", "pair", &typed, "--pin", &pin], "");
            assert_eq!(flagged.status.code(), Some(2), "{flagged:?}");
            let from_env = hub.c2_with(
                &["monitor", "pair", &typed],
                "",
                &[("CLIMON2_PIN", &pin), ("PIN", &pin)],
            );
            assert_unpaired(
                &from_env,
                "a PIN is 8 digits; hyphens and spaces are ignored",
            );
            let config = hub.home.home().join("config.jsonc");
            let kept = std::fs::read_to_string(&config).unwrap();
            std::fs::write(&config, format!(r#"{{"monitor": {{"pin": "{pin}"}}}}"#)).unwrap();
            let configured = pair_piped(&hub, &typed, "");
            assert_eq!(configured.status.code(), Some(125), "{configured:?}");
            assert!(configured.stdout.is_empty());
            std::fs::write(&config, kept).unwrap();
            assert!(
                relay.screen().contains(&pin),
                "the invitation is still open"
            );

            let output = pair_piped(&hub, &typed, &format!("{pin}\nignored\n"));
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            assert!(output.stderr.is_empty(), "no prompt on a pipe: {output:?}");
            assert_eq!(relay_record(&hub)["address"], typed.as_str());
            relay.wait_for(" paired with ");
            relay.stop();
        },
    );
}

/// PAIR-01 (P20): "paired" only once the first pinned-key link succeeds. A
/// stand-in relay pairs honestly, then answers the first link with another
/// key: the command fails, prints nothing on stdout and remembers nothing.
/// The exact stand-in pairs, which shows the defect is the only difference.
#[test]
fn pair_01_a_relay_whose_first_link_fails_is_not_reported_as_paired() {
    outside(
        "pair_01_a_relay_whose_first_link_fails_is_not_reported_as_paired",
        || {
            let Some(hub) = Hub::new(serde_json::json!({})) else {
                return;
            };
            let liar = StandInRelay::start(Defect::LinksWithAnotherKey);
            let address = liar.address().to_string();
            let output = pair_piped(&hub, &address, &format!("{}\n", liar.pin()));
            assert_unpaired(
                &output,
                &format!(
                    "pairing with the relay at {address} failed: its first link did not succeed"
                ),
            );
            assert!(relays(&hub).is_none());
            liar.finish();

            let exact = StandInRelay::start(Defect::Exact);
            let output = pair_piped(&hub, &exact.address().to_string(), exact.pin());
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            let key: String = exact
                .identity()
                .as_bytes()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            assert_eq!(
                text(&output.stdout),
                format!(
                    "paired with stand-in (key fingerprint {})\n",
                    fingerprint(&key)
                )
            );
            exact.finish();
        },
    );
}

/// PAIR-08 at the Pair layer (U10-12): minting while a hub monitor is
/// linked, and a pairing that fails, change nothing: the link stays. A
/// successful pairing closes the link as "replaced by a newly paired hub
/// monitor". Until the newly paired hub monitor's own monitor links, the
/// displaced one is refused as replaced; once it is linked, the displaced
/// one, still remembered, is refused as busy.
#[test]
fn pair_08_only_a_successful_pairing_replaces_the_link() {
    outside(
        "pair_08_only_a_successful_pairing_replaces_the_link",
        || {
            let Some((mut relay, first)) = setup() else {
                return;
            };
            let second = Hub::new(serde_json::json!({})).unwrap();
            pair(&first, &mut relay);
            let mut one = first.monitor(MODEL);
            lists(&mut one, &[&[RELAYED]]);
            relay.wait_for(LINKED);

            let pin = relay.mint();
            let failed = pair_piped(&second, &relay.listen().to_string(), &wrong(&pin));
            assert_eq!(failed.status.code(), Some(125), "{failed:?}");
            relay.wait_for(LINKED);
            assert_eq!(times(&first.home, "monitor", "relay link ended"), 0);

            pair(&second, &mut relay);
            says(&first.home, "monitor", &why("replaced"), 1);
            // Its pairing command's own first link has come and gone, but the
            // new hub monitor's monitor has not linked yet, so the relay is
            // still reserved for it (owner decision on #506).
            first.leave(one);
            let one = first.monitor(MODEL);
            says(&first.home, "monitor", "relay link refused", 1);
            says(&first.home, "monitor", &why("replaced"), 2);
            let mut two = second.monitor(MODEL);
            lists(&mut two, &[&[RELAYED]]);
            relay.wait_for(&format!(" {} from ", hub_fingerprint(&second)));
            first.leave(one);
            let one = first.monitor(MODEL);
            says(&first.home, "monitor", &why("busy"), 1);
            assert_eq!(hub_monitors(&relay).len(), 2);

            second.leave(two);
            first.leave(one);
            relay.stop();
        },
    );
}

/// RLY-02-W at the Pair layer (X8, CM5, M118): while a packaged hub monitor
/// is linked, stopping the relay from its menu ends it with 0, a Ctrl+C and
/// a Ctrl+Break console event each with 130, and closing its console with
/// 129. Each time the hub monitor's link closes with the relay's reason,
/// stopping, and the monitor redials the relay started again.
#[test]
fn rly_02_w_each_stop_closes_a_hub_monitors_link_as_stopping() {
    outside(
        "rly_02_w_each_stop_closes_a_hub_monitors_link_as_stopping",
        || {
            let Some((mut relay, hub)) = setup() else {
                return;
            };
            pair(&hub, &mut relay);
            let mut monitor = hub.monitor(MODEL);
            lists(&mut monitor, &[&[RELAYED]]);
            relay.wait_for(LINKED);

            relay.press_stop();
            relay.exited(0);
            says(&relay.home, "relay", "relay stopped status=0 ", 1);
            says(&hub.home, "monitor", &why("relay stopping"), 1);

            // The outer `pwsh` hears each event too, so the relay's log
            // gives its status.
            for (count, event) in [(2, CTRL_C_EVENT), (3, CTRL_BREAK_EVENT)] {
                relay.start_again();
                relay.wait_for(LINKED);
                relay.interrupt(event);
                says(&relay.home, "relay", "relay stopped status=130 ", count - 1);
                says(&hub.home, "monitor", &why("relay stopping"), count);
            }

            relay.start_again();
            relay.wait_for(LINKED);
            relay.close();
            says(
                &relay.home,
                "relay",
                "relay stopped status=129 cause=\"signal 1\"",
                1,
            );
            says(&hub.home, "monitor", &why("relay stopping"), 4);
            assert!(
                !relay.home.logs().contains("status=143"),
                "Windows has no 143"
            );

            relay.start_again();
            relay.wait_for(LINKED);
            hub.leave(monitor);
            relay.stop();
        },
    );
}
