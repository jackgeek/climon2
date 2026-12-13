//! #708 and #713 (spec #705): several monitors of one hub home, at the Relay
//! layer. HOME-04, HOME-06 and HOME-07: the relay executable in a real
//! terminal, with a stand-in hub monitor made from the link code for each
//! linked monitor, each stating a monitor instance of its own. Expectations
//! come from the relay admission resolution (#684, A2-A9), the link
//! revision 1 resolution (#687, R5-R7) and the dashboard resolution (#688,
//! V1-V8). A relay restarting for an upgrade is proven
//! over real links in the relay's unit tests, and for one monitor by the
//! upgrade scenarios. HOME-04's Fault part has an on-path proxy of this
//! file's own between one stand-in and the relay. HOME-11 reads the relay's
//! general log, as the logging resolution (#689, G1-G4, G7) says it reads.

use climon2_link::{
    Ended, Hello, HubClose, HubEnd, Introduction, Link, MonitorInstance, Next, PairingRun, Pin,
    PublicKey, RelayClose, Revisions, StaticKey,
};
use climon2_platform::link_socket::{self, LinkStream};
use climon2_test_term::{Isolation, Terminal};
use std::{
    fs,
    io::{Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const RELAY: &str = env!("CARGO_BIN_EXE_climon2-relay");
/// How long a wait for an effect lasts before the test gives up: a slow
/// machine is never why one of these tests fails.
const GENEROUS: Duration = Duration::from_secs(300);
/// How often a stand-in looks for what its test told it.
const LOOK: Duration = Duration::from_millis(20);
/// The key bar of a relay nobody is linked to.
const KEYS: &str = " p Pair  f Forget  s Stop";

/// How a stand-in hub monitor's link ended.
type HubLink = Link<HubClose, RelayClose>;

/// The relay in a terminal of 30 rows by 200, in `home`'s climon2 home. A
/// test build's relay moves its long timers on by what the file
/// `relay-clock` in `home` holds, once a test writes it.
fn start(home: &Isolation) -> Terminal {
    let mut relay = home.command(RELAY);
    relay.args(["--listen", "127.0.0.1:0"]);
    relay.env("CLIMON2_RELAY_CLOCK", home.home().join("relay-clock"));
    home.terminal(relay, 30, 200)
}

/// The address the detail row of a whole listening screen shows.
fn shown_address(screen: &str) -> Option<SocketAddr> {
    let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
    let whole = rows.first() == Some(&" Listening") && rows.last() == Some(&KEYS);
    // The address can arrive before the rest of its row (#1010): the row
    // is whole once it ends with the count of hub monitors remembered.
    let detail = rows
        .get(1)
        .filter(|row| whole && row.ends_with(" remembered"))?;
    detail.trim().split(" · ").next()?.parse().ok()
}

/// Waits for the listening screen and gives the address it listens on,
/// read from the very screen the wait matched.
fn listening(terminal: &mut Terminal) -> SocketAddr {
    let shown = std::cell::Cell::new(None);
    let drawn = |screen: &str| {
        shown.set(shown_address(screen));
        shown.get().is_some()
    };
    if terminal.wait_for_screen(GENEROUS, drawn).is_err() {
        panic!("no whole listening screen:\n{}", terminal.screen());
    }
    shown.get().expect("the matched screen showed it")
}

/// Waits until one screen is as `wanted` says, or fails with the screen.
fn until(terminal: &mut Terminal, what: &str, wanted: impl Fn(&str) -> bool) {
    if terminal.wait_for_screen(GENEROUS, wanted).is_err() {
        panic!("never {what}:\n{}", terminal.screen());
    }
}

/// Waits until the screen shows `text`.
fn shows(terminal: &mut Terminal, text: &str) {
    until(terminal, text, |screen| screen.contains(text));
}

/// Waits until one screen shows `text` `count` times under the status bar
/// `status`: what the relay says of its link once that many lines are in.
fn shows_under(terminal: &mut Terminal, status: &str, text: &str, count: usize) {
    until(terminal, text, |screen| {
        let bar = screen
            .lines()
            .next()
            .is_some_and(|bar| bar.trim_end() == status);
        bar && screen.matches(text).count() == count
    });
}

/// Presses the pair key and gives the PIN once the box shows it whole: it
/// is read until two reads apart agree.
fn mint(terminal: &mut Terminal) -> String {
    terminal.send("p").unwrap();
    shows(terminal, "│ PIN ");
    let read = |terminal: &Terminal| {
        let screen = terminal.screen();
        let at = screen.find("│ PIN ").unwrap() + "│ PIN ".len();
        screen[at..at + 9].to_owned()
    };
    let mut pin = read(terminal);
    loop {
        thread::sleep(Duration::from_millis(100));
        let again = read(terminal);
        if again == pin {
            climon2_test_term::blanket::pin(&pin);
            return pin;
        }
        pin = again;
    }
}

/// One link connection on a clock that starts with it, as a stand-in hub
/// monitor drives the link code over it. It waits for bytes no longer
/// than [`LOOK`], so its test's word is heard soon.
///
/// It is the product's own stream, as a hub monitor's is. A stand-in often
/// leaves with bytes of the relay's it has not read, such as the end of its
/// first advertisement. A plain socket closed so is reset, and the relay
/// then loses the stand-in's Close and records a lost link. This stream
/// ends its own side first and reads until the relay ends too (#549).
struct Dialled(LinkStream, Instant);

impl climon2_link::Carrier for Dialled {
    fn now(&mut self) -> climon2_link::Time {
        climon2_link::Time::since_start(self.1.elapsed())
    }

    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.0.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> std::io::Result<usize> {
        let wait = wait.unwrap_or(LOOK).clamp(Duration::from_millis(1), LOOK);
        self.0.read(buffer, wait)
    }
}

/// The operating system's generator, for a stand-in hub monitor.
struct System;

impl climon2_link::Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        climon2_platform::randomness::fill(bytes).unwrap();
    }
}

