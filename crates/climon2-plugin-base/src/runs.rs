//! The provider's programs a plugin runs: the loop starts them, hears what
//! they print and how they end, and ends them. A transport only asks
//! ([`Host::run`](crate::Host::run)) and is told.
use crate::{Event, process::Process, serve::Happens};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, PipeReader, Read},
    iter,
    path::Path,
    process::Command,
    sync::mpsc::SyncSender,
    thread,
    time::Duration,
};

/// How long a program that was asked to end has before it is killed. It is
/// inside the 5 seconds a plugin's host gives the plugin.
const GRACE: Duration = Duration::from_secs(3);

/// The longest line told of a program. The rest of a longer one is lost.
const LONGEST_LINE: u64 = 65_536;

/// One run of a program, as the transport that asked for it names it.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Run(pub(crate) u64);

/// How a program is asked to end, before it is killed 3 seconds later.
/// Windows has no signals: there Ctrl+Break asks it, sent to the program and
/// what it started and to nothing else.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stopping {
    /// SIGINT, as Ctrl+C at a terminal.
    Interrupt,
    /// SIGTERM.
    Terminate,
    /// SIGTERM, and on Windows a kill at once: for a program that leaves
    /// nothing behind however it ends.
    AtOnce,
}

/// Where a program printed a line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stream {
    Output,
    Errors,
}

/// How a run ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunEnd {
    /// There was no run: the program could not be started.
    NotStarted,
    /// With this code, or by a signal.
    Exited(Option<i32>),
}

/// What a transport asks of the loop.
#[derive(Debug)]
pub enum Ask {
    Start(Run, Box<Command>, Stopping),
    End(Run),
}

/// What one of a run's threads saw.
pub(crate) struct Heard {
    run: Run,
    what: What,
}

enum What {
    Printed(Stream, String),
    /// One of its two streams closed.
    Closed,
    /// The program is gone, and not yet waited for.
    Gone,
}

/// The programs that run now.
pub(crate) struct Runs {
    happens: SyncSender<Happens>,
    kept: BTreeMap<Run, Kept>,
}

struct Kept {
    process: Process,
    stopping: Stopping,
    /// How many of its streams may still say something.
    open: u8,
    end: Option<RunEnd>,
    /// Whether the transport ended it, and hears no more of it.
    dismissed: bool,
    kill_at: Option<Duration>,
}

impl Runs {
    /// None yet. What their threads see goes to `happens`.
    pub(crate) fn new(happens: SyncSender<Happens>) -> Self {
        Self {
            happens,
            kept: BTreeMap::new(),
        }
    }

    /// Does what `ask` says. Gives back a run that could not be started.
    pub(crate) fn take(&mut self, now: Duration, ask: Ask) -> Option<Run> {
        match ask {
            Ask::Start(run, command, stopping) => {
                self.start(run, *command, stopping).is_err().then_some(run)
            }
            Ask::End(run) => {
                self.end(now, run);
                None
            }
        }
    }

    fn start(&mut self, run: Run, command: Command, stopping: Stopping) -> io::Result<()> {
        let (kept, output, errors) = Kept::start(command, stopping)?;
        // A failure drops the run, which kills it.
        let watch = kept.process.watch()?;
        self.read(run, Stream::Output, output);
        self.read(run, Stream::Errors, errors);
        let happens = self.happens.clone();
        thread::spawn(move || {
            watch.wait();
            tell(&happens, run, What::Gone)
        });
        self.kept.insert(run, kept);
        Ok(())
    }

    /// Tells every line of `pipe`, on a thread that ends with it.
    fn read(&self, run: Run, stream: Stream, pipe: impl Read + Send + 'static) {
        let happens = self.happens.clone();
        thread::spawn(move || {
            let mut pipe = BufReader::new(pipe);
            iter::from_fn(|| line(&mut pipe))
                .map(|line| What::Printed(stream, line))
                .chain(iter::once(What::Closed))
                .all(|what| tell(&happens, run, what))
        });
    }

