//! A hub monitor that reads slowly (LLIM-07): a loopback forwarder the hub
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
    time::{Duration, Instant},
};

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
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let carried = Arc::new(AtomicU64::new(0));
        let (stopping, counted) = (stop.clone(), carried.clone());
        let accepting = thread::spawn(move || {
            for hub in listener.incoming() {
                if stopping.load(Ordering::Relaxed) {
                    return;
                }
                if let Ok(hub) = hub {
                    let counted = counted.clone();
                    thread::spawn(move || carry(hub, relay, rate, &counted));
                }
            }
        });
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

/// One hub monitor connection, joined to a new one to `relay`, until
/// either end closes.
fn carry(hub: TcpStream, relay: SocketAddr, rate: u32, carried: &AtomicU64) -> io::Result<()> {
    let relay = TcpStream::connect(relay)?;
    let (hub_in, relay_out) = (hub.try_clone()?, relay.try_clone()?);
    let upstream = thread::spawn(move || copy(hub_in, relay_out));
    let _ = paced(&relay, &hub, rate, carried);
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

/// Copies `from` to `to` at `rate` bytes a second until `from` ends.
fn paced(
    mut from: &TcpStream,
    mut to: &TcpStream,
    rate: u32,
    carried: &AtomicU64,
) -> io::Result<()> {
    let start = Instant::now();
    let mut pace = Pace::new(rate);
    let mut buffer = [0; 16_384];
    loop {
        let allowed = pace.take(start.elapsed(), buffer.len() as u64) as usize;
        if allowed == 0 {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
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

    /// The forwarder joins each connection to the relay's address: the hub
    /// monitor's bytes arrive whole, and the relay's come back, paced.
    #[test]
    fn the_forwarder_carries_both_ways_and_paces_the_relays_bytes() {
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let forwarder = Forwarder::start(relay.local_addr().unwrap(), 20_000).unwrap();
        let mut hub = TcpStream::connect(forwarder.address()).unwrap();
        let (mut accepted, _) = relay.accept().unwrap();
        hub.write_all(b"hello").unwrap();
        let mut said = [0; 5];
        accepted.read_exact(&mut said).unwrap();
        assert_eq!(&said, b"hello");
        let started = Instant::now();
        accepted.write_all(&[7; 6_000]).unwrap();
        let mut heard = vec![0; 6_000];
        hub.read_exact(&mut heard).unwrap();
        assert!(heard.iter().all(|&byte| byte == 7));
        assert_eq!(forwarder.carried(), 6_000, "only the relay's bytes count");
        let took = started.elapsed();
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
