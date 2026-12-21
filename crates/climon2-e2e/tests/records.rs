//! #515 (spec #488): what a packaged relay, a packaged hub monitor and the
//! link commands record, at the Pair layer: LOG-01, LOG-03, LOG-04's
//! repeated refusals, LOG-06, LOG-07's never-recorded content and SEC-07,
//! and HOME-11 (#714; spec #705, resolution #689), with several monitors of
//! one home.
//! The blanket checks (SEC-10) run on every home here, as on every Relay
//! and Pair scenario's. Expectations come from the records resolution
//! (#479, R1-R18) and the threat model (#192, T6). Every scenario passes
//! against a release archive too, whose binaries log at INFO.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, hook_clock::StillClock};
use serde_json::json;
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use support::{
    Package, TIMEOUT,
    pair::{
        RelayHome, fingerprint, hub_monitor, hub_monitor_in, hub_monitor_with, leave, links_file,
        lists, pair,
    },
    remote::{T0, enter, finish, logged, shows, watched},
};

/// The kept session every relay home starts with.
const RELAYED: &str = "/bin/bash -c until";
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";

/// Whether the binaries under test are a release archive's, which log at
/// INFO and have no test hooks.
fn archive() -> bool {
    env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

/// Waits until `package`'s logs whose names start with `role` say `text`
/// at least `count` times, and gives them.
fn says(package: &Package, role: &str, text: &str, count: usize) -> String {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let log = logged(package, role);
        if log.matches(text).count() >= count {
            return log;
        }
        assert!(Instant::now() < deadline, "{text:?} x{count}:\n{log}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// The lines of `log` that say `text`.
fn lines<'a>(log: &'a str, text: &str) -> Vec<&'a str> {
    log.lines().filter(|line| line.contains(text)).collect()
}

/// The general logs of `package` whose names start with `role`.
fn general(package: &Package, role: &str) -> Vec<String> {
    let mut names: Vec<_> = package
        .logs()
        .into_iter()
        .filter(|path| {
            path.parent()
                .is_some_and(|parent| parent.ends_with("general"))
        })
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(role))
        .collect();
    names.sort();
    names
}

/// The key fingerprint of the hub monitor's key for its first pairing.
fn hub_fingerprint(hub: &Package) -> String {
    let relays = links_file(hub, "relays.json").unwrap();
    fingerprint(relays["relays"][0]["public_key"].as_str().unwrap())
}

/// SEC-07 (T6): another local user can read none of a home's logs: each
/// folder under `logs/` is owner-only (0700) and each log in it too
/// (0600). The blanket checks hold `links/` to the same.
fn assert_logs_owner_only(package: &Package) {
    let logs = package.isolation.climon2_home().join("logs");
    let mut folders = vec![logs];
    while let Some(folder) = folders.pop() {
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700, "{}", folder.display());
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                assert_eq!(mode(&path), 0o600, "{}", path.display());
            }
        }
    }
}

