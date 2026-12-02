//! The links dialog's part of PAIR-01, PAIR-04 and PAIR-09 at the Pair
//! layer on Windows (#550; spec #488): a packaged hub monitor pairs with a
//! packaged relay from its links dialog, under the Windows Terminal model.
//! Expectations are the Unix suite's (`climon2-e2e`'s `links_dialog`).
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{Advertisement, Session, stand_in::StandInRelay};
use climon2_test_term::{HostModel, Terminal};
use support::{
    hub::{Hub, escape, in_box},
    pair::{RelayHome, fingerprint, host_name, links_file, outside},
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
    shows(monitor, " Links ", &[&table_row(cells)]);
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

/// The 40 characters each side of byte `at` of `text`, control characters
/// shown as escapes, for a failure to show where a secret was found.
fn around(text: &str, at: usize) -> String {
    let floor = |mut index: usize| {
        while !text.is_char_boundary(index) {
            index -= 1;
        }
        index
    };
    let from = floor(at.saturating_sub(40));
    let to = floor((at + 40).min(text.len()));
    text[from..to].escape_debug().to_string()
}

/// `text` with every terminal control sequence replaced by a space, so that
/// what was written before and after one does not read as one word.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text.chars().peekable();
    while let Some(next) = rest.next() {
        if next != '\x1b' {
            plain.push(next);
            continue;
        }
        match rest.next() {
            // A control sequence ends at its final byte, 0x40 to 0x7e.
            Some('[') => while rest.next().is_some_and(|byte| !('@'..='~').contains(&byte)) {},
            // An operating system command ends at BEL, or at ESC and a
            // backslash.
            Some(']') => {
                while let Some(byte) = rest.next() {
                    if byte == '\x07' || (byte == '\x1b' && rest.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
        plain.push(' ');
    }
    plain
}

/// Where `digits` stands alone in what the terminal received: not as part
/// of a longer word of letters, digits, `:`, `.` or `-`. Four digits come
/// up by chance inside a date, a port or a key fingerprint, and those are
/// no echo of a PIN; a PIN field that echoed them would show them alone.
/// The text around the first such place.
fn alone(received: &str, digits: &str) -> Option<String> {
    let plain = plain(received);
    let worded = |side: Option<char>| {
        side.is_some_and(|side| side.is_alphanumeric() || ":.-".contains(side))
    };
    plain.match_indices(digits).find_map(|(at, _)| {
        let before = plain[..at].chars().next_back();
        let after = plain[at + digits.len()..].chars().next();
        (!worded(before) && !worded(after)).then(|| around(&plain, at))
    })
}

/// Four digits inside a date, a port or a fingerprint are not a PIN shown;
/// alone they are, whatever control sequences stand around them.
#[test]
fn four_digits_count_as_shown_only_where_they_stand_alone() {
    for chance in [
        "last linked 2026-12-02",
        "127.0.0.1:52026",
        "7134:2026:0797",
        "\x1b[38;5;2026m",
        "\x1b]0;title 12026\x07",
    ] {
        assert_eq!(alone(chance, "2026"), None, "{chance:?}");
    }
    for shown in ["PIN  2026 ", "\x1b[1m2026\x1b[0m", "1234 2026", "2026"] {
        assert!(alone(shown, "2026").is_some(), "{shown:?}");
    }
    assert_eq!(around("ab\x1b[1mcd", 2), "ab\\u{1b}[1mcd");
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
    outside("pair_09_the_dialog_pairs_names_and_pairs_again", || {
        let Some(hub) = Hub::new(serde_json::json!({})) else {
            return;
        };
        let host = host_name();
        let taken = StandInRelay::advertising(vec![advertised(1, "taken-cmd")]);
        hub.pair(&taken.address().to_string(), taken.pin());
        hub.ran(&["monitor", "edit", "stand-in", "--name", &host]);
        let mut relay = RelayHome::start(MODEL).unwrap();
        let address = relay.listen().to_string();
        let nothing = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let unreachable = nothing.local_addr().unwrap().to_string();
        drop(nothing);
        let mut monitor = hub.monitor(MODEL);
        monitor.send("\x1dl").unwrap();
        shows(&mut monitor, " Links ", &["p Pair"]);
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
            shows(&mut monitor, " Pair with a relay ", &["Address", "PIN"]);
            monitor.send(format!("{typed}\t12345678\r")).unwrap();
            shows(&mut monitor, " Pair with a relay ", &[said]);
            escape(&mut monitor);
            shows(&mut monitor, " Links ", &["p Pair"]);
        }
        let pin = relay.mint();
        let digits: String = pin.chars().filter(char::is_ascii_digit).collect();
        let wrong = format!("{}{}", &digits[..7], (digits.as_bytes()[7] - b'0' + 1) % 10);
        monitor.send("p").unwrap();
        monitor.send(format!("{address}\t{wrong}\r")).unwrap();
        let failed =
            format!("pairing with the relay at {address} failed: wrong PIN or interference");
        shows(&mut monitor, " Pair with a relay ", &[&failed]);
        // Tried again from the same form.
        monitor.send("\x7f".repeat(8)).unwrap();
        monitor
            .send(format!("{} {}\r", &digits[..4], &digits[4..]))
            .unwrap();
        let suggests = format!("Paired. The relay suggests the name {host}.");
        let named = shows(&mut monitor, " Name the relay ", &[&suggests]);
        let print = relay_print(&hub, 1);
        assert!(
            named.contains(&format!("Its key fingerprint is {print}:")),
            "{named:?}"
        );
        assert!(named.contains(&format!("Name  {host}")), "{named:?}");
        assert_eq!(names(&hub), [host.clone(), format!("{host}-2")]);
        monitor.send("\r").unwrap();
        let refused = format!("another relay is already named {host}");
        shows(&mut monitor, " Name the relay ", &[&refused]);
        monitor.send("\x7f".repeat(host.chars().count())).unwrap();
        monitor.send("yak\r").unwrap();
        row(&mut monitor, &["yak", "Linked", RELEASE, &address]);
        assert_eq!(names(&hub), [host.clone(), "yak".to_owned()]);
        let received = String::from_utf8_lossy(&monitor.received()).into_owned();
        for (secret, what) in [
            (pin.as_str(), "the PIN as shown"),
            (digits.as_str(), "its 8 digits"),
        ] {
            let found = received.find(secret).map(|at| around(&received, at));
            assert_eq!(found, None, "{what} reached the terminal");
        }
        let found = alone(&received, &digits[4..]);
        assert_eq!(
            found, None,
            "the PIN's last four digits reached the terminal"
        );

        let own = links_file(&hub.home, "relays.json").unwrap();
        let own = fingerprint(own["relays"][1]["public_key"].as_str().unwrap());
        relay.forget(&own[..9]);
        row(&mut monitor, &["yak", "Pair again", RELEASE, &address]);
        monitor.send("\x1b[B").unwrap();
        shows(&mut monitor, " Links ", &["p Pair again  e Edit"]);
        monitor.send("p").unwrap();
        let again = format!("Pair again with yak at {address}");
        shows(
            &mut monitor,
            " Pair again ",
            &[&again, "PIN", "Enter Pair  Esc Cancel"],
        );
        let pin = relay.mint();
        monitor.send(format!("{pin}\r")).unwrap();
        let print = relay_print(&hub, 1);
        shows(
            &mut monitor,
            " Links ",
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
