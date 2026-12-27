//! The web monitor's measurements (#1430, WMEAS-01 to WMEAS-03): one
//! `c2 web` of the candidate at the default limits. Its memory is measured
//! with web views of the packaged suites' browser stand-in, which is no
//! browser and costs little, and the delays with a real one (`page`).

#[path = "page.rs"]
mod page;

use super::{
    Bench, Fleet, Measured, NO_COLOURS, Probes, SETUP,
    candidate::User,
    connected, host, options,
    qualify::unseen,
    sampler::{Sampler, Watched},
};
use crate::harness::within::Within;
use crate::{
    matrix::{Case, Population, Scenario},
    report::{Mode, Run},
    sample,
    web::{self, Viewer, Views, Web, pairing_code},
};
use climon2_test_term::{
    Terminal,
    browser_pairing::{Browser, dialog_reads_keys},
    browser_signin::{CLOSE, Frame, Heard, Socket, TEXT},
    web::{State, state_file, taken_port},
};
use serde_json::json;
use std::{
    any::Any,
    fs, io,
    net::SocketAddr,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// The web views beside which the web monitor still has room for the
/// terminal monitor's sessions (resolution #1134, item 7).
const BESIDE: u32 = 3;
/// The terminal of `c2 web` and `c2 web pair`.
const ROWS: u16 = 30;
const COLS: u16 = 120;

/// `c2 web` in a terminal of its own; ended when dropped.
struct Serving {
    terminal: Terminal,
    address: SocketAddr,
}

impl Serving {
    /// Starts it on a free port, and waits until its state file names it.
    fn start(user: &User) -> io::Result<Self> {
        let port = taken_port().0;
        let args = ["web", "--port", &port.to_string()];
        let serving = Self {
            terminal: terminal(user, &args)?,
            address: SocketAddr::from(([127, 0, 0, 1], port)),
        };
        let file = state_file(&user.climon2_home());
        let served = || {
            let state = State::parse(&fs::read_to_string(&file).ok()?)?;
            (i32::try_from(state.pid) == Ok(serving.pid())).then_some(())
        };
        eventually(served).ok_or_else(|| {
            let screen = serving.terminal.screen();
            io::Error::other(format!("c2 web did not start:\n{screen}"))
        })?;
        Ok(serving)
    }

    fn pid(&self) -> i32 {
        host::client(&self.terminal)
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        host::end_all(&self.terminal);
    }
}

fn terminal(user: &User, args: &[&str]) -> io::Result<Terminal> {
    let command = user.terminal_command(args);
    Terminal::spawn_with(command, ROWS, COLS, options(NO_COLOURS))
}

/// What `look` finds within [`SETUP`].
fn eventually<T>(mut look: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + SETUP;
    loop {
        let found = look();
        if found.is_some() || Instant::now() >= deadline {
            return found;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Pairs a browser with the user's web monitor: `enter` has it enter the
/// code of a `c2 web pair`, and the terminal's user approves it.
fn pair(user: &User, enter: impl FnOnce(&str) -> io::Result<()>) -> io::Result<()> {
    let mut command = terminal(user, &["web", "pair"])?;
    enter(&offered(&mut command)?)?;
    approves(&mut command)?;
    approved(&mut command)
}

fn approved(command: &mut Terminal) -> io::Result<()> {
    let paired = command.wait_exit_within(SETUP)? == 0;
    let refused = || io::Error::other("c2 web pair did not pair the browser");
    paired.then_some(()).ok_or_else(refused)
}

/// The code that `command`, a `c2 web pair`, shows.
fn offered(command: &mut Terminal) -> io::Result<String> {
    command.wait_for_text_within("Waiting for the browser...", SETUP)?;
    let screen = command.screen();
    pairing_code(&screen).ok_or_else(|| io::Error::other(format!("no pairing code:\n{screen}")))
}

/// Approves the browser in the dialog of `command`.
fn approves(command: &mut Terminal) -> io::Result<()> {
    command.wait_for_text_within("[> Cancel <]", SETUP)?;
    dialog_reads_keys(command);
    command.send("\t")?;
    command.wait_for_text_within("[> Approve <]", SETUP)?;
    command.send("\r")
}

/// A web view of a browser stand-in, which a thread reads for as long as it
/// is connected.
struct View {
    viewer: Arc<Mutex<Viewer>>,
    reader: JoinHandle<()>,
}

impl View {
    /// Page `number` of `browser`, `size` columns by rows, connects and asks
    /// for `session`, if one is given.
    fn connect(
        browser: &Browser,
        number: usize,
        (columns, rows): (u16, u16),
        session: Option<&str>,
    ) -> Self {
        let hello = json!({
            "type": "hello", "opened": "user", "page": format!("{number:032x}"),
            "session": null, "notification": null,
            "report": {
                "visible": true, "focused": true, "presence": "viewed",
                "size": { "columns": columns, "rows": rows }, "scrolled": false,
                "highlighted": null,
            },
        });
        let mut socket = browser.view_saying(&hello.to_string());
        if let Some(session) = session {
            let select = json!({ "type": "session_select", "id": 1, "session": session });
            socket.say(&select.to_string());
        }
        let viewer = Arc::new(Mutex::new(Viewer::default()));
        let watched = Arc::clone(&viewer);
        Self {
            viewer,
            reader: thread::spawn(move || reads(&mut socket, &watched)),
        }
    }

    fn viewer(&self) -> Viewer {
        *lock(&self.viewer)
    }

    /// Whether it is still connected and was shown a session `least` times.
    fn shows(&self, least: u32) -> bool {
        !self.reader.is_finished() && self.viewer().shows >= least
    }
}

fn lock(viewer: &Mutex<Viewer>) -> MutexGuard<'_, Viewer> {
    viewer.lock().expect("a viewer")
}

/// Reads `socket` as a page does, until the web monitor closes it.
fn reads(socket: &mut Socket, viewer: &Mutex<Viewer>) {
    while let Heard::Frame(Frame { kind, payload, .. }) = socket.hear() {
        let answer = lock(viewer).takes(kind, &payload);
        let taken = answer.is_none_or(|answer| socket.send(TEXT, answer.as_bytes()));
        if !taken || kind == CLOSE {
            return;
        }
    }
}

/// Has `browser` enter `code`, which then waits for the approval.
fn enters(browser: &Browser, code: &str) -> io::Result<()> {
    match browser.enter(code, "Measure")["result"].as_str() {
        Some("waiting") => Ok(()),
        result => Err(io::Error::other(format!(
            "the code was answered {result:?}"
        ))),
    }
}

/// Why something of the packaged suites' stand-ins gave up.
fn reason(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    let text = text.or_else(|| panic.downcast_ref::<&str>().copied());
    text.unwrap_or("a stand-in gave up").to_owned()
}

impl Bench {
    /// A web monitor's case, into `runs`. For the room beside web views the
    /// terminal monitor runs first, on as many sessions. The stand-ins panic
    /// where a test would fail; here that is a harness error, so that the
    /// report keeps the other cases.
    pub(super) fn web_case(&self, case: &Case, runs: &mut Vec<Run>) -> io::Result<()> {
        let measured = catch_unwind(AssertUnwindSafe(|| {
            if case.scenario == Scenario::WebRoom {
                runs.push(self.run(case, Mode::Monitor, None, NO_COLOURS)?);
            }
            let fleet = self.web_fleet(case)?;
            runs.push(self.run_of(case, Mode::Web, None, NO_COLOURS, fleet)?);
            Ok(())
        }));
        measured.unwrap_or_else(|panic| Err(io::Error::other(reason(&*panic))))
    }

    /// The sessions there are when the web monitor starts: none for the
    /// room, where the web views come first, and for the typing only the one
    /// that is typed in.
    fn web_fleet(&self, case: &Case) -> io::Result<Fleet> {
        let first = match case.scenario {
            Scenario::WebRoom => return self.no_sessions(),
            Scenario::WebTyping => 1,
            _ => case.population.offered(),
        };
        let population = Population::Sessions(first);
        self.fleet(
            &Case {
                population,
                ..*case
            },
            None,
        )
    }

    fn no_sessions(&self) -> io::Result<Fleet> {
        let baseline = unseen(&self.measure, User::new(&self.candidate, None)?)?;
        Ok(Fleet::of(User::new(&self.candidate, None)?, baseline))
    }

    pub(super) fn web(
        &self,
        case: &Case,
        fleet: &mut Fleet,
        probes: &mut Probes,
    ) -> io::Result<Measured> {
        let sampler = Sampler::start(
            Watched {
                daemons: fleet.daemons(),
                expected: case.population.offered(),
                ..Watched::default()
            },
            fleet.baseline.clone(),
        );
        let serving = Serving::start(&fleet.user)?;
        sampler.add_client(serving.pid());
        let before = host::load();
        let (measured, admitted) = if case.scenario.in_browser() {
            let page = self.page(case, fleet, &serving, probes)?;
            (web::Measured::Page(page), None)
        } else {
            let (views, admitted) = self.views(case, fleet, &serving, &sampler)?;
            (web::Measured::Views(views), Some(admitted))
        };
        let load = [before, host::load()];
        let components = sample::components(serving.pid());
        let sampled = sampler.finish();
        Ok(Measured {
            admitted,
            relay: None,
            fades: None,
            web: Some(Web { load, measured }),
            sampled,
            components,
            display_bytes: 0,
            notes: Vec::new(),
        })
    }

    /// WMEAS-01: the case's web views stay for the window, and how many
    /// sessions the web monitor has a client for beside them.
    fn views(
        &self,
        case: &Case,
        fleet: &mut Fleet,
        serving: &Serving,
        sampler: &Sampler,
    ) -> io::Result<(Views, u32)> {
        let browser = Browser::open(serving.address);
        pair(&fleet.user, |code| enters(&browser, code))?;
        let views = self.connect(case, fleet, &browser, sampler)?;
        let offered = case.population.offered();
        let live = fleet.live();
        let (admitted, _) = connected(&fleet.baseline, &live, offered, Instant::now());
        // With no session, only the connection is there to be lost.
        let least = u32::from(case.scenario == Scenario::WebViews);
        eventually(|| views.iter().all(|view| view.shows(least)).then_some(()));
        thread::sleep(self.window);
        let views = Views {
            offered: views.len() as u32,
            shown: views.iter().filter(|view| view.shows(least)).count() as u32,
            received: views.iter().map(|view| view.viewer().received).sum(),
            total_bytes: web::total_bytes(),
        };
        Ok((views, admitted.len() as u32))
    }

    /// The case's web views: one for each session, or for the room
    /// [`BESIDE`] that show none, and after them the sessions.
    fn connect(
        &self,
        case: &Case,
        fleet: &mut Fleet,
        browser: &Browser,
        sampler: &Sampler,
    ) -> io::Result<Vec<View>> {
        let size = (case.geometry.cols, case.geometry.rows);
        let connect = |(number, session)| View::connect(browser, number, size, session);
        if case.scenario == Scenario::WebViews {
            let sessions = fleet
                .sessions
                .iter()
                .map(|session| Some(session.id.as_str()));
            return Ok(sessions.enumerate().map(connect).collect());
        }
        let views = (0..BESIDE as usize).map(|number| connect((number, None)));
        let views = views.collect();
        self.arrivals(case, fleet, sampler)?;
        Ok(views)
    }

    /// Starts the case's sessions, one after the other.
    fn arrivals(&self, case: &Case, fleet: &mut Fleet, sampler: &Sampler) -> io::Result<()> {
        for index in 1..=case.population.offered() {
            let title = format!("s{index:03}");
            let session = fleet.user.start(&self.measure, &title, 0, false, false)?;
            sampler.add_session(session.daemon);
            fleet.sessions.push(session);
        }
        Ok(())
    }
}
