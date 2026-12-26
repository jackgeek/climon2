//! A plugin as a program: the one argument it serves for, and the loop
//! that carries a [`Session`] over its standard streams.
use crate::{
    Clock, Plugin, Session, System, Transport,
    session::{Broken, Next},
};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    iter,
    process::ExitCode,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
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

/// Serves the host at the other end of `input` and `output` until it says
/// `stop`, closes `input` or takes no more output. The transport is gone,
/// with everything it started, when this returns.
///
/// # Errors
///
/// When the host broke the contract or `output` failed.
pub fn serve<T: Transport>(
    plugin: &'static Plugin,
    input: impl Read + Send + 'static,
    mut output: impl Write,
    clock: &impl Clock,
) -> io::Result<()> {
    let (lines, inbox) = mpsc::channel();
    // It ends with the input, or with this process.
    thread::spawn(move || listen(input, &lines));
    let mut session = Session::<T>::new(plugin);
    loop {
        let next = take(&mut session, &inbox, clock)?;
        write(&mut output, &session.said())?;
        if next == Next::Ends {
            return Ok(());
        }
    }
}

fn write(output: &mut impl Write, said: &[u8]) -> io::Result<()> {
    output.write_all(said)?;
    output.flush()
}

/// Hands the session the next thing that happens: a line, the time it waits
/// for, or the end of its input, which is a `stop`.
fn take<T: Transport>(
    session: &mut Session<T>,
    inbox: &Receiver<Vec<u8>>,
    clock: &impl Clock,
) -> io::Result<Next> {
    match clock.wait(inbox, session.wakes()) {
        Ok(line) => session.hear(clock.now(), &line).map_err(broken),
        Err(RecvTimeoutError::Timeout) => {
            session.wake(clock.now());
            Ok(Next::Goes)
        }
        Err(RecvTimeoutError::Disconnected) => Ok(Next::Ends),
    }
}

/// The line itself is not told: it may hold anything.
fn broken(_: Broken) -> io::Error {
    io::Error::other("a line on standard input is no message of the contract")
}

/// Sends each whole line of `input` on, and hangs up when it ends. A line
/// past the contract's limit, or one cut off, is the end too.
fn listen(input: impl Read, lines: &Sender<Vec<u8>>) {
    let mut input = BufReader::new(input);
    // A line nobody waits for any more is lost with the process.
    let _ = iter::from_fn(|| line(&mut input)).try_for_each(|line| lines.send(line));
}

fn line(input: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    let read = input.take(LONGEST_LINE).read_until(b'\n', &mut line);
    (read.is_ok() && line.ends_with(b"\n")).then_some(line)
}
