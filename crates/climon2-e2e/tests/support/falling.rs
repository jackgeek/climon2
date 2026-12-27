//! What the suites that make a relay's stream fall behind share (LIM-11,
//! LIM-15, WSEL-05; #514, #2127): a hub monitor stand-in's end of a link
//! over loopback, made from the link code, a session that floods, and the
//! relay's still clock moved to the millisecond a waiting stream falls
//! behind at.

use super::{
    Package,
    library::archive,
    pair::{RelayHome, links_file, logged, says},
};
use climon2_link::{
    Carrier, Hello, HubEnd, HubRecord, HubStream, PublicKey, Randomness, Revisions, StaticKey,
    Time, client,
};
use climon2_link_peers::stand_in::LinkClock;
use climon2_test_term::{give_up, hook_clock::StillClock};
#[cfg(unix)]
use nix::unistd::Pid;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    fs,
    io::{self, Read, Write},
    net::TcpStream,
    time::Duration,
};

/// A `config.toml` that sets `relay.limits` to `limits`.
pub fn relay_limits(limits: Value) -> String {
    toml::to_string(&json!({"relay": {"limits": limits}})).unwrap()
}

/// The packaged hub monitor's process in `hub`'s home.
#[cfg(unix)]
pub fn monitor_process(hub: &Package) -> Pid {
    let monitors = hub.monitor_pids();
    assert_eq!(monitors.len(), 1, "{monitors:?}");
    Pid::from_raw(monitors[0])
}

/// A hub monitor stand-in's byte stream: one loopback connection, on the
/// relay's clock. In a test build that stands still ([`still_relay`]):
/// neither end ever finds the link silent, so a wait for bytes lasts until
/// bytes arrive, and only a hung relay meets the give-up. Against a release
/// archive both keep real time, and the stand-in sends its keepalives.
/// While it is held, the stand-in reads nothing: from when the stream
/// opened until `released` says so. While `woken` says so, it stops
/// waiting for bytes, so that it acts on what changed outside the link.
pub struct Dialled<'a> {
    stream: TcpStream,
    clock: LinkClock,
    opened: &'a Cell<bool>,
    released: Option<Box<dyn FnMut() -> bool + 'a>>,
    woken: Option<Box<dyn FnMut() -> bool + 'a>>,
}

impl<'a> Dialled<'a> {
    pub fn new(
        (stream, clock): (TcpStream, LinkClock),
        opened: &'a Cell<bool>,
        released: Option<Box<dyn FnMut() -> bool + 'a>>,
    ) -> Self {
        Self {
            stream,
            clock,
            opened,
            released,
            woken: None,
        }
    }

    /// Also stops waiting for bytes once `woken` says so.
    pub fn woken_by(self, woken: impl FnMut() -> bool + 'a) -> Self {
        Self {
            woken: Some(Box::new(woken)),
            ..self
        }
    }

    /// Once the stream has opened, waits until `released` says so. Once
    /// released, the stand-in reads freely to the end.
    fn hold(&mut self) {
        if !self.opened.get() {
            return;
        }
        let Some(mut released) = self.released.take() else {
            return;
        };
        give_up::wait_for("the stand-in's release", || released().then_some(()));
    }

    /// Whether bytes wait to be read, or the stream has closed, before
    /// `wait` has passed on the clock or `woken` says to stop waiting.
    fn readable(&mut self, wait: Option<Duration>) -> bool {
        let (stream, clock, woken) = (&self.stream, &self.clock, &mut self.woken);
        let due = wait.map(|wait| clock.running() + wait);
        let look = || {
            if arrived(stream) {
                return Some(true);
            }
            let passed = due.is_some_and(|due| clock.running() >= due);
            (passed || woken.as_mut().is_some_and(|woken| woken())).then_some(false)
        };
        #[cfg(unix)]
        let readable = give_up::poll_ready_for(stream, libc::POLLIN, look);
        #[cfg(windows)]
        let readable = give_up::poll_for(look);
        readable.expect("gave up on the relay: no bytes, deadline or change outside the link")
    }
}

/// Whether bytes wait on `stream` to be read, or it has closed.
pub fn arrived(stream: &TcpStream) -> bool {
    stream.set_nonblocking(true).unwrap();
    let peeked = stream.peek(&mut [0; 1]);
    stream.set_nonblocking(false).unwrap();
    !peeked.is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
}

impl Carrier for Dialled<'_> {
    fn now(&mut self) -> Time {
        self.clock.now()
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        self.hold();
        if !self.readable(wait) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "nothing arrived"));
        }
        self.stream.read(buffer)
    }
}

/// Randomness for the stand-in: a xorshift from a fixed seed.
pub struct Seeded(pub u64);

