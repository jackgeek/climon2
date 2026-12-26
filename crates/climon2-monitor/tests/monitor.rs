//! The monitor library driven through its own interface (ADR 0011): a
//! whole monitor on a climon2 home of its own, given the time, a client
//! library loader and a configuration, stepped by a consumer that is no
//! terminal.
#[path = "common/give_up.rs"]
#[allow(dead_code)]
mod give_up;
#[path = "common/leaving.rs"]
mod leaving;

use climon2_core::{
    SessionId,
    config::MonitorConfig,
    layout::{ExecutableHome, HomeLayout},
    metadata::SessionMetadata,
    protocol::TerminalSize,
};
use climon2_monitor::{
    Action, Canvas, Choice, Consumer, Drive, Event, Inputs, Look, Monitor, NO_ATTENTION, Paste,
    Presence, SessionAt, SessionState, System, Toasting, Verdict, load, toast::Toast,
};
use climon2_test_home::{TempHome, temp_home};
use leaving::leave;
use std::{
    fs, io,
    path::Path,
    time::{Duration, Instant},
};

/// A consumer with room for 80 by 24, whose window has focus, that places
/// every toast and lets none cover the canvas, and views the selected
/// session.
struct Fake;

impl Consumer for Fake {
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
        Some(TerminalSize { cols: 80, rows: 24 })
    }

    fn fits(&self, _: &Toast) -> bool {
        true
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
    }
}

/// A monitor on the home at `root`, whose client libraries come from an
/// empty executable home beside it.
fn started(root: &Path) -> Monitor {
    started_with(root, "").unwrap()
}

/// [`started`] with the configuration `config`, or why it cannot start.
fn started_with(root: &Path, config: &str) -> io::Result<Monitor> {
    let home = HomeLayout::at(root).unwrap();
    let executables = root.join("executables");
    fs::create_dir_all(&executables).unwrap();
    let executable = ExecutableHome::new(&executables).unwrap();
    let log = climon2_platform::logging::LogFile::monitor(root).unwrap();
    Monitor::start(Inputs {
        home,
        load: load::loader(executable),
        config: MonitorConfig::parse(config.as_bytes()).unwrap(),
        own: None,
        filter: "info".to_owned(),
        dispatch: log.dispatch(Some("info")).unwrap(),
        link_clock: std::sync::Arc::new(climon2_monitor::System),
        look_clock: std::sync::Arc::new(climon2_monitor::System),
        schedule_clock: std::sync::Arc::new(climon2_monitor::System),
        shutdown_clock: std::sync::Arc::new(leaving::Standing),
        toasts: climon2_monitor::toast::Timings::default(),
    })
}

/// A canonical climon2 home of its own.
fn home() -> (TempHome, std::path::PathBuf) {
    let directory = temp_home();
    let root = fs::canonicalize(directory.path()).unwrap();
    (directory, root)
}

/// The time on the monitor's own clock, which these monitors run on.
fn now() -> Instant {
    climon2_monitor::Clock::now(&System)
}

/// Steps `monitor` until `done` holds of it, gathering the events each
/// step returned.
fn until(monitor: &mut Monitor, consumer: &Fake, done: impl Fn(&Monitor) -> bool) -> Vec<Event> {
    let mut events = Vec::new();
    give_up::wait_for("the monitor to get there", || {
        if done(monitor) {
            return Some(());
        }
        events.extend(monitor.step(&System, consumer));
        None
    });
    events
}

