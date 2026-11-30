//! The Pair layer of ADV-01, ADV-03, ADV-04 and ADV-05 on Windows (#550;
//! spec #488). Packaged relays, each in its own climon2 home with real
//! session daemons, advertise their sessions to a packaged hub monitor over
//! loopback, under the Windows Terminal model, and the hub monitor lists
//! them beside its local sessions with a machine column. Link peer
//! stand-ins play relays whose sessions share an id with a local one.
//! Expectations are the Unix suite's (`climon2-e2e`'s `remote`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{Advertisement, Session, stand_in::StandInRelay};
use climon2_test_term::HostModel;
use std::{thread, time::Duration};
use support::{
    hub::{Hub, lists},
    pair::{RELAYED, RelayHome, outside},
    processes,
    remote::kill_session,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;

/// A session program titled `$Title` that runs until the work folder holds
/// `finish`.
fn titled(title: &str) -> String {
    format!(
        "param($Dir)\n\
         [Console]::Write(\"$([char]27)]2;{title}$([char]7)\")\n\
         while (-not (Test-Path \"$Dir\\finish\")) {{ Start-Sleep -Milliseconds 100 }}\n"
    )
}

/// Pairs `hub` with `relay` and names it `name`.
fn paired(hub: &Hub, relay: &mut RelayHome, name: &str) {
    let pin = relay.mint();
    let said = hub.pair(&relay.listen().to_string(), &pin);
    let suggested = said
        .strip_prefix("paired with ")
        .and_then(|rest| rest.split(" (key fingerprint ").next())
        .unwrap()
        .to_owned();
    hub.ran(&["monitor", "edit", &suggested, "--name", name]);
}

/// ADV-01, ADV-03 and LSEL-01 at the Pair layer: two relays, one of them
/// running inside a session of its own, advertise every live session in
/// their homes but that one. The hub monitor lists them in one list beside
/// its local session, with a machine column: `local`, or the name it knows
/// each relay by. A session started on a relay's machine after the link
/// appears, and one ended there stays with its outcome. Searching a
/// relay's name lists only its sessions.
#[test]
fn adv_01_two_relays_sessions_join_the_hub_monitors_list_by_machine() {
    outside(
        "adv_01_two_relays_sessions_join_the_hub_monitors_list_by_machine",
        || {
            let Some(hub) = Hub::new(serde_json::json!({})) else {
                return;
            };
            hub.local("Here");
            let mut zebra = RelayHome::start_in_session(MODEL).unwrap();
            let mut yak = RelayHome::start(MODEL).unwrap();
            paired(&hub, &mut zebra, "zebra");
            paired(&hub, &mut yak, "yak");

            let mut monitor = hub.monitor(MODEL);
            lists(
                &mut monitor,
                &[&["local", "Here"], &["zebra", RELAYED], &["yak", RELAYED]],
            );
            assert!(!monitor.screen().contains("--listen"), "its own session");

            let later = yak.headless(&titled("Later"));
            lists(
                &mut monitor,
                &[
                    &["local", "Here"],
                    &["zebra", RELAYED],
                    &["yak", RELAYED],
                    &["yak", "Later"],
                ],
            );
            kill_session(&yak, &later);
            lists(
                &mut monitor,
                &[
                    &["local", "Here"],
                    &["zebra", RELAYED],
                    &["yak", RELAYED],
                    &["Failed", "yak", "Later"],
                ],
            );

            monitor.send("zebra").unwrap();
            lists(&mut monitor, &[&["zebra", RELAYED]]);
            monitor.send("\x7f\x7f\x7f\x7f\x7fyak").unwrap();
            lists(
                &mut monitor,
                &[&["yak", RELAYED], &["Failed", "yak", "Later"]],
            );

            hub.leave(monitor);
            hub.finish();
            zebra.stop();
            yak.stop();
        },
    );
}

/// ADV-04 at the Pair layer: a session whose daemon stops answering, its
/// threads suspended, is not withdrawn; once it ends its row, which was
/// connected through its session stream, stays with its outcome. After
/// the relay restarts, the hub monitor redials and takes its fresh
/// snapshot: a session ended while the link was down is not advertised
/// again, and its connected row stays Disconnected with its history.
#[test]
fn adv_04_only_proof_withdraws_a_session_and_a_reconnect_takes_a_fresh_snapshot() {
    outside(
        "adv_04_only_proof_withdraws_a_session_and_a_reconnect_takes_a_fresh_snapshot",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            let hub = Hub::new(serde_json::json!({})).unwrap();
            paired(&hub, &mut relay, "yak");
            let stopped = relay.headless(&titled("Stopped"));
            let ended = relay.headless(&titled("Ended"));
            let mut monitor = hub.monitor(MODEL);
            let all: [&[&str]; 3] = [&["yak", RELAYED], &["yak", "Stopped"], &["yak", "Ended"]];
            lists(&mut monitor, &all);

            let daemon = relay
                .home
                .sessions()
                .into_iter()
                .find(|session| session.session_id.to_string() == stopped)
                .expect("the stopped session's metadata")
                .daemon_pid;
            processes::suspend(daemon);
            thread::sleep(Duration::from_secs(6));
            lists(&mut monitor, &all);
            processes::resume(daemon);
            kill_session(&relay, &stopped);
            let failed: &[&str] = &["Failed", "yak", "Stopped"];
            lists(
                &mut monitor,
                &[&["yak", RELAYED], failed, &["yak", "Ended"]],
            );

            relay.press_stop();
            relay.exited(0);
            kill_session(&relay, &ended);
            relay.start_again();
            lists(
                &mut monitor,
                &[&["yak", RELAYED], failed, &["Disconnected", "yak", "Ended"]],
            );

            hub.leave(monitor);
            relay.stop();
        },
    );
}

/// A session a stand-in advertises: `id` running `command`.
fn advertised(id: &str, command: &str) -> Advertisement {
    let id: climon2_core::SessionId = id.parse().unwrap();
    Advertisement::Session(Session {
        id: id.bytes(),
        encoding: 1,
        command: command.as_bytes().to_vec(),
        arguments: Vec::new(),
        working_directory: b"C:\\".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// ADV-05 at the Pair layer: two stand-in relays each advertise a session
/// with the session id of the hub monitor's local session. The three are
/// three rows, never merged.
#[test]
fn adv_05_one_session_id_locally_and_on_two_relays_is_three_rows() {
    outside(
        "adv_05_one_session_id_locally_and_on_two_relays_is_three_rows",
        || {
            let Some(hub) = Hub::new(serde_json::json!({})) else {
                return;
            };
            let local = hub.local("Here");
            let alpha = StandInRelay::advertising(vec![advertised(&local, "alpha-copy")]);
            let beta = StandInRelay::advertising(vec![advertised(&local, "beta-copy")]);
            for (stand_in, name) in [(&alpha, "alpha"), (&beta, "beta")] {
                hub.pair(&stand_in.address().to_string(), stand_in.pin());
                hub.ran(&["monitor", "edit", "stand-in", "--name", name]);
            }
            let mut monitor = hub.monitor(MODEL);
            lists(
                &mut monitor,
                &[
                    &["local", "Here"],
                    &["alpha", "alpha-copy"],
                    &["beta", "beta-copy"],
                ],
            );
            hub.leave(monitor);
            alpha.finish();
            beta.finish();
            hub.finish();
        },
    );
}