/// LOG-01 (R1-2), LOG-05's counters (R11, R15) and SEC-07 (T6): the relay
/// writes one general log per run under its `relay` role; the hub
/// monitor's link records are in its monitor log, and `c2 monitor pair`'s
/// in the CLI's general log. Each ended link leaves one line of counters
/// on each side. The archive's binaries log at INFO, and every log on
/// either machine is owner-only.
#[test]
fn log_01_each_side_records_its_links_in_its_own_general_log() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["Idle", RELAYED]]);
    relay.wait_for(LINKED);
    leave(monitor);
    says(&relay.package, "relay", "relay link counters", 2);
    relay.restart(|_| {});
    let relay = relay.stopped();

    let runs = general(&relay, "relay-");
    assert_eq!(runs.len(), 2, "one log per run: {runs:?}");
    let log = logged(&relay, "relay-");
    assert_eq!(log.matches(" role=relay ").count(), 2, "{log}");
    assert_eq!(log.matches("relay started").count(), 2, "{log}");
    let print = hub_fingerprint(&hub);
    let up = lines(&log, "relay link up");
    assert_eq!(up.len(), 2, "the pairing's first link, then the monitor's");
    assert!(up[1].contains(&format!("fingerprint=\"{print}\"")), "{log}");
    assert!(up[1].contains("revision=1"), "{log}");
    assert!(up[1].contains(&format!("release=\"{}\"", env!("CARGO_PKG_VERSION"))));

    let hub_log = logged(&hub, "monitor-");
    let linked = lines(&hub_log, "relay linked");
    assert_eq!(linked.len(), 1, "{hub_log}");
    assert!(linked[0].contains("revision=1 dials=1"), "{hub_log}");
    let counters = lines(&hub_log, "relay link counters");
    assert_eq!(counters.len(), 1, "{hub_log}");
    assert!(counters[0].contains("streams_opened=1"), "{hub_log}");
    let commands: Vec<_> = general(&hub, "")
        .into_iter()
        .filter(|name| name.starts_with(|first: char| first.is_ascii_digit()))
        .collect();
    let command_log: String = commands
        .iter()
        .map(|name| {
            let path = hub.isolation.climon2_home().join("logs/general").join(name);
            fs::read_to_string(path).unwrap()
        })
        .collect();
    let relay_print = fingerprint(
        links_file(&relay, "relay-identity.json").unwrap()["public_key"]
            .as_str()
            .unwrap(),
    );
    assert!(
        command_log.contains(&format!(
            "relay paired relay=\"{}\"",
            support::pair::host_name()
        )) && command_log.contains(&format!("fingerprint=\"{relay_print}\"")),
        "{command_log}"
    );
    assert!(
        !hub_log.contains("relay paired"),
        "the command's, not the monitor's"
    );

    for package in [&hub, &relay] {
        package.assert_archive_default_levels();
        assert_logs_owner_only(package);
    }
    hub.assert_clean();
}

/// LOG-03 (R6, R9) and LOG-04's repeated refusals: a remembered hub monitor
/// refused as busy is recorded once however often it redials, and the
/// repeats are told when it links. Cut, accepting links, forgetting and the
/// stop are each an INFO record, by name and fingerprint.
#[test]
fn log_03_refusals_are_recorded_once_and_cut_accept_and_forget_each_once() {
    let mut relay = RelayHome::start();
    let (first, second) = (Package::new(), Package::new());
    pair(&second, &mut relay);
    pair(&first, &mut relay);
    let mut one = hub_monitor(&first);
    lists(&mut one, &[&[RELAYED]]);
    relay.wait_for(LINKED);
    let busy = "why=\"busy\"";
    for refused in 1..=3 {
        let two = hub_monitor(&second);
        says(&second, "monitor", busy, refused);
        leave(two);
    }
    let printed = hub_fingerprint(&second);
    let refusal = format!(
        "refused {} {printed}: busy with another hub monitor",
        support::pair::host_name()
    );
    let log = says(&relay.package, "relay", &refusal, 1);
    assert_eq!(log.matches(&refusal).count(), 1, "{log}");

    leave(one);
    relay.wait_for(" ended: hub monitor stopped");
    let mut two = hub_monitor(&second);
    lists(&mut two, &[&[RELAYED]]);
    let told = "(busy with another hub monitor 2 more times before)";
    says(&relay.package, "relay", told, 1);

    relay.press("c");
    relay.wait_for(" On hold");
    relay.press("a");
    relay.wait_for(" accepting links");
    leave(two);
    relay.press("f");
    relay.wait_for("│ > ");
    relay.press("\r");
    relay.wait_for("[ Cancel ]     Forget");
    relay.press("\x1b[C");
    relay.wait_for("Cancel     [ Forget ]");
    relay.press("\r");
    relay.wait_for(" forgot ");
    let relay = relay.stopped();

    let log = logged(&relay, "relay");
    for said in [
        "ended: cut by the relay's user\"".to_owned(),
        "event=\"on hold: refusing every hub monitor, keeping every pairing\"".to_owned(),
        "event=\"accepting links\"".to_owned(),
        "event=\"forgot ".to_owned(),
        "relay stopped status=0 cause=\"stopped from its menu\"".to_owned(),
    ] {
        let found = lines(&log, &said);
        assert_eq!(found.len(), 1, "{said}:\n{log}");
        assert!(found[0].contains(" INFO "), "{said}:\n{log}");
    }
    first.assert_clean();
    second.assert_clean();
}

