//! #501: `drive` runs one end over a caller's byte stream and clock. These
//! tests give it a scripted end and a scripted carrier, so they see exactly
//! what the end was handed, what was sent and how long each wait lasted.

mod support;

use climon2_link::{Carrier, End, Input, Next, Output, Randomness, Time, drive};
use std::{collections::VecDeque, io, time::Duration};
use support::Seeded;

fn at(seconds: u64) -> Time {
    Time::since_start(Duration::from_secs(seconds))
}

/// What a scripted end was handed at one step.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Tick,
    Bytes(Vec<u8>),
    Closed,
}

/// An end that answers each step with the next output of its script.
struct Scripted {
    outputs: VecDeque<Output>,
    seen: Vec<(Time, Seen)>,
}

impl Scripted {
    fn new(outputs: impl IntoIterator<Item = Output>) -> Self {
        Self {
            outputs: outputs.into_iter().collect(),
            seen: Vec::new(),
        }
    }
}

impl End for Scripted {
    fn step(&mut self, now: Time, input: Input<'_>, _: &mut dyn Randomness) -> Output {
        let seen = match input {
            Input::Tick => Seen::Tick,
            Input::Bytes(bytes) => Seen::Bytes(bytes.to_vec()),
            Input::Closed => Seen::Closed,
        };
        self.seen.push((now, seen));
        self.outputs
            .pop_front()
            .expect("the script has a step left")
    }
}

/// A carrier whose clock and arrivals come from a script.
#[derive(Default)]
struct Line {
    times: VecDeque<Time>,
    arrivals: VecDeque<io::Result<Vec<u8>>>,
    sends_fail: bool,
    /// How many sends were asked for, failed ones too.
    sends: usize,
    sent: Vec<Vec<u8>>,
    waits: Vec<Option<Duration>>,
}

impl Line {
    fn new(times: impl IntoIterator<Item = Time>) -> Self {
        Self {
            times: times.into_iter().collect(),
            ..Self::default()
        }
    }

    fn arriving(mut self, arrivals: impl IntoIterator<Item = io::Result<Vec<u8>>>) -> Self {
        self.arrivals = arrivals.into_iter().collect();
        self
    }
}

