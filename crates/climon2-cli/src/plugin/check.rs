//! `c2 plugin check transport <name>` (#2435; #940, items 10 to 14): plays
//! the host against an installed plugin and says how it keeps the contract.
//!
//! The host is the real one: the plugin's files are checked, its program
//! is started, spoken to and stopped, and its answers are judged by
//! `climon2-plugin-host`. This is only what stands around it: which runs of
//! the plugin to make ([`Kit::check`]), what each is told ([`tap`]), and
//! which check an end belongs to ([`report`]).
//!
//! This default run needs no provider and has no side effects of its own.
//! It sends a `start` in one run only, with an option no plugin knows and
//! with none of the user's options, which a plugin must refuse. It creates
//! nothing, prompts nobody, and shows nothing a plugin writes but the
//! message of an error, as the host's code made it safe to show.
use super::{named, places};
use crate::{Error, deadlines, list::escaped, pace};
use climon2_core::{
    cli::LiveArgs,
    exit::CLIMON2_ERROR,
    layout::HomeLayout,
    plugin::{PluginKind, PluginName},
};
use climon2_platform::home;
use climon2_plugin_host::{
    AtHello, AtStart, Code, Files, HELLO_WITHIN, NotLoaded, Pipes, Places, Plugin, Program,
    Programs, Read, Role, Serving, Snapshot, Standing, State, Unloaded, Violation,
};
use std::{
    cell::RefCell,
    io::{self, Write},
    rc::Rc,
    time::Duration,
};

pub mod live;
mod report;
mod tap;

use live::Asked;
use report::UNTESTED;
pub use report::{Check, Findings, Verdict};
use tap::{Answer, Script, Seen, Tapped, UNKNOWN_OPTION};

/// The exit status when a check failed.
const FAILED: u32 = 1;

/// The port a plugin is told to make reachable, in the one `start` it must
/// refuse: the discard port, where climon2 never listens.
const PORT: u16 = 9;

/// JSON-RPC's number for "method not found".
const METHOD_NOT_FOUND: i64 = -32601;

/// How long a plugin run by hand has to exit. The contract sets no time:
/// this one is the checker's own.
const BY_HAND_WITHIN: Duration = HELLO_WITHIN;

/// The order in which a role is chosen for the runs that need only one:
/// at the hub end a plugin has nothing to make reachable.
const QUIETEST: [Role; 3] = [Role::Hub, Role::Relay, Role::Web];

/// A clock the checker's deadlines run on.
pub type Clock<'a> = &'a mut dyn FnMut() -> Duration;

/// Checks the plugin the two words name, as typed, and prints the report.
/// With `live` it then runs the plugin in earnest, and reports on that too.
pub fn run(
    kind: &str,
    name: &str,
    with_deadlines: bool,
    live: Option<&LiveArgs>,
) -> Result<u32, Error> {
    let (kind, name) = named(kind, name)?;
    let live = live.map(Asked::parse).transpose()?;
    let home = home::named()?;
    let places = places(&home)?;
    println!("{}", heading(kind, &name, &places));
    Checked {
        home,
        places,
        name,
        with_deadlines,
    }
    .report(live)
}

/// The plugin to check, and whether its deadlines are.
struct Checked {
    home: HomeLayout,
    places: Places,
    name: PluginName,
    with_deadlines: bool,
}

impl Checked {
    /// Makes the default run, and the one `live` asks for after it. Gives
    /// the status to exit with.
    fn report(&self, live: Option<Asked>) -> Result<u32, Error> {
        let mut clock = deadlines::now;
        let clock = self.with_deadlines.then_some(&mut clock as Clock);
        let findings = check(&self.home, &self.places, &self.name, clock)?;
        let failed = findings.any_failed();
        let Some(live) = live else {
            print!("{findings}");
            return Ok(status(failed));
        };
        print!("{}", findings.lines());
        self.live(live, failed)
    }

