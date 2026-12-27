//! #2114: keys typed into a session whose client fell further behind its
//! output than the session daemon keeps for it, 16 MiB, reach the session
//! once, and the client keeps the session. A real session daemon and real
//! client libraries, read by the monitor library alone (as a web view's
//! monitor is), by the terminal monitor, by `c2 attach` and through a relay.
//!
//! Nothing here is a matter of speed. The client falls behind because the
//! test holds it: the monitor library is not stepped, and a process is
//! stopped. The daemon's turn clock stands still, and so does the client
//! library's, so no five seconds pass. The monitor library loads the client
//! library into the test's own process, so a test of it runs alone in one
//! that holds that clock ([`alone`], #2461).
//!
//! A release archive has no test hooks: its daemon keeps real time, and
//! loses a client that reads nothing for five seconds (ADR 0027), which a
//! slow machine may take to print the flood (#2380). There a client is
//! never held: it reads all through the same flood, whether or not it falls
//! behind, and the rest of the scenario is the same.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_core::{
    config::MonitorConfig,
    diagnostics::{CappedWriter, Filter, dispatch},
    layout::{ExecutableHome, HomeLayout},
    protocol::TerminalSize,
};
use climon2_monitor::{
    Action, Choice, Clock, Consumer, Drive, Event, Inputs, Monitor, Presence, SessionAt,
    SessionState, System, Verdict,
    toast::{Timings, Toast},
    view::Screen,
};
use climon2_test_term::{Terminal, give_up, hook_clock::StillClock};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::Value;
use std::{
    fs,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};
use support::{
    Package,
    library::{self, alone, archive},
    pair::{RelayHome, hub_monitor_in, pair, rename},
    remote::{
        enter, finish, kept, kept_hooked, local_monitor, ordinary_running, past_restoration,
        received_by, sessions_until,
    },
};

/// The key a user types to stop a flood.
const INTERRUPT: &[u8] = b"\x03";

/// More than the daemon keeps for one connection, and well within it.
const PAST: usize = 17 << 20;
const WITHIN: usize = 8 << 20;

/// A session titled `title` that appends every byte it receives to
/// `$HOME/<title>.got`. It shows what `$HOME/<title>.say` holds, prints as
/// many bytes as `$HOME/<title>.flood` says and then creates
/// `$HOME/<title>.flooded`, and ends once `$HOME/finish` exists.
fn flooding(title: &str) -> String {
    format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/{title}.got\" & \
         printf 'STARTED'; \
         until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/{title}.flood\" ]; then \
         n=$(cat \"$HOME/{title}.flood\"); rm \"$HOME/{title}.flood\"; \
         head -c \"$n\" /dev/zero | tr '\\0' '\\r'; printf '\\033[2J'; \
         : >\"$HOME/{title}.flooded\"; fi; \
         if [ -e \"$HOME/{title}.say\" ]; then \
         printf '\\033[3;1H%s\\033[K' \"$(cat \"$HOME/{title}.say\")\"; \
         rm \"$HOME/{title}.say\"; fi; \
         sleep 0.05; done; kill $!"
    )
}

/// Has the [`flooding`] session `title` print `bytes` bytes, and waits
/// until it has written them all.
fn floods(package: &Package, title: &str, bytes: usize) {
    floods_while(package, title, bytes, || ());
}

/// [`floods`], calling `meanwhile` at each look.
fn floods_while(package: &Package, title: &str, bytes: usize, mut meanwhile: impl FnMut()) {
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.flood.new"));
    fs::write(&staged, bytes.to_string()).unwrap();
    fs::rename(staged, home.join(format!("{title}.flood"))).unwrap();
    let written = home.join(format!("{title}.flooded"));
    give_up::wait_for("the flood to be written", || {
        meanwhile();
        written.exists().then_some(())
    });
    fs::remove_file(written).unwrap();
}

/// Has the [`flooding`] session `title` show `text`.
fn says(package: &Package, title: &str, text: &str) {
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.say.new"));
    fs::write(&staged, text).unwrap();
    fs::rename(staged, home.join(format!("{title}.say"))).unwrap();
}

/// What the [`flooding`] session `title` has received.
fn got(package: &Package, title: &str) -> Vec<u8> {
    fs::read(package.isolation.home().join(format!("{title}.got"))).unwrap_or_default()
}

/// `package`'s daemon says the session `id` still has its controller.
fn held(package: &Package, id: &str) {
    let listed = package.list();
    let session = listed.iter().find(|session| session["session_id"] == id);
    let state = &session.expect("the session goes on")["state"];
    assert_eq!(state["controlled"], true, "{state}");
}

