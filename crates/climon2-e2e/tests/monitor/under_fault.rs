//! #2069: DRW-05, DRW-08 and TRM-04 at the Fault layer: what the monitor
//! shows of its drawers and its terminal view while a session's daemon is
//! slow, refuses, or is lost. The daemons are the stand-in ones of
//! `monitor.rs`, on this machine or behind a packaged relay, and for DRW-05
//! a real one whose answers [`Between`] holds back.
use super::support::{pair::RelayHome, remote};
use super::*;
use climon2_core::wire::{FrameLimit, read_frame, write_frame};
use climon2_test_term::look;
use std::{
    net::Shutdown,
    os::unix::net::{UnixListener, UnixStream},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Longer than any test here waits, so that no answer a test holds back
/// is given up.
const PATIENTLY: u32 = 600_000;

/// `monitor.limits` under which nothing a test holds back is given up.
fn patient() -> Value {
    json!({"deadlines": {
        "start_ms": PATIENTLY,
        "operation_ms": PATIENTLY,
        "kill_ms": PATIENTLY,
        "restoration_stall_ms": PATIENTLY,
        "delivery_stall_ms": PATIENTLY,
    }})
}

/// The daemon wire's frame types that only these tests name.
const RESIZE: u8 = 0x32;
const READY: u8 = 0x34;
const ACKNOWLEDGE: u8 = 0x36;
const RESTORATION_BEGIN: u8 = 0x48;
const RESTORATION_COMPLETE: u8 = 0x4a;

/// What [`Between`] has seen, and whether it holds restorations back.
#[derive(Default)]
struct Passed {
    /// The type of each frame passed on, either way, in order.
    frames: Vec<u8>,
    holding: bool,
    /// A Restoration complete waits for [`Between::release`].
    held: bool,
}

/// Stands between a real session's daemon and its clients: passes every
/// frame on, and between [`Between::hold`] and [`Between::release`] holds
/// each Restoration complete, with all that the daemon sends after it, as a
/// daemon does that is slow to finish a restoration.
struct Between {
    passed: Arc<(Mutex<Passed>, Condvar)>,
    stopped: Arc<AtomicBool>,
    socket: PathBuf,
    accepting: Option<thread::JoinHandle<()>>,
}

impl Between {
    /// Has the session `id` be reached through this from now on.
    fn start(package: &Package, id: &str) -> Self {
        let sessions = package.isolation.climon2_home().join("sessions");
        let metadata = sessions.join(format!("{id}.pty"));
        let mut told: Value = serde_json::from_slice(&fs::read(&metadata).unwrap()).unwrap();
        let daemon = PathBuf::from(told["socket_path"].as_str().unwrap());
        let socket = package.isolation.home().join("between.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        told["socket_path"] = json!(socket);
        let staged = metadata.with_extension("new");
        fs::write(&staged, told.to_string()).unwrap();
        fs::rename(staged, metadata).unwrap();

        let passed = Arc::<(Mutex<Passed>, Condvar)>::default();
        let stopped = Arc::<AtomicBool>::default();
        let (passing, stopping) = (passed.clone(), stopped.clone());
        // The drop wakes the blocked accept with a connection of its own.
        let accepting = thread::spawn(move || {
            for client in listener.incoming() {
                if stopping.load(Ordering::SeqCst) {
                    return;
                }
                let (Ok(client), Ok(daemon)) = (client, UnixStream::connect(&daemon)) else {
                    continue;
                };
                let ends = (client.try_clone().unwrap(), daemon.try_clone().unwrap());
                let requests = passing.clone();
                thread::spawn(move || pass(ends.0, ends.1, &requests));
                let records = passing.clone();
                thread::spawn(move || pass(daemon, client, &records));
            }
        });
        Self {
            passed,
            stopped,
            socket,
            accepting: Some(accepting),
        }
    }

    /// Holds the next Restoration complete back.
    fn hold(&self) {
        self.passed.0.lock().unwrap().holding = true;
    }

    /// Waits until a Restoration complete is held back.
    fn held(&self) {
        give_up::wait_for("a restoration held back", || {
            self.passed.0.lock().unwrap().held.then_some(())
        });
    }

    fn release(&self) {
        self.passed.0.lock().unwrap().holding = false;
        self.passed.1.notify_all();
    }

    /// The types of the frames passed on so far, in order.
    fn frames(&self) -> Vec<u8> {
        self.passed.0.lock().unwrap().frames.clone()
    }
}

/// Passes each frame `from` sends on `to` the other side until either
/// closes.
fn pass(mut from: UnixStream, mut to: UnixStream, passed: &(Mutex<Passed>, Condvar)) {
    let limit = FrameLimit::new(1_048_576).unwrap();
    while let Ok(Some(frame)) = read_frame(&mut from, limit) {
        let mut seen = passed.0.lock().unwrap();
        if frame.code() == RESTORATION_COMPLETE {
            seen.held = seen.holding;
            seen = passed.1.wait_while(seen, |seen| seen.holding).unwrap();
            seen.held = false;
        }
        seen.frames.push(frame.code());
        drop(seen);
        if write_frame(&mut to, &frame, limit).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Write);
}

impl Drop for Between {
    fn drop(&mut self) {
        self.release();
        self.stopped.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.socket);
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
        let _ = fs::remove_file(&self.socket);
    }
}

/// How many of `frames` are of type `code`.
fn count(frames: &[u8], code: u8) -> usize {
    frames.iter().filter(|frame| **frame == code).count()
}

/// DRW-05 (Fault: a delayed restoration), against a real daemon whose
/// restoration is held back: Alpha, selected, comes to need attention under
/// the large drawer, and a host resize there starts a restoration that does
/// not complete. Closing the drawer back to Alpha then leaves it Restoring
/// and needing attention, and the monitor asks for no acknowledgement: a
/// second resize, sent after the close, reaches the daemon with none before
/// it. Once the restoration completes, Alpha is acknowledged, after its Ready.
#[test]
fn drw_05_closing_the_large_drawer_acknowledges_only_once_a_delayed_restoration_is_ready() {
    let package = Package::new();
    without_first_run_toast(&package);
    limits_config(&package, patient());
    let alpha = kept(&package, &watched("Alpha"), "finish");
    let between = Between::start(&package, &alpha);
    let mut terminal = outer(&package, "c2 monitor");
    ready_at(&mut terminal, "Alpha", RUNNING, "29 120");
    terminal.send("\x07").unwrap();
    listed_with(&terminal, RUNNING, "Alpha");
    report_state(&package, "Alpha", "idle");
    listed_with(&terminal, ATTENTION, "Alpha");
    assert_eq!(count(&between.frames(), ACKNOWLEDGE), 0);

    between.hold();
    terminal.resize(ROWS - 1, COLS).unwrap();
    between.held();
    terminal.send(ESCAPE).unwrap();
    let restoring = session_top_row(
        usize::from(COLS),
        "Alpha",
        &[ATTENTION, "Restoring", SESSIONS_HINT],
    );
    top_row_is(&mut terminal, &restoring);
    let resizes = count(&between.frames(), RESIZE);
    terminal.resize(ROWS - 2, COLS).unwrap();
    give_up::wait_for("the second resize", || {
        (count(&between.frames(), RESIZE) > resizes).then_some(())
    });
    top_row_is(&mut terminal, &restoring);
    assert_eq!(count(&between.frames(), ACKNOWLEDGE), 0, "too early");

    between.release();
    ready_at(&mut terminal, "Alpha", ACKNOWLEDGED, "27 120");
    let frames = between.frames();
    let acknowledged = frames.iter().position(|code| *code == ACKNOWLEDGE).unwrap();
    let before = &frames[..acknowledged];
    let completed = before
        .iter()
        .rposition(|code| *code == RESTORATION_COMPLETE);
    let ready = before.iter().rposition(|code| *code == READY);
    assert!(completed < ready, "{frames:x?}");
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    finish_sessions(&package, "finish");
    package.assert_clean();
}

/// The lines `<name>NN` for each number in `numbers`.
fn lines(name: &str, numbers: std::ops::RangeInclusive<u32>) -> Vec<String> {
    numbers.map(|number| format!("{name}{number:02}")).collect()
}

/// The host rows of the session's canvas on `screen`, below the top row.
fn canvas(screen: &[String]) -> Vec<String> {
    let rows = screen[1..].iter();
    rows.map(|row| row.trim_end().to_owned()).collect()
}

/// Every frame the monitor has painted on `terminal`, whose size never
/// changed, as the host's whole screen once it was painted, each after the
/// number of bytes that ended it: the output replayed frame by frame. Each
/// frame begins by hiding the host cursor ([`frames_painted`]).
fn painted(terminal: &Terminal) -> Vec<(usize, Vec<String>)> {
    use climon2_vt::{Geometry, Limits, Model, Parser};
    let received = terminal.received();
    assert_eq!(terminal.received_total(), received.len() as u64, "all kept");
    let limits = Limits {
        bytes: 64 << 20,
        history_rows: 0,
        history_bytes: usize::MAX,
    };
    let cols = u16::try_from(terminal.cells(0).len()).unwrap();
    let rows = u16::try_from(terminal.screen().split('\n').count()).unwrap();
    let mut host = Model::new(Geometry::for_host(cols, rows).unwrap(), limits).unwrap();
    let mut parser = Parser::new();
    let hides = received.windows(6).enumerate();
    let begins = hides.filter_map(|(at, window)| (window == b"\x1b[?25l").then_some(at));
    let ends = begins.skip(1).chain([received.len()]);
    let mut from = 0;
    ends.map(|end| {
        host.feed(&mut parser, &received[from..end]).unwrap();
        from = end;
        (end, host.screen())
    })
    .collect()
}

/// A Restoration begin of period 1's restoration `restoration` at 120x29.
fn begin(restoration: u8) -> Act {
    Act::Send(
        RESTORATION_BEGIN,
        json!({
            "period": "1", "restoration_id": restoration.to_string(),
            "geometry": {"cols": 120, "rows": 29}, "last_screen": false,
        }),
    )
}

/// TRM-04 (Fault: a superseded and a partial restoration, history
/// replaced), against a fake daemon. Kept is restored to forty lines and
/// selected. A second restoration is delivered whole but for its
/// completion, then superseded by a third, delivered in halves and then
/// completed, whose lines are in part the first's. The monitor's title for
/// each step shows it has taken what came before. Of every frame written
/// to the host, each shows the first restoration whole or, from its
/// completion on, the third whole: never a line of the second, nor half of
/// the third. A fourth restoration, lost with its connection before it
/// completed, is never drawn either: the third stays, read-only. Scrolled
/// from its oldest row to its last, it then holds the third restoration's
/// lines alone, in order, with nothing before them.
#[test]
fn trm_04_a_superseded_or_partial_restoration_is_never_drawn_and_history_is_replaced() {
    let package = Package::new();
    without_first_run_toast(&package);
    let mut limits = patient();
    // The retry after the loss is an hour away.
    limits["retry"] = json!({"initial_ms": 3_600_000, "cap_ms": 3_600_000, "jitter_percent": 0});
    limits_config(&package, limits);
    let home = package.isolation.home();
    let old = lines("old", 1..=40);
    let new = [lines("old", 21..=40), lines("new", 1..=25)].concat();
    let halves = new.split_at(33);
    let fourth = lines("fourth", 1..=40);
    let stale = lines("stale", 1..=40);
    let titled = |title: &str| Act::Send(TITLE_CHANGED, json!({ "title": title }));
    let gate = |name: &str| Act::Await(home.join(name));
    let shown =
        |restoration: u8, lines: &[String]| display_of(restoration, lines.join("\r\n").as_bytes());
    let mut acts = restored_by_succession("Kept", old.join("\r\n").as_bytes());
    acts.extend([
        gate("supersede"),
        begin(2),
        shown(2, &stale),
        titled("Unfinished"),
        gate("newer"),
        begin(3),
        shown(3, halves.0),
        titled("Half"),
        gate("complete"),
        display_of(3, b"\r\n"),
        shown(3, halves.1),
        Act::Send(
            RESTORATION_COMPLETE,
            json!({"period": "1", "restoration_id": "3"}),
        ),
        titled("Whole"),
        gate("again"),
        begin(4),
        shown(4, &fourth),
        titled("Cut"),
        gate("drop"),
        Act::Close,
    ]);
    let ear = Ear::default();
    let created = "2099-01-01T00:00:00.000Z";
    let answer = Turns::answer(vec![acts, vec![Act::Unanswered]]);
    let fake = FakeDaemon::start(&package, LOST, created, answer, &ear);
    let mut terminal = outer(&package, "c2 monitor");
    listed_on_reopening(&mut terminal, "Unavailable", "Kept");
    enter_on(&mut terminal, "Kept");
    let pages = [&old, &new].map(|lines| lines[lines.len() - 29..].to_vec());
    let shows = |terminal: &Terminal, title: &str, page: &[String]| {
        whole_frame_shows(terminal, title, |screen| {
            let screen: Vec<_> = screen.lines().map(str::to_owned).collect();
            top_says(&screen[0], title) && canvas(&screen) == page
        });
    };
    shows(&terminal, "Kept ", &pages[0]);
    let from = terminal.received().len();
    for (gate, title, page) in [
        ("supersede", "Unfinished ", &pages[0]),
        ("newer", "Half ", &pages[0]),
        ("complete", "Whole ", &pages[1]),
    ] {
        fs::write(home.join(gate), b"").unwrap();
        shows(&terminal, title, page);
    }

    fs::write(home.join("again"), b"").unwrap();
    shows(&terminal, "Cut ", &pages[1]);
    fs::write(home.join("drop"), b"").unwrap();
    let reads = |terminal: &Terminal, what: &str, page: &[String]| {
        read_only_frame(terminal, ("Disconnected", READ_ONLY), what, |rows| {
            // The tab covers the canvas's first row, and the scroll bar its
            // last column.
            let bar = |cell: char| cell == ' ' || ('▁'..='█').contains(&cell);
            let below = rows[2..].iter().map(|row| row.trim_end_matches(bar));
            tabbed(rows, LOST_TAB) && below.eq(page[1..].iter())
        });
    };
    reads(&terminal, "the third restoration, read-only", &pages[1]);
    let until = terminal.received().len();
    // The history: the page from its oldest row, then the rows below it.
    terminal.send(WHEEL_UP.repeat(60)).unwrap();
    reads(&terminal, "the oldest row", &new[..29]);
    terminal.send(WHEEL_DOWN.repeat(16)).unwrap();
    reads(&terminal, "the newest row", &pages[1]);

    let frames = painted(&terminal);
    let mut replaced = false;
    let mut titles = std::collections::BTreeSet::new();
    for (end, screen) in &frames {
        let text = screen.join("\n");
        let undrawn = !text.contains("stale") && !text.contains("fourth");
        assert!(undrawn, "{text}");
        if replaced {
            assert!(!old[..20].iter().any(|line| text.contains(line)), "{text}");
        }
        if (from + 1..=until).contains(end) {
            let rows = canvas(screen);
            replaced |= rows[1..] == pages[1][1..];
            let page = &pages[usize::from(replaced)];
            let tab = text.contains(LOST_TAB);
            assert!(
                rows[1..] == page[1..] && (tab || rows[0] == page[0]),
                "{text}"
            );
            titles.extend(screen[0].split(' ').next().map(str::to_owned));
        }
    }
    for title in ["Unfinished", "Half", "Whole", "Cut"] {
        assert!(titles.contains(title), "no frame of {title}: {titles:?}");
    }
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);
    drop(fake);
    package.assert_clean();
}

