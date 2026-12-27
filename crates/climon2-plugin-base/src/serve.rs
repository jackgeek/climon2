//! A plugin as a program: the one argument it serves for, and the loop
//! that carries a [`Session`] over its standard streams.
use crate::{
    Clock, Event, Plugin, RunEnd, Session, System, Transport,
    runs::{Heard, Runs},
    session::{Broken, Next},
};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    iter,
    process::ExitCode,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};

/// The longest line of the contract, its line feed included.
const LONGEST_LINE: u64 = 65_536;

/// The exit code of a plugin run in any way but its host's.
const USAGE: u8 = 2;

/// Runs `plugin` as its host does, with the one argument `serve`. Run any
/// other way it says what it is on one line and does nothing else.
pub fn main<T: Transport>(plugin: &'static Plugin) -> ExitCode {
    if !env::args_os().skip(1).eq(["serve"]) {
        println!("{}", plugin.about());
        return ExitCode::from(USAGE);
    }
    match serve::<T>(plugin, io::stdin(), io::stdout(), &System::start()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("climon2-transport-{}: {error}", plugin.name);
            ExitCode::FAILURE
        }
    }
}

/// How much may wait for the loop. Past it the host, or a provider's
/// program that prints without end, waits for the plugin.
const WAITING: usize = 64;

/// What the loop waits for, but for the time.
pub(crate) enum Happens {
    /// The host said a line.
    Line(Vec<u8>),
    /// The host's end of the input closed.
    Closed,
    /// Something came of a program the transport runs.
    Ran(Heard),
}

/// Serves the host at the other end of `input` and `output` until it says
/// `stop`, closes `input` or takes no more output. The transport is gone,
/// with everything it started, when this returns: a program it ran that
/// does not end when asked to is killed 3 seconds later on `clock`.
///
/// # Errors
///
/// When the host broke the contract or `output` failed.
pub fn serve<T: Transport>(
    plugin: &'static Plugin,
    input: impl Read + Send + 'static,
    output: impl Write,
    clock: &impl Clock,
) -> io::Result<()> {
    let (happens, inbox) = mpsc::sync_channel(WAITING);
    let lines = happens.clone();
    // It ends with the input, or with this process.
    thread::spawn(move || listen(input, &lines));
    let mut runs = Runs::new(happens);
    let served = exchange(Session::<T>::new(plugin), &mut runs, &inbox, output, clock);
    runs.end_all(clock.now());
    while !runs.over() {
        if let Ok(Happens::Ran(heard)) = clock.wait(&inbox, runs.wakes()) {
            runs.hear(heard);
        }
        runs.wake(clock.now());
    }
    served
}

/// Carries `session` to its end.
fn exchange<T: Transport>(
    mut session: Session<T>,
    runs: &mut Runs,
    inbox: &Receiver<Happens>,
    mut output: impl Write,
    clock: &impl Clock,
) -> io::Result<()> {
    loop {
        let until = [session.wakes(), runs.wakes()].into_iter().flatten().min();
        // Without anything it is only the time: `runs` keeps a sender, so
        // more can always come.
        let happens = clock.wait(inbox, until).ok();
        if take(&mut session, runs, happens, clock)? == Next::Ends {
            // Nothing begins any more: a timer that is due now is not told.
            return write(&mut output, &session.said());
        }
        // After every message too: a program that prints without a pause
        // does not hold up a timer.
        runs.wake(clock.now());
        session.wake(clock.now());
        do_what_is_asked(&mut session, runs, clock);
        write(&mut output, &session.said())?;
    }
}

fn write(output: &mut impl Write, said: &[u8]) -> io::Result<()> {
    output.write_all(said)?;
    output.flush()
}

/// Hands the session what happened. The end of its input is a `stop`.
fn take<T: Transport>(
    session: &mut Session<T>,
    runs: &mut Runs,
    happens: Option<Happens>,
    clock: &impl Clock,
) -> io::Result<Next> {
    match happens {
        Some(Happens::Line(line)) => return session.hear(clock.now(), &line).map_err(broken),
        Some(Happens::Closed) => return Ok(Next::Ends),
        Some(Happens::Ran(heard)) => {
            let event = runs.hear(heard).into_iter();
            event.for_each(|event| session.ran(clock.now(), event));
        }
        None => {}
    }
    Ok(Next::Goes)
}

/// Starts and ends the runs the transport asked for. It hears at once of
/// one that cannot be started, and may ask for another.
fn do_what_is_asked<T: Transport>(session: &mut Session<T>, runs: &mut Runs, clock: &impl Clock) {
    while let Some(ask) = session.asked() {
        if let Some(run) = runs.take(clock.now(), ask) {
            let end = RunEnd::NotStarted;
            session.ran(clock.now(), Event::Ended { run, end });
        }
    }
}

/// The line itself is not told: it may hold anything.
fn broken(_: Broken) -> io::Error {
    io::Error::other("a line on standard input is no message of the contract")
}

/// Sends each whole line of `input` on, and then its end. A line past the
/// contract's limit, or one cut off, is the end too.
fn listen(input: impl Read, happens: &SyncSender<Happens>) {
    let mut input = BufReader::new(input);
    // What nobody waits for any more is lost with the process.
    let _ = iter::from_fn(|| line(&mut input))
        .map(Happens::Line)
        .chain(iter::once(Happens::Closed))
        .try_for_each(|happened| happens.send(happened));
}

fn line(input: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    let read = input.take(LONGEST_LINE).read_until(b'\n', &mut line);
    (read.is_ok() && line.ends_with(b"\n")).then_some(line)
}
