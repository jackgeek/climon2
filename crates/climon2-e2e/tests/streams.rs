//! #503 (spec #488): the Pair layer of STR-01, STR-02, STR-04, STR-05,
//! STR-06, LIM-07 and LIM-10. A packaged hub monitor drives sessions on a
//! packaged relay's machine, real session daemons behind it, through
//! session streams: it takes control, types, resizes, kills and deletes as
//! it does locally, while a local client can always take a session back.
//! Expectations come from the advertisement (#195), authority (#197), link
//! loss (#198), limits (#412) and records (#480) resolutions and the
//! protocol's record pages.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::Terminal;
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use support::{
    Package,
    pair::{
        HUB_COLS, HUB_ROWS, RelayHome, StillLinks, hub_monitor, hub_monitor_in, hub_monitor_with,
        hub_size, leave, lists, pair, rename, rows,
    },
    proxy::{Direction, Proxy},
    remote::*,
};

/// STR-01 and STR-05 at the Pair layer (U2): on a remote session the hub
/// monitor takes control, types and resizes, and the session sees each as
/// it would from a local monitor; its status arrives through its own
/// stream. Delete is a Kill across the stream: the session ends, its row
/// is dismissed, and the relay's machine runs no new session and has no
/// setting written.
#[test]
fn str_01_the_hub_monitor_drives_a_remote_session_as_a_local_one() {
    let (hub, relay) = linked(&["yak"]);
    let alpha = watched(&relay.package, "Alpha");
    let before = sessions(&relay.package);
    let mut monitor = hub_monitor(&hub);
    lists(
        &mut monitor,
        &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
    );
    monitor.send("\x1b\x1b[I").unwrap();
    enter(&mut monitor, "Alpha");
    shows(&mut monitor, &hub_size());
    shows(&mut monitor, "Controlling");
    monitor.send("typed here").unwrap();
    received_by(&relay.package, "Alpha", b"typed here");
    monitor.resize(25, 100).unwrap();
    shows(&mut monitor, "SIZE 24 100");
    // Back to the whole host, so the large drawer shows the labels whole.
    monitor.resize(HUB_ROWS, HUB_COLS).unwrap();
    shows(&mut monitor, &hub_size());

    report_state(&relay.package, "Alpha", "idle");
    monitor.send("\x07").unwrap();
    monitor.send("\x7f\x7f\x7f\x7f\x7f").unwrap();
    lists(
        &mut monitor,
        &[&["Needs attention", "yak", "Alpha"], &["yak", RELAYED]],
    );

    monitor.send("Alpha").unwrap();
    lists(&mut monitor, &[&["Alpha"]]);
    monitor.send("\x1b[3~").unwrap();
    shows(&mut monitor, "Terminate and remove");
    monitor.send("\t\r").unwrap();
    sessions_until(&relay.package, |now| !now.contains(&format!("{alpha}.pty")));
    monitor.send("\x7f\x7f\x7f\x7f\x7f").unwrap();
    lists(&mut monitor, &[&["yak", RELAYED]]);
    let left: Vec<_> = before
        .iter()
        .filter(|name| !name.starts_with(&alpha))
        .cloned()
        .collect();
    assert_eq!(sessions(&relay.package), left, "no session started");
    assert!(
        !relay
            .package
            .isolation
            .climon2_home()
            .join("config.toml")
            .exists()
    );

    leave(monitor);
    finish(&relay.package);
    let relay = relay.stopped();
    // LOG-03 (R7): the relay recorded what the hub monitor did with its
    // authority, by session ID only.
    let log = logged(&relay, "relay");
    for done in [
        "session stream opened",
        "hub monitor gained control of a session",
        "hub monitor asked to kill a session",
        "session stream ended",
    ] {
        let recorded = format!("{done} session={alpha}");
        assert!(log.contains(&recorded), "{recorded}:\n{log}");
    }
    assert!(log.contains("reason=ClientEnded"), "{log}");
    hub.assert_clean();
}

