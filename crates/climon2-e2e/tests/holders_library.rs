//! Contract layer with real session daemons (#1314): the monitor library,
//! started in this process on a packaged release's climon2 home, for a
//! consumer with two views, each a holder with a session, a size and the
//! user's focus of its own. What a session daemon was told is read from its
//! session: the size it shows, the keys it received and whether anyone
//! controls it. The library's clocks stand still, so no limit of it passes
//! however slowly the machine runs the test: each step waits for its effect.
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
    Action, Canvas, Choice, Clock, Consumer, Control, Drive, Event, HolderId, Inputs, Monitor,
    Presence, Returning, Session, SessionAt, SessionState, System, Verdict, load,
    toast::{Timings, Toast},
};
use climon2_test_term::{Terminal, give_up::wait_for};
use climon2_vt::view::{Content, Screen, View};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::{Value, json};
use std::{
    fs,
    sync::Arc,
    time::{Instant, SystemTime},
};
use support::{
    Package, detach,
    remote::{finish, received_by, sessions_until, watched},
};

/// The sizes of the two views.
const SIZES: [TerminalSize; 2] = [
    TerminalSize { cols: 90, rows: 20 },
    TerminalSize {
        cols: 100,
        rows: 30,
    },
];

/// A clock that stands still.
struct Standing(Instant, SystemTime);

impl Clock for Standing {
    fn now(&self) -> Instant {
        self.0
    }

    fn wall(&self) -> SystemTime {
        self.1
    }
}

/// One view, whose user looks at its session: `focused` or not.
struct Showing {
    size: TerminalSize,
    focused: bool,
}

impl Consumer for Showing {
    fn presence(&self) -> Presence {
        Presence::Viewed
    }

    fn focused(&self) -> bool {
        self.focused
    }

    fn highlighted(&self, _: &[climon2_monitor::View]) -> Option<Option<SessionAt>> {
        None
    }

    fn size(&self) -> Option<TerminalSize> {
        Some(self.size)
    }

    fn fits(&self, _: &Toast) -> bool {
        true
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
    }
}

/// The consumer: its two views, by the holder each is.
struct Views {
    holders: [HolderId; 2],
    each: [Showing; 2],
}

impl Consumer for Views {
    fn view(&self, holder: HolderId) -> Option<&dyn Consumer> {
        let at = self.holders.iter().position(|each| *each == holder)?;
        Some(&self.each[at])
    }

    fn presence(&self) -> Presence {
        Presence::Viewed
    }

    fn focused(&self) -> bool {
        false
    }

    fn highlighted(&self, _: &[climon2_monitor::View]) -> Option<Option<SessionAt>> {
        None
    }

    fn size(&self) -> Option<TerminalSize> {
        None
    }

    fn fits(&self, _: &Toast) -> bool {
        true
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
    }
}

/// The monitor library with two holders, which retake a session their user
/// did not choose, and with the holder it starts with gone.
struct Watching {
    monitor: Monitor,
    clock: Arc<Standing>,
    views: Views,
}

impl Watching {
    fn on(package: &Package) -> Self {
        let clock = Arc::new(Standing(System.now(), System.wall()));
        let executables = ExecutableHome::new(&package.executable_home()).unwrap();
        let filter = Filter::parse("info").unwrap();
        let mut monitor = Monitor::start(Inputs {
            home: HomeLayout::at(&package.isolation.climon2_home()).unwrap(),
            load: load::loader(executables),
            config: MonitorConfig::parse(b"").unwrap(),
            own: None,
            filter: "info".to_owned(),
            dispatch: dispatch(CappedWriter::new(std::io::sink()), filter),
            link_clock: clock.clone(),
            look_clock: clock.clone(),
            schedule_clock: clock.clone(),
            shutdown_clock: clock.clone(),
            toasts: Timings::default(),
        })
        .unwrap();
        monitor.part(HolderId::SOLE);
        let holders = [(); 2].map(|()| monitor.join(Returning::Retake));
        let [first, second] = SIZES;
        let each = [(first, true), (second, false)];
        let each = each.map(|(size, focused)| Showing { size, focused });
        Self {
            monitor,
            clock,
            views: Views { holders, each },
        }
    }

    /// One round of the consumer: a step and a painted frame.
    fn round(&mut self) {
        self.monitor.step(&*self.clock, &self.views);
        self.monitor.frame(self.clock.now(), &self.views);
        self.monitor.painted(&self.views);
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        wait_for(what, || {
            self.round();
            done(self).then_some(())
        });
    }

    fn act(&mut self, view: usize, action: Action) -> Vec<Event> {
        let holder = self.views.holders[view];
        let now = self.clock.now();
        self.monitor.act_for(holder, action, now, &self.views)
    }

    /// The row of session `id`, once its client is connected.
    fn listed(&mut self, id: &str) -> SessionAt {
        wait_for("the session's row, connected", || {
            self.round();
            let mut rows = self.monitor.rows().into_iter();
            let row = rows.find(|row| row.id.id.to_string() == id)?;
            // Its program says so, which reaches the monitor only through
            // the session's client.
            (row.state == SessionState::Running).then_some(row.id)
        })
    }

