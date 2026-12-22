//! #1275: a packaged relay whose operating system never finishes loading a
//! session's client library still stops, and still restarts for an upgrade,
//! once its wait for its links is over. The library is a named pipe, which
//! Linux's dynamic loader opens and then waits for, holding its lock: a
//! process that ran its exit handlers would wait for that lock for ever.
//! The relay's wait is passed on its hook clock, so a release archive,
//! which has no hook, runs none of this.
//!
//! The relay's clock and the hub monitor's links' clock stand still from
//! before either process starts (#1713). On a clock that still ran, the
//! relay's 30-second wait began with real time, and a loaded machine could
//! take that long to reach the move that passes it: the relay had given up
//! and ended before the test looked at it. Both stand still together, so
//! neither side's link loses the other while it sends no keepalive (#1600).
#![cfg(target_os = "linux")]

#[allow(dead_code)]
mod support;

use climon2_fixtures::second_release::VERSION as SECOND;
use climon2_test_term::{give_up::wait_for, hook_clock::StillClock};
use std::{fs, path::PathBuf};
use support::{
    Package,
    forker::Forker,
    library::{VERSION, archive, install_second_release},
    pair::{RelayHome, command_line, pair, runs},
    remote::logged,
};

/// How long a relay waits for its links to end, in milliseconds.
const LIMIT: u64 = 30_000;

/// Further than any wait of the hub monitor's default backoff, whose cap
/// is 8 seconds.
const PAST_BACKOFF: u64 = 30_000;

/// How the command line of every relay the Pair layer starts ends, while it
/// runs: one that has ended has none.
const LISTEN: &str = "--listen 127.0.0.1:0";

/// A relay stuck loading the client library of its home's session, for a
/// hub monitor that is linked, and the clocks their waits run on.
struct Stuck {
    relay: RelayHome,
    hub: Package,
    monitor: climon2_test_term::Terminal,
    /// The relay's clock: its links and its long timers, the wait for its
    /// links among them.
    clock: StillClock,
    /// The hub monitor's links' clock, its redial wait among them.
    hub_clock: StillClock,
    /// The pipe that stands for the library.
    library: PathBuf,
    _folder: tempfile::TempDir,
}

impl Stuck {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let clock = StillClock::stopped(folder.path().join("relay-clock"));
        let hub_clock = StillClock::stopped(folder.path().join("hub-clock"));
        let hook = ("CLIMON2_RELAY_CLOCK", clock.file().to_str().unwrap());
        let mut relay = RelayHome::start_private_with(&[hook]);
        let installed = relay.package.executable_home().join(VERSION);
        let library = installed.join(climon2_core::layout::client_library_name());
        fs::remove_file(&library).unwrap();
        nix::unistd::mkfifo(&library, nix::sys::stat::Mode::S_IRWXU).unwrap();
        let hub = Package::new();
        pair(&hub, &mut relay);
        let file = hub_clock.file().to_str().unwrap();
        let hook = ("CLIMON2_MONITOR_LINK_CLOCK", file);
        let monitor = support::pair::hub_monitor_in(&hub, serde_json::json!({}), &[hook]);
        let pid = relay.pid();
        wait_for("the relay to load the library", || {
            loading(pid).then_some(())
        });
        Self {
            relay,
            hub,
            monitor,
            clock,
            hub_clock,
            library,
            _folder: folder,
        }
    }

    /// Passes the relay's wait for its link, once it has begun, and waits
    /// until `done`.
    fn wait_out(&self, what: &str, done: impl Fn() -> bool) {
        let begun = format!("relay waits for its links to end links=1 limit_ms={LIMIT}");
        wait_for("the relay to wait for its link", || {
            let log = logged(&self.relay.package, "relay-");
            log.contains(&begun).then_some(())
        });
        assert!(loading(self.relay.pid()), "the load goes on");
        self.clock.set(LIMIT);
        wait_for(what, || done().then_some(()));
    }

    /// The relay's log says once that it gave up, and on what.
    fn gave_up(&self) {
        let log = logged(&self.relay.package, "relay-");
        let said = "relay ends without waiting longer for its links";
        let said: Vec<_> = log.lines().filter(|line| line.contains(said)).collect();
        assert_eq!(said.len(), 1, "{log}");
        assert!(said[0].contains("WARN"), "{log}");
        assert!(said[0].ends_with("links=1 loads=1 clients=0"), "{log}");
    }
}

/// Whether the process `pid` has a thread loading a library, by its name.
fn loading(pid: i32) -> bool {
    let threads = fs::read_dir(format!("/proc/{pid}/task")).unwrap();
    threads.flatten().any(|thread| {
        let name = fs::read_to_string(thread.path().join("comm"));
        name.is_ok_and(|name| name == "load\n")
    })
}

/// #1275: stopped from its menu, the relay ends with status 0 once its wait
/// is over, though the load still holds the loader's lock.
#[test]
fn a_relay_stuck_in_a_library_load_stops_once_its_wait_is_over() {
    if archive() {
        return;
    }
    let mut stuck = Stuck::new();
    let pid = stuck.relay.pid();
    stuck.relay.press_stop();
    stuck.wait_out("the relay to end", || !command_line(pid).ends_with(LISTEN));
    assert_eq!(stuck.relay.exited().0, 0);
    stuck.gave_up();
    support::pair::leave(stuck.monitor);
    stuck.relay.finish();
    stuck.hub.assert_clean();
}

/// #1275, REV-08: the upgrade restart replaces the stuck relay once its
/// wait is over. The new version's relay takes over the port and the home.
#[test]
fn a_relay_stuck_in_a_library_load_restarts_once_its_wait_is_over() {
    if archive() {
        return;
    }
    let mut stuck = Stuck::new();
    let pid = stuck.relay.pid();
    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    install_second_release(&stuck.relay.package);
    stuck.wait_out("the new version's relay to run", || {
        runs(pid, &format!("/{SECOND}/climon2-relay {LISTEN}"))
    });
    forker.stop();
    // The hub monitor's link ended as the relay restarted, and it dials
    // again once its backoff is over, on its clock.
    let waits = "test hook: redial wait kept at 0 ms on a clock standing still";
    wait_for("the hub monitor to wait to dial again", || {
        logged(&stuck.hub, "monitor").contains(waits).then_some(())
    });
    stuck.hub_clock.set(PAST_BACKOFF);
    stuck.relay.wait_for(" Linked with ");
    stuck.gave_up();
    // The new relay is stuck as the old one was. Its load fails, once its
    // hub monitor has gone and asks for no other, so that it stops at once.
    wait_for("the new relay to load the library", || {
        loading(pid).then_some(())
    });
    support::pair::leave(stuck.monitor);
    // The loader reads the pipe until it is closed, and what asks why the
    // load failed finds no pipe to wait for.
    let pipe = fs::File::options().write(true).open(&stuck.library);
    fs::remove_file(&stuck.library).unwrap();
    drop(pipe.unwrap());
    stuck.relay.press_stop();
    assert_eq!(stuck.relay.exited().0, 0);
    stuck.relay.finish();
    stuck.hub.assert_clean();
}
