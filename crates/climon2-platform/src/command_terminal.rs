//! The terminal of a command that runs a transport plugin (#2402, #2436):
//! raw for as long as the plugin runs, so that its prompts are answered key
//! by key and a hidden answer is never echoed, by the terminal itself
//! either; and what would end the command, terminal or not. It is made of
//! the [`terminal`] seam alone, so it is the same on every platform.
use crate::{
    terminal::{self, Bridged, RawModeGuard, ScreenOutput, Signals},
    waiting,
};
use climon2_core::exit::{INTERRUPTED, TERMINAL_GONE};
use std::{
    io::{self, Read, Write},
    time::Duration,
};

/// Ctrl+C, as a raw terminal gives it.
const INTERRUPT: u8 = 0x03;
/// A signal's exit status is this much more than its number.
const SIGNALLED: u32 = 128;
const READ_BYTES: usize = 4096;

/// What a look at the terminal found.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Look {
    /// These bytes as they were read, and none when nothing was typed.
    Typed(Vec<u8>),
    /// The command is to stop and exit with this status: Ctrl+C, a signal
    /// that ends it, or its terminal gone.
    Stop(u32),
}

/// The command's terminal, if it has one, and what would end the command.
pub struct CommandTerminal {
    /// Gone once the terminal is given back, before the signals: one that
    /// comes late cannot leave the terminal raw.
    raw: Option<Raw>,
    signals: Signals,
    /// Whether a look has told of a signal: it is told once.
    told: bool,
}

/// Field order is drop order: the terminal's modes go back first.
struct Raw {
    _modes: RawModeGuard,
    input: Bridged,
    output: ScreenOutput,
}

impl CommandTerminal {
    /// Takes the terminal, when stdin and stdout both are one. Without one,
    /// or with one that cannot be taken, there is nowhere to prompt.
    pub fn open() -> io::Result<Self> {
        let signals = Signals::client()?;
        let raw = terminal::require_ttys().and_then(|()| Raw::enter());
        Ok(Self {
            raw: raw.ok(),
            signals,
            told: false,
        })
    }

    /// Whether the terminal is held raw, so that keys can be read and text
    /// drawn.
    pub fn held(&self) -> bool {
        self.raw.is_some()
    }

    /// What was typed since the last look, waiting up to `wait` for
    /// anything. With no terminal held it waits all of it, unless a signal
    /// ends the wait. A signal is told once, so a command that stops tidily
    /// can go on looking.
    pub fn look(&mut self, wait: Duration) -> Look {
        if let Some(status) = self.ended() {
            return Look::Stop(status);
        }
        if let Some(raw) = &mut self.raw {
            return raw.look(wait);
        }
        let _ = waiting::wait(&mut [], wait);
        Look::Typed(Vec::new())
    }

    /// Writes `text`, whose lines end as a raw terminal needs, if the
    /// terminal is held. One that is gone is the next look's to tell.
    pub fn draw(&mut self, text: &str) {
        if let Some(raw) = &mut self.raw {
            let _ = raw.write(text);
        }
    }

    /// Gives the terminal back, for good, as dropping this does. What would
    /// end the command is still heard.
    pub fn give_back(&mut self) {
        self.raw = None;
    }

    /// The status to exit with once something ended the command.
    fn ended(&mut self) -> Option<u32> {
        let signalled = self.signals.termination_signal().filter(|_| !self.told);
        self.told |= signalled.is_some();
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
