//! #503 (spec #488): the Pair layer of STR-01, STR-02, STR-04, STR-05,
//! STR-06, LIM-01 and LIM-04. A packaged hub monitor drives sessions on a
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
    thread,
    time::{Duration, Instant},
};
use support::{
    Package, TIMEOUT,
    pair::{
        RelayHome, hub_monitor, hub_monitor_with, leave, links, links_file, lists, pair, rename,
        rows,
    },
    proxy::{Direction, Proxy},
};

/// The headless session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
const VIEWED_ELSEWHERE: &str = "This session is being viewed elsewhere.";
/// The take-control key, Ctrl+T.
const TAKE_CONTROL: &str = "\x14";
/// The status clock's time every session here reads: nothing advances it,
/// so only what an application reports changes its status.
const T0: u64 = 1_800_000_000_000;

/// A session on `package`'s machine titled `title` that reports `working`,
/// writes what it receives to `$HOME/<title>.got`, shows its size on its
/// second row as `SIZE <rows> <cols>`, reports the state written to
/// `$HOME/<title>.state`, and shows on its third row, once, each text
/// written to `$HOME/<title>.say`, until `$HOME/finish` exists or two
/// minutes pass.
fn watched(package: &Package, title: &str) -> String {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/{title}.got\" & \
         p=; w=; until [ -e \"$HOME/finish\" ] || [ \"$SECONDS\" -ge 120 ]; do \
         s=$(stty size); if [ \"$s\" != \"$p\" ]; then \
         printf '\\033[2;1HSIZE %s\\033[K' \"$s\"; p=$s; fi; \
         r=$(cat \"$HOME/{title}.state\" 2>/dev/null); \
         if [ -n \"$r\" ] && [ \"$r\" != \"$w\" ]; then \
         printf '\\033]7501;state=%s\\033\\\\' \"$r\"; w=$r; fi; \
         if [ -e \"$HOME/{title}.say\" ]; then \
         printf '\\033[3;1H%s\\033[K' \"$(cat \"$HOME/{title}.say\")\"; \
         rm \"$HOME/{title}.say\"; fi; \
         sleep 0.05; done; kill $!"
    );
    headless(package, &script)
}

/// A headless session running `script` in bash on `package`'s machine,
/// its daemon reading a status clock nothing advances.
fn headless(package: &Package, script: &str) -> String {
    let clock = package.isolation.home().join("clock");
    fs::write(&clock, T0.to_string()).unwrap();
    let output = support::scripted_with(
        package,
        "c2",
        &["exec", "--headless", "/bin/bash", "-c", script],
        std::process::Stdio::piped(),
        &[("CLIMON2_DAEMON_CLOCK", &clock)],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Has the [`watched`] session `title` report `state`.
fn report_state(package: &Package, title: &str, state: &str) {
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.state.new"));
    fs::write(&staged, state).unwrap();
    fs::rename(staged, home.join(format!("{title}.state"))).unwrap();
}

/// Proves that `terminal`'s client, just granted control of the
/// [`watched`] session `title` and showing its restoration, is past it
/// without typing: keys typed while a client restores are dropped,
/// and it writes the session's live output only after its restoration. The
/// session shows `text`, which must be new to it, as live output.
fn past_restoration(package: &Package, terminal: &mut Terminal, title: &str, text: &str) {
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.say.new"));
    fs::write(&staged, text).unwrap();
    fs::rename(staged, home.join(format!("{title}.say"))).unwrap();
    shows(terminal, text);
}

/// Waits until the [`watched`] session `title` has received exactly
/// `expected`.
fn received_by(package: &Package, title: &str, expected: &[u8]) {
    let path = package.isolation.home().join(format!("{title}.got"));
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let got = fs::read(&path).unwrap_or_default();
        if got == expected {
            return;
        }
        assert!(Instant::now() < deadline, "received {got:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Ends every [`watched`] session on `package`'s machine.
fn finish(package: &Package) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
}

/// The session metadata files in `package`'s home.
fn sessions(package: &Package) -> Vec<String> {
    let sessions = package.isolation.climon2_home().join("sessions");
    let entries = fs::read_dir(sessions).map(|entries| {
        entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".pty"))
            .collect()
    });
    let mut sessions: Vec<_> = entries.unwrap_or_default();
    sessions.sort();
    sessions
}

/// Waits until `done` holds of `package`'s session metadata.
fn sessions_until(package: &Package, done: impl Fn(&[String]) -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !done(&sessions(package)) {
        assert!(Instant::now() < deadline, "{:?}", sessions(package));
        thread::sleep(Duration::from_millis(20));
    }
}

/// Opens the selector, searches for `text` and selects its one row once
/// it is Running: Enter acquires only a row whose client is connected,
/// and a row shows its status only then. A title can come before.
fn enter(monitor: &mut Terminal, text: &str) {
    monitor.send("\x1ds").unwrap();
    monitor.wait_for_text("╟", TIMEOUT).unwrap();
    monitor.send(text).unwrap();
    lists(monitor, &[&["Running", text]]);
    monitor.send("\r").unwrap();
}

/// Waits until `terminal` shows `text`.
fn shows(terminal: &mut Terminal, text: &str) {
    if terminal.wait_for_text(text, TIMEOUT).is_err() {
        panic!("{text:?} never shown:\n{}", terminal.screen());
    }
}

/// The contents of every general log `package` wrote whose name starts
/// with `role`.
fn logged(package: &Package, role: &str) -> String {
    let logs = package.logs().into_iter().filter(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        name.starts_with(role)
    });
    logs.map(|path| fs::read_to_string(path).unwrap()).collect()
}

