//! What the web monitor prints: plain lines, each with its date and time
//! in the system's local time (spec #1300, Records; D14). There is no
//! dashboard, and nothing about what a session does.
use climon2_core::calendar;
use std::{io::Write, time::Duration};

/// The terminal's lines.
pub(crate) struct Lines {
    out: Box<dyn Write>,
    /// How many seconds local time is ahead of UTC at a time, in seconds
    /// since the Unix epoch.
    offset: fn(u64) -> i64,
}

impl Lines {
    pub(crate) fn new(out: Box<dyn Write>, offset: fn(u64) -> i64) -> Self {
        Self { out, offset }
    }

    /// Prints `text` as one line, of the date `wall` since the Unix epoch.
    /// A terminal that is gone does not stop the web monitor.
    pub(crate) fn say(&mut self, wall: Duration, text: &str) {
        let at = stamp(wall.as_secs(), self.offset);
        let _ = writeln!(self.out, "{at} c2 web: {}", one_line(text));
        let _ = self.out.flush();
    }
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
    use std::{cell::RefCell, io, rc::Rc};

    /// What was printed.
    #[derive(Clone, Default)]
    pub(crate) struct Printed(Rc<RefCell<Vec<u8>>>);

    impl Printed {
        pub(crate) fn text(&self) -> String {
            String::from_utf8(self.0.borrow().clone()).unwrap()
        }

        /// Lines printed here, in a zone `offset` ahead of UTC.
        pub(crate) fn lines(&self, offset: fn(u64) -> i64) -> Lines {
            Lines::new(Box::new(self.clone()), offset)
        }
    }

    impl Write for Printed {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.borrow_mut().extend_from_slice(b"|");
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
        assert_eq!(
            printed.text(),
            "1970-01-01 00:00:00 c2 web: é\\n\\u{1b}[2J\\u{9b}x\n|"
        );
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
        Lines::new(Box::new(Gone), |_| 0).say(Duration::ZERO, "stopped");
    }
}
