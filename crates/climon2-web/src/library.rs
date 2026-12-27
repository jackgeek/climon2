//! The one thread that owns the monitor library (ADR 0011), and the one
//! module that names it, its rules for saved files among it. The thread steps a whole monitor of its own,
//! beside any TUI monitor of the home, and puts what web views are told of
//! it on the [`Board`]; it never waits for a browser and knows of none.
//!
//! The monitor selects nothing by itself, so the web monitor takes no
//! session from anyone by starting. Each web view is a holder of the
//! monitor's: it takes control of a session when its user chooses one,
//! and what it then draws is decided in [`viewers`]. What the web views
//! ask, and what they are told and draw, crosses between the threads on
//! the board's lines ([`crate::showing`]).
use crate::{
    board::{Board, REASON_MOST, Row, Shown, fitted, within},
    deleting::Offered,
    push::{Notifier, Sighting, Standing},
    remembered::Remembered,
    showing::Exchange,
};
use climon2_core::{
    config::{Limits, web::WebConfig},
    layout::{ExecutableHome, HomeLayout, VersionBinary},
};
/// The PIN of a relay's link invitation.
pub(crate) use climon2_monitor::Pin;
/// What a shutdown of the monitor proved.
pub(crate) use climon2_monitor::Verdict;
/// How a file that climon2 remembers choices in is read and replaced.
pub(crate) use climon2_monitor::saved;
use climon2_monitor::{
    self as library, Detail, Inputs, Machine, Monitor, Offer, SessionAt, SessionState, System,
    TICK, View,
};
use climon2_platform::home;
#[cfg(test)]
pub(crate) use keys::tests::keys_in;
/// The keys of the commands, and what can run where nothing is selected.
pub(crate) use keys::{Keys, unselected};
use serde_json::{Value, json};
use std::{
    io,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use stepped::Stepped;
use viewers::Viewers;

mod activity;
mod copying;
mod deleting;
mod grace;
mod history;
mod jumping;
mod keys;
mod leaving;
mod linking;
mod links;
mod looking;
mod opening;
mod pulling;
mod reserving;
mod restarting;
mod resuming;
mod saving;
mod shared;
mod stepped;
mod toasts;
mod viewers;

/// What the client libraries log when `CLIMON2_LOG` sets nothing, as in
/// the TUI monitor.
const DEFAULT_FILTER: &str = "info";

/// Where each session's exact-release client library is loaded from: the
/// executable home that this web monitor was started from.
pub(crate) fn executables() -> io::Result<ExecutableHome> {
    let layout = home::executable_layout(VersionBinary::Web)?;
    layout.map(|layout| layout.home()).map_err(|error| {
        io::Error::other(format!("cannot find the climon2 executable home: {error}"))
    })
}

/// The descriptors a web monitor with `limits` needs: those of its
/// monitor, and `connections` for its browsers and commands.
pub(crate) fn descriptors(limits: &Limits, connections: usize) -> u64 {
    library::descriptors_needed(limits) + connections as u64
}

/// The library's thread.
pub(crate) struct Library {
    /// Where it finds that the web monitor stops.
    lines: Exchange,
    thread: JoinHandle<(Verdict, Remembered)>,
}

impl Library {
    /// Starts a monitor of the home `home` on a thread of its own, which
    /// puts what it shows on `board`. Client libraries come from
    /// `executables`, and `config` was read at the start. `recalled` is
    /// what the web monitor remembered that this one took the place of
    /// (`restarting`): nothing, unless it restarted in place.
    pub(crate) fn start(
        home: HomeLayout,
        executables: ExecutableHome,
        config: &WebConfig,
        (board, recalled): (Board, Remembered),
        notifier: Notifier,
    ) -> io::Result<Self> {
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        let inputs = inputs(home, executables, config, dispatch.clone());
        let mut monitor = Monitor::start(inputs)?;
        monitor.selects_nothing();
        // A web view that says `hello` before the thread's first step is
        // told every state message too.
        board.put(Seen::of(&monitor).shown());
        let lines = board.lines().clone();
        let operation = config.monitor().settings().limits.library().operation_ms;
        let operation = Duration::from_millis(operation.into());
        let views = Viewers::new(config.web().limits.show_bytes as usize);
        let owned = move || {
            let left = Left(board);
            let mut sessions = Stepped::new(monitor);
            sessions.recalled = recalled.periods();
            let step = || owned(sessions, views, &left.0, notifier, operation);
            tracing::dispatcher::with_default(&dispatch, step)
        };
        let thread = thread::Builder::new().name("monitor".into()).spawn(owned)?;
        Ok(Self { lines, thread })
    }

    /// Stops the monitor, unless the loop said already that the web
    /// monitor stops: every client leaves its session, within the
    /// monitor's one deadline. What that proved.
    pub(crate) fn stop(self) -> Verdict {
        self.lines.stops();
        self.joined().0
    }

    /// Stops the monitor of a web monitor that restarts in place, unless
    /// the loop said so already: every session is given up, and then
    /// every client leaves its session (`restarting`). What that proved,
    /// and what the monitor remembers for the web monitor that takes the
    /// place of this one.
    pub(crate) fn restart(self) -> (Verdict, Remembered) {
        self.lines.restarts();
        self.joined()
    }

    /// What the thread came to, once it has ended. One that failed proved
    /// nothing, and remembers nothing.
    fn joined(self) -> (Verdict, Remembered) {
        let failed = |_| {
            let failed = Verdict::FailStop("the monitor's thread failed".to_owned());
            (failed, Remembered::default())
        };
        self.thread.join().unwrap_or_else(failed)
    }
}

/// Says that nothing newer comes on the board, however the thread ends.
struct Left(Board);

impl Drop for Left {
    fn drop(&mut self) {
        self.0.leave();
    }
}

/// The clock the relays' links run on: the system's, or in a test build
/// the one a packaged scenario moves on, as in the terminal monitor (#504).
fn link_clock() -> Arc<dyn library::Clock + Send + Sync> {
    #[cfg(feature = "test-hooks")]
    return library::hooks::link_clock();
    #[cfg(not(feature = "test-hooks"))]
    Arc::new(System)
}

fn inputs(
    home: HomeLayout,
    executables: ExecutableHome,
    config: &WebConfig,
    dispatch: tracing::Dispatch,
) -> Inputs {
    let filter = std::env::var("CLIMON2_LOG").unwrap_or_else(|_| DEFAULT_FILTER.to_owned());
    Inputs {
        home,
        load: library::load::loader(executables),
        config: config.monitor().clone(),
        own: library::own_session(),
        filter,
        dispatch,
        link_clock: link_clock(),
        look_clock: Arc::new(System),
        schedule_clock: Arc::new(System),
        shutdown_clock: Arc::new(library::Shutdown),
        toasts: toasts::TIMINGS,
    }
}

/// Steps the monitor of `sessions` for `views` until the web monitor
/// stops, hands over what was given for the sessions (`leaving`) for as
/// long as one `operation` may take, and shuts the monitor down. A web
/// monitor that restarts in place gives every session up before that
/// (`restarting`), and says what its monitor remembers then.
fn owned(
    mut sessions: Stepped,
    mut views: Viewers<library::HolderId>,
    board: &Board,
    mut notifier: Notifier,
    operation: Duration,
) -> (Verdict, Remembered) {
    let mut last = None;
    while !board.lines().stopping() {
        sessions.reads(board.lines().now());
        views.turn(&mut sessions, board.lines());
        let seen = Seen::of(&sessions.monitor);
        let news = last.as_ref() != Some(&seen);
        notifies(&mut notifier, news.then_some(&seen), &views, board);
        if news {
            board.put(seen.shown());
            last = Some(seen);
        }
        System.pause(TICK);
    }
    leaving::hands_over(&mut sessions, &mut views, board.lines(), operation);
    let mut remembered = Remembered::default();
    if board.lines().restarting() {
        remembered = restarting::gives_up(&mut sessions, &views, operation);
    }
    let mut monitor = sessions.monitor;
    monitor.shut_down();
    while monitor.waiting(library::shutdown_now()).is_some() {
        System.pause(TICK);
        monitor.waited();
    }
    (monitor.left(), remembered)
}

/// The end of a turn for `notifier`: what is `new` of the sessions, if
/// anything is, and who looks at `views` now. That comes before any web view
/// is told what is new, so one that knows of an event knows that it was
/// judged by who looked then.
fn notifies(
    notifier: &mut Notifier,
    new: Option<&Seen>,
    views: &Viewers<library::HolderId>,
    board: &Board,
) {
    let now = board.lines().now();
    if let Some(seen) = new {
        notifier.saw(now, || seen.rows.iter().map(Listed::sighting).collect());
    }
    notifier.turn(now, || views.looking());
}

/// What one row of the monitor says.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Listed {
    view: View,
    detail: Detail,
    offer: Option<Offer>,
    /// Why its latest Delete came to nothing, if it did.
    undeleted: Option<String>,
    /// Why its annotations cannot be changed now, if they cannot.
    read_only: Option<String>,
    /// The number and size of the newest clipboard copy it gave notice of.
    copy: Option<(u64, u64)>,
}

