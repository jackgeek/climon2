//! `c2 web pair` (resolution #1142, items 8 to 10): pairs a browser with
//! the web monitor that runs for the climon2 home, over its command socket
//! ([`crate::control`]). It settles the address to pair at ([`choice`]),
//! shows the pairing code, with a QR code for a public address
//! ([`invitation`]), then a dialog with the check number of the browser
//! that entered the code, the address that browser used and its name, and
//! approves only when the user presses Approve there ([`approval`]).
//!
//! - It needs a web monitor that runs and a terminal, and says so with
//!   the climon2 error code when either is missing. Nothing is started
//!   then.
//! - What is typed or clicked before the dialog is drawn is dropped, and
//!   never presses a button. The one thing read before it is the line
//!   that answers which public address to pair at, when there are
//!   several: it chooses an address and approves nothing.
//! - Ending the command closes its connection, which cancels the pairing:
//!   no code is left behind.
//! - Text that came from a browser is cleaned again before it is shown,
//!   and shown in quotes.
//! - The terminal is given back as it was however the command ends
//!   ([`console`]).
use crate::{Error, control::LINE_MOST, question, state};
use approval::{Frame, Size};
use climon2_core::{config::web::Origin, exit, layout::HomeLayout};
use climon2_platform::{connection, peer, runtime::SocketStream};
use dialogue::{Dialogue, Outcome, Step};
use serde_json::Value;
use std::{
    io::{self, IsTerminal},
    path::Path,
};

mod approval;
mod choice;
mod console;
mod dialogue;
mod invitation;
mod keys;

const NO_WEB_MONITOR: &str = "no web monitor is running; start one with c2 web";
const NO_TERMINAL: &str =
    "c2 web pair needs a terminal: it shows a pairing code, and a check number to compare";

fn failure(message: impl std::fmt::Display) -> Error {
    Error::new(exit::CLIMON2_ERROR, message)
}

/// Runs `c2 web pair` in the canonical climon2 home `home`, at the public
/// address `named`, when `--address` named one. Returns 0 once a browser
/// is paired, and 128 more than the signal that stopped it, as a shell
/// reports it; every other ending is a failure with the climon2 error
/// code and its reason.
pub(crate) fn pair(home: &Path, named: Option<&Origin>) -> Result<u32, Error> {
    let home = HomeLayout::at(home).map_err(failure)?;
    let (stream, choice) = ready(&home.web(), named)?;
    let mut console = console::Console::open(stream)?;
    converse(Dialogue::at(choice, question::stated()), &mut console)
}

/// What the command needs before it says anything: a connection to the
/// web monitor that runs, a terminal, and what is known of the address
/// when `--address` named `named`.
fn ready(folder: &Path, named: Option<&Origin>) -> Result<(SocketStream, choice::Choice), Error> {
    let (stream, found) = connected(folder)?;
    needs_terminal(io::stdin().is_terminal(), io::stdout().is_terminal())?;
    let choice = choice::choice(named, &found.addresses, found.port).map_err(failure)?;
    Ok((stream, choice))
}

/// A connection to the command socket of the web monitor that the `web`
/// folder `folder` says is running, and what that web monitor's state
/// file says of it. No state file, no socket and nobody listening all
/// mean that none runs.
fn connected(folder: &Path) -> Result<(SocketStream, state::Found), Error> {
    let found = state::found(folder)?.ok_or_else(|| failure(NO_WEB_MONITOR))?;
    let stream = found.connect().map_err(|error| unreached(&error))?;
    peer::authenticate(&stream).map_err(|error| foreign(&error))?;
    Ok((stream, found))
}

/// Why the socket that the state file names could not be connected to.
fn unreached(error: &io::Error) -> Error {
    if connection::nobody_listening(error) {
        failure(NO_WEB_MONITOR)
    } else {
        failure(state::unreached(error))
    }
}

/// The refusal of a socket whose other end is not this user's process.
fn foreign(error: &io::Error) -> Error {
    failure(format!(
        "the web monitor's socket is not this user's: {error}"
    ))
}