/// Stops process `pid`, and waits until it has.
fn stop(pid: i32) {
    kill(Pid::from_raw(pid), Signal::SIGSTOP).unwrap();
    give_up::wait_for("the client to stop", || {
        let output = std::process::Command::new("/bin/ps")
            .args(["-p", &pid.to_string(), "-o", "state="])
            .output()
            .unwrap();
        output.stdout.starts_with(b"T").then_some(())
    });
}

/// Holds the `c2 attach` process `pid` still until [`resume`]; a release
/// archive's client goes on.
fn hold(pid: i32) {
    if !archive() {
        stop(pid);
    }
}

fn resume(pid: i32) {
    kill(Pid::from_raw(pid), Signal::SIGCONT).unwrap();
}

const CONFIG: &str = "\
[monitor.limits.deadlines]
load_ms = 60000
start_ms = 60000
operation_ms = 60000
restoration_stall_ms = 60000
delivery_stall_ms = 60000
";

const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };

/// A consumer that views the selected session, as a web view does.
struct Viewing;

impl Consumer for Viewing {
    fn presence(&self) -> Presence {
        Presence::Viewed
    }

    fn focused(&self) -> bool {
        true
    }

    fn highlighted(&self, _: &[climon2_monitor::View]) -> Option<Option<SessionAt>> {
        None
    }

    fn size(&self) -> Option<TerminalSize> {
        Some(SIZE)
    }

    fn fits(&self, _: &Toast) -> bool {
        true
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
    }
}

/// A clock that stands still until the test moves it.
struct Still(Mutex<Instant>, SystemTime);

impl Clock for Still {
    fn now(&self) -> Instant {
        *self.0.lock().unwrap()
    }

    fn wall(&self) -> SystemTime {
        self.1
    }
}

/// The monitor library on a package's climon2 home, stepped by the test
/// alone, and what it told its consumer.
struct Stepped {
    monitor: Monitor,
    clock: Arc<Still>,
    events: Vec<Event>,
}

impl Stepped {
    fn controlling(package: &Package) -> Self {
        let clock = Arc::new(Still(Mutex::new(System.now()), System.wall()));
        let root = package.isolation.climon2_home();
        let executables = ExecutableHome::new(&package.executable_home()).unwrap();
        let monitor = Monitor::start(Inputs {
            home: HomeLayout::at(&root).unwrap(),
            load: library::loader(executables),
            config: MonitorConfig::parse(CONFIG.as_bytes()).unwrap(),
            own: None,
            filter: "info".to_owned(),
            dispatch: dispatch(
                CappedWriter::new(std::io::sink()),
                Filter::parse("info").unwrap(),
            ),
            link_clock: clock.clone(),
            look_clock: clock.clone(),
            schedule_clock: clock.clone(),
            shutdown_clock: clock.clone(),
            toasts: Timings::default(),
        })
        .unwrap();
        let mut stepped = Self {
            monitor,
            clock,
            events: Vec::new(),
        };
        let row = give_up::wait_for("the session's row", || {
            stepped.monitor.step(&System, &Viewing);
            stepped.monitor.rows().into_iter().next()
        });
        stepped.act(Action::Choose(Choice::Select(row.id)));
        stepped.until_taking("control of the session");
        stepped
    }

    fn act(&mut self, action: Action) {
        let events = self.monitor.act(action, self.clock.now(), &Viewing);
        self.events.extend(events);
    }

    fn types(&mut self, bytes: &[u8]) {
        self.act(Action::Drive(Drive::Input(bytes.to_vec())));
    }

    /// One round: a step and a painted frame, a second after the last, so
    /// a retry that waits comes due.
    fn round(&mut self) {
        *self.clock.0.lock().unwrap() += Duration::from_secs(1);
        self.reads();
    }

    /// A round in which no time passes.
    fn reads(&mut self) {
        self.events.extend(self.monitor.step(&System, &Viewing));
        self.monitor.frame(self.clock.now(), &Viewing);
        self.monitor.painted(&Viewing);
    }

    /// Has `package`'s session Alpha print `bytes` bytes. The monitor
    /// leaves them unread; a release archive's reads them all, so nothing
    /// is left that its daemon could lose it for.
    fn flooded(&mut self, package: &Package, bytes: usize) {
        if !archive() {
            return floods(package, "Alpha", bytes);
        }
        floods_while(package, "Alpha", bytes, || self.reads());
        let last = format!("after {bytes}");
        says(package, "Alpha", &last);
        give_up::wait_for("the flood to be read", || {
            self.reads();
            self.shows(&last).then_some(())
        });
    }

