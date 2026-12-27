//! #1325 (spec #1300): the packaged web monitor, started by `c2 web` in a
//! test home, at the Web layer: real programs, no browser. The scenarios
//! are rows of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`): WREQ-01, WLIFE-01,
//! WCMD-08, the "still running" record of WLOG-01, and
//! WLOG-06. Every expectation is written here from those rows and the
//! specification's settings table, never taken from the code under test.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    browser::{Request, Visitor},
    web::{self, WebClock, WebMonitor},
};
use std::{
    fs,
    net::{SocketAddr, TcpStream},
    path::Path,
    process::Output,
};
use support::{
    Package,
    library::archive,
    scripted,
    web::{c2, config, refusal, refused, started},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();

/// The one refusal of a request for a path the web monitor has nothing
/// at: a whole plain-HTTP answer, which the browser stand-in checks, that
/// says nothing of the request (`web_requests.rs` holds the rest).
fn assert_refused(address: SocketAddr) {
    let nothing = Request::new("GET", "/nothing").host("localhost");
    let answer = Visitor::at(address).ask(&nothing);
    assert_eq!(answer.status, "404 Not Found", "{address}");
    assert_eq!(answer.text(), "Not found\n", "{address}");
}

/// Holds that the folder `folder` and each of `files` in it have exactly
/// the permissions that leave them to their owner.
#[cfg(unix)]
fn assert_owner_only(folder: &Path, files: &[&str]) {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode(folder), 0o700);
    for file in files {
        assert_eq!(mode(&folder.join(file)), 0o600, "{file}");
    }
}

/// On Windows the harness holds each to the private descriptor before it
/// stops the web monitor (`WebMonitor::check_kept`).
#[cfg(windows)]
fn assert_owner_only(_folder: &Path, _files: &[&str]) {}

/// WREQ-01 (R1-3): `c2 web` listens on TCP loopback only, IPv4 and IPv6,
/// and speaks plain HTTP. The operating system's list of the process's
/// listeners holds the two loopback addresses at the port and nothing
/// else, whatever the other `web` settings say.
#[test]
fn wreq_01_c2_web_listens_on_tcp_loopback_only_and_speaks_plain_http() {
    let package = Package::new();
    for (launched, rest) in [
        ("web", ""),
        (
            "w",
            "web.addresses = [\"https://web.example.com\", \"https://other.example:8443\"]\n\
             web.transport = \"none\"",
        ),
    ] {
        let command = c2(&package, &[launched]);
        let web =
            WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, rest))
                .unwrap_or_else(|refused| panic!("c2 {launched} did not start: {refused:?}"));
        let addresses = web.addresses();
        assert_eq!(web.listeners(), addresses, "c2 {launched}: {rest}");
        assert!(addresses.iter().all(|address| address.ip().is_loopback()));
        assert_eq!(addresses.len(), 1 + usize::from(web::has_ipv6_loopback()));
        for address in addresses {
            assert_refused(address);
        }
        web.stopped();
    }
    package.isolation.assert_clean();
}

/// What `c2 web` says when it cannot listen at `address`.
fn port_taken(address: SocketAddr) -> String {
    format!(
        "climon2: error: cannot listen on {address}: another program is using the port, and c2 \
         web uses no other (the web.port setting chooses it)\n"
    )
}

/// Runs `c2 web` on a port that this test holds at the loopback address
/// numbered `held` (see `web::loopback_addresses`) and at none before it,
/// and returns that address once the refusal names it.
///
/// The addresses before it have to be free for `c2 web` to reach it, so
/// any program can take one of them first. The refusal then names that
/// one, as it should, and this tries again on another port.
fn refused_at(package: &Package, held: usize) -> SocketAddr {
    for _ in 0..10 {
        let (port, mut holders) = web::taken_port();
        let addresses = web::loopback_addresses(port);
        drop(holders.drain(..held));
        let said = refusal(&refused(package, &["web"], &config(port, "")));
        let home = package.isolation.climon2_home();
        assert!(!web::state_file(&home).exists(), "{said}");
        if said == port_taken(addresses[held]) {
            return addresses[held];
        }
        let sooner = addresses[..held].iter().any(|one| said == port_taken(*one));
        assert!(sooner, "{:?}: {said}", addresses[held]);
    }
    panic!("another program took the addresses this test freed, ten times over");
}