impl Carrier for Line {
    fn now(&mut self) -> Time {
        self.times
            .pop_front()
            .expect("the clock has a reading left")
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.sends += 1;
        if self.sends_fail {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.sent.push(bytes.to_vec());
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        self.waits.push(wait);
        let bytes = self.arrivals.pop_front().expect("an arrival is scripted")?;
        buffer[..bytes.len()].copy_from_slice(&bytes);
        Ok(bytes.len())
    }
}

fn output(bytes: &[u8], deadline: Option<Time>) -> Output {
    Output {
        bytes: bytes.to_vec(),
        close: false,
        deadline,
    }
}

fn closing(bytes: &[u8]) -> Output {
    Output {
        bytes: bytes.to_vec(),
        close: true,
        deadline: None,
    }
}

fn run(end: &mut Scripted, line: &mut Line) {
    let between = |_: &mut Scripted| Ok(Next::Wait);
    drive(end, line, &mut Seeded::new(1), between).unwrap();
}

#[test]
fn the_end_starts_with_a_tick_and_its_bytes_are_sent_before_the_wait() {
    let mut end = Scripted::new([output(b"ab", Some(at(10))), closing(b"cd")]);
    let mut line = Line::new([at(0), at(10)]).arriving([Err(io::ErrorKind::TimedOut.into())]);
    run(&mut end, &mut line);
    assert_eq!(end.seen, [(at(0), Seen::Tick), (at(10), Seen::Tick)]);
    assert_eq!(line.sent, [b"ab".to_vec(), b"cd".to_vec()]);
    assert_eq!(line.waits, [Some(Duration::from_secs(10))]);
}

#[test]
fn a_wait_lasts_only_until_the_deadline_and_no_wait_has_no_limit() {
    let mut end = Scripted::new([output(b"", Some(at(10))), output(b"", None), closing(b"")]);
    let mut line =
        Line::new([at(3), at(4), at(5)]).arriving([Ok(b"x".to_vec()), Ok(b"y".to_vec())]);
    run(&mut end, &mut line);
    assert_eq!(line.waits, [Some(Duration::from_secs(7)), None]);
    assert!(line.sent.is_empty(), "nothing empty is sent");
}

#[test]
fn bytes_that_arrive_are_handed_over_and_the_end_of_the_stream_is_a_close() {
    let mut end = Scripted::new([output(b"", None), output(b"", None), closing(b"")]);
    let mut line = Line::new([at(0), at(1), at(2)]).arriving([Ok(b"xyz".to_vec()), Ok(Vec::new())]);
    run(&mut end, &mut line);
    assert_eq!(
        end.seen,
        [
            (at(0), Seen::Tick),
            (at(1), Seen::Bytes(b"xyz".to_vec())),
            (at(2), Seen::Closed)
        ]
    );
}

#[test]
fn a_failed_receive_is_a_close_and_a_timed_out_one_a_tick() {
    let mut end = Scripted::new([output(b"", None), output(b"", None), closing(b"")]);
    let mut line = Line::new([at(0), at(1), at(2)]).arriving([
        Err(io::ErrorKind::TimedOut.into()),
        Err(io::ErrorKind::ConnectionReset.into()),
        Err(io::ErrorKind::ConnectionReset.into()),
    ]);
    run(&mut end, &mut line);
    let seen: Vec<_> = end.seen.into_iter().map(|(_, seen)| seen).collect();
    assert_eq!(seen, [Seen::Tick, Seen::Tick, Seen::Closed]);
    assert_eq!(line.waits, [None, None, Some(Duration::ZERO)]);
}

#[test]
fn a_deadline_already_reached_steps_the_end_at_once() {
    let mut end = Scripted::new([output(b"", Some(at(5))), closing(b"")]);
    let mut line = Line::new([at(5), at(6)]);
    run(&mut end, &mut line);
    assert_eq!(end.seen, [(at(5), Seen::Tick), (at(6), Seen::Tick)]);
    assert!(line.waits.is_empty());
    let mut end = Scripted::new([output(b"", Some(at(5))), closing(b"")]);
    let mut line = Line::new([at(7), at(8)]);
    run(&mut end, &mut line);
    assert!(line.waits.is_empty(), "a deadline passed is reached");
}

fn timed_out() -> io::Result<Vec<u8>> {
    Err(io::ErrorKind::TimedOut.into())
}

/// What the end was handed, without the times.
fn handed(end: Scripted) -> Vec<Seen> {
    end.seen.into_iter().map(|(_, seen)| seen).collect()
}

/// A wait that takes only what had already arrived.
const NO_WAIT: Option<Duration> = Some(Duration::ZERO);

/// #1992: the other end sent its Close and closed the connection, and this
/// end's send fails before it has read that. The end sees the bytes that
/// had arrived, then the close, and no read waits.
#[test]
fn a_failed_send_hands_over_what_had_arrived_before_the_close() {
    let mut end = Scripted::new([
        output(b"ab", Some(at(10))),
        output(b"", Some(at(10))),
        closing(b""),
    ]);
    let mut line = Line::new([at(0), at(1), at(2)]).arriving([Ok(b"close".to_vec()), timed_out()]);
    line.sends_fail = true;
    run(&mut end, &mut line);
    assert_eq!(
        end.seen,
        [
            (at(0), Seen::Tick),
            (at(1), Seen::Bytes(b"close".to_vec())),
            (at(2), Seen::Closed)
        ]
    );
    assert_eq!(line.waits, [NO_WAIT, NO_WAIT]);
}

/// An end that what had arrived brings to its close ends the run there:
/// nothing more is read.
#[test]
fn an_end_that_closes_on_what_had_arrived_ends_the_run() {
    let mut end = Scripted::new([output(b"ab", None), closing(b"")]);
    let mut line = Line::new([at(0), at(1)]).arriving([Ok(b"close".to_vec())]);
    line.sends_fail = true;
    run(&mut end, &mut line);
    assert_eq!(handed(end), [Seen::Tick, Seen::Bytes(b"close".to_vec())]);
    assert_eq!(line.waits, [NO_WAIT]);
}

#[test]
fn a_failed_send_with_nothing_arrived_closes_the_stream_for_the_end() {
    for nothing in [
        timed_out(),
        Ok(Vec::new()),
        Err(io::ErrorKind::ConnectionReset.into()),
    ] {
        let mut end = Scripted::new([output(b"ab", Some(at(10))), closing(b"cd")]);
        let mut line = Line::new([at(0), at(1)]).arriving([nothing]);
        line.sends_fail = true;
        run(&mut end, &mut line);
        assert_eq!(end.seen, [(at(0), Seen::Tick), (at(1), Seen::Closed)]);
        assert_eq!(line.waits, [NO_WAIT]);
    }
}

/// One read that finds nothing ends the taking: an end that goes on is
/// handed the close again, and bytes that come later are never read.
#[test]
fn nothing_is_read_once_a_read_has_found_nothing() {
    let mut end = Scripted::new([output(b"ab", None), output(b"", None), closing(b"")]);
    let mut line = Line::new([at(0), at(1), at(2)]).arriving([timed_out(), Ok(b"late".to_vec())]);
    line.sends_fail = true;
    run(&mut end, &mut line);
    assert_eq!(handed(end), [Seen::Tick, Seen::Closed, Seen::Closed]);
    assert_eq!(line.waits, [NO_WAIT]);
}

/// Once a send has failed nothing more is sent, whatever the end answers
/// to what had arrived, and a caller that asks to step again gets what had
/// arrived next: the byte stream is over.
#[test]
fn nothing_is_sent_once_a_send_has_failed() {
    let mut end = Scripted::new([
        output(b"ab", None),
        output(b"answer", None),
        output(b"more", None),
        closing(b"bye"),
    ]);
    let mut line = Line::new([at(0), at(1), at(2), at(3)]).arriving([
        Ok(b"x".to_vec()),
        Ok(b"y".to_vec()),
        timed_out(),
    ]);
    line.sends_fail = true;
    let mut plan = VecDeque::from([Next::Wait, Next::Step, Next::Step, Next::Wait]);
    drive(&mut end, &mut line, &mut Seeded::new(1), |_| {
        Ok(plan.pop_front().unwrap())
    })
    .unwrap();
    assert_eq!(line.sends, 1, "only the send that failed was asked for");
    assert_eq!(
        handed(end),
        [
            Seen::Tick,
            Seen::Bytes(b"x".to_vec()),
            Seen::Bytes(b"y".to_vec()),
            Seen::Closed
        ]
    );
    assert_eq!(line.waits, [NO_WAIT, NO_WAIT, NO_WAIT]);
}

/// A carrier that always has bytes: the other end never stops sending.
struct Flood {
    reads: usize,
    waits: Vec<Option<Duration>>,
}

impl Carrier for Flood {
    fn now(&mut self) -> Time {
        at(0)
    }