    fn chooses(&mut self, view: usize, id: &SessionAt) {
        let choice = Action::Choose(Choice::Select(id.clone()));
        assert_eq!(self.act(view, choice), [Event::Selected]);
        self.shows(view, id);
    }

    /// Waits until `view` controls `id`, which shows its line for that
    /// view's size and takes input from it.
    fn shows(&mut self, view: usize, id: &SessionAt) {
        let TerminalSize { cols, rows } = SIZES[view];
        let sized = format!("SIZE {rows} {cols}");
        let holder = self.views.holders[view];
        self.until("control of the session at its view's size", |watching| {
            let taking = watching.monitor.taking_for(holder, &watching.views);
            taking.is_some_and(|taking| taking.target.0 == *id) && watching.says(holder, &sized)
        });
    }

    /// Whether the canvas of `holder`'s session shows `text`.
    fn says(&self, holder: HolderId, text: &str) -> bool {
        let rows = self.monitor.rows();
        let session = self.monitor.session_for(holder, &rows);
        session.is_some_and(|session| match session.canvas {
            Canvas::View(view) => screen(&view).contains(text),
            _ => false,
        })
    }

    /// What the top row of `view` says of control of its session.
    fn control(&self, view: usize) -> Option<String> {
        self.session(view, |session| session.control.to_owned())
    }