    /// The live run, after a default run in which a check `failed` or none
    /// did.
    fn live(&self, asked: Asked, failed: bool) -> Result<u32, Error> {
        let Some(run) = asked.serving(&self.places, &self.name) else {
            print!("\n{NO_ROLE}\n{UNTESTED}");
            return Ok(status(true));
        };
        let ended = live::on_this_terminal(
            &self.home,
            &self.places,
            &self.name,
            &run,
            self.with_deadlines,
        )?;
        // A terminal that is gone cannot be told, and the plugin has ended.
        let _ = write!(io::stdout(), "\n{}", ended.findings);
        let found = status(failed || ended.findings.any_failed());
        Ok(ended.status.unwrap_or(found))
    }
}

/// Said of a plugin whose metadata file names no role for a live run.
const NO_ROLE: &str = "It was not started: climon2 cannot tell which roles it supports.";

fn status(failed: bool) -> u32 {
    [0, FAILED][usize::from(failed)]
}

fn heading(kind: PluginKind, name: &PluginName, places: &Places) -> String {
    let path = places.files(name).executable;
    let path = escaped(&path.to_string_lossy());
    format!("Checking the {} plugin {name}: {path}\n", kind.as_str())
}

/// Makes every check of the default run of the plugin `name`, its
/// deadlines on `clock`. Without one the plugin is waited for however long
/// it takes, and no time is checked. An error is a check that cannot be
/// made here at all, whatever the plugin.
///
/// Every process it starts is gone when it returns.
pub fn check(
    home: &HomeLayout,
    places: &Places,
    name: &PluginName,
    clock: Option<Clock>,
) -> Result<Findings, Error> {
    let findings = Findings::new(clock.is_some());
    // A clock that stands still: no deadline on it ever passes.
    let mut still = || Duration::ZERO;
    let kit = Kit {
        home,
        places,
        snapshot: Snapshot::take(home),
        name,
        clock: clock.unwrap_or(&mut still),
        findings,
    };
    kit.check()
}

struct Kit<'a> {
    home: &'a HomeLayout,
    places: &'a Places,
    /// The options files, as a host reads them when it starts. A plugin
    /// whose own cannot be handed over is never started.
    snapshot: Snapshot,
    name: &'a PluginName,
    clock: Clock<'a>,
    findings: Findings,
}

/// How far one run of the plugin is taken before it is stopped.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Until {
    /// Its reply to `hello`.
    Hello,
    /// Its answer to what it got in the place of `start`.
    Start,
}

/// How far one run of the plugin came.
enum End {
    /// The host accepted its reply to `hello`.
    Greeted,
    /// It answered with a result what it got in the place of `start`.
    Accepted,
    /// The host did not go on with it.
    Refused(Unloaded),
}

/// What a check makes of how a run ended: that it held, or what was seen.
type Judge = fn(&End, &Seen) -> Result<(), String>;

/// One run of the plugin, and the one check it is made for.
struct Probe {
    check: Check,
    script: Script,
    until: Until,
    judge: Judge,
}

const OTHER_VERSIONS: Probe = Probe {
    check: Check::OtherVersions,
    script: Script::OTHER_VERSIONS,
    until: Until::Hello,
    judge: turned_down,
};
const NEW_FIELDS: Probe = Probe {
    check: Check::NewFields,
    script: Script::NEW_FIELDS,
    until: Until::Hello,
    judge: greeted,
};
const NEW_REQUEST: Probe = Probe {
    check: Check::NewRequest,
    script: Script::NEW_REQUEST,
    until: Until::Start,
    judge: not_found,
};
const NEW_NOTIFICATION: Probe = Probe {
    check: Check::NewNotification,
    script: Script::NEW_NOTIFICATION,
    until: Until::Start,
    judge: went_on,
};
const UNKNOWN_OPTIONS: Probe = Probe {
    check: Check::UnknownOption,
    script: Script::UNKNOWN_OPTION,
    until: Until::Start,
    judge: option_refused,
};
const CLOSED_INPUT: Probe = Probe {
    check: Check::ClosedInput,
    script: Script::NO_STOP,
    until: Until::Hello,
    judge: greeted,
};