/// Which form the sessions drawer beside the session has.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Form {
    Small,
    Collapsed,
}

/// Where the sessions a test deletes are.
enum Machine {
    Local(Box<Package>),
    /// On a packaged relay's machine, linked to this hub.
    Relayed(Box<Package>, Box<RelayHome>),
}

impl Machine {
    /// The package of the machine the sessions are on.
    fn sessions(&self) -> &Package {
        match self {
            Self::Local(package) => package,
            Self::Relayed(_, relay) => &relay.package,
        }
    }
}

/// The small or collapsed sessions drawer with the keys, over a host whose
/// small drawer is `columns` wide.
struct Beside {
    terminal: Terminal,
    form: Form,
    columns: usize,
    /// The rows' labels ([`named`]), top to bottom, as the small drawer
    /// listed them.
    labels: Vec<String>,
}

/// The first word of `row`'s label, which no width cuts here.
fn named(row: &look::SmallRow) -> String {
    let word = row.label.split_whitespace().next();
    word.unwrap_or_default().to_owned()
}

impl Beside {
    /// `terminal`'s drawer opened with `Ctrl+S`, in `form`, once it lists
    /// `count` rows, each session deleted here connected.
    fn opened(mut terminal: Terminal, form: Form, columns: usize, count: usize) -> Self {
        terminal.send("\x13").unwrap();
        let labels = whole_frame_found(&terminal, "every row", |screen| {
            let rows = look::small_rows(screen, columns);
            let ready = rows
                .iter()
                .filter(|row| row.status == "Unavailable")
                .count()
                == 2
                && rows.iter().any(|row| row.status == "Succeeded")
                && rows.iter().any(|row| row.selected);
            let labels = || rows.iter().map(named).collect();
            (rows.len() == count && ready).then(labels)
        });
        let mut beside = Self {
            terminal,
            form,
            columns,
            labels,
        };
        beside.folds();
        beside
    }

