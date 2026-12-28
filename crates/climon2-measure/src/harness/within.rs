//! The terminal's waits bounded in real time. Measuring real time is this
//! crate's job; the terminal crate reads no clock, so its timed waits take
//! the [`Timer`] given here, which fails a probe once its bound passes.

use climon2_test_term::{Cell, Terminal, Timer};
use std::{
    io,
    sync::{Condvar, MutexGuard},
    time::{Duration, Instant},
};

/// The longest a timed wait sleeps between two looks at a program's exit,
/// which no output announces.
const LOOK: Duration = Duration::from_millis(5);

/// How long a program's output stays quiet before a probe is typed.
#[cfg(unix)]
const QUIET: Duration = Duration::from_millis(50);

/// A bound on one wait: up once its deadline passes.
struct Deadline(Instant);

impl Deadline {
    fn after(bound: Duration) -> Self {
        Self(Instant::now() + bound)
    }
}

impl Timer for Deadline {
    fn expired(&mut self) -> bool {
        Instant::now() >= self.0
    }

    fn pause<'a, T>(&mut self, changed: &Condvar, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
        let left = self.0.saturating_duration_since(Instant::now()).min(LOOK);
        changed.wait_timeout(guard, left).expect("screen wait").0
    }
}

/// [`Terminal`]'s waits that fail once a real-time bound passes.
pub trait Within {
    fn wait_for_text_within(&mut self, text: &str, bound: Duration) -> io::Result<()>;
    fn wait_for_screen_within(
        &mut self,
        bound: Duration,
        condition: impl Fn(&str) -> bool,
    ) -> io::Result<()>;
    /// Waits for a screen that is one whole frame with a cursor.
    fn wait_for_frame_within(
        &mut self,
        bound: Duration,
        condition: impl Fn(&str) -> bool,
    ) -> io::Result<()>;
    fn wait_for_screen_and_row_within(
        &mut self,
        bound: Duration,
        row: usize,
        condition: impl Fn(&str, &[Cell]) -> bool,
    ) -> io::Result<()>;
    fn wait_for_bytes_since_within(
        &self,
        mark: u64,
        bytes: &[u8],
        bound: Duration,
    ) -> io::Result<()>;
    #[cfg(unix)]
    fn wait_exit_within(&mut self, bound: Duration) -> io::Result<i32>;
    /// Waits until the program reads its input raw and its output has been
    /// quiet for [`QUIET`]: a probe typed then meets a program done drawing.
    #[cfg(unix)]
    fn wait_for_input_ready_within(&mut self, bound: Duration) -> io::Result<()>;
    #[cfg(windows)]
    fn wait_exit_within(&mut self, bound: Duration) -> io::Result<u32>;
}

impl Within for Terminal {
    fn wait_for_text_within(&mut self, text: &str, bound: Duration) -> io::Result<()> {
        self.wait_for_text_timed(&mut Deadline::after(bound), text)
    }

    fn wait_for_screen_within(
        &mut self,
        bound: Duration,
        condition: impl Fn(&str) -> bool,
    ) -> io::Result<()> {
        self.wait_for_screen_timed(&mut Deadline::after(bound), condition)
    }

    fn wait_for_frame_within(
        &mut self,
        bound: Duration,
        condition: impl Fn(&str) -> bool,
    ) -> io::Result<()> {
        self.wait_for_frame_timed(&mut Deadline::after(bound), condition)
    }

    fn wait_for_screen_and_row_within(
        &mut self,
        bound: Duration,
        row: usize,
        condition: impl Fn(&str, &[Cell]) -> bool,
    ) -> io::Result<()> {
        self.wait_for_screen_and_row_timed(&mut Deadline::after(bound), row, condition)
    }

    fn wait_for_bytes_since_within(
        &self,
        mark: u64,
        bytes: &[u8],
        bound: Duration,
    ) -> io::Result<()> {
        self.wait_for_bytes_since_timed(&mut Deadline::after(bound), mark, bytes)
    }

    #[cfg(unix)]
    fn wait_exit_within(&mut self, bound: Duration) -> io::Result<i32> {
        self.wait_exit_timed(&mut Deadline::after(bound))
    }

    #[cfg(unix)]
    fn wait_for_input_ready_within(&mut self, bound: Duration) -> io::Result<()> {
        let mut deadline = Deadline::after(bound);
        self.wait_for_input_ready_timed(&mut deadline)?;
        loop {
            let seen = self.received_total();
            std::thread::sleep(QUIET);
            if self.received_total() == seen {
                return Ok(());
            }
            if deadline.expired() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("terminal output never quiet:\n{}", self.screen()),
                ));
            }
        }
    }

    #[cfg(windows)]
    fn wait_exit_within(&mut self, bound: Duration) -> io::Result<u32> {
        self.wait_exit_timed(&mut Deadline::after(bound))
    }
}
