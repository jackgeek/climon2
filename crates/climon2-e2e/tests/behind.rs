//! #2114, step 1: what becomes of keys typed into a session whose client
//! falls further behind its output than the session daemon keeps for it,
//! 16 MiB. A real session daemon and real client libraries, read by the
//! monitor library alone (as a web view's monitor is), by the terminal
//! monitor, by `c2 attach` and through a relay.
//!
//! Nothing here is a matter of speed. The client falls behind because the
//! test holds it: the monitor library is not stepped, and a process is
//! stopped. The daemon's turn clock stands still, and so does the client
//! library's, so no five seconds pass: only the 16 MiB bound can end the
//! connection. The key is typed once the daemon says that it has no
//! controller any more, and before the client has heard so.
//!
//! The tests named `..._arrives_or_is_said_to_be_dropped` FAIL until #2114
//! is decided and fixed: they state its acceptance criterion.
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
    Action, Choice, Clock, Consumer, Control, Drive, Inputs, Monitor, Presence, SessionAt, System,
    Verdict, load,
    toast::{Timings, Toast},
};
use climon2_test_term::{Terminal, give_up, hook_clock::StillClock};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};
use support::{
    Package,
    library::archive,
    pair::{RelayHome, hub_monitor_in, pair, rename},
    remote::{
        enter, finish, kept, local_monitor, ordinary_running, past_restoration, sessions_until,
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
         head -c \"$n\" /dev/zero | tr '\\0' x; printf '\\033[2J'; \
         : >\"$HOME/{title}.flooded\"; fi; \
         if [ -e \"$HOME/{title}.say\" ]; then \
         printf '\\033[3;1H%s\\033[K' \"$(cat \"$HOME/{title}.say\")\"; \
         rm \"$HOME/{title}.say\"; fi; \
         sleep 0.05; done; kill $!"
    )
}

/// Asks the [`flooding`] session `title` for `bytes` bytes.
fn asks(package: &Package, title: &str, bytes: usize) {
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.flood.new"));
    fs::write(&staged, bytes.to_string()).unwrap();
    fs::rename(staged, home.join(format!("{title}.flood"))).unwrap();
}

/// [`asks`], and waits until the session has written them all.
fn floods(package: &Package, title: &str, bytes: usize) {
    asks(package, title, bytes);
    let written = package.isolation.home().join(format!("{title}.flooded"));
    give_up::wait_for("the flood to be written", || written.exists().then_some(()));
    fs::remove_file(written).unwrap();
}

/// What the [`flooding`] session `title` has received.
fn got(package: &Package, title: &str) -> Vec<u8> {
    fs::read(package.isolation.home().join(format!("{title}.got"))).unwrap_or_default()
}

