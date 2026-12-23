//! `c2 web revoke <browser>` (resolution #1142, items 2, 4, 5 and 16):
//! revokes one paired browser of the climon2 home, named by its name or
//! its browser ID, and asks nothing first.
//!
//! - It changes the file of paired browsers itself
//!   ([`crate::browsers`]), so it works whether a web monitor runs or
//!   not. From then on nothing that browser signs is accepted.
//! - It then asks a web monitor that runs to read the file again
//!   ([`crate::control`]), which closes every web view of a browser that
//!   is paired no longer before it answers. It asks even when it removed
//!   nobody, so that running it again after a failure finishes the work.
//! - A web monitor that does not answer within [`WITHIN`] is left as it
//!   is: this command stops no process. It fails with the climon2 error
//!   code then, and says what shuts every browser out.
use crate::{
    Error,
    browsers::{self, Paired, Unnamed},
    clock::{self, Clock},
    page,
    pair::{Input, Lines},
    state,
    supplied::Supplied,
};
use climon2_core::{exit, layout::HomeLayout};
use climon2_platform::{
    connection, peer,
    runtime::SocketStream,
    waiting::{self, Interest, Watch},
};
use serde_json::json;
use std::{
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

/// How long a web monitor has to say that it read the file again.
const WITHIN: Duration = Duration::from_secs(5);
/// How long one wait for its answer lasts before the clock is read again.
const TICK: Duration = Duration::from_millis(20);
const READ_BYTES: usize = 4096;

const UNCONFIRMED: &str = "the web monitor did not answer, so a web view of that browser may still \
                           be connected. Nothing was stopped. To shut every browser out, run c2 \
                           web revoke --all";

fn failure(message: impl std::fmt::Display) -> Error {
    Error::new(exit::CLIMON2_ERROR, message)
}

/// Runs `c2 web revoke <browser>` in the canonical climon2 home `home`.
/// Returns 0 once the browser is revoked and a web monitor that runs has
/// closed its web views; every other ending is a failure with the climon2
/// error code and its reason.
pub(crate) fn revoke(home: &Path, browser: &str) -> Result<u32, Error> {
    let folder = HomeLayout::at(home).map_err(failure)?.web();
    let mut clock = clock::web_clock();
    carried(&folder, browser, clock.as_mut(), &mut io::stdout())
}

/// Revokes the browser that `browser` names among the paired browsers of
/// the `web` folder `folder`, says on `said` who was revoked, and has a
/// web monitor that runs there read the file again, waiting for its answer
/// by `clock`.
fn carried(
    folder: &Path,
    browser: &str,
    clock: &mut dyn Clock,
    said: &mut dyn Write,
) -> Result<u32, Error> {
    let revoked = revoked(folder, browser);
    for gone in revoked.iter().flatten() {
        let name = &gone.browser.name;
        writeln!(said, "Revoked {name} (browser ID {}).", gone.id())?;
    }
    let read_again = read_again(folder, clock);
    revoked?;
    if read_again {
        Ok(0)
    } else {
        Err(failure(UNCONFIRMED))
    }
}

/// Removes the browser that `browser` names from the file of `folder`,
/// and gives what was removed: one entry for each address it was paired
/// at.
fn revoked(folder: &Path, browser: &str) -> Result<Vec<Paired>, Error> {
    let paired = browsers::read(folder)?;
    let id = browsers::named(&paired, browser).map_err(|unnamed| unknown(browser, &unnamed))?;
    Ok(browsers::remove(folder, &id)?)
}

/// The refusal of `browser`, which names no one paired browser. What was
/// typed is said as any text that climon2 did not write: cleaned, cut and
/// in quotes.
fn unknown(browser: &str, unnamed: &Unnamed) -> Error {
    let typed = Supplied::new(browser);
    match unnamed {
        Unnamed::Nobody => failure(format!(
            "no paired browser has the name or the browser ID {typed}"
        )),
        Unnamed::Shared(ids) => failure(format!(
            "the name {typed} is shared by the paired browsers with the browser IDs {}; name \
             one by its browser ID",
            ids.join(" and ")
        )),
    }
}

/// Has the web monitor that the `web` folder `folder` says is running read
/// the file of paired browsers again. True when it said that it did, and
/// when none runs: no state file, no socket and nobody listening all mean
/// that. False when one may run and did not confirm.
fn read_again(folder: &Path, clock: &mut dyn Clock) -> bool {
    let Ok(found) = state::found(folder) else {
        return false;
    };
    let Some(found) = found else {
        return true;
    };
    match SocketStream::connect(&found.socket) {
        // A failure on the way is no answer.
        Ok(stream) => asked(stream, clock).is_ok_and(|answered| answered),
        Err(error) => connection::nobody_listening(&error),
    }
}

/// What the command sends: the opening and `reread`, which are the same in
/// every version, so the answer is not waited for in between.
fn asking() -> String {
    let hello = json!({ "type": "hello", "build": page::BUILD });
    format!("{hello}\n{}\n", json!({ "type": "reread" }))
}

/// Asks the web monitor at the other end of `stream` to read the file
/// again, and waits until it says that it did, for [`WITHIN`] by `clock`
/// at most. False when its answer did not come, or the socket is not this
/// user's: nothing is sent then.
fn asked(mut stream: SocketStream, clock: &mut dyn Clock) -> io::Result<bool> {
    peer::authenticate(&stream)?;
    stream.write_all(asking().as_bytes())?;
    stream.set_nonblocking(true)?;
    answered(&mut stream, clock)
}

/// Waits until the web monitor at the other end of `stream` says that it
/// read the file again, for [`WITHIN`] by `clock` at most. False when it
/// did not.
fn answered(stream: &mut SocketStream, clock: &mut dyn Clock) -> io::Result<bool> {
    let until = clock.now().monotonic + WITHIN;
    let mut lines = Lines::default();
    let mut answered = waited(stream, &mut lines)?;
    while waits_on(answered, clock, until)? {
        answered = waited(stream, &mut lines)?;
    }
    Ok(answered.unwrap_or(false))
}

/// Whether the command waits on: nothing `answered` it yet, and `until`
/// has not come by `clock`. The wait that ends here is then one more turn
/// of the command.
fn waits_on(answered: Option<bool>, clock: &mut dyn Clock, until: Duration) -> io::Result<bool> {
    let on = answered.is_none() && clock.now().monotonic < until;
    if on {
        clock.turn_ended()?;
    }
    Ok(on)
}

/// Waits a moment for the web monitor to send something on `stream`, and
/// gives what [`heard`] makes of it.
fn waited(stream: &mut SocketStream, lines: &mut Lines) -> io::Result<Option<bool>> {
    let waited = waiting::wait(&mut [Watch::new(&*stream, Interest::Read)], TICK);
    waited
        .map(drop)
        .or_else(|error| only(io::ErrorKind::Interrupted, error))?;
    heard(stream, lines)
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

/// Reads once what the web monitor sent, without waiting. True once it
/// said that it read the file again; false when it ended the connection
/// or sent anything but its opening first; none while more may come.
fn heard(stream: &mut SocketStream, lines: &mut Lines) -> io::Result<Option<bool>> {
    let mut buffer = [u8::default(); READ_BYTES];
    match stream.read(&mut buffer) {
        Ok(0) => Ok(Some(false)),
        Ok(read) => Ok(lines.take(&buffer[..read]).iter().find_map(answer)),
        Err(error) => only(io::ErrorKind::WouldBlock, error).map(|()| None),
    }
}

/// What one message of the web monitor says of the request: true for
/// `reread_done`, none for its opening, which says nothing of it, and
/// false for anything else.
fn answer(input: &Input) -> Option<bool> {
    let Input::Told(message) = input else {
        return Some(false);
    };
    match message["type"].as_str() {
        Some("reread_done") => Some(true),
        Some("hello") => None,
        _ => Some(false),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        clock::Now,
        key::tests::{BASE_POINT, DOUBLED, ID_OF_BASE, ID_OF_DOUBLED},
        pairing::{Browser, tests::browser},
        state::{Running, StateFile},
    };
    use climon2_platform::runtime::{self, SocketListener};
    use std::{
        fs,
        io::{BufRead, BufReader},
        sync::mpsc::{self, Receiver, Sender},
        thread::{self, JoinHandle},
    };

    const THEN: Duration = Duration::from_secs(1_797_498_720);
    const SECOND: Duration = Duration::from_secs(1);

    /// A clock that moves on by `step` each time it is read, and counts
    /// its readings and the turns that ended.
    struct Stepping {
        now: Duration,
        step: Duration,
        read: u32,
        ended: u32,
    }

    impl Stepping {
        fn by(step: Duration) -> Self {
            Self {
                now: 100 * SECOND,
                step,
                read: 0,
                ended: 0,
            }
        }
    }

    impl Clock for Stepping {
        fn now(&mut self) -> Now {
            let now = Now {
                monotonic: self.now,
                wall: THEN,
            };
            self.now += self.step;
            self.read += 1;
            now
        }

        fn turn_ended(&mut self) -> io::Result<()> {
            self.ended += 1;
            Ok(())
        }
    }

    /// A `web` folder with the paired browsers "Phone" and "Laptop".
    fn paired() -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for added in [browser(BASE_POINT, "Phone"), browser(DOUBLED, "Laptop")] {
            browsers::add(folder.path(), &added, THEN).unwrap();
        }
        folder
    }

    fn names(folder: &tempfile::TempDir) -> Vec<String> {
        let paired = browsers::read(folder.path()).unwrap();
        let names = paired.iter().map(|paired| paired.browser.name.text());
        names.map(str::to_owned).collect()
    }

    /// `c2 web revoke <browser>` in the `web` folder `folder`, where no
    /// web monitor runs, for another module's test. It ends well.
    pub(crate) fn revoked_by_the_command(folder: &Path, browser: &str) {
        let mut clock = Stepping::by(SECOND);
        carried(folder, browser, &mut clock, &mut Vec::new()).unwrap();
    }

    /// What the command did for `browser` in `folder`: how it ended, and
    /// what it said.
    fn run(
        folder: &tempfile::TempDir,
        browser: &str,
        clock: &mut Stepping,
    ) -> (Result<u32, String>, String) {
        let mut said = Vec::new();
        let ended = carried(folder.path(), browser, clock, &mut said);
        let ended = ended.map_err(|error| {
            assert_eq!(error.code, 125);
            error.to_string()
        });
        (ended, String::from_utf8(said).unwrap())
    }

    /// A stand-in for a web monitor that runs in `folder`: its state file
    /// names a socket on which it takes one command, tells the test what
    /// that command sent first, and then does `answers`: says each of its
    /// lines, and ends the connection once the test lets it.
    struct Monitor {
        _state: StateFile,
        sent: Receiver<String>,
        release: Sender<()>,
        thread: JoinHandle<()>,
    }

    fn monitor(folder: &tempfile::TempDir, answers: &'static [&'static str]) -> Monitor {
        let socket = folder.path().join("web.sock");
        let _ = fs::remove_file(&socket);
        let listener: SocketListener = runtime::bind(&socket).unwrap();
        let running = Running {
            pid: std::process::id(),
            port: 7280,
            since: THEN.as_secs(),
            socket: socket.to_str().unwrap().to_owned(),
        };
        let state = StateFile::write(folder.path(), &running, &[]).unwrap();
        let (told, sent) = mpsc::channel();
        let (release, released) = mpsc::channel::<()>();
        let thread = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut lines = String::new();
            for _ in 0..2 {
                reader.read_line(&mut lines).unwrap();
            }
            told.send(lines).unwrap();
            for line in answers {
                let mut stream = reader.get_ref();
                stream.write_all(line.as_bytes()).unwrap();
                stream.write_all(b"\n").unwrap();
            }
            // Holds the connection until the test has seen how the command
            // ended.
            let _ = released.recv();
        });
        Monitor {
            _state: state,
            sent,
            release,
            thread,
        }
    }

    impl Monitor {
        /// What the command sent, once it is done.
        fn asked(self) -> String {
            let sent = self.sent.recv().unwrap();
            let _ = self.release.send(());
            self.thread.join().unwrap();
            sent
        }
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

    const HELLO: &str = "{\"type\":\"hello\",\"build\":\"0123456789abcdef\",\"version\":\"0.4.0\"}";
    const DONE: &str = "{\"type\":\"reread_done\"}";

    fn revoked_line() -> String {
        format!("Revoked \"Phone\" (browser ID {ID_OF_BASE}).\n")
    }

    /// C5: with no web monitor running, the browser is removed from the
    /// file, by its name or by its browser ID, and the command says who
    /// it was. A state file that a killed web monitor left, with nobody
    /// listening, is no web monitor either.
    #[test]
    fn it_revokes_with_no_web_monitor_running() {
        let folder = paired();
        let mut clock = Stepping::by(SECOND);
        assert_eq!(run(&folder, "Phone", &mut clock), (Ok(0), revoked_line()));
        assert_eq!(names(&folder), ["Laptop"]);
        assert_eq!(clock.read, 0, "nothing is waited for");

        let socket = folder.path().join("web.sock");
        let running = Running {
            pid: 1,
            port: 7280,
            since: 5,
            socket: socket.to_str().unwrap().to_owned(),
        };
        let _left = StateFile::write(folder.path(), &running, &[]).unwrap();
        let said = format!("Revoked \"Laptop\" (browser ID {ID_OF_DOUBLED}).\n");
        assert_eq!(run(&folder, ID_OF_DOUBLED, &mut clock), (Ok(0), said));
        assert_eq!(names(&folder), [] as [&str; 0]);
        // A socket's file that nobody listens on.
        drop(runtime::bind(&socket).unwrap());
        assert!(socket.exists());
        let nobody = "no paired browser has the name or the browser ID \"Phone\"";
        assert_eq!(
            run(&folder, "Phone", &mut clock),
            (Err(nobody.to_owned()), String::new())
        );
    }

    /// C2: text that names no paired browser, or more than one, revokes
    /// nobody and fails with the climon2 error code. What was typed is
    /// said cleaned and in quotes, and the browser IDs that share a name
    /// are listed.
    #[test]
    fn what_names_no_one_browser_revokes_nobody() {
        let folder = paired();
        let elsewhere = Browser {
            address: "http://localhost:9000".to_owned(),
            ..browser(DOUBLED, "Phone")
        };
        browsers::add(folder.path(), &elsewhere, THEN).unwrap();
        let mut clock = Stepping::by(SECOND);
        let mut both = [ID_OF_BASE, ID_OF_DOUBLED];
        both.sort_unstable();
        let shared = format!(
            "the name \"Phone\" is shared by the paired browsers with the browser IDs {} and {}; \
             name one by its browser ID",
            both[0], both[1]
        );
        let nobody = "no paired browser has the name or the browser ID \"Tablet\"";
        for (browser, refusal) in [("Phone", shared.as_str()), ("Tab\u{1b}let", nobody)] {
            assert_eq!(
                run(&folder, browser, &mut clock),
                (Err(refusal.to_owned()), String::new())
            );
        }
        assert_eq!(names(&folder), ["Phone", "Laptop", "Phone"]);
        // A home that never ran a web monitor has no folder to look in.
        let missing = tempfile::tempdir().unwrap();
        fs::remove_dir(missing.path()).unwrap();
        let nobody = "no paired browser has the name or the browser ID \"Phone\"";
        assert_eq!(
            run(&missing, "Phone", &mut clock),
            (Err(nobody.to_owned()), String::new())
        );
        assert!(!missing.path().exists());
    }

    /// A file of paired browsers that cannot be read fails the command,
    /// and is left as it was.
    #[test]
    fn a_damaged_file_fails_the_command() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("browsers.json"), "{").unwrap();
        let (ended, said) = run(&folder, "Phone", &mut Stepping::by(SECOND));
        assert_eq!(
            ended,
            Err("browsers.json is damaged: no browser was added or removed".to_owned())
        );
        assert_eq!(said, "");
        let left = fs::read_to_string(folder.path().join("browsers.json")).unwrap();
        assert_eq!(left, "{");
    }

    /// C5, W12: a web monitor that runs is sent the opening and `reread`
    /// at once, whatever its build, and the command succeeds once it says
    /// `reread_done`. It is asked even when nobody was removed, so that
    /// a second run finishes what a first could not.
    #[test]
    fn a_running_web_monitor_is_asked_to_read_the_file_again() {
        let folder = paired();
        let asked = format!(
            "{{\"build\":\"{}\",\"type\":\"hello\"}}\n{{\"type\":\"reread\"}}\n",
            page::BUILD
        );
        // The clock stands still: only the answer ends the wait.
        let mut clock = Stepping::by(Duration::ZERO);
        let web = monitor(&folder, &[HELLO, DONE]);
        assert_eq!(run(&folder, "Phone", &mut clock), (Ok(0), revoked_line()));
        assert_eq!(web.asked(), asked);
        assert_eq!(names(&folder), ["Laptop"]);

        let web = monitor(&folder, &[HELLO, DONE]);
        let nobody = "no paired browser has the name or the browser ID \"Phone\"";
        assert_eq!(
            run(&folder, "Phone", &mut clock),
            (Err(nobody.to_owned()), String::new())
        );
        assert_eq!(web.asked(), asked);
    }

    /// C16: a web monitor that does not answer within 5 seconds, and not
    /// a reading before, is left as it is. The browser is revoked in the
    /// file all the same, and the command fails with the climon2 error
    /// code and names what shuts every browser out.
    #[test]
    fn a_web_monitor_that_does_not_answer_fails_the_command_at_5_seconds() {
        let folder = paired();
        let mut clock = Stepping::by(SECOND);
        let web = monitor(&folder, &[HELLO]);
        let (ended, said) = run(&folder, "Phone", &mut clock);
        assert_eq!(
            ended,
            Err(
                "the web monitor did not answer, so a web view of that browser may still be \
                 connected. Nothing was stopped. To shut every browser out, run c2 web revoke \
                 --all"
                    .to_owned()
            )
        );
        assert_eq!(said, revoked_line());
        assert_eq!(names(&folder), ["Laptop"]);
        // The start, and one reading for each second up to the fifth.
        assert_eq!((clock.read, clock.ended), (6, 4));
        web.asked();
    }

    /// Anything but the answer is no answer: a connection that ends, a
    /// message that is not the web monitor's, and a state file that
    /// cannot be read all fail the command, with the browser revoked in
    /// the file.
    #[test]
    fn what_is_no_answer_fails_the_command() {
        let unconfirmed = |ended: Result<u32, String>| {
            assert!(
                ended
                    .unwrap_err()
                    .starts_with("the web monitor did not answer, ")
            );
        };
        for answers in [
            &[][..],
            &[HELLO, "{\"type\":\"ended\",\"result\":\"failed\"}"],
            &["{\"type\":\"reread_refused\"}"],
            &[HELLO, "reread_done"],
            &["[]"],
        ] {
            let folder = paired();
            let mut clock = Stepping::by(Duration::ZERO);
            let web = monitor(&folder, answers);
            // It ends the connection once it has said its lines.
            web.release.send(()).unwrap();
            let (ended, said) = run(&folder, "Phone", &mut clock);
            unconfirmed(ended);
            assert_eq!(said, revoked_line());
            let sent = web.asked();
            assert!(sent.ends_with("{\"type\":\"reread\"}\n"), "{sent}");
        }
        let folder = paired();
        fs::write(folder.path().join("state.json"), "{").unwrap();
        let (ended, said) = run(&folder, "Phone", &mut Stepping::by(SECOND));
        unconfirmed(ended);
        assert_eq!(said, revoked_line());
        assert_eq!(names(&folder), ["Laptop"]);
    }

    /// A message without a type, and one whose type is no text, are no
    /// answer; the opening alone says nothing yet.
    #[test]
    fn only_reread_done_is_the_answer() {
        let told = |text: &str| Input::Told(serde_json::from_str(text).unwrap());
        assert_eq!(answer(&told(DONE)), Some(true));
        assert_eq!(answer(&told(HELLO)), None);
        assert_eq!(answer(&told("{\"type\":7}")), Some(false));
        assert_eq!(answer(&told("{}")), Some(false));
        assert_eq!(answer(&told("{\"type\":\"reread\"}")), Some(false));
        assert_eq!(answer(&Input::Lost), Some(false));
    }
}