    /// Gives the open drawer the keys with `Ctrl+S`, which widens a
    /// collapsed one, and has it in its form again.
    fn takes_keys(&mut self) {
        self.terminal.send("\x13").unwrap();
        self.folds();
    }

    /// Has the small drawer, with the keys, in the form to test: a click on
    /// its mark collapses it and leaves it the keys.
    fn folds(&mut self) {
        let form = std::mem::replace(&mut self.form, Form::Small);
        self.has_keys();
        self.form = form;
        if form == Form::Collapsed {
            click(&mut self.terminal, 0, self.columns - 2);
            self.has_keys();
        }
    }

    /// Waits until a whole frame shows the drawer in its form, with the
    /// keys and no dialog: the small one at its full width, its mark where
    /// a click finds it, as it slides there from the collapsed one.
    fn has_keys(&self) {
        whole_frame_shows(&self.terminal, "the drawer with the keys", |screen| {
            let collapsed = look::blocks(screen).is_some();
            let mark = screen.chars().nth(self.columns - 2);
            let whole = collapsed || mark == Some('≪');
            whole
                && screen.contains("Keys go to the sessions drawer")
                && !screen.contains("Delete session")
                && collapsed == (self.form == Form::Collapsed)
        });
    }

    /// Where `label` is in the list.
    fn index(&self, label: &str) -> usize {
        self.labels.iter().position(|row| row == label).unwrap()
    }

