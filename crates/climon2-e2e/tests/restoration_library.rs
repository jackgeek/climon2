//! Contract layer with a real session daemon (#1317): the monitor library,
//! started in this process on a packaged release's climon2 home, takes
//! control of a session, and a consumer asks it for restorations before,
//! while and after the session's program writes, and across a change of
//! size. The client library cuts the output into Displays of 61 bytes, so
//! joins fall inside sequences and characters. Each restoration is fed to a
//! fresh model of the virtual terminal crate, a copy, and each copy then
//! takes the presentation bytes the library's events bring. After every
//! step, every copy paints exactly what the library's own model paints:
//! cells, colours, history, cursor and modes, with nothing lost or repeated
//! at any join. The library's model is read through the view it lends its
//! consumer, never through the copies' code.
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
    Action, Canvas, Choice, Clock, Consumer, Control, Drive, Event, Inputs, Monitor, Presence,
    Restoration, SessionAt, System, Verdict,
    toast::{Timings, Toast},
};
use climon2_test_term::{Terminal, controlled_bash, give_up::wait_for};
use climon2_vt::{
    Geometry, Limits, Model, Parser,
    view::{self, Content, Cursor, Modes, Rows, Screen, View},
};
use std::{
    cell::Cell,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use support::{
    Package, detach,
    library::{self, alone},
    type_until,
};

/// The program the session runs: each line it reads has it write
/// [`LINES`] numbered lines in changing colours and renditions, now and then
/// from the alternate screen, with the cursor moved and hidden, and then
/// that the batch is done. It ends at the end of its input. It never
/// pauses, so the test alone says when it writes.
const WRITER: &str = r#"stty -echo
printf 'READY\r\n'
batch=0
while read -r word; do
  if [ "$word" = probe ]; then printf 'TAKES-KEYS\r\n'; continue; fi
  batch=$((batch+1))
  i=0
  while [ $i -lt 150 ]; do
    i=$((i+1))
    printf '\033[3%dmline %d \033[1;4%dmbold\033[0m \033[4munder\033[0m e\314\201\344\270\200\r\n' $((i%8)) $i $(((i+3)%8))
    if [ $((i%50)) = 0 ]; then printf '\033[?1049h\033[2J\033[3;3Halternate %d\033[?1049l' $i; fi
    if [ $((i%70)) = 0 ]; then printf '\033[?25l\033[5;20Hplaced %d\033[?25h\033[24;1H' $i; fi
    if [ $((i%90)) = 0 ]; then printf '\033[4 q\033[?1h'; fi
  done
  printf 'DONE %d' $batch
done
"#;

/// The lines [`WRITER`] writes in a batch.
const LINES: usize = 150;

/// The batches the session writes, and the one the consumer's size changes
/// in.
const BATCHES: usize = 4;
const RESIZED: usize = 3;

/// The size the consumer gives its sessions, and the one it changes to.
const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };
const LARGER: TerminalSize = TerminalSize {
    cols: 100,
    rows: 30,
};

/// The monitor's configuration: patient with a loaded machine, and with a
/// Display so small that the client library cuts the session's output
/// inside its sequences and characters.
const CONFIG: &str = "\
[monitor.limits]
transfer.chunk_bytes = 61
[monitor.limits.deadlines]
load_ms = 60000
start_ms = 60000
operation_ms = 60000
restoration_stall_ms = 60000
delivery_stall_ms = 60000
";

/// A restoration is asked for once in this many steps.
const EVERY: usize = 7;

/// A consumer with room for its size that views the selected session.
struct Viewing(TerminalSize);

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
        Some(self.0)
    }

    fn fits(&self, _: &Toast) -> bool {
        true
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
    }
}

/// A clock that stands still: no deadline of the monitor library passes
/// while the test runs, however slowly the machine runs it. The client
/// library it loads into this process has a clock of its own, which stands
/// still as each test runs [`alone`] (#2461).
struct Standing(Instant, SystemTime);

impl Clock for Standing {
    fn now(&self) -> Instant {
        self.0
    }

    fn wall(&self) -> SystemTime {
        self.1
    }
}

/// The clock the consumer steps by: every reading moves it a millisecond,
/// so a step's quantum ends after a few Displays however fast the machine
/// is, and the next restoration is asked for between two of them.
struct Ticking {
    began: Instant,
    readings: Cell<u64>,
}

impl Clock for Ticking {
    fn now(&self) -> Instant {
        self.readings.set(self.readings.get() + 1);
        self.began + Duration::from_millis(self.readings.get())
    }

    fn wall(&self) -> SystemTime {
        System.wall()
    }
}

