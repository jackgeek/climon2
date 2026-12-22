//! A hub monitor that reads slowly (LIM-13): a loopback forwarder the hub
//! monitor dials in place of the relay. It carries the hub monitor's bytes
//! to the relay at once, and the relay's to the hub monitor at a fixed rate,
//! so the relay's socket takes its bytes no faster than that.

use crate::workload::due;
use std::{
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// The time the forwarder paces the relay's bytes on, and where it rests
/// while its bucket is empty.
pub trait Clock: Clone + Send + 'static {
    /// The time now, counted from any fixed moment.
    fn now(&self) -> Duration;
    /// Lets `period` pass.
    fn rest(&self, period: Duration);
}

/// The process's clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct System;

impl Clock for System {
    fn now(&self) -> Duration {
        climon2_platform::clock::monotonic()
    }

    fn rest(&self, period: Duration) {
        thread::sleep(period);
    }
}

/// A token bucket: `rate` bytes a second, holding at most a tenth of a
/// second's worth, so a link that was idle sends no burst.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pace {
    rate: u32,
    /// Bytes earned since the start, as of the last take.
    earned: u64,
    tokens: u64,
}

impl Pace {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            earned: 0,
            tokens: 0,
        }
    }

    /// How many of `wanted` bytes may go `elapsed` after the start; they
    /// are taken from the bucket.
    pub fn take(&mut self, elapsed: Duration, wanted: u64) -> u64 {
        let earned = due(self.rate, elapsed);
        let burst = u64::from(self.rate / 10).max(1);
        self.tokens = (self.tokens + earned.saturating_sub(self.earned)).min(burst);
        self.earned = earned.max(self.earned);
        let taken = wanted.min(self.tokens);
        self.tokens -= taken;
        taken
    }
}

/// The forwarder, listening on loopback until dropped.
pub struct Forwarder {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    /// The relay's bytes carried to the hub monitor, over every connection.
    carried: Arc<AtomicU64>,
    accepting: Option<JoinHandle<()>>,
}

impl Forwarder {
    /// Forwards each connection to `relay`, carrying the relay's bytes at
    /// `rate` bytes a second.
    pub fn start(relay: SocketAddr, rate: u32) -> io::Result<Self> {
        Self::start_on(relay, rate, System)
    }

    /// [`Forwarder::start`], pacing on `clock`.
    pub fn start_on(relay: SocketAddr, rate: u32, clock: impl Clock) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let carried = Arc::new(AtomicU64::new(0));
        let (stopping, counted) = (stop.clone(), carried.clone());
        let accepting =
            thread::spawn(move || accept(&listener, relay, (rate, clock), &stopping, &counted));
        Ok(Self {
            address,
            stop,
            carried,
            accepting: Some(accepting),
        })
    }

    /// The relay's bytes carried to the hub monitor so far.
    pub fn carried(&self) -> u64 {
        self.carried.load(Ordering::Relaxed)
    }

    /// The address the hub monitor dials.
    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for Forwarder {
    /// Stops accepting; a connection still open ends with either end.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.address);
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
    }
}

/// Joins each hub monitor that dials `listener` to `relay`, the relay's
/// bytes going at `pace`'s rate on its clock, until `stopping` is set.
fn accept(
    listener: &TcpListener,
    relay: SocketAddr,
    (rate, clock): (u32, impl Clock),
    stopping: &AtomicBool,
    counted: &Arc<AtomicU64>,
) {
    for hub in listener.incoming() {
        if stopping.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(hub) = hub {
            let (counted, clock) = (counted.clone(), clock.clone());
            thread::spawn(move || carry(hub, relay, (rate, &clock), &counted));
        }
    }
}

/// One hub monitor connection, joined to a new one to `relay`, until
/// either end closes; the relay's bytes go at `pace`'s rate on its clock.
fn carry(
    hub: TcpStream,
    relay: SocketAddr,
    pace: (u32, &impl Clock),
    carried: &AtomicU64,
) -> io::Result<()> {
    let relay = TcpStream::connect(relay)?;
    let (hub_in, relay_out) = (hub.try_clone()?, relay.try_clone()?);
    let upstream = thread::spawn(move || copy(hub_in, relay_out));
    let _ = paced(&relay, &hub, pace, carried);
    let _ = hub.shutdown(Shutdown::Both);
    let _ = relay.shutdown(Shutdown::Both);
    let _ = upstream.join();
    Ok(())
}

fn copy(mut from: TcpStream, mut to: TcpStream) -> io::Result<u64> {
    let copied = io::copy(&mut from, &mut to);
    let _ = from.shutdown(Shutdown::Both);
    let _ = to.shutdown(Shutdown::Both);
    copied
}

