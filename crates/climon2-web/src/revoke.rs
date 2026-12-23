//! `c2 web revoke <browser-or-passkey>` (resolution #1142, items 2, 4, 5
//! and 16): revokes one paired browser of the climon2 home, named by its
//! name or its browser ID, or removes one passkey, named by its passkey
//! ID, and asks nothing first.
//!
//! - Text that is a paired browser's ID always revokes that browser.
//!   When it is a passkey ID as well, the passkey is removed too: the
//!   command says a line for each. Each removal stands for itself, so
//!   one that fails does not keep the other from being done.
//! - Text that is a browser's name and a passkey ID as well revokes
//!   nothing: the command lists both and fails, and the browser can be
//!   named by its browser ID.
//! - A file that cannot be read names nobody, as it admits nobody: it
//!   does not stand in the way of what the other file names. When the
//!   text names nothing at all, the failure of the file is what is said.
//! - It changes the file of passkeys itself ([`crate::passkeys`]), as it
//!   does that of paired browsers. Nothing remembers what that file
//!   held, so the passkey is known to nobody from then on.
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
    passkeys::{Passkey, Passkeys},
    state,
    supplied::Supplied,
};
use climon2_core::{exit, layout::HomeLayout};
use climon2_platform::{
    connection, peer, randomness,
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

/// The same for a passkey, which the web monitor reads again whenever it
/// is asked for one.
const UNCONFIRMED_PASSKEY: &str = "the web monitor did not answer, so it may not have acted on the \
                                   removal of that passkey. Nothing was stopped. To shut every \
                                   browser out, run c2 web revoke --all";

fn failure(message: impl std::fmt::Display) -> Error {
    Error::new(exit::CLIMON2_ERROR, message)
}

/// What the command did: what it removed, and what kept it from more.
#[derive(Debug)]
struct Revoked {
    /// The entries of one paired browser that went: one for each address
    /// it was paired at.
    browsers: Vec<Paired>,
    /// The passkeys that went.
    passkeys: Vec<Passkey>,
    /// Why nothing, or not everything that was meant, was removed.
    failed: Option<Error>,
}

/// What `removed` took, and its failure when it took nothing.
fn taken<T>(removed: io::Result<Vec<T>>) -> (Vec<T>, Option<io::Error>) {
    match removed {
        Ok(gone) => (gone, None),
        Err(error) => (Vec::new(), Some(error)),
    }
}

impl Revoked {
    /// Nothing was removed, for `refusal`.
    fn refused(refusal: Error) -> Self {
        Self {
            browsers: Vec::new(),
            passkeys: Vec::new(),
            failed: Some(refusal),
        }
    }

    /// What the two removals came to. Each stands for itself: one that
    /// failed takes nothing from what the other removed, and the first
    /// failure, the browser's before the passkey's, is the command's.
    fn of(browsers: io::Result<Vec<Paired>>, passkeys: io::Result<Vec<Passkey>>) -> Self {
        let (browsers, first) = taken(browsers);
        let (passkeys, second) = taken(passkeys);
        Self {
            browsers,
            passkeys,
            failed: first.or(second).map(Error::from),
        }
    }

    /// What the command says of it: a line for each entry that went, the
    /// browser's first.
    fn lines(&self) -> Vec<String> {
        let browser = |gone: &Paired| {
            let name = &gone.browser.name;
            format!("Revoked {name} (browser ID {}).", gone.id())
        };
        let passkey = |gone: &Passkey| {
            let name = &gone.name;
            format!("Removed the passkey {name} (passkey ID {}).", gone.id())
        };
        let browsers = self.browsers.iter().map(browser);
        browsers.chain(self.passkeys.iter().map(passkey)).collect()
    }

    /// Why the command fails when a web monitor that may run did not say
    /// that it acted on this: a browser's web views may still be
    /// connected, and a passkey alone leaves none.
    fn unconfirmed(&self) -> &'static str {
        if self.browsers.is_empty() {
            UNCONFIRMED_PASSKEY
        } else {
            UNCONFIRMED
        }
    }

    /// How the command ends: with what failed, and else with 0 when
    /// `read_again` says that a web monitor that runs acted on it.
    fn ended(self, read_again: bool) -> Result<u32, Error> {
        let unconfirmed = self.unconfirmed();
        match self.failed {
            Some(failed) => Err(failed),
            None if read_again => Ok(0),
            None => Err(failure(unconfirmed)),
        }
    }
}