/// Everything a monitor paints from: which screen, its cells, the history
/// beneath a normal screen, the cursor and the modes.
#[derive(Debug, PartialEq)]
struct Painted<'a> {
    alternate: bool,
    screen: Vec<Vec<view::Cell<'a>>>,
    history: Vec<Vec<view::Cell<'a>>>,
    cursor: Cursor,
    modes: Modes,
}

fn cells(rows: Rows<'_>) -> Vec<Vec<view::Cell<'_>>> {
    rows.iter().map(|row| row.cells().collect()).collect()
}

fn painted<'a>(view: &View<'a>) -> Painted<'a> {
    let (alternate, screen, history) = match view.screen() {
        Screen::Normal { rows, history } => (false, cells(rows), cells(history.rows)),
        Screen::Alternate { rows } => (true, cells(rows), Vec::new()),
    };
    Painted {
        alternate,
        screen,
        history,
        cursor: view.cursor(),
        modes: view.modes(),
    }
}

/// A consumer's copy of the model: a fresh model of the restoration's size
/// fed it, with room for more history than the library keeps.
fn copied(restoration: &Restoration) -> Model {
    let size = Geometry::for_host(restoration.cols, restoration.rows).unwrap();
    let limits = Limits {
        bytes: 1 << 30,
        history_rows: 100_000,
    };
    let mut copy = Model::new(size, limits).unwrap();
    copy.feed(&mut Parser::new(), &restoration.bytes).unwrap();
    copy
}

/// The monitor library on `package`'s climon2 home, loading the release's
/// client library from its executable home, its own clocks standing still.
fn started(package: &Package, clock: &Arc<Standing>) -> Monitor {
    let root = package.isolation.climon2_home();
    let executables = ExecutableHome::new(&package.executable_home()).unwrap();
    let filter = Filter::parse("info").unwrap();
    let home = HomeLayout::at(&root).unwrap();
    Monitor::start(Inputs {
        transports: climon2_monitor::Transports::installed(&package.executable_home(), &home),
        home,
        load: library::loader(executables),
        config: MonitorConfig::parse(CONFIG.as_bytes()).unwrap(),
        own: None,
        filter: "info".to_owned(),
        dispatch: dispatch(CappedWriter::new(std::io::sink()), filter),
        link_clock: clock.clone(),
        look_clock: clock.clone(),
        schedule_clock: clock.clone(),
        shutdown_clock: clock.clone(),
        toasts: Timings::default(),
    })
    .unwrap()
}

