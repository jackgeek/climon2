//! HOS-02 and HOS-04 on Windows (#550; spec #488): a packaged hub monitor
//! holds a link to a packaged relay and a local session while a hostile
//! relay, a link peer stand-in in a relay's role, breaks the protocol or
//! reaches for sessions that are not its own, under the Windows Terminal
//! model. Expectations are the Unix suite's (`climon2-e2e`'s `hostile`).
//! Also the proof that HOS-01's check names the sender of a request it does
//! not expect (#814).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    hostile::{Heard, HostileRelay, Plan},
    played::{Played, VIOLATION, advertised, answering},
};
use climon2_test_term::{HostModel, HostSettings, JobShape, Options, Terminal, controlled_pwsh};
use std::{
    collections::BTreeMap,
    fs,
    panic::{self, AssertUnwindSafe},
    path::Path,
    time::Duration,
    time::Instant,
};
use support::{
    TIMEOUT, enter,
    hub::{Hub, escape, lists, rows},
    pair::{RELAYED, RelayHome, host_name, outside},
    remote::{kill_session, shows},
    requests::{Baseline, untouched},
    wait,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
/// What the hub monitor's local session shows first, and its title.
const LOCAL: &str = "LOCAL-CONTENT";
const ECHO: &str = "Echo";

/// The local session's program: it reports `clear`, so its status is Idle
/// on any clock, titles itself [`ECHO`], shows [`LOCAL`], then writes back
/// each key it is sent, until the work folder holds `finish`.
const ECHOING: &str = r#"param($Dir)
$e = [char]27; $b = [char]7
[Console]::Write("$e]7501;state=clear$e\")
[Console]::Write("$e]2;Echo$b")
[Console]::Write("LOCAL-CONTENT`r`n")
while (-not (Test-Path "$Dir\finish")) {
    while ([Console]::KeyAvailable) {
        $key = [Console]::ReadKey($true)
        if ($key.Key -eq 'Enter') { [Console]::Write("`r`n") }
        else { [Console]::Write([string]$key.KeyChar) }
    }
    Start-Sleep -Milliseconds 20
}
"#;

/// A hub monitor that redials a lost link soon, or `None` where `pwsh` is
/// missing locally.
fn hub() -> Option<Hub> {
    Hub::new(serde_json::json!({"limits": {"retry": {"initial_ms": 200}}}))
}

/// Starts the [`ECHOING`] local session in `hub`'s home; its id.
fn local_session(hub: &Hub) -> String {
    let work = hub.home.0.path().join("work");
    let script = work.join("echo.ps1");
    fs::write(&script, ECHOING).unwrap();
    let pwsh = controlled_pwsh().unwrap();
    let output = hub.c2(
        &[
            "exec",
            "--detached",
            pwsh.to_str().unwrap(),
            "-NoLogo",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            script.to_str().unwrap(),
            work.to_str().unwrap(),
        ],
        "",
    );
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Pairs `hub` with the real relay `relay` as `yak`, then with the hostile
/// relay `evil`, which suggests that name itself.
fn paired(hub: &Hub, relay: &mut RelayHome, evil: &HostileRelay) {
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
    hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
    hub.pair(&evil.address().to_string(), evil.pin());
}

/// Types `mark` and Enter into the local session, which the hub monitor
/// controls, until the session writes it back; nothing a hostile relay
/// restored is shown.
fn types(monitor: &mut Terminal, mark: &str) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        monitor.send(format!("{mark}\r")).unwrap();
        if monitor.wait_for_text(mark, Duration::from_secs(1)).is_ok() {
            break;
        }
        assert!(Instant::now() < deadline, "{mark:?} never written back");
    }
    let screen = monitor.screen();
    assert!(!screen.contains("HIJACKED-CONTENT"), "{screen}");
}

/// Views the local session and controls it: it shows [`LOCAL`], nothing a
/// hostile relay restored, and takes what is typed after `mark`.
fn drives_local(monitor: &mut Terminal, mark: &str) {
    monitor.send("\x1ds").unwrap();
    monitor.wait_for_text("╟", TIMEOUT).unwrap();
    monitor.send(ECHO).unwrap();
    lists(monitor, &[&["Idle", "local", ECHO]]);
    monitor.send("\r").unwrap();
    shows(monitor, "Controlling");
    shows(monitor, LOCAL);
    types(monitor, mark);
}

/// The units a broken connection heard, once it is over.
fn broken(relay: &HostileRelay) -> Vec<Vec<u8>> {
    match relay.heard() {
        Heard::Broken(units) => units,
        held => panic!("a held connection: {held:?}"),
    }
}

/// HOS-02 (T9, LM9): a hostile relay links, then sends a record with a tag
/// no record has, while the hub monitor also holds a link to a real relay
/// and a local session. The hub monitor closes that link with an
/// authenticated Close "protocol violation", its last unit. It keeps
/// running: the other relay's link still advertises, a session started on
/// its machine afterwards appearing, and the local session is viewed,
/// controlled and typed into.
#[test]
fn hos_02_a_relay_that_breaks_the_protocol_loses_only_its_own_link() {
    outside(
        "hos_02_a_relay_that_breaks_the_protocol_loses_only_its_own_link",
        || {
            let Some(hub) = hub() else {
                return;
            };
            local_session(&hub);
            let mut yak = RelayHome::start(MODEL).unwrap();
            let relay = HostileRelay::start("evil", vec![Plan::Broken(vec![(0, vec![0x7f])])]);
            paired(&hub, &mut yak, &relay);

            let mut monitor = hub.monitor(MODEL);
            let units = broken(&relay);
            assert_eq!(units.last(), Some(&VIOLATION.to_vec()), "{units:?}");
            lists(&mut monitor, &[&["local", ECHO], &["yak", RELAYED]]);
            let later = yak.kept(
                "param($Dir)\n\
                 [Console]::Write(\"$([char]27)]2;Later$([char]7)\")\n\
                 while (-not (Test-Path \"$Dir\\finish\")) { Start-Sleep -Milliseconds 100 }\n",
            );
            lists(
                &mut monitor,
                &[&["local", ECHO], &["yak", RELAYED], &["yak", "Later"]],
            );
            escape(&mut monitor);
            drives_local(&mut monitor, "typed-after-the-break");

            hub.leave(monitor);
            relay.finish();
            kill_session(&yak, &later);
            yak.stop();
            hub.finish();
        },
    );
}

/// HOS-04 (T9, A): a hostile relay advertises the session ids of the hub
/// monitor's local session and of a real relay's session, opens them as
/// needing attention under titles of its own and grants itself control of
/// them unasked, restoring content of its own. On its next link it sends
/// Stream opened on two streams the hub monitor never opened, and the hub
/// monitor closes that link with Close "protocol violation". Throughout,
/// its rows are its own: the local session and the real relay's keep their
/// rows, status and title, the local one shows its own content, and the
/// hub monitor controls it and types into it.
#[test]
fn hos_04_a_hostile_relay_reaches_no_session_but_its_own() {
    outside(
        "hos_04_a_hostile_relay_reaches_no_session_but_its_own",
        || {
            let Some(hub) = hub() else {
                return;
            };
            let local = local_session(&hub);
            let mut yak = RelayHome::start(MODEL).unwrap();
            let ids = [local.as_str(), yak.session()].map(|id| {
                let id: climon2_core::SessionId = id.parse().unwrap();
                id.bytes()
            });
            let played = BTreeMap::from([
                (ids[0], Played::Hijacking(b"HIJACKED-LOCAL")),
                (ids[1], Played::Hijacking(b"HIJACKED-YAK")),
            ]);
            let opened = vec![0x21, 0, 0, 0, 0];
            let relay = HostileRelay::start(
                "evil",
                vec![
                    Plan::Held {
                        advertised: vec![
                            advertised(ids[0], b"hijack-local", &[], b"C:\\"),
                            advertised(ids[1], b"hijack-yak", &[], b"C:\\"),
                        ],
                        answer: answering(played),
                    },
                    Plan::Broken(vec![(1, opened.clone()), (2, opened)]),
                ],
            );
            paired(&hub, &mut yak, &relay);

            let mut monitor = hub.monitor(MODEL);
            let all: [&[&str]; 4] = [
                &["Idle", "local", ECHO],
                &["yak", RELAYED],
                &["Needs attention", "evil", "HIJACKED-LOCAL"],
                &["Needs attention", "evil", "HIJACKED-YAK"],
            ];
            lists(&mut monitor, &all);
            escape(&mut monitor);
            drives_local(&mut monitor, "typed-before-the-break");

            relay.move_on();
            assert!(matches!(relay.heard(), Heard::Held(_)));
            let units = broken(&relay);
            assert_eq!(units.last(), Some(&VIOLATION.to_vec()), "{units:?}");
            monitor.send("\x1ds").unwrap();
            lists(
                &mut monitor,
                &[
                    &["local", ECHO],
                    &["yak", RELAYED],
                    &["evil", "HIJACKED-LOCAL"],
                    &["evil", "HIJACKED-YAK"],
                ],
            );
            let local_row = rows(&monitor.screen())
                .unwrap()
                .into_iter()
                .find(|row| row.contains(ECHO))
                .unwrap();
            assert!(!local_row.contains("Needs attention"), "{local_row}");
            escape(&mut monitor);
            shows(&mut monitor, "Controlling");
            types(&mut monitor, "typed-after-the-break");

            hub.leave(monitor);
            relay.finish();
            yak.stop();
            hub.finish();
        },
    );
}

/// #814: a request HOS-01 does not expect fails its check naming the
/// sender. A test-only write of a cursor query from the shell at the
/// prompt shows in the failure with the bytes after it, and the host's
/// bytes and the home's logs are kept where the message says.
#[test]
fn an_unexpected_host_request_fails_naming_its_sender() {
    outside("an_unexpected_host_request_fails_naming_its_sender", || {
        let Some(hub) = hub() else {
            return;
        };
        let general = hub.home.home().join(r"logs\general");
        fs::create_dir_all(&general).unwrap();
        fs::write(general.join("forced.log"), "FORCED-LOG-LINE\n").unwrap();
        let shell = hub
            .home
            .pwsh(&hub.package, &controlled_pwsh().unwrap(), "OUTER");
        let settings = HostSettings {
            model: MODEL,
            job: JobShape::None,
        };
        let mut terminal =
            Terminal::spawn_hosted(shell, 30, 120, Options::default(), settings).unwrap();
        wait(&mut terminal, &hub.home, "OUTER> ");
        let baseline = Baseline::of(&terminal);
        // The typed line shows the two halves apart; only the write joins them.
        enter(
            &mut terminal,
            "[Console]::Write(\"$([char]27)[6n\" + 'FORCED-' + 'SENDER')",
        );
        let written = |screen: &str| screen.contains("FORCED-SENDER");
        if terminal.wait_for_screen(TIMEOUT, written).is_err() {
            panic!("{}", terminal.screen());
        }

        let failed = panic::catch_unwind(AssertUnwindSafe(|| {
            untouched(&terminal, &baseline, &hub.home);
        }));
        let payload = failed.expect_err("an extra request passed");
        let message = payload
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default();
        // The query, then the bytes the host received right after it.
        let lines: Vec<&str> = message.lines().collect();
        let query = lines
            .iter()
            .position(|line| line.ends_with("after the baseline: \"\\u{1b}[6n\""))
            .unwrap_or_else(|| panic!("no query after the baseline: {message}"));
        assert!(
            lines[query + 2].starts_with("  after: ") && lines[query + 2].contains("FORCED-SENDER"),
            "{message}"
        );
        assert!(message.contains("pwsh"), "{message}");
        let kept = message
            .lines()
            .find_map(|line| line.strip_prefix("EVIDENCE kept in "))
            .and_then(|line| line.split(": host.bytes").next())
            .unwrap_or_else(|| panic!("no evidence folder: {message}"));
        let kept = Path::new(kept);
        assert!(
            message.contains(&kept.join("logs").display().to_string()),
            "{message}"
        );
        let logged = fs::read_to_string(kept.join(r"logs\general\forced.log")).unwrap();
        assert_eq!(logged, "FORCED-LOG-LINE\n");
        let bytes = fs::read(kept.join("host.bytes")).unwrap();
        let has = |text: &[u8]| bytes.windows(text.len()).any(|run| run == text);
        assert!(has(b"\x1b[6n") && has(b"FORCED-SENDER"), "{bytes:?}");
        assert_eq!(
            fs::read_to_string(kept.join("report.txt")).unwrap(),
            message
        );
        fs::remove_dir_all(kept).unwrap();
        terminal.close();
    });
}