/// What the monitor says that web views are told of.
#[derive(Debug, Eq, PartialEq)]
struct Seen {
    starting: Option<(usize, usize)>,
    incomplete: Option<String>,
    rows: Vec<Listed>,
    links: links::Links,
}

impl Seen {
    fn of(monitor: &Monitor) -> Self {
        let listed = |view: View| {
            let detail = monitor.detail(&view.id)?;
            let offer = monitor.offer(&view.id);
            let annotatable = monitor.annotatable(&view.id);
            Some(Listed {
                undeleted: monitor.undeleted(&view.id).map(str::to_owned),
                read_only: annotatable.err().map(|why| why.to_string()),
                copy: monitor.copy_held(&view.id),
                view,
                detail,
                offer,
            })
        };
        Self {
            starting: monitor.starting(),
            incomplete: monitor.incomplete().map(str::to_owned),
            rows: monitor.rows().into_iter().filter_map(listed).collect(),
            links: links::Links::of(monitor),
        }
    }

    /// It as web views are told of it.
    fn shown(&self) -> Shown {
        let needing = self.rows.iter().filter(|row| row.detail.needs_attention);
        let rows = self.rows.iter().map(Listed::row).map(Arc::new).collect();
        let incomplete = self.incomplete.as_deref();
        let shown = Shown::new(self.starting, incomplete, needing.count(), rows);
        shown.linked(self.links.message())
    }
}