    fn taking(&self) -> bool {
        self.monitor.taking(&Viewing).is_some()
    }

    fn until_taking(&mut self, what: &str) {
        give_up::wait_for(what, || {
            self.round();
            self.taking().then_some(())
        });
    }

    /// Whether the selected session's canvas shows `text`.
    fn shows(&self, text: &str) -> bool {
        let rows = self.monitor.rows();
        let session = self.monitor.session(&rows);
        session.is_some_and(|session| {
            session.canvas.painted().is_some_and(|view| {
                let (Screen::Normal { rows, .. } | Screen::Alternate { rows }) = view.screen();
                rows.iter().any(|row| row.text().contains(text))
            })
        })
    }

    fn leave(mut self) {
        self.monitor.shut_down();
        give_up::wait_for("the monitor to leave", || {
            self.monitor.waited();
            let now = self.clock.now();
            self.monitor.waiting(now).is_none().then_some(())
        });
        assert_eq!(self.monitor.left(), Verdict::Clean);
    }
}

/// The library monitor behind by 8 MiB of unread output delivers a key.
/// Behind by more than 16 MiB it keeps its control period: the interrupt
/// key typed then arrives once, the screen is restored under a new
/// restoration, and it was told of no input that may be lost.
#[test]
fn a_key_typed_as_the_monitor_library_falls_behind_arrives_once() {
    if !alone("a_key_typed_as_the_monitor_library_falls_behind_arrives_once") {
        return;
    }
    let package = Package::new();
    let id = kept(&package, &flooding("Alpha"));
    let mut watching = Stepped::controlling(&package);
    let before = watching.monitor.authority().unwrap();

    watching.flooded(&package, WITHIN);
    watching.types(b"a");
    received_by(&package, "Alpha", b"a");

    watching.flooded(&package, PAST);
    held(&package, &id);
    watching.types(INTERRUPT);
    // The daemon takes it though a held client has read nothing yet.
    received_by(&package, "Alpha", &[b"a", INTERRUPT].concat());
    if !archive() {
        give_up::wait_for("the session to be restored again", || {
            watching.round();
            let now = watching.monitor.authority();
            let kept = now.is_some_and(|now| {
                (now.generation, now.period) == (before.generation, before.period)
            });
            assert!(kept, "control was lost, not restored: {before:?}, {now:?}");
            (now != Some(before)).then_some(())
        });
    }
    // Typed until that restoration takes input.
    watching.types(b"y");
    watching.until_taking("the new restoration to take input");
    watching.types(b"z");
    give_up::wait_for("the last key", || {
        watching.round();
        got(&package, "Alpha").ends_with(b"z").then_some(())
    });
    received_by(&package, "Alpha", &[b"a", INTERRUPT, b"yz"].concat());
    let after = watching.monitor.authority().unwrap();
    assert_eq!(
        (after.generation, after.period),
        (before.generation, before.period),
        "the same connection and control period"
    );
    let told = |event: &Event| matches!(event, Event::Unconfirmed(_));
    assert!(!watching.events.iter().any(told));
    held(&package, &id);
    watching.leave();
    finish(&package);
}

/// #2136: the command ends with exit 3 while the monitor library has yet to
/// read 15 MiB of its output. It then reads on for longer than the second a
/// daemon waits for a client that reads nothing, and learns how the command
/// ended and what the screen last showed. The daemon's timers clock stands
/// still but where the test moves it, each time to a millisecond before a
/// second since the reading before.
#[test]
fn a_monitor_library_behind_as_its_session_ends_learns_how_it_ended() {
    if archive() || !alone("a_monitor_library_behind_as_its_session_ends_learns_how_it_ended") {
        return;
    }
    let package = Package::new();
    let timers = StillClock::stopped(package.isolation.home().join("timers-clock"));
    let script = "printf 'STARTED'; until [ -e \"$HOME/end\" ]; do sleep 0.05; done; \
         for part in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do \
         head -c 1048576 /dev/zero | tr '\\0' '\\r'; \
         printf '\\033]2;part-%s.\\007' \"$part\"; done; \
         printf '\\033[2J\\033[HTHE LAST SCREEN'; exit 3";
    let hooks = [("CLIMON2_DAEMON_TIMERS_CLOCK", timers.file())];
    kept_hooked(&package, &[], script, &hooks);
    let mut watching = Stepped::controlling(&package);
    fs::write(package.isolation.home().join("end"), b"").unwrap();
    flushing_at(&package, &timers, 0);
    for second in 1..=4 {
        flushing_at(&package, &timers, second * 999);
        // Three more MiB, more than the client and its socket hold: the
        // daemon wrote some of it at this reading of its clock.
        let part = format!("part-{}.", second * 3);
        give_up::wait_for(&part, || {
            watching.round();
            let rows = watching.monitor.rows();
            rows[0].label.contains(&part).then_some(())
        });
    }
    give_up::wait_for("the command's result", || {
        watching.round();
        let rows = watching.monitor.rows();
        (rows[0].state == SessionState::FailedExit).then_some(())
    });
    assert_eq!(watching.monitor.rows()[0].status, "Failed (exit 3)");
    give_up::wait_for("the last screen", || {
        watching.round();
        watching.shows("THE LAST SCREEN").then_some(())
    });
    watching.leave();
}