/// WREQ-01 (R3): with the port taken by another program, on either
/// loopback address, `c2 web` refuses to start, says so, and tries no
/// other port: it ends without a state file. The home starts a web monitor
/// afterwards, on a port that is free.
#[test]
fn wreq_01_with_the_port_taken_c2_web_refuses_to_start_and_tries_no_other() {
    let package = Package::new();
    let families = 1 + usize::from(web::has_ipv6_loopback());
    for held in 0..families {
        let address = refused_at(&package, held);
        assert_eq!(address.is_ipv6(), held == 1, "{address}");
    }
    started(&package, "").stopped();
    package.isolation.assert_clean();
}

/// #1325 (PS5): a running web monitor's folder, lock and state file are
/// readable by their owner alone; the state file names the process, the
/// port and the version. Ctrl+C stops it with 130 and removes the state
/// file.
#[test]
fn c2_web_keeps_owner_only_files_and_stops_on_ctrl_c() {
    let package = Package::new();
    let web = started(&package, "");
    let folder = package.isolation.climon2_home().join("web");
    assert_owner_only(&folder, &["web.lock", "state.json"]);
    let state = web.state().clone();
    assert_eq!(state.pid, web.pid());
    assert_eq!(state.version, env!("CARGO_PKG_VERSION"));
    assert!(state.since > 0);
    let mut files: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(files, ["state.json", "web.lock"]);
    let port = web.port();
    let last = web.last_line();
    let stopped = web.stop(web::INTERRUPT);
    assert_eq!(stopped.status.code(), Some(130));
    assert_eq!(
        web::lines(&stopped.stdout),
        [web::start_lines(port), vec![last]].concat()
    );
    assert_eq!(String::from_utf8(stopped.stderr).unwrap(), "");
    assert!(!folder.join("state.json").exists());
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    package.isolation.assert_clean();
}

/// WLIFE-01 (PS2-3): a second web monitor in a home, on the same port or
/// on another, fails with the climon2 error code, names the first's
/// process and port, and changes nothing. Web monitors in two homes do not
/// affect each other.
#[test]
fn wlife_01_a_second_web_monitor_in_a_home_fails_naming_the_first() {
    let package = Package::new();
    let home = package.isolation.climon2_home();
    let first = started(&package, "");
    let named = format!(
        "climon2: error: a web monitor is already running in this climon2 home (process {}, \
         port {})\n",
        first.pid(),
        first.port()
    );
    let left = |file: &str| fs::read(home.join("web").join(file)).unwrap();
    let before = (left("state.json"), left("web.lock"), first.listeners());
    // The other port is one this test holds: a second start that tried to
    // listen there would say that the port is taken, not name the first.
    let (other_port, _held) = web::taken_port();
    for port in [first.port(), other_port] {
        let said = refusal(&refused(&package, &["web"], &config(port, "")));
        assert_eq!(said, named, "port {port}");
        let after = (left("state.json"), left("web.lock"), first.listeners());
        assert_eq!(after, before, "port {port}");
        assert_refused(first.addresses()[0]);
    }

    // Another home runs its own, and stopping either leaves the other.
    let elsewhere = Package::new();
    let second = started(&elsewhere, "");
    assert_ne!(second.port(), first.port());
    assert_ne!(second.pid(), first.pid());
    assert_eq!(first.listeners(), before.2);
    assert_refused(second.addresses()[0]);
    first.stopped();
    assert_refused(second.addresses()[0]);
    second.stopped();

    // With the first gone, the home starts another.
    started(&package, "").stopped();
    package.isolation.assert_clean();
    elsewhere.isolation.assert_clean();
}

