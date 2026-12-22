//! `c2 web pair` (resolution #1142, items 8 to 10): pairs a browser with
//! the web monitor that runs for the climon2 home, over its command socket
//! ([`crate::control`]). It shows the pairing code, then the check number
//! of the browser that entered it and the address that browser used, and
//! approves only when the user says so, under a name the user can change.
//!
//! - It needs a web monitor that runs and a terminal, and says so with
//!   the climon2 error code when either is missing. Nothing is started
//!   then.
//! - What is typed before a question is asked is not taken as its answer.
//! - Ending the command closes its connection, which cancels the pairing:
//!   no code is left behind.
//! - Text that came from a browser is cleaned again before it is shown,
//!   and shown in quotes.
use crate::{Error, json, page, state, supplied::Supplied};
use climon2_core::{exit, layout::HomeLayout};
use climon2_platform::{connection, peer, runtime::SocketStream, terminal};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, IsTerminal, Read, Write},
    path::Path,
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    thread,
};

/// The most bytes of one message of the command socket.
const LINE_MOST: u64 = 65_536;

const NO_WEB_MONITOR: &str = "no web monitor is running; start one with c2 web";
const NO_TERMINAL: &str =
    "c2 web pair needs a terminal: it shows a pairing code, and a check number to compare";
const NOT_UNDERSTOOD: &str =
    "the web monitor sent something this command does not understand; no browser was paired";
const WENT_AWAY: &str = "the web monitor went away before the pairing ended";

fn failure(message: impl std::fmt::Display) -> Error {
    Error::new(exit::CLIMON2_ERROR, message)
}

/// Runs `c2 web pair` in the canonical climon2 home `home`. Returns 0 once
/// a browser is paired; every other ending is a failure with the climon2
/// error code and its reason.
pub(crate) fn pair(home: &Path) -> Result<u32, Error> {
    let home = HomeLayout::at(home).map_err(failure)?;
    let (stream, port) = connected(&home.web())?;
    at_a_terminal()?;
    talk(stream, format!("http://localhost:{port}"))
}

/// Checks that the command has a terminal, and has Ctrl+C end it with
/// 130, and its connection with it.
fn at_a_terminal() -> Result<(), Error> {
    needs_terminal(io::stdin().is_terminal(), io::stdout().is_terminal())?;
    Ok(terminal::end_on_interrupt(exit::INTERRUPTED)?)
}

/// Carries the dialogue for a pairing at `address` over `stream`, between
/// the web monitor and the terminal's user.
fn talk(stream: SocketStream, address: String) -> Result<u32, Error> {
    let (sender, inputs) = mpsc::channel();
    let stream = Arc::new(stream);
    let (reading, from_web) = (Heard(Arc::clone(&stream)), sender.clone());
    thread::spawn(move || told(BufReader::new(reading), &from_web));
    thread::spawn(move || typed(io::stdin().lock(), &sender));
    let dialogue = Dialogue::at(address, page::BUILD);
    converse(dialogue, inputs, &mut io::stdout(), &mut &*stream)
}

/// The web monitor's side of the connection, read on a thread of its own
/// while the command writes to it.
struct Heard(Arc<SocketStream>);

impl Read for Heard {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buffer)
    }
}

/// A connection to the command socket of the web monitor that the `web`
/// folder `folder` says is running, and that web monitor's port. No state
/// file, no socket and nobody listening all mean that none runs.
fn connected(folder: &Path) -> Result<(SocketStream, u16), Error> {
    let found = state::found(folder)?.ok_or_else(|| failure(NO_WEB_MONITOR))?;
    let stream = SocketStream::connect(&found.socket).map_err(|error| unreached(&error))?;
    peer::authenticate(&stream).map_err(|error| foreign(&error))?;
    Ok((stream, found.port))
}