    /// Waits until the drawer shows `status` for `label`: in words in the
    /// small one, by its letter in the collapsed one.
    fn shows(&self, label: &str, (status, letter): (&str, char)) {
        let index = self.index(label);
        let what = format!("{label} {status}");
        whole_frame_shows(&self.terminal, &what, |screen| match self.form {
            Form::Small => {
                let rows = look::small_rows(screen, self.columns);
                rows.len() == self.labels.len()
                    && rows[index].label == label
                    && rows[index].status == status
            }
            Form::Collapsed => {
                let blocks = look::blocks(screen).unwrap_or_default();
                blocks.len() == self.labels.len() && blocks[index].letter == letter
            }
        });
    }

    /// Moves the highlight to `label`: the arrows never wrap.
    fn highlight(&mut self, label: &str) {
        let down = "\x1b[B".repeat(self.index(label));
        let keys = "\x1b[A".repeat(self.labels.len()) + &down;
        self.terminal.send(keys).unwrap();
    }

    /// Asks to delete `label`, which the confirmation names, offering
    /// `offer`.
    fn ask(&mut self, label: &str, offer: &str) {
        self.highlight(label);
        self.terminal.send(DELETE).unwrap();
        asks_beside(&self.terminal, label, offer, CANCEL_FOCUSED);
    }