/// What `look` makes of what the selected session's canvas paints, while
/// it shows its live model.
fn shown<T>(monitor: &Monitor, look: impl FnOnce(Option<&Painted<'_>>) -> T) -> T {
    let rows = monitor.rows();
    let session = monitor.session(&rows);
    let painted = session.and_then(|session| match session.canvas {
        Canvas::View(view) => Some(painted(&view)),
        _ => None,
    });
    look(painted.as_ref())
}

/// Whether the selected session shows the placeholder of a session this
/// monitor does not control.
fn placeholder(monitor: &Monitor) -> bool {
    let rows = monitor.rows();
    let session = monitor.session(&rows);
    session.is_some_and(|session| matches!(session.canvas, Canvas::TakeControlScreen(_)))
}

/// Whether the session's model shows `text` on its screen.
fn says(monitor: &Monitor, text: &str) -> bool {
    shown(monitor, |painted| {
        painted.is_some_and(|painted| {
            painted.screen.iter().any(|row| {
                let line: String = row
                    .iter()
                    .filter_map(|cell| match cell.content {
                        Content::Narrow(glyph) | Content::Wide(glyph) => Some(glyph.character),
                        Content::Spacer => None,
                    })
                    .collect();
                line.contains(text)
            })
        })
    })
}

/// The copies a consumer keeps, each from its own restoration, and what
/// was asked of them.
#[derive(Default)]
struct Copies {
    live: Vec<Model>,
    /// The size of each restoration asked for.
    sizes: Vec<(u16, u16)>,
    fed: usize,
    superseded: usize,
}

impl Copies {
    /// Feeds every copy the presentation `events` bring `id`, in order;
    /// a superseded copy is given up.
    fn hear(&mut self, events: &[Event], id: &SessionAt) {
        for event in events {
            match event {
                Event::Presentation(of, bytes) if of == id => {
                    for copy in &mut self.live {
                        copy.feed(&mut Parser::new(), bytes).unwrap();
                    }
                    self.fed += bytes.len() * self.live.len();
                }
                Event::Superseded(of) if of == id => {
                    self.superseded += 1;
                    self.live.clear();
                }
                _ => {}
            }
        }
    }

    /// A new copy from a restoration of `id`, the newest four kept.
    fn restore(&mut self, monitor: &mut Monitor, id: &SessionAt) {
        let restoration = monitor.restoration(id, usize::MAX).unwrap();
        self.sizes.push((restoration.cols, restoration.rows));
        assert!(!restoration.older_omitted, "no history is ever given up");
        self.live.push(copied(&restoration));
        if self.live.len() > 4 {
            self.live.remove(0);
        }
    }

    /// Every copy paints what `monitor`'s model paints.
    fn assert_equal(&self, monitor: &Monitor, step: usize) {
        shown(monitor, |model| {
            let model = model.expect("the live model");
            for (index, copy) in self.live.iter().enumerate() {
                let view = copy.view();
                assert!(
                    painted(&view) == *model,
                    "step {step}, copy {index} of {}: {:#?}\nis not\n{model:#?}",
                    self.live.len(),
                    painted(&view)
                );
            }
        });
    }
}

/// The monitor, its consumer and that consumer's copies of the one
/// session.
struct Watching {
    monitor: Monitor,
    clock: Ticking,
    viewing: Viewing,
    id: SessionAt,
    copies: Copies,
    steps: usize,
}

impl Watching {
    fn act(&mut self, action: Action) {
        let events = self.monitor.act(action, self.clock.now(), &self.viewing);
        self.copies.hear(&events, &self.id);
    }

    /// One round of the consumer: a step and a painted frame, whose events
    /// its copies hear.
    fn round(&mut self) {
        self.steps += 1;
        let mut events = self.monitor.step(&self.clock, &self.viewing);
        self.monitor.frame(self.clock.now(), &self.viewing);
        events.extend(self.monitor.painted(&self.viewing));
        self.copies.hear(&events, &self.id);
    }

    /// [`Watching::round`], after which every copy paints what the model
    /// paints, and so does a new one, asked for every [`EVERY`] rounds or
    /// once the others were superseded.
    fn compared(&mut self) {
        self.round();
        self.copies.assert_equal(&self.monitor, self.steps);
        if self.steps.is_multiple_of(EVERY) || self.copies.live.is_empty() {
            self.copies.restore(&mut self.monitor, &self.id);
            self.copies.assert_equal(&self.monitor, self.steps);
        }
    }

    /// Whether the monitor takes input for the session.
    fn taking(&self) -> bool {
        self.monitor.taking(&self.viewing).is_some()
    }

    /// Whether the session's command has ended.
    fn ended(&self) -> bool {
        let rows = self.monitor.rows();
        let session = self.monitor.session(&rows);
        session.is_some_and(|session| session.control == Control::Ended.label())
    }

    /// Types `bytes`, once the monitor takes input.
    fn types(&mut self, bytes: &[u8]) {
        wait_for("the monitor to take input", || {
            self.compared();
            self.taking().then_some(())
        });
        self.act(Action::Drive(Drive::Input(bytes.to_vec())));
    }
}

/// The monitor on `package`'s climon2 home, controlling its one session.
fn controlling(package: &Package) -> Watching {
    let standing = Arc::new(Standing(System.now(), System.wall()));
    let clock = Ticking {
        began: standing.now(),
        readings: Cell::new(0),
    };
    let viewing = Viewing(SIZE);
    let mut monitor = started(package, &standing);
    let row = wait_for("the session's row", || {
        monitor.step(&clock, &viewing);
        monitor.rows().into_iter().next()
    });
    let mut watching = Watching {
        monitor,
        clock,
        viewing,
        id: row.id.clone(),
        copies: Copies::default(),
        steps: 0,
    };
    watching.act(Action::Choose(Choice::Select(row.id)));
    wait_for("control of the session", || {
        watching.round();
        // Its client may open after the selection: control is taken once
        // the placeholder offers it.
        if placeholder(&watching.monitor) {
            watching.act(Action::Drive(Drive::TakeControl));
        }
        watching.taking().then_some(())
    });
    watching
}

/// Shuts the monitor down and waits until it has left its session.
fn leave(watching: Watching) {
    let Watching {
        mut monitor, clock, ..
    } = watching;
    let standing = clock.began;
    monitor.shut_down();
    wait_for("the monitor to leave", || {
        monitor.waited();
        monitor.waiting(standing).is_none().then_some(())
    });
    assert_eq!(monitor.left(), Verdict::Clean);
}

#[test]
fn copies_fed_restorations_and_then_the_presentation_paint_what_the_model_paints() {
    if !alone("copies_fed_restorations_and_then_the_presentation_paint_what_the_model_paints") {
        return;
    }
    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::new();
    let mut command = package.command("c2");
    command.arg("exec");
    command.arg(&bash);
    command.args(["--noprofile", "--norc", "-c", WRITER]);
    let mut session = Terminal::spawn(command, SIZE.rows, SIZE.cols).unwrap();
    session.wait_for_text("READY").unwrap();
    type_until(&mut session, "probe\n", "TAKES-KEYS");
    let id = package.metadata().session_id.to_string();
    detach(&mut session, &id);
    drop(session);

    let mut watching = controlling(&package);
    for batch in 1..=BATCHES {
        // One copy is made with none of the batch written, others as it
        // is, and the last batch's outlive it.
        watching.types(b"\r");
        if batch == RESIZED {
            watching.viewing = Viewing(LARGER);
            watching.act(Action::Drive(Drive::Resize));
        }
        let done = format!("DONE {batch}");
        wait_for("the session to write its batch", || {
            watching.compared();
            says(&watching.monitor, &done).then_some(())
        });
    }
    let copies = &watching.copies;
    assert!(copies.fed > LINES, "{} bytes fed to copies", copies.fed);
    assert!(copies.superseded > 0, "the resize replaced the model");
    let (first, last) = (copies.sizes.first(), copies.sizes.last());
    assert_eq!(first, Some(&(SIZE.cols, SIZE.rows)));
    assert_eq!(last, Some(&(LARGER.cols, LARGER.rows)));

    // The command ends: its frozen view is restored as the live one was.
    watching.types(b"\x04");
    wait_for("the command to end", || {
        watching.compared();
        watching.ended().then_some(())
    });
    watching.copies.restore(&mut watching.monitor, &watching.id);
    watching
        .copies
        .assert_equal(&watching.monitor, watching.steps);

    leave(watching);
    package.assert_clean();
}

/// A program that appends every byte it receives to `$HOME/got`, keeps its
/// size in `$HOME/size` and ends once `$HOME/finish` exists.
const RECORDER: &str = r#"stty raw -echo
cat </dev/tty >"$HOME/got" &
until [ -e "$HOME/finish" ]; do
  stty size >"$HOME/size.new" && mv "$HOME/size.new" "$HOME/size"
  sleep 0.05
done
kill $!"#;

/// CTL-05 (Contract, #1919): a key typed before the monitor hears of the
/// restoration a resize brings, one typed while that restoration is on its
/// way and one typed once it takes input reach the session in order, each
/// once. The test alone steps the monitor, so each key is typed in its
/// window however slow the machine: the session has its new size before the
/// monitor hears anything of it, and no frame is painted before the monitor
/// has heard the restoration begin.
#[test]
fn keys_typed_around_a_resize_reach_the_session_in_order_and_once() {
    if !alone("keys_typed_around_a_resize_reach_the_session_in_order_and_once") {
        return;
    }
    let package = Package::new();
    let home = package.isolation.home().to_owned();
    let read = |name: &str| std::fs::read(home.join(name)).unwrap_or_default();
    let args = ["exec", "--detached", "/bin/bash", "-c", RECORDER];
    let output = support::scripted_to(&package, "c2", &args, std::process::Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");

    let mut watching = controlling(&package);
    let first = format!("{} {}\n", SIZE.rows, SIZE.cols);
    wait_for("the session's first size", || {
        watching.round();
        (read("size") == first.as_bytes() && watching.taking()).then_some(())
    });
    let before = watching.monitor.authority();
    watching.viewing = Viewing(LARGER);
    watching.act(Action::Drive(Drive::Resize));
    let resized = format!("{} {}\n", LARGER.rows, LARGER.cols);
    wait_for("the session's new size", || {
        (read("size") == resized.as_bytes()).then_some(())
    });
    assert_eq!(watching.monitor.authority(), before);
    watching.act(Action::Drive(Drive::Input(b"a".to_vec())));

    wait_for("the restoration to begin", || {
        watching.monitor.step(&watching.clock, &watching.viewing);
        (watching.monitor.authority() != before).then_some(())
    });
    assert!(!watching.taking(), "the restoration is not painted");
    watching.act(Action::Drive(Drive::Input(b"b".to_vec())));

    watching.types(b"c");
    wait_for("the last key", || {
        watching.round();
        read("got").ends_with(b"c").then_some(())
    });
    assert_eq!(read("got").escape_ascii().to_string(), "abc");
    std::fs::write(home.join("finish"), b"").unwrap();
    wait_for("the command to end", || {
        watching.round();
        watching.ended().then_some(())
    });
    leave(watching);
    package.assert_clean();
}
