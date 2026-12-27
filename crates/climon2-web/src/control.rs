//! The command socket (web-control protocol): where the `c2 web` commands
//! reach the web monitor that runs for their climon2 home. It is a socket
//! in the private runtime directory, which only the user can open; on
//! macOS and Linux each connection's peer must also be this user, checked
//! before a byte is read. It is never reachable from the network or from
//! a browser, and it carries no credential of its own.
//!
//! One connection carries one command. A message is one line of JSON, an
//! object with a `type`, at most [`LINE_MOST`] bytes. An unknown message,
//! one with a member it should not have or lacking one it needs, or one
//! out of order closes its connection and nothing else. A connection that
//! closes while its pairing is under way cancels that pairing, so a
//! command that ends leaves no code behind.
//!
//! Nothing here waits on a connection: each is read only when it has
//! bytes, and written only as fast as it takes them.
use crate::{
    clock::Now,
    json,
    pairing::{Begun, Ending, Event, Happened, Starter, Why},
    site::Site,
    site::Unstarted,
    state,
    visitors::{self, Step},
};
use climon2_platform::{
    patience::Patience,
    peer,
    runtime::{self, SocketListener, SocketStream},
    waiting::{Interest, Watch},
};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    net::Shutdown,
    path::{Path, PathBuf},
};

/// The most bytes of one message, its line end included.
pub(crate) const LINE_MOST: usize = 65_536;
/// The most connections held at once. One past it is closed unread: the
/// commands of one user come one at a time.
pub(crate) const MOST: usize = 16;
const READ_BYTES: usize = 4096;

/// How far a connection's one command has come.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    /// Nothing was said yet: only `hello` is in order.
    Opening,
    /// The opening is done and the builds agree: a command is in order.
    Open,
    /// The opening is done and the builds differ: only `reread` is in
    /// order, which is the same in every version.
    Foreign,
    /// Its pairing is under way: `approve` and `cancel` are in order.
    Pairing,
    /// It asked for the file of paired browsers to be read again, and is
    /// answered once that is done: nothing more is in order.
    Rereading,
    /// It asked this of the web monitor, and is answered at the end of the
    /// turn: nothing more is in order.
    Asking(Asked),
    /// Its command is done: nothing more is in order.
    Done,
}

/// What a command asks that the web monitor's loop answers, once its turn
/// has attended to the web views.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Asked {
    /// `list`: who is connected.
    List,
    /// `status`: where the web monitor runs, and how full it is.
    Status,
}

/// One connection of a command.
#[derive(Debug)]
struct Connection {
    /// Its number, by which a pairing knows the place that started it.
    starter: Starter,
    stream: SocketStream,
    stage: Stage,
    /// What it sent of a message that is not whole yet.
    read: Vec<u8>,
    /// What is still to be written to it.
    unsent: Vec<u8>,
}

/// What begins a public address, which alone has a QR code.
const SECURE: &str = "https://";

/// The text of the QR code of a pairing for `address` whose code is
/// `code`: the address with the code after a `#`, where no request
/// carries it. None at `localhost`, which has no QR code. The web monitor
/// keeps the text nowhere: it is in the `code` message alone.
fn link(address: &str, code: &str) -> Option<String> {
    let public = address.starts_with(SECURE);
    public.then(|| format!("{address}/#pair={code}"))
}

/// The message `line` holds: its `type` and the whole object. None for
/// anything but an object that names no member twice and whose `type` is
/// text.
fn message(line: &[u8]) -> Option<(String, Value)> {
    let message = json::object(line)?;
    let [kind] = json::texts(&message, ["type"])?;
    Some((kind.to_owned(), message))
}

impl Connection {
    /// Queues `message` as one line.
    fn say(&mut self, message: &Value) {
        self.unsent
            .extend_from_slice(message.to_string().as_bytes());
        self.unsent.push(b'\n');
    }

    /// Takes the message `line` holds, at `now`. False when it is not a
    /// message that is in order: the connection is closed then.
    fn take(&mut self, line: &[u8], site: &mut Site, build: &str, now: Now) -> bool {
        let taken = message(line).map(|(kind, message)| match (self.stage, kind.as_str()) {
            (Stage::Opening, "hello") => self.hello(&message, build),
            (Stage::Open, kind) => self.open(kind, &message, site, now),
            (Stage::Pairing, kind) => self.decide(kind, &message, site, now),
            (_, kind) => self.reread(kind, &message),
        });
        taken.unwrap_or(false)
    }

    /// `approve` or `cancel`, for the pairing under way.
    fn decide(&mut self, kind: &str, message: &Value, site: &mut Site, now: Now) -> bool {
        match kind {
            "approve" => json::exactly(message, ["type", "name"])
                .is_some_and(|[_, name]| site.approve(&self.starter, name, now).is_some()),
            "cancel" => json::exactly(message, ["type"]).is_some() && site.cancel(&self.starter),
            _ => false,
        }
    }

    /// The opening: the command states its build, and is told this web
    /// monitor's build and version.
    fn hello(&mut self, message: &Value, build: &str) -> bool {
        let Some([_, theirs]) = json::exactly(message, ["type", "build"]) else {
            return false;
        };
        self.stage = if theirs == build {
            Stage::Open
        } else {
            Stage::Foreign
        };
        self.say(&json!({
            "type": "hello",
            "build": build,
            "version": env!("CARGO_PKG_VERSION"),
        }));
        true
    }

    /// `pair`: starts a pairing for the address named and answers with
    /// its code. When as many browsers are paired as may be, none is
    /// started: the command is told so, as the ending of its pairing.
    fn pair(&mut self, message: &Value, site: &mut Site, now: Now) -> bool {
        let address = json::exactly(message, ["type", "address"]).map(|[_, address]| address);
        let address = address.unwrap_or_default();
        let (stage, answer) = match site.start(self.starter.clone(), None, address, now) {
            Ok(Some((code, begun))) => (Stage::Pairing, started(address, &code.text(), &begun)),
            Err(Unstarted::Full) => (Stage::Done, unpaired(Why::FULL)),
            Ok(None) | Err(Unstarted::Failed(_)) => return false,
        };
        self.stage = stage;
        self.say(&answer);
        true
    }

    /// The one command of a connection that has opened, of the type
    /// `kind`.
    fn open(&mut self, kind: &str, message: &Value, site: &mut Site, now: Now) -> bool {
        match kind {
            "pair" => self.pair(message, site, now),
            "list" => self.asks(message, Asked::List),
            "status" => self.asks(message, Asked::Status),
            kind => self.reread(kind, message),
        }
    }