    /// Confirms the open confirmation of `label`; the keys are then the
    /// drawer's again.
    fn confirm(&mut self, label: &str, offer: &str) {
        self.terminal.send("\t").unwrap();
        asks_beside(&self.terminal, label, offer, &format!("[ {offer} ]"));
        self.terminal.send("\r").unwrap();
        self.has_keys();
    }

    /// Waits until `label`'s row is gone and the others stay; gives the
    /// place it had.
    fn removed(&mut self, label: &str) -> usize {
        let index = self.index(label);
        self.labels.remove(index);
        let left = self.labels.len();
        whole_frame_shows(&self.terminal, &format!("{label} removed"), |screen| {
            let rows = look::small_rows(screen, self.columns);
            match self.form {
                Form::Small => rows.iter().map(named).eq(self.labels.iter().cloned()),
                Form::Collapsed => look::blocks(screen).is_some_and(|rows| rows.len() == left),
            }
        });
        index
    }

    /// Checks every frame painted after the first `from` bytes, up to and
    /// with the first without the row just [`removed`](Self::removed) from
    /// `place`: until then the row there, and no other, shows `status`, its
    /// command's end included (ST-17, #2078).
    fn showed_until_gone(&self, from: usize, place: usize, (status, letter): (&str, char)) {
        let left = self.labels.len();
        let frames = painted(&self.terminal);
        let mut frames = frames.iter().filter(|(end, _)| *end > from);
        let gone = frames.any(|(_, screen)| {
            let screen = screen.join("\n");
            let shown: Vec<_> = match self.form {
                Form::Small => {
                    let rows = look::small_rows(&screen, self.columns);
                    rows.iter().map(|row| row.status == status).collect()
                }
                Form::Collapsed => {
                    let blocks = look::blocks(&screen).unwrap_or_default();
                    blocks.iter().map(|block| block.letter == letter).collect()
                }
            };
            let gone = shown.len() == left;
            assert!(gone || shown.len() == left + 1, "{screen}");
            let pending = (0..shown.len()).filter(|row| shown[*row]);
            let wanted = (!gone).then_some(place);
            assert!(pending.eq(wanted), "{status} in row {place}:\n{screen}");
            gone
        });
        assert!(gone, "no frame without the row");
    }
}