/// The library logs a client of session `id` created in `package`'s home,
/// by name: one per client instance, each ending in its generation.
fn library_logs(package: &Package, id: &str) -> Vec<String> {
    let directory = package.isolation.climon2_home().join("logs").join(id);
    let mut logs: Vec<_> = fs::read_dir(directory).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|name| name.starts_with("library-"))
                .collect()
        },
    );
    logs.sort();
    logs
}

/// A relay home with a paired hub and its hub monitor's selector open.
fn linked(names: &[&str]) -> (Package, RelayHome) {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    rename(&hub, names);
    (hub, relay)
}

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
    shows(&mut monitor, "SIZE 29 120");
    shows(&mut monitor, "Controlling");
    monitor.send("typed here").unwrap();
    received_by(&relay.package, "Alpha", b"typed here");
    monitor.resize(25, 100).unwrap();
    shows(&mut monitor, "SIZE 24 100");

    report_state(&relay.package, "Alpha", "idle");
    monitor.send("\x1ds").unwrap();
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
            .join("config.jsonc")
            .exists()
    );

    leave(monitor);
    finish(&relay.package);
    relay.stop();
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
    let deadline = Instant::now() + TIMEOUT;
    let logs = loop {
        let logs = library_logs(&relay.package, &id);
        if logs.len() == 2 || Instant::now() > deadline {
            break logs;
        }
        thread::sleep(Duration::from_millis(50));
    };
    assert!(
        matches!(&logs[..], [first, second] if first.ends_with("-1.log") && second.ends_with("-2.log")),
        "{logs:?}"
    );
    lists(&mut monitor, &[&["Idle", "yak", RELAYED]]);

    leave(monitor);
    relay.stop();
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
    let deadline = Instant::now() + TIMEOUT;
    while !logged(&hub, "monitor-").contains(cause) {
        assert!(Instant::now() < deadline, "{}", logged(&hub, "monitor-"));
        thread::sleep(Duration::from_millis(50));
    }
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

/// Writes `relays.json` of `hub` with its first relay at `address`.
fn readdress(hub: &Package, address: &str) {
    let mut file = links_file(hub, "relays.json").unwrap();
    file["relays"][0]["address"] = Value::from(address);
    fs::write(links(hub).join("relays.json"), file.to_string()).unwrap();
}

/// The packaged monitor of `package` in a terminal of its own, without
/// its key introduction.
fn local_monitor(package: &Package) -> Terminal {
    let home = package.isolation.climon2_home();
    let suppressed = "{\"version\":1,\"suppress_key_introduction\":true}\n";
    fs::write(home.join("monitor-preferences.json"), suppressed).unwrap();
    let config = r#"{"monitor": {"show_key_hints": false}}"#;
    fs::write(home.join("config.jsonc"), config).unwrap();
    let mut command = package.command("c2");
    command.arg("monitor");
    Terminal::spawn(command, 28, 110).unwrap()
}