/// Copies `from` to `to` at `rate` bytes a second on `clock` until `from`
/// ends.
fn paced(
    mut from: &TcpStream,
    mut to: &TcpStream,
    (rate, clock): (u32, &impl Clock),
    carried: &AtomicU64,
) -> io::Result<()> {
    let start = clock.now();
    let mut pace = Pace::new(rate);
    let mut buffer = [u8::default(); 16_384];
    loop {
        let allowed = allowance(&mut pace, (clock, start), buffer.len());
        let read = from.read(&mut buffer[..allowed])?;
        if read == 0 {
            return Ok(());
        }
        carried.fetch_add(read as u64, Ordering::Relaxed);
        to.write_all(&buffer[..read])?;
        // What was allowed but not read goes back.
        pace.tokens += (allowed - read) as u64;
    }
}

/// How many of `wanted` bytes `pace` lets go, resting on `clock` until it
/// lets some go; `start` is when the pace began on that clock.
fn allowance(pace: &mut Pace, (clock, start): (&impl Clock, Duration), wanted: usize) -> usize {
    loop {
        let elapsed = clock.now().saturating_sub(start);
        let allowed = pace.take(elapsed, wanted as u64) as usize;
        if allowed > 0 {
            return allowed;
        }
        clock.rest(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At 1000 bytes a second the bucket earns a byte a millisecond, holds
    /// at most 100, and gives no more than is wanted or earned.
    #[test]
    fn the_pace_gives_what_its_rate_has_earned_up_to_a_tenth_of_a_second() {
        let ms = Duration::from_millis;
        let mut pace = Pace::new(1000);
        assert_eq!(pace.take(ms(0), 50), 0);
        assert_eq!(pace.take(ms(30), 50), 30);
        assert_eq!(pace.take(ms(50), 5), 5);
        assert_eq!(pace.take(ms(50), 50), 15);
        assert_eq!(
            pace.take(ms(10_000), 1_000),
            100,
            "an idle link earns no burst"
        );
        assert_eq!(pace.take(ms(10_000), 1_000), 0);
        assert_eq!(pace.take(ms(9_000), 1_000), 0, "time never runs back");
        assert_eq!(pace.take(ms(10_040), 1_000), 40);
        assert_eq!(
            Pace::new(5).take(ms(1_000), 9),
            1,
            "a slow rate holds a byte"
        );
    }

    /// A clock that moves only as far as the forwarder rests on it.
    #[derive(Clone, Default)]
    struct Rested(Arc<AtomicU64>);

    impl Clock for Rested {
        fn now(&self) -> Duration {
            Duration::from_micros(self.0.load(Ordering::SeqCst))
        }

        fn rest(&self, period: Duration) {
            let micros = u64::try_from(period.as_micros()).unwrap();
            self.0.fetch_add(micros, Ordering::SeqCst);
        }
    }

    /// An empty bucket rests on the clock, a pause at a time, until it lets
    /// at least one byte go, and lets go as soon as it can.
    #[test]
    fn an_empty_bucket_rests_until_it_lets_a_byte_go() {
        let clock = Rested::default();
        let mut pace = Pace::new(200);
        assert_eq!(allowance(&mut pace, (&clock, Duration::ZERO), 100), 1);
        assert_eq!(clock.now(), Duration::from_millis(5));
    }

    /// The forwarder joins each connection to the relay's address: the hub
    /// monitor's bytes arrive whole, and the relay's come back, paced.
    #[test]
    fn the_forwarder_carries_both_ways_and_paces_the_relays_bytes() {
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let clock = Rested::default();
        let address = relay.local_addr().unwrap();
        let forwarder = Forwarder::start_on(address, 20_000, clock.clone()).unwrap();
        let mut hub = TcpStream::connect(forwarder.address()).unwrap();
        let (mut accepted, _) = relay.accept().unwrap();
        hub.write_all(b"hello").unwrap();
        let mut said = [0; 5];
        accepted.read_exact(&mut said).unwrap();
        assert_eq!(&said, b"hello");
        let started = clock.now();
        accepted.write_all(&[7; 6_000]).unwrap();
        let mut heard = vec![0; 6_000];
        hub.read_exact(&mut heard).unwrap();
        assert!(heard.iter().all(|&byte| byte == 7));
        assert_eq!(forwarder.carried(), 6_000, "only the relay's bytes count");
        let took = clock.now() - started;
        assert!(took >= Duration::from_millis(150), "{took:?}");
        drop(accepted);
        assert_eq!(
            hub.read(&mut said).unwrap(),
            0,
            "the relay's close is carried"
        );
        drop(forwarder);
    }
}