/// Waits until a whole frame shows the Delete confirmation for `label`
/// offering `offer`, with the button `focused` alone reversed.
fn asks_beside(terminal: &Terminal, label: &str, offer: &str, focused: &str) {
    let what = format!("{label}, {offer} asked, focused on {focused}");
    let buttons = format!("[ Cancel ] [ {offer} ]");
    whole_frame_shows(terminal, &what, |screen| {
        let rows: Vec<_> = screen.lines().collect();
        let titled = rows.iter().position(|row| row.contains(" Delete session "));
        let Some(at) = titled.filter(|at| rows.len() > at + 4) else {
            return false;
        };
        let Some((before, _)) = rows[at + 4].split_once(&buttons) else {
            return false;
        };
        let cells = terminal.cells(at + 4);
        let drawn = cells.iter().skip(before.chars().count());
        let drawn = drawn.take(buttons.chars().count());
        let reversed: String = drawn
            .filter(|cell| cell.rendition.inverse)
            .map(|cell| cell.text.as_str())
            .collect();
        rows[at + 1].contains(label) && reversed == focused
    });
}

const HELD_KILL: &str = "0d5c0000-0000-4000-8000-0000000000a1";
const LOST_KILL: &str = "0d5c0000-0000-4000-8000-0000000000a2";
const OVER: &str = "0d5c0000-0000-4000-8000-0000000000a3";
const UNAVAILABLE: (&str, char) = ("Unavailable", 'U');
const TERMINATING: (&str, char) = ("Terminating", 'T');
const REMOVING: (&str, char) = ("Removing", 'X');