/// LOG-06 (R14-15): the hub monitor records changes of link state, not
/// every dial. The first failed dial after a loss is an INFO record with
/// its error, later ones DEBUG only; a link up says how many dials it
/// took; a link that ends says why and leaves its counters with how long
/// it was up, and a lost one says what lost it.
#[test]
fn log_06_the_hub_monitor_records_link_changes_not_every_dial() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    relay.kill();
    let fast =
        json!({"limits": {"retry": {"initial_ms": 200, "cap_ms": 400, "jitter_percent": 0}}});
    let mut monitor = hub_monitor_with(&hub, fast);
    says(&hub, "monitor", "relay dial failed", 1);
    // The redials go on 200 to 400 ms apart; four in all have failed by
    // then, the INFO one and three at DEBUG in a test build.
    thread::sleep(Duration::from_millis(1_400));
    relay.start_again();
    lists(&mut monitor, &[&[RELAYED]]);
    let log = says(&hub, "monitor", "relay linked", 1);
    let failed = lines(&log, "relay dial failed");
    let at = |level: &str| failed.iter().filter(|line| line.contains(level)).count();
    assert_eq!(at(" INFO "), 1, "{log}");
    assert_eq!(at(" DEBUG ") == 0, archive(), "{log}");
    let linked = lines(&log, "relay linked")[0];
    let dials: u32 = linked.split("dials=").nth(1).unwrap().parse().unwrap();
    assert!(dials >= 4, "{linked}");

    // The row is listed before the hub monitor has opened the stream that
    // shows it, and the counters below count that stream.
    says(&relay.package, "relay", "session stream opened", 1);
    relay.kill();
    let log = says(&hub, "monitor", "relay link counters", 1);
    assert!(log.contains("relay link ended relay="), "{log}");
    assert!(log.contains("why=\"link lost\""), "{log}");
    // A killed relay's connection is closed or reset by its system: the
    // loss names that, not the link code. The reset fails a receive, or a
    // send when the hub monitor was writing as the kill landed (#1182).
    let lost = lines(&log, "relay link lost");
    assert_eq!(lost.len(), 1, "{log}");
    let closed = [
        "the other end closed the connection",
        "receiving failed: ",
        "sending failed: ",
    ];
    assert!(closed.iter().any(|cause| lost[0].contains(cause)), "{log}");
    let counters = lines(&log, "relay link counters")[0];
    for field in [
        "up_seconds=",
        "streams_opened=1",
        "bytes_to_relay=",
        "violations=0",
    ] {
        assert!(counters.contains(field), "{field}: {counters}");
    }
    // Once more the first failed dial after a loss is INFO; a dial that
    // fails is logged after the link has ended, so this waits for it.
    let info = "INFO climon2_monitor::remote::hold: relay dial failed";
    says(&hub, "monitor", info, 2);
    leave(monitor);
    relay.start_again();
    relay.stop();
    hub.assert_clean();
}

/// What a monitor says of itself in its log when it starts.
const INSTANCE: &str = "monitor instance monitor=\"";