/// Sets the timers clock of `package`'s only daemon to `millis`, and waits
/// until its ended session was still flushing then.
fn flushing_at(package: &Package, timers: &StillClock, millis: u64) {
    timers.set(millis);
    let line = format!("test hook: final flush kept at {millis} ms on a clock standing still");
    give_up::wait_for(&line, || {
        let logged = |path: &std::path::PathBuf| {
            path.file_name().unwrap() == "daemon.log"
                && fs::read_to_string(path).unwrap_or_default().contains(&line)
        };
        package.logs().iter().any(logged).then_some(())
    });
}

/// Probe only: prints each package's logs when the test panics.
struct LogsOnPanic<'a>([(&'a str, &'a Package); 2]);

impl Drop for LogsOnPanic<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        for (name, package) in self.0 {
            for path in package.logs() {
                let text = fs::read_to_string(&path).unwrap_or_default();
                eprintln!("=== {name} {}\n{text}", path.display());
            }
        }
    }
}

/// Waits until `monitor` controls the session `title`, whose live output
/// then shows `text`.
fn ready(package: &Package, monitor: &mut Terminal, title: &str, text: &str) {
    says(package, title, text);
    give_up::until(|gave_up| {
        let screen = monitor.screen();
        let top = screen.lines().next().unwrap_or_default();
        if top.contains("Controlling") && screen.contains(text) {
            return Some(());
        }
        assert!(!gave_up, "{title} never ready:\n{screen}");
        None
    });
}

/// Types the interrupt key into the terminal monitor `monitor`, process
/// `pid`, whose session `id` on `package`'s machine, titled Alpha, is
/// flooded while the monitor is stopped: it and the keys around it arrive
/// once, and the monitor then quits cleanly.
fn types_behind(mut monitor: Terminal, pid: i32, package: &Package, id: &str) {
    let title = "Alpha";
    ready(package, &mut monitor, title, "one");
    monitor.send("a").unwrap();
    received_by(package, title, b"a");
    stop(pid);
    floods(package, title, PAST);
    held(package, id);
    monitor.send(INTERRUPT).unwrap();
    resume(pid);
    ready(package, &mut monitor, title, "two");
    monitor.send("z").unwrap();
    received_by(package, title, &[b"a", INTERRUPT, b"z"].concat());
    held(package, id);
    monitor.send("\x1dx").unwrap();
    assert_eq!(monitor.wait_exit().unwrap(), 0, "{}", monitor.screen());
}

#[test]
fn a_key_typed_as_the_terminal_monitor_falls_behind_arrives_once() {
    if archive() {
        return;
    }
    let package = Package::new();
    let id = kept(&package, &flooding("Alpha"));
    let mut monitor = local_monitor(&package);
    enter(&mut monitor, "Alpha");
    let pid = package.monitor_pids()[0];
    types_behind(monitor, pid, &package, &id);
    finish(&package);
}

/// The same through a relay: the hub monitor is stopped, so the session's
/// output waits on the relay, whose client library falls behind the daemon
/// on the relay's machine. Both ends' link clocks stand still, so neither
/// the link nor the relay's own wait for a slow stream ends anything.
#[test]
fn a_key_typed_as_a_relayed_session_falls_behind_arrives_once() {
    if archive() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let clocks =
        ["relay-clock", "hub-clock"].map(|name| StillClock::stopped(folder.path().join(name)));
    let [relay_clock, hub_clock] = clocks
        .each_ref()
        .map(|clock| clock.file().to_str().unwrap());
    let hub = Package::new();
    let mut relay = RelayHome::start_with(&[("CLIMON2_RELAY_CLOCK", relay_clock)]);
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let id = kept(&relay.package, &flooding("Alpha"));
    let hook = [("CLIMON2_MONITOR_LINK_CLOCK", hub_clock)];
    let _logs = LogsOnPanic([("hub", &hub), ("relay", &relay.package)]);
    let mut monitor = hub_monitor_in(&hub, Value::Object(Default::default()), &hook);
    enter(&mut monitor, "Alpha");
    let pid = hub.monitor_pids()[0];
    types_behind(monitor, pid, &relay.package, &id);
}