/// STR-01 and COM-04 at the Pair layer (#1281): the hub monitor cuts what is
/// typed into a remote session to what the relay's client accepts in one
/// Input. With `relay.limits.transfer.chunk_bytes` far below the hub
/// monitor's own, text longer than that arrives whole and in order.
#[test]
fn str_01_typing_is_cut_to_the_relays_own_chunk_limit() {
    let relay_limits = "relay.limits.transfer.chunk_bytes = 8\n";
    let mut relay = RelayHome::start_configured(relay_limits);
    let hub = Package::new();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    watched(&relay.package, "Alpha");
    let mut monitor = hub_monitor(&hub);
    enter(&mut monitor, "Alpha");
    shows(&mut monitor, &hub_size());
    shows(&mut monitor, "Controlling");
    let typed = "longer than one of the relay's chunks";
    monitor.send(typed).unwrap();
    received_by(&relay.package, "Alpha", typed.as_bytes());

    leave(monitor);
    finish(&relay.package);
    relay.stopped();
    hub.assert_clean();
}

/// STR-02 at the Pair layer: the relay creates a client instance, with
/// its library log, only when the hub monitor opens a stream, in the hub
/// monitor's generation; once the link drops and comes back, a new stream
/// runs a new instance in the next generation.
#[test]
fn str_02_a_reconnect_means_new_instances_and_new_streams() {
    let (hub, mut relay) = linked(&["yak"]);
    let id = relay.session().to_owned();
    assert!(
        library_logs(&relay.package, &id).is_empty(),
        "no stream yet"
    );
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["Idle", "yak", RELAYED]]);
    let logs = library_logs(&relay.package, &id);
    assert!(
        matches!(&logs[..], [one] if one.ends_with("-1.log")),
        "{logs:?}"
    );

    relay.restart(|_| {});
    let logs = climon2_test_term::give_up::until(|gave_up| {
        let logs = library_logs(&relay.package, &id);
        (logs.len() == 2 || gave_up).then_some(logs)
    });
    assert!(
        matches!(&logs[..], [first, second] if first.ends_with("-1.log") && second.ends_with("-2.log")),
        "{logs:?}"
    );
    lists(&mut monitor, &[&["Idle", "yak", RELAYED]]);

    leave(monitor);
    let relay = relay.stopped();
    // STR-02 from the relay's log (owner decision on #503): each link's
    // stream numbers rise from 1, and the reconnect's stream is a new one.
    let numbers = |log: &str| -> Vec<u32> {
        let opened = log
            .lines()
            .filter(|line| line.contains("session stream opened"));
        opened
            .map(|line| line.split("stream=").nth(1).unwrap().parse().unwrap())
            .collect()
    };
    let mut runs: Vec<_> = relay
        .logs()
        .into_iter()
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("relay-")
        })
        .collect();
    runs.sort();
    let opened: Vec<_> = runs
        .iter()
        .map(|run| numbers(&fs::read_to_string(run).unwrap()))
        .collect();
    assert_eq!(opened, [[1], [1]], "{runs:?}");
    hub.assert_clean();
}

/// STR-04 at the Pair layer: a session whose client library fails to
/// load on the relay's machine is a failed start that names the cause, as
/// a local one's is, and the relay creates no instance for it.
#[test]
fn str_04_a_library_that_fails_to_load_is_a_failed_start() {
    let hub = Package::new();
    let mut relay = RelayHome::start_private();
    let library = client_library(&relay.package);
    let hidden = library.with_extension("hidden");
    fs::rename(&library, &hidden).unwrap();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["Unavailable", "yak", RELAYED]]);
    let cause = "the relay cannot load the session's client library";
    let reached = climon2_test_term::give_up::poll_for(|| {
        (logged(&hub, "monitor-").contains(cause)).then_some(())
    });
    assert!(reached.is_some(), "{}", logged(&hub, "monitor-"));
    let id = relay.session().to_owned();
    assert!(library_logs(&relay.package, &id).is_empty(), "no instance");

    leave(monitor);
    fs::rename(&hidden, &library).unwrap();
    relay.stop();
    hub.assert_clean();
}