    fn send(&mut self, _: &[u8]) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        self.reads += 1;
        self.waits.push(wait);
        buffer.fill(7);
        Ok(buffer.len())
    }
}

/// What is taken after a failed send is bounded: 64 reads of 16 KiB, one
/// mebibyte, none of which waits. An other end that never stops sending
/// is then closed for the end like any other, and nothing more is read
/// however long the end goes on.
#[test]
fn what_is_taken_after_a_failed_send_is_bounded() {
    let steps = 1 + 64 + 3;
    let mut end = Scripted::new((0..steps).map(|_| output(b"a", None)));
    let mut flood = Flood {
        reads: 0,
        waits: Vec::new(),
    };
    let mut left = steps;
    drive(&mut end, &mut flood, &mut Seeded::new(1), |_| {
        left -= 1;
        Ok(if left == 0 { Next::Stop } else { Next::Wait })
    })
    .unwrap();
    assert_eq!(flood.reads, 64);
    assert!(flood.waits.iter().all(|wait| *wait == NO_WAIT));
    let seen = handed(end);
    assert_eq!(seen[0], Seen::Tick);
    assert!(
        seen[1..65]
            .iter()
            .all(|seen| *seen == Seen::Bytes(vec![7; 16_384]))
    );
    assert_eq!(seen[65..], [Seen::Closed, Seen::Closed, Seen::Closed]);
}