impl Randomness for Seeded {
    fn fill(&mut self, bytes: &mut [u8]) {
        for byte in bytes {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            *byte = self.0 as u8;
        }
    }
}

/// 64 hexadecimal digits as 32 bytes.
pub fn key(hex: &Value) -> [u8; 32] {
    let hex = hex.as_str().unwrap();
    let mut key = [0; 32];
    for (at, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).unwrap();
    }
    key
}

/// The link end of a stand-in that plays the hub monitor `hub` paired as,
/// whose Hello lists no link capability.
pub fn dialling(hub: &Package) -> HubEnd {
    dialling_listing(hub, &[])
}

/// The link end of a stand-in that plays the hub monitor `hub` paired as,
/// whose Hello lists the link capabilities `listed`.
pub fn dialling_listing(hub: &Package, listed: &[&str]) -> HubEnd {
    let file = links_file(hub, "relays.json").unwrap();
    let record = &file["relays"][0];
    let own = StaticKey::from_private(key(&record["private_key"]));
    let relay_key = PublicKey::from_bytes(key(&record["relay_public_key"]));
    let hello = Hello::new("9.9.9", "stand-in", 1_048_576).unwrap();
    let hello = hello.listing(listed.iter().copied()).unwrap();
    HubEnd::dialling(Revisions::published(), own, relay_key, hello)
}

/// Request `id` on stream 1.
pub fn asking(id: u64, arguments: client::Arguments) -> HubRecord {
    HubRecord {
        stream: 1,
        record: HubStream::Request(client::Request { id, arguments }),
    }
}

/// The relay's `deadlines.delivery_stall_ms` in the LIM-11 scenarios.
pub const STALL_MS: u64 = 2000;
/// How long, three quarters of [`STALL_MS`], a stream's events wait before
/// it falls behind.
pub const BEHIND_MS: u64 = STALL_MS * 3 / 4;

/// A relay configured with `config`, in a test build on a clock that
/// stands still ([`StillClock`], its file in `hub`'s home) for its links,
/// its long timers and its streams' waits, and the clock; against a
/// release archive, whose binaries read no hook, a relay on real time and
/// no clock.
pub fn still_relay(hub: &Package, config: &str) -> (RelayHome, Option<StillClock>) {
    if archive() {
        return (RelayHome::start_configured(config), None);
    }
    let clock = StillClock::stopped(hub.isolation.home().join("relay-clock"));
    let file = clock.file().to_str().unwrap();
    let relay = RelayHome::start_configured_with(config, &[("CLIMON2_RELAY_CLOCK", file)]);
    (relay, Some(clock))
}

/// What the hub monitor of a flooding stream does while the stream falls
/// behind. Either way it grants no credit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// It reads what comes, so only a wait for credit lasts.
    Reads,
    /// It reads nothing, so a wait for room on the link lasts too.
    Stalls,
}

/// The readings, past the relay clock's origin, the relay last said it
/// kept the stream of `flood` at and that its events have waited since, in
/// its `log`: of the waits that last with such a `reader`.
fn last_kept(log: &str, flood: &str, reader: Reader) -> Option<(u64, u64)> {
    let named = format!(" session={flood} ");
    let line = log.lines().rfind(|line| {
        line.contains("test hook: session stream kept at ")
            && line.contains(&named)
            && (reader == Reader::Stalls || line.contains(" waiting for credit "))
    })?;
    let (_, said) = line.split_once("session stream kept at ")?;
    let (at, said) = said.split_once(" ms, waiting for ")?;
    let (_, said) = said.split_once(" since ")?;
    let (since, _) = said.split_once(" ms")?;
    Some((at.parse().unwrap(), since.parse().unwrap()))
}

/// How long the stream is to have waited next, once the relay kept it
/// `waited` milliseconds into its wait: twice as long, up to the
/// millisecond before [`BEHIND_MS`], and from there that millisecond. A
/// wait that ends early, as bytes or credit already on their way arrive,
/// so moves the clock little.
fn next_wait(waited: u64) -> u64 {
    match waited {
        0 => 1,
        waited if waited < BEHIND_MS - 1 => (2 * waited).min(BEHIND_MS - 1),
        _ => BEHIND_MS,
    }
}

/// LIM-11 on the relay's still `clock`: once the events of the stream of
/// `flood` wait, from some reading on, in a wait that lasts with such a
/// `reader`, the clock moves by steps ([`next_wait`]) to the millisecond
/// before they have waited [`BEHIND_MS`], where the relay keeps the
/// stream, then to that millisecond, where it falls behind: not before and
/// not later, however slow the machine.
///
/// The clock stands during any other wait. A flood on
/// its way to a hub monitor that reads waits for room again and again, each
/// wait begun afresh; moved on for each of those, the clock would pass the
/// 15 seconds of silence that lose the link before the credit is spent
/// (#2180). What the sockets still take from a reader that stalls, or
/// credit granted before the flood and still on its way, can end a wait
/// that would last; the next is followed to its own end, and the steps keep
/// what each ended wait costs small.
pub fn falls_behind(package: &Package, clock: &StillClock, flood: &str, reader: Reader) {
    falls_behind_again(package, clock, (flood, 1), reader);
}