/// The client library of the release `package` runs.
fn client_library(package: &Package) -> PathBuf {
    let home = package.executable_home();
    let version = fs::read_to_string(home.join("current")).unwrap();
    let version = version.trim();
    home.join(version)
        .join(climon2_core::layout::client_library_name())
}

/// STR-06 at the Pair and Fault layers (U14, and the standing requirement
/// of #198): while the hub monitor controls a remote session, `c2 attach`
/// and a local monitor on the relay's machine each take it; the hub
/// monitor shows the take control screen, and a local client that loses control to
/// the hub monitor sees the ordinary viewed-elsewhere screen, naming no
/// remote controller. With the on-path proxy silently carrying nothing,
/// the link not yet declared lost, a local client still takes it at once:
/// both ends' links' clocks stand still in a test build, and the clients'
/// too, so the link is never found silent and no client's deadline runs
/// out, and the take comes without waiting for either.
#[test]
fn str_06_a_local_client_always_takes_a_remote_session_back() {
    let hub = Package::new();
    let links = StillLinks::new(&hub);
    let mut relay = links.relay();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let alpha = watched(&relay.package, "Alpha");
    let silent = Arc::new(AtomicBool::new(false));
    let cut = Arc::clone(&silent);
    // While silent, the proxy holds every byte; then it carries what it
    // held ahead of the next chunk, so the link survives the silence.
    let mut held: std::collections::BTreeMap<(usize, bool), Vec<u8>> = Default::default();
    let proxy = Proxy::tampering(relay.listen(), move |chunk, bytes| {
        let key = (chunk.connection, chunk.direction == Direction::ToRelay);
        let waiting = held.entry(key).or_default();
        waiting.extend_from_slice(bytes);
        if cut.load(Ordering::Relaxed) {
            return Vec::new();
        }
        std::mem::take(waiting)
    });
    readdress(&hub, &proxy.address().to_string());
    let mut monitor = hub_monitor_in(&hub, json!({}), &links.monitor());
    lists(
        &mut monitor,
        &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
    );
    enter(&mut monitor, "Alpha");
    settled(
        &relay.package,
        &mut monitor,
        ("Alpha", &hub_size()),
        ("k", b"k"),
    );

    let mut attach = relay.package.command("c2");
    attach.args(["attach", &alpha]);
    let mut attach = Terminal::spawn(attach, 24, 80).unwrap();
    shows(&mut attach, "SIZE 24 80");
    shows(&mut monitor, VIEWED_ELSEWHERE);
    monitor.send(TAKE_CONTROL).unwrap();
    shows(&mut monitor, &hub_size());
    shows(&mut attach, VIEWED_ELSEWHERE);
    let screen = attach.screen().to_lowercase();
    for remote in ["relay", "remote", "hub", "yak"] {
        assert!(!screen.contains(remote), "{screen}");
    }

    let mut local = local_monitor(&relay.package);
    // Enter closes the large drawer: no Escape is needed, and one typed
    // now would reach the session.
    enter(&mut local, "Alpha");
    settled(
        &relay.package,
        &mut local,
        ("Alpha", "SIZE 27 110"),
        ("l", b"kl"),
    );
    shows(&mut monitor, VIEWED_ELSEWHERE);
    monitor.send(TAKE_CONTROL).unwrap();
    shows(&mut monitor, &hub_size());
    shows(&mut local, VIEWED_ELSEWHERE);

    silent.store(true, Ordering::Relaxed);
    attach.send(TAKE_CONTROL).unwrap();
    // Against a release archive, with no hooks, only the take is waited
    // for: the release-timing suite holds it to under 10 s between these
    // marks (#1820).
    climon2_test_term::release_timing::mark("str-06 take sent");
    shows(&mut attach, "SIZE 24 80");
    climon2_test_term::release_timing::mark("str-06 taken");
    past_restoration(&relay.package, &mut attach, "Alpha", "LIVE-attach");
    attach.send("from the relay's machine").unwrap();
    received_by(&relay.package, "Alpha", b"klfrom the relay's machine");

    local.send("\x1dx").unwrap();
    assert_eq!(local.wait_exit().unwrap(), 0);
    // Carrying again, the hub monitor's client leaves through its stream.
    silent.store(false, Ordering::Relaxed);
    leave(monitor);
    finish(&relay.package);
    assert_eq!(attach.wait_exit().unwrap(), 0);
    drop(proxy);
    relay.stop();
    hub.assert_clean();
}