fn dial(address: SocketAddr) -> Dialled {
    let stream = link_socket::dial(address, GENEROUS).unwrap();
    Dialled(stream, Instant::now())
}

/// A key for a stand-in hub home.
fn key() -> StaticKey {
    let mut private = [0; 32];
    climon2_platform::randomness::fill(&mut private).unwrap();
    climon2_test_term::blanket::key(&private);
    StaticKey::from_private(private)
}

/// One relay as its stand-in hub monitors dial it: its address and key.
#[derive(Clone, Copy)]
struct Dialling {
    address: SocketAddr,
    relay: PublicKey,
}

/// A new hub home, named `name`, pairs with the relay in `terminal` at
/// `address`: its key, and the relay as its monitors dial it.
fn pair(terminal: &mut Terminal, address: SocketAddr, name: &str) -> (StaticKey, Dialling) {
    let pin = Pin::parse(&mint(terminal)).unwrap();
    let own = key();
    let introduction = Introduction::new(*own.public().as_bytes(), name).unwrap();
    let mut hub = HubEnd::pair(Revisions::published(), pin, introduction);
    let waiting = |_: &mut HubEnd| Ok(Next::Wait);
    climon2_link::drive(&mut hub, &mut dial(address), &mut System, waiting).unwrap();
    let PairingRun::Paired(relay) = hub.pairing().clone() else {
        panic!("the stand-in did not pair: {:?}", hub.pairing());
    };
    let print = own.public().fingerprint();
    shows(terminal, &format!(" paired with {name} {print}"));
    let relay = PublicKey::from_bytes(*relay.key());
    (own, Dialling { address, relay })
}

/// The hub end of the monitor `instance` of the hub home with `own`,
/// suggesting `name`, dialling `relay`.
fn hub_end(relay: Dialling, own: &StaticKey, name: &str, instance: u8) -> HubEnd {
    let hello = Hello::new("9.9.9", name, 1 << 20).unwrap();
    let hello = hello.from_monitor(MonitorInstance::from_bytes([instance; 16]));
    HubEnd::dialling(Revisions::published(), own.clone(), relay.relay, hello)
}

/// How a stand-in linked monitor's test ends its link.
enum Leave {
    /// With Close, giving this reason.
    Close(HubClose),
    /// With nothing said: its connection drops.
    Drop,
}

/// A stand-in linked monitor, holding its link on a thread of its own
/// until its test ends it or the relay does.
struct Linked {
    leave: Sender<Leave>,
    held: JoinHandle<HubLink>,
}

impl Linked {
    /// How the link ended, once the relay ended it.
    fn ended(self) -> HubLink {
        self.held.join().unwrap()
    }

    /// Ends the link as `leave` says; how it ended.
    fn leave(self, leave: Leave) -> HubLink {
        self.leave.send(leave).unwrap();
        self.ended()
    }
}

/// The monitor `instance` of the hub home with `own`, suggesting `name`,
/// links with `relay` and holds its link.
fn link(relay: Dialling, own: &StaticKey, name: &str, instance: u8) -> Linked {
    let mut hub = hub_end(relay, own, name, instance);
    let (leave, told): (_, Receiver<Leave>) = mpsc::channel();
    let (linked, established) = mpsc::channel();
    let held = thread::spawn(move || {
        let between = |hub: &mut HubEnd| {
            hub.records();
            if !matches!(hub.link(), Link::Established(_)) {
                return Ok(Next::Wait);
            }
            let _ = linked.send(());
            Ok(match told.try_recv() {
                Ok(Leave::Close(reason)) => {
                    hub.close(reason).unwrap();
                    Next::Step
                }
                Ok(Leave::Drop) => Next::Stop,
                Err(_) => Next::Wait,
            })
        };
        climon2_link::drive(&mut hub, &mut dial(relay.address), &mut System, between).unwrap();
        hub.link().clone()
    });
    if established.recv_timeout(GENEROUS).is_err() {
        panic!("monitor {instance} did not link: {:?}", held.join());
    }
    Linked { leave, held }
}

/// `count` monitors of the hub home with `own`, from 1, each linked.
fn links(relay: Dialling, own: &StaticKey, name: &str, count: u8) -> Vec<Linked> {
    (1..=count)
        .map(|instance| link(relay, own, name, instance))
        .collect()
}