/// Refuses to go on without a terminal, both to show the code on and to
/// read the approval from.
fn needs_terminal(input: bool, output: bool) -> Result<(), Error> {
    if input && output {
        Ok(())
    } else {
        Err(failure(NO_TERMINAL))
    }
}

/// Something the dialogue acts on.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Input {
    /// A message of the web monitor.
    Told(Value),
    /// The web monitor's connection ended, or what it sent is no message.
    Lost,
    /// What the user typed or clicked while the dialog is open, or the
    /// line that answers a question, as the terminal sent it.
    Keys(Vec<u8>),
    /// The terminal's input ended.
    Left,
    /// The terminal has another size.
    Resized,
    /// A signal stops the command.
    Stopped(u32),
}

/// The messages that the bytes of the command socket hold, a line of JSON
/// each.
#[derive(Debug, Default)]
pub(crate) struct Lines {
    /// The bytes of a line that has not ended yet.
    partial: Vec<u8>,
}

impl Lines {
    /// Takes `bytes` that the web monitor sent, and gives each message
    /// that is whole now. A line that is no JSON, and one over
    /// [`LINE_MOST`] bytes, is the connection lost: nothing after it is
    /// read.
    pub(crate) fn take(&mut self, bytes: &[u8]) -> Vec<Input> {
        self.partial.extend_from_slice(bytes);
        let mut inputs = Vec::new();
        while let Some(end) = self.partial.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.partial.drain(..=end).collect();
            let message = serde_json::from_slice(&line).ok();
            let whole = message.filter(|_| line.len() <= LINE_MOST);
            inputs.push(whole.map_or(Input::Lost, Input::Told));
        }
        if self.partial.len() >= LINE_MOST {
            inputs.push(Input::Lost);
        }
        let lost = inputs.iter().position(|input| *input == Input::Lost);
        inputs.truncate(lost.map_or(inputs.len(), |lost| lost + 1));
        inputs
    }
}

/// Where a dialogue is carried: the terminal and the web monitor's
/// connection.
pub(crate) trait Place {
    /// The terminal's size.
    fn size(&self) -> Size;
    /// What happens next, waited for.
    fn next(&mut self) -> io::Result<Input>;
    fn say(&mut self, text: &str) -> io::Result<()>;
    /// Shows the question `text`, and reads the line that answers it:
    /// what was typed before is dropped.
    fn ask(&mut self, text: &str) -> io::Result<()>;
    fn send(&mut self, message: &Value) -> io::Result<()>;
    fn draw(&mut self, frame: &Frame) -> io::Result<()>;
    fn close(&mut self) -> io::Result<()>;
}

/// Carries `dialogue` at `place` until it ends. The dialog is closed
/// before the command ends, whatever ended it.
fn converse(mut dialogue: Dialogue, place: &mut dyn Place) -> Result<u32, Error> {
    let carried = carried(&mut dialogue, place);
    let closed = place.close();
    let outcome = carried.and_then(|outcome| closed.map(|()| outcome))?;
    match outcome {
        Outcome::Paired => Ok(0),
        Outcome::Failed(reason) => Err(failure(reason)),
        Outcome::Stopped(signal) => Ok(128 + signal),
    }
}

/// Takes each step of `dialogue` and gives it each input of `place`,
/// until a step ends the command.
fn carried(dialogue: &mut Dialogue, place: &mut dyn Place) -> io::Result<Outcome> {
    let mut steps = vec![dialogue.open()];
    loop {
        if let Some(outcome) = all_taken(steps, place)? {
            return Ok(outcome);
        }
        let input = place.next()?;
        steps = dialogue.take(input, place.size());
    }
}

/// Carries out `steps` in order, up to the one that ends the command.
fn all_taken(steps: Vec<Step>, place: &mut dyn Place) -> io::Result<Option<Outcome>> {
    for step in steps {
        let ended = taken(step, place)?;
        if ended.is_some() {
            return Ok(ended);
        }
    }
    Ok(None)
}

/// Takes one `step` at `place`, or gives how the command ends.
fn taken(step: Step, place: &mut dyn Place) -> io::Result<Option<Outcome>> {
    match step {
        Step::End(outcome) => Ok(Some(outcome)),
        other => done(other, place).map(|()| None),
    }
}

