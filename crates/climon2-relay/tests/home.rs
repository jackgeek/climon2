//! #708 (spec #705): several monitors of one hub home, at the Relay layer.
//! HOME-04 and HOME-06: the relay executable in a real terminal, with a
//! stand-in hub monitor made from the link code for each linked monitor,
//! each stating a monitor instance of its own. Expectations come from the
//! relay admission resolution (#684, A2-A9) and the link revision 1
//! resolution (#687, R5-R7). A relay restarting for an upgrade is proven
//! over real links in the relay's unit tests, and for one monitor by the
//! upgrade scenarios. HOME-04's Fault part has an on-path proxy of this
//! file's own between one stand-in and the relay.

use climon2_link::{
    Ended, Hello, HubClose, HubEnd, Introduction, Link, MonitorInstance, Next, PairingRun, Pin,
    PublicKey, RelayClose, Revisions, StaticKey,
};
use climon2_platform::link_socket::{self, LinkStream};
use climon2_test_term::{Isolation, Terminal};
use std::{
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

/// The relay in a terminal of 30 rows by 200, in `home`'s climon2 home.
fn start(home: &Isolation) -> Terminal {
    let mut relay = home.command(RELAY);
    relay.args(["--listen", "127.0.0.1:0"]);
    home.terminal(relay, 30, 200)
}

/// The address the detail row of a whole listening screen shows.
fn shown_address(screen: &str) -> Option<SocketAddr> {
    let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
    let whole = rows.first() == Some(&" Listening") && rows.last() == Some(&KEYS);
    let detail = rows.get(1).filter(|_| whole)?;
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
    let print = laptop.public().fingerprint();
    shows(
        &mut terminal,
        &format!(" refused laptop {print}: relay full"),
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
    let left = " link to laptop ended: hub monitor stopped";
    shows_under(&mut terminal, " Linked with laptop", left, 1);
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
    let screen = terminal.screen();
    assert!(screen.contains(" Linked with laptop"), "{screen}");
    assert!(!screen.contains("link lost"), "{screen}");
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
        let status = [" Linked with laptop", " Link lost, waiting for laptop"];
        shows_under(
            &mut terminal,
            status[usize::from(left == 2)],
            lost,
            left + 1,
        );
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
    let left = " link to desktop ended: hub monitor stopped";
    shows_under(&mut terminal, " Linked with desktop", left, 1);
    assert_eq!(
        dials(relay, &laptop, 1),
        closed(RelayClose::Busy),
        "one is up"
    );

    newly.push(link(relay, &desktop, "desktop", 1));
    terminal.send("s").unwrap();
    shows(&mut terminal, "┌ Stop the relay? ");
    shows(&mut terminal, "│ desktop is linked.");
    terminal.send("\x1b[C").unwrap();
    shows(&mut terminal, "│   Cancel     [ Stop ]");
    terminal.send("\r").unwrap();
    assert_eq!(ended(newly), vec![closed(RelayClose::Stopping); 2]);
    assert_eq!(terminal.wait_exit(GENEROUS).unwrap(), 0);
    home.assert_clean();
}