/// The monitor `instance` of the hub home with `own` dials `relay`, and
/// leaves as "hub monitor disconnected" if it is admitted; how its link
/// ended.
fn dials(relay: Dialling, own: &StaticKey, instance: u8) -> HubLink {
    let mut hub = hub_end(relay, own, "laptop", instance);
    let leave = |hub: &mut HubEnd| {
        let linked = matches!(hub.link(), Link::Established(_));
        let left = linked && hub.close(HubClose::Disconnected).is_ok();
        Ok([Next::Wait, Next::Step][usize::from(left)])
    };
    let _ = climon2_link::drive(&mut hub, &mut dial(relay.address), &mut System, leave);
    hub.link().clone()
}

fn closed(reason: RelayClose) -> HubLink {
    Link::Ended(Ended::Closed(reason))
}

/// How each of `linked` ended, once the relay ended it.
fn ended(linked: Vec<Linked>) -> Vec<HubLink> {
    linked.into_iter().map(Linked::ended).collect()
}

/// Stops the relay from its menu, nobody being linked, and waits for it
/// to exit cleanly.
fn stop(terminal: &mut Terminal) {
    terminal.send("s").unwrap();
    assert_eq!(terminal.wait_exit(GENEROUS).unwrap(), 0);
}

/// HOME-04 at the Relay layer (A2, A4, R5, R6): the relay links 8
/// monitors of one hub home and shows the hub linked, as for one. A ninth
/// is refused with "relay full", and an event line says so. With 8 linked,
/// one that dials again supersedes its own connection and is not refused;
/// once one leaves, the ninth links. The checks run in order: a key the
/// relay does not remember is "not paired" and another hub home busy,
/// though the relay is full; on hold comes before busy and full.
#[test]
fn home_04_the_relay_links_eight_monitors_of_a_hub_home_and_refuses_a_ninth() {
    let home = Isolation::new();
    let mut terminal = start(&home);
    let address = listening(&mut terminal);
    let (desktop, _) = pair(&mut terminal, address, "desktop");
    let (laptop, relay) = pair(&mut terminal, address, "laptop");
    let mut linked = links(relay, &laptop, "laptop", 8);
    shows(&mut terminal, " Linked with laptop");

    assert_eq!(dials(relay, &key(), 1), closed(RelayClose::NotPaired));
    assert_eq!(dials(relay, &desktop, 1), closed(RelayClose::Busy));
    assert_eq!(dials(relay, &laptop, 9), closed(RelayClose::Full));
    shows(&mut terminal, " refused laptop from 127.0.0.1:");
    shows(
        &mut terminal,
        " (unauthenticated): relay full, 8 monitors linked",
    );

    let again = link(relay, &laptop, "laptop", 3);
    let third = linked.remove(2);
    assert_eq!(third.ended(), closed(RelayClose::Superseded));
    assert_eq!(
        dials(relay, &laptop, 9),
        closed(RelayClose::Full),
        "still 8"
    );

    let stopped = linked.remove(0).leave(Leave::Close(HubClose::Stopped));
    assert_eq!(stopped, Link::Ended(Ended::Left(HubClose::Stopped)));
    let left = " a link to laptop ended: hub monitor stopped · 7 monitors still linked";
    shows_under(&mut terminal, " Linked with laptop · 7 monitors", left, 1);
    let ninth = link(relay, &laptop, "laptop", 9);
    assert_eq!(
        dials(relay, &laptop, 1),
        closed(RelayClose::Full),
        "8 again"
    );

    terminal.send("c").unwrap();
    shows(&mut terminal, " On hold");
    linked.extend([again, ninth]);
    assert_eq!(ended(linked), vec![closed(RelayClose::Cut); 8]);
    assert_eq!(dials(relay, &laptop, 9), closed(RelayClose::OnHold));
    assert_eq!(dials(relay, &desktop, 1), closed(RelayClose::OnHold));
    assert_eq!(dials(relay, &key(), 1), closed(RelayClose::NotPaired));
    stop(&mut terminal);
    home.assert_clean();
}

/// An on-path proxy between one stand-in hub monitor and the relay. It
/// carries every byte until it is told to hold. From then on it carries
/// nothing toward the relay and keeps the relay's side of the connection
/// open, as a half-dead path does; what the relay sends still arrives.
struct HalfDead {
    address: SocketAddr,
    holding: Arc<AtomicBool>,
    /// Both sides of the connection, to close when the test is over.
    sides: Arc<Mutex<Vec<TcpStream>>>,
}

impl HalfDead {
    /// A proxy to the relay at `relay`, for one connection.
    fn to(relay: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let holding = Arc::new(AtomicBool::new(false));
        let sides: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
        let (held, kept) = (Arc::clone(&holding), Arc::clone(&sides));
        thread::spawn(move || {
            let (hub, _) = listener.accept().unwrap();
            let relay = TcpStream::connect_timeout(&relay, GENEROUS).unwrap();
            let clone = |side: &TcpStream| side.try_clone().unwrap();
            kept.lock().unwrap().extend([clone(&hub), clone(&relay)]);
            let (from_relay, to_hub) = (clone(&relay), clone(&hub));
            thread::spawn(move || carry(from_relay, to_hub, &AtomicBool::new(false)));
            carry(hub, relay, &held);
        });
        Self {
            address,
            holding,
            sides,
        }
    }

