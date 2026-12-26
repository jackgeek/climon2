//! Contract layer with real session daemons (#1314, #1315): the monitor
//! library, started in this process on a packaged release's climon2 home,
//! for a consumer with three views, each a holder with a session, a size and
//! the user's focus of its own. What a session daemon was told is read from its
//! session: the size it shows, the keys it received and whether anyone
//! controls it. The library's clocks stand still unless a test moves them, and
//! so does the clock of the client library it loads into this process, for
//! which each test runs [`alone`] (#2461). So no limit of either passes however
//! slowly the machine runs the test: each step waits for its effect.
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
    Action, Canvas, Choice, Clock, Consumer, Control, Drive, Event, HolderId, Inputs, Look,
    Monitor, Presence, Returning, Session, SessionAt, SessionState, System, TakeControlScreen,
    Verdict,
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
    fs, io,
    mem::ManuallyDrop,
    net::Shutdown,
    os::{fd::FromRawFd, unix::net::UnixStream},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};
use support::{
    Package, detach,
    library::{self, alone},
    remote::{finish, kept, received_by, sessions_until, watched},
};

/// The sizes of the three views.
const SIZES: [TerminalSize; 3] = [
    TerminalSize { cols: 90, rows: 20 },
    TerminalSize {
        cols: 100,
        rows: 30,
    },
    TerminalSize { cols: 40, rows: 12 },
];

/// Past the longest wait before a lost client is started again, whose
/// default cap is 8 seconds.
const PAST_BACKOFF: Duration = Duration::from_secs(30);

/// A clock that stands still, at so long after it was made.
struct Standing(Instant, SystemTime, Mutex<Duration>);

impl Standing {
    fn moved(&self) -> Duration {
        *self.2.lock().unwrap()
    }
}

impl Clock for Standing {
    fn now(&self) -> Instant {
        self.0 + self.moved()
    }

    fn wall(&self) -> SystemTime {
        self.1 + self.moved()
    }
}

/// What the monitor recorded, which the test reads as it goes.
#[derive(Clone, Default)]
struct Recorded(Arc<Mutex<Vec<u8>>>);

impl Recorded {
    fn says(&self, text: &str) -> bool {
        String::from_utf8_lossy(&self.0.lock().unwrap()).contains(text)
    }
}