/// How a session in `state` stands that did not end and is not known to need
/// attention.
fn quiet(state: SessionState) -> Standing {
    match state {
        SessionState::Acknowledged => Standing::Acknowledged,
        SessionState::Running | SessionState::Idle => Standing::Unremarkable,
        _ => Standing::Unreached,
    }
}

impl Listed {
    /// It as notifications are told of it (resolution #927, items 8 and
    /// 11): how it stands, and its label as a toast about it has it, after
    /// its machine when that is another one and after its name when it has
    /// one (`laptop: web • npm run dev`).
    fn sighting(&self) -> Sighting {
        let Self { view, detail, .. } = self;
        let standing = match view.state {
            SessionState::Succeeded => Standing::Succeeded,
            SessionState::FailedExit | SessionState::FailedSignal => Standing::Failed,
            _ if detail.needs_attention => Standing::NeedsAttention,
            state => quiet(state),
        };
        // The library's own text of a row is its status, a space and
        // that label.
        let text = library::search::text(view);
        let label = text
            .strip_prefix(&view.status)
            .unwrap_or(&text)
            .trim_start();
        Sighting {
            session: reference(&view.id),
            standing,
            label: label.to_owned(),
        }
    }

    fn row(&self) -> Row {
        let Self { view, detail, .. } = self;
        let session = reference(&view.id);
        let annotations = &view.annotations;
        let json = json!({
            "session": session,
            // The library calls this machine `local`, as a relay may be
            // called too: only a relay's session is said to have one.
            "machine": view.id.machine.relay().and(view.machine.as_deref()),
            "name": annotations.name.as_ref().map(|name| name.as_str()),
            "title": detail.title.as_deref().map(fitted),
            "command": fitted(&detail.command),
            "colour": annotations.color.map(|colour| colour.token()),
            "note": annotations.note.as_ref().map(|note| note.as_str()),
            "state": word(view.state),
            "letter": view.state.letter(),
            "status": view.status,
            "changed": millis(detail.changed),
            "order": detail.order,
            // The library does not say of a row whether it keeps history. The
            // `selection` of a web view says it of the session it shows.
            "history": false,
            // Never more of a copy than this: its bytes come to the one
            // web view that asks for them (`pulling`).
            "copy": self.copy.map(|(number, size)| json!({ "number": number, "size": size })),
            "delete": offered(self.offer),
            // One source for the words of every monitor: the library's.
            "delete_label": self.offer.map(Offer::label),
            "delete_error": self.undeleted.as_deref().map(|why| within(why, REASON_MOST)),
            "annotate": self.read_only,
        });
        Row {
            session,
            json: json.to_string(),
        }
    }
}

/// The session reference of `id`: its session ID, and before it the public
/// key of its relay in hexadecimal when it is a relay's.
fn reference(id: &SessionAt) -> String {
    match id.machine {
        Machine::Local => id.id.to_string(),
        Machine::Relay(relay) => format!("{}/{}", links::key(&relay), id.id),
    }
}

/// What Delete offers, or that one is under way.
fn offered(offer: Option<Offer>) -> Value {
    offer.map_or(json!("pending"), |offer| json!(Offered::from(offer)))
}

/// A time as the protocol has one: whole milliseconds since the Unix
/// epoch.
fn millis(time: SystemTime) -> Value {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    json!(since.as_millis() as u64)
}

/// The protocol's word for each state, in the order of
/// [`SessionState::ALL`].
const WORDS: [&str; 20] = [
    "needs_attention",
    "acknowledged",
    "running",
    "idle",
    "failed_exit",
    "failed_signal",
    "succeeded",
    "starting",
    "awaiting_resources",
    "unavailable",
    "disconnected",
    "link_lost",
    "on_hold",
    "upgrade",
    "link_disconnected",
    "dialling",
    "terminating",
    "removing",
    "relay_full",
    "pair_again",
];

fn word(state: SessionState) -> &'static str {
    WORDS[state as usize]
}

#[cfg(test)]
pub(crate) mod tests {
    pub(crate) mod actions {
        // The actions of the monitor library, and the message of the web view
        // protocol by which a web view asks for each (WMSG-03 of the web monitor
        // acceptance documents). It is here because this module is the one that
        // names the library. Which of the messages the web monitor reads so far
        // is [`crate::views`]'s to test.
        use climon2_monitor::{
            Action, Change, Choice, Drive, Linking, Look, Paste, Pin, PublicKey, SessionAt,
            Toasting, annotations, toast::Kind,
        };
        use std::collections::BTreeMap;