/// Why the socket that the state file names could not be connected to.
fn unreached(error: &io::Error) -> Error {
    if connection::nobody_listening(error) {
        failure(NO_WEB_MONITOR)
    } else {
        failure(format!("cannot reach the web monitor: {error}"))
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
enum Input {
    /// A message of the web monitor.
    Told(Value),
    /// The web monitor's connection ended, or what it sent is no message.
    Lost,
    /// A line the user typed, without its line end.
    Typed(String),
    /// The terminal's input ended.
    Left,
}

/// Sends each message that `web` holds, a line of JSON each, then that the
/// connection is lost.
fn told(mut web: impl BufRead, inputs: &Sender<Input>) {
    loop {
        let mut line = String::new();
        let read = web.by_ref().take(LINE_MOST).read_line(&mut line);
        let message = read.ok().filter(|_| line.ends_with('\n'));
        let message = message.and_then(|_| serde_json::from_str(&line).ok());
        let Some(message) = message else {
            let _ = inputs.send(Input::Lost);
            return;
        };
        if inputs.send(Input::Told(message)).is_err() {
            return;
        }
    }
}

/// Sends each line that `terminal` holds, without its line end, then that
/// it ended.
fn typed(terminal: impl BufRead, inputs: &Sender<Input>) {
    let lines = terminal.lines().map_while(Result::ok).map(Input::Typed);
    for input in lines.chain([Input::Left]) {
        if inputs.send(input).is_err() {
            return;
        }
    }
}

/// What the dialogue does next.
#[derive(Debug, Eq, PartialEq)]
enum Step {
    /// Shows text on the terminal.
    Say(String),
    /// Sends a message to the web monitor.
    Send(Value),
    /// Ends the command: with the browser paired, or with why not.
    End(Result<(), String>),
}

/// Carries `dialogue` through `inputs` until it ends: what it says goes
/// to `terminal`, and what it sends to `web`. Inputs that end before the
/// dialogue does are the web monitor gone.
fn converse(
    mut dialogue: Dialogue,
    inputs: impl IntoIterator<Item = Input>,
    terminal: &mut impl Write,
    web: &mut impl Write,
) -> Result<u32, Error> {
    let mut inputs = inputs.into_iter();
    let mut steps = vec![dialogue.open()];
    loop {
        for step in steps {
            if let Some(ended) = taken(step, terminal, web)? {
                return ended.map(|()| 0).map_err(failure);
            }
        }
        // Being lost ends every dialogue, so this loop ends.
        steps = dialogue.take(inputs.next().unwrap_or(Input::Lost));
    }
}

/// Takes one `step`: shows it, sends it, or gives how the command ends.
fn taken(
    step: Step,
    terminal: &mut impl Write,
    web: &mut impl Write,
) -> io::Result<Option<Result<(), String>>> {
    match step {
        Step::Say(text) => {
            let shown = terminal.write_all(text.as_bytes());
            shown.and_then(|()| terminal.flush()).map(|()| None)
        }
        Step::Send(message) => {
            let sent = web.write_all(format!("{message}\n").as_bytes());
            sent.map(|()| None)
        }
        Step::End(ended) => Ok(Some(ended)),
    }
}

/// How far the dialogue has come.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Stage {
    /// The opening was sent.
    Opening,
    /// `pair` was sent.
    Starting,
    /// The code is shown: a browser is waited for.
    Waiting,
    /// The check number is shown: the user is asked for a name. It holds
    /// the check number, as shown, and the name the browser suggested.
    Naming(String, Supplied),
    /// The user is asked to approve under the name held.
    Approving(Supplied),
    /// The approval or the cancellation was sent, with the name held.
    Ending(Supplied),
}

/// The dialogue of one `c2 web pair` with its web monitor and its user.
/// Pure: it reads and writes nothing itself.
#[derive(Debug)]
struct Dialogue {
    stage: Stage,
    /// The address the pairing is started for.
    address: String,
    /// This command's build.
    build: &'static str,
}

/// The text of the member `name` of `message`.
fn text<'a>(message: &'a Value, name: &str) -> Option<&'a str> {
    message.get(name)?.as_str()
}

/// `digits` in two groups, when it is `length` characters that `allowed`
/// admits: a code or a check number as the user reads it.
fn grouped(digits: &str, length: usize, allowed: fn(&char) -> bool) -> Option<String> {
    let exact = digits.chars().count() == length && digits.chars().all(|digit| allowed(&digit));
    let (first, second) = digits.split_at_checked(length / 2)?;
    exact.then(|| format!("{first} {second}"))
}

impl Dialogue {
    fn at(address: String, build: &'static str) -> Self {
        Self {
            stage: Stage::Opening,
            address,
            build,
        }
    }

    /// The opening: this command states its build.
    fn open(&self) -> Step {
        Step::Send(json!({ "type": "hello", "build": self.build }))
    }

