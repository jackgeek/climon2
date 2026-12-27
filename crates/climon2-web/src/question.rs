//! One question of a `c2 web` command to the web monitor that runs for
//! its climon2 home, over that web monitor's command socket
//! ([`crate::control`]): the opening and the question go out together, and
//! the one answer is waited for, [`WITHIN`] by the command's clock at
//! most.
//!
//! - No state file, no socket and nobody listening all mean that no web
//!   monitor runs. That is an answer of its own, and no failure.
//! - A socket whose other end is not this user's process is sent nothing,
//!   and one in a folder that others than the user can reach is not
//!   connected to.
//! - What leads to the web monitor, its state file and its socket, and
//!   cannot be used is named in the answer.
//! - A web monitor that does not answer is left as it is: nothing here
//!   stops a process.
//! - A web monitor of another build answers `reread` alone, which is the
//!   same in every version. For any other question the command is told
//!   which version runs.
use crate::{
    clock::Clock,
    page,
    pair::{Input, Lines},
    state::{self, Found},
};
use climon2_platform::{
    connection, peer,
    runtime::SocketStream,
    waiting::{self, Interest, Watch},
};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

/// How long a web monitor has to answer.
pub(crate) const WITHIN: Duration = Duration::from_secs(5);
/// How long one wait for its answer lasts before the clock is read again.
const TICK: Duration = Duration::from_millis(20);
const READ_BYTES: usize = 4096;

/// What a command asks, and the message that answers it, each by its
/// `type`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Question {
    asks: &'static str,
    answer: &'static str,
}

/// The files of paired browsers and of passkeys changed: read them again.
const REREAD: Question = Question {
    asks: "reread",
    answer: "reread_done",
};

/// Who is connected now.
pub(crate) const LIST: Question = Question {
    asks: "list",
    answer: "list",
};

/// Where the web monitor runs, and how full it is.
pub(crate) const STATUS: Question = Question {
    asks: "status",
    answer: "status",
};

/// Has the web monitor that the `web` folder `folder` says is running read
/// the files of paired browsers and of passkeys again, waiting for its
/// answer by `clock`. True when it said that it did, and when none runs.
/// False when one may run and did not confirm.
pub(crate) fn read_again(folder: &Path, clock: &mut dyn Clock) -> bool {
    match put(folder, REREAD, clock) {
        Reply::NoneRuns | Reply::Said(_) => true,
        Reply::Silent(_) | Reply::Other(_) => false,
    }
}

/// Whether the web monitor that the `web` folder `folder` says is running
/// said that it read its files again, before `until` came by `clock`.
/// False for everything else: none found, no answer, or no answer in time.
pub(crate) fn confirmed(folder: &Path, clock: &mut dyn Clock, until: Duration) -> bool {
    match put_until(folder, REREAD, clock, Some(until)) {
        Reply::Said(_) => true,
        Reply::NoneRuns | Reply::Silent(_) | Reply::Other(_) => false,
    }
}

/// When an answer is given up, for a question put now by `clock`:
/// [`WITHIN`] from now.
pub(crate) fn deadline(clock: &mut dyn Clock) -> Duration {
    clock.now().monotonic + WITHIN
}

/// The build that this command states in its opening: the build of the
/// page compiled into it ([`page::BUILD`]). A test build states the one
/// that `CLIMON2_WEB_COMMAND_BUILD` names, so that a test can put a
/// command of another build before a web monitor: compiled only with
/// `test-hooks`, which release builds never enable (ADR 0004).
pub(crate) fn stated() -> &'static str {
    #[cfg(feature = "test-hooks")]
    if let Ok(named) = std::env::var("CLIMON2_WEB_COMMAND_BUILD") {
        return Box::leak(named.into_boxed_str());
    }
    page::BUILD
}

/// What became of a question.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Reply {
    /// No web monitor runs.
    NoneRuns,
    /// The web monitor's answer.
    Said(Value),
    /// A web monitor may run, and gave no answer. It was not asked when a
    /// reason is held here: why its state file or its socket could not be
    /// used.
    Silent(Option<String>),
    /// A web monitor of another build runs, and gave no answer: the
    /// version it says it is.
    Other(String),
}

