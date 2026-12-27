//! The web monitor's one loop: it takes connections on its listeners and
//! on its command socket, and attends to its visitors and to the commands
//! until it is told to stop. Nothing in it waits on one connection, so no
//! visitor and no command holds up another or the stop.
use crate::{
    access::Access,
    board::Board,
    browsers::{self, Life, Paired},
    clock::{Clock, Now},
    control::{Asked, Control},
    library::Keys,
    listing::Listing,
    page,
    passkeys::Passkeys,
    policy::Violations,
    preferences::Preferences,
    push::Subscribers,
    records::{self, Records},
    request::Addresses,
    setup::Setup,
    site::Site,
    status::Facts,
    transport::Carrier,
    upgrade::{Due, Upgrading},
    uses::Uses,
    views::{News, Revoking, Views},
    visitors::{Desk, MOST, Visitors},
};
use climon2_core::config::web::Origin;
use climon2_platform::{
    randomness,
    upgrade::Restart,
    waiting::{self, Interest, Watch},
};
use std::{
    io, iter,
    net::{TcpListener, TcpStream},
    path::Path,
    time::Duration,
};

mod following;
mod stopping;
mod withdrawing;

pub(crate) use stopping::ANSWER_WITHIN;

/// How long one wait for a connection or for bytes lasts before the stop
/// is checked again.
const TICK: Duration = Duration::from_millis(20);

/// Where a web monitor is reached, and where it keeps what it remembers.
pub(crate) struct Doors<'a> {
    /// Its loopback listeners, all on one port.
    pub(crate) listeners: &'a [TcpListener],
    /// Its command socket.
    pub(crate) control: &'a mut Control,
    /// The home's `web` folder.
    pub(crate) folder: &'a Path,
    /// The public addresses it is served at when it starts.
    pub(crate) addresses: &'a [Origin],
    /// Those of them that its settings list, which no transport withdraws.
    pub(crate) listed: &'a [Origin],
    /// The transport, which may withdraw an address it reported.
    pub(crate) carrier: &'a mut Carrier,
    /// How long a pairing lasts without use, as its settings say.
    pub(crate) life: Life,
    /// Where the newest state of the monitor is put.
    pub(crate) board: &'a Board,
    /// What each web view is told of the configuration.
    pub(crate) setup: &'a Setup,
    /// The keys of the commands, which a web view may change.
    pub(crate) keys: &'a mut Keys,
    /// The web view preferences, which a web view may change.
    pub(crate) preferences: &'a mut Preferences,
    /// Who is subscribed to notifications, which a web view may change
    /// for its own paired browser.
    pub(crate) notifications: &'a mut Subscribers,
    /// Where it runs, for the command that asks.
    pub(crate) facts: &'a Facts,
}

/// What the turns of the loop act on.
struct Hall<'a> {
    listeners: &'a [TcpListener],
    control: &'a mut Control,
    /// The home's `web` folder.
    folder: &'a Path,
    /// How long a pairing lasts without use.
    life: Life,
    /// Where the web monitor runs, for the command that asks.
    facts: &'a Facts,
    /// The public addresses its settings list.
    listed: &'a [Origin],
    carrier: &'a mut Carrier,
    visitors: Visitors,
    /// The connections that signed in.
    views: Views,
    site: Site,
    /// The passkeys, to which a web view may add one.
    passkeys: Passkeys,
    board: &'a Board,
    setup: &'a Setup,
    keys: &'a mut Keys,
    preferences: &'a mut Preferences,
    /// The paired browsers, for what revokes one.
    revoking: Revoking,
    /// Who can get in, and each change to it that is still to be said.
    access: Access,
    /// When each paired browser that is connected was last used.
    uses: Uses,
    /// The list of paired browsers and passkeys, as the web views are
    /// told it.
    listing: Listing,
    notifications: &'a mut Subscribers,
    /// What the web views reported of their content security policy
    /// since the last whole minute.
    violations: Violations,
}

impl<'a> Hall<'a> {
    /// The hall behind `doors`, with nobody in it yet.
    fn behind(doors: Doors<'a>) -> io::Result<Self> {
        let addresses = Addresses::new(port(doors.listeners)?, doors.addresses);
        let passkeys = Passkeys::of(doors.folder, randomness::fill);
        Ok(Self {
            listeners: doors.listeners,
            control: doors.control,
            folder: doors.folder,
            life: doors.life,
            facts: doors.facts,
            listed: doors.listed,
            carrier: doors.carrier,
            visitors: Visitors::of(addresses.clone()),
            views: Views::default(),
            site: Site::new(doors.folder, addresses, randomness::fill, doors.life),
            access: Access::knowing(browsers::read(doors.folder), passkeys.all()),
            passkeys,
            board: doors.board,
            setup: doors.setup,
            keys: doors.keys,
            preferences: doors.preferences,
            revoking: Revoking::of(doors.folder),
            uses: Uses::of(doors.folder, doors.life),
            listing: Listing::of(doors.folder, doors.life),
            notifications: doors.notifications,
            violations: Violations::default(),
        })
    }
}

/// How the loop ended.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Ended {
    /// A signal stopped the web monitor: its number.
    Stopped(u32),
    /// A new version is installed, and the web monitor restarts in place.
    Restarting(Restart),
}

/// Serves behind `doors` until `stopped` names the signal that stops the
/// web monitor, or `due` says at the end of a turn, by that turn's time,
/// that a restart into a new version is due (#1415). One that waits for
/// valid settings (#1416) is recorded, and the loop goes on. At its end it
/// closes its web views (`stopping`) and says how it ended. It ends too
/// when the monitor library's thread ends by itself, which is a failure.
/// Each turn reads `clock` once, after its wait, and `records` records what
/// is due then.
pub(crate) fn until_ended(
    doors: Doors<'_>,
    clock: &mut dyn Clock,
    records: &mut Records,
    mut stopped: impl FnMut() -> Option<u32>,
    mut due: impl FnMut(Now) -> Option<Upgrading>,
) -> io::Result<Ended> {
    let mut hall = Hall::behind(doors)?;
    let left = turns(&mut hall, clock, records, &mut stopped, &mut due)?;
    closed(&mut hall, clock, records, left)
}

/// Closes the web views of `hall`, whose turns are over because of `left`,
/// and records each as it ended: how the loop ended.
fn closed(
    hall: &mut Hall<'_>,
    clock: &mut dyn Clock,
    records: &mut Records,
    left: Left,
) -> io::Result<Ended> {
    let (now, ended) = match left {
        Left::Stopped(signal) => (stopping::stop(hall, clock)?, Ended::Stopped(signal)),
        Left::Due(Due { restart, serves }) => (
            stopping::restart(hall, clock, &serves)?,
            Ended::Restarting(restart),
        ),
    };
    left_views(&mut hall.views, now, records);
    Ok(ended)
}

/// Records at `now` each of `views` that ended and was not recorded yet
/// (D2, D12, D14).
fn left_views(views: &mut Views, now: Now, records: &mut Records) {
    for ended in views.ended() {
        records.ended(now, &ended);
    }
}

/// Why the loop takes no further turn.
enum Left {
    /// A signal came: its number.
    Stopped(u32),
    /// A restart is due.
    Due(Due),
}

/// Takes turns in `hall` until `stopped` names a signal or `due` a
/// restart, which is recorded: why it takes no more.
fn turns(
    hall: &mut Hall<'_>,
    clock: &mut dyn Clock,
    records: &mut Records,
    stopped: &mut dyn FnMut() -> Option<u32>,
    due: &mut dyn FnMut(Now) -> Option<Upgrading>,
) -> io::Result<Left> {
    loop {
        if let Some(signal) = stopped() {
            return Ok(Left::Stopped(signal));
        }
        let now = timed(hall, clock, records)?;
        if let Some(due) = due(now).and_then(|upgrading| told(upgrading, now, records)) {
            return Ok(Left::Due(due));
        }
    }
}

/// Records at `now` what there is to do about a new version: the restart,
/// when it is due, and otherwise why it waits.
fn told(upgrading: Upgrading, now: Now, records: &mut Records) -> Option<Due> {
    match upgrading {
        Upgrading::Waits(waits) => {
            records.restart_waits(now, &waits);
            None
        }
        Upgrading::Due(due) => {
            records.restarting(now, &due.restart.into);
            Some(due)
        }
    }
}

/// One turn at the time `clock` reads once its wait is over, which is told
/// when the turn has ended, and returned. There is none once the monitor
/// has ended.
fn timed(hall: &mut Hall<'_>, clock: &mut dyn Clock, records: &mut Records) -> io::Result<Now> {
    if hall.board.is_left() {
        return Err(io::Error::other("the monitor ended by itself"));
    }
    timed_after(ready, hall, clock, records)
}