/// The monitor's parser, and what one stream reserves: its queues and
/// frame, `request_bytes`, `event_bytes` (16 MiB here, so that a few
/// streams fill what the largest session model leaves) and
/// `wire_frame_bytes`.
const PARSER: u64 = 2_097_152;
const EVENTS: u64 = 16_777_216;
const STREAM: u64 = 262_144 + EVENTS + 1_048_576;
/// What one link holds: one read of 16,384 bytes and its largest record,
/// `wire_frame_bytes`.
const LINK: u64 = 16_384 + 1_048_576;

/// The bytes of the Session records a relay in `package`'s home
/// advertises for its live sessions, as the Session page lays each out:
/// tag, ID, encoding, command, arguments, working directory, depth,
/// creation time and release (ADV-06: the hub monitor counts them).
fn listings(package: &Package) -> u64 {
    let directory = package.isolation.climon2_home().join("sessions");
    let counted = |text: &Value| 4 + text.as_str().unwrap().len() as u64;
    let listing = |metadata: Value| {
        let arguments = metadata["args"].as_array().unwrap();
        let arguments: u64 = 4 + arguments.iter().map(counted).sum::<u64>();
        let fixed = 1 + 16 + 4 + 4 + 24;
        fixed
            + counted(&metadata["command"])
            + arguments
            + counted(&metadata["cwd"])
            + counted(&metadata["climon2_version"])
    };
    fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "pty"))
        .map(|path| listing(serde_json::from_slice(&fs::read(path).unwrap()).unwrap()))
        .sum()
}