impl Kit<'_> {
    fn check(mut self) -> Result<Findings, Error> {
        let Some((files, roles)) = self.files() else {
            return Ok(self.findings);
        };
        if self.by_hand(&files)? && self.options_file() {
            self.runs(&roles);
        }
        Ok(self.findings)
    }

    /// The checks that start nothing, but the options file's. Gives the
    /// checked files and the roles the plugin declares, if it can be
    /// started.
    fn files(&mut self) -> Option<(Files, Vec<Role>)> {
        match self.loaded() {
            Ok(found) => {
                self.findings.passed(Check::Files);
                Some(found)
            }
            Err(why) => {
                self.findings.failed(Check::Files, why.to_string());
                None
            }
        }
    }

    /// The plugin's files as a start would have them, for the first role
    /// it declares. One that declares none can never be started: it is
    /// refused for the web role.
    fn loaded(&mut self) -> Result<(Files, Vec<Role>), NotLoaded> {
        let metadata = self.places.metadata(self.name)?;
        self.tables(metadata.ill_formed_options());
        let roles: Vec<Role> = metadata.roles().collect();
        let first = roles.first().copied().unwrap_or(Role::Web);
        let files = self.places.load(self.name, first)?;
        roles.iter().for_each(|role| self.findings.declares(*role));
        Ok((files, roles))
    }

    fn tables(&mut self, ill_formed: &[String]) {
        match ill_formed {
            [] => self.findings.passed(Check::OptionTables),
            [key, ..] => {
                let count = ill_formed.len();
                let seen = format!("another form in {count}, first in \"{key}\"");
                self.findings.failed(Check::OptionTables, seen);
            }
        }
    }

    /// Whether the user's options file, if there is one, lets the plugin
    /// be started.
    fn options_file(&mut self) -> bool {
        match self.snapshot.of(self.name) {
            Ok(_) => self.findings.passed(Check::OptionsFile),
            Err(_) => self
                .findings
                .failed(Check::OptionsFile, "a file climon2 cannot hand over"),
        }
        self.findings.has_passed(Check::OptionsFile)
    }

    /// Runs the plugin with no `serve` and its standard input closed. Says
    /// whether its program can be started at all.
    fn by_hand(&mut self, files: &Files) -> Result<bool, Error> {
        self.has_home()?;
        // Read before the start, so that the plugin has no less than its time.
        let give_up = (self.clock)() + BY_HAND_WITHIN;
        match Programs::new(self.home).by_hand(files) {
            Ok(program) => {
                let judged = self.explains(program, give_up);
                self.findings.settle(Check::ByHand, judged);
                Ok(true)
            }
            Err(error) => {
                let seen = format!("a program that cannot be started: {error}");
                self.findings.failed(Check::Files, seen);
                Ok(false)
            }
        }
    }

    /// A plugin is started in the climon2 home, which nothing here makes.
    fn has_home(&self) -> Result<(), Error> {
        let root = self.home.root();
        let missing = || {
            let root = escaped(&root.to_string_lossy());
            Error::new(CLIMON2_ERROR, format!("there is no climon2 home at {root}"))
        };
        root.is_dir().then_some(()).ok_or_else(missing)
    }

    /// Whether `program`, run by hand, prints one line and exits before
    /// `give_up`.
    fn explains(&mut self, mut program: Program, give_up: Duration) -> Result<(), String> {
        program.close();
        let mut printed = Printed::default();
        while !printed.all_of(&mut program) {
            if (self.clock)() >= give_up {
                return Err(still_running(BY_HAND_WITHIN));
            }
            pace::rest();
        }
        printed.one_line()
    }

    /// Every run of the plugin as a host starts it.
    fn runs(&mut self, roles: &[Role]) {
        for role in roles {
            let hello = Probe {
                check: Check::hello(*role),
                script: Script::PLAIN,
                until: Until::Hello,
                judge: greeted,
            };
            self.probe(*role, &hello);
        }
        let greets = |role: &Role| self.findings.has_passed(Check::hello(*role));
        // With no `hello` it accepts, nothing more can be asked.
        if let Some(role) = QUIETEST.into_iter().find(greets) {
            self.runs_as(role);
        }
    }

    /// The runs that need one role, any the plugin replied for.
    fn runs_as(&mut self, role: Role) {
        self.probe(role, &OTHER_VERSIONS);
        self.probe(role, &NEW_FIELDS);
        // The run after it ends with the same request.
        if self.probe(role, &NEW_REQUEST) {
            self.probe(role, &NEW_NOTIFICATION);
        }
        self.probe(role, &UNKNOWN_OPTIONS);
        self.probe(role, &CLOSED_INPUT);
    }

    /// Makes one run of the plugin and settles what it shows. Says whether
    /// the plugin answered what it was asked.
    fn probe(&mut self, role: Role, probe: &Probe) -> bool {
        let (end, seen) = self.converse(role, probe);
        match strayed(probe.check, role, &end) {
            Some((check, seen)) => self.findings.failed(check, seen),
            None => self
                .findings
                .settle(probe.check, (probe.judge)(&end, &seen)),
        }
        let answered = answered(&end);
        if answered {
            self.answered(probe.check);
        }
        self.ending(probe.check, &seen);
        answered
    }

    /// The plugin answered in the run made for `check`: in order, in whole
    /// messages and in time.
    fn answered(&mut self, check: Check) {
        self.findings.passed(Check::Order);
        self.findings.passed(Check::Messages);
        if check.is_hello() {
            self.findings.passed(Check::HelloTime);
        }
        if check == Check::UnknownOption {
            self.findings.passed(Check::StartTime);
        }
    }

    /// How the plugin went in the run made for `check`, in which it got a
    /// `stop` unless that was [`Check::ClosedInput`].
    fn ending(&mut self, check: Check, seen: &Seen) {
        let of = [Check::Stop, Check::ClosedInput][usize::from(check == Check::ClosedInput)];
        self.findings.ended(of, Check::LeftRunning, seen);
    }

    /// Starts the plugin for `role`, talks to it as `probe` says until it
    /// has come as far as that needs, and stops it. It has gone when this
    /// returns.
    fn converse(&mut self, role: Role, probe: &Probe) -> (End, Seen) {
        let seen = Rc::<RefCell<Seen>>::default();
        let launch = Tapped {
            programs: Programs::new(self.home),
            script: probe.script,
            by_line: false,
            seen: seen.clone(),
        };
        let now = (self.clock)();
        let (places, snapshot, name) = (self.places, &self.snapshot, self.name.clone());
        let mut plugin = Plugin::start(launch, places, snapshot, name, serving(role), now);
        let mut end = None;
        let end = loop {
            let now = (self.clock)();
            plugin.turn(now);
            end = end.or_else(|| stopped(&mut plugin, probe.until, now));
            match end.take_if(|_| plugin.finished()) {
                Some(end) => break end,
                None => pace::rest(),
            }
        };
        (end, seen.take())
    }
}