        /// How a web view asks for an action of the monitor library.
        #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
        pub(crate) enum Asked {
            /// With a request of this type.
            Request(&'static str),
            /// With a report of this type.
            Report(&'static str),
            /// With the session's own bytes, in a binary message.
            Bytes,
            /// Not at all. Only the web monitor asks it, on its own account.
            Never,
        }

        /// How a web view asks for `action`. The match names every member of the
        /// library's closed set and has no wildcard, so this test does not build
        /// for an action that is given no message here. Whoever adds a member
        /// adds it to [`actions`] too.
        fn asked(action: &Action) -> Asked {
            match action {
                Action::Choose(Choice::Select(_)) => Asked::Request("session_select"),
                // A web view whose connection came back says so in its `hello`,
                // and the web monitor asks for its session on its behalf.
                Action::Choose(Choice::Return(_)) => Asked::Never,
                // So for a page that its user opened: the session is the one
                // that the web monitor remembers for its paired browser.
                Action::Choose(Choice::Reopen(_)) => Asked::Never,
                Action::Choose(Choice::Jump) => Asked::Request("attention_jump"),
                Action::Choose(Choice::Delete(_)) => Asked::Request("session_delete"),
                Action::Choose(Choice::Copy) => Asked::Request("clipboard_pull"),
                Action::Drive(Drive::TakeControl) => Asked::Request("session_take_control"),
                Action::Drive(Drive::Input(_) | Drive::Pointer(_)) => Asked::Bytes,
                Action::Drive(Drive::PasteWhole(_)) => Asked::Request("paste"),
                // A web view's paste is whole before it is asked for.
                Action::Drive(Drive::Paste(_)) => Asked::Never,
                // Only a Windows console has it, and no web view sends it yet.
                Action::Drive(Drive::Break) => Asked::Never,
                // The protocol's two exceptions: a change of size and scrolling
                // are part of a report.
                Action::Drive(Drive::Resize) | Action::Look(Look::Scroll(_)) => {
                    Asked::Report("report")
                }
                Action::Look(Look::Toast(Toasting::Dismiss)) => Asked::Report("toast_dismissed"),
                Action::Look(Look::Toast(Toasting::Requeue)) => Asked::Report("toast_blocked"),
                Action::Look(Look::Toast(Toasting::Notice(..))) => Asked::Never,
                // The web monitor asks for it when the library says so.
                Action::Look(Look::Toast(Toasting::Unconfirmed(_))) => Asked::Never,
                // The web monitor announces a pairing or a revocation itself.
                Action::Look(Look::Toast(Toasting::Announce(..))) => Asked::Never,
                // The web monitor raises a link toast itself, when a link goes down.
                Action::Look(Look::Toast(Toasting::Link(..))) => Asked::Never,
                Action::Look(Look::Acknowledge) => Asked::Request("session_acknowledge"),
                Action::Link(Linking::Pair { .. }) => Asked::Request("relay_pair"),
                Action::Link(Linking::Relay(_, Change::Edit { .. })) => {
                    Asked::Request("relay_edit")
                }
                Action::Link(Linking::Relay(_, Change::Disconnect)) => {
                    Asked::Request("relay_disconnect")
                }
                Action::Link(Linking::Relay(_, Change::Reconnect)) => {
                    Asked::Request("relay_reconnect")
                }
                Action::Link(Linking::Relay(_, Change::Forget)) => Asked::Request("relay_forget"),
                Action::Annotate(..) => Asked::Request("annotations_set"),
            }
        }

        /// One action of each member of the library's closed set.
        fn actions() -> Vec<Action> {
            let session =
                || SessionAt::local("0d5c0000-0000-4000-8000-000000000000".parse().unwrap());
            let relay = || PublicKey::from_bytes([7; 32]);
            let paste = Paste {
                starts: true,
                bytes: Vec::new(),
                ends: true,
            };
            let edit = Change::Edit {
                name: None,
                address: None,
            };
            let pair = Linking::Pair {
                address: "relay.example.net".to_owned(),
                pin: Pin::parse("1234-5678").unwrap(),
            };
            let toasts = [
                Toasting::Dismiss,
                Toasting::Notice(Kind::Notice, String::new()),
                Toasting::Announce(Vec::new(), String::new()),
                Toasting::Link(String::new(), climon2_monitor::SessionState::LinkLost),
                Toasting::Requeue,
                Toasting::Unconfirmed(session()),
            ];
            let changes = [edit, Change::Disconnect, Change::Reconnect, Change::Forget];
            let chosen = [
                Choice::Select(session()),
                Choice::Return(session()),
                Choice::Reopen(session()),
                Choice::Jump,
                Choice::Delete(session()),
                Choice::Copy,
            ];
            let driven = [
                Drive::TakeControl,
                Drive::Input(Vec::new()),
                Drive::Pointer(Vec::new()),
                Drive::Paste(paste),
                Drive::PasteWhole(Vec::new()),
                Drive::Resize,
                Drive::Break,
            ];
            let unset = annotations::Change::new(Some(None), None, None).unwrap();
            let mut actions: Vec<Action> = chosen.into_iter().map(Action::Choose).collect();
            actions.extend(driven.into_iter().map(Action::Drive));
            actions.push(Action::Look(Look::Scroll(1)));
            actions.extend(
                toasts
                    .into_iter()
                    .map(|toast| Action::Look(Look::Toast(toast))),
            );
            actions.push(Action::Look(Look::Acknowledge));
            actions.push(Action::Link(pair));
            let relayed = changes.into_iter();
            actions.extend(relayed.map(|change| Action::Link(Linking::Relay(relay(), change))));
            actions.push(Action::Annotate(session(), unset));
            actions
        }

        /// Each way a web view asks for an action, once, in order.
        pub(crate) fn messages() -> Vec<Asked> {
            carried().into_keys().collect()
        }

        /// The actions, by how a web view asks for each.
        fn carried() -> BTreeMap<Asked, Vec<Action>> {
            let mut carried = BTreeMap::<Asked, Vec<Action>>::new();
            for action in actions() {
                carried.entry(asked(&action)).or_default().push(action);
            }
            carried
        }

        /// WMSG-03 (B, LB, W10): every action of the monitor library has exactly
        /// one message of the protocol, and no two share one, except scrolling
        /// and a change of size, which are part of `report`, and keys and mouse
        /// reports, which are both the session's own bytes. A notice, an
        /// announcement, a link toast, one about keys that may not have
        /// arrived, the return to a session and the opening of a page on one
        /// are asked for by no message: the web monitor asks for them itself.
        /// Nor is one part of a paste: the library is given a paste whole. Nor
        /// is Ctrl+Break, which only a Windows console has.
        #[test]
        fn wmsg_03_every_action_of_the_monitor_library_has_exactly_one_message() {
            let carried = carried();
            assert_eq!(carried.values().map(Vec::len).sum::<usize>(), 27);
            let scrolling = vec![Action::Drive(Drive::Resize), Action::Look(Look::Scroll(1))];
            let notice = Toasting::Notice(Kind::Notice, String::new());
            let announcement = Toasting::Announce(Vec::new(), String::new());
            let link = Toasting::Link(String::new(), climon2_monitor::SessionState::LinkLost);
            let returned =
                SessionAt::local("0d5c0000-0000-4000-8000-000000000000".parse().unwrap());
            let part = Paste {
                starts: true,
                bytes: Vec::new(),
                ends: true,
            };
            let never = vec![
                Action::Choose(Choice::Return(returned.clone())),
                Action::Choose(Choice::Reopen(returned.clone())),
                Action::Drive(Drive::Paste(part)),
                Action::Drive(Drive::Break),
                Action::Look(Look::Toast(notice)),
                Action::Look(Look::Toast(announcement)),
                Action::Look(Look::Toast(link)),
                Action::Look(Look::Toast(Toasting::Unconfirmed(returned))),
            ];
            let typed = [Drive::Input(Vec::new()), Drive::Pointer(Vec::new())].map(Action::Drive);
            for (asked, actions) in &carried {
                match asked {
                    Asked::Report("report") => assert_eq!(*actions, scrolling),
                    Asked::Never => assert_eq!(*actions, never),
                    Asked::Bytes => assert_eq!(*actions, typed),
                    _ => assert_eq!(actions.len(), 1, "{asked:?}: {actions:?}"),
                }
            }
            assert_eq!(messages().len(), 18);
        }
    }