/// The integer settings of `web` with their ranges, from the
/// specification's settings table; `web.port` is apart, below.
const RANGES: [(&str, i64, i64); 4] = [
    ("web.pairing_days", 1, 365),
    ("web.wide_from_px", 320, 4096),
    ("web.notifications.hold_seconds", 0, 300),
    ("web.limits.show_bytes", 1_048_576, 67_108_864),
];

/// A command that does nothing and ends.
const NOTHING: &[&str] = if cfg!(windows) {
    &["cmd.exe", "/d", "/c", "exit"]
} else {
    &["true"]
};

/// `c2 exec` in a home whose `config.toml` is `config`: what it left once
/// it started a session, or did not.
fn exec(package: &Package, config: &str) -> Output {
    let file = package.isolation.climon2_home().join("config.toml");
    fs::write(file, config).expect("write config.toml");
    scripted(package, "c2", &[&["exec", "--detached"], NOTHING].concat())
}

/// WCMD-08 (C17, C22, C24), `c2 exec`'s part: it reads no setting of
/// `web`, and checks the table all the same. Each end of each range is
/// accepted. One past it, the wrong type, a wrong form, and a mistake in
/// another table stop it as they stop `c2 web`, with the config registry's
/// message.
#[test]
fn wcmd_08_a_mistake_in_the_web_table_stops_c2_exec_too() {
    // A session's daemon has to leave the job that cargo runs a test in.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let ports = ("web.port", 1, 65535);
    for (path, min, max) in RANGES.into_iter().chain([ports]) {
        let both = [min, max].map(|end| exec(&package, &format!("{path} = {end}\n")));
        for accepted in both {
            assert_eq!(accepted.status.code(), Some(0), "{path}: {accepted:?}");
        }
        let message = format!("{path} must be an integer from {min} to {max}");
        for wrong in [
            format!("{}", min - 1),
            format!("{}", max + 1),
            format!("\"{min}\""),
        ] {
            assert_exec_stops(&package, &format!("{path} = {wrong}\n"), &message);
        }
    }
    for (mistake, message) in [
        (
            "web.notifications.enabled = 0\n",
            "web.notifications.enabled must be true or false",
        ),
        (
            "tui.color = \"often\"\n",
            "tui.color must be \"auto\" or \"never\"",
        ),
    ] {
        assert_exec_stops(&package, mistake, message);
    }
    package.isolation.assert_clean();
}

/// `c2 exec` with `config` as its `config.toml` runs nothing, exits with
/// the climon2 error code and says the config registry's `message`, as
/// `c2 web` does.
fn assert_exec_stops(package: &Package, config: &str, message: &str) {
    let said = refusal(&exec(package, config));
    let expected = format!("climon2: error: config.toml is invalid: {message}");
    assert!(said.starts_with(&expected), "{config}: {said}");
}

/// `c2 web` with `rest` in its `config.toml` starts, and is stopped.
fn assert_accepted(package: &Package, rest: &str) {
    started(package, rest).stopped();
}

/// `c2 web` with `config` as its `config.toml` stops with the config
/// registry's `message`, and serves nothing.
fn assert_mistake(package: &Package, config: &str, message: &str) {
    let said = refusal(&refused(package, &["web"], config));
    assert_eq!(
        said,
        format!("climon2: error: config.toml is invalid: {message}\n"),
        "{config}"
    );
    let state = web::state_file(&package.isolation.climon2_home());
    assert!(!state.exists(), "{config}");
}