    /// Asks a run to end, and nothing more is told of it. One that cannot
    /// be asked is killed.
    fn end(&mut self, now: Duration, run: Run) {
        let Some(kept) = self.kept.get_mut(&run) else {
            return;
        };
        kept.dismissed = true;
        if kept.end.is_none() {
            let asked = kept.process.ask(kept.stopping);
            kept.kill_at = Some(if asked { now + GRACE } else { now });
        }
        self.settle(run);
        self.wake(now);
    }

    /// Asks every run to end.
    pub(crate) fn end_all(&mut self, now: Duration) {
        let runs: Vec<Run> = self.kept.keys().copied().collect();
        for run in runs {
            self.end(now, run);
        }
    }

    /// Whether no program runs any more.
    pub(crate) fn over(&self) -> bool {
        self.kept.is_empty()
    }

    /// When [`Runs::wake`] next has something to do.
    pub(crate) fn wakes(&self) -> Option<Duration> {
        self.kept.values().filter_map(|kept| kept.kill_at).min()
    }

    /// Kills each run whose time to end by itself is over at `now`.
    pub(crate) fn wake(&mut self, now: Duration) {
        for kept in self.kept.values_mut() {
            if kept.kill_at.is_some_and(|due| due <= now) {
                kept.kill_at = None;
                kept.process.kill();
            }
        }
    }

    /// Takes in what a thread saw, and gives what the transport is told of
    /// it.
    pub(crate) fn hear(&mut self, heard: Heard) -> Option<Event> {
        let run = heard.run;
        let kept = self.kept.get_mut(&run)?;
        match heard.what {
            What::Printed(stream, line) => {
                let told = !kept.dismissed;
                return told.then_some(Event::Printed { run, stream, line });
            }
            What::Closed => kept.open -= 1,
            What::Gone => kept.reap(),
        }
        self.settle(run)
    }

    /// Lets go of a run that is over.
    fn settle(&mut self, run: Run) -> Option<Event> {
        let end = self.kept.get(&run)?.over()?;
        let kept = self.kept.remove(&run)?;
        (!kept.dismissed).then_some(Event::Ended { run, end })
    }
}

