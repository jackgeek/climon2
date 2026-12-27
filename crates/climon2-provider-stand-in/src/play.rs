//! The installed program: it tells its test how it was called, plays the
//! script it is given and says how it is stopped before it stops.

use crate::{
    Script, Signal,
    script::{After, Reaction, Step, Then},
    wire::{Called, End, FromProgram, ToProgram, address_file, receive, send},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, BufReader, Write},
    net::TcpStream,
    process::{Command, ExitCode, Stdio},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

/// What the program exits with when it plays nothing.
const NOT_PLAYED: u8 = 125;

/// Runs the installed program.
pub fn main() -> ExitCode {
    #[cfg(unix)]
    crate::signals::hold_all();
    let failure = match call() {
        Ok((script, player)) => player.play(&script),
        Err(failure) => failure,
    };
    eprintln!("climon2 provider stand-in: {failure}");
    ExitCode::from(NOT_PLAYED)
}

/// Tells the test of this call. The script it answers with, or why there
/// is none.
fn call() -> Result<(Script, Player), String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let file = address_file(&program);
    let address = std::fs::read_to_string(&file)
        .map_err(|error| format!("not installed by a test: {}: {error}", file.display()))?;
    let test = TcpStream::connect(address).map_err(|error| format!("its test is gone: {error}"))?;
    let mut from_test = BufReader::new(test.try_clone().map_err(|error| error.to_string())?);
    send(&test, &FromProgram::Called(called()));
    let script = match receive(&mut from_test) {
        Some(ToProgram::Play(script)) => script,
        Some(ToProgram::Refuse(why)) => return Err(why),
        _ => return Err("its test is gone".to_owned()),
    };
    #[cfg(windows)]
    if !script.signals.is_empty() {
        return Err("a script's signals are not played on Windows yet (WPLG-07)".to_owned());
    }
    let (happens, events) = channel();
    listen(from_test, happens);
    let player = Player {
        test,
        events,
        signals: script.signals.clone(),
        released: BTreeSet::new(),
        reacting: false,
    };
    Ok((script, player))
}

fn called() -> Called {
    let text = |value: std::ffi::OsString| value.to_string_lossy().into_owned();
    Called {
        pid: std::process::id(),
        arguments: std::env::args_os().skip(1).map(text).collect(),
        environment: std::env::vars_os()
            .map(|(name, value)| (text(name), text(value)))
            .collect(),
    }
}

/// Something that happens to the program while it plays.
enum Event {
    Released(String),
    Noted,
    TestGone,
    #[cfg_attr(windows, allow(dead_code, reason = "Ctrl+Break comes with WPLG-07"))]
    Signal(Signal),
}

/// Starts the threads that turn what the test and the system say into
/// events.
fn listen(mut from_test: BufReader<TcpStream>, happens: Sender<Event>) {
    #[cfg(unix)]
    {
        let happens = happens.clone();
        thread::spawn(move || {
            crate::signals::each_of_all(|signal| {
                let _ = happens.send(Event::Signal(signal));
            })
        });
    }
    thread::spawn(move || {
        while let Some(message) = receive(&mut from_test) {
            let _ = happens.send(match message {
                ToProgram::Release(name) => Event::Released(name),
                _ => Event::Noted,
            });
        }
        let _ = happens.send(Event::TestGone);
    });
}

struct Player {
    test: TcpStream,
    events: Receiver<Event>,
    signals: BTreeMap<Signal, Reaction>,
    released: BTreeSet<String>,
    /// Whether a signal is being answered. Another that comes meanwhile is
    /// recorded and does nothing else.
    reacting: bool,
}

/// Why the program stops playing.
enum Stop {
    Ends(End),
    TestGone,
}

impl Player {
    /// Plays `script` and ends the process as it says. It returns only when
    /// the test is gone, with the words that say so.
    fn play(mut self, script: &Script) -> String {
        let played = self.steps(&script.run).and_then(|()| self.then(script));
        if let Err(Stop::Ends(end)) = played {
            send(&self.test, &FromProgram::Ending(end.clone()));
            self.noted();
            match end {
                End::Exited(code) => std::process::exit(code.into()),
                #[cfg(unix)]
                End::Signalled(signal) => crate::signals::die_of(signal),
                _ => std::process::exit(1),
            }
        }
        "its test ended first".to_owned()
    }

    fn then(&mut self, script: &Script) -> Result<(), Stop> {
        match script.then {
            Then::Exit(code) => Err(Stop::Ends(End::Exited(code))),
            Then::Stays => loop {
                self.next()?;
            },
        }
    }

    fn steps(&mut self, steps: &[Step]) -> Result<(), Stop> {
        for step in steps {
            while let Ok(event) = self.events.try_recv() {
                self.take(event)?;
            }
            match step {
                Step::Stdout(text) => written(io::stdout(), text)?,
                Step::Stderr(text) => written(io::stderr(), text)?,
                Step::Wait(name) => self.wait(name)?,
                Step::Starts(word) => start_another(word),
            }
        }
        Ok(())
    }

    fn wait(&mut self, name: &str) -> Result<(), Stop> {
        send(&self.test, &FromProgram::AtWait(name.to_owned()));
        while !self.released.contains(name) {
            self.next()?;
        }
        Ok(())
    }

    /// Waits for the next event and takes it.
    fn next(&mut self) -> Result<(), Stop> {
        let event = self.events.recv().unwrap_or(Event::TestGone);
        self.take(event)
    }

    fn take(&mut self, event: Event) -> Result<(), Stop> {
        match event {
            Event::Released(name) => {
                self.released.insert(name);
            }
            Event::Noted => {}
            Event::TestGone => return Err(Stop::TestGone),
            Event::Signal(signal) => {
                send(&self.test, &FromProgram::Signal(signal));
                if !self.reacting {
                    return self.react(signal);
                }
            }
        }
        Ok(())
    }

    fn react(&mut self, signal: Signal) -> Result<(), Stop> {
        let Some(reaction) = self.signals.get(&signal).cloned() else {
            return Err(Stop::Ends(End::Signalled(signal)));
        };
        self.reacting = true;
        self.steps(&reaction.run)?;
        self.reacting = false;
        match reaction.then {
            After::Exit(code) => Err(Stop::Ends(End::Exited(code))),
            After::Dies => Err(Stop::Ends(End::Signalled(signal))),
            After::GoesOn => Ok(()),
        }
    }

    /// Waits until the end is in the record, so that whoever sees the
    /// process gone finds it there.
    fn noted(&self) {
        while !matches!(
            self.events.recv(),
            Ok(Event::Noted | Event::TestGone) | Err(_)
        ) {}
    }
}

/// Starts this program once more, called with `word`. It holds none of this
/// one's streams.
#[expect(
    clippy::zombie_processes,
    reason = "what is under test is what becomes of a program nobody waits for"
)]
fn start_another(word: &str) {
    let program = std::env::current_exe().expect("this program's file");
    Command::new(program)
        .arg(word)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the stand-in again");
}

fn written(mut to: impl Write, text: &str) -> Result<(), Stop> {
    to.write_all(text.as_bytes())
        .and_then(|()| to.flush())
        .map_err(|_| Stop::Ends(End::OutputClosed))
}