/// Carries out a step that does not end the command.
fn done(step: Step, place: &mut dyn Place) -> io::Result<()> {
    match step {
        Step::Say(text) => place.say(&text),
        Step::Ask(text) => place.ask(&text),
        Step::Send(message) => place.send(&message),
        other => drawn(other, place),
    }
}

/// Carries out a step that changes what the terminal shows as a whole:
/// draws the dialog, or closes it.
fn drawn(step: Step, place: &mut dyn Place) -> io::Result<()> {
    match step {
        Step::Draw(frame) => place.draw(&frame),
        _ => place.close(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        approval::tests::{WIDE, shown},
        dialogue::{
            WENT_AWAY,
            tests::{BUILD, check, code, dialogue, ended, hello, keys, paired},
        },
        *,
    };
    use serde_json::json;
    use std::collections::VecDeque;

    /// A place that gives the inputs it was made with, then the web monitor
    /// lost, and keeps what was done at it.
    #[derive(Default)]
    struct Fake {
        inputs: VecDeque<Input>,
        /// What was said, sent and drawn, and each time the dialog was closed
        /// while it was open.
        done: Vec<String>,
        open: bool,
        /// Whether the terminal fails from now on.
        broken: bool,
    }

    impl Fake {
        fn with(inputs: Vec<Input>) -> Self {
            Self {
                inputs: inputs.into(),
                ..Self::default()
            }
        }

        fn did(&mut self, what: String) -> io::Result<()> {
            if self.broken {
                return Err(io::Error::other("the terminal is gone"));
            }
            self.done.push(what);
            Ok(())
        }
    }

    impl Place for Fake {
        fn size(&self) -> Size {
            WIDE
        }

        fn next(&mut self) -> io::Result<Input> {
            Ok(self.inputs.pop_front().unwrap_or(Input::Lost))
        }

        fn say(&mut self, text: &str) -> io::Result<()> {
            assert!(!self.open, "said over the dialog: {text:?}");
            self.did(format!("say {text}"))
        }

        fn ask(&mut self, text: &str) -> io::Result<()> {
            assert!(!self.open, "asked over the dialog: {text:?}");
            self.did(format!("ask {text}"))
        }

        fn send(&mut self, message: &Value) -> io::Result<()> {
            self.did(format!("send {message}"))
        }

        fn draw(&mut self, frame: &Frame) -> io::Result<()> {
            self.open = true;
            self.did(format!("draw {}", shown(frame)[10]))
        }

        fn close(&mut self) -> io::Result<()> {
            if !self.open {
                return Ok(());
            }
            self.open = false;
            self.done.push("close".to_owned());
            Ok(())
        }
    }

    /// What carrying the dialogue through `inputs` came to, and what was
    /// done at its place.
    fn run(inputs: Vec<Input>) -> (Result<u32, (u32, String)>, Vec<String>) {
        let mut place = Fake::with(inputs);
        let ended = converse(dialogue(), &mut place);
        assert!(!place.open, "the dialog is closed when the command ends");
        (
            ended.map_err(|error| (error.code, error.to_string())),
            place.done,
        )
    }

    /// What the dialogue says goes to the terminal and what it sends to
    /// the web monitor, until it ends: with status 0 when a browser is
    /// paired, with 128 more than a signal that stopped it, and else with
    /// the climon2 error code and the reason. The dialog is closed before
    /// anything is said after it and before the command ends.
    #[test]
    fn the_dialogue_is_carried_until_it_ends() {
        let inputs = vec![
            hello(BUILD),
            code(),
            check("Safari"),
            keys(b"\t"),
            keys(b"\r"),
            paired(),
            keys(b"ignored"),
        ];
        let (status, done) = run(inputs);
        assert_eq!(status, Ok(0));
        assert!(
            done[2].starts_with("say Pairing code: 7KQ2 M4XP\n"),
            "{done:?}"
        );
        assert_eq!(
            [&done[..2], &done[3..]].concat(),
            [
                "send {\"build\":\"0123456789abcdef\",\"type\":\"hello\"}",
                "send {\"address\":\"http://localhost:7280\",\"type\":\"pair\"}",
                "draw   [  Approve  ]   [> Cancel <]",
                "draw   [> Approve <]   [  Cancel  ]",
                "close",
                "send {\"name\":\"Safari\",\"type\":\"approve\"}",
                "say Paired \"Safari\" (browser ID 9ce2277e).\n",
            ]
        );

        let (status, done) = run(vec![hello(BUILD), code(), ended("expired")]);
        let reason = "the pairing code expired; no browser was paired".to_owned();
        assert_eq!(status, Err((125, reason)));
        assert_eq!(done.len(), 4);
        assert_eq!(done[3], "say \n");

        // The time to approve ran out while the dialog was open.
        let (status, done) = run(vec![
            hello(BUILD),
            code(),
            check("Safari"),
            ended("unanswered"),
        ]);
        assert_eq!(status.unwrap_err().0, 125);
        assert_eq!(done[4..], ["close", "say \n"]);

        let (status, done) = run(vec![hello(BUILD), code(), check("Safari"), keys(b"\x03")]);
        assert_eq!(status, Ok(130));
        assert_eq!(done[4..], ["close", "say \n"]);
        let (status, _) = run(vec![hello(BUILD), Input::Stopped(15)]);
        assert_eq!(status, Ok(143));

        let (status, done) = run(vec![hello(BUILD)]);
        assert_eq!(status, Err((125, WENT_AWAY.to_owned())));
        assert_eq!(done.len(), 3);

        // With several public addresses the question is asked at the
        // terminal, and its answer starts the pairing.
        let served = choice::tests::origins(&["https://a.example", "https://b.example"]);
        let mut place = Fake::with(vec![hello(BUILD), keys(b"x\n"), keys(b"2\n")]);
        let asking = Dialogue::at(choice::Choice::Among(served.clone()), BUILD);
        let ended = converse(asking, &mut place).unwrap_err();
        assert_eq!(ended.to_string(), WENT_AWAY);
        assert_eq!(
            place.done[1..4],
            [
                format!("ask {}", choice::question(&served)),
                format!("ask {}", choice::again(&served)),
                "send {\"address\":\"https://b.example\",\"type\":\"pair\"}".to_owned(),
            ]
        );
        let (status, done) = run(vec![]);
        assert_eq!(status, Err((125, WENT_AWAY.to_owned())));
        assert_eq!(done.len(), 2);
    }

    /// A terminal that fails ends the command with that failure, and the
    /// dialog is still closed.
    #[test]
    fn a_failing_terminal_ends_the_command_with_the_dialog_closed() {
        let mut place = Fake::with(vec![hello(BUILD), code(), check("Safari")]);
        let mut dialogue = dialogue();
        let mut steps = vec![dialogue.open()];
        for _ in 0..3 {
            for step in steps {
                assert_eq!(taken(step, &mut place).unwrap(), None);
            }
            steps = dialogue.take(place.next().unwrap(), WIDE);
        }
        for step in steps {
            taken(step, &mut place).unwrap();
        }
        assert!(place.open);
        place.broken = true;
        place.inputs.push_back(keys(b"\t"));
        let failed = converse(dialogue, &mut place).unwrap_err();
        assert_eq!(failed.to_string(), "the terminal is gone");
        assert!(!place.open);
    }

    /// Each line of the web monitor is a message, however its bytes come.
    /// A line that is no JSON and one over 65,536 bytes are the connection
    /// lost, and nothing after that is read.
    #[test]
    fn the_web_monitors_lines_are_messages_until_one_is_not() {
        let hello = || Input::Told(json!({ "type": "hello" }));
        let mut lines = Lines::default();
        assert_eq!(
            lines.take(b"{\"type\":\"hello\"}\n[1]\n{\"ty"),
            [hello(), Input::Told(json!([1]))]
        );
        assert_eq!(lines.take(b"pe\":\"hel"), []);
        assert_eq!(lines.take(b"lo\"}\n"), [hello()]);
        assert_eq!(lines.take(b""), []);
        assert_eq!(
            Lines::default().take(b"{}\nnot json\n{}\n"),
            [Input::Told(json!({})), Input::Lost]
        );
        let padded = |bytes: usize| format!("{{}}{}\n{{}}\n", " ".repeat(bytes - 3));
        assert_eq!(Lines::default().take(padded(LINE_MOST).as_bytes()).len(), 2);
        assert_eq!(
            Lines::default().take(padded(LINE_MOST + 1).as_bytes()),
            [Input::Lost]
        );
        // A line that has not ended is lost once it cannot end in time.
        let mut lines = Lines::default();
        assert_eq!(lines.take(&vec![b' '; LINE_MOST - 1]), []);
        assert_eq!(lines.take(b" "), [Input::Lost]);
    }

    /// WCMD-03: with no web monitor running the command says so with the
    /// climon2 error code: with no state file, and with one whose socket
    /// nobody listens on. Without a terminal it says that.
    #[test]
    fn no_web_monitor_and_no_terminal_are_each_refused_with_their_reason() {
        let refused = |folder: &Path| {
            let error = connected(folder).map(|_| ()).unwrap_err();
            (error.code, error.to_string())
        };
        let none = (
            125,
            "no web monitor is running; start one with c2 web".to_owned(),
        );
        let folder = crate::key_files::private_tempdir();
        assert_eq!(refused(folder.path()), none);
        let state = |socket: &Path| {
            let text = format!(
                "{{\"addresses\":[\"https://web.example.com\"],\"pid\":1,\"port\":7280,\
                 \"since\":1,\"socket\":{:?},\"started\":1,\"version\":\"1\"}}\n",
                socket.to_str().unwrap()
            );
            crate::key_files::owner_only_file_anew(folder.path().join("state.json"), text);
        };
        state(&folder.path().join("missing.sock"));
        assert_eq!(refused(folder.path()), none);
        let socket = folder.path().join("web.sock");
        let control = crate::control::Control::listen(&socket).unwrap();
        state(&socket);
        let (_stream, found) = connected(folder.path()).expect("a web monitor runs");
        assert_eq!(found.port, 7280);
        let served: Vec<String> = found.addresses.iter().map(Origin::to_string).collect();
        assert_eq!(served, ["https://web.example.com"]);
        drop(control);
        assert_eq!(refused(folder.path()), none);
        state(&folder.path().join("state.json/web.sock"));
        let (code, reason) = refused(folder.path());
        assert_eq!(code, 125);
        assert!(
            reason.starts_with("cannot reach the web monitor: "),
            "{reason}"
        );
        // A socket in a folder others can reach is not connected to.
        let runtime = crate::key_files::private_tempdir();
        let socket = runtime.path().join("web.sock");
        let _control = crate::control::Control::listen(&socket).unwrap();
        state(&socket);
        connected(folder.path()).expect("a web monitor runs");
        crate::key_files::expose_folder(runtime.path());
        let unsafe_folder = format!(
            "cannot reach the web monitor: unsafe runtime directory {}: {}",
            runtime.path().display(),
            crate::key_files::LOOSE
        );
        assert_eq!(refused(folder.path()), (125, unsafe_folder));
        crate::key_files::owner_only_file_anew(folder.path().join("state.json"), "{");
        assert_eq!(
            refused(folder.path()),
            (125, "the state file is damaged".to_owned())
        );

        assert!(needs_terminal(true, true).is_ok());
        for (input, output) in [(false, true), (true, false)] {
            assert!(needs_terminal(input, output).is_err(), "{input} {output}");
        }
        let foreign = foreign(&io::Error::other("another user"));
        let reason = "the web monitor's socket is not this user's: another user";
        assert_eq!((foreign.code, foreign.to_string().as_str()), (125, reason));
        let error = needs_terminal(false, false).unwrap_err();
        let reason =
            "c2 web pair needs a terminal: it shows a pairing code, and a check number to compare";
        assert_eq!((error.code, error.to_string()), (125, reason.to_owned()));
    }
}