fn serving(role: Role) -> Serving {
    match role {
        Role::Web => Serving::Web { port: PORT },
        Role::Hub => Serving::Hub,
        Role::Relay => Serving::Relay { port: PORT },
    }
}

/// How far the plugin has come, once that is as far as it is taken: then
/// it is stopped.
fn stopped(plugin: &mut Plugin<Tapped>, until: Until, now: Duration) -> Option<End> {
    let end = came_to(plugin, until)?;
    plugin.stop(now);
    Some(end)
}

/// How far the plugin has come, once that is as far as it is taken.
fn came_to(plugin: &mut Plugin<Tapped>, until: Until) -> Option<End> {
    match plugin.standing() {
        Standing::NotLoaded(refusal) => Some(End::Refused(refusal)),
        Standing::Running(_) => reached(plugin.host()?.state(), until),
        // It was accepted, and broke the contract in the same breath.
        _ => Some(End::Accepted),
    }
}

fn reached(state: &State, until: Until) -> Option<End> {
    match state {
        State::Unacknowledged if until == Until::Hello => Some(End::Greeted),
        State::Loaded(_) => Some(End::Accepted),
        _ => None,
    }
}

/// The check that `end` is a failure of, when that is another than the one
/// the run was made for, with what was seen.
fn strayed(made_for: Check, role: Role, end: &End) -> Option<(Check, String)> {
    let End::Refused(refusal) = end else {
        return None;
    };
    let (check, seen) = match &refusal.why {
        NotLoaded::BrokeContract(violation) => broken(*violation),
        why => (elsewhere(made_for, role, why)?, refusal.to_string()),
    };
    Some((check, seen))
}