/// LIM-07 at the Pair layer (LM1-2): remote sessions count against
/// `monitor.limits` as local ones do, with no budget of their own: each
/// stream reserves its queues and one frame and nothing for a client
/// library, and the link holds its buffers beside them, as the advertised
/// listings do (ADV-06), so with room for the parser, the link, the
/// listings and two streams, the third remote session waits as
/// `Awaiting resources`, saying what is short.
#[test]
fn lim_07_remote_sessions_count_against_the_hub_monitors_own_limits() {
    let (hub, relay) = linked(&["yak"]);
    watched(&relay.package, "Alpha");
    watched(&relay.package, "Beta");
    let memory = json!({
        "total_bytes": PARSER + LINK + listings(&relay.package) + 3 * STREAM - 1,
        "client_bytes": 41_943_040,
        "history_bytes_total": 16_777_216,
        "history_bytes_per_session": 16_777_216,
    });
    let limits = json!({
        "memory": memory,
        "queues": {"event_bytes": EVENTS},
        "resources": {"release_bytes": 1_048_576},
        "retry": {"admission_ms": 100},
    });
    let mut monitor = hub_monitor_with(&hub, json!({"limits": limits}));
    let admitted_two = |screen: &str| {
        let rows = rows(screen);
        let awaiting = rows.iter().filter(|row| row.contains("Awaiting resources"));
        let started = rows
            .iter()
            .filter(|row| row.ends_with("Running") || row.ends_with("Idle"));
        rows.len() == 3 && awaiting.count() == 1 && started.count() == 2
    };
    if monitor.wait_for_screen(admitted_two).is_err() {
        panic!("{:?}", rows(&monitor.screen()));
    }
    let short = format!(
        "not enough memory: {STREAM} bytes needed, {} bytes available",
        STREAM - 1
    );
    let log = logged(&hub, "monitor-");
    assert!(log.contains(&short), "{log}");

    leave(monitor);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// LIM-10 at the Pair layer (LM10, W15): one remote session floods its
/// output while the hub monitor holds only what its event queue has room
/// for; another session on the same link still takes the hub monitor's
/// input, a session started meanwhile is still advertised, and the
/// flooding session is neither failed nor ended.
#[test]
fn lim_10_a_flooding_remote_session_never_stalls_the_link() {
    let (hub, relay) = linked(&["yak"]);
    kept(
        &relay.package,
        "printf '\\033]2;Flood\\007'; until [ -e \"$HOME/finish\" ]; \
         do head -c 65536 /dev/zero | tr '\\0' x; done",
    );
    watched(&relay.package, "Beta");
    let mut monitor = hub_monitor(&hub);
    lists(
        &mut monitor,
        &[
            &["yak", "Flood"],
            &["Running", "yak", "Beta"],
            &["yak", RELAYED],
        ],
    );
    monitor.send("\x1b\x1b[I").unwrap();
    enter(&mut monitor, "Beta");
    shows(&mut monitor, &hub_size());
    shows(&mut monitor, "Controlling");
    monitor.send("through the flood").unwrap();
    received_by(&relay.package, "Beta", b"through the flood");
    watched(&relay.package, "Gamma");
    monitor.send("\x07").unwrap();
    lists(
        &mut monitor,
        &[
            &["yak", "Flood"],
            &["Running", "yak", "Beta"],
            &["Running", "yak", "Gamma"],
            &["yak", RELAYED],
        ],
    );
    let screen = monitor.screen();
    assert!(
        !screen.contains("Unavailable") && !screen.contains("Failed"),
        "{screen}"
    );

    leave(monitor);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// LIM-14 at the Pair layer (#2203): a session whose screen takes more
/// bytes to restore than the least a link allows is shown whole. Its cells
/// each have a colour of their own, so the session daemon restores them in
/// Displays of far more than 16,384 bytes. The hub monitor accepts records
/// of at most that, and then, with records of any size accepted, has room
/// for only that much in its event queue. The session writes nothing once
/// it is shown, so what the relay did not send would never come.
#[test]
fn lim_14_a_screen_longer_than_the_least_ceilings_is_shown_whole() {
    let (hub, relay) = linked(&["yak"]);
    kept(
        &relay.package,
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;Colours\\007'; \
         for ((n = 0; n < 1600; n++)); do \
         printf '\\033[38;2;%d;%d;200mx' $((100 + n % 100)) $((100 + n / 100)); done; \
         printf '\\033[m\\r\\nTHE LAST LINE'; \
         until [ -e \"$HOME/finish\" ]; do sleep 0.05; done",
    );
    let queues = json!({"event_bytes": 16384, "progress_bytes": 8192});
    let transfer = json!({"chunk_bytes": 4096});
    for payload in [
        json!({"wire_frame_bytes": 16384, "metadata_record_bytes": 4096}),
        json!({"metadata_record_bytes": 4096}),
    ] {
        let least = json!({"payload": payload, "queues": queues, "transfer": transfer});
        let mut monitor = hub_monitor_with(&hub, json!({"limits": least}));
        enter(&mut monitor, "Colours");
        shows(&mut monitor, "THE LAST LINE");
        leave(monitor);
    }
    finish(&relay.package);
    let relay = relay.stopped();
    let log = logged(&relay, "relay-");
    assert!(!log.contains("too long to relay"), "{log}");
    assert!(!log.contains("fell behind"), "{log}");
    hub.assert_clean();
}
