//! A stand-in hub monitor that links with a relay as a paired hub monitor,
//! notes what the relay advertises, opens one stream to one session, takes
//! control of it and reads at a pace the test chooses: with or without
//! granting credit back, and at most so many bytes a second (#514, #550).
//! It is built from the link code's own hub end, so it is honest but for
//! how it reads.
use climon2_link::{
    Advertisement, Carrier, Hello, HubClose, HubEnd, HubRecord, HubStream, Next, OpenStream,
    PublicKey, RelayRecord, RelayStream, Revisions, Session, StaticKey, Time, client, drive,
};
use climon2_platform::link_socket::LinkStream;
use std::{
    io,
    net::{SocketAddr, TcpStream},
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};

use crate::stand_in::{LinkClock, Seeded};
use climon2_test_term::give_up;

/// How the stand-in reads the relay: the stream's first credit, whether it
/// grants back each Event's length as it reads it, as a hub monitor does,
/// and at most how many bytes a second it reads.
#[derive(Clone, Copy)]
pub struct Reading {
    pub credit: u32,
    pub grants: bool,
    pub rate: Option<u32>,
}

/// Reads everything, granting no credit past the stream's first 16 KiB.
pub const STARVING: Reading = Reading {
    credit: 16_384,
    grants: false,
    rate: None,
};

/// What the stand-in heard: every session the relay advertised, what the
/// stream said, in order, and how long after it opened its end came.
pub struct Heard {
    pub advertised: Vec<Session>,
    pub said: Vec<RelayStream>,
    pub after: Duration,
    /// When each record the stream said arrived, after it opened, and how
    /// many bytes it was.
    pub arrived: Vec<(Duration, usize)>,
}

/// Links with the relay at `relay` as the hub monitor whose private key for
/// this pairing is `own` and which pinned the relay's key `relay_key`,
/// opens a stream to `session` once it is advertised, takes control, and
/// reads as `reading` says until the stream ends or is refused; give-up
/// code ends a scenario whose stream never ends. A stand-in that reads at
/// a rate holds its socket's receive buffer to 64 KiB, as a slow network's
/// would be.
pub fn read(
    relay: SocketAddr,
    own: [u8; 32],
    relay_key: [u8; 32],
    session: [u8; 16],
    reading: Reading,
) -> Heard {
    given_up("the stream's end", move || {
        let hello = Hello::new("9.9.9", "stand-in", 1_048_576).unwrap();
        let own = StaticKey::from_private(own);
        let relay_key = PublicKey::from_bytes(relay_key);
        let mut end = HubEnd::dialling(Revisions::published(), own, relay_key, hello);
        let stream = TcpStream::connect(relay).unwrap();
        if reading.rate.is_some() {
            receive_buffer(&stream, 65_536);
        }
        let pace = Paced::default();
        let mut advertised = Vec::new();
        let mut said = Vec::new();
        let mut opened: Option<Duration> = None;
        let mut ended = None;
        let mut arrived = Vec::new();
        let between = |end: &mut HubEnd| {
            let now = pace.running();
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
                            opened = Some(now);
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
                        let since = opened.map_or(Duration::ZERO, |opened| now - opened);
                        arrived.push((since, record.length()));
                        said.push(record);
                        if over {
                            ended = Some(now);
                            end.close(HubClose::Disconnected).unwrap();
                            return Ok(Next::Step);
                        }
                    }
                    _ => {}
                }
            }
            Ok(replied)
        };
        let paced = reading.rate.map(|rate| (pace.clone(), rate));
        let mut wire = Dialled::new(stream, paced);
        drive(&mut end, &mut wire, &mut Seeded::fresh(), between).unwrap();
        let ended = ended.expect("the stream ended");
        let after = ended - opened.expect("the stream opened");
        Heard {
            advertised,
            said,
            after,
            arrived,
        }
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
    let mut wire = Dialled::new(stream, None);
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
/// real time; given a rate, it reads at most that many bytes a second of
/// its [`Paced`] clock.
struct Dialled {
    stream: LinkStream,
    clock: LinkClock,
    paced: Option<(Paced, u32)>,
    read: u64,
}

impl Dialled {
    fn new(stream: TcpStream, paced: Option<(Paced, u32)>) -> Self {
        Self {
            stream: stream.into(),
            clock: LinkClock::default(),
            paced,
            read: 0,
        }
    }

    /// How many bytes the rate allows now, at most `most`.
    fn allowed(&self, most: usize) -> usize {
        let Some((pace, rate)) = &self.paced else {
            return most;
        };
        let rate = *rate;
        let since = pace.running();
        let earned = (since.as_secs_f64() * f64::from(rate)) as u64;
        usize::try_from(earned.saturating_sub(self.read)).map_or(most, |left| left.min(most))
    }
}

impl Carrier for Dialled {
    fn now(&mut self) -> Time {
        self.clock.now()
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        let wait = self.clock.look(wait);
        let allowed = self.allowed(buffer.len());
        if allowed == 0 {
            // The rate's pace, in real time.
            thread::sleep(wait.min(Duration::from_millis(5)));
            return Err(io::Error::new(io::ErrorKind::TimedOut, "not read yet"));
        }
        match self.stream.read(&mut buffer[..allowed], wait) {
            Ok(read) => {
                self.read += read as u64;
                Ok(read)
            }
            other => other,
        }
    }
}

/// A reading stand-in's pace and its stream's timing: real time since its
/// first reading. Its link runs on a [`LinkClock`], which reads none, but
/// the Windows LIM-11 scenarios that read at a rate, and time the relay's
/// end of a stream, face a relay on real time; they move to the relay's
/// hook clock with that scenario (#1798, what remains).
#[derive(Clone, Default)]
struct Paced(Arc<OnceLock<Instant>>);

impl Paced {
    /// How long this clock has run.
    fn running(&self) -> Duration {
        self.0.get_or_init(Instant::now).elapsed()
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
