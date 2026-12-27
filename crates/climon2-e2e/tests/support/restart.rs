//! The web monitor's upgrade restart (#1415, #1438), as the Web layer's
//! scenarios make one: a web monitor on a clock that the test moves, the
//! second-release fixture installed as the current version, and the web
//! monitor that then has the old one's place.
use super::{
    Package,
    forker::Forker,
    library::{VERSION, archive, install_second_release},
    pair::{command_line, runs},
    web::{c2, config},
};
use climon2_fixtures::second_release::VERSION as SECOND;
use climon2_platform::process;
use climon2_test_term::web::{State, WebClock, WebMonitor};

/// How often the web monitor looks for a new version, in milliseconds of
/// its clock.
pub const LOOK: u64 = 500;

/// The flags that a web monitor here is started with, unless a test names
/// others. They change nothing: no transport is the default.
pub const FLAGS: [&str; 2] = ["--transport", "none"];

/// The end of the command line that the web monitor of `version` runs
/// with, started with `flags`.
pub fn web_of(version: &str, flags: &[&str]) -> String {
    format!("/{version}/climon2-web {}", flags.join(" "))
}

/// A web monitor that `c2 web` started with [`FLAGS`] in `package`'s
/// home, on a free port, with its clock standing still at its start until
/// the test moves it. A release archive has no such clock, and looks for a
/// new version on the system's.
pub fn started(package: &Package) -> (WebMonitor, WebClock) {
    started_with(package, &FLAGS, "")
}

/// As [`started`], with `flags`, and with `rest` as the rest of its
/// `config.toml` (see [`config`]).
pub fn started_with(package: &Package, flags: &[&str], rest: &str) -> (WebMonitor, WebClock) {
    let clock = WebClock::stopped(package.isolation.home().join("web-clock"));
    let mut command = c2(package, &["web"]);
    command.args(flags);
    if !archive() {
        command.env("CLIMON2_WEB_CLOCK", clock.file());
    }
    let web =
        WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, rest))
            .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    (web, clock)
}

/// Installs the second release as the current version, and lets `web`
/// look for it: its clock moves on to `millis`. Then `meanwhile` runs,
/// while or after the web monitor restarts. Returns once the new version's
/// web monitor serves in its place ([`restarted`]), which `web` is from then
/// on: what the state file said before.
pub fn upgraded(
    package: &Package,
    web: &mut WebMonitor,
    clock: &WebClock,
    millis: u64,
    meanwhile: impl FnOnce(&WebMonitor),
) -> State {
    let line = command_line(web.pid().cast_signed());
    assert!(line.ends_with(&web_of(VERSION, &FLAGS)), "{line}");
    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    install_second_release(package);
    clock.set(millis);
    meanwhile(web);
    let before = restarted(web, SECOND, &FLAGS);
    forker.stop();
    before
}

/// Returns once `version`'s web monitor, with the same `flags`, serves in
/// the place of `web`, on the port it had: what the state file said before.
/// `web` is the new one from then on. The state file that it wrote names the
/// process that serves, by its process ID and its start.
pub fn restarted(web: &mut WebMonitor, version: &str, flags: &[&str]) -> State {
    let line = web_of(version, flags);
    let before = web.restarted(|state| runs(state.pid.cast_signed(), &line));
    let state = web.state();
    // On Windows a new process has its place, which the old one waits for.
    assert_eq!(state.pid == before.pid, cfg!(unix), "{before:?} {state:?}");
    let started = process::start_time(state.pid).expect("its start");
    assert_eq!(started, Some(state.started));
    assert_eq!(state.port, before.port, "the same port");
    assert_eq!(state.socket, before.socket);
    assert!(state.since >= before.since, "it started anew");
    assert_eq!(web.listeners(), web.addresses(), "and nothing else");
    before
}