    // Each expectation is written from the web view protocol's page for
    // `sessions` and the table of session states.
    use super::*;
    use climon2_core::{
        SessionId,
        metadata::SessionMetadata,
        wire::{Annotations, Color, Name, Note},
    };
    use climon2_test_term::give_up;
    use std::{fs, path::Path, time::Duration};

    pub(super) const LOCAL: &str = "0d5c0000-0000-4000-8000-000000000001";

    fn id() -> SessionId {
        LOCAL.parse().unwrap()
    }

    /// A row that needs attention and has everything it may have.
    fn full() -> Listed {
        Listed {
            view: View {
                id: SessionAt::local(id()),
                status: "Needs attention".to_owned(),
                state: SessionState::NeedsAttention,
                machine: None,
                label: "Build".to_owned(),
                since: UNIX_EPOCH,
                annotations: Annotations {
                    name: Name::new("api".to_owned()),
                    color: Some(Color::BrightBlue),
                    note: Note::new("look <b>here</b>".to_owned()),
                },
            },
            detail: Detail {
                title: Some("Build".to_owned()),
                command: "cargo build".to_owned(),
                needs_attention: true,
                order: 0,
                changed: UNIX_EPOCH + Duration::from_micros(1_797_498_720_123_900),
            },
            offer: Some(Offer::TerminateAndRemove),
            undeleted: None,
            read_only: None,
            copy: Some((3, 1_048_576)),
        }
    }

    /// A row that needs nothing and has nothing it may lack.
    fn bare() -> Listed {
        let mut row = full();
        row.view.annotations = Annotations::default();
        row.view.state = SessionState::Disconnected;
        row.view.status = "Disconnected".to_owned();
        row.detail.title = None;
        row.detail.needs_attention = false;
        row.detail.order = 6;
        row.offer = None;
        row.undeleted = Some("Termination not confirmed: lost".to_owned());
        row.read_only = Some("Not connected".to_owned());
        row.copy = None;
        row
    }