    /// What `input` leads to.
    fn take(&mut self, input: Input) -> Vec<Step> {
        match input {
            Input::Told(message) => self.told(&message).unwrap_or_else(|| ended(NOT_UNDERSTOOD)),
            Input::Lost => ended(WENT_AWAY),
            Input::Typed(line) => self.typed(Some(&line)),
            Input::Left => self.typed(None),
        }
    }

    /// What a message of the web monitor leads to. None when it is not
    /// one that is in order.
    fn told(&mut self, message: &Value) -> Option<Vec<Step>> {
        match (&self.stage, text(message, "type").unwrap_or_default()) {
            (Stage::Opening, "hello") => self.greeted(message),
            (Stage::Starting, "code") => self.coded(message),
            (Stage::Waiting, "check") => self.checked(message),
            (_, kind) => self.over(kind, message),
        }
    }

    /// What any other message leads to: once the opening is done, `ended`
    /// ends the pairing as it says. Nothing else is in order.
    fn over(&mut self, kind: &str, message: &Value) -> Option<Vec<Step>> {
        let ended = kind == "ended" && self.stage != Stage::Opening;
        ended.then(|| self.ended(message)).flatten()
    }

    /// The web monitor answered the opening. One of another build is not
    /// asked for anything: its messages may mean something else.
    fn greeted(&mut self, message: &Value) -> Option<Vec<Step>> {
        let version = Supplied::new(text(message, "version")?);
        if text(message, "build")? != self.build {
            return Some(ended(&format!(
                "the web monitor that is running is climon2 {version}, another version than \
                 this command's ({}); stop it and start c2 web again to pair a browser",
                env!("CARGO_PKG_VERSION")
            )));
        }
        self.stage = Stage::Starting;
        let pair = json!({ "type": "pair", "address": self.address });
        Some(vec![Step::Send(pair)])
    }

    /// The pairing is started: the code is shown.
    fn coded(&mut self, message: &Value) -> Option<Vec<Step>> {
        let code = grouped(text(message, "code")?, 8, char::is_ascii_alphanumeric)?;
        let minutes = message.get("expires_ms")?.as_u64()? / 60_000;
        self.stage = Stage::Waiting;
        Some(vec![Step::Say(format!(
            "Pairing code: {code}\n\n\
             Open {} in the browser to pair, and enter the code there.\n\
             The code is good for {minutes} minutes and for one browser. Ctrl+C cancels.\n\
             Waiting for the browser...\n",
            self.address
        ))])
    }

    /// A browser entered the code: its check number and the address it
    /// used are shown, and the user is asked for its name.
    fn checked(&mut self, message: &Value) -> Option<Vec<Step>> {
        let members = ["check_number", "address", "suggested_name"];
        let [number, address, suggested] = json::texts(message, members)?;
        let number = grouped(number, 6, char::is_ascii_digit)?;
        let (address, suggested) = (Supplied::new(address), Supplied::name(suggested)?);
        let asked = format!(
            "\nA browser entered the code.\n  Address it used: {address}\n  \
             Check number:    {number}\n\n\
             Approve only if that browser shows the same check number.\n\
             Name for this browser, or Enter for {suggested}: "
        );
        self.stage = Stage::Naming(number, suggested);
        Some(vec![Step::Say(asked)])
    }

    /// What a typed line leads to, or the terminal's input ending. Only
    /// an answer to a question that was asked is taken: anything typed
    /// earlier is dropped. Input that ends at a question cancels.
    fn typed(&mut self, line: Option<&str>) -> Vec<Step> {
        match (self.stage.clone(), line) {
            (Stage::Naming(number, suggested), Some(line)) => {
                let name = Supplied::name(line).unwrap_or(suggested);
                let asked = format!(
                    "Approve {name} with check number {number}? Type yes to approve; \
                     anything else cancels: "
                );
                self.stage = Stage::Approving(name);
                vec![Step::Say(asked)]
            }
            (Stage::Approving(name), Some(line)) => self.answered(name, line),
            (Stage::Naming(_, name) | Stage::Approving(name), None) => self.answered(name, ""),
            _ => Vec::new(),
        }
    }

