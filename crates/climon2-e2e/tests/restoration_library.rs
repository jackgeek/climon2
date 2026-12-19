//! Contract layer with a real session daemon (#1317): the monitor library,
//! started in this process on a packaged release's climon2 home, takes
//! control of a session whose program writes throughout, and a consumer
//! asks it for restorations while it does. Each restoration is fed to a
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
    Action, Canvas, Choice, Clock, Consumer, Drive, Event, Inputs, Monitor, Presence, Restoration,
    SessionAt, System, Verdict, load,
    toast::{Timings, Toast},
};
use climon2_test_term::{Terminal, controlled_bash, give_up::wait_for};
use climon2_vt::{
    Geometry, Limits, Model, Parser,
    view::{Cell, Content, Cursor, Modes, Rows, Screen, View},
};
use std::{
    fs,
    sync::Arc,
    time::{Instant, SystemTime},
};
use support::{Package, TIMEOUT, detach};

/// The program the session runs: it says it is ready, waits for the `go`
/// file, then writes a numbered line at a time in changing colours and
/// renditions, now and then from the alternate screen, with the cursor
/// moved and hidden, until it has written `DONE`. It waits for the `end`
/// file before it exits. Its pauses are its own, so that it is still
/// writing while the test asks for restorations; the test never waits on
/// them.
const WRITER: &str = r#"printf 'READY\r\n'
until [ -e go ]; do sleep 0.05; done
i=0
while [ $i -lt 400 ]; do
  i=$((i+1))
  printf '\033[3%dmline %d \033[1;4%dmbold\033[0m \033[4munder\033[0m\r\n' $((i%8)) $i $(((i+3)%8))
  if [ $((i%50)) = 0 ]; then printf '\033[?1049h\033[2J\033[3;3Halternate %d\033[?1049l' $i; fi
  if [ $((i%70)) = 0 ]; then printf '\033[?25l\033[5;20Hplaced %d\033[?25h\033[24;1H' $i; fi
  if [ $((i%90)) = 0 ]; then printf '\033[4 q\033[?1h'; fi
  sleep 0.005
done
printf 'DONE'
until [ -e end ]; do sleep 0.05; done
"#;

/// The size the consumer gives its sessions.
const COLS: u16 = 80;
const ROWS: u16 = 24;

/// A restoration is asked for once in this many steps.
const EVERY: usize = 7;

/// A consumer with room for 80 by 24 that views the selected session.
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
        Some(TerminalSize {
            cols: COLS,
            rows: ROWS,
        })
    }

    fn fits(&self, _: &Toast) -> bool {
        true
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        false
    }
}

/// A clock that stands still: no deadline of the library passes while the
/// test runs, however slowly the machine runs it.
struct Standing(Instant, SystemTime);

impl Clock for Standing {
    fn now(&self) -> Instant {
        self.0
    }

    fn wall(&self) -> SystemTime {
        self.1
    }
}

/// Everything a monitor paints from: which screen, its cells, the history
/// beneath a normal screen, the cursor and the modes.
#[derive(Debug, PartialEq)]
struct Painted<'a> {
    alternate: bool,
    screen: Vec<Vec<Cell<'a>>>,
    history: Vec<Vec<Cell<'a>>>,
    cursor: Cursor,
    modes: Modes,
}

fn cells(rows: Rows<'_>) -> Vec<Vec<Cell<'_>>> {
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
/// client library from its executable home, patient with a loaded machine.
fn started(package: &Package) -> Monitor {
    let root = package.isolation.climon2_home();
    let executables = ExecutableHome::new(&package.executable_home()).unwrap();
    let patient = "monitor.limits.deadlines = { load_ms = 60000, start_ms = 60000, \
                   operation_ms = 60000, restoration_stall_ms = 60000, \
                   delivery_stall_ms = 60000 }";
    let filter = Filter::parse("info").unwrap();
    Monitor::start(Inputs {
        home: HomeLayout::at(&root).unwrap(),
        load: load::loader(executables),
        config: MonitorConfig::parse(patient.as_bytes()).unwrap(),
        own: None,
        filter: "info".to_owned(),
        dispatch: dispatch(CappedWriter::new(std::io::sink()), filter),
        link_clock: Arc::new(System),
        look_clock: Arc::new(System),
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
    session.is_some_and(|session| matches!(session.canvas, Canvas::Placeholder(_)))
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
    restorations: usize,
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
        assert_eq!((restoration.cols, restoration.rows), (COLS, ROWS));
        assert!(!restoration.older_omitted, "no history is ever given up");
        self.live.push(copied(&restoration));
        if self.live.len() > 4 {
            self.live.remove(0);
        }
        self.restorations += 1;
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

#[test]
fn copies_fed_restorations_and_then_the_presentation_paint_what_the_model_paints() {
    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::new();
    let mut command = package.command("c2");
    command.arg("exec");
    command.arg(&bash);
    command.args(["--noprofile", "--norc", "-c", WRITER]);
    let mut session = Terminal::spawn(command, ROWS, COLS).unwrap();
    session.wait_for_text("READY", TIMEOUT).unwrap();
    let id = package.metadata().session_id.to_string();
    detach(&mut session, &id);
    drop(session);

    let clock = Standing(System.now(), System.wall());
    let mut monitor = started(&package);
    let row = wait_for("the session's row", || {
        monitor.step(&clock, &Viewing);
        monitor.rows().into_iter().next()
    });
    let id = row.id;
    let select = Action::Choose(Choice::Select(id.clone()));
    monitor.act(select, clock.now(), &Viewing);
    wait_for("control of the session", || {
        monitor.step(&clock, &Viewing);
        monitor.frame(clock.now(), &Viewing);
        monitor.painted(&Viewing);
        // Its client may open after the selection: control is taken once
        // the placeholder offers it.
        if placeholder(&monitor) {
            let take = Action::Drive(Drive::TakeControl);
            monitor.act(take, clock.now(), &Viewing);
        }
        monitor.taking(&Viewing).map(|_| ())
    });

    let mut copies = Copies::default();
    copies.restore(&mut monitor, &id);
    copies.assert_equal(&monitor, 0);
    fs::write(package.isolation.home().join("go"), b"").unwrap();
    let mut step = 0;
    wait_for("the session to write DONE", || {
        step += 1;
        let mut events = monitor.step(&clock, &Viewing);
        monitor.frame(clock.now(), &Viewing);
        events.extend(monitor.painted(&Viewing));
        copies.hear(&events, &id);
        copies.assert_equal(&monitor, step);
        if step % EVERY == 0 || copies.live.is_empty() {
            copies.restore(&mut monitor, &id);
            copies.assert_equal(&monitor, step);
        }
        says(&monitor, "DONE").then_some(())
    });
    assert!(
        copies.restorations >= 3,
        "{} restorations",
        copies.restorations
    );
    assert!(copies.fed > 0, "no presentation reached a copy");
    assert_eq!(copies.superseded, 0, "nothing replaced the model");

    fs::write(package.isolation.home().join("end"), b"").unwrap();
    monitor.shut_down();
    wait_for("the monitor to leave", || {
        monitor.waited();
        monitor.waiting(clock.now()).is_none().then_some(())
    });
    assert_eq!(monitor.left(), Verdict::Clean);
    package.assert_clean();
}