impl Kept {
    /// Starts the program, and gives the ends its output and its errors are
    /// read from.
    fn start(command: Command, stopping: Stopping) -> io::Result<(Self, PipeReader, PipeReader)> {
        if !Path::new(command.get_program()).is_absolute() {
            // A bare name would be looked for where the system pleases.
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (output, its_output) = io::pipe()?;
        let (errors, its_errors) = io::pipe()?;
        let kept = Self {
            process: Process::start(command, its_output, its_errors)?,
            stopping,
            open: 2,
            end: None,
            dismissed: false,
            kill_at: None,
        };
        Ok((kept, output, errors))
    }

    /// How it ended, once its program is gone and either all it printed is
    /// told or nobody wants it.
    fn over(&self) -> Option<RunEnd> {
        self.end.filter(|_| self.dismissed || self.open == 0)
    }

    /// Waits for the program, which is gone, so this takes no time.
    fn reap(&mut self) {
        self.kill_at = None;
        self.end = Some(RunEnd::Exited(self.process.reap()));
    }
}

/// A run that is let go of in any way is not left running, as when a
/// transport panics.
impl Drop for Kept {
    fn drop(&mut self) {
        self.process.kill();
        self.process.reap();
    }
}

/// Whether anyone still listens.
fn tell(happens: &SyncSender<Happens>, run: Run, what: What) -> bool {
    happens.send(Happens::Ran(Heard { run, what })).is_ok()
}

/// The next line of `pipe` without its ending, or `None` at the end.
fn line(pipe: &mut impl BufRead) -> Option<String> {
    let mut line = Vec::new();
    let read = pipe.take(LONGEST_LINE).read_until(b'\n', &mut line).ok()?;
    if read == 0 {
        return None;
    }
    if !line.ends_with(b"\n") {
        pipe.skip_until(b'\n').ok()?;
    }
    Some(String::from_utf8_lossy(without_ending(&line)).into_owned())
}

fn without_ending(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_provider_stand_in::{Call, End, Program, ProviderStandIn, Script};
    use std::sync::mpsc::{Receiver, sync_channel};

    /// One stand-in started as run 1, playing `run` and then `then`.
    struct Started {
        provider: ProviderStandIn,
        runs: Runs,
        inbox: Receiver<Happens>,
        _folder: tempfile::TempDir,
    }

    const RUN: Run = Run(1);

    fn started(run: &str, then: &str) -> Started {
        let folder = tempfile::tempdir().unwrap();
        let provider = ProviderStandIn::install(Program::Ssh, folder.path());
        let source = r#"{"by-hand": "a test of the plugin base"}"#;
        let script =
            format!(r#"{{"program": "ssh", "source": {source}, "run": {run}, "then": {then}}}"#);
        provider.answer(&[], Script::parse(&script).unwrap());
        let (happens, inbox) = sync_channel(16);
        let mut runs = Runs::new(happens);
        let command = Command::new(provider.path());
        assert!(runs.over());
        let ask = Ask::Start(RUN, Box::new(command), Stopping::Terminate);
        assert_eq!(runs.take(Duration::ZERO, ask), None);
        assert!(!runs.over());
        Started {
            provider,
            runs,
            inbox,
            _folder: folder,
        }
    }

    impl Started {
        fn call(&self) -> Call {
            self.provider.wait_for_call(&[], 1)
        }

        /// Everything its threads saw up to the end of the program and of
        /// its streams, the end first.
        fn seen_end_first(&self) -> Vec<Heard> {
            let mut seen: Vec<Heard> = Vec::new();
            let over = |heard: &Heard| !matches!(heard.what, What::Printed(..));
            while seen.iter().filter(|heard| over(heard)).count() < 3 {
                let Ok(Happens::Ran(heard)) = self.inbox.recv() else {
                    panic!("only the run speaks");
                };
                seen.push(heard);
            }
            seen.sort_by_key(|heard| !matches!(heard.what, What::Gone));
            seen
        }
    }

    /// Its threads are not in step: the end may be seen before the last
    /// line is.
    #[test]
    fn the_end_is_told_after_everything_it_printed() {
        let mut started = started(r#"[{"stdout": "one\n"}]"#, r#"{"exit": 3}"#);
        let mut seen = started.seen_end_first().into_iter();
        let runs = &mut started.runs;
        assert_eq!(runs.hear(seen.next().unwrap()), None);
        assert!(!runs.over());
        let told: Vec<Event> = seen.filter_map(|heard| runs.hear(heard)).collect();
        let line = Event::Printed {
            run: RUN,
            stream: Stream::Output,
            line: "one".to_owned(),
        };
        let end = Event::Ended {
            run: RUN,
            end: RunEnd::Exited(Some(3)),
        };
        assert_eq!(told, [line, end]);
        assert!(runs.over());
    }

    /// One whose streams something else still holds open is let go of when
    /// the transport ends it.
    #[test]
    fn a_program_that_is_gone_is_over_when_it_is_ended() {
        let mut started = started("[]", r#"{"exit": 0}"#);
        let mut seen = started.seen_end_first().into_iter();
        let runs = &mut started.runs;
        assert_eq!(runs.hear(seen.next().unwrap()), None);
        assert_eq!(runs.take(Duration::ZERO, Ask::End(RUN)), None);
        assert!(runs.over());
        assert_eq!(runs.wakes(), None);
        // What comes after is of no run.
        assert!(seen.all(|heard| runs.hear(heard).is_none()));
    }

    #[test]
    fn a_program_that_is_let_go_of_is_killed() {
        let started = started("[]", r#""stays""#);
        let call = started.call();
        drop(started.runs);
        assert_eq!(call.wait_for_end(), End::Killed);
    }

    #[test]
    fn a_line_is_told_without_its_ending_and_cut_at_the_limit() {
        let lines = |text: &[u8]| {
            let mut pipe = text;
            iter::from_fn(|| line(&mut pipe)).collect::<Vec<_>>()
        };
        assert_eq!(lines(b""), [""; 0]);
        assert_eq!(lines(b"a\r\n\n\r\rb\xff"), ["a", "", "\r\rb\u{fffd}"]);
        let most = usize::try_from(LONGEST_LINE).unwrap();
        for (length, told) in [(most - 1, most - 1), (most, most), (most + 9, most)] {
            let text = format!("{}\nnext\n", "x".repeat(length));
            let told = ["x".repeat(told), "next".to_owned()];
            assert!(lines(text.as_bytes()) == told, "{length}");
        }
    }
}