    fn json_of(row: &Listed) -> Value {
        serde_json::from_str(&row.row().json).unwrap()
    }

    /// A row has every field the protocol gives it, and null for what the
    /// session has not. Its text is as the session gave it: plain text.
    #[test]
    fn a_row_has_every_field_of_the_protocol() {
        assert_eq!(
            json_of(&full()),
            json!({
                "session": LOCAL, "machine": null, "name": "api", "title": "Build",
                "command": "cargo build", "colour": "bright-blue",
                "note": "look <b>here</b>", "state": "needs_attention",
                "letter": "N", "status": "Needs attention", "changed": 1_797_498_720_123_u64,
                "order": 0, "history": false,
                "copy": { "number": 3, "size": 1_048_576 },
                "delete": "terminate",
                "delete_label": "Terminate and remove", "delete_error": null,
                "annotate": null,
            })
        );
        assert_eq!(
            json_of(&bare()),
            json!({
                "session": LOCAL, "machine": null, "name": null, "title": null,
                "command": "cargo build", "colour": null, "note": null,
                "state": "disconnected", "letter": "D", "status": "Disconnected",
                "changed": 1_797_498_720_123_u64, "order": 6,
                "history": false, "copy": null, "delete": "pending",
                "delete_label": null, "delete_error": "Termination not confirmed: lost",
                "annotate": "Not connected",
            })
        );
        let mut row = bare();
        row.offer = Some(Offer::Remove);
        assert_eq!(json_of(&row)["delete"], "remove");
        assert_eq!(json_of(&row)["delete_label"], "Remove");
        assert_eq!(row.row().session, LOCAL);
    }

    /// WANN-11 (AN41, LK36): a row's colour is one of the sixteen names
    /// of the protocol, each for its own colour, and the library holds no
    /// other colour that a row could name.
    #[test]
    fn wann_11_a_rows_colour_is_one_of_the_sixteen_names() {
        for (number, name) in (1..).zip(crate::annotating::tests::COLOURS) {
            let mut row = full();
            row.view.annotations.color = Color::from_number(number);
            assert_eq!(json_of(&row)["colour"], name);
        }
        assert_eq!(Color::from_number(0), None);
        assert_eq!(Color::from_number(17), None);
    }

    /// A relay's session is named by the relay's whole public key and its
    /// session ID there, so two of one ID are never confused.
    #[test]
    fn a_relays_session_is_named_by_its_key_too() {
        let mut key = [0xab; 32];
        key[0] = 1;
        let relay = library::PublicKey::from_bytes(key);
        let expected = format!("01{}/{LOCAL}", "ab".repeat(31));
        assert_eq!(reference(&SessionAt::remote(relay, id())), expected);
    }

    /// WUI-05: a row names its machine when that is a relay, whatever the
    /// relay is called. A session of this machine has none, whatever the
    /// library calls this one.
    #[test]
    fn wui_05_a_row_names_the_relay_it_comes_from_and_no_other_machine() {
        let mut row = full();
        row.view.machine = Some(library::LOCAL.to_owned());
        assert_eq!(json_of(&row)["machine"], Value::Null);
        let relay = library::PublicKey::from_bytes([7; 32]);
        row.view.id = SessionAt::remote(relay, id());
        for name in ["laptop", library::LOCAL] {
            row.view.machine = Some(name.to_owned());
            assert_eq!(json_of(&row)["machine"], name);
        }
    }

    /// The largest row fits a message: a title and a command that go on
    /// are cut, and nothing else is as large.
    #[test]
    fn the_largest_row_fits_a_message() {
        let mut row = full();
        row.view.annotations.name = Name::new("\"".repeat(64));
        row.view.annotations.note = Note::new("\"".repeat(4096));
        row.detail.title = Some("\"".repeat(100_000));
        row.detail.command = "\\".repeat(100_000);
        let relay = library::PublicKey::from_bytes([1; 32]);
        row.view.id = SessionAt::remote(relay, id());
        row.view.machine = Some("\"".repeat(64));
        row.undeleted = Some("\"".repeat(100_000));
        row.read_only = Some(library::annotations::ReadOnly::Unsupported.to_string());
        let sent = row.row().json;
        assert!(
            sent.len() <= crate::socket::MESSAGE_MOST - 200,
            "{}",
            sent.len()
        );
        let sent: Value = serde_json::from_str(&sent).unwrap();
        for text in ["title", "command", "delete_error"] {
            assert!(sent[text].as_str().unwrap().ends_with('…'), "{text}");
        }
    }

    /// Each state's word is its name, in the order of the state table.
    #[test]
    fn every_state_has_its_word() {
        for state in SessionState::ALL {
            let joined = word(state).replace('_', "");
            assert_eq!(joined, format!("{state:?}").to_lowercase());
        }
    }