    /// The user answered `line` to the question of approving under `name`:
    /// only `yes` or `y`, in either case, approves.
    fn answered(&mut self, name: Supplied, line: &str) -> Vec<Step> {
        let answer = line.trim().to_ascii_lowercase();
        let message = if matches!(answer.as_str(), "yes" | "y") {
            json!({ "type": "approve", "name": name.text() })
        } else {
            json!({ "type": "cancel" })
        };
        self.stage = Stage::Ending(name);
        vec![Step::Send(message)]
    }

    /// The pairing ended.
    fn ended(&mut self, message: &Value) -> Option<Vec<Step>> {
        let result = text(message, "result")?;
        if result != "paired" {
            return Some(ended(unpaired(result)));
        }
        let Stage::Ending(name) = &self.stage else {
            return None;
        };
        let id = text(message, "browser")?;
        let hexadecimal = id.len() == 8 && id.chars().all(|digit| digit.is_ascii_hexdigit());
        hexadecimal.then(|| {
            vec![
                Step::Say(format!("Paired {name} (browser ID {id}).\n")),
                Step::End(Ok(())),
            ]
        })
    }
}

/// The steps that end the command as failed for `reason`, on a line of
/// its own.
fn ended(reason: &str) -> Vec<Step> {
    vec![
        Step::Say("\n".to_owned()),
        Step::End(Err(reason.to_owned())),
    ]
}

/// Why a pairing paired nobody, for each result that says so.
const UNPAIRED: [(&str, &str); 5] = [
    ("expired", "the pairing code expired; no browser was paired"),
    (
        "cancelled",
        "the pairing was cancelled; no browser was paired",
    ),
    (
        "replaced",
        "a newer pairing took this one's place; no browser was paired",
    ),
    (
        "wrong_codes",
        "five wrong codes were entered, so the pairing was cancelled; no browser was paired",
    ),
    (
        "failed",
        "the browser could not be saved, so it was not paired; the web monitor's log says why",
    ),
];