/// A receive that fails is the byte stream's failure as a failed send is:
/// a carrier whose receive also sends what it holds fails so with a Close
/// still to read. What had arrived is taken the same way.
#[test]
fn a_failed_receive_hands_over_what_had_arrived_before_the_close() {
    let mut end = Scripted::new([output(b"ab", None), output(b"cd", None), closing(b"ef")]);
    let mut line = Line::new([at(0), at(1), at(2)]).arriving([
        Err(io::ErrorKind::BrokenPipe.into()),
        Ok(b"close".to_vec()),
        Ok(Vec::new()),
    ]);
    run(&mut end, &mut line);
    assert_eq!(
        handed(end),
        [Seen::Tick, Seen::Bytes(b"close".to_vec()), Seen::Closed]
    );
    assert_eq!(line.waits, [None, NO_WAIT, NO_WAIT]);
    assert_eq!(
        line.sent,
        [b"ab".to_vec()],
        "nothing goes after the failure"
    );
}

/// The caller's refusal stops the run after a failed send as before it.
#[test]
fn the_callers_error_stops_the_run_after_a_failed_send() {
    let mut end = Scripted::new([output(b"ab", None), output(b"", None)]);
    let mut line = Line::new([at(0), at(1)]).arriving([Ok(b"x".to_vec())]);
    line.sends_fail = true;
    let mut steps = 0;
    let error = drive(&mut end, &mut line, &mut Seeded::new(1), |_| {
        steps += 1;
        match steps {
            1 => Ok(Next::Wait),
            _ => Err(io::Error::other("refused")),
        }
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "refused");
    assert_eq!(line.waits, [NO_WAIT]);
}

#[test]
fn a_close_sends_its_bytes_and_ends_the_run() {
    let mut end = Scripted::new([closing(b"bye")]);
    let mut line = Line::new([at(0)]);
    run(&mut end, &mut line);
    assert_eq!(line.sent, [b"bye".to_vec()]);
    assert!(line.waits.is_empty());
}

#[test]
fn the_caller_between_steps_can_step_again_at_once_or_stop() {
    let mut end = Scripted::new([
        output(b"a", Some(at(10))),
        output(b"b", Some(at(10))),
        output(b"c", Some(at(10))),
    ]);
    let mut line = Line::new([at(0), at(1), at(2)]);
    let mut plan = VecDeque::from([Next::Step, Next::Step, Next::Stop]);
    drive(&mut end, &mut line, &mut Seeded::new(1), |_| {
        Ok(plan.pop_front().unwrap())
    })
    .unwrap();
    assert_eq!(end.seen.len(), 3);
    assert_eq!(line.sent, [b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
    assert!(line.waits.is_empty(), "no step waited");
}

#[test]
fn the_caller_sees_each_step_before_its_bytes_go_and_its_error_stops_the_run() {
    let mut end = Scripted::new([output(b"a", Some(at(10))), output(b"secret", None)]);
    let mut line = Line::new([at(0), at(1)]).arriving([Ok(b"x".to_vec())]);
    let mut steps = 0;
    let error = drive(&mut end, &mut line, &mut Seeded::new(1), |end| {
        steps += 1;
        assert_eq!(end.seen.len(), steps, "the step has happened");
        match steps {
            1 => Ok(Next::Wait),
            _ => Err(io::Error::other("refused")),
        }
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "refused");
    assert_eq!(
        line.sent,
        [b"a".to_vec()],
        "nothing of the refused step is sent"
    );
}