impl io::Write for Recorded {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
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

/// The consumer: its three views, by the holder each is.
struct Views {
    holders: [HolderId; 3],
    each: [Showing; 3],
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

/// The monitor library with three holders, which retake a session their user
/// did not choose, and with the holder it starts with gone.
struct Watching {
    monitor: Monitor,
    clock: Arc<Standing>,
    recorded: Recorded,
    views: Views,
}

impl Watching {
    fn on(package: &Package) -> Self {
        let clock = Arc::new(Standing(System.now(), System.wall(), Mutex::default()));
        let executables = ExecutableHome::new(&package.executable_home()).unwrap();
        let filter = Filter::parse("info").unwrap();
        let recorded = Recorded::default();
        let mut monitor = Monitor::start(Inputs {
            home: HomeLayout::at(&package.isolation.climon2_home()).unwrap(),
            load: library::loader(executables),
            config: MonitorConfig::parse(b"").unwrap(),
            own: None,
            filter: "info".to_owned(),
            dispatch: dispatch(CappedWriter::new(recorded.clone()), filter),
            link_clock: clock.clone(),
            look_clock: clock.clone(),
            schedule_clock: clock.clone(),
            shutdown_clock: clock.clone(),
            toasts: Timings::default(),
        })
        .unwrap();
        monitor.part(HolderId::SOLE);
        let holders = [(); 3].map(|()| monitor.join(Returning::Retake));
        let [first, second, third] = SIZES;
        let each = [(first, true), (second, false), (third, false)];
        let each = each.map(|(size, focused)| Showing { size, focused });
        Self {
            monitor,
            clock,
            recorded,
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
/// receives the keys typed in that view alone. A view that comes back to
/// the first one's session by itself takes nothing from the view that
/// shows it (#1369; resolution #239, item 6): it shows the take control
/// screen for it, and gives up the session it showed. The first view's
/// session is its own as before, in the control period it had.
#[test]
fn two_holders_show_two_sessions_and_a_return_takes_neither() {
    if !alone("two_holders_show_two_sessions_and_a_return_takes_neither") {
        return;
    }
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
    for id in &ids {
        assert_eq!(state(&package, id), controlled());
    }

    let [first, second, _] = watching.views.holders;
    let held = watching.monitor.authority_for(first);
    let events = watching.act(1, Action::Choose(Choice::Return(alpha.clone())));
    assert_eq!(events, []);
    assert_eq!(watching.monitor.authority_for(second), None);
    // Nobody took it from this view, so it says only that it is not
    // controlled here.
    assert_eq!(
        placeholder(&watching, 1),
        Some(TakeControlScreen::NotControlled)
    );
    wait_for("Beta to be given up", || {
        watching.round();
        (state(&package, &ids[1]) == free()).then_some(())
    });
    // Keys that arrive after it show that nothing sent before them changed
    // the session.
    watching.types(1, b"LOST");
    watching.types(0, b"A");
    received_by(&package, "Alpha", b"aA");
    received_by(&package, "Beta", b"b");
    watching.shows(0, &alpha);
    assert_eq!(watching.monitor.authority_for(first), held);
    assert_eq!(state(&package, &ids[0]), controlled());
    watching.leave(&package);
}

/// What the placeholder says that `view` shows for its session, when it
/// shows one.
fn placeholder(watching: &Watching, view: usize) -> Option<TakeControlScreen> {
    let says = watching.session(view, |session| match session.canvas {
        Canvas::TakeControlScreen(says) => Some(says),
        _ => None,
    });
    says.flatten()
}

/// #1369 (resolution #239, item 7; ADR 0019): a session goes back to the
/// view that held it before and still has it selected, when the view that
/// took it chooses another session and when that view is gone. It is that
/// view's at once, at that view's size, in the control period the monitor
/// already had: the session's daemon is asked for no new one, and the
/// session is never without a controller. With no such view the session is
/// given up.
#[test]
fn a_session_goes_back_to_the_view_that_held_it_before_in_the_same_control_period() {
    if !alone("a_session_goes_back_to_the_view_that_held_it_before_in_the_same_control_period") {
        return;
    }
    let package = Package::new();
    let ids = ["Alpha", "Beta"].map(|title| watched(&package, title));
    let mut watching = Watching::on(&package);
    let [alpha, beta] = [&ids[0], &ids[1]].map(|id| watching.listed(id));
    watching.chooses(0, &alpha);
    let [first, second, third] = watching.views.holders;
    let before = watching.monitor.authority_for(first).unwrap();
    let period = |watching: &Watching, holder| {
        let held = watching.monitor.authority_for(holder).unwrap();
        (held.generation, held.period)
    };

    // The view that took it chooses another session.
    watching.chooses(1, &alpha);
    watching.chooses(1, &beta);
    watching.shows(0, &alpha);
    assert_eq!(period(&watching, first), (before.generation, before.period));
    watching.types(0, b"a");
    received_by(&package, "Alpha", b"a");

    // Two views took it in turn, and both are gone: it goes back to the
    // one that held it last, and then to the first.
    watching.chooses(1, &alpha);
    watching.chooses(2, &alpha);
    watching.until("Beta to be given up", |_| {
        state(&package, &ids[1]) == free()
    });
    watching.monitor.part(third);
    watching.act(1, Action::Drive(Drive::Resize));
    watching.shows(1, &alpha);
    assert_eq!(
        period(&watching, second),
        (before.generation, before.period)
    );
    watching.types(1, b"b");
    received_by(&package, "Alpha", b"ab");
    watching.monitor.part(second);
    watching.act(0, Action::Drive(Drive::Resize));
    watching.shows(0, &alpha);
    assert_eq!(period(&watching, first), (before.generation, before.period));
    watching.types(0, b"c");
    received_by(&package, "Alpha", b"abc");
    assert_eq!(state(&package, &ids[0]), controlled());

    // No view has it selected: it is given up.
    watching.chooses(0, &beta);
    watching.until("Alpha to be given up", |_| {
        state(&package, &ids[0]) == free()
    });
    watching.leave(&package);
}

/// #1368 (resolution #239, items 3, 4 and 8): a view's user chooses the
/// session that another view of the same consumer shows. It is that view's
/// at once, at that view's size, in the control period the monitor already
/// had: the session's daemon is asked for no new one. The view that lost it
/// shows the placeholder that says it is viewed elsewhere, and what is typed
/// there reaches no session. The session that the choosing view showed
/// before is given up. Taking it back with Take control is the same, once.
#[test]
fn a_choice_takes_a_session_from_another_holder_in_the_same_control_period() {
    if !alone("a_choice_takes_a_session_from_another_holder_in_the_same_control_period") {
        return;
    }
    let package = Package::new();
    let ids = ["Alpha", "Beta"].map(|title| watched(&package, title));
    let mut watching = Watching::on(&package);
    let [alpha, beta] = [&ids[0], &ids[1]].map(|id| watching.listed(id));
    watching.chooses(0, &alpha);
    watching.chooses(1, &beta);
    watching.shows(0, &alpha);
    watching.types(0, b"a");
    received_by(&package, "Alpha", b"a");
    let [first, second, _] = watching.views.holders;
    let before = watching.monitor.authority_for(first).unwrap();

    watching.chooses(1, &alpha);
    let after = watching.monitor.authority_for(second).unwrap();
    assert_eq!(
        (after.generation, after.period),
        (before.generation, before.period)
    );
    assert_eq!(watching.monitor.authority_for(first), None);
    let lost = |watching: &Watching, view: usize| {
        watching.session(view, |session| match session.canvas {
            Canvas::TakeControlScreen(says) => Some(says),
            _ => None,
        })
    };
    assert_eq!(lost(&watching, 0), Some(Some(TakeControlScreen::TakenOver)));
    assert_eq!(lost(&watching, 1), Some(None));
    watching.types(0, b"LOST");
    watching.types(1, b"b");
    received_by(&package, "Alpha", b"ab");
    assert_eq!(state(&package, &ids[0]), controlled());
    wait_for("Beta to be given up", || {
        watching.round();
        (state(&package, &ids[1]) == free()).then_some(())
    });

    // Take control in the view that lost it: the same, the other way, and a
    // second press is of a view that shows the session, so it is nothing.
    for _ in 0..2 {
        watching.act(0, Action::Drive(Drive::TakeControl));
        watching.shows(0, &alpha);
    }
    let back = watching.monitor.authority_for(first).unwrap();
    assert_eq!(
        (back.generation, back.period),
        (before.generation, before.period)
    );
    assert_eq!(lost(&watching, 1), Some(Some(TakeControlScreen::TakenOver)));
    watching.types(1, b"LOST");
    watching.types(0, b"c");
    received_by(&package, "Alpha", b"abc");
    watching.leave(&package);
}

/// ADR 0019, #1137: a view shows a session again. Nobody controlled it
/// since, so an automatic return takes it back. Another client controlled
/// it since and left, so an automatic return shows the take control screen and
/// leaves it free, and only an explicit choice takes control of it.
#[test]
fn an_automatic_return_takes_back_only_what_nobody_controlled_since() {
    if !alone("an_automatic_return_takes_back_only_what_nobody_controlled_since") {
        return;
    }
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
    assert!(matches!(session.canvas, Canvas::TakeControlScreen(_)));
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
    if !alone("an_automatic_return_with_no_room_for_the_yield_takes_the_session_back") {
        return;
    }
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

/// A kept session that printed 100 rows, then shows its size as a
/// [`watched`] one does and keeps every size it was given in `Alpha.sizes`
/// and what it was typed in `Alpha.got`, until it is told to finish.
fn printing(package: &Package) -> String {
    let script = r#"
        printf '\033]7501;state=working\033\\'
        stty raw -echo
        i=0; while [ $i -lt 100 ]; do i=$((i+1)); printf 'row%s\r\n' $i; done
        cat </dev/tty >"$HOME/Alpha.got" &
        p=; until [ -e "$HOME/finish" ]; do
            s=$(stty size)
            if [ "$s" != "$p" ]; then
                printf '%s\n' "$s" >>"$HOME/Alpha.sizes"
                printf '\033[2;1HSIZE %s\033[K' "$s"; p=$s
            fi
            sleep 0.05
        done
        kill $!"#;
    kept(package, script)
}

/// Every size the [`printing`] session was given.
fn sizes(package: &Package) -> String {
    fs::read_to_string(package.isolation.home().join("Alpha.sizes")).unwrap()
}

/// Cuts this process's connection to the daemon of session `id`, which both
/// ends hear of at once.
fn cut(package: &Package, id: &str) {
    let sessions = package.isolation.climon2_home().join("sessions");
    let metadata = fs::read(sessions.join(format!("{id}.pty"))).unwrap();
    let metadata: Value = serde_json::from_slice(&metadata).unwrap();
    let socket = Path::new(metadata["socket_path"].as_str().unwrap());
    let mut cut = 0;
    for fd in 3..4096 {
        // SAFETY: the stream never closes the descriptor, which stays its
        // owner's, and one that is no connected socket has no peer.
        let stream = ManuallyDrop::new(unsafe { UnixStream::from_raw_fd(fd) });
        let peer = stream.peer_addr();
        if peer.is_ok_and(|peer| peer.as_pathname() == Some(socket)) {
            stream.shutdown(Shutdown::Both).unwrap();
            cut += 1;
        }
    }
    assert_eq!(cut, 1, "connections to {socket:?}");
}

/// What a view that reads a session paints: how far back, and the row at
/// its top.
fn reads(watching: &Watching, view: usize) -> Option<(usize, String)> {
    watching.session(view, |session| {
        let view = session.canvas.painted()?;
        let Screen::Normal { rows, history } = view.screen() else {
            return None;
        };
        let back = view.scrolled();
        let row = match back {
            0 => rows.get(0),
            back => history.rows.get(history.rows.len().checked_sub(back)?),
        };
        Some((back, row?.text()))
    })?
}

/// Three views of different sizes scroll the session they read to places of
/// their own, and ask everything of it a user can. Each stays at its place.
fn read_apart(watching: &mut Watching) {
    let back = [3, 10, 25];
    for (view, rows) in back.into_iter().enumerate() {
        watching.act(view, Action::Look(Look::Scroll(rows)));
        watching.act(view, Action::Drive(Drive::Resize));
        watching.act(view, Action::Drive(Drive::TakeControl));
        watching.types(view, b"lost");
    }
    let read = [0, 1, 2].map(|view| reads(watching, view).expect("history"));
    assert_eq!([3, 10, 25], [read[0].0, read[1].0, read[2].0]);
    let printed = |text: &str| text.strip_prefix("row").unwrap().parse::<usize>();
    let [first, second, third] = read.map(|(_, text)| printed(&text).unwrap());
    assert_eq!((first - second, second - third), (7, 15));
}

/// #1315: a session loses its connection and later finishes, with three
/// views of different sizes on it. Each reads its history at a place of its
/// own. The session daemon sees no controller and no attachment meanwhile,
/// the session keeps the one size its holder gave it, and only the holder
/// has it back once it is connected again.
#[test]
fn three_views_read_a_lost_and_then_finished_session_and_ask_nothing_of_it() {
    if !alone("three_views_read_a_lost_and_then_finished_session_and_ask_nothing_of_it") {
        return;
    }
    let package = Package::new();
    let id = printing(&package);
    let mut watching = Watching::on(&package);
    let alpha = watching.listed(&id);
    watching.chooses(0, &alpha);
    let given = sizes(&package);
    assert!(given.ends_with("20 90\n"), "{given:?}");

    cut(&package, &id);
    let retained = |watching: &Watching| {
        watching.session(0, |at| matches!(at.canvas, Canvas::Retained(..))) == Some(true)
    };
    watching.until("the lost session's history", retained);
    for view in [1, 2] {
        let choice = Action::Choose(Choice::Select(alpha.clone()));
        assert_eq!(watching.act(view, choice), [Event::Selected]);
        assert_eq!(reads(&watching, view).map(|(back, _)| back), Some(0));
    }
    read_apart(&mut watching);
    watching.until("the session to be free", |_| state(&package, &id) == free());
    // The history shows before the lost client's cleanup is confirmed, and
    // only then is its retry scheduled, by the clock as it stands.
    watching.until("the retry to be scheduled", |watching| {
        watching.recorded.says("client retry scheduled")
    });

    *watching.clock.2.lock().unwrap() += PAST_BACKOFF;
    watching.shows(0, &alpha);
    for view in [1, 2] {
        assert_eq!(reads(&watching, view), None);
        let not = Control::NotControlling.label().to_owned();
        assert_eq!(watching.control(view), Some(not));
        watching.act(view, Action::Drive(Drive::Resize));
        watching.types(view, b"lost");
    }
    // A key that arrives after them shows that nothing sent before it
    // changed the session.
    watching.types(0, b"k");
    received_by(&package, "Alpha", b"k");
    assert_eq!(state(&package, &id), controlled());
    assert_eq!(sizes(&package), given);

    finish(&package);
    watching.until("the finished session's history", |watching| {
        [0, 1, 2].map(|view| reads(watching, view).map(|(back, _)| back)) == [Some(0); 3]
    });
    read_apart(&mut watching);
    assert_eq!(sizes(&package), given);
    watching.leave(&package);
}