    /// The monitor's attention is a count of the rows that need it, and
    /// the rows keep the monitor's order. Its relays are told beside them.
    #[test]
    fn the_attention_is_a_count_and_the_rows_keep_their_order() {
        let mut other = bare();
        other.view.id = SessionAt::local("0d5c0000-0000-4000-8000-000000000000".parse().unwrap());
        let seen = Seen {
            starting: Some((2, 1)),
            incomplete: Some("cannot list sessions".to_owned()),
            rows: vec![full(), full(), other.clone()],
            links: links::Links::default(),
        };
        let shown = seen.shown();
        assert_eq!(shown.relays, links::Links::default().message());
        let monitor: Value = serde_json::from_str(&shown.monitor).unwrap();
        assert_eq!(monitor["attention"], 2);
        assert_eq!(monitor["starting"], json!({ "total": 2, "ready": 1 }));
        assert_eq!(monitor["discovery_error"], "cannot list sessions");
        let rows: Vec<_> = shown.rows.iter().map(|row| row.json.clone()).collect();
        assert_eq!(rows, [&full(), &full(), &other].map(|row| row.row().json));
    }

    /// N8, N11: notifications are told how a session stands, and its label
    /// as a toast about it has it: its machine first when that is another
    /// one, then its name when it has one, then its title or command.
    #[test]
    fn wpush_02_notifications_are_told_how_a_session_stands_and_its_toast_label() {
        let told = full().sighting();
        assert_eq!(told.session, LOCAL);
        assert_eq!(told.standing, Standing::NeedsAttention);
        assert_eq!(told.label, "api \u{2022} Build");
        let mut row = bare();
        row.view.status = "Running".to_owned();
        assert_eq!(row.sighting().label, "Build");
        assert_eq!(row.sighting().standing, Standing::Unreached);
        row.view.machine = Some(library::LOCAL.to_owned());
        assert_eq!(row.sighting().label, "Build");
        let mut remote = full();
        remote.view.id = SessionAt::remote(library::PublicKey::from_bytes([7; 32]), id());
        remote.view.machine = Some("laptop".to_owned());
        assert_eq!(remote.sighting().label, "laptop: api \u{2022} Build");
        assert_eq!(remote.sighting().session, reference(&remote.view.id));
        // A label that begins as its status does is still whole.
        remote.view.label = "Needs attention now".to_owned();
        remote.view.annotations = Annotations::default();
        remote.view.machine = None;
        assert_eq!(remote.sighting().label, "Needs attention now");
        for (state, needs_attention, standing) in [
            (SessionState::Succeeded, false, Standing::Succeeded),
            (SessionState::Succeeded, true, Standing::Succeeded),
            (SessionState::FailedExit, false, Standing::Failed),
            (SessionState::FailedSignal, true, Standing::Failed),
            (SessionState::NeedsAttention, true, Standing::NeedsAttention),
            (SessionState::Running, false, Standing::Unremarkable),
            (SessionState::Acknowledged, false, Standing::Acknowledged),
            (SessionState::Idle, false, Standing::Unremarkable),
            (SessionState::Disconnected, false, Standing::Unreached),
        ] {
            let mut row = full();
            row.view.state = state;
            row.detail.needs_attention = needs_attention;
            assert_eq!(row.sighting().standing, standing, "{state:?}");
        }
    }

    /// The web monitor's own connections are beside its monitor's.
    #[test]
    fn the_descriptors_are_the_monitors_and_the_connections() {
        let config = WebConfig::parse(b"").unwrap();
        let limits = &config.monitor().settings().limits;
        let monitor = library::descriptors_needed(limits);
        assert_eq!(descriptors(limits, 0), monitor);
        assert_eq!(descriptors(limits, 144), monitor + 144);
    }

    /// Session metadata in `home` that discovery can judge neither live nor
    /// ended, so its row is there and no client starts: nothing listens on
    /// its socket, and its daemon is this test's own process.
    pub(super) fn uncertain(home: &Path) {
        let pid = std::process::id();
        let started = climon2_platform::process::start_time(pid).unwrap().unwrap();
        let metadata: SessionMetadata = serde_json::from_value(json!({
            "format_version": 1, "session_id": LOCAL,
            "socket_path": home.join("absent.sock"), "daemon_pid": pid,
            "daemon_start_time": started, "command": "bash", "args": ["-l"],
            "cwd": home, "depth": 1, "created_at": "2026-11-28T10:00:00.000Z",
            "climon2_version": "0.1.0"
        }))
        .unwrap();
        let sessions = home.join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        fs::write(
            sessions.join(format!("{LOCAL}.pty")),
            metadata.to_json().unwrap(),
        )
        .unwrap();
    }

    /// A home of its own, which `prepare` filled, and its layout and
    /// executable home.
    pub(super) fn home(
        prepare: impl FnOnce(&Path),
    ) -> (climon2_test_home::TempHome, HomeLayout, ExecutableHome) {
        let folder = climon2_test_home::temp_home();
        let root = fs::canonicalize(folder.path()).unwrap();
        prepare(&root);
        let executables = root.join("executables");
        fs::create_dir_all(&executables).unwrap();
        let layout = HomeLayout::at(&root).unwrap();
        (folder, layout, ExecutableHome::new(&executables).unwrap())
    }