/// Asks the web monitor that the `web` folder `folder` says is running
/// `question`, and waits for its answer by `clock`.
pub(crate) fn put(folder: &Path, question: Question, clock: &mut dyn Clock) -> Reply {
    put_until(folder, question, clock, None)
}

/// Asks the web monitor that the `web` folder `folder` says is running
/// `question`, and waits for its answer until `until` comes by `clock`:
/// with none given, for [`WITHIN`] from the moment the question is put.
fn put_until(
    folder: &Path,
    question: Question,
    clock: &mut dyn Clock,
    until: Option<Duration>,
) -> Reply {
    match state::found(folder) {
        Ok(None) => Reply::NoneRuns,
        Ok(Some(found)) => ask(&found, question, clock, until),
        Err(error) => Reply::Silent(Some(state::unreadable(folder, &error))),
    }
}

/// Asks the web monitor that `found` says is running `question`, as
/// [`put_until`] does. Only its socket decides whether one runs: what a
/// killed web monitor left behind names a socket on which nobody listens.
pub(crate) fn ask(
    found: &Found,
    question: Question,
    clock: &mut dyn Clock,
    until: Option<Duration>,
) -> Reply {
    match found.connect() {
        // A failure on the way is no answer.
        Ok(stream) => asked(stream, question, clock, until).unwrap_or(Reply::Silent(None)),
        Err(error) => nobody(&error),
    }
}

/// What a socket that could not be connected to, for `error`, says of a
/// web monitor: none runs when nobody listens there, and why it was not
/// asked otherwise.
fn nobody(error: &io::Error) -> Reply {
    if connection::nobody_listening(error) {
        Reply::NoneRuns
    } else {
        Reply::Silent(Some(state::unreached(error)))
    }
}

/// What the command sends: the opening and its question, which need no
/// answer in between. A web monitor of another build closes the
/// connection for a question it does not take from one.
///
/// These bytes are the same in every version for `reread`: the opening
/// and that question never change, so a command of any later version can
/// still shut out the browsers of a web monitor that runs
/// (web-control protocol, Opening).
fn asking(question: Question, build: &str) -> String {
    let hello = json!({ "type": "hello", "build": build });
    format!("{hello}\n{}\n", json!({ "type": question.asks }))
}

/// Puts `question` to the web monitor at the other end of `stream`, and
/// waits for its answer until `until` comes by `clock`. A socket that
/// is not this user's is a failure: nothing is sent then.
fn asked(
    mut stream: SocketStream,
    question: Question,
    clock: &mut dyn Clock,
    until: Option<Duration>,
) -> io::Result<Reply> {
    peer::authenticate(&stream)?;
    let build = stated();
    stream.write_all(asking(question, build).as_bytes())?;
    stream.set_nonblocking(true)?;
    let mut hearing = Hearing {
        answer: question.answer,
        build,
        lines: Lines::default(),
        other: None,
    };
    let until = until.unwrap_or_else(|| deadline(clock));
    answered(&mut stream, &mut hearing, clock, until)
}

/// What a command has heard of the web monitor so far.
struct Hearing {
    /// The `type` of the answer it waits for.
    answer: &'static str,
    /// The build this command stated.
    build: &'static str,
    lines: Lines,
    /// The version of a web monitor whose opening stated another build.
    other: Option<String>,
}

impl Hearing {
    /// What no answer comes to: a web monitor of another build, when its
    /// opening said so, and one that is silent otherwise.
    fn unanswered(&self) -> Reply {
        self.other.clone().map_or(Reply::Silent(None), Reply::Other)
    }

    /// What one message of the web monitor says of the question: its
    /// answer, none for its opening, which says nothing of it, and no
    /// answer for anything else.
    fn takes(&mut self, input: &Input) -> Option<Reply> {
        let Input::Told(message) = input else {
            return Some(self.unanswered());
        };
        match message["type"].as_str() {
            Some(kind) if kind == self.answer => Some(Reply::Said(message.clone())),
            Some("hello") => {
                self.other = other(message, self.build);
                None
            }
            _ => Some(self.unanswered()),
        }
    }
}

/// The version of the web monitor whose opening is `hello`, when that
/// states another build than `build`, this command's.
fn other(hello: &Value, build: &str) -> Option<String> {
    let version = hello["version"].as_str().unwrap_or_default();
    (hello["build"] != build).then(|| version.to_owned())
}