/// Runs `c2 web revoke` for the text `named` in the canonical climon2
/// home `home`. Returns 0 once the browser is revoked, or the passkey
/// removed, and a web monitor that runs has acted on it; every other
/// ending is a failure with the climon2 error code and its reason.
pub(crate) fn revoke(home: &Path, named: &str) -> Result<u32, Error> {
    let folder = HomeLayout::at(home).map_err(failure)?.web();
    let mut clock = clock::web_clock();
    carried(&folder, named, clock.as_mut(), &mut io::stdout())
}

/// Revokes the browser, or removes the passkey, that `named` names in
/// the `web` folder `folder`, says on `said` what went, and has a web
/// monitor that runs there read its files again, waiting for its answer
/// by `clock`.
fn carried(
    folder: &Path,
    named: &str,
    clock: &mut dyn Clock,
    said: &mut dyn Write,
) -> Result<u32, Error> {
    let revoked = revoked(folder, named);
    for line in revoked.lines() {
        writeln!(said, "{line}")?;
    }
    let read_again = read_again(folder, clock);
    revoked.ended(read_again)
}

/// The browser IDs of the browsers of `paired` that `named` names: one,
/// none, or those that share it as their name. A file that could not be
/// read names nobody.
fn browsers_named(paired: &io::Result<Vec<Paired>>, named: &str) -> Vec<String> {
    let paired = paired.as_deref().unwrap_or_default();
    match browsers::named(paired, named) {
        Ok(id) => vec![id],
        Err(Unnamed::Nobody) => Vec::new(),
        Err(Unnamed::Shared(ids)) => ids,
    }
}

/// The passkeys of `kept` that have `named` as their passkey ID. A file
/// that could not be read holds none.
fn passkeys_named(kept: &io::Result<Vec<Passkey>>, named: &str) -> Vec<Passkey> {
    let kept = kept.iter().flatten();
    let held = kept.filter(|passkey| passkey.id() == named);
    held.cloned().collect()
}

/// What `named` means, when the browsers with the browser IDs `ids` have
/// it as their ID or name and `held` says whether a passkey has it as its
/// passkey ID: the browser to revoke, if any, and whether the passkeys
/// with that ID go.
///
/// - A passkey ID that names no browser means the passkey.
/// - What names one browser and is no passkey ID means the browser.
/// - A paired browser's own ID always means that browser. When it is a
///   passkey ID as well it means both.
/// - Anything else means nothing: no match at all, a name that browsers
///   share, and a browser's name that is a passkey ID as well.
fn meant<'a>(named: &str, ids: &'a [String], held: bool) -> Option<(Option<&'a String>, bool)> {
    match (ids, held) {
        ([], true) => Some((None, true)),
        ([id], false) => Some((Some(id), false)),
        ([id], true) if id == named => Some((Some(id), true)),
        _ => None,
    }
}

/// Removes what `named` means from the files of `folder`, the browser
/// before the passkeys, and gives what was removed. Nothing is removed
/// when it means nothing ([`meant`]).
fn revoked(folder: &Path, named: &str) -> Revoked {
    let passkeys = Passkeys::of(folder, randomness::fill);
    let (paired, kept) = (browsers::read(folder), passkeys.all());
    let ids = browsers_named(&paired, named);
    let held = passkeys_named(&kept, named);
    let Some((browser, passkey)) = meant(named, &ids, !held.is_empty()) else {
        return Revoked::refused(unnamed(named, &ids, &held, paired.and(kept)));
    };
    let browsers = browser.map(|id| browsers::remove(folder, id));
    let removed = passkey.then(|| passkeys.remove(named));
    Revoked::of(
        browsers.unwrap_or_else(|| Ok(Vec::new())),
        removed.unwrap_or_else(|| Ok(Vec::new())),
    )
}