    /// From now on nothing reaches the relay on this connection, which
    /// stays open.
    fn hold(&self) {
        self.holding.store(true, Ordering::SeqCst);
    }
}

impl Drop for HalfDead {
    fn drop(&mut self) {
        for side in self.sides.lock().unwrap().iter() {
            let _ = side.shutdown(Shutdown::Both);
        }
    }
}

/// Carries what `from` sends to `to` until `from` closes, dropping it
/// while `holding` is set. Neither side is closed here.
fn carry(mut from: TcpStream, mut to: TcpStream, holding: &AtomicBool) {
    let mut buffer = [0; 16_384];
    while let Ok(count @ 1..) = from.read(&mut buffer) {
        if !holding.load(Ordering::SeqCst) && to.write_all(&buffer[..count]).is_err() {
            return;
        }
    }
}

/// HOME-04's Fault part (A2, R7): the on-path proxy holds a linked
/// monitor's connection open and silent toward the relay. The same monitor
/// instance dials again: the relay admits the new connection and closes
/// the old one as "superseded by your own new connection", which ends it.
/// The relay stays linked throughout and never says it lost a link.
#[test]
fn home_04_a_redial_supersedes_the_connection_an_on_path_proxy_holds_open() {
    let home = Isolation::new();
    let mut terminal = start(&home);
    let address = listening(&mut terminal);
    let (laptop, relay) = pair(&mut terminal, address, "laptop");
    let proxy = HalfDead::to(address);
    let through = Dialling {
        address: proxy.address,
        ..relay
    };
    let old = link(through, &laptop, "laptop", 1);
    let other = link(relay, &laptop, "laptop", 2);
    shows(&mut terminal, " Linked with laptop");

    proxy.hold();
    let new = link(relay, &laptop, "laptop", 1);
    assert_eq!(old.ended(), closed(RelayClose::Superseded));
    until(&mut terminal, "still linked", |screen| {
        screen.contains(" Linked with laptop") && !screen.contains("link lost")
    });
    assert_eq!(dials(relay, &key(), 1), closed(RelayClose::NotPaired));

    let left = Link::Ended(Ended::Left(HubClose::Stopped));
    assert_eq!(new.leave(Leave::Close(HubClose::Stopped)), left);
    assert_eq!(other.leave(Leave::Close(HubClose::Stopped)), left);
    shows_under(
        &mut terminal,
        " Listening",
        " link to laptop ended: hub monitor stopped",
        2,
    );
    drop(proxy);
    stop(&mut terminal);
    home.assert_clean();
}

/// HOME-06 at the Relay layer (A7, A9): the relay shows "Link lost,
/// waiting for" its hub only once the last linked monitor's link is lost;
/// one that ends while others remain leaves an event line and the relay
/// linked. A cut closes every connection of the hub home as cut, and the
/// hold refuses every one of its monitors until the relay accepts links.
/// A forget closes every connection as "not paired".
#[test]
fn home_06_a_cut_a_hold_and_a_forget_reach_every_linked_monitor() {
    let home = Isolation::new();
    let mut terminal = start(&home);
    let address = listening(&mut terminal);
    let (laptop, relay) = pair(&mut terminal, address, "laptop");
    let lost = " link to laptop ended: link lost";
    for (left, monitor) in links(relay, &laptop, "laptop", 3).into_iter().enumerate() {
        let dropped = monitor.leave(Leave::Drop);
        assert!(matches!(dropped, Link::Established(_)), "{dropped:?}");
        let status = [
            " Linked with laptop · 2 monitors",
            " Linked with laptop",
            " Link lost, waiting for laptop",
        ];
        shows_under(&mut terminal, status[left], lost, left + 1);
    }

    let linked = links(relay, &laptop, "laptop", 3);
    shows(&mut terminal, " Linked with laptop");
    terminal.send("c").unwrap();
    shows(&mut terminal, " On hold");
    assert_eq!(ended(linked), vec![closed(RelayClose::Cut); 3]);
    for monitor in [1, 2, 4] {
        let refused = dials(relay, &laptop, monitor);
        assert_eq!(refused, closed(RelayClose::OnHold), "{monitor}");
    }
    terminal.send("a").unwrap();
    shows(&mut terminal, " accepting links");

    let linked = links(relay, &laptop, "laptop", 3);
    shows(&mut terminal, " Linked with laptop");
    terminal.send("f").unwrap();
    shows(&mut terminal, "│ > laptop · paired ");
    terminal.send("\r").unwrap();
    shows(&mut terminal, "┌ Forget laptop? ");
    terminal.send("\x1b[C").unwrap();
    shows(&mut terminal, "│   Cancel     [ Forget ]");
    terminal.send("\r").unwrap();
    assert_eq!(ended(linked), vec![closed(RelayClose::NotPaired); 3]);
    let print = laptop.public().fingerprint();
    shows(&mut terminal, &format!(" forgot laptop {print}"));
    assert_eq!(dials(relay, &laptop, 1), closed(RelayClose::NotPaired));
    stop(&mut terminal);
    home.assert_clean();
}