/// Waits until `package`'s logs whose names start with `role` have `count`
/// records or more that say `text` about the monitor `monitor`, and gives
/// them.
fn of(package: &Package, role: &str, text: &str, monitor: &str, count: usize) -> Vec<String> {
    let named = format!("monitor=\"{monitor}\"");
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let log = logged(package, role);
        let said = lines(&log, text).into_iter();
        let about: Vec<_> = said.filter(|line| line.contains(&named)).collect();
        if about.len() >= count {
            return about.into_iter().map(str::to_owned).collect();
        }
        assert!(
            Instant::now() < deadline,
            "{text:?} {named} x{count}:\n{log}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until `monitor`'s top row satisfies `done`, saying `what` if it
/// never does.
fn top(monitor: &mut Terminal, what: &str, done: impl Fn(&str) -> bool) {
    let held = |screen: &str| done(screen.lines().next().unwrap_or_default());
    if monitor.wait_for_screen(TIMEOUT, held).is_err() {
        panic!("{what}:\n{}", monitor.screen());
    }
}

/// The clocks of the links between a hub's monitors and their relay, in a
/// test build: each stands still from before its process starts, so no
/// link lapses however long a loaded machine takes between two steps. The
/// relay's stands still with the monitors': a monitor on a clock standing
/// still sends no keepalive, and a relay on real time would lose its link
/// 15 seconds after it last heard it (#1600). Against a release archive
/// there are none, and time is real.
struct StillLinks {
    /// The file of the monitors' links' clock.
    monitor: Option<String>,
    /// The file of the relay's clock.
    relay: Option<String>,
}

impl StillLinks {
    /// Both clocks, their files in `hub`'s home.
    fn new(hub: &Package) -> Self {
        let still = |name: &str| {
            let file = hub.isolation.home().join(name);
            (!archive()).then(|| {
                StillClock::stopped(file.clone());
                file.to_str().unwrap().to_owned()
            })
        };
        Self {
            monitor: still("monitor-link-clock"),
            relay: still("relay-clock"),
        }
    }

    /// What names the links' clock to a hub monitor.
    fn monitor(&self) -> Vec<(&str, &str)> {
        let file = self.monitor.as_deref();
        file.map(|file| ("CLIMON2_MONITOR_LINK_CLOCK", file))
            .into_iter()
            .collect()
    }

    /// A relay, in a home of its own, whose clock stands still with the
    /// monitors'.
    fn relay(&self) -> RelayHome {
        let file = self.relay.as_deref();
        let hook = file.map(|file| ("CLIMON2_RELAY_CLOCK", file));
        RelayHome::start_with(&hook.into_iter().collect::<Vec<_>>())
    }
}

/// Starts another monitor of `hub`'s home, its links on `links`' clock, and
/// takes control of the session titled Alpha from it: the monitor, and the
/// 8 digits it logged of its monitor instance, which `known` gains.
///
/// A monitor that starts takes control of the first row in its status
/// order, which is whichever session's status changed last, so it is not
/// always Alpha. Once that choice has settled, Alpha is selected by its
/// title, which takes control of it from whichever monitor had it.
///
/// That choice is the new monitor's to keep only while every link stays
/// up: after a lost link, a monitor that controlled Alpha takes it back
/// once its relay finds Alpha with no controller, and the new monitor's
/// own take can fall between the two (#1312 replaces that test by a
/// Retake). So no link here runs on real time (#1715).
fn started(hub: &Package, links: &StillLinks, known: &mut Vec<String>) -> (Terminal, String) {
    let mut monitor = hub_monitor_in(hub, json!({}), &links.monitor());
    lists(&mut monitor, &[&["Alpha"], &[RELAYED]]);
    top(&mut monitor, "nothing chosen", |top| {
        top.contains("   Controlling")
    });
    // A bare Escape, which a modal takes once the next byte arrives: here
    // a focus report, which is never a key.
    monitor.send("\x1b\x1b[I").unwrap();
    enter(&mut monitor, "Alpha");
    top(&mut monitor, "Alpha not controlled", |top| {
        support::names(top, "Alpha") && top.contains("   Controlling")
    });
    let log = says(hub, "monitor", INSTANCE, known.len() + 1);
    let stated = lines(&log, INSTANCE).into_iter();
    let mut digits = stated.map(|line| line.rsplit('"').nth(1).unwrap().to_owned());
    let new = digits.find(|digits| !known.contains(digits)).unwrap();
    assert_eq!(new.len(), 8, "{new}");
    known.push(new.clone());
    (monitor, new)
}

/// HOME-11 at the Pair layer (spec #705; G1-G3, G5): each monitor of a
/// home writes the first 8 digits of its monitor instance once when it
/// starts, and the relay's records about that monitor's connection carry
/// the same digits as `monitor`: its link up, with how many monitors are
/// linked now, its session records, its link ended, with why and how many
/// are still linked, and its counters. A cut stays one record for the hub
/// home, followed by one "link ended" for each connection it closed, and
/// no link was lost, so "relay link lost" is not written. Every link's
/// clock stands still, so none is lost on a loaded machine either.
#[test]
fn home_11_both_logs_name_each_monitor_of_a_home_by_the_same_eight_digits() {
    let hub = Package::new();
    let links = StillLinks::new(&hub);
    let mut relay = links.relay();
    pair(&hub, &mut relay);
    let alpha = watched(&relay.package, "Alpha");
    let opened = format!("session stream opened session={alpha}");
    let gained = format!("hub monitor gained control of a session session={alpha}");
    let mut known = Vec::new();

    let (first, a) = started(&hub, &links, &mut known);
    let up = of(&relay.package, "relay", "relay link up", &a, 1);
    assert!(up[0].contains(" monitors=1 "), "{up:?}");
    of(&relay.package, "relay", &opened, &a, 1);
    of(&relay.package, "relay", &gained, &a, 1);

    let (second, b) = started(&hub, &links, &mut known);
    let up = of(&relay.package, "relay", "relay link up", &b, 1);
    assert!(up[0].contains(" monitors=2 "), "{up:?}");
    of(&relay.package, "relay", "· 2 monitors linked\"", &b, 1);
    of(&relay.package, "relay", &opened, &b, 1);
    of(&relay.package, "relay", &gained, &b, 1);
    let lost = format!("hub monitor lost control of a session session={alpha}");
    of(&relay.package, "relay", &lost, &a, 1);

    leave(second);
    let ended = of(&relay.package, "relay", "relay link ended hub=", &b, 1);
    let stopped = " why=\"hub monitor stopped\" monitors=1";
    assert!(ended[0].ends_with(stopped), "{ended:?}");
    of(&relay.package, "relay", "· 1 monitor still linked\"", &b, 1);
    of(&relay.package, "relay", "session stream ended", &b, 1);
    of(&relay.package, "relay", "relay link counters", &b, 1);

    let (third, c) = started(&hub, &links, &mut known);
    let up = of(&relay.package, "relay", "relay link up", &c, 1);
    assert!(up[0].contains(" monitors=2 "), "{up:?}");
    relay.wait_for(LINKED);
    relay.press("c");
    relay.wait_for(" On hold");
    let cut = "why=\"cut by the relay's user\"";
    for (monitor, still) in [(&a, 1), (&c, 0)] {
        let closed = of(&relay.package, "relay", cut, monitor, 1);
        let counted = format!("{cut} monitors={still}");
        assert!(closed[0].contains("relay link ended hub="), "{closed:?}");
        assert!(closed[0].ends_with(&counted), "{closed:?}");
        of(&relay.package, "relay", "relay link counters", monitor, 1);
    }
    leave(first);
    leave(third);
    finish(&relay.package);
    let relay = relay.stopped();

    let log = logged(&relay, "relay");
    for said in [
        "event=\"paired with ",
        "ended: cut by the relay's user\"",
        "event=\"on hold: refusing every hub monitor, keeping every pairing\"",
    ] {
        let found = lines(&log, said);
        assert_eq!(found.len(), 1, "{said}:\n{log}");
        assert!(!found[0].contains("monitor="), "the hub home's: {log}");
    }
    assert!(!log.contains("relay link lost"), "{log}");
    // The pairing command's check link, then each monitor's own.
    for each in [
        "relay link up",
        "relay link ended hub=",
        "relay link counters",
    ] {
        let found = lines(&log, each);
        assert_eq!(found.len(), 4, "{each}:\n{log}");
        let named = |line: &&str| line.contains(" monitor=\"");
        assert!(found.iter().all(named), "{each}:\n{log}");
    }
    let hub_log = logged(&hub, "monitor");
    let stated = lines(&hub_log, INSTANCE);
    assert_eq!(stated.len(), 3, "once for each monitor: {hub_log}");
    assert!(
        stated.iter().all(|line| line.contains(" INFO ")),
        "{hub_log}"
    );
    assert_eq!(known, [a, b, c]);
    hub.assert_clean();
}

/// A kept session on `package`'s machine running `script` in bash,
/// started in a folder named `WORKDIR-MARK` with `SECRET_ENV` set to
/// `ENVIRONMENT-MARK`. Its daemon reads a turn clock nothing advances
/// ([`T0`]), as [`kept`](support::remote::kept)'s do, so no real-time
/// deadline of the daemon runs out on a slow machine. A release archive's
/// daemon has no clock hook.
fn marked(package: &Package, script: &str) {
    let home = package.isolation.home();
    let folder = home.join("WORKDIR-MARK");
    fs::create_dir(&folder).unwrap();
    let isolated = package.command("c2");
    let mut command = climon2_test_term::process_command(package.executable_home().join("c2"));
    command
        .args(["exec", "--detached", "/bin/bash", "-c", script])
        .env_clear()
        .envs(isolated.iter_full_env_as_str())
        .env("SECRET_ENV", "ENVIRONMENT-MARK")
        .current_dir(&folder);
    if !archive() {
        let clock = home.join("marked-clock");
        fs::write(&clock, T0.to_string()).unwrap();
        command.env("CLIMON2_DAEMON_CLOCK", clock);
    }
    let output = climon2_test_term::output_within(&mut command, TIMEOUT);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// LOG-07 (R16): a session's arguments, working directory, environment
/// values and content appear in no log on either machine, at any level,
/// though the hub monitor lists the session and shows its content.
#[test]
fn log_07_no_session_argument_directory_environment_or_content_is_logged() {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    // The session reports its work (OSC 7501), which has no deadline, so
    // `enter` finds it Running however long the machine takes to get
    // there; work inferred from its output would ask for attention 10 s
    // after the output stops (#1744).
    let script = "printf '\\033]7501;state=working\\033\\\\'; \
         printf '\\033]2;Marked\\007'; echo \"CONTENT-$SECRET_ENV-SHOWN\"; \
         : ARGUMENT-MARK; until [ -e \"$HOME/finish\" ]; \
         do sleep 0.1; done";
    marked(&relay.package, script);
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["Marked"], &[RELAYED]]);
    enter(&mut monitor, "Marked");
    shows(&mut monitor, "CONTENT-ENVIRONMENT-MARK-SHOWN");
    leave(monitor);
    finish(&relay.package);
    let relay = relay.stopped();
    for package in [&hub, &relay] {
        for log in package.logs() {
            let text = String::from_utf8_lossy(&fs::read(&log).unwrap()).into_owned();
            for mark in [
                "ARGUMENT-MARK",
                "WORKDIR-MARK",
                "ENVIRONMENT-MARK",
                "CONTENT-",
            ] {
                assert!(!text.contains(mark), "{mark} in {}:\n{text}", log.display());
            }
        }
    }
    hub.assert_clean();
}
