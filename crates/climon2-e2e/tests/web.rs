//! #1325 (spec #1300): the packaged web monitor, started by `c2 web` in a
//! test home, at the Web layer: real programs, no browser. The scenarios
//! are rows of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`): WREQ-01, WLIFE-01,
//! WCMD-08 for `c2 web`, the "still running" record of WLOG-01, and
//! WLOG-06. Every expectation is written here from those rows and the
//! specification's settings table, never taken from the code under test.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::web::{self, Answer, WebClock, WebMonitor};
use nix::sys::signal::Signal;
use std::{
    fs,
    net::{SocketAddr, TcpStream},
    os::unix::fs::PermissionsExt,
    path::Path,
};
use support::{
    Package,
    library::archive,
    web::{c2, config, refusal, refused, started},
};

/// A request for a path that the web monitor has nothing at.
const GET: &[u8] = b"GET /nothing HTTP/1.1\r\nHost: localhost\r\n\r\n";

/// The one refusal of every request that is not for a file of the page
/// (`web_page.rs`): a whole plain-HTTP answer that says nothing of the web
/// monitor or of the request.
fn assert_refused(address: SocketAddr, request: &[u8]) {
    let bytes = web::ask(address, request);
    let answer = Answer::parse(&bytes).unwrap_or_else(|| {
        panic!(
            "{address} did not answer in HTTP: {:?}",
            bytes.escape_ascii().to_string()
        )
    });
    assert_eq!(answer.status, "HTTP/1.1 404 Not Found", "{address}");
    assert_eq!(
        answer.headers,
        [
            ("Content-Type", "text/plain; charset=utf-8"),
            ("Content-Length", "10"),
            ("Connection", "close"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned())),
        "{address}"
    );
    assert_eq!(answer.body, b"Not found\n", "{address}");
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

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
             web.transport = \"tailscale\"",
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
            assert_refused(address, GET);
        }
        let stopped = web.stop(Signal::SIGTERM);
        assert_eq!(stopped.status.code(), Some(143), "c2 {launched}");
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
    started(&package, "").stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// #1325, #1329: every request that is not a `GET` or a `HEAD` of a file
/// of the page gets the one fixed refusal, whatever its method, path or
/// headers, and what is not HTTP gets no answer.
#[test]
fn every_other_request_gets_the_one_fixed_refusal() {
    let package = Package::new();
    let web = started(&package, "");
    let address = web.addresses()[0];
    for request in [
        GET,
        b"GET /socket HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n\
          Connection: Upgrade\r\nSec-WebSocket-Version: 13\r\n\r\n",
        b"POST /pair HTTP/1.1\r\nHost: web.example.com\r\nContent-Length: 2\r\n\r\n{}",
        b"OPTIONS * HTTP/1.1\r\nOrigin: https://other.example\r\n\r\n",
        b"GET /app.js HTTP/1.0\r\n\r\n",
        b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n",
        b"DELETE /manifest.webmanifest HTTP/1.1\r\nHost: localhost\r\n\r\n",
        b"OPTIONS / HTTP/1.1\r\nHost: localhost\r\n\r\n",
        b"GET /index.html HTTP/1.1\r\nHost: localhost\r\n\r\n",
    ] {
        assert_refused(address, request);
    }
    assert_eq!(web::ask(address, b"\x16\x03\x01\x00\x05hello"), b"");
    assert_refused(address, GET);
    assert_eq!(web.stop(Signal::SIGINT).status.code(), Some(130));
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
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(mode(&folder.join("web.lock")), 0o600);
    assert_eq!(mode(web.state_file()), 0o600);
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
    let stopped = web.stop(Signal::SIGINT);
    assert_eq!(stopped.status.code(), Some(130));
    assert_eq!(
        web::lines(&stopped.stdout),
        [web::start_line(port), "c2 web: stopped: Ctrl+C".to_owned()]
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
        assert_refused(first.addresses()[0], GET);
    }

    // Another home runs its own, and stopping either leaves the other.
    let elsewhere = Package::new();
    let second = started(&elsewhere, "");
    assert_ne!(second.port(), first.port());
    assert_ne!(second.pid(), first.pid());
    assert_eq!(first.listeners(), before.2);
    assert_refused(second.addresses()[0], GET);
    assert_eq!(first.stop(Signal::SIGTERM).status.code(), Some(143));
    assert_refused(second.addresses()[0], GET);
    assert_eq!(second.stop(Signal::SIGTERM).status.code(), Some(143));

    // With the first gone, the home starts another.
    started(&package, "").stop(Signal::SIGTERM);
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

/// `c2 web` with `rest` in its `config.toml` starts, and is stopped.
fn assert_accepted(package: &Package, rest: &str) {
    let stopped = started(package, rest).stop(Signal::SIGTERM);
    assert_eq!(stopped.status.code(), Some(143), "{rest}");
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
                web.stop(Signal::SIGTERM);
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
        format!("web.transport = \"{longest}\""),
        "web.notifications.extra_push_hosts = [\"push.example.com\"]".to_owned(),
        "web.header.items = []\nweb.strip.items = [{ item = \"label\", width = 65535 }, \
         { item = \"status\", width = \"100%\" }]"
            .to_owned(),
    ] {
        assert_accepted(&package, &accepted);
    }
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
            web.stop(Signal::SIGTERM);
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
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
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
        assert_refused(web.addresses()[0], GET);
    }
}