/// HOME-06 at the Relay layer (A7, A8): a new pairing closes every
/// connection of the hub home it replaces as replaced. Its reservation
/// admits every monitor of the newly paired home and nobody else, and
/// while at least one of them is linked the other hub home is refused as
/// busy. Stopping the relay closes every connection as "relay stopping".
#[test]
fn home_06_a_new_pairing_and_a_stop_reach_every_linked_monitor() {
    let home = Isolation::new();
    let mut terminal = start(&home);
    let address = listening(&mut terminal);
    let (laptop, relay) = pair(&mut terminal, address, "laptop");
    let linked = links(relay, &laptop, "laptop", 3);
    shows(&mut terminal, " Linked with laptop");

    let (desktop, _) = pair(&mut terminal, address, "desktop");
    assert_eq!(ended(linked), vec![closed(RelayClose::Replaced); 3]);
    assert_eq!(dials(relay, &laptop, 1), closed(RelayClose::Replaced));
    let mut newly = links(relay, &desktop, "desktop", 2);
    shows(&mut terminal, " Linked with desktop");
    assert_eq!(dials(relay, &laptop, 1), closed(RelayClose::Busy));
    let stopped = newly.remove(0).leave(Leave::Close(HubClose::Stopped));
    assert_eq!(stopped, Link::Ended(Ended::Left(HubClose::Stopped)));
    let left = " a link to desktop ended: hub monitor stopped · 1 monitor still linked";
    shows_under(&mut terminal, " Linked with desktop", left, 1);
    assert_eq!(
        dials(relay, &laptop, 1),
        closed(RelayClose::Busy),
        "one is up"
    );

    newly.push(link(relay, &desktop, "desktop", 1));
    terminal.send("s").unwrap();
    shows(&mut terminal, "┌ Stop the relay? ");
    shows(&mut terminal, "│ desktop is linked by 2 monitors.");
    terminal.send("\x1b[C").unwrap();
    shows(&mut terminal, "│   Cancel     [ Stop ]");
    terminal.send("\r").unwrap();
    assert_eq!(ended(newly), vec![closed(RelayClose::Stopping); 2]);
    assert_eq!(terminal.wait_exit(GENEROUS).unwrap(), 0);
    home.assert_clean();
}

/// The seconds a span the relay's screen gives lasts: `45s`, `3m 07s`,
/// `2h 14m`. None for a span read while it was being drawn.
fn seconds(span: &str) -> Option<u64> {
    let unit = |part: &str| {
        let each = [("s", 1), ("m", 60), ("h", 3600), ("d", 86_400)];
        let (name, seconds) = each.iter().find(|(name, _)| part.ends_with(name))?;
        let count = part.strip_suffix(name)?.parse::<u64>().ok()?;
        Some(count * seconds)
    };
    span.split(' ').map(unit).sum()
}

/// The status bar and the detail row of `screen`.
fn top(screen: &str) -> (&str, &str) {
    let mut rows = screen.lines().map(str::trim_end);
    (rows.next().unwrap_or(""), rows.next().unwrap_or(""))
}

/// Waits until the status bar is `status` and the detail row says the hub
/// home with the key fingerprint `print` is linked from `whence`, a port
/// following when `whence` ends with a colon; how long the row says it has
/// been linked, in seconds.
fn linked_from(terminal: &mut Terminal, status: &str, print: &str, whence: &str) -> u64 {
    let start = format!(" {print} from {whence}");
    let span = |screen: &str| {
        let (bar, detail) = top(screen);
        let rest = detail.strip_prefix(&start).filter(|_| bar == status)?;
        let (port, rest) = rest.split_once(" (unauthenticated) · linked ")?;
        let (span, release) = rest.split_once(" · ")?;
        let whole = port.is_empty() != whence.ends_with(':') && release == "climon2 9.9.9";
        seconds(span).filter(|_| whole)
    };
    let shown = std::cell::Cell::new(None);
    until(terminal, &format!("{status} with {start}"), |screen| {
        shown.set(span(screen));
        shown.get().is_some()
    });
    shown.get().expect("the matched screen showed it")
}

/// Waits until one screen shows every text of `texts` under the status bar
/// `status` and over the key bar of a linked relay, which nothing changes;
/// that screen.
fn linked_screen(terminal: &mut Terminal, status: &str, texts: &[&str]) -> String {
    let matched = std::cell::RefCell::new(String::new());
    let whole = |screen: &str| {
        let mut rows = screen.lines().map(str::trim_end);
        let bars = rows.next() == Some(status) && rows.next_back() == Some(LINKED_KEYS);
        let whole = bars && texts.iter().all(|text| screen.contains(text));
        if whole {
            screen.clone_into(&mut matched.borrow_mut());
        }
        whole
    };
    until(terminal, &format!("{status} with {texts:?}"), whole);
    matched.into_inner()
}

/// Opens the stop box, waits until it reads `lines`, and cancels it, which
/// is the button chosen.
fn asks_to_stop(terminal: &mut Terminal, lines: [&str; 2]) {
    terminal.send("s").unwrap();
    shows(terminal, "┌ Stop the relay? ");
    for line in lines {
        shows(terminal, &format!("│ {line} "));
    }
    shows(terminal, "│ [ Cancel ]     Stop  ");
    terminal.send("\r").unwrap();
    until(terminal, "the stop box closed", |screen| {
        !screen.contains("┌ Stop the relay? ")
    });
}

