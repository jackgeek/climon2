//! A stand-in hub monitor that links with a relay as a paired hub monitor,
//! notes what the relay advertises, opens one stream to one session, takes
//! control of it and reads as the test chooses: with or without granting
//! credit back, and whether it stops reading once the stream has opened,
//! until the test releases it (#514, #550). It is built from the link
//! code's own hub end, so it is honest but for how it reads. Its link runs
//! on a [`LinkClock`], which reads no real time: one that follows the
//! relay's `CLIMON2_RELAY_CLOCK` file moves with the relay's.
use climon2_link::{
    Advertisement, Carrier, Hello, HubClose, HubEnd, HubRecord, HubStream, Next, OpenStream,
    PublicKey, RelayRecord, RelayStream, Revisions, Session, StaticKey, Time, client, drive,
};
use climon2_platform::link_socket::LinkStream;
use std::{
    cell::Cell,
    io,
    net::{SocketAddr, TcpStream},
    thread,
    time::Duration,
};

use crate::stand_in::{LinkClock, Seeded};
use climon2_test_term::{give_up, release_timing};

/// How the stand-in reads the relay: the stream's first credit, whether it
/// grants back each Event's length as it reads it, as a hub monitor does,
/// and whether, once the stream has opened, it stops reading until it is
/// released, as a hub monitor on a link too slow to carry anything would.
#[derive(Clone, Copy)]
pub struct Reading {
    pub credit: u32,
    pub grants: bool,
    pub stalls: bool,
}

/// Reads everything, granting no credit past the stream's first 16 KiB.
pub const STARVING: Reading = Reading {
    credit: 16_384,
    grants: false,
    stalls: false,
};

/// What the stand-in heard: every session the relay advertised, and what
/// the stream said, in order.
pub struct Heard {
    pub advertised: Vec<Session>,
    pub said: Vec<RelayStream>,
}

/// What releases a stand-in that stalls: true once it may read again.
pub type Released = Box<dyn FnMut() -> bool + Send>;

/// Links with the relay at `relay` as the hub monitor whose private key for
/// this pairing is `own` and which pinned the relay's key `relay_key`, on
/// `clock`, opens a stream to `session` once it is advertised, takes
/// control, and reads as `reading` says until the stream ends or is
/// refused; give-up code ends a scenario whose stream never ends. A
/// stand-in that stalls holds its socket's receive buffer to 64 KiB, as a
/// slow network's would be, and once the stream has opened reads nothing
/// until `released` says so. The release-timing suite times, against an
/// archive, from when the stream opened to its end (`lim-11 opened`,
/// `lim-11 ended`).
pub fn read(
    relay: SocketAddr,
    (own, relay_key): ([u8; 32], [u8; 32]),
    session: [u8; 16],
    (reading, clock): (Reading, LinkClock),
    released: Released,
) -> Heard {
    given_up("the stream's end", move || {
        let hello = Hello::new("9.9.9", "stand-in", 1_048_576).unwrap();
        let own = StaticKey::from_private(own);
        let relay_key = PublicKey::from_bytes(relay_key);
        let mut end = HubEnd::dialling(Revisions::published(), own, relay_key, hello);
        let stream = TcpStream::connect(relay).unwrap();
        if reading.stalls {
            receive_buffer(&stream, 65_536);
        }
        let mut advertised = Vec::new();
        let mut said = Vec::new();
        let opened = Cell::new(false);
        let mut ended = false;
        let between = |end: &mut HubEnd| {
            let records = end.records();
            // What the stand-in sends in reply goes out at once.
            let replied = [Next::Wait, Next::Step][usize::from(!records.is_empty())];
            for record in records {
                match record {
                    RelayRecord::Advertisement(Advertisement::Session(listed)) => {
                        let asked = listed.id == session
                            && !advertised.iter().any(|seen: &Session| seen.id == session);
                        advertised.push(listed);
                        if asked {
                            let open = OpenStream {
                                session,
                                generation: 1,
                                credit: reading.credit,
                            };
                            end.send(&HubRecord {
                                stream: 1,
                                record: HubStream::Open(open),
                            })
                            .unwrap();
                        }
                    }
                    RelayRecord::Stream { stream: 1, record } => {
                        if let RelayStream::Opened(_) = record {
                            for request in [open_as_monitor(), take_control()] {
                                end.send(&HubRecord {
                                    stream: 1,
                                    record: request,
                                })
                                .unwrap();
                            }
                            opened.set(true);
                            release_timing::mark("lim-11 opened");
                        }
                        if let (RelayStream::Event(_), true) = (&record, reading.grants) {
                            // Refused once the stream's end, read in the same
                            // step, has crossed it.
                            let length = u32::try_from(record.length()).unwrap();
                            let _ = end.send(&HubRecord {
                                stream: 1,
                                record: HubStream::Credit(length),
                            });
                        }
                        let over =
                            matches!(record, RelayStream::Ended(_) | RelayStream::Refused(_));
                        said.push(record);
                        if over {
                            ended = true;
                            release_timing::mark("lim-11 ended");
                            end.close(HubClose::Disconnected).unwrap();
                            return Ok(Next::Step);
                        }
                    }
                    _ => {}
                }
            }
            Ok(replied)
        };
        let held = reading.stalls.then_some((&opened, released));
        let mut wire = Dialled::new(stream, clock, held);
        drive(&mut end, &mut wire, &mut Seeded::fresh(), between).unwrap();
        assert!(opened.get(), "the stream opened");
        assert!(ended, "the stream ended");
        Heard { advertised, said }
    })
}