    /// What `look` makes of the session `view` shows.
    fn session<T>(&self, view: usize, look: impl FnOnce(Session<'_>) -> T) -> Option<T> {
        let rows = self.monitor.rows();
        let session = self.monitor.session_for(self.views.holders[view], &rows);
        session.map(look)
    }

    fn types(&mut self, view: usize, keys: &[u8]) {
        self.act(view, Action::Drive(Drive::Input(keys.to_vec())));
        self.round();
    }

    fn leave(mut self, package: &Package) {
        self.monitor.shut_down();
        wait_for("the monitor to leave", || {
            self.monitor.waited();
            let waiting = self.monitor.waiting(self.clock.now());
            waiting.is_none().then_some(())
        });
        assert_eq!(self.monitor.left(), Verdict::Clean);
        finish(package);
        sessions_until(package, <[String]>::is_empty);
        package.assert_clean();
    }
}

/// The text of `view`'s screen, a row to a line.
fn screen(view: &View<'_>) -> String {
    let (Screen::Normal { rows, .. } | Screen::Alternate { rows }) = view.screen();
    let mut text = String::new();
    for row in rows.iter() {
        text.extend(row.cells().filter_map(|cell| match cell.content {
            Content::Narrow(glyph) | Content::Wide(glyph) => Some(glyph.character),
            Content::Spacer => None,
        }));
        text.push('\n');
    }
    text
}

/// What the daemon of session `id` says of its attachments and control.
fn state(package: &Package, id: &str) -> Value {
    let sessions = package.list();
    let session = sessions.iter().find(|session| session["session_id"] == id);
    session.expect("the session is listed")["state"].clone()
}

fn free() -> Value {
    json!({"lifecycle": "detached", "attachments": 0, "controlled": false})
}

fn controlled() -> Value {
    json!({"lifecycle": "attached", "attachments": 1, "controlled": true})
}

/// Two views on two sessions: each session has its own view's size, and
/// receives the keys typed in that view alone. The second view choosing the
/// first one's session is refused, and changes nothing for either.
#[test]
fn two_holders_show_two_sessions_and_neither_takes_the_others() {
    let package = Package::new();
    let ids = ["Alpha", "Beta"].map(|title| watched(&package, title));
    let mut watching = Watching::on(&package);
    let [alpha, beta] = [&ids[0], &ids[1]].map(|id| watching.listed(id));
    watching.chooses(0, &alpha);
    watching.chooses(1, &beta);
    watching.shows(0, &alpha);
    watching.types(0, b"a");
    watching.types(1, b"b");
    received_by(&package, "Alpha", b"a");
    received_by(&package, "Beta", b"b");

    let [first, second] = watching.views.holders;
    let held = [first, second].map(|holder| watching.monitor.authority_for(holder));
    let refused = Event::Refused {
        holder: second,
        id: alpha.clone(),
    };
    for choice in [Choice::Select(alpha.clone()), Choice::Return(alpha.clone())] {
        let events = watching.act(1, Action::Choose(choice));
        assert_eq!(events, std::slice::from_ref(&refused));
    }
    // Keys that arrive after it show that nothing sent before them changed
    // the session.
    watching.types(0, b"A");
    watching.types(1, b"B");
    received_by(&package, "Alpha", b"aA");
    received_by(&package, "Beta", b"bB");
    watching.shows(0, &alpha);
    watching.shows(1, &beta);
    let after = [first, second].map(|holder| watching.monitor.authority_for(holder));
    assert_eq!(after, held, "each still controls its own as it did");
    for id in &ids {
        assert_eq!(state(&package, id), controlled());
    }
    watching.leave(&package);
}

/// ADR 0019, #1137: a view shows a session again. Nobody controlled it
/// since, so an automatic return takes it back. Another client controlled
/// it since and left, so an automatic return shows the placeholder and
/// leaves it free, and only an explicit choice takes control of it.
#[test]
fn an_automatic_return_takes_back_only_what_nobody_controlled_since() {
    let package = Package::new();
    let ids = ["Alpha", "Beta"].map(|title| watched(&package, title));
    let mut watching = Watching::on(&package);
    let [alpha, beta] = [&ids[0], &ids[1]].map(|id| watching.listed(id));
    let yielded = |watching: &mut Watching| {
        watching.chooses(0, &beta);
        watching.until("the session left to be free", |_| {
            state(&package, &ids[0]) == free()
        });
    };
    watching.chooses(0, &alpha);
    yielded(&mut watching);
    let back = || Action::Choose(Choice::Return(alpha.clone()));
    assert_eq!(watching.act(0, back()), []);
    watching.shows(0, &alpha);

    // At once, with the Yield of the session left not answered yet.
    let away = Action::Choose(Choice::Select(beta.clone()));
    assert_eq!(watching.act(0, away), [Event::Selected]);
    assert_eq!(watching.act(0, back()), []);
    watching.shows(0, &alpha);
    watching.types(0, b"k");
    received_by(&package, "Alpha", b"k");

    yielded(&mut watching);
    let mut command = package.command("c2");
    command.args(["attach", &ids[0]]);
    let mut other = Terminal::spawn(command, 24, 80).unwrap();
    other.wait_for_text("SIZE 24 80").unwrap();
    detach(&mut other, &ids[0]);
    // The monitor is promoted as that client leaves, and yields at once what
    // it does not show.
    watching.until("the session the other client left to be free", |_| {
        state(&package, &ids[0]) == free()
    });
    assert_eq!(watching.act(0, back()), []);
    assert_eq!(
        watching.control(0),
        Some(Control::Acquiring.label().to_owned())
    );
    watching.until("the session daemon's answer", |watching| {
        watching.control(0) == Some(Control::NotControlling.label().to_owned())
    });
    let rows = watching.monitor.rows();
    let holder = watching.views.holders[0];
    let session = watching.monitor.session_for(holder, &rows).unwrap();
    assert!(matches!(session.canvas, Canvas::Placeholder(_)));
    assert_eq!(session.error, None);
    assert_eq!(state(&package, &ids[0]), free());

    watching.chooses(0, &alpha);
    watching.leave(&package);
}

/// The process of session `id`'s daemon, from its metadata.
fn daemon_of(package: &Package, id: &str) -> Pid {
    let sessions = package.isolation.climon2_home().join("sessions");
    let metadata = fs::read(sessions.join(format!("{id}.pty"))).unwrap();
    let metadata: Value = serde_json::from_slice(&metadata).unwrap();
    Pid::from_raw(i32::try_from(metadata["daemon_pid"].as_i64().unwrap()).unwrap())
}

/// #1314 beside ADR 0019: a view leaves a session whose client has no room
/// for the Yield, because its daemon is stopped and answers nothing, and an
/// automatic return brings it back. The daemon still counts the monitor as
/// the controller and would decline a Retake, so the Yield goes first once
/// the daemon runs, and then the Retake: the view controls the session, and
/// a key typed then reaches it, after those that had room.
#[test]
fn an_automatic_return_with_no_room_for_the_yield_takes_the_session_back() {
    let package = Package::new();
    let ids = ["Alpha", "Beta"].map(|title| watched(&package, title));
    let mut watching = Watching::on(&package);
    let [alpha, beta] = [&ids[0], &ids[1]].map(|id| watching.listed(id));
    watching.chooses(0, &alpha);
    let daemon = daemon_of(&package, &ids[0]);
    kill(daemon, Signal::SIGSTOP).unwrap();
    wait_for("a key with no room", || {
        watching.types(0, b"k");
        let error = watching.session(0, |session| session.error.map(str::to_owned));
        error.flatten()?.contains("Input not sent").then_some(())
    });
    watching.chooses(0, &beta);
    let back = Action::Choose(Choice::Return(alpha.clone()));
    assert_eq!(watching.act(0, back), []);
    let acquiring = Some(Control::Acquiring.label().to_owned());
    assert_eq!(watching.control(0), acquiring);
    kill(daemon, Signal::SIGCONT).unwrap();

    watching.shows(0, &alpha);
    assert_eq!(state(&package, &ids[0]), controlled());
    watching.types(0, b"c");
    let path = package.isolation.home().join("Alpha.got");
    let got = wait_for("the key typed last", || {
        watching.round();
        fs::read(&path).ok().filter(|got| got.ends_with(b"c"))
    });
    let keys = got.strip_suffix(b"c").unwrap();
    assert!(!keys.is_empty() && keys.iter().all(|key| *key == b'k'));
    watching.leave(&package);
}