/// [`falls_behind`] for the `nth` stream of `flood` that falls behind on
/// one relay: until the relay's log has said so `nth` times.
pub fn falls_behind_again(
    package: &Package,
    clock: &StillClock,
    (flood, nth): (&str, usize),
    reader: Reader,
) {
    let fell = format!("session stream fell behind session={flood} ");
    let mut set = 0;
    let fallen = give_up::poll_for(|| {
        let log = logged(package, "relay-");
        if log.matches(&fell).count() >= nth {
            return Some(());
        }
        let (at, since) = last_kept(&log, flood, reader)?;
        let next = since + next_wait(at - since);
        if next != set {
            clock.set(next);
            set = next;
        }
        None
    });
    let log = logged(package, "relay-");
    assert!(
        fallen.is_some(),
        "no stream fell behind, the clock at {set} ms: {log}"
    );
    let (at, since) = last_kept(&log, flood, reader).unwrap();
    assert_eq!(
        at,
        since + BEHIND_MS - 1,
        "not kept just short of the wait: {log}"
    );
    assert_eq!(set, since + BEHIND_MS, "fell behind before the wait: {log}");
}

/// What the relay logs for each session it yields as its stream falls
/// behind, and for each stream that does.
pub const YIELDED: &str = "session yielded as its stream fell behind";

/// A kept session titled Flood on `relay`'s machine that reports
/// `working` and, each time the next of `$HOME/go0`, `$HOME/go1` and so
/// on exists, writes 4 MB at once and then `FLOODED` with that number. Its
/// daemon reads a clock nothing advances ([`super::remote::kept`]), so
/// it never drops a client for taking no progress, and 4 MB is well
/// within what it queues for one client: how fast the machine runs never
/// decides whether the daemon drops the relay's client before the relay's
/// stream falls behind.
pub fn flooding(relay: &RelayHome) -> String {
    #[cfg(windows)]
    let script = "flooding";
    #[cfg(unix)]
    let script = "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;Flood\\007'; \
         n=0; while :; do if [ -e \"$HOME/go$n\" ]; then \
         head -c 4000000 /dev/zero | tr '\\0' x; printf '\\r\\nFLOODED %s\\r\\n' \"$n\"; \
         n=$((n+1)); fi; sleep 0.05; done";
    super::remote::kept(&relay.package, script)
}

/// Has the Flood session of `relay`'s machine write its flood `nth`.
pub fn flood(relay: &RelayHome, nth: usize) {
    let go = relay.package.isolation.home().join(format!("go{nth}"));
    fs::write(go, b"").unwrap();
}

/// Waits until the daemon of `package`'s session `id` reports `expected`
/// as its state. `c2 list` leaves out a session whose busy daemon misses
/// its probe (#1547), so one look proves nothing: it looks until the
/// state is there.
pub fn state_is(package: &Package, id: &str, expected: &Value) {
    let state = || {
        let listed = package.list();
        let session = listed.iter().find(|session| session["session_id"] == id);
        session.map(|session| session["state"].clone())
    };
    if give_up::poll_for(|| (state().as_ref() == Some(expected)).then_some(())).is_none() {
        panic!("{id} is {:?}, not {expected}", state());
    }
}

/// What the session daemon says of a session with no attachment and no
/// controller: a monitor's passive connection is no attachment.
pub fn free() -> Value {
    json!({"lifecycle": "detached", "attachments": 0, "controlled": false})
}

/// What the session daemon says of a session its one attachment
/// controls.
pub fn controlled() -> Value {
    json!({"lifecycle": "attached", "attachments": 1, "controlled": true})
}

/// In a test build, moves the still `clock` of the relay in the home
/// `relay` until the `nth` stream of `flood` has fallen behind, at the
/// millisecond its events have waited three quarters of
/// `deadlines.delivery_stall_ms` in a wait that lasts with such a `reader`
/// ([`falls_behind_again`]). Then, and against a release archive in real
/// time, waits until the relay has ended that stream: it has left the
/// session by then.
pub fn left_behind(
    relay: &Package,
    clock: Option<&StillClock>,
    (flood, nth): (&str, usize),
    reader: Reader,
) {
    if let Some(clock) = clock {
        falls_behind_again(relay, clock, (flood, nth), reader);
    }
    let ended = format!("session stream ended session={flood} ");
    says(relay, "relay-", &ended, nth);
}