/// HOME-07 at the Relay layer (V1-V7), with one linked monitor: every text
/// is the one a relay showed before it linked several. The status bar
/// names the hub and counts nothing, the detail row shows the monitor's
/// address with its port, the remembered pane says linked, the event lines
/// and the stop box are those of one link, and the lost link is waited
/// for.
#[test]
fn home_07_one_linked_monitor_reads_as_it_always_did() {
    let home = Isolation::new();
    let mut terminal = start(&home);
    let address = listening(&mut terminal);
    let (laptop, relay) = pair(&mut terminal, address, "laptop");
    let print = laptop.public().fingerprint();
    let monitor = link(relay, &laptop, "laptop", 1);

    let alone = " Linked with laptop";
    linked_from(&mut terminal, alone, &print, "127.0.0.1:");
    let joined = format!(" linked to laptop {print} from 127.0.0.1:");
    let texts = [
        "│0 served · ◇ 0 open · ◆ 0 controlled ",
        "│laptop · linked  ",
        joined.as_str(),
    ];
    let screen = linked_screen(&mut terminal, alone, &texts);
    for counted in ["monitors linked", "· 1 monitor", "linked by"] {
        assert!(!screen.contains(counted), "{counted}:\n{screen}");
    }
    asks_to_stop(
        &mut terminal,
        [
            "laptop is linked.",
            "Sessions keep running, and the link closes.",
        ],
    );

    let dropped = monitor.leave(Leave::Drop);
    assert!(matches!(dropped, Link::Established(_)), "{dropped:?}");
    let lost = " link to laptop ended: link lost";
    shows_under(&mut terminal, " Link lost, waiting for laptop", lost, 1);
    until(&mut terminal, "waiting, with no link counted", |screen| {
        let waiting = screen.contains("│laptop · waiting ");
        waiting && !screen.contains(" a link to ") && !screen.contains("still linked")
    });
    stop(&mut terminal);
    home.assert_clean();
}

/// The key bar while a hub home is linked, by one monitor or by several.
const LINKED_KEYS: &str = " p Pair  c Cut the link  f Forget  s Stop";

/// HOME-07 at the Relay layer (V1-V8, A9), with two linked monitors: the
/// status bar and the remembered pane add the count, the detail row shows
/// the one host both connect from and the span of the monitor linked
/// longest, the second link's event line and the stop box give the count,
/// and the key bar is unchanged. When one ends the relay stays linked,
/// says how many still are, and reads as for one monitor again. It waits
/// for its hub only when the last one ends.
#[test]
fn home_07_two_linked_monitors_are_counted_and_the_last_to_end_is_waited_for() {
    let home = Isolation::new();
    let mut terminal = start(&home);
    let address = listening(&mut terminal);
    let (laptop, relay) = pair(&mut terminal, address, "laptop");
    let print = laptop.public().fingerprint();
    let first = link(relay, &laptop, "laptop", 1);
    let alone = " Linked with laptop";
    // The first has been linked for a while before the second joins, so
    // that a screen that gave the newer link's span would show it.
    let (mut longest, began) = (0, Instant::now());
    while longest < 3 {
        assert!(began.elapsed() < GENEROUS, "linked for {longest}s");
        thread::sleep(LOOK);
        longest = linked_from(&mut terminal, alone, &print, "127.0.0.1:");
    }
    let second = link(relay, &laptop, "laptop", 2);

    let both = " Linked with laptop · 2 monitors";
    let span = linked_from(&mut terminal, both, &print, "127.0.0.1");
    assert!(span >= longest, "{span}s, the longest {longest}s");
    let joined = format!(" linked to laptop {print} from 127.0.0.1:");
    let texts = [
        "│laptop · linked · 2 monitors ",
        joined.as_str(),
        " laptop linked from 127.0.0.1:",
        " (unauthenticated) · 2 monitors linked ",
    ];
    let screen = linked_screen(&mut terminal, both, &texts);
    for told in [
        "0101010101010101",
        "0202020202020202",
        "monitor 1",
        "monitor 2",
    ] {
        assert!(!screen.contains(told), "{told} tells a monitor:\n{screen}");
    }
    asks_to_stop(
        &mut terminal,
        [
            "laptop is linked by 2 monitors.",
            "Sessions keep running, and every link closes.",
        ],
    );

    let stopped = first.leave(Leave::Close(HubClose::Stopped));
    assert_eq!(stopped, Link::Ended(Ended::Left(HubClose::Stopped)));
    let left = " a link to laptop ended: hub monitor stopped · 1 monitor still linked";
    linked_from(&mut terminal, alone, &print, "127.0.0.1:");
    let screen = linked_screen(&mut terminal, alone, &[left, "│laptop · linked  "]);
    assert_eq!(screen.matches(" ended: ").count(), 1, "{screen}");
    assert!(!screen.contains("Link lost"), "{screen}");
    assert!(!screen.contains("· linked · "), "{screen}");
    asks_to_stop(
        &mut terminal,
        [
            "laptop is linked.",
            "Sessions keep running, and the link closes.",
        ],
    );

    let dropped = second.leave(Leave::Drop);
    assert!(matches!(dropped, Link::Established(_)), "{dropped:?}");
    let lost = " link to laptop ended: link lost";
    until(&mut terminal, "waiting for the last one alone", |screen| {
        let waiting = top(screen).0 == " Link lost, waiting for laptop";
        let last = screen.matches(lost).count() == 1;
        waiting && last && !screen.contains(" a link to laptop ended: link lost")
    });
    stop(&mut terminal);
    home.assert_clean();
}