/// WCMD-08 (C17, C22): `c2 web` accepts each end of each integer setting's
/// range, and one past it, the wrong type and a wrong form each stop it
/// with the config registry's message.
#[test]
fn wcmd_08_c2_web_takes_each_end_of_each_range_and_nothing_past_it() {
    let package = Package::new();
    for (path, min, max) in RANGES {
        for end in [min, max] {
            assert_accepted(&package, &format!("{path} = {end}"));
        }
        let message = format!("{path} must be an integer from {min} to {max}");
        for wrong in [
            (min - 1).to_string(),
            (max + 1).to_string(),
            format!("\"{min}\""),
            "1.5".to_owned(),
        ] {
            assert_mistake(&package, &format!("{path} = {wrong}"), &message);
        }
    }
    package.isolation.assert_clean();
}

/// WCMD-08 (C17, R3): `web.port` takes 1 to 65535. Each end passes the
/// check of `config.toml`: `c2 web` serves there, or fails only because it
/// cannot listen on that port on this machine. One past each end, the
/// wrong type and a wrong form stop it with the registry's message.
#[test]
fn wcmd_08_c2_web_takes_each_end_of_the_port_range() {
    let package = Package::new();
    let file = package.isolation.climon2_home().join("config.toml");
    for end in [1, 65535] {
        fs::write(&file, format!("web.port = {end}\n")).unwrap();
        match WebMonitor::start(&package.isolation, &c2(&package, &["web"])) {
            Ok(web) => {
                assert_eq!(web.port(), end);
                web.stopped();
            }
            Err(refused) => {
                let said = refusal(&refused);
                let cannot = said.starts_with("climon2: error: cannot listen on ");
                assert!(cannot && said.contains(&format!(":{end}: ")), "{said}");
            }
        }
    }
    let message = "web.port must be an integer from 1 to 65535";
    for wrong in ["0", "65536", "\"7280\"", "7280.5", "true"] {
        assert_mistake(&package, &format!("web.port = {wrong}\n"), message);
    }
    package.isolation.assert_clean();
}