/// The one line about the log among what a stopped web monitor printed: it
/// printed its start line, that line and its stop line, and nothing else
/// about the log, on stderr either.
fn told_of_the_log(stopped: &std::process::Output, port: u16) -> String {
    assert_eq!(stopped.status.code(), Some(143), "{stopped:?}");
    let lines = web::lines(&stopped.stdout);
    let [start, told, stop] = lines.as_slice() else {
        panic!("not three lines: {lines:?}");
    };
    assert_eq!(start, &web::start_line(port));
    assert_eq!(stop, "c2 web: stopped: a termination signal");
    let stderr = String::from_utf8_lossy(&stopped.stderr);
    assert!(!stderr.contains("event"), "{stderr}");
    told.clone()
}

/// WLOG-06 (D13): a log that is full, and whose file is then taken away,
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
    assert_refused(web.addresses()[0], GET);
    let (port, file) = (web.port(), web.log_file());
    let log = fs::read_to_string(&file).unwrap();
    assert_eq!(log.len(), 8 * 1024 * 1024);
    assert!(log.ends_with("\nlog limit reached\n"));
    fs::remove_dir_all(file.parent().unwrap()).unwrap();
    serves_on(&mut web, (!archive()).then_some(&clock));
    assert_eq!(
        told_of_the_log(&web.stop(Signal::SIGTERM), port),
        "c2 web: the log is full, and nothing more is written to it. The web monitor keeps \
         serving."
    );
    package.isolation.assert_clean();
}

/// WLOG-06 (D13): a log whose file can no longer be written is told of once
/// on the terminal, however many records are lost, and the web monitor keeps
/// serving. The operating system lets the process write no file past its
/// first 512 bytes, which the log's first line and the state file fit in.
#[test]
fn wlog_06_an_unwritable_log_is_told_once_and_c2_web_keeps_serving() {
    let package = Package::new();
    let folder = tempfile::tempdir().unwrap();
    let clock = WebClock::stopped(folder.path().join("web-clock"));
    let mut command = package.command("/bin/sh");
    command.args(["-c", "trap '' XFSZ; ulimit -f 1; exec \"$0\" web"]);
    command.arg(package.executable_home().join("c2"));
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    let mut web =
        WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, ""))
            .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    serves_on(&mut web, (!archive()).then_some(&clock));
    let (port, log) = (web.port(), web.log());
    assert!(log.contains(" role=web "), "{log}");
    assert_eq!(still_running(&log), Vec::<&str>::new(), "{log}");
    let told = told_of_the_log(&web.stop(Signal::SIGTERM), port);
    assert!(
        told.starts_with("c2 web: the log cannot be written (")
            && told.ends_with("), so records may be missing. The web monitor keeps serving."),
        "{told}"
    );
    package.isolation.assert_clean();
}
