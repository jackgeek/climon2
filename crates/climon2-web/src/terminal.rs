//! What the web monitor prints: plain lines, each with its date and time
//! in the system's local time (spec #1300, Records; D14). There is no
//! dashboard, and nothing about what a session does.
//!
//! A write to a terminal that is stopped, as by Ctrl+S, waits until it is
//! let go. So a thread of its own writes the lines, and the web monitor
//! only hands them over: a terminal that takes nothing costs lines, never
//! service.
use climon2_core::calendar;
use std::{
    io::{self, Write},
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    thread,
    time::Duration,
};

/// The most lines that wait while the terminal takes none, besides the one
/// being written. A line more is lost.
const WAITING_MOST: usize = 16;

/// How long the end waits for the last lines before it asks again whether
/// the terminal takes them.
const TICK: Duration = Duration::from_millis(20);

/// How many times the end asks, at most: five seconds of ticks. An output
/// can say that it takes a line and still not take it, as a file on a disk
/// that does not answer.
const ASKS_MOST: u32 = 250;

/// The terminal's lines. Dropping it waits until the lines handed over are
/// written, for as long as the terminal takes them.
pub(crate) struct Lines {
    /// Lines for the thread that writes. None once they have ended.
    waiting: Option<SyncSender<String>>,
    /// Ends when that thread has written its last line.
    written: Receiver<()>,
    /// Whether the terminal takes output, asked once for each tick at the
    /// end.
    takes: Box<dyn FnMut() -> bool>,
    /// How many seconds local time is ahead of UTC at a time, in seconds
    /// since the Unix epoch.
    offset: fn(u64) -> i64,
}

impl Lines {
    /// Lines written to `out`, by a thread of their own. `takes` says
    /// whether `out` takes output now, without waiting.
    pub(crate) fn new(
        out: impl Write + Send + 'static,
        takes: impl Fn() -> bool + 'static,
        offset: fn(u64) -> i64,
    ) -> io::Result<Self> {
        let (waiting, lines) = mpsc::sync_channel(WAITING_MOST);
        let (done, written) = mpsc::channel();
        thread::Builder::new()
            .name("terminal".into())
            .spawn(move || {
                write(out, &lines);
                drop(done);
            })?;
        Ok(Self {
            waiting: Some(waiting),
            written,
            takes: Box::new(at_most(ASKS_MOST, takes)),
            offset,
        })
    }

    /// Prints `text` as one line, of the date `wall` since the Unix epoch,
    /// and never waits. The line is lost when the terminal is gone, or
    /// takes nothing while as many lines wait as may.
    pub(crate) fn say(&mut self, wall: Duration, text: &str) {
        self.say_all(wall, &[text]);
    }

    /// Prints each of `texts` as one line, as [`Self::say`] does, all of
    /// them or none: together they take one place among the lines that
    /// wait, so that a terminal which is only slow loses no part of them.
    pub(crate) fn say_all(&mut self, wall: Duration, texts: &[impl AsRef<str>]) {
        let at = stamp(wall.as_secs(), self.offset);
        let line = |text: &_| format!("{at} c2 web: {}\n", one_line(AsRef::as_ref(text)));
        let lines: String = texts.iter().map(line).collect();
        if let Some(waiting) = &self.waiting {
            let _ = waiting.try_send(lines);
        }
    }
}

impl Drop for Lines {
    fn drop(&mut self) {
        self.waiting = None;
        // The thread sends nothing, so anything but a tick is its end.
        while self.written.recv_timeout(TICK) == Err(RecvTimeoutError::Timeout) && (self.takes)() {}
    }
}

/// Writes `lines` to `out`, each at once, until they end. A terminal that
/// is gone does not stop the web monitor.
fn write(mut out: impl Write, lines: &Receiver<String>) {
    for line in lines {
        let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
    }
}

/// `takes` for the first `most` times it is asked, and no after that.
fn at_most(most: u32, takes: impl Fn() -> bool) -> impl FnMut() -> bool {
    let mut asked = 0..most;
    move || asked.next().is_some() && takes()
}

/// `text` with any control character written as an escape, so that it stays
/// one line and sends the terminal no command.
fn one_line(text: &str) -> String {
    let written = |character: char| match character.is_control() {
        true => character.escape_default().to_string(),
        false => character.to_string(),
    };
    text.chars().map(written).collect()
}

