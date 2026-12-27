//! The recording command: it runs a provider program and writes what it did
//! as a provider script. It keeps no times. The person recording marks each
//! wait by typing its name, and stops a program that stays with Ctrl+C.

use crate::{
    Program, Script, Signal,
    script::{After, Reaction, Source, Step, Then},
};
use std::{
    collections::BTreeMap,
    env,
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
    sync::mpsc::{Sender, channel},
    thread,
};

const USAGE: &str = "usage: climon2-provider-record <new script file> <program> [argument...]
While the program runs, type a name and Enter to mark a wait, and press Ctrl+C
to stop it. A second Ctrl+C kills one that goes on.";

/// Runs the recording command.
pub fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [file, program, arguments @ ..] = arguments.as_slice() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match record_to(Path::new(file), Path::new(program), arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("climon2-provider-record: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Scripts are additive, so an existing file is never replaced. It is
/// refused before the program runs, not after.
fn record_to(file: &Path, program: &Path, arguments: &[String]) -> Result<(), String> {
    let failed = |error: io::Error| format!("{}: {error}", file.display());
    if file.exists() {
        return Err(failed(io::ErrorKind::AlreadyExists.into()));
    }
    let script = record(program, arguments)?;
    let mut to = File::create_new(file).map_err(failed)?;
    to.write_all(script.text().as_bytes()).map_err(failed)
}

fn record(path: &Path, arguments: &[String]) -> Result<Script, String> {
    let program = Program::of(path).ok_or_else(|| {
        let names = Program::ALL.map(Program::name).join(", ");
        format!("{} is none of {names}", path.display())
    })?;
    let version = version(path, program)?;
    let mut command = Command::new(path);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // In a group of its own the program gets no Ctrl+C from the terminal,
    // only the one passed on once the lines before it are recorded.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let mut recording = Recording::default();
    let followed = follow(&mut child, &mut recording);
    if followed.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|error| error.to_string())?;
    followed?;
    let (then, signals) = recording.end(status)?;
    Ok(Script {
        program,
        source: Source::Recorded {
            version,
            platform: format!("{}-{}", env::consts::OS, env::consts::ARCH),
            arguments: arguments.to_vec(),
        },
        run: recording.run,
        then,
        signals,
    })
}

/// The first line the program says of its version, on either output.
fn version(path: &Path, program: Program) -> Result<String, String> {
    let output = Command::new(path)
        .args(program.version_arguments())
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let said = [output.stdout, output.stderr].concat();
    let said = String::from_utf8_lossy(&said);
    let line = said.lines().map(str::trim).find(|line| !line.is_empty());
    line.map(str::to_owned)
        .ok_or_else(|| format!("{} does not say its version", path.display()))
}

enum Event {
    Wrote(Step),
    /// One of the program's two outputs closed.
    Closed,
    NotText,
    Marked(String),
    #[cfg_attr(
        windows,
        allow(dead_code, reason = "a run is interrupted on Unix alone")
    )]
    Interrupted,
}

#[derive(Default)]
struct Recording {
    run: Vec<Step>,
    /// What it did after the first Ctrl+C.
    interrupted: Option<Vec<Step>>,
    /// Whether a second Ctrl+C killed it.
    killed: bool,
}

/// Records what `child` does until both its outputs are closed, showing it
/// to the person recording.
fn follow(child: &mut Child, recording: &mut Recording) -> Result<(), String> {
    let (happens, events) = channel();
    #[cfg(unix)]
    interrupts(happens.clone());
    let stdout = child.stdout.take().expect("a piped output");
    let stderr = child.stderr.take().expect("a piped output");
    lines(stdout, Step::Stdout, happens.clone());
    lines(stderr, Step::Stderr, happens.clone());
    thread::spawn(move || {
        for line in io::stdin().lines().map_while(Result::ok) {
            let _ = happens.send(Event::Marked(line.trim().to_owned()));
        }
    });
    let mut open = 2;
    while open > 0 {
        match events.recv().expect("the outputs are read") {
            Event::Wrote(step) => recording.wrote(step),
            Event::Closed => open -= 1,
            Event::NotText => {
                return Err(
                    "it wrote bytes that are no UTF-8 text; write this script by hand".into(),
                );
            }
            Event::Marked(name) => recording.marked(name),
            Event::Interrupted => recording.interrupt(child)?,
        }
    }
    Ok(())
}

/// Sends each line of `output`, its ending included, and then that it
/// closed. A last line may have no ending.
fn lines(output: impl Read + Send + 'static, step: fn(String) -> Step, happens: Sender<Event>) {
    thread::spawn(move || {
        let mut output = BufReader::new(output);
        let mut line = Vec::new();
        while output
            .read_until(b'\n', &mut line)
            .is_ok_and(|read| read > 0)
        {
            let text = String::from_utf8(std::mem::take(&mut line));
            let _ = happens.send(text.map_or(Event::NotText, |text| Event::Wrote(step(text))));
        }
        let _ = happens.send(Event::Closed);
    });
}

/// Turns each Ctrl+C into an event. The threads started later hold it too.
#[cfg(unix)]
fn interrupts(happens: Sender<Event>) {
    crate::signals::hold(&[Signal::SigInt]);
    thread::spawn(move || {
        crate::signals::each(&[Signal::SigInt], |_| {
            let _ = happens.send(Event::Interrupted);
        })
    });
}

impl Recording {
    fn steps(&mut self) -> &mut Vec<Step> {
        self.interrupted.as_mut().unwrap_or(&mut self.run)
    }

    fn wrote(&mut self, step: Step) {
        self.steps().push(step.clone());
        match step {
            Step::Stdout(text) => print!("{text}"),
            Step::Stderr(text) | Step::Wait(text) | Step::Starts(text) => eprint!("{text}"),
        }
        let _ = io::stdout().flush();
    }

    /// Marks a wait. A name can stand once in a script.
    fn marked(&mut self, name: String) {
        let wait = Step::Wait(name.clone());
        let taken = self.run.contains(&wait) || self.steps().contains(&wait);
        if name.is_empty() || taken {
            eprintln!("[not marked: a wait needs a name of its own]");
        } else {
            self.steps().push(wait);
            eprintln!("[wait: {name}]");
        }
    }

    fn interrupt(&mut self, child: &mut Child) -> Result<(), String> {
        if self.interrupted.is_some() {
            self.killed = true;
            return child.kill().map_err(|error| error.to_string());
        }
        self.interrupted = Some(Vec::new());
        #[cfg(unix)]
        crate::signals::interrupt(child.id());
        Ok(())
    }

    /// How the program ended, as a script says it.
    fn end(&mut self, status: ExitStatus) -> Result<(Then, BTreeMap<Signal, Reaction>), String> {
        let exit = status.code().map(u8::try_from).and_then(Result::ok);
        let Some(run) = self.interrupted.take() else {
            let code = exit.ok_or_else(|| format!("no script can say {status}"))?;
            return Ok((Then::Exit(code), BTreeMap::new()));
        };
        let then = match exit {
            Some(code) => After::Exit(code),
            None if self.killed => After::GoesOn,
            None => After::Dies,
        };
        let reaction = Reaction { run, then };
        Ok((Then::Stays, BTreeMap::from([(Signal::SigInt, reaction)])))
    }
}
