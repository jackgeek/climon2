//! #508 (spec #488): the Monitor and Pair layers of REV-02 and REV-05. Link
//! peer stand-ins play relays that share no link revision with the packaged
//! hub monitor, and relays that report other release versions. Expectations
//! come from the version compatibility (#196), selector (#199) and redial
//! (#477) resolutions.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::{Advertisement, Session};
use std::{fs, thread, time::Duration};
use support::{
    Package,
    pair::{hub_monitor, leave, links_file, lists, pair_piped, rename},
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
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["alpha", "alpha-copy"]]);

    relay.refuse();
    lists(&mut monitor, &[&["Upgrade", "alpha", "alpha-copy"]]);
    thread::sleep(Duration::from_secs(3));
    assert_eq!(relay.refused(), 1, "redialled before the slow pace");
    lists(&mut monitor, &[&["Upgrade", "alpha", "alpha-copy"]]);
    assert_eq!(links_file(&hub, "relays.json").unwrap(), before);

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
    let mut monitor = hub_monitor(&hub);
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
