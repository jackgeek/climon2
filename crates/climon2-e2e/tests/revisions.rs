//! #508 (spec #488): the Monitor and Pair layers of REV-02, REV-05 and
//! REV-06. Link peer stand-ins play relays that share no link revision with
//! the packaged hub monitor, and relays that report other release versions;
//! a packaged relay serves sessions of two installed releases. Expectations
//! come from the version compatibility (#196), selector (#199) and redial
//! (#477) resolutions.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_fixtures::second_release::VERSION as SECOND;
use climon2_link::{Advertisement, Session};
use serde_json::json;
use std::fs;
use support::{
    Package,
    forker::Forker,
    library::install_second_release,
    pair::{
        RelayHome, StillLinks, hub_monitor, hub_monitor_in, leave, links_file, lists, pair,
        pair_piped, rename, says,
    },
    scripted,
    stand_in::{Defect, StandInRelay},
};

/// A session a stand-in advertises, running `command`.
fn advertised(last: u8, command: &str) -> Advertisement {
    let mut id = [0x5e; 16];
    id[6] = 0x40;
    id[8] = 0x80;
    id[15] = last;
    Advertisement::Session(Session {
        id,
        encoding: 1,
        command: command.as_bytes().to_vec(),
        arguments: Vec::new(),
        working_directory: b"/".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// Pairs `hub` with the advertising stand-in `relay`, as `c2 monitor pair`
/// does.
fn paired(hub: &Package, relay: &StandInRelay) {
    let pin = format!("{}\n", relay.pin());
    let output = pair_piped(hub, &relay.address().to_string(), &pin, &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Everything `package`'s monitors wrote to their general logs.
fn monitor_log(package: &Package) -> String {
    let logs = package.logs().into_iter().filter(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        name.starts_with("monitor-")
    });
    logs.map(|path| fs::read_to_string(path).unwrap()).collect()
}

/// `relays`, a hub's `relays.json`, without each relay's `last_linked_at`,
/// which every link moves (#512).
fn unlinked(mut relays: serde_json::Value) -> serde_json::Value {
    for relay in relays["relays"].as_array_mut().unwrap() {
        relay.as_object_mut().unwrap().remove("last_linked_at");
    }
    relays
}

/// When each relay in `relays` last linked.
fn linked_at(relays: &serde_json::Value) -> Vec<serde_json::Value> {
    let all = relays["relays"].as_array().unwrap();
    all.iter()
        .map(|relay| relay["last_linked_at"].clone())
        .collect()
}

/// What a test build's hub monitor logs once its link's thread, with the
/// links' clock standing still `at` milliseconds past its origin, has
/// looked at its redial wait and kept it (`hook_clock::kept`).
fn redial_kept(at: u64) -> String {
    format!("test hook: redial wait kept at {at} ms on a clock standing still")
}

/// REV-02 at the Monitor layer (V15-17, K8, #199 item 2): a relay that
/// comes back sharing no link revision with the packaged hub monitor
/// refuses its link. The relay's row says `Upgrade` instead of what a lost
/// link leaves, and the monitor's log names both lists and the machine to
/// upgrade. The relay is dialled again only at the slow pace, not after
/// the ordinary second, and its pairing is kept.
#[test]
fn rev_02_an_incompatible_relays_rows_say_upgrade_in_the_hub_monitor() {
    let hub = Package::new();
    let relay = StandInRelay::advertising(vec![advertised(1, "alpha-copy")]);
    paired(&hub, &relay);
    rename(&hub, &["alpha"]);
    let before = links_file(&hub, "relays.json").unwrap();
    let links = StillLinks::new(&hub);
    let steady = json!({"limits": {"retry": {"jitter_percent": 0}}});
    let mut monitor = hub_monitor_in(&hub, steady, &links.monitor());
    lists(&mut monitor, &[&["alpha", "alpha-copy"]]);

    relay.refuse();
    // In a test build the links' clock stands still: the drop's ordinary
    // first second is moved past, and the refused redial comes at 1000 ms.
    // The monitor then waits the slow pace: kept a millisecond short of
    // the minute, it has dialled no more, and at the minute it dials again.
    // A release archive has no hook: there the scenario holds only the
    // refusal, and the real-time pace belongs to the release-timing suite
    // (#1820).
    let clock = links.monitor_clock();
    if let Some(clock) = clock {
        says(&hub, "monitor", &redial_kept(0), 1);
        clock.set(1_000);
    }
    lists(&mut monitor, &[&["Upgrade", "alpha", "alpha-copy"]]);
    let refused_at = linked_at(&links_file(&hub, "relays.json").unwrap());
    // Against an archive, the release-timing suite holds 3 s here (#1820).
    climon2_test_term::release_timing::hold("rev-02 refused");
    if let Some(clock) = clock {
        says(&hub, "monitor", &redial_kept(1_000), 1);
        clock.set(60_999);
        says(&hub, "monitor", &redial_kept(60_999), 1);
    }
    assert_eq!(relay.refused(), 1, "redialled before the slow pace");
    lists(&mut monitor, &[&["Upgrade", "alpha", "alpha-copy"]]);
    if let Some(clock) = clock {
        clock.set(61_000);
        let redialled =
            climon2_test_term::give_up::poll_for(|| (relay.refused() == 2).then_some(()));
        assert!(redialled.is_some(), "not redialled at the slow pace");
    }
    // The refusal changes nothing the pairing keeps, and is no link: it
    // does not move when the relay last linked. The monitor's own first
    // link did move it past pairing, so only the pairing's other fields
    // are compared with `before`.
    let after = links_file(&hub, "relays.json").unwrap();
    assert_eq!(unlinked(after.clone()), unlinked(before));
    assert_eq!(linked_at(&after), refused_at);

    leave(monitor);
    relay.finish();
    let refused = "relay link refused: it shares no link revision with this monitor \
                   (relay 2, 3; monitor 1): upgrade climon2 on this machine";
    let log = monitor_log(&hub);
    assert_eq!(log.matches(refused).count(), 1, "{log}");
    hub.assert_clean();
}

/// REV-02 with `c2 monitor pair` (V15-16, CM24): pairing with a relay that
/// shares no link revision fails with 125, both lists and the machine to
/// upgrade on stderr, and remembers nothing.
#[test]
fn rev_02_pairing_with_an_incompatible_relay_names_the_machine_to_upgrade() {
    let hub = Package::new();
    let relay = StandInRelay::start(Defect::SharesNoRevision);
    let address = relay.address().to_string();
    let output = pair_piped(&hub, &address, &format!("{}\n", relay.pin()), &[]);
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!(
            "climon2: error: pairing with the relay at {address} failed: it shares no link \
             revision with this monitor (relay 2, 3; monitor 1): upgrade climon2 on this machine\n"
        )
    );
    assert!(links_file(&hub, "relays.json").is_none());
    relay.finish();
    hub.assert_clean();
}

/// REV-05 at the Pair layer (V14, R16): relays that state an older, a newer
/// and a malformed release version in their Hello are linked and listed
/// exactly as the release under test's own relay would be. The hub
/// monitor needs none of their releases, and its log records each link
/// with the release as stated, its control characters removed.
#[test]
fn rev_05_relays_of_other_releases_are_listed_alike() {
    let hub = Package::new();
    let releases = ["0.0.1", "99.12.7", "not\u{1b}[2J-a-version"];
    let relays: Vec<_> = releases
        .iter()
        .zip(1..)
        .map(|(release, last)| {
            let relay = StandInRelay::advertising_as(
                release,
                vec![advertised(last, &format!("{last}-copy"))],
            );
            paired(&hub, &relay);
            relay
        })
        .collect();
    rename(&hub, &["older", "newer", "odd"]);
    // Every relay links once however long the scenario takes (#1877).
    let still = StillLinks::new(&hub);
    let mut monitor = hub_monitor_in(&hub, json!({}), &still.monitor());
    lists(
        &mut monitor,
        &[
            &["older", "1-copy"],
            &["newer", "2-copy"],
            &["odd", "3-copy"],
        ],
    );
    leave(monitor);
    relays.into_iter().for_each(StandInRelay::finish);
    let log = monitor_log(&hub);
    for (name, release) in [
        ("older", "0.0.1"),
        ("newer", "99.12.7"),
        ("odd", "not[2J-a-version"),
    ] {
        let linked = format!("relay linked relay=\"{name}\" release=\"{release}\"");
        assert_eq!(log.matches(&linked).count(), 1, "{log}");
    }
    hub.assert_clean();
}

/// The kept session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";

/// A kept session of the second-release fixture on `package`'s
/// machine, made by that release's CLI and served by its daemon, whose
/// title names the daemon's release until `$HOME/finish` exists; its ID.
fn second_release_session(package: &Package) -> String {
    let script = r#": second; until [ -e "$HOME/finish" ]; do
printf '\033]2;daemon:%s\007' "${CLIMON2_SECOND_RELEASE_DAEMON:-none}"; sleep 0.5; done"#;
    let cli = format!("{SECOND}/climon2-cli");
    let output = scripted(
        package,
        &cli,
        &["exec", "--detached", "/bin/bash", "-c", script],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Waits until `package`'s monitor log holds `text`.
fn monitor_logged(package: &Package, text: &str) {
    let reached = climon2_test_term::give_up::poll_for(|| {
        (monitor_log(package).contains(text)).then_some(())
    });
    assert!(reached.is_some(), "{}", monitor_log(package));
}

/// REV-06 at the Pair layer (V11-13): the relay's machine runs a session of
/// the release under test and one of the second-release fixture, 0.0.97,
/// which the hub monitor's machine does not have. The hub monitor drives
/// both through the relay, which runs each through its own release's
/// client library: the fixture's session shows the title its own daemon
/// gives it. Once that session's version folder is gone, the session is
/// still advertised and opening it is a failed start naming the cause.
#[test]
fn rev_06_the_relay_serves_each_session_through_its_own_release() {
    let hub = Package::new();
    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    // Installed before the relay starts, which would otherwise restart
    // into it (#509).
    let mut relay = RelayHome::start_private_after(|package| {
        let current = package.executable_home().join("current");
        let named = fs::read(&current).unwrap();
        install_second_release(package);
        fs::write(&current, &named).unwrap();
    });
    let executables = relay.package.executable_home();
    let second = second_release_session(&relay.package);
    forker.stop();
    assert!(!hub.executable_home().join(SECOND).exists());
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);

    let mut monitor = hub_monitor(&hub);
    let second_row = format!("daemon:{SECOND}");
    lists(&mut monitor, &[&["yak", RELAYED], &["yak", &second_row]]);
    leave(monitor);

    let folder = executables.join(SECOND);
    let hidden = executables.join(format!("{SECOND}.hidden"));
    relay.restart(|_| fs::rename(&folder, &hidden).unwrap());
    let mut monitor = hub_monitor(&hub);
    lists(
        &mut monitor,
        &[&["yak", RELAYED], &["Unavailable", "yak", "-c : second"]],
    );
    monitor_logged(&hub, "the session's release is not installed on the relay");
    leave(monitor);

    fs::rename(&hidden, &folder).unwrap();
    let cli = format!("{SECOND}/climon2-cli");
    let killed = scripted(&relay.package, &cli, &["kill", &second]);
    assert_eq!(killed.status.code(), Some(0), "{killed:?}");
    relay.stop();
    hub.assert_clean();
}
