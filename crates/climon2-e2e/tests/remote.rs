//! #502 (spec #488): the Pair layer of ADV-01, ADV-03, ADV-04, ADV-05 and
//! SEL-04. Packaged relays, each in its own climon2 home with real session
//! daemons, advertise their sessions to a packaged hub monitor over
//! loopback, and the hub monitor lists them in its sessions drawer beside its
//! local sessions, with a machine column, each with the status its session
//! stream reports (#503). Link peer stand-ins play relays
//! whose sessions share an ID with a local one. Expectations come from the
//! advertisement (#195), selector (#199) and limits (#412) resolutions.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::{Advertisement, Session};
use climon2_test_term::{AnsiColor, Cell, Color, give_up, look};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::Value;
use std::fs;
use support::{
    Package, UNTIMED, kill_session,
    library::archive,
    pair::{
        HUB_COLS, RelayHome, StillLinks, hub_monitor, hub_monitor_in, kept, leave, lists, pair,
        pair_piped, rename, says,
    },
    stand_in::StandInRelay,
};

/// The kept session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";

/// ADV-01, ADV-03 and SEL-04 at the Pair layer: two relays, one of them
/// running inside a session of its own, advertise every live session in
/// their homes but that one. The hub monitor lists them in one list beside
/// its local session, with a machine column between status and title:
/// blank, or the name it knows each relay by as a chip (#1474), and each
/// remote session's
/// status as its own session stream reports it (#503). A session started
/// on a relay's machine after the link appears, and one ended there stays
/// with its outcome, as a local session that was connected does.
/// Searching a relay's name lists only its sessions. The small drawer lists
/// them in the same order, each remote one with its machine.
#[test]
fn adv_01_two_relays_sessions_join_the_hub_monitors_list_by_machine() {
    let hub = Package::new();
    let local = kept(&hub, &UNTIMED[0].argv);
    let mut zebra = RelayHome::start_in_session();
    let mut yak = RelayHome::start();
    pair(&hub, &mut zebra);
    pair(&hub, &mut yak);
    rename(&hub, &["zebra", "yak"]);

    let mut monitor = hub_monitor(&hub);
    lists(
        &mut monitor,
        &[
            &[UNTIMED[0].command],
            &["Idle", "zebra", RELAYED],
            &["Idle", "yak", RELAYED],
        ],
    );
    assert!(!monitor.screen().contains("relay --listen"), "own session");

    let later = kept(&yak.package, &UNTIMED[1].argv);
    lists(
        &mut monitor,
        &[
            &[UNTIMED[0].command],
            &["zebra", RELAYED],
            &["yak", RELAYED],
            &["yak", UNTIMED[1].command],
        ],
    );
    kill_session(&yak.package, &later);
    lists(
        &mut monitor,
        &[
            &[UNTIMED[0].command],
            &["zebra", RELAYED],
            &["yak", RELAYED],
            &["Failed", "yak", UNTIMED[1].command],
        ],
    );

    monitor.send("zebra").unwrap();
    lists(&mut monitor, &[&["zebra", RELAYED]]);
    monitor.send("\x7f\x7f\x7f\x7f\x7fyak").unwrap();
    lists(
        &mut monitor,
        &[&["yak", RELAYED], &["Failed", "yak", UNTIMED[1].command]],
    );

    // The small drawer's rows, in the same order: a remote session's
    // machine alone, in bright black, at the right of its third line, and
    // nothing for the local one.
    monitor.send("\x7f\x7f\x7f").unwrap();
    let large = lists(
        &mut monitor,
        &[
            &[UNTIMED[0].command],
            &["zebra", RELAYED],
            &["yak", RELAYED],
            &["Failed", "yak", UNTIMED[1].command],
        ],
    );
    let order: Vec<&str> = large
        .iter()
        .map(|row| {
            let machines = ["zebra", "yak"];
            let found = machines.into_iter().find(|name| row.contains(name));
            found.unwrap_or_default()
        })
        .collect();
    monitor.send("\x1b\x1b[I\x13").unwrap();
    let columns = usize::from(HUB_COLS) / 5;
    let small = |screen: &str| {
        let rows = look::small_rows(screen, columns);
        let machines: Vec<&str> = rows.iter().map(|row| row.third.as_str()).collect();
        // A blank cell and the drawer's edge follow it; the selected row's
        // frame moves it in by one cell more.
        let drawn = |row: &look::SmallRow| {
            let end = columns - 2 - usize::from(row.selected);
            let start = end - row.third.len();
            let cells = &monitor.cells(row.at + 2)[start..end];
            let text: String = cells.iter().map(|cell| cell.text.as_str()).collect();
            // Plain bright black, or on the highlighted row, reversed on
            // this host, the row's own style.
            let gray = Color::Ansi(AnsiColor::BrightBlack);
            let plain = |cell: &Cell| {
                cell.foreground == [gray, Color::Default][usize::from(cell.rendition.inverse)]
            };
            text == row.third && cells.iter().all(plain)
        };
        !support::drawer::any(screen) && machines == order && rows.iter().all(drawn)
    };
    let shown = give_up::poll_for(|| small(&monitor.screen()).then_some(()));
    if shown.is_none() {
        panic!("{order:?} never in the small drawer:\n{}", monitor.screen());
    }

    leave(monitor);
    kill_session(&hub, &local);
    zebra.stop();
    yak.stop();
    hub.assert_clean();
}

