//! The Pair layer of REV-05 and REV-06-W on Windows (#550; spec #488). Link
//! peer stand-ins play relays that report other release versions, and a
//! packaged relay serves sessions of two installed releases: the release
//! under test and the second-release fixture (`climon2-second-release`),
//! built for Windows and installed beside it as release 0.0.97, under the
//! Windows Terminal model. Expectations are the Unix suite's
//! (`climon2-e2e`'s `revisions`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{Advertisement, Session, stand_in::StandInRelay};
use climon2_test_term::{HostModel, controlled_pwsh};
use std::{
    fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use support::{
    TIMEOUT,
    hub::{Hub, lists},
    pair::{RELAYED, RelayHome, host_name, logged, outside},
    release::{SECOND, install_second_release},
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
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
        working_directory: b"C:\\".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// REV-05 at the Pair layer (V14, R16): relays that state an older, a newer
/// and a malformed release version in their Hello are linked and listed
/// exactly as the release under test's own relay would be. The hub monitor
/// needs none of their releases, and its log records each link with the
/// release as stated, its control characters removed.
#[test]
fn rev_05_relays_of_other_releases_are_listed_alike() {
    outside("rev_05_relays_of_other_releases_are_listed_alike", || {
        let Some(hub) = Hub::new(serde_json::json!({})) else {
            return;
        };
        let releases = ["0.0.1", "99.12.7", "not\u{1b}[2J-a-version"];
        let names = ["older", "newer", "odd"];
        let suggested = ["stand-in", "stand-in-2", "stand-in-3"];
        let relays: Vec<_> = releases
            .iter()
            .zip(1..)
            .map(|(release, last)| {
                let relay = StandInRelay::advertising_as(
                    release,
                    vec![advertised(last, &format!("{last}-copy"))],
                );
                hub.pair(&relay.address().to_string(), relay.pin());
                relay
            })
            .collect();
        for (from, to) in suggested.iter().zip(names) {
            hub.ran(&["monitor", "edit", from, "--name", to]);
        }
        let mut monitor = hub.monitor(MODEL);
        lists(
            &mut monitor,
            &[
                &["older", "1-copy"],
                &["newer", "2-copy"],
                &["odd", "3-copy"],
            ],
        );
        hub.leave(monitor);
        relays.into_iter().for_each(StandInRelay::finish);
        let log = logged(&hub.home, "monitor-");
        for (name, release) in [
            ("older", "0.0.1"),
            ("newer", "99.12.7"),
            ("odd", "not[2J-a-version"),
        ] {
            let linked = format!("relay linked relay=\"{name}\" release=\"{release}\"");
            assert_eq!(log.matches(&linked).count(), 1, "{log}");
        }
    });
}

/// A headless session of the second-release fixture on `relay`'s machine,
/// made by that release's CLI and served by its daemon, whose title names
/// the daemon's release until the work folder holds `finish`; its id.
fn second_release_session(relay: &RelayHome) -> String {
    let work = relay.home.0.path().join("work");
    let script = work.join("second.ps1");
    fs::write(
        &script,
        r#"param($Dir)
$e = [char]27; $b = [char]7
$release = if ($env:CLIMON2_SECOND_RELEASE_DAEMON) { $env:CLIMON2_SECOND_RELEASE_DAEMON } else { 'none' }
while (-not (Test-Path "$Dir\finish")) {
    [Console]::Write("$e]2;daemon:$release$b")
    Start-Sleep -Milliseconds 500
}
"#,
    )
    .unwrap();
    let cli = relay.package.folder.join(SECOND).join("climon2-cli.exe");
    let mut command = Command::new(cli);
    let output = climon2_test_term::process_outside_any_session(&mut command)
        .args(["exec", "--headless"])
        .arg(controlled_pwsh().unwrap())
        .args([
            "-NoLogo",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script)
        .arg(&work)
        .env("CLIMON2_HOME", relay.home.home())
        .env("LOCALAPPDATA", relay.home.local())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}\n{}", relay.home.logs());
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Waits until `hub`'s monitor log holds `text`.
fn monitor_logged(hub: &Hub, text: &str) {
    let deadline = Instant::now() + TIMEOUT;
    while !logged(&hub.home, "monitor-").contains(text) {
        assert!(
            Instant::now() < deadline,
            "{}",
            logged(&hub.home, "monitor-")
        );
        thread::sleep(Duration::from_millis(50));
    }
}

/// REV-06-W at the Pair layer (V11-13): the relay's machine runs a session of
/// the release under test and one of the second-release fixture, 0.0.97,
/// which the hub monitor's machine does not have. The hub monitor drives
/// both through the relay, which runs each through its own release's client
/// library: the fixture's session shows the title its own daemon gives it.
/// On Windows a release's version folder cannot be removed while one of
/// its sessions runs, as its daemon runs from it (REV-06-W); once that
/// release's client library is gone, the session is still advertised and
/// opening it is a failed start naming the cause.
#[test]
fn rev_06_the_relay_serves_each_session_through_its_own_release() {
    outside(
        "rev_06_the_relay_serves_each_session_through_its_own_release",
        || {
            let Some(mut relay) = RelayHome::start(MODEL) else {
                return;
            };
            install_second_release(&relay.package);
            second_release_session(&relay);
            let hub = Hub::new(serde_json::json!({})).unwrap();
            assert!(!hub.package.folder.join(SECOND).exists());
            let pin = relay.mint();
            hub.pair(&relay.listen().to_string(), &pin);
            hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);

            let mut monitor = hub.monitor(MODEL);
            let second_row = format!("daemon:{SECOND}");
            lists(&mut monitor, &[&["yak", RELAYED], &["yak", &second_row]]);
            hub.leave(monitor);

            // On Windows a version folder cannot go while a session of that
            // release runs: its daemon runs from the folder, so the folder
            // is in use. What can go is the release's client library, which
            // only clients load; the relay unloads it when it stops.
            let folder = relay.package.folder.join(SECOND);
            let moved = fs::rename(&folder, relay.package.folder.join("moved"));
            assert_eq!(
                moved.map_err(|error| error.raw_os_error()),
                Err(Some(32)),
                "a running release's folder was moved"
            );
            let library = folder.join("climon2_client.dll");
            let hidden = folder.join("climon2_client.hidden");
            relay.restart(|| fs::rename(&library, &hidden).unwrap());
            let mut monitor = hub.monitor(MODEL);
            lists(
                &mut monitor,
                &[&["yak", RELAYED], &["Unavailable", "yak", "pwsh.exe"]],
            );
            monitor_logged(&hub, "the relay cannot load the session's client library");
            hub.leave(monitor);

            fs::rename(&hidden, &library).unwrap();
            relay.stop();
        },
    );
}