/// Waits until `package`'s daemon says its one session named by `id` runs
/// with no attachment and no controller.
fn dropped(package: &Package, id: &str) {
    let free = json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    give_up::wait_for("the daemon to drop its controller", || {
        let listed = package.list();
        let session = listed.iter().find(|session| session["session_id"] == id);
        session
            .is_some_and(|session| session["state"] == free)
            .then_some(())
    });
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

fn resume(pid: i32) {
    kill(Pid::from_raw(pid), Signal::SIGCONT).unwrap();
}

/// Whether `text` tells the user that keys were not sent.
fn tells(text: &str) -> bool {
    text.contains("not sent") || text.contains("dropped")
}

/// #2114's criterion for a key typed between `before` and `after`: it
/// arrived once, or the user was `told`.
fn judged(got: &[u8], (before, key, after): (&[u8], &[u8], &[u8]), told: bool) {
    let once = [before, key, after].concat();
    let without = [before, after].concat();
    assert!(
        got == once || (got == without && told),
        "the key {:?} did not arrive, and nothing said so: the session received {:?}",
        key.escape_ascii().to_string(),
        got.escape_ascii().to_string(),
    );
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
/// alone, and every error it showed for the selected session.
struct Stepped {
    monitor: Monitor,
    clock: Arc<Still>,
    said: Vec<String>,
}

impl Stepped {
    fn controlling(package: &Package) -> Self {
        let clock = Arc::new(Still(Mutex::new(System.now()), System.wall()));
        let root = package.isolation.climon2_home();
        let executables = ExecutableHome::new(&package.executable_home()).unwrap();
        let monitor = Monitor::start(Inputs {
            home: HomeLayout::at(&root).unwrap(),
            load: load::loader(executables),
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
            said: Vec::new(),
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
        self.monitor.act(action, self.clock.now(), &Viewing);
        self.hear();
    }

    fn types(&mut self, bytes: &[u8]) {
        self.act(Action::Drive(Drive::Input(bytes.to_vec())));
    }

    /// Notes the error shown for the selected session, if any.
    fn hear(&mut self) {
        let rows = self.monitor.rows();
        let error = self
            .monitor
            .session(&rows)
            .and_then(|session| session.error);
        self.said.extend(error.map(str::to_owned));
    }

    /// One round: a step and a painted frame, a second after the last, so
    /// a retry that waits comes due.
    fn round(&mut self) {
        *self.clock.0.lock().unwrap() += Duration::from_secs(1);
        self.monitor.step(&System, &Viewing);
        self.hear();
        self.monitor.frame(self.clock.now(), &Viewing);
        self.monitor.painted(&Viewing);
        self.hear();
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

    fn control(&self) -> String {
        let rows = self.monitor.rows();
        let session = self.monitor.session(&rows);
        session.map_or(String::new(), |session| session.control.to_owned())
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

/// The library monitor behind by 8 MiB of unread output still delivers a
/// key. Behind by more than 16 MiB, its connection is gone while it still
/// says `Controlling` and takes keys: the interrupt key typed then is
/// taken without a refusal. Read on, it reconnects under a new control
/// period and takes keys again.
#[test]
fn a_key_typed_as_the_monitor_library_falls_behind_arrives_or_is_said_to_be_dropped() {
    let package = Package::new();
    let id = kept(&package, &flooding("Alpha"));
    let mut watching = Stepped::controlling(&package);
    let before = watching.monitor.authority();

    floods(&package, "Alpha", WITHIN);
    watching.types(b"a");
    give_up::wait_for("the key typed within the bound", || {
        (got(&package, "Alpha") == b"a").then_some(())
    });

    floods(&package, "Alpha", PAST);
    dropped(&package, &id);
    assert_eq!(watching.control(), Control::Controlling.label());
    assert!(watching.taking(), "the monitor still takes keys");
    watching.types(INTERRUPT);
    assert_eq!(
        watching.said,
        <[String; 0]>::default(),
        "nothing refused it"
    );

    give_up::wait_for("the monitor to hear of the loss", || {
        watching.round();
        (watching.monitor.authority() != before).then_some(())
    });
    watching.until_taking("control again");
    watching.types(b"z");
    give_up::wait_for("the last key", || {
        watching.round();
        got(&package, "Alpha").ends_with(b"z").then_some(())
    });
    let told = watching.said.iter().any(|said| tells(said));
    let received = got(&package, "Alpha");
    watching.leave();
    finish(&package);
    judged(&received, (b"a", INTERRUPT, b"z"), told);
}

/// A key typed after the monitor library has heard that its connection was
/// lost, before the new control period first takes input: #1919 keeps keys
/// over a resize's restoration, within one control period, and this is
/// another period.
#[test]
fn a_key_typed_while_a_lost_session_is_restored_arrives_or_is_said_to_be_dropped() {
    let package = Package::new();
    let id = kept(&package, &flooding("Alpha"));
    let mut watching = Stepped::controlling(&package);
    let before = watching.monitor.authority();
    floods(&package, "Alpha", PAST);
    dropped(&package, &id);
    give_up::wait_for("a new control period", || {
        let held = watching.monitor.authority();
        if held.is_some() && held != before {
            return Some(());
        }
        *watching.clock.0.lock().unwrap() += Duration::from_secs(1);
        watching.monitor.step(&System, &Viewing);
        watching.hear();
        None
    });
    // No frame was painted since, so the period has taken no input yet.
    assert!(!watching.taking());
    assert!(watching.monitor.typing(&Viewing).is_none());
    watching.types(INTERRUPT);
    watching.until_taking("control again");
    watching.types(b"z");
    give_up::wait_for("the last key", || {
        watching.round();
        got(&package, "Alpha").ends_with(b"z").then_some(())
    });
    let told = watching.said.iter().any(|said| tells(said));
    let received = got(&package, "Alpha");
    watching.leave();
    finish(&package);
    judged(&received, (b"", INTERRUPT, b"z"), told);
}

/// Waits until `monitor` controls the session `title`, whose live output
/// then shows `text`: keys typed now reach it. Whether any screen seen
/// meanwhile told of keys not sent.
fn ready(package: &Package, monitor: &mut Terminal, title: &str, text: &str) -> bool {
    let mut told = false;
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.say.new"));
    fs::write(&staged, text).unwrap();
    fs::rename(staged, home.join(format!("{title}.say"))).unwrap();
    give_up::until(|gave_up| {
        let screen = monitor.screen();
        told |= tells(&screen);
        let top = screen.lines().next().unwrap_or_default();
        if top.contains("Controlling") && screen.contains(text) {
            return Some(());
        }
        assert!(!gave_up, "{title} never ready:\n{screen}");
        None
    });
    told
}

/// Types a key into the terminal monitor `monitor`, process `pid`, whose
/// session `title` with ID `id` on `package`'s machine is flooded while
/// the monitor is stopped, and judges what became of it.
fn types_behind(monitor: &mut Terminal, pid: i32, package: &Package, id: &str) {
    let title = "Alpha";
    ready(package, monitor, title, "one");
    monitor.send("a").unwrap();
    give_up::wait_for("the first key", || {
        (got(package, title) == b"a").then_some(())
    });
    stop(pid);
    floods(package, title, PAST);
    dropped(package, id);
    monitor.send(INTERRUPT).unwrap();
    resume(pid);
    let told = ready(package, monitor, title, "two");
    monitor.send("z").unwrap();
    give_up::until(|gave_up| {
        if got(package, title).ends_with(b"z") {
            return Some(());
        }
        assert!(
            !gave_up,
            "the last key never arrived:\n{}",
            monitor.screen()
        );
        None
    });
    judged(&got(package, title), (b"a", INTERRUPT, b"z"), told);
}

/// The terminal monitor loses the key too: it reads the key before or
/// after it hears of the loss, and both orders lose it.
#[test]
fn a_key_typed_as_the_terminal_monitor_falls_behind_arrives_or_is_said_to_be_dropped() {
    if archive() {
        return;
    }
    let package = Package::new();
    let id = kept(&package, &flooding("Alpha"));
    let mut monitor = local_monitor(&package);
    enter(&mut monitor, "Alpha");
    let pid = package.monitor_pids()[0];
    types_behind(&mut monitor, pid, &package, &id);
}

/// The same through a relay: the hub monitor is stopped, so the session's
/// output waits on the relay, whose client library falls behind the daemon
/// on the relay's machine. Both ends' link clocks stand still, so neither
/// the link nor the relay's own wait for a slow stream ends anything.
#[test]
fn a_key_typed_as_a_relayed_session_falls_behind_arrives_or_is_said_to_be_dropped() {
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
    let mut monitor = hub_monitor_in(&hub, Value::Object(Default::default()), &hook);
    enter(&mut monitor, "Alpha");
    let pid = hub.monitor_pids()[0];
    types_behind(&mut monitor, pid, &relay.package, &id);
}

/// `c2 attach` does not reconnect: it ends saying that it lost the
/// connection. The key typed before it heard so never reaches the session,
/// and the message says nothing of it.
#[test]
fn a_key_typed_as_c2_attach_falls_behind_ends_with_a_lost_connection() {
    let package = Package::new();
    let id = kept(&package, &flooding("Alpha"));
    let attach = |text: &str| {
        let mut command = package.command("c2");
        command.args(["attach", &id]);
        let mut terminal = Terminal::spawn(command, SIZE.rows, SIZE.cols).unwrap();
        past_restoration(&package, &mut terminal, "Alpha", text);
        terminal
    };
    let mut first = attach("one");
    first.send("a").unwrap();
    give_up::wait_for("the first key", || {
        (got(&package, "Alpha") == b"a").then_some(())
    });
    let pid = package.client_pid();
    stop(pid);
    floods(&package, "Alpha", PAST);
    dropped(&package, &id);
    first.send(INTERRUPT).unwrap();
    resume(pid);
    let status = first.wait_exit().unwrap();
    let screen = first.screen();
    assert_ne!(status, 0, "{screen}");
    // The message wraps wherever the flood left the cursor.
    let said: String = screen.split_whitespace().collect();
    assert!(said.contains("lostconnectiontosession"), "{screen}");
    assert!(
        !said.contains("notsent") && !said.contains("dropped"),
        "{screen}"
    );

    let mut second = attach("two");
    second.send("z").unwrap();
    give_up::wait_for("the last key", || {
        got(&package, "Alpha").ends_with(b"z").then_some(())
    });
    assert_eq!(got(&package, "Alpha").escape_ascii().to_string(), "az");
    support::detach(&mut second, &id);
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
}

/// An ordinary session that only the terminal monitor is attached to ends
/// as the monitor falls behind: the daemon counts its last client as lost.
#[test]
fn an_ordinary_session_ends_as_its_only_monitor_falls_behind() {
    if archive() {
        return;
    }
    let package = Package::new();
    ordinary_running(&package, &flooding("Alpha"), "STARTED");
    let mut monitor = local_monitor(&package);
    enter(&mut monitor, "Alpha");
    ready(&package, &mut monitor, "Alpha", "one");
    let pid = package.monitor_pids()[0];
    stop(pid);
    asks(&package, "Alpha", PAST);
    sessions_until(&package, <[String]>::is_empty);
    resume(pid);
    monitor.send("\x1dx").unwrap();
    assert_eq!(monitor.wait_exit().unwrap(), 0, "{}", monitor.screen());
}