/// The refusal of `named`, which names no one thing: nothing at all, in
/// the files as `read` says they were read, or the browsers with the
/// browser IDs `ids`, alone or with the passkeys `held`.
fn unnamed<T>(named: &str, ids: &[String], held: &[Passkey], read: io::Result<T>) -> Error {
    match (ids.is_empty(), held.is_empty()) {
        (true, _) => nobody(named, read),
        (false, true) => shared(named, ids),
        (false, false) => both(named, ids, held),
    }
}

/// The refusal of `named`, which names nothing in the files as `read`
/// says they were read: the failure of a file that could not be, and
/// otherwise that nothing has that name or ID. What was typed is said as
/// any text that climon2 did not write: cleaned, cut and in quotes.
fn nobody<T>(named: &str, read: io::Result<T>) -> Error {
    let typed = Supplied::new(named);
    let nothing = failure(format!(
        "no paired browser has the name or the browser ID {typed}, and no passkey has that \
         passkey ID"
    ));
    read.map_or_else(Error::from, |_| nothing)
}

/// The refusal of `named`, the name that the paired browsers with the
/// browser IDs `ids` share.
fn shared(named: &str, ids: &[String]) -> Error {
    let typed = Supplied::new(named);
    failure(format!(
        "the name {typed} is shared by the paired browsers with the browser IDs {}; name one \
         by its browser ID",
        ids.join(" and ")
    ))
}

