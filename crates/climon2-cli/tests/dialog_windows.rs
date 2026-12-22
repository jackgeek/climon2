//! The links dialog's part of PAIR-01, PAIR-04 and PAIR-09 at the Pair
//! layer on Windows (#550; spec #488): a packaged hub monitor pairs with a
//! packaged relay from its links dialog, under the Windows Terminal model.
//! Expectations are the Unix suite's (`climon2-e2e`'s `links_dialog`).
//! Also the VS Code model's Escape, which closes the dialog each time with
//! a focus report right behind it (#1853).
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    Advertisement, Session,
    stand_in::{StandInRelay, archive},
};
use climon2_test_term::{HostModel, Terminal, give_up, shown};
use std::{env, fs};
use support::{
    drawer,
    hub::{self, Hub, LINKS, dialog_shown, escape, in_box},
    pair::{fingerprint, host_name, links_file, outside},
    still::StillLinks,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
/// The release every packaged program of this build names.
const RELEASE: &str = env!("CARGO_PKG_VERSION");

/// A session a stand-in advertises, running `command`.
fn advertised(last: u8, command: &str) -> Advertisement {
    let mut id = [0x5d; 16];
    id[6] = 0x40;
    id[8] = 0x80;
    id[15] = last;
    Advertisement::Session(Session {
        id,
        encoding: 1,
        command: command.as_bytes().to_vec(),
        arguments: Vec::new(),
        working_directory: b"C:\\".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// Waits until the box titled `title` holds a line starting with each of
/// `wanted`, and gives its lines.
fn shows(monitor: &mut Terminal, title: &str, wanted: &[&str]) -> Vec<String> {
    in_box(monitor, title, wanted)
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
    shows(monitor, LINKS, &[&table_row(cells)]);
}

/// Closes the large sessions drawer the monitor starts with, which the
/// links dialog does not open over (KEY-04, #851), then opens the dialog
/// with prefix+l.
fn open(monitor: &mut Terminal) {
    escape(monitor);
    drawer::wait_closed(monitor);
    monitor.send("\x1dl").unwrap();
    shows(monitor, LINKS, &["P Pair"]);
}

/// The key fingerprint of the relay `hub` remembers at `index`.
fn relay_print(hub: &Hub, index: usize) -> String {
    let relays = links_file(&hub.home, "relays.json").unwrap();
    fingerprint(
        relays["relays"][index]["relay_public_key"]
            .as_str()
            .unwrap(),
    )
}

/// The names `hub` remembers, in order.
fn names(hub: &Hub) -> Vec<String> {
    let relays = links_file(&hub.home, "relays.json").unwrap();
    let relays = relays["relays"].as_array().unwrap().iter();
    relays
        .map(|relay| relay["name"].as_str().unwrap().to_owned())
        .collect()
}

/// PAIR-01, PAIR-04 and PAIR-09 from the links dialog (#474, items 6 to
/// 10): the form names each of the three failures, an unreachable address,
/// a relay with no invitation open and a wrong PIN, and is tried again
/// from. A pairing with a PIN typed with a space then asks for a name
/// beside the relay's suggested one and its fingerprint; the suggested
/// name, which another relay has, is refused and another asked for. The
/// PIN never reaches the hub monitor's terminal. Once the relay forgets
/// this hub monitor, the dialog says Pair again and asks only for a PIN.
#[test]
fn pair_09_the_dialog_pairs_names_and_pairs_again() {
    outside(|| {
        let Some(hub) = Hub::new(serde_json::json!({})) else {
            return;
        };
        let host = host_name();
        let taken = StandInRelay::advertising(vec![advertised(1, "taken-cmd")]);
        hub.pair(&taken.address().to_string(), taken.pin());
        hub.ran(&["monitor", "edit", "stand-in", "--name", &host]);
        let still = StillLinks::new(archive());
        let mut relay = still.relay(MODEL).unwrap();
        let address = relay.listen().to_string();
        // Held to the end: a port let go can become a parallel test's (#1178).
        let nothing = climon2_test_term::refusing::Refusing::bind();
        let unreachable = nothing.address().to_string();
        let mut monitor = hub.framed_with(MODEL, &still.monitor());
        open(&mut monitor);
        let failures = [
            (
                unreachable.as_str(),
                format!("cannot reach the relay at {unreachable}: "),
            ),
            (
                address.as_str(),
                format!("the relay at {address} has no link invitation open"),
            ),
        ];
        for (typed, said) in &failures {
            monitor.send("p").unwrap();
            shows(
                &mut monitor,
                LINKS,
                &["Pair with a relay", "Address", "PIN"],
            );
            monitor.send(format!("{typed}\t12345678\r")).unwrap();
            shows(&mut monitor, LINKS, &["Pair with a relay", said]);
            escape(&mut monitor);
            shows(&mut monitor, LINKS, &["P Pair"]);
        }
        let pin = relay.mint();
        let digits: String = pin.chars().filter(char::is_ascii_digit).collect();
        let wrong = format!("{}{}", &digits[..7], (digits.as_bytes()[7] - b'0' + 1) % 10);
        monitor.send("p").unwrap();
        monitor.send(format!("{address}\t{wrong}\r")).unwrap();
        let failed =
            format!("pairing with the relay at {address} failed: wrong PIN or interference");
        shows(&mut monitor, LINKS, &["Pair with a relay", &failed]);
        // Tried again from the same form.
        monitor.send("\x7f".repeat(8)).unwrap();
        monitor
            .send(format!("{} {}\r", &digits[..4], &digits[4..]))
            .unwrap();
        let suggests = format!("Paired. Suggested name: {host}.");
        shows(&mut monitor, LINKS, &["Name the relay", &suggests]);
        let print = relay_print(&hub, 1);
        let print_line = format!("Its key fingerprint is {print}:");
        let name_row = format!("Name    {host}");
        // Waits for the whole form: its message can be painted before its field.
        let named = shows(
            &mut monitor,
            LINKS,
            &["Name the relay", &suggests, &print_line, &name_row],
        );
        assert!(named.contains(&print_line), "{named:?}");
        assert!(named.contains(&name_row), "{named:?}");
        assert_eq!(names(&hub), [host.clone(), format!("{host}-2")]);
        monitor.send("\r").unwrap();
        let refused = format!("another relay is already named {host}");
        shows(&mut monitor, LINKS, &["Name the relay", &refused]);
        monitor.send("\x7f".repeat(host.chars().count())).unwrap();
        monitor.send("yak\r").unwrap();
        row(&mut monitor, &["yak", "Linked", RELEASE, &address]);
        assert_eq!(names(&hub), [host.clone(), "yak".to_owned()]);
        let received = String::from_utf8_lossy(&monitor.received()).into_owned();
        assert_eq!(shown::pin(&received, &pin, &digits), None);

        let own = links_file(&hub.home, "relays.json").unwrap();
        let own = fingerprint(own["relays"][1]["public_key"].as_str().unwrap());
        relay.forget(&own[..9]);
        row(&mut monitor, &["yak", "Pair again", RELEASE, &address]);
        monitor.send("\x1b[B").unwrap();
        shows(&mut monitor, LINKS, &["P Pair again  E Edit"]);
        monitor.send("p").unwrap();
        let again = format!("Pair again with yak at {address}");
        shows(
            &mut monitor,
            LINKS,
            &["Pair again", &again, "PIN", "Enter Pair  Esc Cancel"],
        );
        let pin = relay.mint();
        monitor.send(format!("{pin}\r")).unwrap();
        let print = relay_print(&hub, 1);
        shows(
            &mut monitor,
            LINKS,
            &[&format!("paired with yak (key fingerprint {print})")],
        );
        row(&mut monitor, &["yak", "Linked", RELEASE, &address]);
        assert_eq!(names(&hub), [host, "yak".to_owned()]);

        escape(&mut monitor);
        hub.leave(monitor);
        taken.finish();
        relay.stop();
    });
}

/// Whether the product is a release archive, which has no test hooks.
fn archive() -> bool {
    env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

/// #1853: VS Code answers the monitor's kitty keyboard query, so the monitor
/// turns the protocol on and VS Code sends Escape as `CSI 27 u`, which ConPTY
/// passes on whole. An Escape with a focus report behind it in one write,
/// then another, closes a modal each time: the forget confirmation, then the
/// links dialog under it. A raw Escape byte sent that way never arrives. In a
/// test build the monitor's wait for the answer stands still, so it always
/// turns the protocol on; the archive's wait is real, so there an Escape the
/// host does not yet send whole goes as [`escape`] sends it.
#[test]
fn vs_codes_escapes_close_a_modal_each_with_a_focus_report_right_behind_them() {
    outside(|| {
        let Some(hub) = Hub::new(serde_json::json!({})) else {
            return;
        };
        let relay = StandInRelay::advertising(vec![advertised(1, "stand-in-cmd")]);
        hub.pair(&relay.address().to_string(), relay.pin());
        let clock = hub.home.home().join("query-clock");
        fs::write(&clock, "=0").unwrap();
        let clock = clock.to_string_lossy();
        let still = StillLinks::new(archive());
        let mut environment = still.monitor();
        environment.push(("CLIMON2_MONITOR_QUERY_CLOCK", clock.as_ref()));
        let mut monitor = hub.framed_with(HostModel::VsCode, &environment);
        if !archive() {
            give_up::wait_for("the kitty keyboard protocol", || {
                monitor.disambiguates_escape().then_some(())
            });
        }
        open(&mut monitor);
        for _ in 0..3 {
            monitor.send("\x1b[3~").unwrap();
            hub::shows(&mut monitor, "Forget stand-in?");
            if monitor.disambiguates_escape() {
                monitor.send("\x1b[27u\x1b[I\x1b[27u\x1b[I").unwrap();
            } else {
                escape(&mut monitor);
                escape(&mut monitor);
            }
            let closed = monitor.wait_for_screen(|screen| !dialog_shown(screen));
            assert!(closed.is_ok(), "{closed:?}");
            monitor.send("\x1dl").unwrap();
            shows(&mut monitor, LINKS, &["P Pair"]);
        }
        escape(&mut monitor);
        hub.leave(monitor);
        relay.finish();
    });
}