    /// `message` asks `what`, with nothing beside it, and is answered by
    /// [`Control::answer`] once the turn has attended to the web views.
    fn asks(&mut self, message: &Value, what: Asked) -> bool {
        let asked = json::exactly(message, ["type"]).is_some();
        if asked {
            self.stage = Stage::Asking(what);
        }
        asked
    }

    /// A message of the type `kind` that is `reread`, and no other: the
    /// file of paired browsers was changed. A command of
    /// any build may say so once it has opened, and none before. The
    /// command is answered by [`Control::reread`], once the file was read
    /// again.
    ///
    /// This message, its answer and the opening before it
    /// ([`Self::hello`]) are fixed for good: `c2 web revoke --all` of
    /// every other version sends these bytes and reads these answers, so
    /// no field is ever added to them or taken away. A test holds them.
    fn reread(&mut self, kind: &str, message: &Value) -> bool {
        let opened = matches!(self.stage, Stage::Open | Stage::Foreign);
        let asked = opened && kind == "reread" && json::exactly(message, ["type"]).is_some();
        if asked {
            self.stage = Stage::Rereading;
        }
        asked
    }

    /// Tells the command what `happened` to its pairing.
    fn tell(&mut self, happened: &Happened) {
        match happened {
            Happened::Started { .. } | Happened::WrongCode(_) => {}
            Happened::Entered(browser) => self.say(&json!({
                "type": "check",
                "check_number": browser.key.check_number().digits(),
                "suggested_name": browser.name.text(),
                "address": browser.address,
            })),
            Happened::Ended(ending) => {
                self.stage = Stage::Done;
                self.say(&ended(ending));
            }
        }
    }

    /// Reads what the command sent, without waiting and for no more than
    /// a turn's worth, and takes each whole message. False when the
    /// connection is over: it left, it failed, or it sent what is not in
    /// order. What it is owed by then is written first, once and without
    /// waiting: a command of another build that sent its opening and its
    /// command at once reads this web monitor's version from the opening
    /// it is owed, and names it.
    fn hear(&mut self, site: &mut Site, build: &str, now: Now) -> bool {
        let mut buffer = [u8::default(); READ_BYTES];
        let open = visitors::turn(|| match self.stream.read(&mut buffer) {
            Ok(0) => Step::Over,
            Ok(read) => self.heard(&buffer[..read], site, build, now),
            Err(error) => visitors::failed(&error),
        });
        if !open {
            self.write();
        }
        open
    }

    /// Takes each whole message of what was read before and `bytes`, which
    /// came now. The connection is over when one is not in order or is
    /// longer than a message may be.
    fn heard(&mut self, bytes: &[u8], site: &mut Site, build: &str, now: Now) -> Step {
        self.read.extend_from_slice(bytes);
        while let Some(end) = self.read.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.read.drain(..=end).collect();
            if line.len() > LINE_MOST || !self.take(&line[..end], site, build, now) {
                return Step::Over;
            }
        }
        if self.read.len() < LINE_MOST {
            Step::More
        } else {
            Step::Over
        }
    }

    /// Writes what the connection takes of what is unsent, without
    /// waiting. A command that is done has its connection ended once all
    /// is written. False when the connection is over.
    fn send(&mut self) -> bool {
        let open = visitors::turn(|| self.write());
        let done = self.unsent.is_empty() && self.stage == Stage::Done;
        if done {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
        open && !done
    }

    /// Writes once, without waiting, when something is unsent.
    fn write(&mut self) -> Step {
        if self.unsent.is_empty() {
            return Step::Wait;
        }
        match self.stream.write(&self.unsent) {
            Ok(written) => {
                self.unsent.drain(..written);
                Step::More
            }
            Err(error) => visitors::failed(&error),
        }
    }

    fn interest(&self) -> Interest {
        if self.unsent.is_empty() {
            Interest::Read
        } else {
            Interest::ReadWrite
        }
    }
}

/// The `code` message of a pairing for `address` that has `begun` with `code`.
fn started(address: &str, code: &str, begun: &Begun) -> Value {
    json!({
        "type": "code",
        "link": link(address, code),
        "code": code,
        "expires_ms": u64::try_from(begun.lasts.as_millis()).unwrap_or(u64::MAX),
        "replaced": begun.replaced,
    })
}

/// The `ended` message of a pairing that paired no browser, and `why`.
fn unpaired(why: Why) -> Value {
    json!({ "type": "ended", "result": why.word() })
}

/// The `ended` message of a pairing that ended as `ending`: its result,
/// and the browser ID of the browser that was paired.
fn ended(ending: &Ending) -> Value {
    match ending {
        Ending::Paired(browser) => json!({
            "type": "ended",
            "result": "paired",
            "browser": browser.key.browser_id(),
        }),
        Ending::Unpaired(why) => unpaired(*why),
        Ending::Failed(_) => json!({ "type": "ended", "result": "failed" }),
    }
}

/// The command socket and the connections of commands.
#[derive(Debug)]
pub(crate) struct Control {
    listener: SocketListener,
    /// Where the socket is, to remove it when the web monitor ends.
    path: PathBuf,
    connections: Vec<Connection>,
    /// The number the next connection gets.
    next: u64,
    /// Whether a command asked for the file of paired browsers to be read
    /// again and that is still to be done. It is done for a command that
    /// has gone since, too: its file is changed all the same.
    rereads: bool,
}