/// The refusal of `named`, the name of the paired browsers with the
/// browser IDs `ids` and the passkey ID of `held` as well.
fn both(named: &str, ids: &[String], held: &[Passkey]) -> Error {
    let typed = Supplied::new(named);
    let names: Vec<_> = held
        .iter()
        .map(|passkey| passkey.name.to_string())
        .collect();
    failure(format!(
        "{typed} is the passkey ID of the passkey {}, and names a paired browser as well \
         (browser ID {}). Nothing was revoked. A browser is also named by its browser ID",
        names.join(" and "),
        ids.join(" and ")
    ))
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
        key::tests::{
            BASE_POINT, BROWSER_OF_SAME, DOUBLED, ID_OF_BASE, ID_OF_DOUBLED, PASSKEY_OF_DOUBLED,
            PASSKEY_OF_SAME, SAME_ID, key,
        },
        pairing::{Browser, tests::browser},
        passkeys::tests::{counted, passkey},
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

    /// A `web` folder that only its user can reach, as a home's is.
    struct Folder {
        _parent: tempfile::TempDir,
        web: std::path::PathBuf,
    }

    impl Folder {
        fn new() -> Self {
            let parent = tempfile::tempdir().unwrap();
            let web = parent.path().join("web");
            climon2_platform::private::private_directory(&web).unwrap();
            Self {
                _parent: parent,
                web,
            }
        }

        fn path(&self) -> &Path {
            &self.web
        }
    }

    /// A `web` folder with the paired browsers "Phone" and "Laptop".
    fn paired() -> Folder {
        let folder = Folder::new();
        for added in [browser(BASE_POINT, "Phone"), browser(DOUBLED, "Laptop")] {
            browsers::add(folder.path(), &added, THEN).unwrap();
        }
        folder
    }

    fn names(folder: &Folder) -> Vec<String> {
        let paired = browsers::read(folder.path()).unwrap();
        let names = paired.iter().map(|paired| paired.browser.name.text());
        names.map(str::to_owned).collect()
    }

    /// The passkeys of `folder`, with random bytes that count up.
    fn passkeys(folder: &Folder) -> Passkeys {
        Passkeys::of(folder.path(), counted)
    }

    /// The passkey "Key", whose passkey ID is [`PASSKEY_OF_DOUBLED`], is
    /// kept in `folder`.
    fn keyed(folder: &Folder) {
        passkeys(folder).begin().unwrap();
        passkeys(folder).add(passkey(&[1], "Key")).unwrap();
    }

    fn kept(folder: &Folder) -> Vec<String> {
        let kept = passkeys(folder).all().unwrap();
        kept.iter()
            .map(|kept| kept.name.text().to_owned())
            .collect()
    }

    fn removed_line() -> String {
        format!("Removed the passkey \"Key\" (passkey ID {PASSKEY_OF_DOUBLED}).\n")
    }

    /// `c2 web revoke` for `browser` in the `web` folder `folder`, where
    /// no web monitor runs, for another module's test. It ends well.
    pub(crate) fn revoked_by_the_command(folder: &Path, browser: &str) {
        let mut clock = Stepping::by(SECOND);
        carried(folder, browser, &mut clock, &mut Vec::new()).unwrap();
    }

    /// What the command did for `browser` in `folder`: how it ended, and
    /// what it said.
    fn run(folder: &Folder, browser: &str, clock: &mut Stepping) -> (Result<u32, String>, String) {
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

    fn monitor(folder: &Folder, answers: &'static [&'static str]) -> Monitor {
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
        let nobody = "no paired browser has the name or the browser ID \"Phone\", and no passkey \
                      has that passkey ID";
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
        let nobody = "no paired browser has the name or the browser ID \"Tablet\", and no passkey \
                      has that passkey ID";
        for (browser, refusal) in [("Phone", shared.as_str()), ("Tab\u{1b}let", nobody)] {
            assert_eq!(
                run(&folder, browser, &mut clock),
                (Err(refusal.to_owned()), String::new())
            );
        }
        assert_eq!(names(&folder), ["Phone", "Laptop", "Phone"]);
        // A home that never ran a web monitor has no folder to look in.
        let missing = Folder::new();
        fs::remove_dir(missing.path()).unwrap();
        let nobody = "no paired browser has the name or the browser ID \"Phone\", and no passkey \
                      has that passkey ID";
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
        let folder = Folder::new();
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

    /// C2, C5: a passkey is removed by its passkey ID, with no web
    /// monitor running, and the command says which it was. No browser is
    /// revoked with it, and its name is no way to name it.
    #[test]
    fn it_removes_a_passkey_by_its_passkey_id() {
        let folder = paired();
        keyed(&folder);
        let mut clock = Stepping::by(SECOND);
        let nobody = "no paired browser has the name or the browser ID \"Key\", and no passkey \
                      has that passkey ID";
        assert_eq!(
            run(&folder, "Key", &mut clock),
            (Err(nobody.to_owned()), String::new())
        );
        assert_eq!(kept(&folder), ["Key"]);
        assert_eq!(
            run(&folder, PASSKEY_OF_DOUBLED, &mut clock),
            (Ok(0), removed_line())
        );
        assert_eq!(kept(&folder), [] as [&str; 0]);
        assert_eq!(names(&folder), ["Phone", "Laptop"]);
        assert_eq!(clock.read, 0, "nothing is waited for");
    }

    /// Text that is a paired browser's name and a passkey ID as well
    /// revokes nothing: the command fails and lists both, whether one
    /// browser has it as its name or two share it.
    #[test]
    fn what_names_a_browser_and_a_passkey_revokes_neither() {
        let folder = paired();
        keyed(&folder);
        let named = browser(BASE_POINT, PASSKEY_OF_DOUBLED);
        browsers::add(folder.path(), &named, THEN).unwrap();
        let mut clock = Stepping::by(SECOND);
        let one = format!(
            "\"{PASSKEY_OF_DOUBLED}\" is the passkey ID of the passkey \"Key\", and names a \
             paired browser as well (browser ID {ID_OF_BASE}). Nothing was revoked. A browser is \
             also named by its browser ID"
        );
        assert_eq!(
            run(&folder, PASSKEY_OF_DOUBLED, &mut clock),
            (Err(one), String::new())
        );
        let elsewhere = Browser {
            address: "http://localhost:9000".to_owned(),
            ..browser(DOUBLED, PASSKEY_OF_DOUBLED)
        };
        browsers::add(folder.path(), &elsewhere, THEN).unwrap();
        let mut ids = [ID_OF_BASE, ID_OF_DOUBLED];
        ids.sort_unstable();
        let (ended, said) = run(&folder, PASSKEY_OF_DOUBLED, &mut clock);
        let two = format!(
            "(browser ID {} and {}). Nothing was revoked.",
            ids[0], ids[1]
        );
        assert!(ended.unwrap_err().contains(&two));
        assert_eq!(said, "");
        assert_eq!(kept(&folder), ["Key"]);
        assert_eq!(names(&folder).len(), 3);

        // Named by its browser ID, the browser goes, and the text then
        // means the passkey alone.
        for id in ids {
            assert!(run(&folder, id, &mut clock).0.is_ok());
        }
        assert_eq!(
            run(&folder, PASSKEY_OF_DOUBLED, &mut clock),
            (Ok(0), removed_line())
        );
    }

    /// Passkeys that share a passkey ID are all named in the refusal of
    /// text that is their ID and a browser's name.
    #[test]
    fn the_refusal_names_every_passkey_with_that_id() {
        let (key, twin) = (passkey(&[1], "Key"), passkey(&[2], "Twin"));
        let refusal = both("1fe5bd18", &["5f2c91ab".to_owned()], &[key, twin]);
        assert_eq!(
            refusal.to_string(),
            "\"1fe5bd18\" is the passkey ID of the passkey \"Key\" and \"Twin\", and names a \
             paired browser as well (browser ID 5f2c91ab). Nothing was revoked. A browser is \
             also named by its browser ID"
        );
        assert_eq!(refusal.code, 125);
    }

    /// A `web` folder with the paired browsers "Phone", "Laptop" and
    /// "Tablet" and the passkeys "Key" and "Twin key", where the browser
    /// ID of "Tablet" is the passkey ID of "Twin key": [`SAME_ID`].
    fn same() -> Folder {
        let folder = paired();
        browsers::add(folder.path(), &browser(BROWSER_OF_SAME, "Tablet"), THEN).unwrap();
        keyed(&folder);
        let twin = Passkey {
            key: key(PASSKEY_OF_SAME),
            ..passkey(&[2], "Twin key")
        };
        passkeys(&folder).add(twin).unwrap();
        folder
    }

    fn tablet_line() -> String {
        format!("Revoked \"Tablet\" (browser ID {SAME_ID}).\n")
    }

    fn twin_line() -> String {
        format!("Removed the passkey \"Twin key\" (passkey ID {SAME_ID}).\n")
    }

    /// Text that is a paired browser's ID always cuts that browser off.
    /// When it is a passkey ID as well, the browser is revoked and the
    /// passkey is removed, the command says a line for each, and nothing
    /// else goes.
    #[test]
    fn a_browser_id_that_is_a_passkey_id_revokes_the_browser_and_removes_the_passkey() {
        let folder = same();
        let mut clock = Stepping::by(SECOND);
        assert_eq!(
            run(&folder, SAME_ID, &mut clock),
            (Ok(0), tablet_line() + &twin_line())
        );
        assert_eq!(names(&folder), ["Phone", "Laptop"]);
        assert_eq!(kept(&folder), ["Key"]);
    }

    /// When one of the two cannot be removed the other goes all the same,
    /// the browser first, and the command fails with what failed. A web
    /// monitor that runs is asked to read again either way.
    #[test]
    fn a_removal_that_fails_does_not_keep_the_other_from_being_done() {
        let block = |folder: &Folder, lock: &str| {
            let lock = folder.path().join(lock);
            let _ = fs::remove_file(&lock);
            fs::create_dir(lock).unwrap();
        };
        let mut clock = Stepping::by(Duration::ZERO);

        let folder = same();
        block(&folder, "passkeys.lock");
        let web = monitor(&folder, &[HELLO, DONE]);
        let (ended, said) = run(&folder, SAME_ID, &mut clock);
        assert!(ended.is_err(), "{ended:?}");
        assert_eq!(said, tablet_line());
        assert_eq!(names(&folder), ["Phone", "Laptop"]);
        assert!(web.asked().ends_with("{\"type\":\"reread\"}\n"));
        fs::remove_dir(folder.path().join("passkeys.lock")).unwrap();
        assert_eq!(kept(&folder), ["Key", "Twin key"]);

        let folder = same();
        block(&folder, "browsers.lock");
        let web = monitor(&folder, &[HELLO, DONE]);
        let (ended, said) = run(&folder, SAME_ID, &mut clock);
        assert!(ended.is_err(), "{ended:?}");
        assert_eq!(said, twin_line());
        assert_eq!(names(&folder), ["Phone", "Laptop", "Tablet"]);
        assert_eq!(kept(&folder), ["Key"]);
        assert!(web.asked().ends_with("{\"type\":\"reread\"}\n"));
    }

    /// A web monitor that does not answer after both went fails the
    /// command with what it says of a browser, whose web views may still
    /// be connected.
    #[test]
    fn a_web_monitor_that_does_not_answer_after_both_went_is_said_of_the_browser() {
        let folder = same();
        let mut clock = Stepping::by(SECOND);
        let web = monitor(&folder, &[HELLO]);
        let (ended, said) = run(&folder, SAME_ID, &mut clock);
        assert_eq!(ended, Err(UNCONFIRMED.to_owned()));
        assert_eq!(said, tablet_line() + &twin_line());
        web.asked();
    }

    /// A file that cannot be read names nobody and does not stand in the
    /// way of the other: with damaged passkeys a browser is revoked, and
    /// with damaged paired browsers a passkey is removed. Text that then
    /// names nothing fails with the damage, and each damaged file is left
    /// as it was.
    #[test]
    fn a_damaged_file_does_not_keep_the_other_from_being_changed() {
        let folder = paired();
        let mut clock = Stepping::by(SECOND);
        let store = climon2_platform::key_storage::KeyStore::open(folder.path()).unwrap();
        store.store("passkeys.json", b"{").unwrap();
        assert_eq!(run(&folder, "Phone", &mut clock), (Ok(0), revoked_line()));
        let damaged = "passkeys.json is damaged: no passkey was added or removed";
        assert_eq!(
            run(&folder, PASSKEY_OF_DOUBLED, &mut clock),
            (Err(damaged.to_owned()), String::new())
        );
        assert_eq!(names(&folder), ["Laptop"]);
        let left = fs::read_to_string(folder.path().join("passkeys.json")).unwrap();
        assert_eq!(left, "{");

        let folder = Folder::new();
        keyed(&folder);
        fs::write(folder.path().join("browsers.json"), "{").unwrap();
        assert_eq!(
            run(&folder, PASSKEY_OF_DOUBLED, &mut clock),
            (Ok(0), removed_line())
        );
        let damaged = "browsers.json is damaged: no browser was added or removed";
        assert_eq!(
            run(&folder, PASSKEY_OF_DOUBLED, &mut clock),
            (Err(damaged.to_owned()), String::new())
        );
        let left = fs::read_to_string(folder.path().join("browsers.json")).unwrap();
        assert_eq!(left, "{");
    }

    /// C5, C16: a web monitor that runs is asked to read again after a
    /// passkey was removed too. One that does not answer fails the
    /// command, which says so of the passkey, and the passkey is out of
    /// the file all the same.
    #[test]
    fn a_running_web_monitor_is_asked_after_a_passkey_was_removed() {
        let folder = paired();
        keyed(&folder);
        let mut clock = Stepping::by(Duration::ZERO);
        let web = monitor(&folder, &[HELLO, DONE]);
        assert_eq!(
            run(&folder, PASSKEY_OF_DOUBLED, &mut clock),
            (Ok(0), removed_line())
        );
        assert!(web.asked().ends_with("{\"type\":\"reread\"}\n"));

        keyed(&folder);
        let mut clock = Stepping::by(SECOND);
        let web = monitor(&folder, &[HELLO]);
        let (ended, said) = run(&folder, PASSKEY_OF_DOUBLED, &mut clock);
        assert_eq!(
            ended,
            Err(
                "the web monitor did not answer, so it may not have acted on the removal of \
                 that passkey. Nothing was stopped. To shut every browser out, run c2 web revoke \
                 --all"
                    .to_owned()
            )
        );
        assert_eq!(said, removed_line());
        assert_eq!(kept(&folder), [] as [&str; 0]);
        assert_eq!((clock.read, clock.ended), (6, 4));
        web.asked();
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
        let nobody = "no paired browser has the name or the browser ID \"Phone\", and no passkey \
                      has that passkey ID";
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