/// Waits until the web monitor at the other end of `stream` answers, or
/// `until` comes by `clock`.
fn answered(
    stream: &mut SocketStream,
    hearing: &mut Hearing,
    clock: &mut dyn Clock,
    until: Duration,
) -> io::Result<Reply> {
    let mut reply = waited(stream, hearing)?;
    while waits_on(reply.is_none(), clock, until)? {
        reply = waited(stream, hearing)?;
    }
    Ok(reply.unwrap_or_else(|| hearing.unanswered()))
}

/// Whether the command waits on: it is `unanswered` yet, and `until` has
/// not come by `clock`. The wait that ends here is then one more turn of
/// the command.
fn waits_on(unanswered: bool, clock: &mut dyn Clock, until: Duration) -> io::Result<bool> {
    let on = unanswered && clock.now().monotonic < until;
    if on {
        clock.turn_ended()?;
    }
    Ok(on)
}

/// Waits a moment for the web monitor to send something on `stream`, and
/// gives what [`heard`] makes of it.
fn waited(stream: &mut SocketStream, hearing: &mut Hearing) -> io::Result<Option<Reply>> {
    let waited = waiting::wait(&mut [Watch::new(&*stream, Interest::Read)], TICK);
    waited
        .map(drop)
        .or_else(|error| only(io::ErrorKind::Interrupted, error))?;
    heard(stream, hearing)
}

/// An `error` of the kind `kind` found nothing and is no failure: a wait
/// that a signal interrupted, and a read that would have to wait. Any
/// other is passed up.
fn only(kind: io::ErrorKind, error: io::Error) -> io::Result<()> {
    if error.kind() == kind {
        Ok(())
    } else {
        Err(error)
    }
}