/// What a plugin that broke the contract is failed for.
fn broken(violation: Violation) -> (Check, String) {
    let check = [Check::Messages, Check::Order][usize::from(violation == Violation::OutOfOrder)];
    (check, crossed(violation).to_owned())
}

fn crossed(violation: Violation) -> &'static str {
    match violation {
        Violation::OutOfOrder => "a message before its time",
        Violation::NotAMessage => "a JSON object that is no request, notification or answer",
        Violation::NotJson => "a line that is not one JSON object",
        Violation::ControlByte | Violation::TooLong | Violation::NotUtf8 => {
            badly_written(violation)
        }
    }
}

/// A line whose bytes alone break the contract.
fn badly_written(violation: Violation) -> &'static str {
    match violation {
        Violation::ControlByte => "a control byte in a line, such as a carriage return",
        Violation::TooLong => "a line of more than 65,536 bytes",
        _ => "a line that is not UTF-8",
    }
}

/// The other check than `made_for` that a plugin refused for `why` fails:
/// that of a time, of the `hello` it has replied to well before, or of its
/// files, when they changed meanwhile.
fn elsewhere(made_for: Check, role: Role, why: &NotLoaded) -> Option<Check> {
    match why {
        NotLoaded::AtHello(why) => at_hello(made_for, role, *why),
        NotLoaded::Lacks(_) => at_hello(made_for, role, AtHello::Failed),
        NotLoaded::AtStart(why) => at_start(made_for, why),
        _ => Some(Check::Files),
    }
}

fn at_start(made_for: Check, why: &AtStart) -> Option<Check> {
    let late = *why == AtStart::NoAnswer && made_for == Check::UnknownOption;
    late.then_some(Check::StartTime)
}

fn at_hello(made_for: Check, role: Role, why: AtHello) -> Option<Check> {
    let about_hello = [Check::OtherVersions, Check::NewFields].contains(&made_for);
    if made_for.is_hello() {
        (why == AtHello::NoAnswer).then_some(Check::HelloTime)
    } else {
        (!about_hello).then_some(Check::hello(role))
    }
}

/// Whether the plugin answered the last thing it was asked, whatever it
/// said: it neither went, nor kept silent, nor broke the contract.
fn answered(end: &End) -> bool {
    let End::Refused(refusal) = end else {
        return true;
    };
    match &refusal.why {
        NotLoaded::AtHello(why) => ![AtHello::NoAnswer, AtHello::Exited].contains(why),
        NotLoaded::AtStart(why) => matches!(why, AtStart::Refused { .. }),
        why => matches!(why, NotLoaded::Lacks(_)),
    }
}

fn greeted(end: &End, _: &Seen) -> Result<(), String> {
    match end {
        End::Refused(refusal) => Err(refusal.to_string()),
        _ => Ok(()),
    }
}

