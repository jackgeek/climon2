//! #1992: `drive` runs a real end of a link whose byte stream fails to
//! send while the other end's last bytes wait to be read. The other end is
//! real too, stepped by the carrier, so what waits is what a link's end
//! really sends, and the driven end judges it as it judges any bytes.

mod support;
mod wire;

use climon2_link::{
    Carrier, End, Ended, HubClose, HubEnd, Input, Link, Next, RelayClose, RelayEnd, Time, drive,
};
use std::{cell::Cell, collections::VecDeque, io, time::Duration};
use support::Seeded;
use wire::paired;

/// What the other end leaves to read as the driven end's send fails.
enum Last<P> {
    /// What it sends once this has been done to it: its Close.
    Said(fn(&mut P)),
    /// These bytes, which it never sent.
    Forged(Vec<u8>),
}

/// A byte stream to a real other end. Once the link is established, as
/// `linked` says, and `spare` more sends have gone, the next send fails:
/// the other end has left `last` to read and closed the connection.
struct Across<'a, P: End> {
    peer: P,
    randomness: Seeded,
    now: Duration,
    arrived: VecDeque<u8>,
    linked: &'a Cell<bool>,
    spare: usize,
    last: Option<Last<P>>,
    failed: bool,
    /// How many sends were asked for once one had failed.
    sends_after: usize,
    /// The waits of the receives asked for once a send had failed.
    waits_after: Vec<Option<Duration>>,
}

impl<'a, P: End> Across<'a, P> {
    fn new(peer: P, linked: &'a Cell<bool>, spare: usize, last: Last<P>) -> Self {
        Self {
            peer,
            randomness: Seeded::new(2),
            now: Duration::ZERO,
            arrived: VecDeque::new(),
            linked,
            spare,
            last: Some(last),
            failed: false,
            sends_after: 0,
            waits_after: Vec::new(),
        }
    }

    /// Steps the other end and keeps what it sends for the driven end.
    fn hear(&mut self, input: Input<'_>) {
        let time = Time::since_start(self.now);
        let output = self.peer.step(time, input, &mut self.randomness);
        self.arrived.extend(output.bytes);
    }

    /// The other end leaves its last bytes and closes the connection.
    fn fail(&mut self) {
        match self.last.take().expect("the byte stream fails once") {
            Last::Said(say) => {
                say(&mut self.peer);
                self.hear(Input::Tick);
            }
            Last::Forged(bytes) => self.arrived.extend(bytes),
        }
        self.failed = true;
    }
}

impl<P: End> Carrier for Across<'_, P> {
    fn now(&mut self) -> Time {
        Time::since_start(self.now)
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.failed {
            self.sends_after += 1;
        } else if self.linked.get() && self.spare == 0 {
            self.fail();
        } else {
            self.spare -= usize::from(self.linked.get());
            self.hear(Input::Bytes(bytes));
            return Ok(());
        }
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        if self.failed {
            self.waits_after.push(wait);
        } else if self.arrived.is_empty() {
            self.hear(Input::Tick);
        }
        let count = self.arrived.len().min(buffer.len());
        if count == 0 {
            // Nothing came: the driven end's deadline arrives.
            self.now += wait.expect("an end that waits has a deadline");
            return Err(io::ErrorKind::TimedOut.into());
        }
        for (byte, arrived) in buffer.iter_mut().zip(self.arrived.drain(..count)) {
            *byte = arrived;
        }
        Ok(count)
    }
}

/// Drives the hub monitor's end of a pairing until it ends. Once it is
/// linked, its next send fails with `last` left to read.
fn hub_after(last: Last<RelayEnd>) -> (HubEnd, usize, Vec<Option<Duration>>) {
    let (mut hub, relay) = paired();
    let linked = Cell::new(false);
    let mut across = Across::new(relay, &linked, 0, last);
    drive(&mut hub, &mut across, &mut Seeded::new(1), |hub| {
        linked.set(matches!(hub.link(), Link::Established(_)));
        Ok(Next::Wait)
    })
    .unwrap();
    (hub, across.sends_after, across.waits_after)
}

const NO_WAIT: Option<Duration> = Some(Duration::ZERO);

/// The relay sent its Close and closed the connection, and the hub
/// monitor's next send, a keepalive, fails before it has read that. The
/// link ends for the reason the relay gave, not as lost, with one read
/// that waits for nothing, and nothing more is sent.
#[test]
fn a_hub_monitor_whose_send_fails_reads_the_relays_close() {
    let cut = |relay: &mut RelayEnd| relay.close(RelayClose::Cut).unwrap();
    let (hub, sends, waits) = hub_after(Last::Said(cut));
    assert_eq!(*hub.link(), Link::Ended(Ended::Closed(RelayClose::Cut)));
    assert_eq!(sends, 0);
    assert_eq!(waits, [NO_WAIT]);
}

/// The same for the relay's end, whose first send once it is linked is
/// its Hello: the hub monitor's Close is read.
#[test]
fn a_relay_whose_send_fails_reads_the_hub_monitors_close() {
    let (hub, mut relay) = paired();
    let linked = Cell::new(false);
    let leave = |hub: &mut HubEnd| hub.close(HubClose::Forgotten).unwrap();
    let mut across = Across::new(hub, &linked, 1, Last::Said(leave));
    drive(&mut relay, &mut across, &mut Seeded::new(2), |relay| {
        linked.set(matches!(relay.link(), Link::Established(_)));
        Ok(Next::Wait)
    })
    .unwrap();
    assert_eq!(
        *relay.link(),
        Link::Ended(Ended::Closed(HubClose::Forgotten))
    );
    assert_eq!(across.sends_after, 0);
}

/// Bytes the other end never sent are judged as any bytes are, and none
/// ends the link as closed by the relay: a Close in the clear is no unit
/// and breaks the protocol, a unit that does not authenticate loses the
/// link, and so does a connection that left nothing. The hub monitor's
/// answer to a broken protocol, its own Close, is not sent either.
#[test]
fn what_is_read_after_a_failed_send_must_authenticate() {
    let close_in_the_clear = vec![0x00, 0x03, 0x02, 0x00, 0x01];
    let unit = [vec![0x00, 0x15], vec![7; 21]].concat();
    let violation = Ended::Left(HubClose::ProtocolViolation);
    let cases = [
        (close_in_the_clear, violation),
        (unit, Ended::Lost),
        (Vec::new(), Ended::Lost),
    ];
    for (forged, ended) in cases {
        let (hub, sends, _) = hub_after(Last::Forged(forged));
        assert_eq!(*hub.link(), Link::Ended(ended));
        assert_eq!(sends, 0);
    }
}