/// WCMD-08 (C17, C22): the settings of `web` that are not integers. A
/// right value of each is accepted, and the wrong type and a wrong form
/// each stop `c2 web` with the config registry's message.
#[test]
fn wcmd_08_c2_web_checks_every_other_web_setting() {
    let package = Package::new();
    let sixteen: Vec<String> = (1..=16)
        .map(|n| format!("\"https://h{n}.example\""))
        .collect();
    let longest = format!("a{}", "b".repeat(31));
    for accepted in [
        "web.notifications.enabled = false".to_owned(),
        format!("web.addresses = [{}]", sixteen.join(", ")),
        "web.transport = \"none\"".to_owned(),
        "web.notifications.extra_push_hosts = [\"push.example.com\"]".to_owned(),
        "web.header.items = []\nweb.strip.items = [{ item = \"label\", width = 65535 }, \
         { item = \"status\", width = \"100%\" }]"
            .to_owned(),
    ] {
        assert_accepted(&package, &accepted);
    }
    // The longest name a plugin may have passes the check of the file.
    // No plugin can be installed yet, so the start stops on that instead.
    let named = format!("web.transport = \"{longest}\"");
    let said = refusal(&refused(&package, &["web"], &named));
    assert_eq!(
        said,
        format!(
            "climon2: error: no transport plugin named \"{longest}\" is installed (the \
             web.transport setting, or --transport, names it; \"none\" starts no transport)\n"
        )
    );
    let origin = "must be an \"https://\" origin: a host name and an optional port, with no path";
    let transport = "web.transport must be \"none\" or a transport plugin's name: 1 to 32 of \
                     a-z, 0-9 and -, starting with a letter";
    let host = "web.notifications.extra_push_hosts[1] must be an exact host name, with no \
                wildcard, scheme or port";
    let seventeen = format!("{}, \"https://h17.example\"", sixteen.join(", "));
    for (mistake, message) in [
        (
            "web.notifications.enabled = \"false\"".to_owned(),
            "web.notifications.enabled must be true or false".to_owned(),
        ),
        (
            "web.notifications.enabled = 0".to_owned(),
            "web.notifications.enabled must be true or false".to_owned(),
        ),
        (
            format!("web.addresses = [{seventeen}]"),
            "web.addresses may list at most 16 origins".to_owned(),
        ),
        (
            "web.addresses = \"https://a.example\"".to_owned(),
            "web.addresses must be a list of strings".to_owned(),
        ),
        (
            "web.addresses = [\"http://a.example\"]".to_owned(),
            format!("web.addresses[1] {origin}"),
        ),
        (
            "web.addresses = [\"https://a.example\", \"https://192.0.2.1\"]".to_owned(),
            format!("web.addresses[2] {origin}"),
        ),
        (
            format!("web.transport = \"{longest}c\""),
            transport.to_owned(),
        ),
        (
            "web.transport = \"Tailscale\"".to_owned(),
            transport.to_owned(),
        ),
        ("web.transport = 1".to_owned(), transport.to_owned()),
        (
            "web.notifications.extra_push_hosts = \"push.example.com\"".to_owned(),
            "web.notifications.extra_push_hosts must be a list of strings".to_owned(),
        ),
        (
            "web.notifications.extra_push_hosts = [\"*.example.com\"]".to_owned(),
            host.to_owned(),
        ),
        (
            "web.header.items = [{ item = \"status\", width = 0 }]".to_owned(),
            "web.header.items[1].width must be 1 to 65535 pixels or \"1%\" to \"100%\"".to_owned(),
        ),
        (
            "web.strip.items = [{ item = \"status\", width = \"101%\" }]".to_owned(),
            "web.strip.items[1].width must be 1 to 65535 pixels or \"1%\" to \"100%\"".to_owned(),
        ),
        (
            "web.strip.items = { item = \"label\" }".to_owned(),
            "web.strip.items must be a list of tables".to_owned(),
        ),
        (
            "web.header.items = [{ item = \"clock\" }]".to_owned(),
            "web.header.items[1].item must be one of status, control, key_mode, error, links, \
             label, palette_hint"
                .to_owned(),
        ),
        (
            "web.limits = 1".to_owned(),
            "web.limits must be a table".to_owned(),
        ),
    ] {
        assert_mistake(&package, &mistake, &message);
    }
    package.isolation.assert_clean();
}

/// WCMD-08 (C24): a mistake in any table of `config.toml` stops `c2 web`,
/// with the message the table's own read gives, though the web monitor
/// uses little of those tables.
#[test]
fn wcmd_08_a_mistake_in_any_table_stops_c2_web() {
    let package = Package::new();
    for (mistake, message) in [
        (
            "client.escape_prefix = \"Q\"",
            "client.escape_prefix: invalid key string \"Q\"",
        ),
        (
            "scrollback.max_rows = 100001",
            "scrollback.max_rows must be an integer from 0 to 100000",
        ),
        (
            "monitor.limits.ui.fps = 500",
            "monitor.limits.ui.fps must be an integer from 1 to 120",
        ),
        (
            "tui.color = \"often\"",
            "tui.color must be \"auto\" or \"never\"",
        ),
        (
            "relay.limits.payload.wire_frame_bytes = 16383",
            "relay.limits.payload.wire_frame_bytes (16383) must be at least 16384, the least \
             record ceiling a link allows",
        ),
    ] {
        for launched in ["web", "w"] {
            let said = refusal(&refused(&package, &[launched], mistake));
            assert_eq!(
                said,
                format!("climon2: error: config.toml is invalid: {message}\n"),
                "c2 {launched}: {mistake}"
            );
        }
    }
    // It stopped before it made its folder in the home.
    assert!(!package.isolation.climon2_home().join("web").exists());
    package.isolation.assert_clean();
}