/// HOME-07 at the Relay layer (V1-V8, A9), with eight linked monitors:
/// each link after the first is an event line that says how many are
/// linked, the status bar, the remembered pane and the stop box say 8, and
/// a ninth monitor's refusal says where it dialled from and that 8 are
/// linked. As they end one by one the relay stays linked and counts those
/// still linked, down to one, and "Link lost, waiting for" shows only when
/// the last one ends. No line tells one monitor from another.
#[test]
fn home_07_eight_linked_monitors_are_counted_down_to_the_last() {
    let home = Isolation::new();
    let mut terminal = start(&home);
    let address = listening(&mut terminal);
    let (laptop, relay) = pair(&mut terminal, address, "laptop");
    let print = laptop.public().fingerprint();
    let mut linked = Vec::new();
    for count in 1..=8 {
        linked.push(link(relay, &laptop, "laptop", count));
        let counted = format!(" Linked with laptop · {count} monitors");
        let status = [counted.as_str(), " Linked with laptop"][usize::from(count == 1)];
        let joined = format!(" (unauthenticated) · {count} monitors linked ");
        let line = [joined.as_str(), " linked to laptop "][usize::from(count == 1)];
        shows_under(&mut terminal, status, line, 1);
    }
    let eight = " Linked with laptop · 8 monitors";
    linked_from(&mut terminal, eight, &print, "127.0.0.1");
    assert_eq!(dials(relay, &laptop, 9), closed(RelayClose::Full));
    let texts = [
        "│laptop · linked · 8 monitors ",
        " refused laptop from 127.0.0.1:",
        " (unauthenticated): relay full, 8 monitors linked ",
    ];
    let screen = linked_screen(&mut terminal, eight, &texts);
    assert_eq!(screen.matches(" laptop linked from 127.0.0.1:").count(), 7);
    for each in 1..=9 {
        let instance = format!("{each:02x}").repeat(8);
        assert!(!screen.contains(&instance), "{instance}:\n{screen}");
        let numbered = format!("monitor {each}");
        assert!(!screen.contains(&numbered), "{numbered}:\n{screen}");
    }
    asks_to_stop(
        &mut terminal,
        [
            "laptop is linked by 8 monitors.",
            "Sessions keep running, and every link closes.",
        ],
    );

    for (ended, monitor) in linked.into_iter().enumerate() {
        let still = 7 - ended;
        if still == 0 {
            let dropped = monitor.leave(Leave::Drop);
            assert!(matches!(dropped, Link::Established(_)), "{dropped:?}");
            break;
        }
        let stopped = monitor.leave(Leave::Close(HubClose::Stopped));
        assert_eq!(stopped, Link::Ended(Ended::Left(HubClose::Stopped)));
        let monitors = ["monitors", "monitor"][usize::from(still == 1)];
        let left = format!(
            " a link to laptop ended: hub monitor stopped · {still} {monitors} still linked"
        );
        let counted = format!(" Linked with laptop · {still} monitors");
        let status = [counted.as_str(), " Linked with laptop"][usize::from(still == 1)];
        shows_under(&mut terminal, status, &left, 1);
    }
    let lost = " link to laptop ended: link lost";
    shows_under(&mut terminal, " Link lost, waiting for laptop", lost, 1);
    shows(&mut terminal, "│laptop · waiting ");
    stop(&mut terminal);
    home.assert_clean();
}

/// What the relay's general log in `home` holds.
fn logged(home: &Isolation) -> String {
    let general = home.climon2_home().join("logs/general");
    let logs = fs::read_dir(general).unwrap();
    logs.map(|log| fs::read_to_string(log.unwrap().path()).unwrap())
        .collect()
}

/// Waits until the relay's log in `home` says `text` `count` times, and
/// gives its lines that say `text`.
fn says(home: &Isolation, text: &str, count: usize) -> Vec<String> {
    let began = Instant::now();
    loop {
        let log = logged(home);
        let said: Vec<_> = log.lines().filter(|line| line.contains(text)).collect();
        if said.len() >= count {
            assert_eq!(said.len(), count, "{text:?}:\n{log}");
            return said.into_iter().map(str::to_owned).collect();
        }
        assert!(began.elapsed() < GENEROUS, "{text:?} x{count}:\n{log}");
        thread::sleep(LOOK);
    }
}

