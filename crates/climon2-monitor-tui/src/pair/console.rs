//! The terminal of a `c2 monitor pair` that runs a transport plugin
//! (#2402): raw for as long as the plugin runs, so that its prompts are
//! answered key by key and a hidden answer is never echoed, by the terminal
//! itself either. The PIN was read before, from the terminal as the shell
//! left it, so neither takes what was typed for the other.
use climon2_core::exit::{INTERRUPTED, TERMINAL_GONE};
use climon2_monitor::links::{Console, Look};
use climon2_platform::{
    terminal::{self, Bridged, RawModeGuard, ScreenOutput, Signals},
    waiting,
};
use std::{
    io::{self, Read, Write},
    time::Duration,
};

/// Ctrl+C, as a raw terminal gives it.
const INTERRUPT: u8 = 0x03;
/// A signal's exit status is this much more than its number.
const SIGNALLED: u32 = 128;
const READ_BYTES: usize = 4096;

/// The command's terminal, if it has one, and what would end the command.
pub(super) struct Terminal {
    /// Gone once the terminal is given back, before the signals: one that
    /// comes late cannot leave the terminal raw.
    raw: Option<Raw>,
    signals: Signals,
}

/// Field order is drop order: the terminal's modes go back first.
struct Raw {
    _modes: RawModeGuard,
    input: Bridged,
    output: ScreenOutput,
}

impl Terminal {
    /// Takes the terminal, when stdin and stdout both are one. Without one,
    /// or with one that cannot be taken, there is nowhere to prompt.
    pub(super) fn open() -> io::Result<Self> {
        let signals = Signals::client()?;
        let raw = terminal::require_ttys().and_then(|()| Raw::enter());
        Ok(Self {
            raw: raw.ok(),
            signals,
        })
    }

    /// The status to exit with once something ended the command.
    fn ended(&self) -> Option<u32> {
        let signalled = self.signals.termination_signal();
        let signalled = signalled.map(|signal| SIGNALLED + signal);
        signalled.or_else(|| self.signals.take_break().then_some(INTERRUPTED))
    }
}

impl Raw {
    fn enter() -> io::Result<Self> {
        let input = terminal::input()?;
        Ok(Self {
            _modes: RawModeGuard::new(&input)?,
            input: Bridged::new(input)?,
            output: terminal::screen_output()?,
        })
    }

    fn look(&mut self, wait: Duration) -> Look {
        let mut watches = [self.input.watch_input()];
        // A wait a signal interrupts found nothing; any other failure is the
        // read's to tell.
        let _ = waiting::wait(&mut watches, wait);
        let mut bytes = [u8::default(); READ_BYTES];
        let count = self.input.read(&mut bytes);
        read(count, &bytes)
    }

    fn write(&mut self, text: &str) -> io::Result<()> {
        self.output.write_all(text.as_bytes())?;
        self.output.flush()
    }
}

/// What one read of the raw terminal means. Ctrl+C stops the command
/// wherever it stands among the bytes. Reading nothing, or failing to read
/// at all, is the terminal gone.
fn read(count: io::Result<usize>, bytes: &[u8]) -> Look {
    match count {
        Ok(count) if count > 0 => typed(&bytes[..count]),
        Err(error) if later(&error) => Look::Typed(Vec::new()),
        _ => Look::Stop(TERMINAL_GONE),
    }
}

fn typed(bytes: &[u8]) -> Look {
    if bytes.contains(&INTERRUPT) {
        return Look::Stop(INTERRUPTED);
    }
    Look::Typed(bytes.to_vec())
}

/// A read that found nothing for now.
fn later(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
    )
}

impl Console for Terminal {
    fn prompts(&self) -> bool {
        self.raw.is_some()
    }

    fn look(&mut self, wait: Duration) -> Look {
        if let Some(status) = self.ended() {
            return Look::Stop(status);
        }
        if let Some(raw) = &mut self.raw {
            return raw.look(wait);
        }
        let _ = waiting::wait(&mut [], wait);
        Look::Typed(Vec::new())
    }

    fn draw(&mut self, text: &str) {
        if let Some(raw) = &mut self.raw {
            // A terminal that is gone is told by the next look.
            let _ = raw.write(text);
        }
    }

    fn warn(&mut self, warning: &str) {
        self.raw = None;
        super::warn(warning);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(bytes: &[u8]) -> Look {
        read(Ok(bytes.len()), bytes)
    }

    /// PRM-04: Ctrl+C stops the command with 130, whatever is typed around
    /// it, and is never part of an answer.
    #[test]
    fn prm_04_a_typed_interrupt_stops_the_command() {
        assert_eq!(found(b"yes\r"), Look::Typed(b"yes\r".to_vec()));
        for bytes in [&b"\x03"[..], b"ye\x03s\r"] {
            assert_eq!(found(bytes), Look::Stop(130), "{bytes:?}");
        }
        assert_eq!(read(Ok(1), b"a\x03"), Look::Typed(b"a".to_vec()));
    }

    #[test]
    fn a_read_that_finds_nothing_is_a_pause_and_a_lost_terminal_an_end() {
        for kind in [io::ErrorKind::WouldBlock, io::ErrorKind::Interrupted] {
            assert_eq!(read(Err(kind.into()), b""), Look::Typed(Vec::new()));
        }
        assert_eq!(read(Ok(0), b"a"), Look::Stop(129));
        let lost = io::Error::other("lost");
        assert_eq!(read(Err(lost), b"a"), Look::Stop(129));
    }
}