impl Control {
    /// Listens at `path`, in a private runtime directory. A socket that a
    /// killed web monitor left there is removed first; anything else at
    /// the path is refused and left as it is. The caller holds the home's
    /// web monitor lock, so no running web monitor owns that socket.
    pub(crate) fn listen(path: &Path) -> io::Result<Self> {
        runtime::validate_stale_socket(path)?;
        state::removed(path, &mut Patience::default())?;
        let listener = runtime::bind(path)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            path: path.to_owned(),
            connections: Vec::new(),
            // Any numbers do, as long as no two connections share one.
            next: u64::default(),
            rereads: false,
        })
    }

    /// One turn, at `now`: hears each connection whose slot of `ready`,
    /// in the order of [`Self::watches`], says it has something, admits
    /// the commands that wait to connect, tells each command what
    /// happened to its pairing since the last turn, and writes what each
    /// connection takes of what it is owed. Returns what happened, for
    /// the records.
    pub(crate) fn turn(
        &mut self,
        ready: &[bool],
        site: &mut Site,
        build: &str,
        now: Now,
    ) -> Vec<Event> {
        self.attend(ready, site, build, now);
        self.admit();
        let events = site.events();
        for event in &events {
            self.tell(event);
        }
        self.send(site);
        events
    }

    /// Admits the commands that wait to connect, without waiting for one:
    /// at most [`MOST`] in a turn. One whose peer is not this user is
    /// closed before a byte of it is read.
    fn admit(&mut self) {
        let waiting = |accepted: &io::Result<SocketStream>| !matches!(accepted, Err(error) if error.kind() == io::ErrorKind::WouldBlock);
        let accepted: Vec<_> = (0..MOST)
            .map(|_| peer::accept(&self.listener))
            .take_while(waiting)
            .collect();
        // A connection that failed the check is closed already, and left
        // out here.
        for stream in accepted.into_iter().flatten() {
            self.admitted(stream);
        }
    }

    fn admitted(&mut self, stream: SocketStream) {
        if self.connections.len() >= MOST || stream.set_nonblocking(true).is_err() {
            return;
        }
        self.connections.push(Connection {
            starter: Starter::Command(self.next),
            stream,
            stage: Stage::Opening,
            read: Vec::new(),
            unsent: Vec::new(),
        });
        self.next += 1;
    }

    /// A wait slot for each connection, in order.
    pub(crate) fn watches(&self) -> impl Iterator<Item = Watch<'_>> {
        let connections = self.connections.iter();
        connections.map(|connection| Watch::new(&connection.stream, connection.interest()))
    }

    /// Hears each connection whose slot of `ready`, in the order of
    /// [`Self::watches`], says it has something, and drops those that are
    /// over. A connection that goes while its pairing is under way
    /// cancels that pairing.
    fn attend(&mut self, ready: &[bool], site: &mut Site, build: &str, now: Now) {
        let mut ready = ready.iter().copied();
        let rereads = &mut self.rereads;
        self.connections.retain_mut(|connection| {
            let kept = !ready.next().unwrap_or(false) || connection.hear(site, build, now);
            if connection.stage == Stage::Rereading {
                *rereads = true;
            }
            if !kept {
                site.cancel(&connection.starter);
            }
            kept
        });
    }

    /// Tells the connection that started a pairing what `event` says of
    /// it. A connection that is gone is told nothing.
    fn tell(&mut self, event: &Event) {
        let mut connections = self.connections.iter_mut();
        if let Some(connection) = connections.find(|held| held.starter == event.starter) {
            connection.tell(&event.happened);
        }
    }

    /// Writes to each connection what it takes of what it is owed, and
    /// drops those that are over or whose command is done. A connection
    /// that goes while its pairing is under way cancels that pairing.
    fn send(&mut self, site: &mut Site) {
        self.connections.retain_mut(|connection| {
            let kept = connection.send();
            if !kept {
                site.cancel(&connection.starter);
            }
            kept
        });
    }

    /// Whether a command asked `what`, and is still to be answered.
    pub(crate) fn asks(&self, what: Asked) -> bool {
        let mut stages = self.connections.iter().map(|held| held.stage);
        stages.any(|stage| stage == Stage::Asking(what))
    }

    /// Answers each command that asked `what` with the message `answer`,
    /// which ends its command.
    pub(crate) fn answer(&mut self, what: Asked, answer: &str) {
        let asking = |connection: &&mut Connection| connection.stage == Stage::Asking(what);
        for connection in self.connections.iter_mut().filter(asking) {
            connection.stage = Stage::Done;
            connection.unsent.extend_from_slice(answer.as_bytes());
            connection.unsent.push(b'\n');
        }
    }

    /// When a command asked since this was last called for the file of
    /// paired browsers to be read again: has `read_again` do that, once
    /// however many asked, and then answers each of them `reread_done`,
    /// which ends its command. So whatever `read_again` does is done
    /// before any of them is answered, and it is done for a command that
    /// did not wait for its answer too.
    pub(crate) fn reread(&mut self, read_again: impl FnOnce()) {
        if std::mem::take(&mut self.rereads) {
            read_again();
        }
        let asking = |connection: &&mut Connection| connection.stage == Stage::Rereading;
        for connection in self.connections.iter_mut().filter(asking) {
            connection.stage = Stage::Done;
            connection.say(&json!({ "type": "reread_done" }));
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.connections.len()
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let _ = state::removed(&self.path, &mut Patience::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        browsers,
        key::tests::{BASE_POINT, CHECK_OF_BASE, ID_OF_BASE, text as key_text},
        pairing::{CODE_LASTS, Why},
        request::{Addresses, Post, Posting},
        site::tests::{AT, LIFE, zeros},
    };
    use climon2_test_term::give_up;
    use std::io::{BufRead, BufReader};

    const BUILD: &str = "0123456789abcdef";
    const HERE: &str = "http://localhost:7280";
    const HELLO: &str = "{\"type\":\"hello\",\"build\":\"0123456789abcdef\"}";
    const PAIR: &str = "{\"type\":\"pair\",\"address\":\"http://localhost:7280\"}";

    /// A command socket and the site its commands act on, in a folder of
    /// the test's own.
    struct Desk {
        folder: tempfile::TempDir,
        control: Control,
        site: Site,
        now: Now,
    }

    fn desk() -> Desk {
        let folder = crate::key_files::private_tempdir();
        let control = Control::listen(&folder.path().join("web.sock")).unwrap();
        let site = Site::new(folder.path(), Addresses::new(7280, &[]), zeros, LIFE);
        Desk {
            folder,
            control,
            site,
            now: AT,
        }
    }

    impl Desk {
        /// One turn in which every connection is looked at.
        fn turn(&mut self) -> Vec<Event> {
            self.site.turn(self.now);
            let (site, now) = (&mut self.site, self.now);
            self.control.turn(&[true; MOST], site, BUILD, now)
        }

        /// A command's connection, not yet admitted.
        fn connect(&self) -> Command {
            let stream = SocketStream::connect(self.folder.path().join("web.sock")).unwrap();
            give_up::limit_socket_reads(&stream);
            Command(BufReader::new(stream))
        }

        /// A command's connection, after the turn that admitted it.
        fn command(&mut self) -> Command {
            let command = self.connect();
            self.turn();
            command
        }

        /// A command that sent `lines`, after the turn that took them.
        fn sent(&mut self, lines: &[&str]) -> Command {
            let mut command = self.command();
            for line in lines {
                command.say(line);
            }
            self.turn();
            command
        }

        /// A browser enters `code` with the key [`BASE_POINT`].
        fn enter(&mut self, code: &str) -> String {
            let body = json!({ "code": code, "key": key_text(BASE_POINT), "name": "Safari" });
            let body = body.to_string();
            let posting = Posting {
                post: Post::Pair,
                address: HERE.to_owned(),
                length: body.len(),
            };
            let answer = self.site.post(&posting, body.as_bytes(), self.now);
            String::from_utf8(answer.body.to_vec()).unwrap()
        }
    }

    /// The command's end of a connection.
    struct Command(BufReader<SocketStream>);

    impl Command {
        fn say(&mut self, line: &str) {
            self.0.get_mut().write_all(line.as_bytes()).unwrap();
            self.0.get_mut().write_all(b"\n").unwrap();
        }

        /// The next message, or none when the connection has ended.
        fn heard(&mut self) -> Option<Value> {
            let mut line = String::new();
            match self.0.read_line(&mut line) {
                Ok(0) => None,
                Ok(_) => Some(serde_json::from_str(&line).expect("a line of JSON")),
                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => None,
                Err(error) => panic!("{error}"),
            }
        }

        /// Whether the web monitor has sent nothing more and has not
        /// ended the connection.
        fn waits(&mut self) -> bool {
            self.0.get_ref().set_nonblocking(true).unwrap();
            let read = self.0.fill_buf().map(<[u8]>::len);
            self.0.get_ref().set_nonblocking(false).unwrap();
            matches!(read, Err(error) if error.kind() == io::ErrorKind::WouldBlock)
        }
    }

    fn hello() -> Value {
        json!({ "type": "hello", "build": BUILD, "version": env!("CARGO_PKG_VERSION") })
    }

    /// The `code` message of a pairing that took the place of one under
    /// way, when `replaced`.
    fn code_of(replaced: bool) -> Value {
        json!({
            "type": "code",
            "code": "22222222",
            "expires_ms": 120_000,
            "link": null,
            "replaced": replaced,
        })
    }

    fn code() -> Value {
        code_of(false)
    }

    fn ended(result: &str) -> Value {
        json!({ "type": "ended", "result": result })
    }

    /// WSIGN-04, at the command socket: the opening, then `pair` gives
    /// the code and how long it is good for. The browser that enters it
    /// is told to the command with its check number, the name it gave and
    /// the address it used. `approve` saves it under the name given, and
    /// the command is told its browser ID and its connection ends.
    #[test]
    fn a_command_pairs_the_browser_it_approves() {
        let mut desk = desk();
        let mut command = desk.sent(&[HELLO]);
        assert_eq!(command.heard(), Some(hello()));
        assert!(command.waits());
        command.say(PAIR);
        let events = desk.turn();
        assert_eq!(events.len(), 1, "{events:?}");
        assert_eq!(command.heard(), Some(code()));
        assert!(command.waits());

        assert!(desk.enter("2222-2222").contains("waiting"));
        assert!(command.waits(), "it is told at the next turn");
        desk.turn();
        let check = json!({
            "type": "check",
            "check_number": CHECK_OF_BASE,
            "suggested_name": "Safari",
            "address": HERE,
        });
        assert_eq!(command.heard(), Some(check));
        assert!(command.waits());
        assert_eq!(browsers::read(desk.folder.path()).unwrap(), []);

        command.say("{\"type\":\"approve\",\"name\":\"My phone\"}");
        let events = desk.turn();
        assert!(
            matches!(
                &events[..],
                [Event {
                    happened: Happened::Ended(Ending::Paired(_)),
                    ..
                }]
            ),
            "{events:?}"
        );
        let paired = json!({ "type": "ended", "result": "paired", "browser": ID_OF_BASE });
        assert_eq!(command.heard(), Some(paired));
        assert_eq!(command.heard(), None, "its command is done");
        assert_eq!(desk.control.len(), 0);
        let saved = browsers::read(desk.folder.path()).unwrap();
        assert_eq!(saved[0].browser.name.text(), "My phone");
    }

    /// WCMD-03: a pairing for a listed public address is told the text
    /// of its QR code, which is that address with the code after a `#`.
    /// A pairing at `localhost` has none.
    #[test]
    fn a_pairing_for_a_public_address_is_told_the_text_of_its_qr_code() {
        let mut desk = desk();
        let listed = ["https://web.example.com", "https://tunnel.example.net:8443"];
        let listed =
            listed.map(|address| climon2_core::config::web::Origin::parse(address).unwrap());
        desk.site = Site::new(
            desk.folder.path(),
            Addresses::new(7280, &listed),
            zeros,
            LIFE,
        );
        for (address, link) in [
            (
                "https://web.example.com",
                json!("https://web.example.com/#pair=22222222"),
            ),
            (
                "https://tunnel.example.net:8443",
                json!("https://tunnel.example.net:8443/#pair=22222222"),
            ),
            (HERE, Value::Null),
        ] {
            let pair = json!({ "type": "pair", "address": address }).to_string();
            let mut command = desk.sent(&[HELLO, &pair]);
            assert_eq!(command.heard(), Some(hello()));
            let code = command.heard().unwrap();
            assert_eq!(code["link"], link, "{address}");
            assert_eq!(code["code"], json!("22222222"));
        }
        assert_eq!(link("http://localhost:7280", "22222222"), None);
        assert_eq!(link("https", "22222222"), None);
    }

    /// Messages that arrive together are taken in order, and so are those
    /// that arrive a byte at a time.
    #[test]
    fn messages_are_taken_in_order_however_they_arrive() {
        let mut desk = desk();
        let mut command = desk.sent(&[HELLO, PAIR]);
        assert_eq!(command.heard(), Some(hello()));
        assert_eq!(command.heard(), Some(code()));
        assert!(command.waits());

        let mut slow = desk.command();
        for byte in format!("{HELLO}\n").bytes() {
            slow.0.get_mut().write_all(&[byte]).unwrap();
            desk.turn();
        }
        assert_eq!(slow.heard(), Some(hello()));
        assert!(slow.waits());
    }

    /// `cancel` ends the pairing: the command is told so and its
    /// connection ends, and the code is refused from then on.
    #[test]
    fn cancel_ends_the_pairing() {
        let mut desk = desk();
        let mut command = desk.sent(&[HELLO, PAIR]);
        command.say("{\"type\":\"cancel\"}");
        let events = desk.turn();
        let cancelled = Happened::Ended(Ending::Unpaired(Why::CANCELLED));
        assert_eq!(events.last().unwrap().happened, cancelled);
        assert_eq!(command.heard(), Some(hello()));
        assert_eq!(command.heard(), Some(code()));
        assert_eq!(command.heard(), Some(ended("cancelled")));
        assert_eq!(command.heard(), None);
        assert!(desk.enter("22222222").contains("refused"));
    }

    /// A command that goes away while its pairing is under way cancels
    /// it, with a browser waiting or not: no code is left behind.
    #[test]
    fn a_command_that_goes_away_cancels_its_pairing() {
        for entered in [false, true] {
            let mut desk = desk();
            let command = desk.sent(&[HELLO, PAIR]);
            if entered {
                assert!(desk.enter("22222222").contains("waiting"));
                desk.turn();
            }
            drop(command);
            let events = desk.turn();
            let cancelled = Happened::Ended(Ending::Unpaired(Why::CANCELLED));
            assert_eq!(events.last().unwrap().happened, cancelled, "{entered}");
            assert_eq!(desk.control.len(), 0);
            assert!(desk.enter("22222222").contains("refused"));
            assert_eq!(browsers::read(desk.folder.path()).unwrap(), []);
        }
    }

    /// A pairing that ends by itself is told to its command, whose
    /// connection ends: a code that expired, and a pairing that a newer
    /// one replaced. M15: the command of the newer one is told that its
    /// pairing took another's place.
    #[test]
    fn a_pairing_that_ends_by_itself_is_told_to_its_command() {
        let mut desk = desk();
        let mut first = desk.sent(&[HELLO, PAIR]);
        let mut second = desk.sent(&[HELLO, PAIR]);
        assert_eq!(first.heard(), Some(hello()));
        assert_eq!(first.heard(), Some(code()));
        assert_eq!(first.heard(), Some(ended("replaced")));
        assert_eq!(first.heard(), None);
        assert_eq!(second.heard(), Some(hello()));
        assert_eq!(second.heard(), Some(code_of(true)));
        assert!(second.waits());
        desk.now.monotonic += CODE_LASTS;
        desk.turn();
        assert_eq!(second.heard(), Some(ended("expired")));
        assert_eq!(second.heard(), None);
        assert_eq!(desk.control.len(), 0);
    }

    /// A browser that was approved and could not be saved is told to the
    /// command as failed.
    #[test]
    fn a_browser_that_could_not_be_saved_is_told_as_failed() {
        let mut desk = desk();
        let mut command = desk.sent(&[HELLO, PAIR]);
        desk.enter("22222222");
        crate::key_files::owner_only_file_anew(desk.folder.path().join("browsers.json"), "damaged");
        command.say("{\"type\":\"approve\",\"name\":\"\"}");
        desk.turn();
        let heard: Vec<_> = std::iter::from_fn(|| command.heard()).collect();
        assert_eq!(heard.last(), Some(&ended("failed")), "{heard:?}");
    }

    /// WLIM-03 (P13, M13): with 32 browsers paired, `pair` starts
    /// nothing. The command is told `ended` with `full` and its
    /// connection ends; the file holds the same 32. With one fewer, a
    /// pairing starts.
    #[test]
    fn wlim_03_a_33rd_pairing_is_ended_as_full_when_a_command_starts_it() {
        let mut desk = desk();
        browsers::tests::fill(desk.folder.path(), 32, AT.wall);
        let held = browsers::read(desk.folder.path()).unwrap();
        let mut command = desk.sent(&[HELLO]);
        assert_eq!(command.heard(), Some(hello()));
        command.say(PAIR);
        assert_eq!(desk.turn(), [], "nothing was started");
        assert_eq!(command.heard(), Some(ended("full")));
        desk.turn();
        assert_eq!(command.heard(), None, "its connection ended");
        assert_eq!(desk.control.len(), 0);
        assert_eq!(browsers::read(desk.folder.path()).unwrap(), held);
        assert!(desk.enter("22222222").contains("refused"));

        let folder = desk.folder.path().to_owned();
        let own = |paired: &browsers::Paired| paired.browser == browsers::tests::numbered(32);
        assert_eq!(browsers::end(&folder, &mut || false, own).unwrap().len(), 1);
        let mut command = desk.sent(&[HELLO, PAIR]);
        assert_eq!(command.heard(), Some(hello()));
        assert_eq!(command.heard(), Some(code()));
    }

    /// A command of another build is told this build and version, and
    /// nothing it asks after that is in order.
    #[test]
    fn a_command_of_another_build_is_told_this_build_and_asks_nothing() {
        let mut desk = desk();
        let mut command = desk.sent(&["{\"type\":\"hello\",\"build\":\"fedcba9876543210\"}"]);
        assert_eq!(command.heard(), Some(hello()));
        assert!(command.waits());
        command.say(PAIR);
        assert_eq!(desk.turn(), []);
        assert_eq!(command.heard(), None);
    }

    /// WCMD-06 (W12): a command of another build that sends its opening
    /// and its command at once, as `c2` does, is still told this build
    /// and version before its connection is closed: it names the version
    /// that runs from that.
    #[test]
    fn wcmd_06_a_command_of_another_build_that_asks_at_once_is_told_the_version() {
        for asked in ["{\"type\":\"list\"}", PAIR] {
            let mut desk = desk();
            let foreign = "{\"type\":\"hello\",\"build\":\"fedcba9876543210\"}";
            let mut command = desk.sent(&[foreign, asked]);
            assert_eq!(command.heard(), Some(hello()), "{asked}");
            assert_eq!(command.heard(), None, "{asked}");
            assert_eq!(desk.control.len(), 0, "{asked}");
        }
    }

    /// W12, C5: `reread` is in order after the opening, from a command of
    /// this build and of any other. The command is answered `reread_done`
    /// only once the file was read again, which is done once for all that
    /// asked, and its connection ends then. With nobody asking, nothing
    /// is read again.
    #[test]
    fn reread_is_answered_once_the_file_was_read_again_whatever_the_build() {
        const REREAD: &str = "{\"type\":\"reread\"}";
        let mut desk = desk();
        let mut read_again = 0;
        desk.control.reread(|| read_again += 1);
        let mut same = desk.sent(&[HELLO]);
        desk.control.reread(|| read_again += 1);
        assert_eq!(read_again, 0, "nobody asked");
        let foreign = "{\"type\":\"hello\",\"build\":\"fedcba9876543210\"}";
        let mut other = desk.sent(&[foreign, REREAD]);
        same.say(REREAD);
        assert_eq!(desk.turn(), []);
        for command in [&mut same, &mut other] {
            assert_eq!(command.heard(), Some(hello()));
            assert!(command.waits(), "not before the file was read again");
        }
        desk.control.reread(|| read_again += 1);
        assert_eq!(read_again, 1, "once for both");
        desk.turn();
        for command in [&mut same, &mut other] {
            assert_eq!(command.heard(), Some(json!({ "type": "reread_done" })));
            assert_eq!(command.heard(), None, "its command is done");
        }
        assert_eq!(desk.control.len(), 0);
        desk.control.reread(|| read_again += 1);
        assert_eq!(read_again, 1, "each asks once");

        // A command that asked and did not wait for its answer.
        let mut left = desk.connect();
        left.say(HELLO);
        left.say(REREAD);
        drop(left);
        desk.turn();
        desk.turn();
        assert_eq!(desk.control.len(), 0);
        desk.control.reread(|| read_again += 1);
        assert_eq!(read_again, 2, "the file is read again all the same");
        desk.control.reread(|| read_again += 1);
        assert_eq!(read_again, 2);
    }

    /// WCMD-06 (W12): the opening and `reread` never change between
    /// versions, so their bytes are held here as a command of another
    /// version sends them, and the answers as it reads them: the two
    /// lines in one write, from a build this web monitor does not know.
    /// Whoever changes these bytes breaks `c2 web revoke --all` of every
    /// other version.
    #[test]
    fn wcmd_06_the_bytes_of_the_opening_and_of_reread_never_change() {
        const SENT: &[u8] =
            b"{\"build\":\"9f31c2d07a4be815\",\"type\":\"hello\"}\n{\"type\":\"reread\"}\n";
        let mut desk = desk();
        let mut command = desk.command();
        command.0.get_mut().write_all(SENT).unwrap();
        desk.turn();
        desk.control.reread(|| {});
        desk.turn();
        let mut answered = String::new();
        command.0.read_to_string(&mut answered).unwrap();
        let version = env!("CARGO_PKG_VERSION");
        let answers = format!(
            "{{\"build\":\"{BUILD}\",\"type\":\"hello\",\"version\":\"{version}\"}}\n\
             {{\"type\":\"reread_done\"}}\n"
        );
        assert_eq!(answered, answers);
    }

    /// W12, C5, C11: `list` is in order after the opening from a command
    /// of this build. Each command that asked is answered with the list
    /// it is given, once, and its connection ends then. A command that
    /// did not ask is told nothing of it.
    #[test]
    fn list_is_answered_with_the_list_once() {
        const LIST: &str = "{\"type\":\"list\"}";
        let listed = "{\"browsers\":[],\"passkeys\":[],\"type\":\"list\"}";
        let mut desk = desk();
        assert!(!desk.control.asks(Asked::List));
        let mut idle = desk.sent(&[HELLO]);
        assert!(!desk.control.asks(Asked::List), "nobody asked");
        desk.control.answer(Asked::List, listed);
        let mut first = desk.sent(&[HELLO, LIST]);
        let mut second = desk.sent(&[HELLO, LIST]);
        assert!(desk.control.asks(Asked::List));
        for command in [&mut first, &mut second, &mut idle] {
            assert_eq!(command.heard(), Some(hello()));
            assert!(command.waits(), "not before the list is made");
        }
        desk.control.answer(Asked::List, listed);
        assert!(!desk.control.asks(Asked::List), "each is answered once");
        desk.turn();
        for command in [&mut first, &mut second] {
            let heard = command.heard().unwrap();
            assert_eq!(heard, serde_json::from_str::<Value>(listed).unwrap());
            assert_eq!(command.heard(), None, "its command is done");
        }
        assert!(idle.waits());
        assert_eq!(desk.control.len(), 1);
        desk.control.answer(Asked::List, "{\"type\":\"never\"}");
        desk.turn();
        assert!(idle.waits(), "it did not ask");
    }

    /// C11: `status` is in order as `list` is, and each of the two is
    /// answered with its own answer and not with the other's.
    #[test]
    fn status_is_answered_with_the_status_and_not_the_list() {
        let mut desk = desk();
        let mut status = desk.sent(&[HELLO, "{\"type\":\"status\"}"]);
        assert!(desk.control.asks(Asked::Status));
        assert!(!desk.control.asks(Asked::List));
        let mut list = desk.sent(&[HELLO, "{\"type\":\"list\"}"]);
        for command in [&mut status, &mut list] {
            assert_eq!(command.heard(), Some(hello()));
        }
        desk.control.answer(Asked::Status, "{\"type\":\"status\"}");
        assert!(!desk.control.asks(Asked::Status), "it is answered once");
        assert!(desk.control.asks(Asked::List));
        desk.turn();
        assert_eq!(status.heard(), Some(json!({ "type": "status" })));
        assert_eq!(status.heard(), None, "its command is done");
        assert!(list.waits());
    }

    /// A `status` with a member it should not have, from a command of
    /// another build, or after another command closes its connection,
    /// which is given no status.
    #[test]
    fn a_status_that_is_not_in_order_closes_its_connection() {
        const STATUS: &str = "{\"type\":\"status\"}";
        let foreign = "{\"type\":\"hello\",\"build\":\"fedcba9876543210\"}";
        for lines in [
            &[STATUS][..],
            &[foreign, STATUS],
            &[HELLO, "{\"type\":\"status\",\"all\":true}"],
            &[HELLO, STATUS, STATUS],
            &[HELLO, "{\"type\":\"list\"}", STATUS],
        ] {
            let mut desk = desk();
            desk.sent(lines);
            assert!(!desk.control.asks(Asked::Status), "{lines:?}");
            assert_eq!(desk.control.len(), 0, "{lines:?}");
        }
    }

    /// A `list` before the opening, from a command of another build, one
    /// with a member it should not have, and anything sent after one
    /// close the connection, which is given no list.
    #[test]
    fn a_list_that_is_not_in_order_closes_its_connection() {
        const LIST: &str = "{\"type\":\"list\"}";
        let foreign = "{\"type\":\"hello\",\"build\":\"fedcba9876543210\"}";
        for lines in [
            &[LIST][..],
            &[foreign, LIST],
            &[HELLO, "{\"type\":\"list\",\"all\":true}"],
            &[HELLO, LIST, LIST],
            &[HELLO, LIST, "{\"type\":\"reread\"}"],
            &[HELLO, "{\"type\":\"reread\"}", LIST],
            &[HELLO, PAIR, LIST],
        ] {
            let mut desk = desk();
            let mut command = desk.sent(lines);
            assert!(!desk.control.asks(Asked::List), "{lines:?}");
            desk.control.answer(Asked::List, "{\"type\":\"list\"}");
            desk.turn();
            let said: Vec<Value> = std::iter::from_fn(|| command.heard()).collect();
            let listed = said.iter().any(|said| said["type"] == "list");
            assert!(!listed, "{lines:?}: {said:?}");
            assert_eq!(desk.control.len(), 0, "{lines:?}");
        }
    }

    /// A `reread` before the opening, one with a member it should not
    /// have, and anything sent after one close the connection, which is
    /// not answered. The first two have nothing read again.
    #[test]
    fn a_reread_that_is_not_in_order_closes_its_connection() {
        let mut read_again = 0;
        for lines in [
            &["{\"type\":\"reread\"}"][..],
            &[HELLO, "{\"type\":\"reread\",\"all\":true}"],
            &[HELLO, "{\"type\":\"reread\",\"type\":\"reread\"}"],
        ] {
            let mut desk = desk();
            let mut command = desk.sent(lines);
            desk.control.reread(|| read_again += 1);
            desk.turn();
            let said = std::iter::from_fn(|| command.heard()).last();
            assert_ne!(said, Some(json!({ "type": "reread_done" })), "{lines:?}");
        }
        assert_eq!(read_again, 0);
        for after in ["{\"type\":\"reread\"}", PAIR, "{\"type\":\"cancel\"}"] {
            let mut desk = desk();
            let mut command = desk.sent(&[HELLO, "{\"type\":\"reread\"}"]);
            command.say(after);
            assert_eq!(desk.turn(), [], "{after}");
            assert_eq!(command.heard(), Some(hello()));
            assert_eq!(command.heard(), None, "{after}");
            assert_eq!(desk.control.len(), 0);
        }
    }

    /// A message that is unknown, has a member it should not have, lacks
    /// one it needs or is out of order closes its connection, and starts
    /// or approves nothing.
    #[test]
    fn what_is_not_in_order_closes_the_connection() {
        let approve = "{\"type\":\"approve\",\"name\":\"n\"}";
        let cancel = "{\"type\":\"cancel\"}";
        let cases: &[&[&str]] = &[
            &[PAIR],
            &[cancel],
            &["not json"],
            &[""],
            &["[]"],
            &["\"hello\""],
            &["{\"build\":\"0123456789abcdef\"}"],
            &["{\"type\":7,\"build\":\"0123456789abcdef\"}"],
            &["{\"type\":\"hello\"}"],
            &["{\"type\":\"hello\",\"build\":7}"],
            &["{\"type\":\"hello\",\"build\":\"0123456789abcdef\",\"more\":1}"],
            &["{\"type\":\"hello\",\"version\":\"0123456789abcdef\"}"],
            &["{\"type\":\"reread\"}"],
            &[HELLO, HELLO],
            &[HELLO, approve],
            &[HELLO, cancel],
            &[HELLO, "{\"type\":\"pair\"}"],
            &[HELLO, "{\"type\":\"pair\",\"address\":7}"],
            &[
                HELLO,
                "{\"type\":\"pair\",\"address\":\"https://web.example.com\"}",
            ],
            &[
                HELLO,
                "{\"type\":\"pair\",\"address\":\"http://localhost:7280\",\"more\":1}",
            ],
            &[
                HELLO,
                "{\"type\":\"pair\",\"name\":\"http://localhost:7280\"}",
            ],
            &[HELLO, "{\"type\":\"unpair\",\"browser\":\"9ce2277e\"}"],
            // A member twice.
            &[
                HELLO,
                "{\"type\":\"pair\",\"address\":\"http://localhost:7280\",\"address\":\"http://localhost:7280\"}",
            ],
            &[
                HELLO,
                "{\"type\":\"pair\",\"type\":\"pair\",\"address\":\"http://localhost:7280\"}",
            ],
        ];
        for lines in cases {
            let mut desk = desk();
            let mut command = desk.command();
            for line in *lines {
                command.say(line);
            }
            assert_eq!(desk.turn(), [], "{lines:?}");
            let heard: Vec<_> = std::iter::from_fn(|| command.heard()).collect();
            assert!(heard.len() < lines.len(), "{lines:?}: {heard:?}");
            assert_eq!(desk.control.len(), 0, "{lines:?}");
        }
        // With a pairing under way, it is cancelled too.
        for line in [
            PAIR,
            HELLO,
            approve,
            "{\"type\":\"approve\"}",
            "{\"type\":\"cancel\",\"name\":\"n\"}",
            "{\"type\":\"cancel\",\"more\":null}",
        ] {
            let mut desk = desk();
            let mut command = desk.sent(&[HELLO, PAIR]);
            command.say(line);
            let events = desk.turn();
            let cancelled = Happened::Ended(Ending::Unpaired(Why::CANCELLED));
            assert_eq!(events.last().unwrap().happened, cancelled, "{line}");
            assert!(desk.enter("22222222").contains("refused"), "{line}");
        }
        // And with a browser waiting, what is no approval admits nobody.
        for line in [
            "{\"type\":\"approve\"}",
            "{\"type\":\"approve\",\"name\":7}",
            "{\"type\":\"approve\",\"name\":\"n\",\"more\":1}",
            "{\"type\":\"approved\",\"name\":\"n\"}",
        ] {
            let mut desk = desk();
            let mut command = desk.sent(&[HELLO, PAIR]);
            desk.enter("22222222");
            desk.turn();
            command.say(line);
            desk.turn();
            assert_eq!(browsers::read(desk.folder.path()).unwrap(), [], "{line}");
            let heard: Vec<_> = std::iter::from_fn(|| command.heard()).collect();
            assert_eq!(heard.last().unwrap()["type"], "check", "{line}");
        }
    }

    /// WCMD-07 (W12): a message that is not of the protocol closes the
    /// connection it came on, with no answer, and that connection alone.
    /// A pairing that another connection started is not cancelled, a
    /// connection that has said nothing and one that has only opened are
    /// still held and told nothing, and each then goes on as if nothing
    /// had come: the pairing pairs its browser, and the others are
    /// answered.
    #[test]
    fn wcmd_07_an_unknown_message_closes_its_own_connection_alone() {
        let mut desk = desk();
        let mut pairing = desk.sent(&[HELLO, PAIR]);
        assert_eq!(pairing.heard(), Some(hello()));
        assert_eq!(pairing.heard(), Some(code()));
        let mut silent = desk.command();
        let mut opened = desk.sent(&[HELLO]);
        assert_eq!(opened.heard(), Some(hello()));

        let unknown = [
            "{\"type\":\"launch\"}",
            "{\"type\":\"revoke_everything\",\"now\":true}",
            "{\"type\":7}",
            "{\"kind\":\"hello\"}",
            "[\"hello\"]",
            "launch",
            "",
        ];
        for line in unknown {
            for opening in [&[][..], &[HELLO][..]] {
                let mut command = desk.sent(opening);
                assert_eq!(desk.control.len(), 4, "{line}");
                command.say(line);
                assert_eq!(desk.turn(), [], "{line}: nothing happened to a pairing");
                let heard: Vec<_> = std::iter::from_fn(|| command.heard()).collect();
                let answered: Vec<_> = opening.iter().map(|_| hello()).collect();
                assert_eq!(heard, answered, "{line}: no answer, and the end");
                assert_eq!(desk.control.len(), 3, "{line}");
                for other in [&mut pairing, &mut silent, &mut opened] {
                    assert!(other.waits(), "{line}");
                }
            }
        }

        // The pairing goes on and pairs its browser.
        assert!(desk.enter("22222222").contains("waiting"));
        desk.turn();
        assert_eq!(pairing.heard().unwrap()["type"], "check");
        pairing.say("{\"type\":\"approve\",\"name\":\"Mine\"}");
        desk.turn();
        let paired = json!({ "type": "ended", "result": "paired", "browser": ID_OF_BASE });
        assert_eq!(pairing.heard(), Some(paired));
        assert_eq!(browsers::read(desk.folder.path()).unwrap().len(), 1);
        // The other two are served: one opens, and one asks.
        silent.say(HELLO);
        opened.say("{\"type\":\"reread\"}");
        desk.turn();
        assert_eq!(silent.heard(), Some(hello()));
        desk.control.reread(|| {});
        desk.turn();
        assert_eq!(opened.heard(), Some(json!({ "type": "reread_done" })));
    }

    /// A message of 65,536 bytes with its line end is taken, and one byte
    /// more closes the connection, whole or not.
    #[test]
    fn a_message_over_65536_bytes_closes_the_connection() {
        let padded = |bytes: usize| format!("{HELLO}{}", " ".repeat(bytes - HELLO.len() - 1));
        let mut desk = desk();
        let mut command = desk.sent(&[&padded(LINE_MOST)]);
        assert_eq!(command.heard(), Some(hello()));
        assert!(command.waits());
        let mut command = desk.sent(&[&padded(LINE_MOST + 1)]);
        assert_eq!(command.heard(), None);
        let mut endless = desk.command();
        let unended = " ".repeat(LINE_MOST - 1);
        endless.0.get_mut().write_all(unended.as_bytes()).unwrap();
        desk.turn();
        assert!(endless.waits(), "it may still end within the limit");
        endless.0.get_mut().write_all(b" ").unwrap();
        desk.turn();
        assert_eq!(endless.heard(), None);
        assert_eq!(desk.control.len(), 1);
    }

    /// Sixteen connections are held at most: one more is closed unread,
    /// and those held are still served. A place that is freed is taken by
    /// the next.
    #[test]
    fn the_17th_connection_is_closed_unread() {
        let mut desk = desk();
        let mut held: Vec<_> = (0..MOST).map(|_| desk.connect()).collect();
        desk.turn();
        assert_eq!(desk.control.len(), MOST);
        let mut late = desk.connect();
        desk.turn();
        assert_eq!(late.heard(), None);
        assert_eq!(desk.control.len(), MOST);
        for command in &mut held {
            command.say(HELLO);
        }
        desk.turn();
        for command in &mut held {
            assert_eq!(command.heard(), Some(hello()));
        }
        held.pop();
        desk.turn();
        let mut next = desk.sent(&[HELLO]);
        assert_eq!(next.heard(), Some(hello()));
    }

    /// More commands than a turn admits wait for the next turn; none is
    /// lost.
    #[test]
    fn a_turn_admits_at_most_16_commands() {
        let mut desk = desk();
        let waiting: Vec<_> = (0..MOST + 3).map(|_| desk.connect()).collect();
        desk.turn();
        assert_eq!(desk.control.len(), MOST);
        drop(waiting);
        desk.turn();
        assert_eq!(desk.control.len(), 3, "those that left go, the rest come");
        desk.turn();
        assert_eq!(desk.control.len(), 0);
    }

    /// Only a connection said to have something is heard, and a
    /// connection is watched for room to write only while it is owed
    /// something.
    #[test]
    fn only_a_ready_connection_is_heard() {
        let mut desk = desk();
        let mut command = desk.sent(&[]);
        command.say(HELLO);
        let (site, now) = (&mut desk.site, desk.now);
        desk.control.turn(&[false], site, BUILD, now);
        assert!(command.waits());
        desk.control.turn(&[], site, BUILD, now);
        assert!(command.waits());
        let interest = |control: &Control| control.connections[0].interest();
        assert_eq!(interest(&desk.control), Interest::Read);
        desk.control.connections[0].unsent.push(b'\n');
        assert_eq!(interest(&desk.control), Interest::ReadWrite);
        assert_eq!(desk.control.watches().count(), 1);
        desk.control.turn(&[true], site, BUILD, now);
        assert_eq!(interest(&desk.control), Interest::Read);
    }

    /// A connection that cannot be written to is over, and its pairing is
    /// cancelled with it.
    #[test]
    fn a_connection_that_cannot_be_written_to_is_over() {
        let mut desk = desk();
        let command = desk.sent(&[HELLO, PAIR]);
        drop(command);
        desk.control.connections[0].unsent.push(b'\n');
        desk.control.send(&mut desk.site);
        assert_eq!(desk.control.len(), 0);
        let cancelled = Happened::Ended(Ending::Unpaired(Why::CANCELLED));
        assert_eq!(desk.site.events().last().unwrap().happened, cancelled);
    }

    /// The socket is removed when the web monitor ends, and what is no
    /// socket at its path is refused and left as it is.
    #[test]
    fn the_socket_goes_when_the_web_monitor_ends() {
        let desk = desk();
        let path = desk.folder.path().join("web.sock");
        assert!(path.exists());
        let Desk {
            folder, control, ..
        } = desk;
        drop(control);
        assert!(!path.exists());
        std::fs::write(&path, "a file").unwrap();
        assert!(Control::listen(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a file");
        drop(folder);
    }
}