/// Reads once what the web monitor sent, without waiting: its answer, no
/// answer when it ended the connection or sent anything but its opening
/// first, and none while more may come.
fn heard(stream: &mut SocketStream, hearing: &mut Hearing) -> io::Result<Option<Reply>> {
    let mut buffer = [u8::default(); READ_BYTES];
    match stream.read(&mut buffer) {
        Ok(0) => Ok(Some(hearing.unanswered())),
        Ok(read) => {
            let inputs = hearing.lines.take(&buffer[..read]);
            Ok(inputs.iter().find_map(|input| hearing.takes(input)))
        }
        Err(error) => only(io::ErrorKind::WouldBlock, error).map(|()| None),
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from the web-control protocol's Opening
    // and Rules, and from resolution #1142, item 16.
    use super::*;
    use crate::key_files;
    use crate::revoke::tests::{DONE, Folder, HELLO, SECOND, Stepping, monitor};

    /// The opening of a web monitor of this command's own build.
    fn own() -> &'static str {
        let hello = json!({ "type": "hello", "build": page::BUILD, "version": "0.4.0" });
        Box::leak(hello.to_string().into_boxed_str())
    }

    fn hearing(answer: &'static str) -> Hearing {
        Hearing {
            answer,
            build: page::BUILD,
            lines: Lines::default(),
            other: None,
        }
    }

    fn told(text: &str) -> Input {
        Input::Told(serde_json::from_str(text).unwrap())
    }

    /// A wait that a signal interrupted goes on, as does a read that
    /// would have to wait. Any other failure of either ends the wait.
    #[test]
    fn only_an_interrupted_wait_goes_on() {
        let (interrupted, blocked) = (io::ErrorKind::Interrupted, io::ErrorKind::WouldBlock);
        assert!(only(interrupted, io::Error::from(interrupted)).is_ok());
        assert!(only(blocked, io::Error::from(blocked)).is_ok());
        assert!(only(blocked, io::Error::from(interrupted)).is_err());
        let failed = only(interrupted, io::Error::from(io::ErrorKind::InvalidInput));
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    /// A message without a type, one whose type is no text and one of
    /// another type are no answer; the opening alone says nothing yet.
    #[test]
    fn only_the_answer_of_the_question_is_its_answer() {
        let mut reread = hearing("reread_done");
        let done = serde_json::from_str(DONE).unwrap();
        assert_eq!(reread.takes(&told(DONE)), Some(Reply::Said(done)));
        assert_eq!(reread.takes(&told(own())), None);
        assert_eq!(
            reread.takes(&told("{\"type\":7}")),
            Some(Reply::Silent(None))
        );
        assert_eq!(reread.takes(&told("{}")), Some(Reply::Silent(None)));
        let asked = "{\"type\":\"reread\"}";
        assert_eq!(reread.takes(&told(asked)), Some(Reply::Silent(None)));
        assert_eq!(reread.takes(&Input::Lost), Some(Reply::Silent(None)));
        let list = "{\"type\":\"list\",\"browsers\":[]}";
        assert_eq!(reread.takes(&told(list)), Some(Reply::Silent(None)));
        let said = Reply::Said(serde_json::from_str(list).unwrap());
        assert_eq!(hearing("list").takes(&told(list)), Some(said));
        assert_eq!(
            hearing("list").takes(&told(DONE)),
            Some(Reply::Silent(None))
        );
    }

    /// W, Opening: a web monitor whose opening states another build is
    /// named by its version when it gives no answer, whatever ends the
    /// wait. One of this command's build is not, and neither is one that
    /// answers.
    #[test]
    fn a_web_monitor_of_another_build_is_named_by_its_version() {
        let other = || Some(Reply::Other("0.4.0".to_owned()));
        let mut list = hearing("list");
        assert_eq!(list.takes(&told(HELLO)), None);
        assert_eq!(list.unanswered(), Reply::Other("0.4.0".to_owned()));
        assert_eq!(list.takes(&Input::Lost), other());
        assert_eq!(list.takes(&told("{\"type\":\"ended\"}")), other());
        let answer = "{\"type\":\"list\"}";
        let said = Reply::Said(serde_json::from_str(answer).unwrap());
        assert_eq!(list.takes(&told(answer)), Some(said));
        // Its own build's opening after it takes the name back.
        assert_eq!(list.takes(&told(own())), None);
        assert_eq!(list.unanswered(), Reply::Silent(None));
        let unnamed = "{\"type\":\"hello\",\"build\":\"0123456789abcdef\"}";
        assert_eq!(list.takes(&told(unnamed)), None);
        assert_eq!(list.unanswered(), Reply::Other(String::new()));
    }

    /// WCMD-06 (W12): the opening and `reread` never change between
    /// versions, so their bytes are held here as this command sends
    /// them, and the answer as a web monitor of any version gives it.
    /// Whoever changes these bytes breaks `c2 web revoke --all` against
    /// every web monitor of another version.
    #[test]
    fn wcmd_06_the_bytes_of_the_opening_and_of_reread_never_change() {
        assert_eq!(
            asking(REREAD, "9f31c2d07a4be815"),
            "{\"build\":\"9f31c2d07a4be815\",\"type\":\"hello\"}\n{\"type\":\"reread\"}\n"
        );
        assert_eq!(stated(), page::BUILD, "no test names another build");
        assert_eq!(DONE, "{\"type\":\"reread_done\"}");
        let mut reread = hearing(REREAD.answer);
        assert_eq!(reread.takes(&told(HELLO)), None);
        let done = Reply::Said(serde_json::from_str(DONE).unwrap());
        assert_eq!(reread.takes(&told(DONE)), Some(done));
    }

    /// C14: `c2 web revoke --all` counts its 5 seconds once: a question
    /// that is given the moment they end waits no longer than that,
    /// however late it is put, and only the web monitor's own word that
    /// it read its files again confirms.
    #[test]
    fn a_question_given_its_end_waits_until_then_and_only_done_confirms() {
        let folder = Folder::new();
        let mut clock = Stepping::by(SECOND);
        // The clock starts at 100 seconds.
        let until = deadline(&mut clock);
        assert_eq!(until, Duration::from_secs(105));
        assert!(!confirmed(folder.path(), &mut clock, until), "none runs");
        assert_eq!(clock.read, 1, "nothing was waited for");

        let web = monitor(&folder, &[HELLO, DONE]);
        assert!(confirmed(folder.path(), &mut clock, until));
        web.asked();

        // The clock reads 101, 102, 103, 104 and then 105 seconds.
        let web = monitor(&folder, &[HELLO]);
        assert!(!confirmed(folder.path(), &mut clock, until));
        assert_eq!((clock.read, clock.ended), (6, 4));
        web.asked();
        // Its end has come: one look, and no wait.
        let web = monitor(&folder, &[]);
        assert!(!confirmed(folder.path(), &mut clock, until));
        assert_eq!((clock.read, clock.ended), (7, 4));
        web.asked();
        let web = monitor(&folder, &[HELLO, "{\"type\":\"list\"}"]);
        assert!(!confirmed(folder.path(), &mut clock, until));
        web.asked();
    }

    /// C5, C16: a question is put with the opening, at once. No state
    /// file, and a state file with nobody listening, are no web monitor.
    /// The answer is waited for 5 seconds by the command's clock, and not
    /// a reading before; a state file that cannot be read is no answer.
    #[test]
    fn a_question_is_answered_or_not_within_5_seconds() {
        let folder = Folder::new();
        let mut still = Stepping::by(Duration::ZERO);
        assert_eq!(put(folder.path(), LIST, &mut still), Reply::NoneRuns);
        assert!(read_again(folder.path(), &mut still));

        let answer = "{\"type\":\"list\",\"browsers\":[],\"passkeys\":[]}";
        let web = monitor(&folder, Box::leak(Box::new([own(), answer])));
        let said = Reply::Said(serde_json::from_str(answer).unwrap());
        assert_eq!(put(folder.path(), LIST, &mut still), said);
        let asked = format!(
            "{{\"build\":\"{}\",\"type\":\"hello\"}}\n{{\"type\":\"list\"}}\n",
            page::BUILD
        );
        assert_eq!(web.asked(), asked);

        let mut clock = Stepping::by(SECOND);
        let web = monitor(&folder, Box::leak(Box::new([own()])));
        assert_eq!(put(folder.path(), LIST, &mut clock), Reply::Silent(None));
        // The start, and one reading for each second up to the fifth.
        assert_eq!((clock.read, clock.ended), (6, 4));
        web.asked();

        let mut clock = Stepping::by(SECOND);
        let web = monitor(&folder, &[HELLO]);
        let other = Reply::Other("0.4.0".to_owned());
        assert_eq!(put(folder.path(), LIST, &mut clock), other);
        web.asked();
        let web = monitor(&folder, &[HELLO]);
        assert!(!read_again(folder.path(), &mut Stepping::by(SECOND)));
        web.asked();

        let web = monitor(&folder, &[HELLO, DONE]);
        assert!(read_again(folder.path(), &mut still));
        web.asked();

        let state = folder.path().join("state.json");
        crate::key_files::owner_only_file_anew(&state, "{");
        let damaged = format!(
            "cannot tell whether a web monitor runs: {}: the state file is damaged",
            state.display()
        );
        assert_eq!(
            put(folder.path(), LIST, &mut still),
            Reply::Silent(Some(damaged))
        );
        assert!(!read_again(folder.path(), &mut still));
    }

    /// WCMD-07: a socket in a folder that others than the user can reach is
    /// not connected to, and the folder is named and left as it is. The
    /// commands that ask say so.
    #[test]
    fn wcmd_07_a_socket_in_a_folder_others_can_reach_is_not_connected_to() {
        let (folder, runtime) = (Folder::new(), key_files::private_tempdir());
        let socket = runtime.path().join("web.sock");
        let listener = climon2_platform::runtime::bind(&socket).unwrap();
        let running = state::Running {
            pid: std::process::id(),
            port: 7280,
            since: 5,
            started: 5,
            socket: socket.to_str().unwrap().to_owned(),
        };
        let _state = state::StateFile::write(folder.path(), &running, &[]).unwrap();
        key_files::expose_folder(runtime.path());
        let exposed = key_files::access(runtime.path());

        let mut clock = Stepping::by(SECOND);
        let why = format!(
            "cannot reach the web monitor: unsafe runtime directory {}: {}",
            runtime.path().display(),
            key_files::LOOSE
        );
        for question in [LIST, STATUS, REREAD] {
            let reply = put(folder.path(), question, &mut clock);
            assert_eq!(reply, Reply::Silent(Some(why.clone())));
        }
        assert!(!read_again(folder.path(), &mut clock));
        assert!(!confirmed(folder.path(), &mut clock, SECOND));

        listener.set_nonblocking(true).unwrap();
        let nobody = listener.accept().map(drop).unwrap_err();
        assert_eq!(nobody.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(key_files::access(runtime.path()), exposed);
    }
}