/// `c2 attach` keeps its session too: it draws the session again and goes
/// on, and the key typed meanwhile arrives once.
#[test]
fn a_key_typed_as_c2_attach_falls_behind_arrives_once() {
    let package = Package::new();
    let id = kept(&package, &flooding("Alpha"));
    let mut command = package.command("c2");
    command.args(["attach", &id]);
    let mut attached = Terminal::spawn(command, SIZE.rows, SIZE.cols).unwrap();
    past_restoration(&package, &mut attached, "Alpha", "one");
    attached.send("a").unwrap();
    received_by(&package, "Alpha", b"a");
    let pid = package.client_pid();
    hold(pid);
    floods(&package, "Alpha", PAST);
    held(&package, &id);
    attached.send(INTERRUPT).unwrap();
    resume(pid);
    past_restoration(&package, &mut attached, "Alpha", "two");
    attached.send("z").unwrap();
    received_by(&package, "Alpha", &[b"a", INTERRUPT, b"z"].concat());
    support::detach(&mut attached, &id);
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
}

/// #2213: `c2 attach` detaches while it is behind: no key typed after the
/// detach reaches the command, and the session goes on.
#[test]
fn c2_attach_detaches_as_it_falls_behind() {
    let package = Package::new();
    let id = kept(&package, &flooding("Alpha"));
    let mut command = package.command("c2");
    command.args(["attach", &id]);
    let mut attached = Terminal::spawn(command, SIZE.rows, SIZE.cols).unwrap();
    past_restoration(&package, &mut attached, "Alpha", "one");
    let pid = package.client_pid();
    hold(pid);
    floods(&package, "Alpha", PAST);
    held(&package, &id);
    attached.send(b"\x1ddafter").unwrap();
    resume(pid);
    assert_eq!(attached.wait_exit().unwrap(), 0, "{}", attached.screen());
    attached
        .wait_for_bytes(format!("climon2: detached from session {id}").as_bytes())
        .unwrap();
    assert_eq!(package.list()[0]["session_id"], *id, "the session goes on");
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    assert_eq!(got(&package, "Alpha"), b"");
}

/// An ordinary session that only the terminal monitor is attached to goes
/// on as the monitor falls behind: its client is not lost.
#[test]
fn an_ordinary_session_goes_on_as_its_only_monitor_falls_behind() {
    if archive() {
        return;
    }
    let package = Package::new();
    let id = ordinary_running(&package, "Alpha", &flooding("Alpha"), "STARTED");
    let mut monitor = local_monitor(&package);
    enter(&mut monitor, "Alpha");
    ready(&package, &mut monitor, "Alpha", "one");
    let pid = package.monitor_pids()[0];
    stop(pid);
    floods(&package, "Alpha", PAST);
    held(&package, &id);
    monitor.send(INTERRUPT).unwrap();
    resume(pid);
    ready(&package, &mut monitor, "Alpha", "two");
    received_by(&package, "Alpha", INTERRUPT);
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    monitor.send("\x1dx").unwrap();
    assert_eq!(monitor.wait_exit().unwrap(), 0, "{}", monitor.screen());
}

/// A terminal monitor asked to quit while its session's client is behind
/// leaves the session, and quits with status 0.
#[test]
fn the_terminal_monitor_quits_cleanly_while_its_session_is_behind() {
    if archive() {
        return;
    }
    let package = Package::new();
    let id = kept(&package, &flooding("Alpha"));
    let mut monitor = local_monitor(&package);
    enter(&mut monitor, "Alpha");
    ready(&package, &mut monitor, "Alpha", "one");
    let pid = package.monitor_pids()[0];
    stop(pid);
    floods(&package, "Alpha", PAST);
    held(&package, &id);
    monitor.send("\x1dx").unwrap();
    resume(pid);
    assert_eq!(monitor.wait_exit().unwrap(), 0, "{}", monitor.screen());
    finish(&package);
}