/// NOT-03 and NOT-04 through the library (ADR 0011): with no session, a
/// painted frame tells the host once that nothing needs attention, the
/// jump selects nothing and shows its notice for 3 s from the time it is
/// given, and a monitor with no client leaves cleanly.
#[test]
fn a_monitor_with_no_session_reports_no_attention_and_leaves_cleanly() {
    let (_directory, root) = home();
    let mut monitor = started(&root);
    let consumer = Fake;
    assert_eq!(monitor.step(&System, &consumer), []);
    monitor.frame(now(), &consumer);
    let none = [Event::Attention(false), Event::AttentionCount(0)];
    assert_eq!(monitor.painted(&consumer), none);
    assert_eq!(monitor.painted(&consumer), []);
    let at = now() + Duration::from_secs(60);
    assert_eq!(monitor.act(Action::Choose(Choice::Jump), at, &consumer), []);
    assert_eq!(monitor.selected(), None);
    assert_eq!(monitor.notice(at), Some(NO_ATTENTION));
    let later = at + Duration::from_millis(2999);
    assert_eq!(monitor.notice(later), Some(NO_ATTENTION));
    assert_eq!(monitor.notice(at + Duration::from_secs(3)), None);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// #134: the monitor uses the folder `runtime.directory` names, so one that
/// cannot be made is why it does not start.
#[test]
fn a_chosen_runtime_directory_that_cannot_be_made_refuses_the_start() {
    let (_directory, root) = home();
    let folder =
        ["/c2-no-such-folder/run", r"C:\c2-no-such-folder\run"][usize::from(cfg!(windows))];
    let started = started_with(&root, &format!("runtime.directory = '{folder}'"));
    let error = started.err().expect("the start is refused");
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    let named = format!("cannot use runtime.directory {folder}: ");
    assert!(error.to_string().starts_with(&named), "{error}");
}

/// #134 and #439: a monitor says which runtime directory it uses: the
/// folder `runtime.directory` names, else climon2's own for its home.
#[test]
fn a_monitor_names_the_runtime_directory_it_uses() {
    let (_directory, root) = home();
    let chosen = root.join("run");
    let config = format!("runtime.directory = '{}'", chosen.display());
    let mut monitor = started_with(&root, &config).unwrap();
    assert_eq!(monitor.runtime(), chosen);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
    let mut monitor = started(&root);
    let own = climon2_platform::runtime::RuntimeDirectory::prepare(&root).unwrap();
    assert_eq!(monitor.runtime(), own.path());
    assert_eq!(leave(&mut monitor), Verdict::Clean);
    fs::remove_dir(own.path()).unwrap();
}

/// Session metadata in `home` that discovery cannot judge: nothing listens
/// on its socket, but its daemon cannot be proved dead, so the session is
/// uncertain and its row unavailable, and no client starts for it. Its
/// daemon is this test's own process, which is alive, and on Linux has no
/// Linux identity, so is unknown. A PID of 0 would not do: Windows reports
/// no such process, which proves the session stale.
fn uncertain(home: &Path, id: &SessionId) {
    let sessions = home.join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let socket = home.join("absent.sock");
    let pid = std::process::id();
    let started = climon2_platform::process::start_time(pid).unwrap().unwrap();
    let metadata: SessionMetadata = serde_json::from_value(serde_json::json!({
        "format_version": 1, "session_id": id.as_str(), "socket_path": socket,
        "daemon_pid": pid, "daemon_start_time": started, "command": "bash", "args": [],
        "cwd": home, "depth": 1, "created_at": "2026-11-28T10:00:00.000Z",
        "climon2_version": "0.1.0"
    }))
    .unwrap();
    let path = sessions.join(format!("{id}.pty"));
    fs::write(path, metadata.to_json().unwrap()).unwrap();
}

/// Spec #73 "Enter" and REC-02 through the library: a discovered session
/// gets a row; selecting it, which no consumer modal stops, is heard by
/// the consumer, and with no client and no history its canvas says it has
/// no content, under its status; its read-only history is offered only
/// while no modal covers it, and it has none.
#[test]
fn a_discovered_session_is_listed_and_selected_through_the_library() {
    let (_directory, root) = home();
    let session: SessionId = "0d5c0000-0000-4000-8000-0000000004a0".parse().unwrap();
    uncertain(&root, &session);
    let id = SessionAt::local(session);
    let mut monitor = started(&root);
    let consumer = Fake;
    until(&mut monitor, &consumer, |monitor| monitor.listed(&id));
    let rows = monitor.rows();
    let shown: Vec<_> = rows
        .iter()
        .map(|row| (&row.id, row.status.as_str(), row.label.as_str()))
        .collect();
    assert_eq!(shown, [(&id, "Unavailable", "bash")]);
    assert_eq!(monitor.selected(), None);
    let events = monitor.act(Action::Choose(Choice::Select(id.clone())), now(), &consumer);
    assert_eq!(events, [Event::Selected]);
    assert_eq!(monitor.selected(), Some(&id));
    let rows = monitor.rows();
    let session = monitor.session(&rows).unwrap();
    assert_eq!(session.id, &id);
    assert_eq!(session.control, "Not controlling");
    assert!(matches!(
        session.canvas,
        Canvas::NoContent("Unavailable", None)
    ));
    assert!(monitor.taking(&consumer).is_none());
    assert!(monitor.history(&consumer).is_none());
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// #1337: a consumer that shows no session yet reads what it lists of
/// each: the counts of the startup progress while it lasts, and each
/// row's title and command apart. The monitor selects nothing by itself.
#[test]
fn a_consumer_that_selects_for_itself_reads_the_progress_and_each_rows_detail() {
    let (_directory, root) = home();
    let session: SessionId = "0d5c0000-0000-4000-8000-0000000004a2".parse().unwrap();
    uncertain(&root, &session);
    let id = SessionAt::local(session);
    let mut monitor = started(&root);
    monitor.selects_nothing();
    assert_eq!(monitor.starting(), Some((0, 0)));
    assert_eq!(monitor.detail(&id), None);
    let consumer = Fake;
    until(&mut monitor, &consumer, |monitor| {
        monitor.listed(&id) && monitor.starting().is_none()
    });
    let detail = monitor.detail(&id).expect("its row");
    assert_eq!((detail.title, detail.command.as_str()), (None, "bash"));
    assert!(!detail.needs_attention);
    assert_eq!(detail.order, 6, "not connected: the last group");
    assert_eq!(detail.changed, monitor.rows()[0].since);
    assert_eq!(monitor.selected(), None);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// LNK-08, STA-10 (Library, #1474): a consumer's link toast is a notice
/// about its relay, whose name the toast carries apart from its text, and
/// a notice that says the same of no relay is a toast of its own, with no
/// machine. A requeued toast shows again as it was.
#[test]
fn a_link_toast_names_its_relay_apart_from_its_text() {
    use climon2_monitor::toast::Kind;
    let (_directory, root) = home();
    let mut monitor = started(&root);
    let (consumer, now) = (Fake, now());
    let ask = |monitor: &mut Monitor, toasting| {
        let events = monitor.act(Action::Look(Look::Toast(toasting)), now, &consumer);
        assert_eq!(events, []);
        monitor.frame(now, &consumer);
    };
    let shown = |monitor: &Monitor| {
        let toast = monitor.toasts().shown().expect("a toast shows");
        assert_eq!(toast.session, None);
        (toast.kind, toast.machine.clone(), toast.label.clone())
    };
    let state = SessionState::LinkLost;
    let link = Toasting::Link("buildbox".to_owned(), state);
    ask(&mut monitor, link);
    let lost = (
        Kind::Link(state),
        Some("buildbox".to_owned()),
        "Link lost".to_owned(),
    );
    assert_eq!(shown(&monitor), lost);
    ask(
        &mut monitor,
        Toasting::Notice(Kind::Notice, "Link lost".to_owned()),
    );
    ask(&mut monitor, Toasting::Requeue);
    assert_eq!(shown(&monitor), lost, "shown again");
    ask(&mut monitor, Toasting::Dismiss);
    let notice = (Kind::Notice, None, "Link lost".to_owned());
    assert_eq!(shown(&monitor), notice);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// TST-11 (Library, #2114): a toast about input that may not have arrived
/// is about its session, by its label, once while an identical one shows
/// or waits; one about a session without a row is not raised.
#[test]
fn tst_11_input_in_doubt_is_toasted_by_its_sessions_label() {
    use climon2_monitor::toast::{Kind, unconfirmed};
    let (_directory, root) = home();
    let session: SessionId = "0d5c0000-0000-4000-8000-0000000004a1".parse().unwrap();
    uncertain(&root, &session);
    let id = SessionAt::local(session);
    let mut monitor = started(&root);
    let consumer = Fake;
    until(&mut monitor, &consumer, |monitor| monitor.listed(&id));
    let now = now();
    let doubt = |monitor: &mut Monitor, id: &SessionAt| {
        let toasting = Toasting::Unconfirmed(id.clone());
        let events = monitor.act(Action::Look(Look::Toast(toasting)), now, &consumer);
        assert_eq!(events, []);
    };
    let gone = "0d5c0000-0000-4000-8000-0000000004a2".parse().unwrap();
    doubt(&mut monitor, &SessionAt::local(gone));
    assert_eq!(monitor.toasts().waiting().count(), 0, "no row to name");
    doubt(&mut monitor, &id);
    doubt(&mut monitor, &id);
    let label = monitor.rows()[0].label.clone();
    let waiting: Vec<_> = monitor.toasts().waiting().cloned().collect();
    assert_eq!(waiting.len(), 1, "once");
    assert_eq!(waiting[0].kind, Kind::Unconfirmed);
    assert_eq!(waiting[0].session, Some(id.clone()));
    assert_eq!(waiting[0].label, label);
    assert!(!label.is_empty());
    monitor.frame(now, &consumer);
    doubt(&mut monitor, &id);
    assert_eq!(monitor.toasts().waiting().count(), 0, "it shows already");
    assert_eq!(
        unconfirmed("build"),
        "Some keys may not have reached build. Check before typing them again."
    );
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// Spec #73 "Paste rules" and "Delete" through the library: a selected
/// session the monitor does not control takes nothing that would drive it,
/// and looking at it changes nothing it shows; a confirmed Delete is then
/// under way, so its row offers no second one.
#[test]
fn an_uncontrolled_session_takes_no_input_and_its_delete_goes_under_way() {
    let (_directory, root) = home();
    let session: SessionId = "0d5c0000-0000-4000-8000-0000000004a1".parse().unwrap();
    uncertain(&root, &session);
    let id = SessionAt::local(session);
    let mut monitor = started(&root);
    let consumer = Fake;
    until(&mut monitor, &consumer, |monitor| monitor.listed(&id));
    let now = now();
    let select = Action::Choose(Choice::Select(id.clone()));
    assert_eq!(monitor.act(select, now, &consumer), [Event::Selected]);
    let paste = Paste {
        starts: true,
        bytes: b"pasted".to_vec(),
        ends: true,
    };
    for action in [
        Action::Drive(Drive::TakeControl),
        Action::Drive(Drive::Input(b"typed".to_vec())),
        Action::Drive(Drive::Paste(paste)),
        Action::Drive(Drive::Resize),
        Action::Look(Look::Scroll(1)),
        Action::Look(Look::Toast(Toasting::Dismiss)),
        Action::Look(Look::Acknowledge),
    ] {
        assert_eq!(
            monitor.act(action.clone(), now, &consumer),
            [],
            "{action:?}"
        );
        let rows = monitor.rows();
        let session = monitor.session(&rows).unwrap();
        assert_eq!(session.control, "Not controlling", "{action:?}");
        assert!(
            matches!(session.canvas, Canvas::NoContent(..)),
            "{action:?}"
        );
        assert!(monitor.taking(&consumer).is_none(), "{action:?}");
    }
    assert!(monitor.offer(&id).is_some());
    let delete = Action::Choose(Choice::Delete(id.clone()));
    assert_eq!(monitor.act(delete, now, &consumer), []);
    assert_eq!(monitor.offer(&id), None);
    assert_eq!(monitor.selected(), Some(&id));
    leave(&mut monitor);
}