/// `hello` offered no version the plugin can know.
fn turned_down(end: &End, seen: &Seen) -> Result<(), String> {
    match (&seen.answer, end) {
        (Some(Answer::Error { code, .. }), _) if code.as_deref() == Some("unsupported-version") => {
            Ok(())
        }
        (None, End::Refused(refusal)) => Err(refusal.to_string()),
        (Some(Answer::Error { .. }), _) => Err("another error".to_owned()),
        _ => Err("a reply that picks a version".to_owned()),
    }
}

/// The plugin got a request it does not know.
fn not_found(end: &End, seen: &Seen) -> Result<(), String> {
    match (&seen.answer, end) {
        (_, End::Refused(refusal)) if !answered(end) => Err(refusal.to_string()),
        (Some(Answer::Error { number, code }), _) => {
            let right = (Some(METHOD_NOT_FOUND), Some("unsupported"));
            let same = (*number, code.as_deref()) == right;
            let seen = || "an error with another number or code".to_owned();
            same.then_some(()).ok_or_else(seen)
        }
        _ => Err("a result".to_owned()),
    }
}

/// The plugin got a notification it does not know, then a request.
fn went_on(end: &End, _: &Seen) -> Result<(), String> {
    match end {
        End::Refused(refusal) if !answered(end) => Err(refusal.to_string()),
        _ => Ok(()),
    }
}

/// The plugin got a `start` with an option it does not know.
fn option_refused(end: &End, _: &Seen) -> Result<(), String> {
    let End::Refused(refusal) = end else {
        return Err("a `start` it accepted".to_owned());
    };
    let bad_options = matches!(
        refusal.why,
        NotLoaded::AtStart(AtStart::Refused {
            code: Code::BadOptions,
            ..
        })
    );
    let says = refusal.says.as_deref().unwrap_or_default();
    match (bad_options, says.contains(UNKNOWN_OPTION)) {
        (true, true) => Ok(()),
        (true, false) => Err("bad-options with no message that names the option".to_owned()),
        _ => Err(refusal.to_string()),
    }
}

/// What is seen of a plugin that did not go in time.
fn still_running(after: Duration) -> String {
    format!("it was still running after {} seconds", after.as_secs())
}

/// The most looks at the standard error of a plugin that has exited: more
/// than a pipe holds.
const MOST_LOOKS: usize = 64;

/// How many lines a plugin run by hand printed, wherever it did: none of
/// their text is kept.
#[derive(Default)]
struct Printed {
    output: Counted,
    diagnostics: Counted,
}

impl Printed {
    /// Counts what `program` has printed since the last look. Says whether
    /// that is all there is to know: it has exited, or printed too much.
    fn all_of(&mut self, program: &mut Program) -> bool {
        let output = program.read();
        let exited = output == Read::Closed;
        self.output.count(&output);
        // What it printed before it exited is all in the pipe. A look that
        // finds the pipe empty ends the looks, and so does their number.
        let looks = [1, MOST_LOOKS][usize::from(exited)];
        for _ in 0..looks {
            if !self.diagnostics.count(&program.diagnostics()) {
                break;
            }
        }
        exited || self.lines() > 1
    }

    fn lines(&self) -> usize {
        self.output.lines + self.diagnostics.lines
    }

    fn one_line(&self) -> Result<(), String> {
        match self.lines() {
            0 => Err("it exited without a line".to_owned()),
            1 => Ok(()),
            _ => Err("it printed more than one line".to_owned()),
        }
    }
}

#[derive(Default)]
struct Counted {
    lines: usize,
    /// Whether the last line has begun and not ended.
    within: bool,
}

impl Counted {
    /// Counts each line of `read` as it begins. An empty line is none.
    /// Says whether there was anything to read.
    fn count(&mut self, read: &Read) -> bool {
        let Read::Bytes(bytes) = read else {
            return false;
        };
        for byte in bytes {
            let ends = b"\r\n".contains(byte);
            self.lines += usize::from(!ends && !self.within);
            self.within = !ends;
        }
        true
    }
}