/// WCMD-08 (C17): left out, `web.port` has its default, 7280. With no
/// `config.toml`, `c2 web` serves there, or fails only because another
/// program on this machine has that port.
#[test]
fn wcmd_08_with_no_config_file_c2_web_uses_port_7280() {
    let package = Package::new();
    match WebMonitor::start(&package.isolation, &c2(&package, &["web"])) {
        Ok(web) => {
            assert_eq!(web.port(), 7280);
            assert_eq!(web.listeners(), web::loopback_addresses(7280));
            web.stopped();
        }
        Err(refused) => {
            let said = refusal(&refused);
            assert!(
                said.starts_with("climon2: error: cannot listen on ")
                    && said.contains(":7280: another program is using the port"),
                "{said}"
            );
        }
    }
    package.isolation.assert_clean();
}

/// 24 hours, in milliseconds.
const DAY: u64 = 24 * 60 * 60 * 1000;

/// The "still running" records of a web monitor's log.
fn still_running(log: &str) -> Vec<&str> {
    let records = log
        .lines()
        .filter(|line| line.contains("web monitor still running"));
    records.collect()
}

/// WLOG-01 (D1-2, #1327): the run's log, under the `web` role, gets a
/// "still running" record when 24 hours have passed on the test's clock,
/// and not a millisecond before. A release archive has no clock hook: real
/// time shows only the log, with no such record when it starts.
#[test]
fn wlog_01_a_still_running_record_comes_at_24_hours_and_not_before() {
    let package = Package::new();
    let folder = tempfile::tempdir().unwrap();
    let clock = WebClock::stopped(folder.path().join("web-clock"));
    let mut command = c2(&package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    let mut web =
        WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, ""))
            .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    let log = web.log();
    assert!(log.contains(" role=web "), "{log}");
    if !archive() {
        web.move_clock(&clock, DAY - 1);
        let log = web.log();
        assert_eq!(still_running(&log), Vec::<&str>::new(), "{log}");
        web.move_clock(&clock, DAY);
    }
    let log = web.log();
    let records = still_running(&log);
    assert_eq!(records.len(), usize::from(!archive()), "{log}");
    for record in records {
        assert!(record.contains(" INFO "), "{record}");
        assert!(record.ends_with(" hours=24"), "{record}");
    }
    web.stopped();
    package.isolation.assert_clean();
}

/// Moves the web monitor's clock on by three days, a "still running" record
/// at a time, and has a request answered after each. A release archive has
/// no clock hook, so no `clock` to move: only the requests are made.
fn serves_on(web: &mut WebMonitor, clock: Option<&WebClock>) {
    for day in 1..=3 {
        if let Some(clock) = clock {
            web.move_clock(clock, day * DAY);
        }
        assert_refused(web.addresses()[0]);
    }
}

/// The one line about the log among what a stopped web monitor printed: it
/// printed its start lines, that line and its stop line `last`, which names
/// the log all the same (WCON-03), and nothing else
/// about the log, on stderr either. The requests that show it still serves
/// are refused ones, so a minute's summary of the visitors may be printed
/// too (#1364): those lines are set aside.
fn told_of_the_log(stopped: &std::process::Output, port: u16, last: &str) -> String {
    let mut lines = web::lines(&stopped.stdout);
    lines.retain(|line| !line.starts_with("c2 web: visitors refused: "));
    // What the start says of notifications comes after a log's trouble
    // that the start already knew of, and before one found later.
    // It names each host the setting lists, which is how one of these
    // scenarios fills its log.
    lines.retain(|line| !line.starts_with("c2 web: notifications: "));
    let started = &web::start_lines(port)[..4];
    assert_eq!(lines[..started.len().min(lines.len())], *started);
    let [told, stop] = &lines[started.len()..] else {
        panic!("not two lines after the start: {lines:?}");
    };
    assert_eq!(stop, last);
    let stderr = String::from_utf8_lossy(&stopped.stderr);
    assert!(!stderr.contains("event"), "{stderr}");
    told.clone()
}