/// What `work` gives, on a thread of its own, waited for as give-up code
/// waits.
fn given_up<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (gives, given) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || {
        let _ = gives.send(work());
    });
    give_up::wait_for(what, || {
        given.try_recv().ok().or_else(|| {
            worker
                .is_finished()
                .then(|| panic!("{what}: the stand-in failed"))
        })
    })
}

/// Links with the relay at `relay` as [`read`] does, and gives every
/// session it advertises up to Snapshot complete; then closes the link as
/// disconnected. Give-up code ends a scenario that never completes it.
pub fn snapshot(relay: SocketAddr, own: [u8; 32], relay_key: [u8; 32]) -> Vec<Session> {
    given_up("Snapshot complete", move || {
        snapshotting(relay, own, relay_key)
    })
}

/// [`snapshot`], on the calling thread.
fn snapshotting(relay: SocketAddr, own: [u8; 32], relay_key: [u8; 32]) -> Vec<Session> {
    let hello = Hello::new("9.9.9", "stand-in", 1_048_576).unwrap();
    let own = StaticKey::from_private(own);
    let relay_key = PublicKey::from_bytes(relay_key);
    let mut end = HubEnd::dialling(Revisions::published(), own, relay_key, hello);
    let stream = TcpStream::connect(relay).unwrap();
    let mut advertised = Vec::new();
    let between = |end: &mut HubEnd| {
        for record in end.records() {
            match record {
                RelayRecord::Advertisement(Advertisement::Session(listed)) => {
                    advertised.push(listed);
                }
                RelayRecord::Advertisement(Advertisement::SnapshotComplete) => {
                    end.close(HubClose::Disconnected).unwrap();
                    return Ok(Next::Step);
                }
                _ => {}
            }
        }
        Ok(Next::Wait)
    };
    let mut wire = Dialled::new(stream, LinkClock::default(), None);
    drive(&mut end, &mut wire, &mut Seeded::fresh(), between).unwrap();
    advertised
}

/// The client interface's Open, as a monitor sends it.
fn open_as_monitor() -> HubStream {
    HubStream::Request(client::Request {
        id: 1,
        arguments: client::Arguments::Open(client::Open {
            mode: 1,
            geometry: client::Geometry {
                columns: 0,
                rows: 0,
            },
            required: vec!["daemon-wire-v1".into(), "monitor-v1".into()],
            optional: Vec::new(),
        }),
    })
}

/// The client interface's TakeControl.
fn take_control() -> HubStream {
    HubStream::Request(client::Request {
        id: 2,
        arguments: client::Arguments::TakeControl(1),
    })
}

/// The stand-in's connection, read through the link socket as a hub
/// monitor reads its link. Its link runs on a [`LinkClock`], which reads no
/// real time. While it is held, it reads nothing: from when the stream
/// opened until its release says so.
struct Dialled<'a> {
    stream: LinkStream,
    clock: LinkClock,
    held: Option<(&'a Cell<bool>, Released)>,
}

impl<'a> Dialled<'a> {
    fn new(stream: TcpStream, clock: LinkClock, held: Option<(&'a Cell<bool>, Released)>) -> Self {
        Self {
            stream: stream.into(),
            clock,
            held,
        }
    }

    /// Once the stream has opened, waits until the release says so; from
    /// then on the stand-in reads freely to the end.
    fn hold(&mut self) {
        if !self.held.as_ref().is_some_and(|(opened, _)| opened.get()) {
            return;
        }
        if let Some((_, mut released)) = self.held.take() {
            give_up::wait_for("the stand-in's release", || released().then_some(()));
        }
    }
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
        let wait = self.clock.look(wait);
        self.stream.read(buffer, wait)
    }
}

/// Holds `stream`'s receive buffer to `bytes`, as a slow network's would
/// be, so what the relay sent and the stand-in has not read waits on the
/// relay's side.
#[cfg(unix)]
fn receive_buffer(stream: &TcpStream, bytes: i32) {
    use std::os::fd::AsRawFd;
    // SAFETY: the option is an int, read from `bytes`, whose size is given.
    let set = unsafe {
        libc::setsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVBUF,
            (&raw const bytes).cast(),
            size_of::<i32>() as libc::socklen_t,
        )
    };
    assert_eq!(set, 0, "{}", io::Error::last_os_error());
}

/// Holds `stream`'s receive buffer to `bytes`, as a slow network's would
/// be, so what the relay sent and the stand-in has not read waits on the
/// relay's side.
#[cfg(windows)]
fn receive_buffer(stream: &TcpStream, bytes: i32) {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{SO_RCVBUF, SOL_SOCKET, setsockopt};
    // SAFETY: the option is an int, read from `bytes`, whose size is given.
    let set = unsafe {
        setsockopt(
            stream.as_raw_socket() as usize,
            SOL_SOCKET,
            SO_RCVBUF,
            (&raw const bytes).cast(),
            size_of::<i32>() as i32,
        )
    };
    assert_eq!(set, 0, "{}", io::Error::last_os_error());
}