/// The record of `log` that is `record` about the monitor `instance`, from
/// that monitor's 8 digits on.
fn of_monitor(log: &[String], instance: u8) -> &str {
    let monitor = format!("monitor=\"{}\"", format!("{instance:02x}").repeat(4));
    let about: Vec<_> = log.iter().filter(|line| line.contains(&monitor)).collect();
    assert_eq!(about.len(), 1, "{monitor}: {log:#?}");
    &about[0][about[0].find(&monitor).unwrap()..]
}

/// HOME-11 at the Relay layer (G1-G4, G7): the relay's log tells its
/// linked monitors apart by the first 8 digits of their monitor instance,
/// which its screen never shows. Each connection leaves one "link up" with
/// the count now linked, one "link ended" with why and the count still
/// linked, and one line of counters. A ninth monitor refused again and
/// again is recorded once for its hub home, and the repeats are told when
/// a monitor of that home links. A cut is one record, followed by one
/// "link ended" for each connection it closed. "Relay link lost" is
/// written only when the last link is lost, and the daily record counts
/// the linked monitors.
#[test]
fn home_11_the_relays_log_tells_its_linked_monitors_apart() {
    let home = Isolation::new();
    let mut terminal = start(&home);
    let address = listening(&mut terminal);
    let (laptop, relay) = pair(&mut terminal, address, "laptop");
    let mut linked = links(relay, &laptop, "laptop", 8);
    shows(&mut terminal, " Linked with laptop · 8 monitors");
    let up = says(&home, "relay link up hub=\"laptop\"", 8);
    for monitor in 1..=8 {
        let counted = format!(" monitors={monitor} fingerprint=");
        assert!(of_monitor(&up, monitor).contains(&counted), "{up:#?}");
    }

    for _ in 0..3 {
        assert_eq!(dials(relay, &laptop, 9), closed(RelayClose::Full));
    }
    let stopped = linked.remove(0).leave(Leave::Close(HubClose::Stopped));
    assert_eq!(stopped, Link::Ended(Ended::Left(HubClose::Stopped)));
    let ended = says(&home, "relay link ended hub=\"laptop\"", 1);
    let why = " why=\"hub monitor stopped\" monitors=7";
    assert!(of_monitor(&ended, 1).ends_with(why), "{ended:#?}");
    linked.push(link(relay, &laptop, "laptop", 9));
    let told = says(&home, "(relay full 2 more times before)\"", 1);
    let joined = "monitor=\"09090909\" event=\"laptop linked from 127.0.0.1:";
    assert!(told[0].contains(joined), "{told:#?}");
    assert!(told[0].contains("· 8 monitors linked ("), "{told:#?}");
    let refused = says(&home, "event=\"refused laptop from 127.0.0.1:", 1);
    assert!(
        refused[0].ends_with("relay full, 8 monitors linked\""),
        "{refused:#?}"
    );

    fs::write(home.home().join("relay-clock"), "86400000").unwrap();
    let daily = says(&home, "relay still running", 1);
    let counted = " links=\"linked to laptop, 8 monitors\" ";
    assert!(daily[0].contains(counted), "{daily:#?}");

    let dropped = linked.remove(0).leave(Leave::Drop);
    assert!(matches!(dropped, Link::Established(_)), "{dropped:?}");
    let ended = says(&home, "relay link ended hub=\"laptop\"", 2);
    let why = " why=\"link lost\" monitors=7";
    assert!(of_monitor(&ended, 2).ends_with(why), "{ended:#?}");

    terminal.send("c").unwrap();
    shows(&mut terminal, " On hold");
    assert_eq!(self::ended(linked), vec![closed(RelayClose::Cut); 7]);
    let cut = says(&home, "ended: cut by the relay's user\"", 1);
    assert!(!cut[0].contains("monitor="), "the hub home's: {cut:#?}");
    let closed_by_it = says(&home, "why=\"cut by the relay's user\"", 7);
    for (still, monitor) in [3, 4, 5, 6, 7, 8, 9].into_iter().rev().enumerate() {
        let counted = format!(" monitors={still}");
        assert!(of_monitor(&closed_by_it, monitor).ends_with(&counted));
    }
    let counters = says(&home, "relay link counters hub=\"laptop\"", 9);
    for monitor in 1..=9 {
        of_monitor(&counters, monitor);
    }

    terminal.send("a").unwrap();
    shows(&mut terminal, " accepting links");
    for (left, monitor) in links(relay, &laptop, "laptop", 2).into_iter().enumerate() {
        let dropped = monitor.leave(Leave::Drop);
        assert!(matches!(dropped, Link::Established(_)), "{dropped:?}");
        says(&home, "why=\"link lost\"", left + 2);
    }
    shows(&mut terminal, " Link lost, waiting for laptop");
    let lost = says(&home, "relay link lost hub=\"laptop\" cause=", 1);
    assert!(!lost[0].contains("monitor="), "the hub home's: {lost:#?}");
    stop(&mut terminal);
    for once in ["event=\"on hold: ", "event=\"accepting links\""] {
        says(&home, once, 1);
    }
    let log = logged(&home);
    assert!(
        !terminal.screen().contains("01010101"),
        "never on the screen"
    );
    assert_eq!(log.matches("relay link up ").count(), 11, "{log}");
    assert_eq!(log.matches("relay link ended ").count(), 11, "{log}");
    home.assert_clean();
}