/// STR-06 at the Pair and Fault layers (U14, and the standing requirement
/// of #198): while the hub monitor controls a remote session, `c2 attach`
/// and a local monitor on the relay's machine each take it; the hub
/// monitor shows the placeholder, and a local client that loses control to
/// the hub monitor sees the ordinary viewed-elsewhere screen, naming no
/// remote controller. With the on-path proxy silently carrying nothing,
/// the link not yet declared lost, a local client still takes it at once.
#[test]
fn str_06_a_local_client_always_takes_a_remote_session_back() {
    let (hub, relay) = linked(&["yak"]);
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
    let mut monitor = hub_monitor(&hub);
    lists(
        &mut monitor,
        &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
    );
    enter(&mut monitor, "Alpha");
    shows(&mut monitor, "SIZE 29 120");

    let mut attach = relay.package.command("c2");
    attach.args(["attach", &alpha]);
    let mut attach = Terminal::spawn(attach, 24, 80).unwrap();
    shows(&mut attach, "SIZE 24 80");
    shows(&mut monitor, VIEWED_ELSEWHERE);
    monitor.send(TAKE_CONTROL).unwrap();
    shows(&mut monitor, "SIZE 29 120");
    shows(&mut attach, VIEWED_ELSEWHERE);
    let screen = attach.screen().to_lowercase();
    for remote in ["relay", "remote", "hub", "yak"] {
        assert!(!screen.contains(remote), "{screen}");
    }

    let mut local = local_monitor(&relay.package);
    enter(&mut local, "Alpha");
    local.send("\x1b\x1b[I").unwrap();
    shows(&mut local, "SIZE 27 110");
    shows(&mut monitor, VIEWED_ELSEWHERE);
    monitor.send(TAKE_CONTROL).unwrap();
    shows(&mut monitor, "SIZE 29 120");
    shows(&mut local, VIEWED_ELSEWHERE);

    silent.store(true, Ordering::Relaxed);
    attach.send(TAKE_CONTROL).unwrap();
    let taken = Instant::now();
    shows(&mut attach, "SIZE 24 80");
    assert!(taken.elapsed() < Duration::from_secs(10), "taken at once");
    past_restoration(&relay.package, &mut attach, "Alpha", "LIVE-attach");
    attach.send("from the relay's machine").unwrap();
    received_by(&relay.package, "Alpha", b"from the relay's machine");

    local.send("\x1dx").unwrap();
    assert_eq!(local.wait_exit(TIMEOUT).unwrap(), 0);
    // Carrying again, the hub monitor's client leaves through its stream.
    silent.store(false, Ordering::Relaxed);
    leave(monitor);
    finish(&relay.package);
    assert_eq!(attach.wait_exit(TIMEOUT).unwrap(), 0);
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

/// LIM-01 at the Pair layer (LM1-2): remote sessions count against
/// `monitor.limits` as local ones do, with no budget of their own: each
/// stream reserves its queues and one frame and nothing for a client
/// library, and the link holds its buffers beside them, as the advertised
/// listings do (ADV-06), so with room for the parser, the link, the
/// listings and two streams, the third remote session waits as
/// `Awaiting resources`, saying what is short.
#[test]
fn lim_01_remote_sessions_count_against_the_hub_monitors_own_limits() {
    let (hub, relay) = linked(&["yak"]);
    watched(&relay.package, "Alpha");
    watched(&relay.package, "Beta");
    let memory = json!({
        "total_bytes": PARSER + LINK + listings(&relay.package) + 3 * STREAM - 1,
        "client_bytes": 41_943_040,
        "history_bytes_total": 16_777_216,
        "history_bytes_per_session": 16_777_216,
        "queue_bytes_total": 33_554_432,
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
            .filter(|row| row.starts_with("Running") || row.starts_with("Idle"));
        rows.len() == 3 && awaiting.count() == 1 && started.count() == 2
    };
    if monitor.wait_for_screen(TIMEOUT, admitted_two).is_err() {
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

/// LIM-04 at the Pair layer (LM10, W15): one remote session floods its
/// output while the hub monitor holds only what its event queue has room
/// for; another session on the same link still takes the hub monitor's
/// input, a session started meanwhile is still advertised, and the
/// flooding session is neither failed nor ended.
#[test]
fn lim_04_a_flooding_remote_session_never_stalls_the_link() {
    let (hub, relay) = linked(&["yak"]);
    headless(
        &relay.package,
        "printf '\\033]2;Flood\\007'; until [ -e \"$HOME/finish\" ] || [ \"$SECONDS\" -ge 120 ]; \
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
    shows(&mut monitor, "SIZE 29 120");
    shows(&mut monitor, "Controlling");
    monitor.send("through the flood").unwrap();
    received_by(&relay.package, "Beta", b"through the flood");
    watched(&relay.package, "Gamma");
    monitor.send("\x1ds").unwrap();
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