/// One turn that waits with `wait`. The clock is read only once the wait
/// is over, so everything the turn judges by time, a code's two minutes
/// and an approval's five among it, is judged at the time the turn acts.
/// A web monitor that stood still during its wait, stopped and continued
/// by a signal for one, judges by the time it is when it goes on.
fn timed_after(
    wait: impl FnOnce(&Hall<'_>) -> io::Result<Vec<bool>>,
    hall: &mut Hall<'_>,
    clock: &mut dyn Clock,
    records: &mut Records,
) -> io::Result<Now> {
    let ready = wait(hall)?;
    let now = clock.now();
    records.turn(now);
    turn(hall, &ready, now, records)?;
    clock.turn_ended().map(|()| now)
}

/// The web monitor's own port: the one its listeners are bound to, which
/// is one port on every address (`listen.rs`).
pub(crate) fn port(listeners: &[TcpListener]) -> io::Result<u16> {
    let Some(listener) = listeners.first() else {
        return Err(io::Error::other("the web monitor has no listener"));
    };
    Ok(listener.local_addr()?.port())
}

/// One turn, at `now`, which was read after the wait that found `ready`:
/// does what is due at `now`, attends to the visitors, the web views and
/// the commands that sent some and admits the new connections. A visitor
/// whose time is up at `now` is closed before anything it sent is read.
/// What the visitors were refused is counted, and leaves as one summary
/// when a minute of the run is over. What happened to a pairing meanwhile
/// is recorded and told to the command that started it. A pairing that a
/// paired browser started is cancelled once that browser has had no web
/// view connected for five minutes, judged after this turn's web views
/// were attended to. The last use of each paired browser is kept as this
/// turn's web views have it, and a pairing that was not used for its days
/// and has no web view ends and is recorded ([`crate::uses`]). For a command that asked for it, the file
/// of paired browsers is read again, and the web views of every pairing
/// that is gone from it are closed, and every other takes the name its
/// browser has there, before that command is answered. A web view that
/// signed in is recorded, and so is one that was displaced by another that
/// its user opened. An address that the transport withdrew is served no
/// more, before any request of the turn is read, and its web views are
/// closed, one that signed in during the turn among them, and nothing is sent to a browser that was paired
/// there. A web view whose connection is over is recorded with its close
/// reason and its counters. What there is to say of notifications since the
/// last turn began is printed first, so that what is said of them at the
/// start comes before anything a turn does. At the end the list of paired
/// browsers and passkeys is made of what the files hold and of who is
/// connected now ([`crate::listing`]), so without a pairing that ended in
/// this turn: a command that asked for it is answered with it, and the web
/// views are told it from the next turn on.
fn turn(hall: &mut Hall<'_>, ready: &[bool], now: Now, records: &mut Records) -> io::Result<()> {
    let (accepting, calling) = ready.split_at(hall.listeners.len());
    let (visiting, calling) = calling.split_at(hall.visitors.len());
    let (viewing, commanding) = calling.split_at(hall.views.len());
    records.notifications(now, &hall.notifications.lines());
    hall.board.lines().reads(now.monotonic);
    hall.withdraws();
    hall.notifications.serves(hall.site.addresses());
    let site = &mut hall.site;
    site.turn(now);
    let mut news = News {
        now,
        shown: &hall.board.newest(),
        lines: hall.board.lines(),
        setup: hall.setup,
        keys: hall.keys,
        preferences: hall.preferences,
        site,
        revoking: &mut hall.revoking,
        notifications: hall.notifications,
        passkeys: &hall.passkeys,
        access: &mut hall.access,
        browsers: hall.listing.message(),
        violations: &mut hall.violations,
    };
    hall.views.attend(viewing, &mut news);
    let displaced = hall.views.displaced();
    displaced
        .iter()
        .for_each(|(browser, why)| records.displaced(now, browser, *why));
    left_views(&mut hall.views, now, records);
    let signed = hall
        .visitors
        .attend(visiting, now.monotonic, &mut site.at(now));
    let arrived = hall.views.admit(signed, now, hall.notifications);
    arrived
        .iter()
        .for_each(|arrived| records.connected(now, arrived));
    hall.views.withdrawn(site.addresses(), now.monotonic);
    site.attended(hall.views.places(), now);
    hall.uses.turn(hall.views.paired(), now);
    hall.access.expired(&hall.uses.expired(now));
    let listening = hall.listeners.iter().zip(accepting);
    for (listener, _) in listening.filter(|(_, ready)| **ready) {
        let visitors = &mut hall.visitors;
        admit(|| waiting_on(listener), now, visitors, &mut site.at(now));
    }
    for event in hall.control.turn(commanding, site, page::BUILD, now) {
        records.pairing(now, &event);
        hall.access.pairing(&event);
    }
    read_again(hall, now);
    for done in hall.board.lines().links() {
        records.linked(now, &done);
    }
    for activity in hall.board.lines().acts() {
        records.acted(now, &activity);
    }
    records.visitors(now, hall.site.refused());
    records.violations(now, &mut hall.violations);
    announced(hall, now, records);
    following::followed(hall, now);
    listed(hall, now);
    told_status(hall, now);
    Ok(())
}

/// For a command that asked for it, reads the files of paired browsers
/// and passkeys again, at `now`, before that command is answered: the web
/// views of every pairing that is gone from the file are closed, every
/// other takes the name its browser has there, and whoever went is a
/// change to who can get in, made on the serving machine
/// ([`crate::access`]).
fn read_again(hall: &mut Hall<'_>, now: Now) {
    let (views, site, access) = (&mut hall.views, &mut hall.site, &mut hall.access);
    let (folder, passkeys) = (hall.folder, &hall.passkeys);
    let notifications = &mut *hall.notifications;
    hall.control.reread(|| {
        let stored = browsers::read(folder);
        let paired = stored.as_ref().ok().cloned().unwrap_or_default();
        views.keep(&paired, now.monotonic, site);
        views.named(&paired);
        notifications.read_again();
        access.read_again(stored, passkeys.all());
    });
}

/// The end of a turn at `now`: each change to who can get in that the
/// turn made or found is one record and one line, and an announcement
/// for the web views that are connected (P9, D18). One that cannot be
/// left for them, because too many wait, is recorded as not announced.
fn announced(hall: &mut Hall<'_>, now: Now, records: &mut Records) {
    for change in hall.access.changes() {
        records.changed(now, &change);
        if !hall.board.lines().announces(change.announced()) {
            records::not_announced();
        }
    }
}

/// The end of a turn at `now`: answers each command that asked how the web
/// monitor stands.
fn told_status(hall: &mut Hall<'_>, now: Now) {
    if hall.control.asks(Asked::Status) {
        let paired = browsers::count(hall.folder, hall.life, now.wall).ok();
        let notifications = hall.notifications.working();
        let status = hall
            .facts
            .message(hall.views.seated(), paired, notifications);
        hall.control.answer(Asked::Status, &status);
    }
}

/// The end of a turn at `now`: makes the list of paired browsers and
/// passkeys for the web views, and answers each command that asked for it.
/// Each subscription that a push service said is gone is deleted first, so
/// that its browser is told.
fn listed(hall: &mut Hall<'_>, now: Now) {
    hall.notifications.settles();
    let asked = hall.control.asks(Asked::List);
    let notifications = &*hall.notifications;
    let stands = |paired: &Paired| notifications.stands(&paired.browser);
    if let Some(list) = (hall.listing).turn(&hall.views.viewing(), asked, now.wall, &stands) {
        hall.control.answer(Asked::List, &list);
    }
}

/// Whether each listener, then each visitor, then each web view, then
/// each command has something to act on, after waiting a tick for any.
/// A wait that a signal interrupted finds nothing, and the caller checks
/// for a stop before it waits again.
///
/// A connection whose socket may hold a message that was read already
/// ([`held`]) has something to act on whatever its connection says, and
/// while there is one the wait is no wait at all.
fn ready(hall: &Hall<'_>) -> io::Result<Vec<bool>> {
    let listening = hall.listeners.iter();
    let listening = listening.map(|listener| Watch::new(listener, Interest::Read));
    let calling = hall.visitors.watches().chain(hall.views.watches());
    let calling = calling.chain(hall.control.watches());
    let mut watches: Vec<_> = listening.chain(calling).collect();
    let held = held(hall);
    uninterrupted(waiting::wait(&mut watches, patience(&held)))?;
    let held = held.into_iter().chain(iter::repeat(false));
    let ready = watches.iter().zip(held);
    Ok(ready.map(|(watch, held)| watch.ready() | held).collect())
}

/// What `waited` came to, for which an interrupted wait is no failure: it
/// leaves every watch as it was made, not ready.
fn uninterrupted(waited: io::Result<usize>) -> io::Result<()> {
    match waited {
        Err(error) if error.kind() != io::ErrorKind::Interrupted => Err(error),
        _ => Ok(()),
    }
}

/// For each listener, then each visitor, then each web view, in the
/// order of [`ready`]: whether its socket may hold a message that was
/// read from its connection already. Such a message is in no connection
/// any more, so no wait for the network would find it. A listener holds
/// nothing.
fn held(hall: &Hall<'_>) -> Vec<bool> {
    let listening = hall.listeners.iter().map(|_| false);
    let calling = hall.visitors.held().chain(hall.views.held());
    listening.chain(calling).collect()
}

/// How long a turn waits for the network: a tick, and not at all while
/// one of `held` says that a message may be waiting here already.
fn patience(held: &[bool]) -> Duration {
    if held.contains(&true) {
        Duration::ZERO
    } else {
        TICK
    }
}

/// Admits the connections that `waiting` gives until it has none: at most
/// as many in a turn as are held at once, so connections that keep coming
/// cannot keep the web monitor from its visitors or from its stop. The
/// next turn admits the rest. `desk` is told of each visitor that made
/// room for a newer one.
fn admit(
    mut waiting: impl FnMut() -> Option<TcpStream>,
    now: Now,
    visitors: &mut Visitors,
    desk: &mut dyn Desk,
) {
    for _ in 0..MOST {
        let Some(stream) = waiting() else {
            return;
        };
        visitors.admit(stream, now.monotonic, desk);
    }
}

/// A connection that waits on `listener`, which never waits for one. A
/// failed accept is none: the next turn tries again.
fn waiting_on(listener: &TcpListener) -> Option<TcpStream> {
    listener.accept().ok().map(|(stream, _)| stream)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        answers::{self, Refusal},
        clock::Now,
        library::keys_in,
        preferences::tests::preferences_in,
        records::tests::{printing, unread},
        socket::{
            close,
            tests::{closing, framed},
        },
        terminal::tests::stopped,
        upgrade::Waits,
        visitors::HEAD_MOST,
    };
    use climon2_platform::loopback::Loopback;
    use climon2_test_term::give_up;
    use std::{
        io::{Read, Write},
        net::SocketAddr,
        sync::atomic::{AtomicU32, Ordering},
        thread,
    };
    use tungstenite::Message;

    /// The bytes of `answer` as they are sent.
    fn sent(answer: answers::Answer) -> Vec<u8> {
        [&answer.head[..], answer.body].concat()
    }

    /// The fixed refusal of what is not on the closed list.
    fn not_found() -> Vec<u8> {
        sent(Refusal::PATH.answer(true))
    }

    /// A request for what is no file of the page.
    const REQUEST: &[u8] = b"GET /nothing HTTP/1.1\r\nHost: localhost\r\n\r\n";

    /// A `web` folder and a command socket of a test's own.
    pub(crate) struct Place {
        folder: tempfile::TempDir,
        control: Control,
        board: Board,
        setup: Setup,
        keys: Keys,
        preferences: Preferences,
        pub(super) notifications: Subscribers,
        facts: Facts,
        /// The public addresses its web monitor is served at: none,
        /// unless a test names some.
        pub(super) addresses: Vec<Origin>,
        /// Those that its settings list, of which no transport has a say.
        pub(super) listed: Vec<Origin>,
        pub(super) carrier: Carrier,
        /// How long a pairing lasts without use: 30 days, unless a test
        /// sets another life.
        pub(crate) life: Life,
    }

    impl Place {
        pub(crate) fn new() -> Self {
            let folder = crate::key_files::private_tempdir();
            let control = Control::listen(&folder.path().join("web.sock")).unwrap();
            let config = climon2_core::config::web::WebConfig::parse(b"").unwrap();
            Self {
                preferences: preferences_in(folder.path()),
                keys: keys_in(folder.path()),
                notifications: Subscribers::none("not in this test"),
                folder,
                control,
                board: Board::default(),
                setup: Setup::of(&config),
                facts: crate::status::tests::plain(),
                addresses: Vec::new(),
                listed: Vec::new(),
                carrier: Carrier::default(),
                life: Life::days(30),
            }
        }

        /// Its `web` folder.
        pub(crate) fn folder(&self) -> &Path {
            self.folder.path()
        }

        pub(crate) fn doors<'a>(&'a mut self, listeners: &'a [TcpListener]) -> Doors<'a> {
            Doors {
                listeners,
                control: &mut self.control,
                folder: self.folder.path(),
                addresses: &self.addresses,
                listed: &self.listed,
                carrier: &mut self.carrier,
                life: self.life,
                board: &self.board,
                setup: &self.setup,
                keys: &mut self.keys,
                preferences: &mut self.preferences,
                notifications: &mut self.notifications,
                facts: &self.facts,
            }
        }
    }

    /// Serves on a loopback listener until `visit` returns, then stops
    /// with signal 15 and gives what `visit` returned.
    fn served<T>(visit: impl FnOnce(SocketAddr) -> T) -> T {
        served_at(Vec::new(), visit)
    }

    /// As [`served`], by a web monitor that lists the public addresses
    /// [`until_ended`] for a web monitor that no new version is installed
    /// for: the signal that stopped it.
    pub(super) fn until_stopped(
        doors: Doors<'_>,
        clock: &mut dyn Clock,
        records: &mut Records,
        stopped: impl FnMut() -> Option<u32>,
    ) -> io::Result<u32> {
        match until_ended(doors, clock, records, stopped, |_| None)? {
            Ended::Stopped(signal) => Ok(signal),
            Ended::Restarting(restart) => panic!("no restart was due: {restart:?}"),
        }
    }

    /// `listed`.
    fn served_at<T>(listed: Vec<Origin>, visit: impl FnOnce(SocketAddr) -> T) -> T {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let address = listener.local_addr().unwrap();
        let stop = AtomicU32::new(0);
        let (listeners, mut place) = ([listener], Place::new());
        place.addresses = listed;
        thread::scope(|scope| {
            let serving = scope.spawn(|| {
                until_stopped(
                    place.doors(&listeners),
                    &mut Turns::default(),
                    &mut unread(START),
                    || Some(stop.load(Ordering::SeqCst)).filter(|signal| *signal != 0),
                )
            });
            let visited = visit(address);
            stop.store(15, Ordering::SeqCst);
            assert_eq!(serving.join().unwrap().unwrap(), 15);
            visited
        })
    }

    fn visitor(address: SocketAddr) -> TcpStream {
        let stream = TcpStream::connect(address).unwrap();
        give_up::limit_tcp_reads(&stream);
        stream
    }

    /// Everything the web monitor sends `stream` until it ends the
    /// connection. A connection it reset sent nothing more.
    fn answer(mut stream: &TcpStream) -> Vec<u8> {
        let mut answer = Vec::new();
        match stream.read_to_end(&mut answer) {
            Err(error) if error.kind() != io::ErrorKind::ConnectionReset => panic!("{error}"),
            _ => answer,
        }
    }

    /// Every file of the page is answered whole, with the head and the
    /// body that the page gives, and then the connection ends. Several
    /// visitors asking at once each get their own file.
    #[test]
    fn every_file_of_the_page_is_answered_whole() {
        use crate::page::{self, Accepts};
        served(|address| {
            let asked: Vec<_> = page::FILES
                .iter()
                .map(|file| {
                    let mut stream = visitor(address);
                    let request = format!("GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", file.path);
                    stream.write_all(request.as_bytes()).unwrap();
                    (file, stream)
                })
                .collect();
            for (file, stream) in asked.iter().rev() {
                let expected = file.answer(Accepts::default(), true);
                assert_eq!(expected.body, file.plain);
                let answer = answer(stream);
                assert_eq!(
                    answer,
                    [&expected.head[..], file.plain].concat(),
                    "{}",
                    file.path
                );
            }
        });
    }

    /// A stopped terminal holds up neither the visitors nor the stop, with
    /// a line being written, as many waiting as may and more said.
    #[test]
    fn a_stopped_terminal_holds_up_neither_the_visitors_nor_the_stop() {
        let (lines, hold) = stopped();
        let mut records = printing(START, lines);
        records.stopped(START, 15);
        hold.wait_for_a_write();
        for _ in 0..40 {
            records.stopped(START, 15);
        }
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let address = listener.local_addr().unwrap();
        let asking = thread::spawn(move || {
            let mut stream = visitor(address);
            stream.write_all(REQUEST).unwrap();
            answer(&stream)
        });
        let (listeners, mut place) = ([listener], Place::new());
        let doors = place.doors(&listeners);
        let stopped = until_stopped(doors, &mut Turns::default(), &mut records, || {
            asking.is_finished().then_some(15)
        });
        assert_eq!(stopped.unwrap(), 15);
        assert_eq!(asking.join().unwrap(), not_found());
        records.stopped(START, 15);
        drop(records);
        assert_eq!(hold.printed.text(), "");
        hold.let_go();
    }

    /// A visitor that asks for the page's largest file and reads none of
    /// it holds up nobody: others are answered meanwhile, and it gets the
    /// whole file once it reads.
    #[test]
    fn a_visitor_that_does_not_read_its_answer_holds_up_nobody() {
        use crate::page;
        let largest = page::FILES
            .iter()
            .max_by_key(|file| file.plain.len())
            .unwrap();
        served(|address| {
            let mut slow = visitor(address);
            let request = format!("GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", largest.path);
            slow.write_all(request.as_bytes()).unwrap();
            for _ in 0..3 {
                let mut stream = visitor(address);
                stream.write_all(REQUEST).unwrap();
                assert_eq!(answer(&stream), not_found());
                let mut stream = visitor(address);
                stream
                    .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
                    .unwrap();
                assert!(answer(&stream).starts_with(b"HTTP/1.1 200 OK\r\n"));
            }
            assert!(answer(&slow).ends_with(largest.plain));
        });
    }

    /// Over a real connection, each request gets the answer its checks
    /// give, however its bytes arrive, and then the connection ends: a
    /// refusal for the first check it fails, or the redirect to
    /// `localhost` on the port the web monitor listens on.
    #[test]
    fn every_request_gets_its_checked_answer() {
        served(|address| {
            let requests: [(&[u8], Vec<u8>); 9] = [
                (REQUEST, not_found()),
                (
                    b"GET /index.html HTTP/1.1\r\nHost: localhost\r\n\r\n",
                    not_found(),
                ),
                (b"DELETE / HTTP/1.1\r\nHost: localhost\r\n\r\n", not_found()),
                (
                    b"GET / HTTP/1.1\r\nHost: example.com\r\n\r\n",
                    sent(Refusal::ADDRESS.answer(true)),
                ),
                (
                    b"GET / HTTP/1.0\r\n\r\n",
                    sent(Refusal::ADDRESS.answer(true)),
                ),
                (
                    b"GET /socket?build=1 HTTP/1.1\r\nHost: localhost\r\n\r\n",
                    sent(Refusal::ORIGIN.answer(true)),
                ),
                (
                    b"GET / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\n\r\nbody",
                    sent(Refusal::BODY.answer(true)),
                ),
                (
                    b"GET /x HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
                    sent(answers::redirect(address.port(), true)),
                ),
                (
                    b"HEAD /x HTTP/1.1\r\nHost: [::1]:1\r\n\r\n",
                    sent(answers::redirect(address.port(), false)),
                ),
            ];
            for (request, expected) in &requests {
                let mut stream = visitor(address);
                stream.write_all(request).unwrap();
                assert_eq!(&answer(&stream), expected, "{}", request.escape_ascii());
                // A byte at a time.
                let mut stream = visitor(address);
                for byte in *request {
                    stream.write_all(&[*byte]).unwrap();
                }
                assert_eq!(&answer(&stream), expected, "{}", request.escape_ascii());
            }
        });
    }

    /// R4 and R5 over a real connection: the web monitor is served at the
    /// public addresses its settings list and at `localhost`, and at no
    /// other name.
    #[test]
    fn the_listed_public_addresses_are_served() {
        let listed = Origin::parse("https://web.example.com").unwrap();
        served_at(vec![listed], |address| {
            let asked = |host: &str| {
                let mut stream = visitor(address);
                let request = format!("GET /nothing HTTP/1.1\r\nHost: {host}\r\n\r\n");
                stream.write_all(request.as_bytes()).unwrap();
                answer(&stream)
            };
            for host in ["web.example.com", "localhost"] {
                assert_eq!(asked(host), not_found(), "{host}");
            }
            for host in ["web.example.com:8443", "unlisted.example.org"] {
                let refused = sent(Refusal::ADDRESS.answer(true));
                assert_eq!(asked(host), refused, "{host}");
            }
        });
    }

    /// The port is the listeners' own, and a web monitor with no listener
    /// does not serve.
    #[test]
    fn the_port_is_the_listeners_own() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let bound = listener.local_addr().unwrap().port();
        assert_eq!(port(&[listener]).unwrap(), bound);
        let none = port(&[]).unwrap_err();
        assert_eq!(none.to_string(), "the web monitor has no listener");
        let mut place = Place::new();
        let doors = place.doors(&[]);
        let stopped = until_stopped(doors, &mut Turns::default(), &mut unread(START), || {
            Some(15)
        });
        assert_eq!(stopped.unwrap_err().to_string(), none.to_string());
    }

    /// What follows a request on its connection is discarded, and gets no
    /// second answer.
    #[test]
    fn a_connection_gets_one_answer() {
        served(|address| {
            let mut stream = visitor(address);
            stream.write_all(REQUEST).unwrap();
            let mut first = vec![0; not_found().len()];
            stream.read_exact(&mut first).unwrap();
            assert_eq!(first, not_found());
            stream.write_all(REQUEST).unwrap();
            assert_eq!(answer(&stream), b"");
        });
    }

    /// What is not an HTTP request, and a visitor that leaves before its
    /// request is whole, get no answer. The web monitor goes on serving.
    #[test]
    fn what_is_no_request_gets_no_answer() {
        served(|address| {
            let mut stream = visitor(address);
            stream
                .write_all(b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc")
                .unwrap();
            assert_eq!(answer(&stream), b"");
            let mut left = visitor(address);
            left.write_all(b"GET / HTTP/1.1\r\n").unwrap();
            drop(left);
            let mut stream = visitor(address);
            stream.write_all(REQUEST).unwrap();
            assert_eq!(answer(&stream), not_found());
        });
    }

    /// A request's head of exactly 32 KiB is answered as any other, and
    /// one byte more is refused as too large, even when the visitor
    /// sends on.
    #[test]
    fn a_head_over_32_kib_is_refused_as_too_large() {
        let head_of = |bytes: usize| {
            let fixed = "GET /x HTTP/1.1\r\nHost: localhost\r\nX: \r\n\r\n".len();
            let filler = "a".repeat(bytes - fixed);
            format!("GET /x HTTP/1.1\r\nHost: localhost\r\nX: {filler}\r\n\r\n")
        };
        let too_large = sent(Refusal::HEADERS.answer(true));
        served(|address| {
            let mut stream = visitor(address);
            stream.write_all(head_of(HEAD_MOST).as_bytes()).unwrap();
            assert_eq!(answer(&stream), not_found());
            let mut stream = visitor(address);
            stream.write_all(head_of(HEAD_MOST + 1).as_bytes()).unwrap();
            assert_eq!(answer(&stream), too_large);
            let mut stream = visitor(address);
            stream.write_all(head_of(3 * HEAD_MOST).as_bytes()).unwrap();
            assert_eq!(answer(&stream), too_large);
        });
    }

    /// The 65th visitor takes the place of the oldest, which gets no
    /// answer. The others are still answered.
    #[test]
    fn the_65th_visitor_takes_the_place_of_the_oldest() {
        served(|address| {
            let mut visitors: Vec<_> = (0..=MOST).map(|_| visitor(address)).collect();
            assert_eq!(answer(&visitors[0]), b"");
            for visitor in &mut visitors[1..] {
                visitor.write_all(REQUEST).unwrap();
                assert_eq!(answer(visitor), not_found());
            }
        });
    }

    /// An answered visitor's connection stays until the visitor ends its
    /// side, and is dropped then, so it holds no place.
    #[test]
    fn a_visitor_that_left_holds_no_place() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let address = listener.local_addr().unwrap();
        let (listeners, mut place) = ([listener], Place::new());
        let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
        let turn = |hall: &mut Hall<'_>| {
            let ready = ready(hall).unwrap();
            turn(hall, &ready, START, &mut unread(START)).unwrap();
        };
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(REQUEST).unwrap();
        stream.set_nonblocking(true).unwrap();
        let mut answer = Vec::new();
        give_up::wait_for("the answer and its end", || {
            turn(&mut hall);
            let mut buffer = [0; 256];
            match stream.read(&mut buffer) {
                Ok(0) => Some(()),
                Ok(read) => {
                    answer.extend_from_slice(&buffer[..read]);
                    None
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("{error}"),
            }
        });
        assert_eq!(answer, not_found());
        assert_eq!(hall.visitors.len(), 1);
        drop(stream);
        give_up::wait_for("the connection to be dropped", || {
            turn(&mut hall);
            (hall.visitors.len() == 0).then_some(())
        });
    }

    /// One turn admits at most 64 of the connections that wait, so none
    /// of them displaces another in the turn that admitted it. The rest
    /// are admitted on later turns, and displace the oldest then.
    #[test]
    fn a_turn_admits_at_most_64_connections() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let address = listener.local_addr().unwrap();
        let (listeners, mut place) = ([listener], Place::new());
        let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
        let turn = |hall: &mut Hall<'_>| {
            let ready = ready(hall).unwrap();
            turn(hall, &ready, START, &mut unread(START)).unwrap();
        };
        let waiting: Vec<_> = (0..MOST + 6)
            .map(|_| {
                let stream = TcpStream::connect(address).unwrap();
                stream.set_nonblocking(true).unwrap();
                stream
            })
            .collect();
        let open = |mut stream: &TcpStream| match stream.read(&mut [0]) {
            Ok(_) => false,
            Err(error) => error.kind() == io::ErrorKind::WouldBlock,
        };
        turn(&mut hall);
        assert!(open(&waiting[0]), "the first was displaced in its own turn");
        give_up::wait_for("the last six to be admitted", || {
            turn(&mut hall);
            (!open(&waiting[5])).then_some(())
        });
        assert_eq!(hall.visitors.len(), MOST);
        assert!(open(&waiting[6]), "more were displaced than came");
    }

    /// A turn's admissions from one listener end at 64, with more waiting,
    /// and sooner when no more wait.
    #[test]
    fn a_turns_admissions_end_at_64() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let connected = || {
            let client = TcpStream::connect(address).unwrap();
            (client, listener.accept().unwrap().0)
        };
        let (_clients, mut waiting): (Vec<_>, Vec<_>) = (0..70).map(|_| connected()).unzip();
        let mut visitors = Visitors::of(Addresses::new(7280, &[]));
        let mut desk = crate::visitors::tests::desk();
        admit(|| waiting.pop(), START, &mut visitors, &mut desk);
        assert_eq!((waiting.len(), visitors.len()), (6, 64));
        let mut asked = 0;
        let none = || {
            asked += 1;
            None
        };
        admit(none, START, &mut visitors, &mut desk);
        assert_eq!((asked, visitors.len()), (1, 64));
        assert_eq!(desk.1, [], "nobody made room");
    }

    /// The stop is checked before anything else, and a stopped web monitor
    /// returns its signal. With nobody connected it waits for nobody.
    #[test]
    fn a_stop_is_checked_first() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let mut clock = Turns::default();
        let (listeners, mut place) = ([listener], Place::new());
        let doors = place.doors(&listeners);
        let stopped = until_stopped(doors, &mut clock, &mut unread(START), || Some(2));
        assert_eq!(stopped.unwrap(), 2);
        assert_eq!(
            (clock.ended, clock.read),
            (0, 1),
            "no turn, and the stop's own time"
        );
    }

    /// WLIFE-03 (PS9): a restart is asked for at the end of each turn, by
    /// that turn's time, and one that is due ends the loop: the terminal
    /// names the version, and the library's thread is told that the web
    /// monitor restarts. One that waits for valid settings (WLIFE-05) is
    /// said, and the turns go on. A stop that came first stops it instead,
    /// and asks for no restart.
    #[test]
    fn wlife_03_a_restart_that_is_due_ends_the_loop_after_its_turn() {
        let restart = || Restart {
            into: "1.2.3".parse().unwrap(),
            launcher: "c2".into(),
        };
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let mut clock = Turns::default();
        let printed = crate::terminal::tests::Printed::default();
        let mut records = printing(START, printed.lines(|_| 0));
        let (listeners, mut place) = ([listener], Place::new());
        let mut asked = Vec::new();
        let ended = until_ended(
            place.doors(&listeners),
            &mut clock,
            &mut records,
            || None,
            |now| {
                asked.push(now);
                match asked.len() {
                    1 => None,
                    2 => Some(Upgrading::Waits(Waits {
                        into: "1.2.3".to_owned(),
                        why: "wrong".to_owned(),
                    })),
                    _ => Some(Upgrading::Due(Due {
                        restart: restart(),
                        serves: Vec::new(),
                    })),
                }
            },
        );
        assert_eq!(ended.unwrap(), Ended::Restarting(restart()));
        assert_eq!(asked, [START; 3], "after each turn, by its time");
        assert_eq!((clock.read - 1, clock.ended), (3, 3), "and the close's own");
        assert!(place.board.lines().restarting());
        drop(records);
        let said = printed.text().replace('|', "");
        assert!(
            said.ends_with(" c2 web: restarting into climon2 1.2.3 for an upgrade\n"),
            "{said}"
        );
        assert_eq!(said.lines().count(), 2, "{said}");
        assert!(said.contains("not restarting into climon2 1.2.3 yet: wrong"));

        let stopped = until_ended(
            place.doors(&listeners),
            &mut Turns::default(),
            &mut unread(START),
            || Some(15),
            |_| panic!("a web monitor that is stopped restarts nothing"),
        );
        assert_eq!(stopped.unwrap(), Ended::Stopped(15));
    }

    /// A monitor that ended by itself ends the web monitor, which would
    /// otherwise go on telling its web views what is long over.
    #[test]
    fn a_monitor_that_ended_by_itself_is_a_failure() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let mut clock = Turns::default();
        let (listeners, mut place) = ([listener], Place::new());
        place.board.leave();
        let doors = place.doors(&listeners);
        let failed = until_stopped(doors, &mut clock, &mut unread(START), || None);
        let failed = failed.unwrap_err().to_string();
        assert_eq!(failed, "the monitor ended by itself");
        assert_eq!(clock.read, 0);
    }

    /// Each turn reads the clock once, after its wait, and tells it when the
    /// turn ends. A turn's end that fails stops the loop with that failure.
    #[test]
    fn each_turn_reads_the_clock_once_and_ends_it() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let mut clock = Turns::default();
        let checks = std::cell::Cell::new(0);
        let (listeners, mut place) = ([listener], Place::new());
        let doors = place.doors(&listeners);
        let stopped = until_stopped(doors, &mut clock, &mut unread(START), || {
            checks.set(checks.get() + 1);
            (checks.get() > 3).then_some(15)
        });
        assert_eq!(stopped.unwrap(), 15);
        assert_eq!(
            (clock.read - 1, clock.ended),
            (3, 3),
            "and the stop reads its own"
        );

        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let mut failing = Turns {
            failing: true,
            ..Turns::default()
        };
        let (listeners, mut place) = ([listener], Place::new());
        let doors = place.doors(&listeners);
        let failed = until_stopped(doors, &mut failing, &mut unread(START), || None);
        assert_eq!(failed.unwrap_err().to_string(), "turn not ended");
        assert_eq!((failing.read, failing.ended), (1, 1));
    }

    /// A clock that reads what the test last set.
    struct Set<'a>(&'a std::cell::Cell<Now>);

    impl Clock for Set<'_> {
        fn now(&mut self) -> Now {
            self.0.get()
        }
    }

    /// A turn judges time as it is once its wait is over. A code whose two
    /// minutes ran out while the web monitor waited is refused by the very
    /// turn that reads the request, and its pairing has ended.
    #[test]
    fn a_turn_judges_time_as_it_is_after_its_wait() {
        use crate::{
            key::tests::{BASE_POINT, text as key_text},
            pairing::{CODE_LASTS, Starter},
        };
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let address = listener.local_addr().unwrap();
        let (listeners, mut place) = ([listener], Place::new());
        let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
        let time = std::cell::Cell::new(START);
        let mut clock = Set(&time);
        let mut records = unread(START);
        let here = format!("localhost:{}", address.port());
        let started = hall
            .site
            .start(Starter::Command(1), None, &format!("http://{here}"), START);
        let (code, _) = started.unwrap().expect("this address");
        let body = serde_json::json!({
            "code": code.text(), "key": key_text(BASE_POINT), "name": "Phone",
        })
        .to_string();
        let request = format!(
            "POST /pair?build={} HTTP/1.1\r\nHost: {here}\r\nOrigin: http://{here}\r\n\
             Content-Length: {}\r\n\r\n{body}",
            page::BUILD,
            body.len()
        );
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        stream.set_nonblocking(true).unwrap();
        // The connection is admitted a second before the code's two
        // minutes are over, and its request is not read yet.
        time.set(Now {
            monotonic: START.monotonic + CODE_LASTS - Duration::from_secs(1),
            ..START
        });
        give_up::wait_for("the visitor to be admitted", || {
            timed(&mut hall, &mut clock, &mut records).unwrap();
            (hall.visitors.len() == 1).then_some(())
        });
        // The next turn finds the request, and the clock passes the code's
        // two minutes while that turn waits.
        let late = Now {
            monotonic: START.monotonic + CODE_LASTS,
            ..START
        };
        let wait = |hall: &Hall<'_>| {
            let found = give_up::wait_for("the request to arrive", || {
                let ready = ready(hall).unwrap();
                ready.contains(&true).then_some(ready)
            });
            time.set(late);
            Ok(found)
        };
        timed_after(wait, &mut hall, &mut clock, &mut records).unwrap();
        let mut answer = Vec::new();
        give_up::wait_for("the answer and its end", || {
            timed(&mut hall, &mut clock, &mut records).unwrap();
            let mut buffer = [0; 2048];
            match stream.read(&mut buffer) {
                Ok(0) => Some(()),
                Ok(read) => {
                    answer.extend_from_slice(&buffer[..read]);
                    None
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("{error}"),
            }
        });
        let answer = String::from_utf8(answer).unwrap();
        assert!(answer.ends_with("{\"result\":\"refused\"}"), "{answer}");
    }

    /// One turn of the loop, as it runs: its own wait, then what is due.
    pub(super) fn turn_of(hall: &mut Hall<'_>) {
        timed(hall, &mut Turns::default(), &mut unread(START)).unwrap();
        // In place of the library's thread.
        hall.board.lines().grants(|_| crate::showing::Room::Held);
    }

    /// Everything that has arrived on `stream`, which does not wait.
    pub(super) fn taken(mut stream: &TcpStream) -> Vec<u8> {
        let (mut taken, mut buffer) = (Vec::new(), [0; 4096]);
        while let Ok(read @ 1..) = stream.read(&mut buffer) {
            taken.extend_from_slice(&buffer[..read]);
        }
        taken
    }

    /// Runs turns until `enough` of what the web monitor sent `stream`
    /// has arrived, and gives all of it.
    pub(super) fn sent_to(hall: &mut Hall<'_>, stream: &TcpStream, enough: usize) -> Vec<u8> {
        let mut sent = Vec::new();
        give_up::wait_for("what the web monitor sends", || {
            turn_of(hall);
            sent.extend(taken(stream));
            (sent.len() >= enough).then_some(())
        });
        sent
    }

    /// Runs `test` with a hall that one browser is paired with, that
    /// browser's connection, which has opened the socket and has its
    /// challenge, and the `sign_in` that answers it.
    pub(super) fn challenged(test: impl FnOnce(&mut Hall<'_>, &TcpStream, String)) {
        use crate::{
            browsers,
            signin::tests::{answer, paired_at},
        };
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let port = listener.local_addr().unwrap().port();
        let here = format!("http://localhost:{port}");
        let (listeners, mut place) = ([listener], Place::new());
        let mine = paired_at(&here, "Mine").browser;
        browsers::add(place.folder.path(), &mine, Duration::from_secs(5)).unwrap();
        let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
        let (stream, nonce) = challenged_at(&mut hall, &here);
        test(&mut hall, &stream, answer(&nonce, &here));
    }

    /// A browser that came to `hall` at `address` and has read its
    /// challenge: its end of the connection, which does not wait, and the
    /// challenge's nonce.
    pub(super) fn challenged_at(hall: &mut Hall<'_>, address: &str) -> (TcpStream, Vec<u8>) {
        use crate::socket::tests::upgrade;
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        let server = hall.listeners[0].local_addr().unwrap();
        let mut stream = TcpStream::connect(server).unwrap();
        let (_, host) = address.split_once("://").unwrap();
        let request = upgrade(host, page::BUILD).replace(&format!("http://{host}"), address);
        stream.write_all(request.as_bytes()).unwrap();
        stream.set_nonblocking(true).unwrap();
        // The answer that upgrades, then the challenge: one text frame.
        let mut sent = Vec::new();
        let challenge = give_up::wait_for("the challenge", || {
            turn_of(hall);
            sent.extend(taken(&stream));
            let head = sent.windows(4).position(|end| end == b"\r\n\r\n")? + 4;
            let frame = sent.get(head + 2..)?;
            let text = frame.get(..usize::from(sent[head + 1]))?;
            Some(serde_json::from_slice::<serde_json::Value>(text).unwrap())
        });
        let nonce = challenge["nonce"].as_str().expect("a nonce");
        (stream, URL_SAFE_NO_PAD.decode(nonce).unwrap())
    }

    /// WREV-01 (P16, C5): a command that asks for the file of paired
    /// browsers to be read again is answered `reread_done` once the web
    /// views of every pairing that the file of this web monitor's own
    /// folder no longer holds are closed with 4003. A web view whose
    /// pairing is there is told nothing of it.
    #[test]
    fn wrev_01_a_reread_closes_the_web_views_of_a_gone_pairing_and_then_answers() {
        use crate::{
            browsers,
            signin::tests::{HERE, paired_at},
            socket::{Socket, tests::connected},
            visitors::Signed,
        };
        use climon2_platform::runtime::SocketStream;
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let (listeners, mut place) = ([listener], Place::new());
        let folder = place.folder.path().to_owned();
        let (kept, gone) = (paired_at(HERE, "Kept"), paired_at("http://gone", "Gone"));
        for paired in [&kept, &gone] {
            browsers::add(&folder, &paired.browser, START.wall).unwrap();
        }
        let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
        // The pairing goes from the file, as a command's does.
        std::fs::remove_file(folder.join("browsers.json")).unwrap();
        browsers::add(&folder, &kept.browser, START.wall).unwrap();
        turn_of(&mut hall);
        assert_eq!(hall.board.lines().announced(), [""; 0], "nobody asked yet");
        let mut browsers = Vec::new();
        for browser in [kept, gone] {
            let (end, stream) = connected();
            let socket = Socket::after(Vec::new());
            let since = START.monotonic;
            let signed = Signed {
                stream,
                socket,
                browser,
                since,
                challenge: 0,
            };
            hall.views.admit(vec![signed], START, hall.notifications);
            browsers.push(end);
        }
        let mut command = SocketStream::connect(folder.join("web.sock")).unwrap();
        let hello = format!("{{\"type\":\"hello\",\"build\":\"{}\"}}", page::BUILD);
        writeln!(command, "{hello}\n{{\"type\":\"reread\"}}").unwrap();
        command.set_nonblocking(true).unwrap();
        let mut answered = Vec::new();
        give_up::wait_for("the command's answer", || {
            turn_of(&mut hall);
            let mut buffer = [u8::default(); 512];
            while let Ok(read @ 1..) = command.read(&mut buffer) {
                answered.extend_from_slice(&buffer[..read]);
            }
            answered
                .ends_with(b"{\"type\":\"reread_done\"}\n")
                .then_some(())
        });
        let mut closed = closing(close::NOT_PAIRED);
        (&browsers[1]).read_exact(&mut closed).unwrap();
        assert_eq!(closed, closing(4003));
        browsers[0].set_nonblocking(true).unwrap();
        assert_eq!(taken(&browsers[0]), b"", "its pairing is there");
        assert_eq!(hall.views.len(), 2);
        // WTOAST-03 (D18): it is announced as revoked on the serving
        // machine, once.
        let id = paired_at(HERE, "Kept").id();
        let revoked = format!("Revoked \"Gone\" ({id}) at http://gone, on this machine");
        assert_eq!(hall.board.lines().announced(), [revoked]);
        turn_of(&mut hall);
        assert_eq!(hall.board.lines().announced(), [""; 0]);
    }

    /// The pongs that answer pings of one byte each, `0..count`.
    fn pongs(count: u8) -> Vec<u8> {
        (0..count).flat_map(|ping| [0x8a, 1, ping]).collect()
    }

    fn pings(count: u8) -> Vec<Message> {
        let ping = |ping| Message::Ping(vec![ping].into());
        (0..count).map(ping).collect()
    }

    /// What a browser sends straight after its `sign_in`, in the same
    /// write, is read without waiting for it to send more: the web
    /// monitor's socket read both at once, and the connection that just
    /// signed in gets its turn for the second.
    #[test]
    fn what_follows_a_sign_in_at_once_is_read() {
        challenged(|hall, mut stream, sign_in| {
            let asked = Message::Ping(b"there?".to_vec().into());
            let both = framed(vec![Message::text(sign_in), asked]);
            stream.write_all(&both).unwrap();
            assert_eq!(sent_to(hall, stream, 8), b"\x8a\x06there?");
            assert_eq!((hall.visitors.len(), hall.views.len()), (0, 1));
        });
    }

    /// A web view that sends more small messages at once than one turn
    /// reads has the rest read in the turns that follow, with no wait for
    /// it to send more.
    #[test]
    fn more_messages_than_a_turn_reads_are_read_in_the_next_turns() {
        challenged(|hall, mut stream, sign_in| {
            stream
                .write_all(&framed(vec![Message::text(sign_in)]))
                .unwrap();
            give_up::wait_for("the browser to sign in", || {
                turn_of(hall);
                (hall.views.len() == 1).then_some(())
            });
            stream.write_all(&framed(pings(40))).unwrap();
            assert_eq!(sent_to(hall, stream, 120), pongs(40));
        });
    }

    /// WMSG-01: a page may send its `hello` in one write with its
    /// `sign_in`, and is told the newest state with no wait for it to
    /// send more.
    #[test]
    fn wmsg_01_a_hello_sent_with_the_sign_in_is_answered_with_the_state() {
        use crate::{board::tests::row, hello::tests::HELLO};
        challenged(|hall, mut stream, sign_in| {
            hall.board
                .put(crate::board::Shown::new(None, None, 3, vec![row("a", "A")]));
            let both = framed(vec![Message::text(sign_in), Message::text(HELLO)]);
            stream.write_all(&both).unwrap();
            let mut sent = String::new();
            give_up::wait_for("the last of the state messages", || {
                turn_of(hall);
                sent += &String::from_utf8_lossy(&taken(stream));
                sent.contains("phone_zoom").then_some(())
            });
            let at = [
                "setup",
                "monitor",
                "sessions",
                "selection",
                "bindings",
                "availability",
                "preferences",
            ]
            .map(|kind| sent.find(&format!("\"type\":\"{kind}\"")).expect(kind));
            assert!(at.is_sorted(), "{sent}");
            assert!(sent.contains("\"attention\":3") && sent.contains("\"name\":\"A\""));
        });
    }

    /// A browser that sends a turn's worth of pings and then its
    /// `sign_in`, all at once, signs in: its answer is read in the next
    /// turn, with no wait for it to send more.
    #[test]
    fn an_answer_behind_a_turns_worth_of_pings_signs_in() {
        challenged(|hall, mut stream, sign_in| {
            let mut all = pings(16);
            all.push(Message::text(sign_in));
            stream.write_all(&framed(all)).unwrap();
            give_up::wait_for("the browser to sign in", || {
                turn_of(hall);
                (hall.views.len() == 1).then_some(())
            });
            assert_eq!(sent_to(hall, stream, 48), pongs(16));
        });
    }

    /// A connection is waited on for a tick while its socket holds
    /// nothing. A socket that just gave a message may hold another, so
    /// the next turn does not wait and reads it; when it finds nothing,
    /// the connection is waited on again. A visitor whose socket is
    /// closing is read no more, and is waited on whatever it sent.
    #[test]
    fn a_socket_that_holds_nothing_is_waited_on() {
        assert_eq!(patience(&[]), TICK);
        assert_eq!(patience(&[false, false]), TICK);
        assert_eq!(patience(&[false, true]), Duration::ZERO);
        challenged(|hall, mut stream, sign_in| {
            // The listener, then the visitor, which has its challenge
            // and has sent nothing.
            assert_eq!(held(hall), [false, false]);
            assert!(!ready(hall).unwrap().contains(&true));
            let answer = framed(vec![Message::text(sign_in)]);
            stream.write_all(&answer).unwrap();
            give_up::wait_for("the browser to sign in", || {
                turn_of(hall);
                (hall.views.len() == 1).then_some(())
            });
            assert_eq!(held(hall), [false, true]);
            assert_eq!(ready(hall).unwrap()[..2], [false, true]);
            turn_of(hall);
            assert_eq!(held(hall), [false, false]);
            assert!(!ready(hall).unwrap().contains(&true));
        });
        challenged(|hall, mut stream, _| {
            let answer = framed(vec![Message::text("{}"), Message::text("{}")]);
            stream.write_all(&answer).unwrap();
            assert_eq!(sent_to(hall, stream, 4), closing(close::NOT_PAIRED));
            assert_eq!(hall.visitors.len(), 1);
            assert_eq!(held(hall), [false, false]);
        });
    }

    /// WCMD-07 (W12): nothing that comes in at the web monitor's
    /// listeners reaches the command socket. A message of the web-control
    /// protocol from a web view that signed in closes its socket as a
    /// message that is not allowed, and the lines of a command sent to a
    /// listener are no request and get no answer. The command socket
    /// holds no connection throughout, and is asked nothing.
    #[test]
    fn wcmd_07_nothing_a_browser_sends_reaches_the_command_socket() {
        let commands = [
            format!("{{\"type\":\"hello\",\"build\":\"{}\"}}", page::BUILD),
            "{\"type\":\"reread\"}".to_owned(),
            "{\"type\":\"list\"}".to_owned(),
            "{\"type\":\"status\"}".to_owned(),
            "{\"type\":\"pair\",\"address\":\"http://localhost:7280\"}".to_owned(),
            "{\"type\":\"approve\",\"name\":\"Mine\"}".to_owned(),
            "{\"type\":\"cancel\"}".to_owned(),
        ];
        for command in &commands {
            challenged(|hall, mut stream, sign_in| {
                let both = framed(vec![Message::text(sign_in), Message::text(command.clone())]);
                stream.write_all(&both).unwrap();
                let closed = sent_to(hall, stream, 4);
                assert_eq!(closed, closing(close::VIOLATION), "{command}");
                assert_eq!(hall.control.len(), 0, "{command}");
                assert!(!hall.control.asks(Asked::List), "{command}");

                // The same as lines, to the listener itself.
                let mut visitor = TcpStream::connect(stream.peer_addr().unwrap()).unwrap();
                let lines = format!("{}\n{command}\n", commands[0]);
                visitor.write_all(lines.as_bytes()).unwrap();
                visitor.set_nonblocking(true).unwrap();
                let mut answer = Vec::new();
                give_up::wait_for("the connection to end", || {
                    turn_of(hall);
                    let mut buffer = [u8::default(); 512];
                    match visitor.read(&mut buffer) {
                        Ok(0) => Some(()),
                        Ok(read) => {
                            answer.extend_from_slice(&buffer[..read]);
                            None
                        }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
                        Err(_) => Some(()),
                    }
                });
                assert_eq!(answer.escape_ascii().to_string(), "", "{command}");
                assert_eq!(hall.control.len(), 0, "{command}");
                assert!(!hall.control.asks(Asked::List), "{command}");
                assert!(hall.site.events().is_empty(), "{command}");
            });
        }
    }

    /// A command that has sent nothing has nothing to act on, as a
    /// listener that nobody came to: both are waited on.
    #[test]
    fn a_command_that_sent_nothing_is_waited_on() {
        use climon2_platform::runtime::SocketStream;
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let (listeners, mut place) = ([listener], Place::new());
        let socket = place.folder.path().join("web.sock");
        let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
        let _command = SocketStream::connect(socket).unwrap();
        give_up::wait_for("the command to be admitted", || {
            turn_of(&mut hall);
            (hall.control.len() == 1).then_some(())
        });
        assert_eq!(ready(&hall).unwrap(), [false, false]);
    }

    /// C11, M40: a command that asks how the web monitor stands is told
    /// where it runs, how many web views there are and how many browsers
    /// are paired. A pairing that ended does not count, and with a file
    /// that cannot be read their number is not known.
    #[test]
    fn a_command_is_told_how_the_web_monitor_stands() {
        use crate::{key::tests::BASE_POINT, pairing::tests::browser};
        use climon2_platform::runtime::SocketStream;
        use std::io::{BufRead, BufReader};
        struct At(Now);
        impl Clock for At {
            fn now(&mut self) -> Now {
                self.0
            }
        }
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let (listeners, mut place) = ([listener], Place::new());
        let folder = place.folder().to_owned();
        let facts = place.facts.clone();
        let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
        let mut told = |now: Now| {
            let mut command = SocketStream::connect(folder.join("web.sock")).unwrap();
            let build = page::BUILD;
            let hello = format!("{{\"type\":\"hello\",\"build\":\"{build}\"}}");
            write!(command, "{hello}\n{{\"type\":\"status\"}}\n").unwrap();
            give_up::wait_for("the command to be done", || {
                timed(&mut hall, &mut At(now), &mut unread(START)).unwrap();
                (hall.control.len() == 0).then_some(())
            });
            let lines = BufReader::new(command).lines();
            lines.map(Result::unwrap).last().unwrap()
        };
        let none = || Subscribers::none("not in this test").working();
        assert_eq!(told(START), facts.message(0, Some(0), none()));
        browsers::add(&folder, &browser(BASE_POINT, "Phone"), START.wall).unwrap();
        assert_eq!(told(START), facts.message(0, Some(1), none()));
        let later = Now {
            wall: Duration::from_secs(30 * 24 * 60 * 60),
            ..START
        };
        assert_eq!(told(later), facts.message(0, Some(0), none()));
        crate::key_files::owner_only_file_anew(folder.join("browsers.json"), "{");
        assert_eq!(told(START), facts.message(0, None, none()));
    }

    pub(super) const START: Now = Now {
        monotonic: Duration::ZERO,
        wall: Duration::ZERO,
    };

    /// A clock that stands still at the start and counts what it is told.
    #[derive(Default)]
    pub(super) struct Turns {
        read: u32,
        ended: u32,
        failing: bool,
    }

    impl Clock for Turns {
        fn now(&mut self) -> Now {
            self.read += 1;
            START
        }

        fn turn_ended(&mut self) -> io::Result<()> {
            self.ended += 1;
            assert!(self.ended < 1000, "the loop does not end");
            match self.failing {
                true => Err(io::Error::other("turn not ended")),
                false => Ok(()),
            }
        }
    }

    /// What a turn of the loop counts of its visitors, and when the summary
    /// leaves (spec #1300, WLIM-04 and WLOG-03; resolution #1134, items 30 and
    /// 39). Each expectation is written from those rows.
    mod counted {
        use super::{super::*, Place};
        use crate::records::tests::printing;
        use crate::{refused::Reason, terminal::tests::Printed, visitors::WITHIN};
        use climon2_platform::loopback::Loopback;
        use climon2_test_term::give_up;
        use std::io::{Read, Write};

        /// `millis` after a start at zero.
        fn at(millis: u64) -> Now {
            Now {
                monotonic: Duration::from_millis(millis),
                wall: Duration::from_millis(millis),
            }
        }

        /// One turn of `hall` at `now`, with its own wait.
        fn turn_at(hall: &mut Hall<'_>, now: Now, records: &mut Records) {
            let ready = ready(hall).unwrap();
            turn(hall, &ready, now, records).unwrap();
        }

        /// Whether the web monitor ended `stream`, which holds nothing unread.
        fn ended(mut stream: &TcpStream) -> bool {
            stream.read(&mut [0]).is_ok_and(|read| read == 0)
        }

        /// K13, K16: what there is to say of notifications is printed by
        /// the turn that finds it, once.
        #[test]
        fn wpush_03_a_turn_prints_what_there_is_to_say_of_notifications_once() {
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            let web = place.folder.path().join("web");
            place.notifications = crate::push::tests::offered(&web).0;
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            let printed = Printed::default();
            let mut records = printing(at(0), printed.lines(|_| 0));
            turn_at(&mut hall, at(0), &mut records);
            turn_at(&mut hall, at(1), &mut records);
            drop(records);
            let line = "1970-01-01 00:00:00 c2 web: notifications: browsers that have them on: 0. \
                        They go only to the push services of Apple, Google, Microsoft and \
                        Mozilla and to the hosts that web.notifications.extra_push_hosts lists: \
                        push.example.net.\n";
            assert_eq!(printed.text().replace('|', ""), line);
        }

        /// A turn counts what its visitors are refused: a request that fails a
        /// check, a visitor that made room for a newer one, and one that reached
        /// its 10 seconds unfinished, which is closed then and not a millisecond
        /// before. A visitor that was answered and left is counted once, for its
        /// refusal. The numbers leave as one line when the minute is over, and
        /// none are left.
        #[test]
        fn a_turn_counts_its_visitors_and_the_minute_tells_them_once() {
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let address = listener.local_addr().unwrap();
            let (listeners, mut place) = ([listener], Place::new());
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            let printed = Printed::default();
            let mut records = printing(at(0), printed.lines(|_| 0));
            let connect = || {
                let stream = TcpStream::connect(address).unwrap();
                stream.set_nonblocking(true).unwrap();
                stream
            };

            // One request for what is not on the closed list, answered and gone.
            let mut asking = connect();
            asking
                .write_all(b"GET /nothing HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .unwrap();
            give_up::wait_for("the refusal and its end", || {
                turn_at(&mut hall, at(0), &mut records);
                let mut answer = [0; 1024];
                matches!(asking.read(&mut answer), Ok(0)).then_some(())
            });
            drop(asking);
            give_up::wait_for("the visitor to be let go", || {
                turn_at(&mut hall, at(0), &mut records);
                (hall.visitors.len() == 0).then_some(())
            });
            assert_eq!(hall.site.refused().of(Reason::Path), 1);
            assert_eq!(hall.site.refused().total(), 1);

            // 64 that never finish, and one more: the oldest makes room.
            let silent: Vec<_> = (0..MOST).map(|_| connect()).collect();
            give_up::wait_for("all 64 to be admitted", || {
                turn_at(&mut hall, at(0), &mut records);
                (hall.visitors.len() == MOST).then_some(())
            });
            assert_eq!(hall.site.refused().total(), 1, "none made room yet");
            let newest = connect();
            give_up::wait_for("the oldest to make room", || {
                turn_at(&mut hall, at(1), &mut records);
                ended(&silent[0]).then_some(())
            });
            assert_eq!(hall.visitors.len(), MOST);
            assert_eq!(hall.site.refused().of(Reason::Displaced), 1);

            // A millisecond before their 10 seconds all are still held.
            let last = u64::try_from(WITHIN.as_millis()).unwrap() - 1;
            turn_at(&mut hall, at(last), &mut records);
            assert_eq!(hall.visitors.len(), MOST);
            assert_eq!(hall.site.refused().of(Reason::Deadline), 0);
            // At 10 seconds the 63 accepted at zero are closed, and the newest,
            // accepted a millisecond later, is not.
            turn_at(&mut hall, at(last + 1), &mut records);
            assert_eq!(hall.visitors.len(), 1);
            assert_eq!(hall.site.refused().of(Reason::Deadline), 63);
            assert!(silent[1..].iter().all(ended));
            assert!(!ended(&newest));
            turn_at(&mut hall, at(last + 2), &mut records);
            assert_eq!(hall.visitors.len(), 0);
            assert_eq!(hall.site.refused().of(Reason::Deadline), 64);
            assert!(ended(&newest));

            // Nothing is told before the minute is over, and all of it then.
            turn_at(&mut hall, at(59_999), &mut records);
            assert_eq!(hall.site.refused().total(), 66);
            turn_at(&mut hall, at(60_000), &mut records);
            assert_eq!(hall.site.refused().total(), 0);
            turn_at(&mut hall, at(120_000), &mut records);
            drop(records);
            assert_eq!(
                printed.text().replace('|', ""),
                "1970-01-01 00:01:00 c2 web: visitors refused: 66 (1 not found, \
                 1 displaced by newer connections, 64 unfinished after 10 seconds)\n"
            );
        }
    }

    /// What a turn of the loop does for the life of a pairing (spec #1300,
    /// WREV-03 and WREV-04; resolutions #236, item 13, and #1132, item 16).
    /// Each expectation is written from those rows.
    mod lasting {
        use super::{super::*, Place};
        use crate::{
            browsers::{self, Life, Paired},
            records::tests::{printing, unread},
            signin::tests::{HERE, paired_at},
            socket::{Socket, tests::connected},
            terminal::tests::Printed,
            visitors::Signed,
        };
        use climon2_platform::loopback::Loopback;

        /// When these tests' browsers were paired, and their web monitor started.
        const THEN: Duration = Duration::from_secs(1_797_498_720);
        const SECOND: Duration = Duration::from_secs(1);

        /// `after` the start, on both clocks.
        fn at(after: Duration) -> Now {
            Now {
                monotonic: after,
                wall: THEN + after,
            }
        }

        /// One turn of `hall` at `now`, in which no connection has sent anything.
        fn turn_at(hall: &mut Hall<'_>, now: Now) {
            recorded_turn_at(hall, now, &mut unread(at(Duration::ZERO)));
        }

        /// As [`turn_at`], with what the turn records going to `records`.
        fn recorded_turn_at(hall: &mut Hall<'_>, now: Now, records: &mut Records) {
            let nothing = vec![false; hall.listeners.len() + hall.views.len()];
            turn(hall, &nothing, now, records).unwrap();
            hall.board.lines().grants(|_| crate::showing::Room::Held);
        }

        /// A web view of `paired` that signed in at `now`: the browser's end.
        fn signed_in(hall: &mut Hall<'_>, paired: &Paired, now: Now) -> TcpStream {
            let (end, stream) = connected();
            let signed = Signed {
                stream,
                socket: Socket::after(Vec::new()),
                browser: paired.clone(),
                since: now.monotonic,
                challenge: 0,
            };
            hall.views.admit(vec![signed], now, hall.notifications);
            end
        }

        /// How long after the start the file of `folder` says that each of its
        /// pairings was last used.
        fn last(folder: &Path) -> Vec<Duration> {
            let paired = browsers::read(folder).unwrap();
            let since = |paired: &Paired| paired.last_used() - THEN.as_secs();
            paired.iter().map(since).map(Duration::from_secs).collect()
        }

        /// WREV-04 (D16): a turn saves the last use of a browser whose web view
        /// it finds connected, and of one whose last web view it finds gone: the
        /// time of the turn before, which still found it. A web view that never
        /// said `hello` is a use as any other.
        #[test]
        fn wrev_04_a_turn_saves_the_last_use_of_a_browser_that_connects_and_that_leaves() {
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            let folder = place.folder().to_owned();
            let (phone, laptop) = (
                paired_at(HERE, "Phone"),
                paired_at("http://there", "Laptop"),
            );
            for paired in [&phone, &laptop] {
                browsers::add(&folder, &paired.browser, THEN).unwrap();
            }
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            turn_at(&mut hall, at(SECOND));
            assert_eq!(last(&folder), [Duration::ZERO; 2]);
            let _end = signed_in(&mut hall, &phone, at(SECOND * 2));
            turn_at(&mut hall, at(SECOND * 2));
            assert_eq!(last(&folder), [SECOND * 2, Duration::ZERO]);
            turn_at(&mut hall, at(SECOND * 7));
            assert_eq!(last(&folder), [SECOND * 2, Duration::ZERO]);
            // It did not say hello within its 10 seconds: the turn lets it go.
            turn_at(&mut hall, at(SECOND * 12));
            assert_eq!(hall.views.len(), 0);
            assert_eq!(last(&folder), [SECOND * 7, Duration::ZERO]);
        }

        /// WREV-03 (P13, D14), evidence for THR-02: a turn ends the pairing that
        /// was not used for the days the settings give, at the bound and not a
        /// second before, and says so with one line. The pairing of a browser
        /// that has a web view stays.
        #[test]
        fn wrev_03_a_turn_ends_the_pairing_that_was_not_used_for_its_days() {
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            place.life = Life::days(2);
            let folder = place.folder().to_owned();
            let (phone, laptop) = (
                paired_at(HERE, "Phone"),
                paired_at("http://there", "Laptop"),
            );
            for paired in [&phone, &laptop] {
                browsers::add(&folder, &paired.browser, THEN).unwrap();
            }
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            let printed = Printed::default();
            let mut records = printing(at(Duration::ZERO), printed.lines(|_| 0));
            let bound = SECOND * 2 * 86_400;
            recorded_turn_at(&mut hall, at(bound - SECOND * 5), &mut records);
            let _end = signed_in(&mut hall, &laptop, at(bound - SECOND));
            recorded_turn_at(&mut hall, at(bound - SECOND), &mut records);
            assert_eq!(browsers::read(&folder).unwrap().len(), 2);
            assert_eq!(hall.board.lines().announced(), [""; 0]);
            recorded_turn_at(&mut hall, at(bound), &mut records);
            let kept = browsers::read(&folder).unwrap();
            assert_eq!(kept.len(), 1);
            assert!(kept[0].is(&laptop));
            // WTOAST-03 (D18): the web views are to announce it, in the
            // words of the line.
            let announced = format!(
                "Pairing expired: \"Phone\" ({}) at {HERE} was not used",
                phone.id()
            );
            assert_eq!(hall.board.lines().announced(), [announced]);
            recorded_turn_at(&mut hall, at(bound + SECOND), &mut records);
            assert_eq!(browsers::read(&folder).unwrap().len(), 1);
            // The laptop's web view never said hello, and is let go by the next
            // turn, days later: its last use is the turn before, so it ends too.
            recorded_turn_at(&mut hall, at(bound * 3), &mut records);
            assert_eq!(browsers::read(&folder).unwrap(), []);
            // Each is said once, at the time of the turn that ended it. The
            // lines are whole once the records are let go.
            drop(records);
            let id = phone.id();
            let said = format!(
                "2026-12-19 09:12:00 c2 web: pairing expired: \"Phone\" ({id}) at {HERE} was not used\n\
                 2026-12-23 09:12:00 c2 web: \"Laptop\" ({id}) left\n\
                 2026-12-23 09:12:00 c2 web: pairing expired: \"Laptop\" ({id}) at http://there was not \
                 used\n"
            );
            assert_eq!(printed.text().replace('|', ""), said);
        }

        /// WTOAST-03: when as many announcements wait for the web views as
        /// may, a change is still one line, and that it was not announced
        /// is one warning in the log. A change that was left for them is
        /// no warning.
        #[test]
        fn wtoast_03_a_change_that_cannot_wait_for_the_web_views_is_printed_and_recorded() {
            use crate::log::tests::{Held, logged};
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            place.life = Life::days(2);
            let folder = place.folder().to_owned();
            let pairings = [
                paired_at(HERE, "Phone"),
                paired_at("http://there", "Laptop"),
                paired_at("http://elsewhere", "Tablet"),
            ];
            for paired in &pairings {
                browsers::add(&folder, &paired.browser, THEN).unwrap();
            }
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            for waiting in 0..62 {
                assert!(hall.board.lines().announces(format!("Waiting {waiting}")));
            }
            let printed = Printed::default();
            let held = Held::with_room(usize::MAX);
            logged(&held, |_| {
                let mut records = printing(at(Duration::ZERO), printed.lines(|_| 0));
                recorded_turn_at(&mut hall, at(SECOND * 2 * 86_400), &mut records);
            });
            let announced = hall.board.lines().announced();
            assert_eq!(announced.len(), 64);
            assert!(announced[62].starts_with("Pairing expired: \"Phone\""));
            assert!(announced[63].starts_with("Pairing expired: \"Laptop\""));
            assert_eq!(printed.text().matches("pairing expired: ").count(), 3);
            let log = held.text();
            let lost = "a change to who can get in was not announced in the web views";
            assert_eq!(log.matches(lost).count(), 1, "{log}");
            assert_eq!(log.matches("pairing expired").count(), 3, "{log}");
        }

        /// WLOG-02, WLOG-05 (D3, D14): what a web view did with a session
        /// is recorded in the turn that follows it, once, and not printed.
        #[test]
        fn wlog_02_a_turn_records_what_a_web_view_did_with_a_session_once() {
            use crate::{
                linking::tests::who,
                log::tests::{Held, logged},
                showing::{Activity, What},
            };
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            hall.board.lines().acted(Activity {
                by: who(),
                session: Some("0b7c".to_owned()),
                what: What::Gained,
            });
            let printed = Printed::default();
            let held = Held::with_room(usize::MAX);
            logged(&held, |_| {
                let mut records = printing(at(Duration::ZERO), printed.lines(|_| 0));
                recorded_turn_at(&mut hall, at(SECOND), &mut records);
                recorded_turn_at(&mut hall, at(SECOND * 2), &mut records);
            });
            let log = held.text();
            let gained = "control gained browser=\"Phone\" id=5f2c91ab session=\"0b7c\"";
            assert_eq!(log.matches(gained).count(), 1, "{log}");
            assert_eq!(printed.text(), "");
        }

        /// WLINK-03, WLINK-04 (RL, "Records"), evidence for THR-04: what a
        /// web view did to a relay is recorded, and printed where it is a
        /// pairing or a forgetting, in the turn that follows it, and once.
        #[test]
        fn wlink_04_a_turn_records_what_a_web_view_did_to_a_relay_once() {
            use crate::{
                linking::{Done, tests::who},
                log::tests::{Held, logged},
                supplied::Supplied,
            };
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            hall.board.lines().linked(Done {
                by: who(),
                did: "forgotten",
                relay: Some(Supplied::new("yak")),
                fingerprint: Some("630d:cd29".to_owned()),
                refused: None,
            });
            let printed = Printed::default();
            let held = Held::with_room(usize::MAX);
            logged(&held, |_| {
                let mut records = printing(at(Duration::ZERO), printed.lines(|_| 0));
                recorded_turn_at(&mut hall, at(SECOND), &mut records);
                recorded_turn_at(&mut hall, at(SECOND * 2), &mut records);
            });
            let said = "c2 web: relay \"yak\" forgotten in \"Phone\" (5f2c91ab)\n";
            assert_eq!(printed.text().matches(said).count(), 1);
            let log = held.text();
            let record = "relay forgotten from a web view";
            assert_eq!(log.matches(record).count(), 1, "{log}");
        }

        /// WREV-03 (P13), evidence for THR-02: a pairing whose bound passed
        /// is refused at its sign-in, whoever judges first. A web monitor
        /// that starts after the bound refuses it before any turn has
        /// taken it from the file, and one that cannot change the file
        /// refuses it all the same, a second before the bound not yet.
        #[test]
        fn wrev_03_an_ended_pairing_is_refused_before_and_without_its_removal() {
            use crate::{
                signin::{
                    Challenge,
                    tests::{NONCE, answer},
                },
                visitors::Desk as _,
            };
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            place.life = Life::days(2);
            let folder = place.folder().to_owned();
            let phone = paired_at(HERE, "Phone");
            browsers::add(&folder, &phone.browser, THEN).unwrap();
            let bound = SECOND * 2 * 86_400;
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            let signs_in = |hall: &mut Hall<'_>, now: Now| {
                let (challenge, good) = (Challenge::new(NONCE, HERE), answer(&NONCE, HERE));
                hall.site.at(now).admits(&challenge, &good).is_some()
            };
            // It started after the bound, and no turn has run yet.
            assert!(!signs_in(&mut hall, at(bound)));
            assert_eq!(browsers::read(&folder).unwrap().len(), 1);
            // The file cannot be changed: its lock cannot be held.
            let lock = folder.join("browsers.lock");
            std::fs::remove_file(&lock).unwrap();
            std::fs::create_dir(&lock).unwrap();
            turn_at(&mut hall, at(bound - SECOND));
            assert!(signs_in(&mut hall, at(bound - SECOND)));
            turn_at(&mut hall, at(bound));
            assert_eq!(browsers::read(&folder).unwrap().len(), 1, "not removed");
            assert!(!signs_in(&mut hall, at(bound)));
            assert!(!signs_in(&mut hall, at(bound * 2)));
        }

        /// WREV-03 (P13): a browser that has a web view in the turn at
        /// which its bound is reached is in use: its pairing stays, and its
        /// last use is that turn. No web view is left without a pairing.
        #[test]
        fn wrev_03_a_browser_with_a_web_view_at_its_bound_keeps_its_pairing() {
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            place.life = Life::days(2);
            let folder = place.folder().to_owned();
            let phone = paired_at(HERE, "Phone");
            browsers::add(&folder, &phone.browser, THEN).unwrap();
            let bound = SECOND * 2 * 86_400;
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            turn_at(&mut hall, at(bound - SECOND));
            let _end = signed_in(&mut hall, &phone, at(bound));
            turn_at(&mut hall, at(bound));
            assert_eq!(hall.views.len(), 1);
            assert_eq!(last(&folder), [bound]);
            turn_at(&mut hall, at(bound + SECOND));
            assert_eq!(last(&folder), [bound]);
        }
    }

    /// What a turn of the loop does for the list of paired browsers (spec
    /// #1300, WREV-05 and WCMD-04; resolutions #236, items 13 and 15, #1132,
    /// items 2, 14, 15 and 17, and #1142, items 5 and 11). Each expectation
    /// is written from those rows.
    mod listed {
        use super::{super::*, Place, START, Turns, challenged, sent_to, taken, turn_of};
        use crate::{records::tests::unread, socket::tests::framed};
        use climon2_platform::loopback::Loopback;
        use climon2_test_term::give_up;
        use std::io::{Read, Write};
        use tungstenite::Message;

        /// What the web monitor of `hall` answers a command of its own build
        /// that asks `question` on the command socket of `folder`.
        fn answered(hall: &mut Hall<'_>, folder: &Path, question: &str) -> serde_json::Value {
            use climon2_platform::runtime::SocketStream;
            let mut command = SocketStream::connect(folder.join("web.sock")).unwrap();
            let hello = format!("{{\"type\":\"hello\",\"build\":\"{}\"}}", page::BUILD);
            writeln!(command, "{hello}\n{{\"type\":\"{question}\"}}").unwrap();
            command.set_nonblocking(true).unwrap();
            let mut said = Vec::new();
            give_up::wait_for("the command's answer", || {
                turn_of(hall);
                let mut buffer = [u8::default(); 4096];
                while let Ok(read @ 1..) = command.read(&mut buffer) {
                    said.extend_from_slice(&buffer[..read]);
                }
                let lines: Vec<&[u8]> = said.split_inclusive(|byte| *byte == b'\n').collect();
                let answer = lines.get(1).filter(|line| line.ends_with(b"\n"))?;
                Some(serde_json::from_slice(answer).unwrap())
            })
        }

        /// WREV-05, WCMD-04 (P15, C5, C11, D15): a command that asks who is
        /// connected is answered with the browsers and passkeys that the
        /// files hold and each browser's web views as they are then. A web
        /// view is told the same list after its `hello`. Once a command has
        /// had the file read again, every web view knows its browser by the
        /// name the file has, before that command is answered, and nobody is
        /// disconnected.
        #[test]
        fn wrev_05_the_list_is_what_the_files_hold_and_who_is_connected() {
            use crate::{
                browsers,
                hello::tests::HELLO,
                signin::tests::{HERE, paired_at},
                socket::{Socket, tests::connected},
                supplied::Supplied,
                visitors::Signed,
            };
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            let folder = place.folder().to_owned();
            // One browser, paired at two addresses.
            let (phone, laptop) = (paired_at(HERE, "Phone"), paired_at("http://there", "Phone"));
            for paired in [&phone, &laptop] {
                browsers::add(&folder, &paired.browser, Duration::from_secs(5)).unwrap();
            }
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            let nobody = answered(&mut hall, &folder, "list");
            let rows = |list: &serde_json::Value| -> Vec<(String, u64)> {
                let rows = list["browsers"].as_array().unwrap().iter();
                let row = |row: &serde_json::Value| {
                    let name = row["name"].as_str().unwrap().to_owned();
                    (name, row["views"].as_u64().unwrap())
                };
                rows.map(row).collect()
            };
            let of = |views: u64, name: &str| vec![(name.to_owned(), views), (name.to_owned(), 0)];
            assert_eq!(nobody["type"], "list");
            assert_eq!(rows(&nobody), of(0, "Phone"));
            assert_eq!(nobody["passkeys"], serde_json::json!([]));
            assert_eq!(nobody.as_object().unwrap().len(), 3);

            let mut ends = Vec::new();
            for _ in 0..2 {
                let (end, stream) = connected();
                let signed = Signed {
                    stream,
                    socket: Socket::after(Vec::new()),
                    browser: phone.clone(),
                    since: START.monotonic,
                    challenge: 0,
                };
                hall.views.admit(vec![signed], START, hall.notifications);
                ends.push(end);
            }
            let both = answered(&mut hall, &folder, "list");
            assert_eq!(rows(&both), of(2, "Phone"));
            assert_eq!(both["browsers"][0]["since"], 0);
            assert_eq!(both["browsers"][1]["since"], serde_json::Value::Null);

            // A web view is told the list that a command is, and of each
            // browser that its notifications are off: none has turned them
            // on, and here none can.
            let mut view = &ends[0];
            view.set_nonblocking(true).unwrap();
            view.write_all(&framed(vec![Message::text(HELLO)])).unwrap();
            let mut told = sent_to(&mut hall, view, 1);
            for _ in 0..3 {
                turn_of(&mut hall);
                told.extend(taken(view));
            }
            let mut message = both.clone();
            message["type"] = "browsers".into();
            for row in message["browsers"].as_array_mut().unwrap() {
                row["notifications"] = false.into();
                row["notifications_ended"] = false.into();
                row["hide_names"] = false.into();
            }
            let message = framed_by_the_monitor(&message.to_string());
            let found = told.windows(message.len()).filter(|part| *part == message);
            assert_eq!(found.count(), 1, "{}", String::from_utf8_lossy(&told));

            let new = Supplied::name("Desk").unwrap();
            browsers::rename(&folder, &laptop.id(), &new, &mut || false).unwrap();
            let known = |hall: &Hall<'_>| -> Vec<String> {
                let viewing = hall.views.viewing();
                let names = viewing.iter().map(|view| view.browser.browser.name.text());
                names.map(str::to_owned).collect()
            };
            assert_eq!(known(&hall), ["Phone", "Phone"]);
            let renamed = answered(&mut hall, &folder, "list");
            assert_eq!(rows(&renamed), of(2, "Desk"), "the file is read each time");

            let mine = Supplied::name("Mine").unwrap();
            browsers::rename(&folder, &phone.id(), &mine, &mut || false).unwrap();
            assert_eq!(known(&hall), ["Phone", "Phone"]);
            let done = answered(&mut hall, &folder, "reread");
            assert_eq!(done, serde_json::json!({ "type": "reread_done" }));
            assert_eq!(known(&hall), ["Mine", "Mine"]);
            assert_eq!(hall.views.len(), 2);
        }

        /// N23, LK7: every web view is told, at the end of the turn that
        /// changed it, whether a browser's notifications are on and
        /// whether they hide session names, as the web monitor holds it.
        #[test]
        fn wui_09_a_web_view_is_told_how_its_browsers_notifications_stand() {
            use crate::{
                browsers,
                hello::tests::HELLO,
                push::tests::SUBSCRIPTION,
                signin::tests::{HERE, paired_at},
                socket::{Socket, tests::connected},
                visitors::Signed,
            };
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            let folder = place.folder().to_owned();
            // The subscriptions are kept where only their user can reach.
            let kept = folder.join("kept");
            climon2_platform::private::private_directory(&kept).unwrap();
            place.notifications = crate::push::tests::offered(&kept).0;
            let phone = paired_at(HERE, "Phone");
            browsers::add(&folder, &phone.browser, Duration::from_secs(5)).unwrap();
            // A subscription is kept for a browser that is paired there.
            browsers::add(&kept, &phone.browser, Duration::from_secs(5)).unwrap();
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            let (end, stream) = connected();
            let signed = Signed {
                stream,
                socket: Socket::after(Vec::new()),
                browser: phone.clone(),
                since: START.monotonic,
                challenge: 0,
            };
            hall.views.admit(vec![signed], START, hall.notifications);
            let mut view = &end;
            view.set_nonblocking(true).unwrap();
            view.write_all(&framed(vec![Message::text(HELLO)])).unwrap();
            // What the web view is told of its browser's notifications
            // since it was last read: each `browsers` message says it once.
            let told = |hall: &mut Hall<'_>| -> Vec<(bool, bool)> {
                let mut sent = sent_to(hall, view, 1);
                for _ in 0..3 {
                    turn_of(hall);
                    sent.extend(taken(view));
                }
                let sent = String::from_utf8_lossy(&sent).into_owned();
                let rows = sent.match_indices("\"hide_names\":").map(|(at, _)| {
                    let row = &sent[at..];
                    let row = &row[..row.find('}').expect("the row's end")];
                    let says = |field: &str| match () {
                        () if row.contains(&format!("\"{field}\":true")) => true,
                        () if row.contains(&format!("\"{field}\":false")) => false,
                        () => panic!("{row} lacks {field}"),
                    };
                    (says("notifications"), says("hide_names"))
                });
                rows.collect()
            };
            assert_eq!(told(&mut hall), [(false, false)]);
            let [endpoint, key, secret] = SUBSCRIPTION;
            let browser = &phone.browser;
            let on = hall
                .notifications
                .turn_on(browser, (endpoint, key, secret), false);
            assert_eq!(on, Some(Ok(())));
            assert_eq!(told(&mut hall), [(true, false)]);
            assert_eq!(hall.notifications.hide_names(browser, true), Ok(()));
            assert_eq!(told(&mut hall), [(true, true)]);
            assert_eq!(hall.notifications.turn_off(browser), Ok(()));
            assert_eq!(told(&mut hall), [(false, false)]);
        }

        /// WPUSH-06 (N32): a subscription that the push service says is gone
        /// is deleted by the next turn.
        #[test]
        fn wpush_06_a_turn_deletes_a_subscription_that_is_gone() {
            use crate::push::{
                Stands,
                tests::{Kept, SUBSCRIPTION, offered_by},
            };
            use crate::signin::tests::{HERE, paired_at};
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            let phone = paired_at(HERE, "Phone").browser;
            let web = place.folder().join("kept");
            climon2_platform::private::private_directory(&web).unwrap();
            crate::browsers::add(&web, &phone, Duration::from_secs(5)).unwrap();
            place.notifications = offered_by(&web, &Kept::answering(Some(410)));
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            let [endpoint, key, secret] = SUBSCRIPTION;
            let on = hall
                .notifications
                .turn_on(&phone, (endpoint, key, secret), false);
            assert_eq!(on, Some(Ok(())));
            give_up::wait_for("the end of the subscription", || {
                turn_of(&mut hall);
                (hall.notifications.stands(&phone) == Stands::Ended).then_some(())
            });
        }

        /// The one frame in which the web monitor sends the text `text`.
        fn framed_by_the_monitor(text: &str) -> Vec<u8> {
            let mut frame = vec![0x81];
            match text.len() {
                length @ ..126 => frame.push(u8::try_from(length).unwrap()),
                length => {
                    frame.push(126);
                    frame.extend(u16::try_from(length).unwrap().to_be_bytes());
                }
            }
            frame.extend_from_slice(text.as_bytes());
            frame
        }

        /// D2, D14, D17: a web view that signs in is recorded, and its
        /// browser's first is a line on the terminal. The web view itself is
        /// told nothing of it.
        #[test]
        fn a_web_view_that_signs_in_is_recorded_and_printed() {
            use crate::{
                log::tests::{Held, logged},
                terminal::tests::Printed,
            };
            challenged(|hall, mut stream, sign_in| {
                let (held, printed) = (Held::with_room(usize::MAX), Printed::default());
                logged(&held, |log| {
                    let mut records = Records::since(START, log, printed.lines(|_| 0));
                    stream
                        .write_all(&framed(vec![Message::text(sign_in)]))
                        .unwrap();
                    give_up::wait_for("the sign-in", || {
                        timed(hall, &mut Turns::default(), &mut records).unwrap();
                        (hall.views.len() == 1).then_some(())
                    });
                    timed(hall, &mut Turns::default(), &mut records).unwrap();
                });
                let log = held.text();
                let connected: Vec<_> = log
                    .lines()
                    .filter(|line| line.contains("web view connected"))
                    .collect();
                assert_eq!(connected.len(), 1, "{log}");
                assert!(connected[0].contains("browser=\"Mine\""), "{log}");
                assert!(connected[0].ends_with("views=1"), "{log}");
                let printed = printed.text();
                assert_eq!(printed.matches("\"Mine\" (").count(), 1, "{printed}");
                assert!(
                    printed.contains(") connected at http://localhost:"),
                    "{printed}"
                );
                assert_eq!(taken(stream), b"", "nothing is told before its hello");
            });
        }

        /// WREV-03, WREV-05 (P13, P15): a pairing that ends without use is out
        /// of the list that the web views are told in the turn that ends it,
        /// and of the list a command is given: no web view of its own was there
        /// to close, so nothing else would say so.
        #[test]
        fn wrev_05_a_pairing_that_ends_is_out_of_the_list_in_that_turn() {
            use crate::{
                browsers::{self, Life},
                signin::tests::{HERE, paired_at},
                socket::{Socket, tests::connected},
                visitors::Signed,
            };
            const THEN: Duration = Duration::from_secs(1_797_498_720);
            let at = |after: Duration| Now {
                monotonic: after,
                wall: THEN + after,
            };
            let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
            let (listeners, mut place) = ([listener], Place::new());
            place.life = Life::days(2);
            let folder = place.folder().to_owned();
            let (phone, laptop) = (
                paired_at(HERE, "Phone"),
                paired_at("http://there", "Laptop"),
            );
            for paired in [&phone, &laptop] {
                browsers::add(&folder, &paired.browser, THEN).unwrap();
            }
            let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
            let bound = Duration::from_secs(2 * 86_400);
            let before = at(bound - Duration::from_secs(1));
            let (_end, stream) = connected();
            let signed = Signed {
                stream,
                socket: Socket::after(Vec::new()),
                browser: laptop.clone(),
                since: before.monotonic,
                challenge: 0,
            };
            hall.views.admit(vec![signed], before, hall.notifications);
            let turn_at = |hall: &mut Hall<'_>, now: Now| {
                let nothing = vec![false; hall.listeners.len() + hall.views.len()];
                turn(hall, &nothing, now, &mut unread(at(Duration::ZERO))).unwrap();
                let message: serde_json::Value =
                    serde_json::from_str(hall.listing.message()).unwrap();
                let rows = message["browsers"].as_array().unwrap().clone();
                rows.iter()
                    .map(|row| row["name"].as_str().unwrap().to_owned())
                    .collect::<Vec<_>>()
            };
            assert_eq!(turn_at(&mut hall, before), ["Phone", "Laptop"]);
            assert_eq!(
                turn_at(&mut hall, at(bound)),
                ["Laptop"],
                "in the turn that ended it"
            );
            assert_eq!(browsers::read(&folder).unwrap().len(), 1);
        }
    }
}