/// WLOG-06 (D13), WCON-03: a log that is full, and whose file is then taken away,
/// is told of once on the terminal, and the web monitor keeps serving. The
/// start record holds the settings, so a list of push hosts longer than the
/// log's 8 MiB fills it.
#[test]
fn wlog_06_a_full_log_is_told_once_and_c2_web_keeps_serving() {
    let package = Package::new();
    let folder = tempfile::tempdir().unwrap();
    let clock = WebClock::stopped(folder.path().join("web-clock"));
    let mut command = c2(&package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    let label = "a".repeat(60);
    let hosts: Vec<String> = (0..34_000)
        .map(|n| format!("\"h{n:05}.{label}.{label}.{label}.{label}\""))
        .collect();
    let rest = format!(
        "web.notifications.extra_push_hosts = [{}]",
        hosts.join(", ")
    );
    let mut web =
        WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, &rest))
            .unwrap_or_else(|refused| panic!("c2 web did not start: {:?}", refused.status));
    assert_refused(web.addresses()[0]);
    let (port, file, last) = (web.port(), web.log_file(), web.last_line());
    let log = fs::read_to_string(&file).unwrap();
    assert_eq!(log.len(), 8 * 1024 * 1024);
    assert!(log.ends_with("\nlog limit reached\n"));
    fs::remove_dir_all(file.parent().unwrap()).unwrap();
    serves_on(&mut web, (!archive()).then_some(&clock));
    assert_eq!(
        told_of_the_log(&web.stopped(), port, &last),
        "c2 web: the log is full, and nothing more is written to it. The web monitor keeps \
         serving."
    );
    package.isolation.assert_clean();
}

/// `c2 web` on `clock`, whose log takes nothing after its first line. The
/// operating system lets the process write no file past its first 512 bytes,
/// which that line and the state file fit in.
#[cfg(unix)]
fn with_an_unwritable_log(package: &Package, clock: &WebClock) -> (WebMonitor, Option<fs::File>) {
    let mut command = package.command("/bin/sh");
    command.args(["-c", "trap '' XFSZ; ulimit -f 1; exec \"$0\" web"]);
    command.arg(package.executable_home().join("c2"));
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    let web = WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, ""))
        .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    (web, None)
}

/// As on macOS and Linux, once the web monitor has started. Windows limits no
/// file's size: it lets nobody write a file while a program holds a shared
/// lock on it, as this test does until it lets go of the file it is given.
#[cfg(windows)]
fn with_an_unwritable_log(package: &Package, clock: &WebClock) -> (WebMonitor, Option<fs::File>) {
    let mut command = c2(package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    let web = WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, ""))
        .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    let log = fs::File::open(web.log_file()).unwrap();
    log.lock_shared().unwrap();
    (web, Some(log))
}

/// WLOG-06 (D13), WCON-03: a log whose file can no longer be written is told of once
/// on the terminal, however many records are lost, and the web monitor keeps
/// serving. On Windows the log fails after the start, so it takes the clock
/// to have a record lost, and a release archive has no clock hook: there the
/// test runs on a test build alone.
#[test]
fn wlog_06_an_unwritable_log_is_told_once_and_c2_web_keeps_serving() {
    if cfg!(windows) && archive() {
        return;
    }
    let package = Package::new();
    let folder = tempfile::tempdir().unwrap();
    let clock = WebClock::stopped(folder.path().join("web-clock"));
    let (mut web, held) = with_an_unwritable_log(&package, &clock);
    serves_on(&mut web, (!archive()).then_some(&clock));
    let (port, log, last) = (web.port(), web.log(), web.last_line());
    assert!(log.contains(" role=web "), "{log}");
    assert_eq!(still_running(&log), Vec::<&str>::new(), "{log}");
    let told = told_of_the_log(&web.stopped(), port, &last);
    assert!(
        told.starts_with("c2 web: the log cannot be written (")
            && told.ends_with("), so records may be missing. The web monitor keeps serving."),
        "{told}"
    );
    drop(held);
    package.isolation.assert_clean();
}