/// Why a pairing that ended as `result` paired nobody.
fn unpaired(result: &str) -> &'static str {
    let known = UNPAIRED.iter().find(|(word, _)| *word == result);
    known.map_or("the pairing ended; no browser was paired", |(_, why)| why)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const BUILD: &str = "0123456789abcdef";
    const HERE: &str = "http://localhost:7280";

    fn dialogue() -> Dialogue {
        Dialogue::at(HERE.to_owned(), BUILD)
    }

    fn hello(build: &str) -> Input {
        Input::Told(json!({ "type": "hello", "build": build, "version": "0.1.0" }))
    }

    fn code() -> Input {
        Input::Told(json!({
            "type": "code", "code": "7KQ2M4XP", "expires_ms": 120_000, "link": null,
        }))
    }

    fn check(name: &str) -> Input {
        Input::Told(json!({
            "type": "check",
            "check_number": "041977",
            "suggested_name": name,
            "address": HERE,
        }))
    }

    fn ended(result: &str) -> Input {
        Input::Told(json!({ "type": "ended", "result": result }))
    }

    fn paired() -> Input {
        Input::Told(json!({ "type": "ended", "result": "paired", "browser": "9ce2277e" }))
    }

    fn typed(line: &str) -> Input {
        Input::Typed(line.to_owned())
    }

    fn say(text: &str) -> Step {
        Step::Say(text.to_owned())
    }

    /// The steps that end the command as failed for `reason`.
    fn failed(reason: &str) -> Vec<Step> {
        vec![say("\n"), Step::End(Err(reason.to_owned()))]
    }

    /// A dialogue that took `inputs`.
    fn after(inputs: impl IntoIterator<Item = Input>) -> Dialogue {
        let mut dialogue = dialogue();
        for input in inputs {
            dialogue.take(input);
        }
        dialogue
    }

    /// WCMD-03: the whole dialogue. The code is shown in two groups with
    /// the address to open; the check number in two groups with the
    /// address the browser used; the name is asked for, then the
    /// approval; and only `yes` approves, under the name the user chose.
    #[test]
    fn the_dialogue_shows_the_code_and_the_check_number_and_asks_before_it_approves() {
        let mut dialogue = dialogue();
        assert_eq!(
            dialogue.open(),
            Step::Send(json!({ "type": "hello", "build": BUILD }))
        );
        assert_eq!(
            dialogue.take(hello(BUILD)),
            [Step::Send(json!({ "type": "pair", "address": HERE }))]
        );
        assert_eq!(
            dialogue.take(code()),
            [say("Pairing code: 7KQ2 M4XP\n\n\
                 Open http://localhost:7280 in the browser to pair, and enter the code there.\n\
                 The code is good for 2 minutes and for one browser. Ctrl+C cancels.\n\
                 Waiting for the browser...\n")]
        );
        assert_eq!(
            dialogue.take(check("Safari, iPhone")),
            [say(
                "\nA browser entered the code.\n  Address it used: \"http://localhost:7280\"\n  \
                 Check number:    041 977\n\n\
                 Approve only if that browser shows the same check number.\n\
                 Name for this browser, or Enter for \"Safari, iPhone\": "
            )]
        );
        assert_eq!(
            dialogue.take(typed("  My phone ")),
            [say(
                "Approve \"My phone\" with check number 041 977? Type yes to approve; \
                 anything else cancels: "
            )]
        );
        assert_eq!(
            dialogue.take(typed("yes")),
            [Step::Send(json!({ "type": "approve", "name": "My phone" }))]
        );
        assert_eq!(
            dialogue.take(paired()),
            [
                say("Paired \"My phone\" (browser ID 9ce2277e).\n"),
                Step::End(Ok(()))
            ]
        );
    }

    /// Enter alone keeps the name the browser suggested, and a name of
    /// nothing but spaces does too.
    #[test]
    fn enter_keeps_the_suggested_name() {
        for line in ["", "   ", "\u{1b}"] {
            let mut dialogue = after([hello(BUILD), code(), check("Safari"), typed(line)]);
            assert_eq!(
                dialogue.take(typed("y")),
                [Step::Send(json!({ "type": "approve", "name": "Safari" }))],
                "{line:?}"
            );
        }
    }

    /// Only `yes` or `y`, in either case and with spaces around, approves:
    /// anything else cancels, and so does input that ends at either
    /// question.
    #[test]
    fn only_yes_approves() {
        let asked = || after([hello(BUILD), code(), check("Safari"), typed("")]);
        for yes in ["yes", "y", "YES", "Y", " Yes "] {
            let sent = asked().take(typed(yes));
            assert_eq!(
                sent,
                [Step::Send(json!({ "type": "approve", "name": "Safari" }))]
            );
        }
        let cancel = [Step::Send(json!({ "type": "cancel" }))];
        for no in [
            "",
            "n",
            "no",
            "yess",
            "ye",
            "yes please",
            "approve",
            "Safari",
        ] {
            assert_eq!(asked().take(typed(no)), cancel, "{no:?}");
        }
        assert_eq!(asked().take(Input::Left), cancel);
        let naming = after([hello(BUILD), code(), check("Safari")]).take(Input::Left);
        assert_eq!(naming, cancel);
    }

    /// What is typed before a question is asked, or after the last one is
    /// answered, is not an answer: it is dropped, and approves nothing.
    #[test]
    fn what_is_typed_before_a_question_is_asked_is_dropped() {
        let stages = [
            vec![],
            vec![hello(BUILD)],
            vec![hello(BUILD), code()],
            vec![
                hello(BUILD),
                code(),
                check("Safari"),
                typed(""),
                typed("no"),
            ],
        ];
        for taken in stages {
            let mut dialogue = after(taken);
            let before = dialogue.stage.clone();
            for input in [typed("yes"), typed(""), Input::Left] {
                assert_eq!(dialogue.take(input), [], "{before:?}");
            }
            assert_eq!(dialogue.stage, before);
        }
        // Typed ahead of the check number, `yes` names nothing and
        // approves nothing: the questions are still asked.
        let mut dialogue = after([hello(BUILD), code(), typed("yes"), typed("yes")]);
        let asked = dialogue.take(check("Safari"));
        assert!(matches!(&asked[..], [Step::Say(_)]), "{asked:?}");
        assert!(matches!(dialogue.stage, Stage::Naming(..)));
    }

    /// A web monitor of another build is asked for nothing: the command
    /// ends naming the version that runs, cleaned.
    #[test]
    fn a_web_monitor_of_another_build_is_asked_for_nothing() {
        let other = json!({
            "type": "hello", "build": "fedcba9876543210", "version": "0.2.0\u{1b}[2J",
        });
        let reason = format!(
            "the web monitor that is running is climon2 \"0.2.0[2J\", another version than \
             this command's ({}); stop it and start c2 web again to pair a browser",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(dialogue().take(Input::Told(other)), failed(&reason));
    }

    /// Each ending that pairs nobody ends the command with its reason,
    /// whenever it comes once the opening is done.
    #[test]
    fn each_ending_that_pairs_nobody_has_its_reason() {
        for (result, reason) in [
            ("expired", "the pairing code expired; no browser was paired"),
            (
                "cancelled",
                "the pairing was cancelled; no browser was paired",
            ),
            (
                "replaced",
                "a newer pairing took this one's place; no browser was paired",
            ),
            (
                "wrong_codes",
                "five wrong codes were entered, so the pairing was cancelled; no browser was \
                 paired",
            ),
            (
                "failed",
                "the browser could not be saved, so it was not paired; the web monitor's log \
                 says why",
            ),
            ("full", "the pairing ended; no browser was paired"),
        ] {
            let stages = [
                vec![hello(BUILD)],
                vec![hello(BUILD), code()],
                vec![hello(BUILD), code(), check("Safari")],
                vec![hello(BUILD), code(), check("Safari"), typed("")],
                vec![hello(BUILD), code(), check("Safari"), typed(""), typed("y")],
            ];
            for taken in stages {
                assert_eq!(after(taken).take(ended(result)), failed(reason), "{result}");
            }
        }
    }

    /// A message that is out of order, or not shaped as this command
    /// expects, ends the command: it pairs nobody and says so. The
    /// browser is reported as paired only after an approval was sent.
    #[test]
    fn a_message_that_is_not_understood_ends_the_command() {
        let told = |message: Value| Input::Told(message);
        let approved = || vec![hello(BUILD), code(), check("Safari"), typed(""), typed("y")];
        let cases = [
            (vec![], code()),
            (vec![], ended("expired")),
            (vec![], told(json!({ "build": BUILD, "version": "1" }))),
            (vec![], told(json!({ "type": "hello", "build": BUILD }))),
            (vec![], told(json!({ "type": "hello", "version": "1" }))),
            (
                vec![],
                told(json!({ "type": "hello", "build": 7, "version": "1" })),
            ),
            (vec![], told(json!("hello"))),
            (vec![hello(BUILD)], hello(BUILD)),
            (vec![hello(BUILD)], check("Safari")),
            (
                vec![hello(BUILD)],
                told(json!({ "type": "code", "expires_ms": 1 })),
            ),
            (
                vec![hello(BUILD)],
                told(json!({ "type": "code", "code": "7KQ2M4XP" })),
            ),
            (
                vec![hello(BUILD)],
                told(json!({ "type": "code", "code": "7KQ2M4XP", "expires_ms": "1" })),
            ),
            (
                vec![hello(BUILD)],
                told(json!({ "type": "code", "code": "7KQ2M4X", "expires_ms": 1 })),
            ),
            (
                vec![hello(BUILD)],
                told(json!({ "type": "code", "code": "7KQ2M4XPQ", "expires_ms": 1 })),
            ),
            (
                vec![hello(BUILD)],
                told(json!({ "type": "code", "code": "7KQ2\u{1b}4XP", "expires_ms": 1 })),
            ),
            (
                vec![hello(BUILD)],
                told(json!({ "type": "code", "code": "7KQ2M4Xé", "expires_ms": 1 })),
            ),
            (vec![hello(BUILD), code()], code()),
            (vec![hello(BUILD), code()], paired()),
            (
                vec![hello(BUILD), code()],
                told(
                    json!({ "type": "check", "check_number": "04197", "suggested_name": "S", "address": HERE }),
                ),
            ),
            (
                vec![hello(BUILD), code()],
                told(
                    json!({ "type": "check", "check_number": "0419777", "suggested_name": "S", "address": HERE }),
                ),
            ),
            (
                vec![hello(BUILD), code()],
                told(
                    json!({ "type": "check", "check_number": "04197a", "suggested_name": "S", "address": HERE }),
                ),
            ),
            (
                vec![hello(BUILD), code()],
                told(
                    json!({ "type": "check", "check_number": 41977, "suggested_name": "S", "address": HERE }),
                ),
            ),
            (
                vec![hello(BUILD), code()],
                told(
                    json!({ "type": "check", "check_number": "041977", "suggested_name": "", "address": HERE }),
                ),
            ),
            (
                vec![hello(BUILD), code()],
                told(json!({ "type": "check", "check_number": "041977", "address": HERE })),
            ),
            (
                vec![hello(BUILD), code()],
                told(json!({ "type": "check", "check_number": "041977", "suggested_name": "S" })),
            ),
            (vec![hello(BUILD), code(), check("Safari")], check("Safari")),
            (vec![hello(BUILD), code(), check("Safari")], paired()),
            (
                vec![hello(BUILD), code(), check("Safari"), typed("")],
                paired(),
            ),
            (approved(), told(json!({ "type": "ended" }))),
            (
                approved(),
                told(json!({ "type": "ended", "result": "paired" })),
            ),
            (
                approved(),
                told(json!({ "type": "ended", "result": "paired", "browser": "9ce2277" })),
            ),
            (
                approved(),
                told(json!({ "type": "ended", "result": "paired", "browser": "9ce2277e0" })),
            ),
            (
                approved(),
                told(json!({ "type": "ended", "result": "paired", "browser": "9ce2277g" })),
            ),
            (approved(), told(json!({ "type": "unpaired" }))),
            (approved(), told(json!(null))),
        ];
        for (taken, input) in cases {
            let shown = format!("{input:?}");
            assert_eq!(after(taken).take(input), failed(NOT_UNDERSTOOD), "{shown}");
        }
        assert_eq!(after(approved()).take(Input::Lost), failed(WENT_AWAY));
    }

    /// Text that came from a browser is cleaned before it is shown, and
    /// shown in quotes.
    #[test]
    fn text_from_a_browser_is_cleaned_before_it_is_shown() {
        let mut dialogue = after([hello(BUILD), code()]);
        let hostile = json!({
            "type": "check",
            "check_number": "041977",
            "suggested_name": "\u{1b}[2JEvil\"\r\nApprove",
            "address": "http://localhost:7280\r\n\u{1b}[1A",
        });
        let [Step::Say(asked)] = &dialogue.take(Input::Told(hostile))[..] else {
            panic!("it asks for a name");
        };
        assert!(
            asked.contains("Address it used: \"http://localhost:7280[1A\"\n"),
            "{asked}"
        );
        assert!(
            asked.ends_with("Enter for \"[2JEvil\\\"Approve\": "),
            "{asked}"
        );
        assert!(!asked.contains(['\u{1b}', '\r']), "{asked}");
    }

    /// Groups of half the length each, and nothing for text of another
    /// length or with a character that is not allowed.
    #[test]
    fn a_code_is_grouped_only_when_it_is_whole() {
        let digit: fn(&char) -> bool = char::is_ascii_digit;
        assert_eq!(grouped("041977", 6, digit).as_deref(), Some("041 977"));
        assert_eq!(grouped("12345678", 8, digit).as_deref(), Some("1234 5678"));
        for other in [
            "",
            "04197",
            "0419777",
            "04197x",
            "０４１９７７",
            "é4197",
            "0é197",
        ] {
            assert_eq!(grouped(other, 6, digit), None, "{other}");
        }
    }

    /// What the dialogue says goes to the terminal and what it sends to
    /// the web monitor, a line each, until it ends: with status 0 when a
    /// browser is paired, and else with the climon2 error code and the
    /// reason. Inputs that end first are the web monitor gone.
    #[test]
    fn the_dialogue_is_carried_until_it_ends() {
        let run = |inputs: Vec<Input>| {
            let (mut terminal, mut web) = (Vec::new(), Vec::new());
            let ended = converse(dialogue(), inputs, &mut terminal, &mut web);
            let ended = ended.map_err(|error| (error.code, error.to_string()));
            let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
            (ended, text(terminal), text(web))
        };
        let inputs = vec![
            hello(BUILD),
            code(),
            check("Safari"),
            typed(""),
            typed("yes"),
            paired(),
            typed("ignored"),
        ];
        let (status, terminal, web) = run(inputs);
        assert_eq!(status, Ok(0));
        assert!(
            terminal.starts_with("Pairing code: 7KQ2 M4XP\n"),
            "{terminal}"
        );
        assert!(terminal.ends_with("Paired \"Safari\" (browser ID 9ce2277e).\n"));
        assert_eq!(
            web,
            "{\"build\":\"0123456789abcdef\",\"type\":\"hello\"}\n\
             {\"address\":\"http://localhost:7280\",\"type\":\"pair\"}\n\
             {\"name\":\"Safari\",\"type\":\"approve\"}\n"
        );

        let (status, terminal, web) = run(vec![hello(BUILD), code(), ended("expired")]);
        let reason = "the pairing code expired; no browser was paired".to_owned();
        assert_eq!(status, Err((125, reason)));
        assert!(
            terminal.ends_with("Waiting for the browser...\n\n"),
            "{terminal}"
        );
        assert_eq!(web.lines().count(), 2);

        let (status, _, web) = run(vec![hello(BUILD)]);
        assert_eq!(status, Err((125, WENT_AWAY.to_owned())));
        assert_eq!(web.lines().count(), 2);
        let (status, terminal, web) = run(vec![]);
        assert_eq!(status, Err((125, WENT_AWAY.to_owned())));
        assert_eq!((terminal.as_str(), web.lines().count()), ("\n", 1));
    }

    fn inputs(read: impl FnOnce(&Sender<Input>)) -> Vec<Input> {
        let (sender, inputs) = mpsc::channel();
        read(&sender);
        drop(sender);
        inputs.into_iter().collect()
    }

    /// Each line of the web monitor is a message; the end of its
    /// connection, a line that is no JSON, one that has no end and one
    /// over 65,536 bytes each end the reading as lost.
    #[test]
    fn the_web_monitors_lines_are_messages_until_one_is_not() {
        let told = |text: String| inputs(|sender| told(Cursor::new(text), sender));
        let hello = Input::Told(json!({ "type": "hello" }));
        assert_eq!(
            told("{\"type\":\"hello\"}\n[1]\n".to_owned()),
            [hello, Input::Told(json!([1])), Input::Lost]
        );
        assert_eq!(told(String::new()), [Input::Lost]);
        assert_eq!(told("not json\n{}\n".to_owned()), [Input::Lost]);
        assert_eq!(told("{}".to_owned()), [Input::Lost]);
        let padded = |bytes: usize| format!("{{}}{}\n{{}}\n", " ".repeat(bytes - 3));
        let most = usize::try_from(LINE_MOST).unwrap();
        assert_eq!(told(padded(most)).len(), 3);
        assert_eq!(told(padded(most + 1)), [Input::Lost]);
        // Nobody listens any more: the reading ends.
        let (sender, receiver) = mpsc::channel();
        drop(receiver);
        super::told(Cursor::new("{}\n{}\n"), &sender);
    }

    /// Each line typed is an input, without its line end, and the end of
    /// the terminal's input is one too.
    #[test]
    fn typed_lines_are_inputs_until_the_input_ends() {
        let lines = inputs(|sender| super::typed(Cursor::new("yes\r\n\n My phone \nlast"), sender));
        assert_eq!(
            lines,
            [
                typed("yes"),
                typed(""),
                typed(" My phone "),
                typed("last"),
                Input::Left
            ]
        );
        let (sender, receiver) = mpsc::channel();
        drop(receiver);
        super::typed(Cursor::new("a\nb\n"), &sender);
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
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(refused(folder.path()), none);
        let state = |socket: &Path| {
            let text = format!(
                "{{\"pid\":1,\"port\":7280,\"since\":1,\"socket\":{:?},\"version\":\"1\"}}\n",
                socket.to_str().unwrap()
            );
            std::fs::write(folder.path().join("state.json"), text).unwrap();
        };
        state(&folder.path().join("missing.sock"));
        assert_eq!(refused(folder.path()), none);
        let socket = folder.path().join("web.sock");
        let control = crate::control::Control::listen(&socket).unwrap();
        state(&socket);
        let (_stream, port) = connected(folder.path()).expect("a web monitor runs");
        assert_eq!(port, 7280);
        drop(control);
        assert_eq!(refused(folder.path()), none);
        state(&folder.path().join("state.json/web.sock"));
        let (code, reason) = refused(folder.path());
        assert_eq!(code, 125);
        assert!(
            reason.starts_with("cannot reach the web monitor: "),
            "{reason}"
        );
        std::fs::write(folder.path().join("state.json"), "{").unwrap();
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