/// The process ID of the daemon of `package`'s session `id`.
fn daemon(package: &Package, id: &str) -> Pid {
    let path = package
        .isolation
        .climon2_home()
        .join("sessions")
        .join(format!("{id}.pty"));
    let metadata: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    Pid::from_raw(metadata["daemon_pid"].as_i64().unwrap() as i32)
}

/// ADV-04 at the Pair layer: a session whose daemon stops answering is not
/// withdrawn; once it ends its row, which was connected through its
/// session stream (#503), stays with its outcome. After the relay
/// restarts, the hub monitor redials and takes its fresh snapshot: a
/// session ended while the link was down is not advertised again, and its
/// connected row stays Disconnected with its history.
#[test]
fn adv_04_only_proof_withdraws_a_session_and_a_reconnect_takes_a_fresh_snapshot() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let stopped = kept(&relay.package, &UNTIMED[1].argv);
    let ended = kept(&relay.package, &UNTIMED[2].argv);
    let mut monitor = hub_monitor(&hub);
    let all: [&[&str]; 3] = [
        &["yak", RELAYED],
        &["yak", UNTIMED[1].command],
        &["yak", UNTIMED[2].command],
    ];
    lists(&mut monitor, &all);

    let paused = daemon(&relay.package, &stopped);
    kill(paused, Signal::SIGSTOP).unwrap();
    // Against an archive, the release-timing suite holds 6 s here (#1820).
    climon2_test_term::release_timing::hold("adv-04 stopped");
    // The relay's discovery finds the stopped daemon unanswering, which a
    // test build's relay logs, and keeps it advertised. A release archive
    // logs no DEBUG: there the scenario holds only the listing, and how
    // long the relay keeps it in real time belongs to the release-timing
    // suite (#1820).
    if !archive() {
        let uncertain = format!("session uncertain, kept advertised session={stopped}");
        says(&relay.package, "relay", &uncertain, 1);
    }
    lists(&mut monitor, &all);
    kill(paused, Signal::SIGCONT).unwrap();
    kill_session(&relay.package, &stopped);
    let failed: &[&str] = &["Failed", "yak", UNTIMED[1].command];
    lists(
        &mut monitor,
        &[&["yak", RELAYED], failed, &["yak", UNTIMED[2].command]],
    );

    relay.restart(|package| kill_session(package, &ended));
    lists(
        &mut monitor,
        &[
            &["Idle", "yak", RELAYED],
            failed,
            &["Disconnected", "yak", UNTIMED[2].command],
        ],
    );

    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// A session a stand-in advertises: `id` running `command`.
fn advertised(id: &str, command: &str) -> Advertisement {
    let id: climon2_core::SessionId = id.parse().unwrap();
    Advertisement::Session(Session {
        id: id.bytes(),
        encoding: 1,
        command: command.as_bytes().to_vec(),
        arguments: Vec::new(),
        working_directory: b"/".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// ADV-05 at the Pair layer: two stand-in relays each advertise a session
/// with the session ID of the hub monitor's local session. The three are
/// three rows, never merged.
#[test]
fn adv_05_one_session_id_locally_and_on_two_relays_is_three_rows() {
    let hub = Package::new();
    let local = kept(&hub, &UNTIMED[0].argv);
    let alpha = StandInRelay::advertising(vec![advertised(&local, "alpha-copy")]);
    let beta = StandInRelay::advertising(vec![advertised(&local, "beta-copy")]);
    for stand_in in [&alpha, &beta] {
        let pin = format!("{}\n", stand_in.pin());
        let output = pair_piped(&hub, &stand_in.address().to_string(), &pin, &[]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
    }
    rename(&hub, &["alpha", "beta"]);
    let still = StillLinks::new(&hub);
    let mut monitor = hub_monitor_in(&hub, serde_json::json!({}), &still.monitor());
    lists(
        &mut monitor,
        &[
            &[UNTIMED[0].command],
            &["alpha", "alpha-copy"],
            &["beta", "beta-copy"],
        ],
    );
    leave(monitor);
    alpha.finish();
    beta.finish();
    kill_session(&hub, &local);
    hub.assert_clean();
}