    /// A monitor on a home of its own, which `prepare` filled, as the
    /// library's thread starts it.
    pub(super) fn monitor(prepare: impl FnOnce(&Path)) -> (climon2_test_home::TempHome, Monitor) {
        let (folder, layout, executables) = home(prepare);
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        let config = WebConfig::parse(b"").unwrap();
        let mut monitor = Monitor::start(inputs(layout, executables, &config, dispatch)).unwrap();
        monitor.selects_nothing();
        (folder, monitor)
    }

    /// A library on a home of its own, its board, and that home.
    fn started(prepare: impl FnOnce(&Path)) -> (climon2_test_home::TempHome, Board, Library) {
        recalling(prepare, Remembered::default())
    }

    /// [`started`], told what the web monitor before it remembered.
    fn recalling(
        prepare: impl FnOnce(&Path),
        recalled: Remembered,
    ) -> (climon2_test_home::TempHome, Board, Library) {
        let (folder, layout, executables) = home(prepare);
        let board = Board::default();
        let config = WebConfig::parse(b"").unwrap();
        let library = Library::start(
            layout,
            executables,
            &config,
            (board.clone(), recalled),
            Notifier::silent(),
        );
        (folder, board, library.unwrap())
    }

    /// Waits until the one session of `board`'s monitor is listed.
    fn listed(board: &Board) {
        give_up::wait_for("the session to be listed", || {
            let newest = board.newest();
            let started = newest.monitor.contains("\"starting\":null");
            (started && !newest.rows.is_empty()).then_some(())
        });
    }

    /// WLIFE-03 (Y9, PS13): a library that is told what the web monitor
    /// before it remembered tells its monitor, and one that restarts in
    /// place says what its monitor remembers as it leaves. One that only
    /// stops gives nothing up, and one whose thread failed remembers
    /// nothing.
    #[test]
    fn wlife_03_a_library_that_restarts_says_what_its_monitor_remembers() {
        let remembered = || Remembered::of(vec![(LOCAL.to_owned(), 4)]);
        let (_folder, board, library) = recalling(uncertain, remembered());
        listed(&board);
        assert_eq!(library.restart(), (Verdict::Clean, remembered()));
        assert!(board.lines().restarting() && board.is_left());

        let (_folder, board, library) = recalling(uncertain, remembered());
        listed(&board);
        assert_eq!(library.stop(), Verdict::Clean);
        assert!(!board.lines().restarting());

        let library = Library {
            lines: Exchange::default(),
            thread: thread::spawn(|| panic!("the test's own")),
        };
        let failed = Verdict::FailStop("the monitor's thread failed".to_owned());
        assert_eq!(library.restart(), (failed, Remembered::default()));
    }

    /// ADR 0011: a thread of its own steps the monitor and puts each new
    /// state on the board, and one that says the same again is not put.
    /// Stopped, it leaves cleanly and says that nothing newer comes.
    #[test]
    fn the_monitors_thread_puts_what_it_lists_on_the_board() {
        let (_folder, board, library) = started(uncertain);
        let listed = give_up::wait_for("the session to be listed", || {
            let newest = board.newest();
            let started = newest.monitor.contains("\"starting\":null");
            (started && !newest.rows.is_empty()).then_some(newest)
        });
        let row: Value = serde_json::from_str(&listed.rows[0].json).unwrap();
        assert_eq!(row["session"], LOCAL);
        assert_eq!(row["command"], "bash -l");
        assert_eq!(row["state"], "unavailable");
        assert_eq!(row["delete"], "terminate");
        assert_eq!(row["annotate"], "Not connected");
        assert!(!board.is_left());
        assert_eq!(library.stop(), Verdict::Clean);
        assert!(board.is_left());
        assert!(
            Arc::ptr_eq(&listed, &board.newest()),
            "nothing else was put"
        );
    }

    /// WMSG-01: a web view can say `hello` as soon as the library has
    /// started, and is then told every state message, so the board has a
    /// `monitor` message before the thread's first step.
    #[test]
    fn wmsg_01_the_board_has_the_monitors_state_once_the_library_has_started() {
        let (_folder, board, library) = started(uncertain);
        let first = board.newest();
        assert_eq!(library.stop(), Verdict::Clean);
        let monitor: Value = serde_json::from_str(&first.monitor).expect("a state");
        assert_eq!(monitor["type"], "monitor");
    }

    /// A thread that failed proves nothing of its clients, so its verdict
    /// is a fail-stop, and the board says that nothing newer comes.
    #[test]
    fn a_thread_that_failed_is_a_fail_stop() {
        let board = Board::default();
        let left = Left(board.clone());
        let library = Library {
            lines: board.lines().clone(),
            thread: thread::spawn(move || {
                let _left = left;
                panic!("the test's own")
            }),
        };
        let failed = Verdict::FailStop("the monitor's thread failed".to_owned());
        assert_eq!(library.stop(), failed);
        assert!(board.is_left());
    }

    /// Outside a version folder there is no client library to load.
    #[test]
    fn a_web_monitor_outside_a_version_folder_has_no_executable_home() {
        let refused = executables().unwrap_err().to_string();
        let expected = "cannot find the climon2 executable home: ";
        assert!(refused.starts_with(expected), "{refused}");
    }
}