/// DRW-08 (Fault), in `form`, with the sessions deleted on `machine`,
/// against fake daemons, a real session selected at first. Delete on Held
/// asks about it; Escape and a click outside the confirmation are Cancel,
/// send nothing and give the drawer the keys back. Confirmed, Held shows
/// Terminating while its Kill is unanswered, a second Delete on it opens
/// nothing, and once the Kill is refused it is back to its status and may
/// be asked about again. Lost, then selected, stays Terminating though its
/// Kill's connection is lost, and through its command's end until its
/// daemon answers the Leave, then goes. Over, whose command has ended,
/// shows Removing until its Leave is answered, then goes. The keys are the
/// drawer's after each answer, and each Kill was sent once.
fn deletes_beside_the_session(form: Form, machine: Machine) {
    let there = machine.sessions();
    let home = there.isolation.home();
    let refused = json!({
        "request_id": "$open", "outcome": "rejected", "result": null,
        "error": {"code": "invalid_state", "message": "refused by the fake"},
    });
    let refusing = vec![
        Act::Await(home.join("refuse")),
        Act::Send(RESPONSE, refused),
    ];
    let ends = |code: Value| {
        Act::Send(
            COMMAND_FINAL,
            json!({"command_result": code, "status": null}),
        )
    };
    let killed = json!({"kind": "signal", "number": 9, "name": "SIGKILL"});
    let lost = vec![
        Act::Await(home.join("final")),
        ends(killed),
        Act::HoldLeave(home.join("lost.leave")),
    ];
    let over = vec![ends(exited(0)), Act::HoldLeave(home.join("over.leave"))];
    let ear = Ear::default();
    let fakes = [
        (HELD_KILL, "Held", Vec::new(), refusing),
        (LOST_KILL, "Lost", lost, vec![Act::Close]),
        (OVER, "Over", over, Vec::new()),
    ]
    .map(|(id, title, after, kills)| {
        let answer = Turns::killing(vec![titled_turn(title, after)], kills);
        FakeDaemon::start(there, id, "2020-01-01T00:00:00.000Z", answer, &ear)
    });
    let (terminal, columns) = match &machine {
        Machine::Local(package) => {
            let terminal = outer(package, "c2 monitor");
            // Until it owns the host, `Ctrl+S` is the outer terminal's.
            whole_frame_shows(&terminal, "Other controlled", |screen| {
                look::names(screen, "Other") && look::header(screen).contains(CONTROLLING)
            });
            (terminal, 30)
        }
        Machine::Relayed(hub, _) => {
            let limits = json!({ "limits": patient() });
            let mut terminal = support::pair::framed_monitor_with(hub, limits);
            terminal.send(ESCAPE).unwrap();
            drawer_closed(&terminal);
            (terminal, support::pair::HUB_SMALL)
        }
    };
    let mut drawer = Beside::opened(terminal, form, columns, 4);

    drawer.ask("Held", TERMINATE);
    drawer.terminal.send(ESCAPE).unwrap();
    drawer.has_keys();
    drawer.ask("Held", TERMINATE);
    click(&mut drawer.terminal, 25, columns + 4);
    drawer.has_keys();
    drawer.shows("Held", UNAVAILABLE);
    assert_eq!(times_heard(&ear, HELD_KILL, Heard::Kill), 0);
    drawer.ask("Held", TERMINATE);
    drawer.confirm("Held", TERMINATE);
    drawer.shows("Held", TERMINATING);
    until_heard(&ear, HELD_KILL, Heard::Kill, 1);
    // Had this opened a confirmation, it would be Held's, not Lost's.
    drawer.terminal.send(DELETE).unwrap();
    drawer.ask("Lost", TERMINATE);
    drawer.terminal.send(ESCAPE).unwrap();
    drawer.has_keys();
    drawer.shows("Held", TERMINATING);
    fs::write(home.join("refuse"), b"").unwrap();
    drawer.shows("Held", UNAVAILABLE);
    drawer.ask("Held", TERMINATE);
    drawer.terminal.send(ESCAPE).unwrap();
    drawer.has_keys();

    drawer.highlight("Lost");
    drawer.terminal.send("\r").unwrap();
    whole_frame_shows(&drawer.terminal, "Lost selected", |screen| {
        look::names(screen, "Lost")
    });
    drawer.takes_keys();
    drawer.ask("Lost", TERMINATE);
    drawer.confirm("Lost", TERMINATE);
    until_heard(&ear, LOST_KILL, Heard::Kill, 1);
    whole_frame_shows(&drawer.terminal, "the Kill lost", |screen| {
        look::header(screen).contains("Termination not confirmed")
    });
    drawer.shows("Lost", TERMINATING);
    let from = drawer.terminal.received().len();
    fs::write(home.join("final"), b"").unwrap();
    until_heard(&ear, LOST_KILL, Heard::Request(LEAVE), 1);
    // The monitor knows of the end by now, and answers these keys with
    // frames that say so.
    drawer.ask("Held", TERMINATE);
    drawer.terminal.send(ESCAPE).unwrap();
    drawer.has_keys();
    fs::write(home.join("lost.leave"), b"").unwrap();
    let place = drawer.removed("Lost");
    drawer.showed_until_gone(from, place, TERMINATING);
    drawer.has_keys();

    drawer.ask("Over", REMOVE);
    drawer.confirm("Over", REMOVE);
    until_heard(&ear, OVER, Heard::Request(LEAVE), 1);
    drawer.shows("Over", REMOVING);
    fs::write(home.join("over.leave"), b"").unwrap();
    drawer.removed("Over");
    drawer.has_keys();
    drawer.shows("Held", UNAVAILABLE);

    let mut terminal = drawer.terminal;
    let kills = [HELD_KILL, LOST_KILL, OVER].map(|id| times_heard(&ear, id, Heard::Kill));
    assert_eq!(kills, [1, 1, 0]);
    match machine {
        Machine::Local(package) => {
            terminal.send("\x1dx").unwrap();
            support::assert_released(&package, &mut terminal, 0);
            drop(fakes);
            finish_sessions(&package, "finish");
            package.assert_clean();
        }
        Machine::Relayed(hub, relay) => {
            support::pair::leave(terminal);
            drop(fakes);
            remote::finish(&relay.package);
            relay.stopped();
            hub.assert_clean();
        }
    }
}