/// The local date and time at `wall`, as `2026-12-22 14:03:05`.
fn stamp(wall: u64, offset: fn(u64) -> i64) -> String {
    let local = wall.saturating_add_signed(offset(wall));
    let seconds = local % 86_400;
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    let date = calendar::date(local);
    format!("{date} {hours:02}:{minutes:02}:{:02}", seconds % 60)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// What was printed.
    #[derive(Clone, Default)]
    pub(crate) struct Printed(Arc<Mutex<Vec<u8>>>);

    impl Printed {
        pub(crate) fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }

        /// Lines printed here, in a zone `offset` ahead of UTC. All are
        /// here once they are dropped, however long that takes.
        pub(crate) fn lines(&self, offset: fn(u64) -> i64) -> Lines {
            waited_for(self.clone(), offset)
        }
    }

    /// Lines on `out`, which is waited for without a bound: a test of what
    /// is printed must not lose a line to a slow machine.
    fn waited_for(out: impl Write + Send + 'static, offset: fn(u64) -> i64) -> Lines {
        let mut lines = Lines::new(out, || true, offset).unwrap();
        lines.takes = Box::new(|| true);
        lines
    }

    /// A terminal that takes nothing until it is let go: a write to it
    /// waits, as one to a stopped terminal does.
    pub(crate) struct Stopped {
        printed: Printed,
        /// Told of each write before it waits.
        reached: mpsc::Sender<()>,
        /// Ends when the terminal is let go.
        held: Receiver<()>,
    }

    impl Write for Stopped {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let _ = self.reached.send(());
            let _ = self.held.recv();
            self.printed.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// The test's side of a [`Stopped`] terminal.
    pub(crate) struct Hold {
        pub(crate) printed: Printed,
        reached: Receiver<()>,
        held: mpsc::Sender<()>,
    }

    impl Hold {
        /// Returns once a write waits on the terminal.
        pub(crate) fn wait_for_a_write(&self) {
            self.reached.recv().expect("a line is written");
        }

        /// Lets the terminal go.
        pub(crate) fn let_go(self) {
            drop(self.held);
        }
    }

    /// Lines on a terminal that is stopped, and says so.
    pub(crate) fn stopped() -> (Lines, Hold) {
        let (reached, reaches) = mpsc::channel();
        let (held, holds) = mpsc::channel();
        let printed = Printed::default();
        let terminal = Stopped {
            printed: printed.clone(),
            reached,
            held: holds,
        };
        let hold = Hold {
            printed,
            reached: reaches,
            held,
        };
        (Lines::new(terminal, || false, |_| 0).unwrap(), hold)
    }

    impl Write for Printed {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.lock().unwrap().extend_from_slice(b"|");
            Ok(())
        }
    }

    /// 2026-12-22 23:05:09 UTC, worked out with `date -u`.
    const WALL: u64 = 1_797_980_709;

    /// D14: a line has the local date and time, ahead of UTC or behind it,
    /// on the day it is there, and is sent at once.
    #[test]
    fn a_line_is_dated_in_local_time() {
        for (offset, stamped) in [
            ((|_| 0) as fn(u64) -> i64, "2026-12-22 23:05:09"),
            (|_| 5 * 3600 + 1800, "2026-12-23 04:35:09"),
            (|_| -8 * 3600, "2026-12-22 15:05:09"),
            (|wall| i64::from(wall == WALL), "2026-12-22 23:05:10"),
        ] {
            let printed = Printed::default();
            let wall = Duration::from_millis(WALL * 1000 + 999);
            printed.lines(offset).say(wall, "stopped");
            assert_eq!(printed.text(), format!("{stamped} c2 web: stopped\n|"));
        }
    }

    /// Whatever a line is about, it is one line and no terminal command.
    #[test]
    fn a_line_holds_no_control_character() {
        let printed = Printed::default();
        let mut lines = printed.lines(|_| 0);
        lines.say(Duration::ZERO, "é\n\u{1b}[2J\u{9b}x");
        drop(lines);
        assert_eq!(
            printed.text(),
            "1970-01-01 00:00:00 c2 web: é\\n\\u{1b}[2J\\u{9b}x\n|"
        );
    }

    /// Lines are printed in the order they were said, whole and each at
    /// once, and the end waits for the last.
    #[test]
    fn lines_are_printed_in_order_before_the_end() {
        let printed = Printed::default();
        let mut lines = printed.lines(|_| 0);
        for text in ["listening", "no log", "stopped"] {
            lines.say(Duration::ZERO, text);
        }
        drop(lines);
        let line = |text| format!("1970-01-01 00:00:00 c2 web: {text}\n|");
        assert_eq!(
            printed.text(),
            ["listening", "no log", "stopped"].map(line).concat()
        );
    }

    /// A terminal that takes nothing holds up no line that is said and not
    /// the end. Once it is let go it gets the line it was stopped at and
    /// the 16 after it. The rest are lost.
    #[test]
    fn a_stopped_terminal_costs_lines_and_holds_up_nothing() {
        let (mut lines, hold) = stopped();
        lines.say(Duration::ZERO, "0");
        hold.wait_for_a_write();
        for line in 1..=40 {
            lines.say(Duration::ZERO, &line.to_string());
        }
        drop(lines);
        let printed = hold.printed.clone();
        assert_eq!(printed.text(), "");
        hold.let_go();
        // The thread ends, and its side of the text with it, once it has
        // written what waited.
        climon2_test_term::give_up::wait_for("the lines that waited", || {
            (Arc::strong_count(&printed.0) == 1).then_some(())
        });
        let text = printed.text();
        let said: Vec<_> = text
            .lines()
            .map(|line| line.rsplit(' ').next().unwrap().parse::<u32>().unwrap())
            .collect();
        assert_eq!(said, (0..=16).collect::<Vec<u32>>());
    }

    /// Lines said together are each a line of their own, dated alike, and
    /// take one place among those that wait: a terminal that takes nothing
    /// for a while gets all of them, however many they are, and the 15
    /// lines after them.
    #[test]
    fn lines_said_together_take_one_place_and_are_all_printed() {
        let printed = Printed::default();
        let mut lines = printed.lines(|_| 0);
        lines.say_all(Duration::ZERO, &["listening", "  an\naddress", "advice"]);
        drop(lines);
        assert_eq!(
            printed.text(),
            "1970-01-01 00:00:00 c2 web: listening\n\
             1970-01-01 00:00:00 c2 web:   an\\naddress\n\
             1970-01-01 00:00:00 c2 web: advice\n|"
        );

        let (mut lines, hold) = stopped();
        lines.say(Duration::ZERO, "0");
        hold.wait_for_a_write();
        let together: Vec<String> = (1..=40).map(|line| line.to_string()).collect();
        lines.say_all(Duration::ZERO, &together);
        for line in 41..=80 {
            lines.say(Duration::ZERO, &line.to_string());
        }
        drop(lines);
        let printed = hold.printed.clone();
        hold.let_go();
        climon2_test_term::give_up::wait_for("the lines that waited", || {
            (Arc::strong_count(&printed.0) == 1).then_some(())
        });
        let text = printed.text();
        let said: Vec<_> = text
            .lines()
            .map(|line| line.rsplit(' ').next().unwrap().parse::<u32>().unwrap())
            .collect();
        assert_eq!(said, (0..=55).collect::<Vec<u32>>());
    }

    /// The end waits for a terminal that takes output, and asks it a
    /// bounded number of times: one that says it does and never takes the
    /// line cannot hold up the stop for good.
    #[test]
    fn the_end_asks_a_bounded_number_of_times() {
        let mut taking = at_most(2, || true);
        assert_eq!([taking(), taking(), taking()], [true, true, false]);
        let mut stopped = at_most(2, || false);
        assert!(!stopped());
        assert_eq!(TICK * ASKS_MOST, Duration::from_secs(5));
    }

    /// The end goes on waiting while the terminal says that it takes
    /// output, and stops when it says that it does not.
    #[test]
    fn the_end_waits_while_the_terminal_takes_output() {
        let (mut lines, hold) = stopped();
        let asked = Arc::new(Mutex::new(0));
        let count = asked.clone();
        lines.takes = Box::new(move || {
            let mut asked = count.lock().unwrap();
            *asked += 1;
            *asked < 3
        });
        lines.say(Duration::ZERO, "stopped");
        drop(lines);
        assert_eq!(*asked.lock().unwrap(), 3);
        hold.let_go();
    }

    /// A terminal that is gone is no failure.
    #[test]
    fn a_terminal_that_is_gone_is_ignored() {
        struct Gone;
        impl Write for Gone {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }

            fn flush(&mut self) -> io::Result<()> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
        }
        waited_for(Gone, |_| 0).say(Duration::ZERO, "stopped");
    }
}