/// [`deletes_beside_the_session`] on this machine, whose monitor has
/// chrome on.
fn deletes_here(form: Form) {
    let package = Package::new();
    fs::write(
        preferences_file(&package),
        "version = 1\nfirst_run_hint_shown = true\n",
    )
    .unwrap();
    limits_config(&package, patient());
    kept(&package, &watched("Other"), "finish");
    deletes_beside_the_session(form, Machine::Local(Box::new(package)));
}

/// [`deletes_beside_the_session`] of a relay's sessions.
fn deletes_there(form: Form) {
    let (hub, relay) = remote::linked(&["yak"]);
    deletes_beside_the_session(form, Machine::Relayed(Box::new(hub), Box::new(relay)));
}

#[test]
fn drw_08_a_held_refused_or_lost_kill_shows_in_the_small_drawer() {
    deletes_here(Form::Small);
}

#[test]
fn drw_08_a_held_refused_or_lost_kill_shows_in_the_collapsed_drawer() {
    deletes_here(Form::Collapsed);
}

#[test]
fn drw_08_a_remote_sessions_held_refused_or_lost_kill_shows_in_the_small_drawer() {
    deletes_there(Form::Small);
}

#[test]
fn drw_08_a_remote_sessions_held_refused_or_lost_kill_shows_in_the_collapsed_drawer() {
    deletes_there(Form::Collapsed);
}
