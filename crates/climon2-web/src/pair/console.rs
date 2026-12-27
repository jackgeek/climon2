//! The terminal and the web monitor's connection of one `c2 web pair`:
//! where its dialogue is carried ([`super::Place`]). One loop waits on
//! both. The command reads nothing of the terminal until the approval
//! dialog is open, but for the one line that answers a question it
//! asked: that line is read as the terminal gives lines, with the
//! terminal as it was, and what was typed before the question is
//! dropped.
//!
//! While the dialog is open the terminal is raw, shows its other screen,
//! wraps no line, marks pasted text and, where both buttons are shown
//! whole, reports clicks.
//! All of that is undone when the dialog closes and when the command
//! ends, however it ends: by a step of the dialogue, by a failure, by a
//! signal, which is only recorded and then ends the command in order, or
//! by a panic, which unwinds through this value. What was typed or
//! clicked before the dialog is drawn is dropped just before, by the
//! terminal and not by reading it, so none of it arrives later.
use super::{
    Input, Lines, Place,
    approval::{Frame, Size},
};
use crate::run;
use climon2_platform::{
    runtime::SocketStream,
    terminal::{self, Bridged, LineInput, RawModeGuard, ScreenOutput, Signals, Utf8Output},
    waiting::{self, Interest, Watch},
};
use serde_json::Value;
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Write},
    time::Duration,
};

/// How long one wait lasts before the signals are looked at again.
const TICK: Duration = Duration::from_millis(20);
const READ_BYTES: usize = 4096;

/// The terminal's other screen, with no line wrapped, so that every line
/// of the dialog stays on its own row, and with pasted text marked, so
/// that none of it is taken for a key.
const OPEN: &str = "\u{1b}[?1049h\u{1b}[?7l\u{1b}[?2004h";
/// Pastes unmarked again, and the wrapping and the screen the terminal
/// had before.
const CLOSE: &str = "\u{1b}[?2004l\u{1b}[?7h\u{1b}[?1049l";
/// Reports of the mouse's buttons, with their place in decimal.
const MOUSE_ON: &str = "\u{1b}[?1000h\u{1b}[?1006h";
const MOUSE_OFF: &str = "\u{1b}[?1006l\u{1b}[?1000l";

/// The terminal while the approval dialog is open.
struct Dialog {
    _raw: RawModeGuard,
    /// Its input, once what was typed before the dialog is dropped.
    input: Option<Bridged>,
    /// Whether the terminal reports clicks.
    mouse: bool,
}

impl Dialog {
    /// What the user typed or clicked, if anything is there to read. A
    /// terminal that is gone has left.
    fn read(&mut self) -> Option<Input> {
        let mut buffer = [u8::default(); READ_BYTES];
        let read = self.input.as_mut()?.read(&mut buffer);
        typed(read, &buffer)
    }
}

/// The bytes that a read into `buffer` gave, when it gave any. None when
/// it gave nothing, which is its end, and when it failed.
fn given(read: io::Result<usize>, buffer: &[u8]) -> Option<&[u8]> {
    let bytes = &buffer[..read.ok()?];
    (!bytes.is_empty()).then_some(bytes)
}

/// What a read of the terminal into `buffer` says the user did, if
/// anything was there to read. A terminal that is gone has left.
fn typed(read: io::Result<usize>, buffer: &[u8]) -> Option<Input> {
    if read.as_ref().is_err_and(later) {
        return None;
    }
    let keys = given(read, buffer);
    Some(keys.map_or(Input::Left, |keys| Input::Keys(keys.to_vec())))
}

/// The terminal and the connection of one command.
pub(super) struct Console {
    stream: SocketStream,
    lines: Lines,
    /// What happened and is not yet given.
    queued: VecDeque<Input>,
    signals: Signals,
    output: ScreenOutput,
    /// Has the terminal show the names and the QR code as they are
    /// written, until the command ends.
    _utf8: Utf8Output,
    /// The terminal, to ask its size of.
    sized: File,
    dialog: Option<Dialog>,
    /// The terminal's input while a question waits for the line that
    /// answers it.
    asked: Option<LineInput>,
}

/// Whether a read that failed with `error` only has nothing to take for
/// now.
fn later(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::WouldBlock
}

/// Whether a wait on one slot found it ready. A wait that a signal
/// interrupted found nothing.
fn found(waited: io::Result<usize>) -> io::Result<bool> {
    match waited {
        Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(false),
        waited => Ok(waited? > 0),
    }
}

impl Console {
    /// The console of a command that talks to the web monitor over
    /// `stream`. From here on a signal that would stop the command is
    /// recorded and ends it in order.
    pub(super) fn open(stream: SocketStream) -> io::Result<Self> {
        let sized = terminal::output()?;
        Ok(Self {
            stream,
            lines: Lines::default(),
            queued: VecDeque::new(),
            signals: Signals::client()?,
            output: terminal::screen_output()?,
            _utf8: Utf8Output::new(&sized)?,
            sized,
            dialog: None,
            asked: None,
        })
    }

    /// Writes `text` to the terminal.
    fn show(&mut self, text: &str) -> io::Result<()> {
        self.output.write_all(text.as_bytes())?;
        self.output.flush()
    }

    /// The terminal's input, while the dialog or a question reads it.
    fn typing(&self) -> Option<Watch<'_>> {
        let dialog = self.dialog.as_ref();
        let dialog = dialog.and_then(|dialog| dialog.input.as_ref());
        let line = self.asked.as_ref().map(LineInput::watch_input);
        dialog.map(Bridged::watch_input).or(line)
    }

    /// Whether the user typed or clicked within a tick, which is spent on
    /// it. Nothing, and at once, while the terminal is not read.
    fn typed(&self) -> io::Result<Option<bool>> {
        let typing = self.typing();
        let typed = typing.map(|typing| found(waiting::wait(&mut [typing], TICK)));
        typed.transpose()
    }

    /// Waits a tick for the web monitor to send something or, while the
    /// terminal is read, for the user to type or click, and queues what
    /// came. One wait cannot watch both a socket and a console on Windows
    /// ([`climon2_platform::waiting`]), so while the terminal is read the
    /// tick is spent on it, and then the web monitor is looked at.
    fn wait(&mut self) -> io::Result<()> {
        let typed = self.typed()?;
        let left = typed.map_or(TICK, |_| Duration::ZERO);
        let told = Watch::new(&self.stream, Interest::Read);
        let told = found(waiting::wait(&mut [told], left))?;
        if told {
            self.hear();
        }
        if typed == Some(true) {
            self.read_keys();
        }
        Ok(())
    }

    /// Reads what the web monitor sent, which it is known to have sent
    /// something. Its connection ended or failed is the web monitor lost.
    fn hear(&mut self) {
        let mut buffer = [u8::default(); READ_BYTES];
        match given((&self.stream).read(&mut buffer), &buffer) {
            Some(told) => self.queued.extend(self.lines.take(told)),
            None => self.queued.push_back(Input::Lost),
        }
    }

    /// Reads what the user typed or clicked at the dialog, or else the
    /// line that answers a question.
    fn read_keys(&mut self) {
        let typed = match &mut self.dialog {
            Some(dialog) => dialog.read(),
            None => self.answer(),
        };
        self.queued.extend(typed);
    }

    /// The line that answers the question, if it is there to read. One
    /// line is read for each question.
    fn answer(&mut self) -> Option<Input> {
        let mut buffer = [u8::default(); READ_BYTES];
        let read = self.asked.as_mut()?.read(&mut buffer);
        let answer = typed(read, &buffer)?;
        self.asked = None;
        Some(answer)
    }

    /// What happened and waits to be given: something queued, else a
    /// signal that ends the command, else a new size of the terminal.
    fn pending(&mut self) -> Option<Input> {
        let queued = self.queued.pop_front();
        let signals = &self.signals;
        let stopped = || run::stopping(signals.termination_signal(), signals.take_break());
        let stopped = || stopped().map(Input::Stopped);
        let queued = queued.or_else(stopped);
        queued.or_else(|| self.signals.take_resize().then_some(Input::Resized))
    }

    /// Draws `frame` on the open dialog.
    fn shown(&mut self, frame: &Frame) -> io::Result<()> {
        self.report_clicks(frame.clickable)?;
        self.show(&frame.text)
    }

    /// Makes the terminal raw, shows its other screen, reports clicks when
    /// `clickable`, and from then on reads it.
    fn open_dialog(&mut self, clickable: bool) -> io::Result<()> {
        let input = terminal::input()?;
        self.dialog = Some(Dialog {
            _raw: RawModeGuard::new(&input)?,
            input: None,
            mouse: false,
        });
        self.show(OPEN)?;
        self.report_clicks(clickable)?;
        self.read_dialog(input)
    }

    /// Drops what was typed or clicked until now on `input`, the terminal.
    /// From here on what the user types is the dialog's.
    fn read_dialog(&mut self, input: File) -> io::Result<()> {
        terminal::discard_input(&input)?;
        let input = Bridged::new(input)?;
        if let Some(dialog) = &mut self.dialog {
            dialog.input = Some(input);
        }
        Ok(())
    }

    /// Turns the reports of clicks on or off, when they are not already
    /// as `wanted`.
    fn report_clicks(&mut self, wanted: bool) -> io::Result<()> {
        let Some(dialog) = &mut self.dialog else {
            return Ok(());
        };
        if dialog.mouse == wanted {
            return Ok(());
        }
        dialog.mouse = wanted;
        self.show(if wanted { MOUSE_ON } else { MOUSE_OFF })
    }
}

impl Place for Console {
    /// The terminal's size, or the usual one when it does not say.
    fn size(&self) -> Size {
        let size = terminal::size(&self.sized);
        size.map_or(
            Size {
                columns: 80,
                rows: 24,
            },
            |size| Size {
                columns: size.cols,
                rows: size.rows,
            },
        )
    }

    fn next(&mut self) -> io::Result<Input> {
        loop {
            if let Some(input) = self.pending() {
                return Ok(input);
            }
            self.wait()?;
        }
    }

    fn say(&mut self, text: &str) -> io::Result<()> {
        self.show(text)
    }

    /// Shows the question `text`, and from then on reads the terminal
    /// for the line that answers it. What was typed before the question is
    /// dropped first.
    fn ask(&mut self, text: &str) -> io::Result<()> {
        self.asked = Some(LineInput::new(terminal::input()?)?);
        self.show(text)
    }

    /// Sends `message` as one line. The command sends three short
    /// messages in all, which the connection always has room for.
    fn send(&mut self, message: &Value) -> io::Result<()> {
        (&self.stream).write_all(format!("{message}\n").as_bytes())
    }

    /// Draws `frame`. The first one opens the dialog: what was typed until
    /// then is dropped just before it is drawn, so that every key pressed
    /// at the dialog the user sees counts (#2543).
    fn draw(&mut self, frame: &Frame) -> io::Result<()> {
        if self.dialog.is_none() {
            self.open_dialog(frame.clickable)?;
        }
        self.shown(frame)
    }

    /// Closes the dialog, when it is open: clicks are reported no more,
    /// the terminal shows what it showed before and is raw no more.
    fn close(&mut self) -> io::Result<()> {
        if self.dialog.is_none() {
            return Ok(());
        }
        let quiet = self.report_clicks(false);
        let closed = self.show(CLOSE);
        self.dialog = None;
        quiet.and(closed)
    }
}

/// However the command ends, the terminal is given back as it was.
impl Drop for Console {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a read that found nothing yet is tried again later: any
    /// other failure is the terminal gone. A wait that a signal
    /// interrupted found nothing, and any other failed wait fails.
    #[test]
    fn only_nothing_to_read_yet_is_tried_again_later() {
        assert!(later(&io::Error::from(io::ErrorKind::WouldBlock)));
        assert_eq!(typed(Err(io::ErrorKind::WouldBlock.into()), b"ab"), None);
        for kind in [io::ErrorKind::Interrupted, io::ErrorKind::BrokenPipe] {
            assert!(!later(&io::Error::from(kind)), "{kind:?}");
        }
        assert!(found(Ok(1)).unwrap());
        assert!(!found(Ok(0)).unwrap());
        assert!(!found(Err(io::Error::from(io::ErrorKind::Interrupted))).unwrap());
        let failed = found(Err(io::Error::from(io::ErrorKind::BrokenPipe)));
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    }

    /// A read gives the bytes it read and no more of its buffer, one
    /// byte too. One that read nothing or failed gives none: for the
    /// terminal that is the user gone.
    #[test]
    fn a_read_gives_what_it_read_and_one_that_read_nothing_gives_none() {
        assert_eq!(given(Ok(1), b"ab"), Some(&b"a"[..]));
        assert_eq!(given(Ok(2), b"ab"), Some(&b"ab"[..]));
        assert_eq!(given(Ok(0), b"ab"), None);
        assert_eq!(given(Err(io::ErrorKind::BrokenPipe.into()), b"ab"), None);
        assert_eq!(given(Err(io::ErrorKind::WouldBlock.into()), b"ab"), None);

        assert_eq!(typed(Ok(1), b"ab"), Some(Input::Keys(b"a".to_vec())));
        assert_eq!(typed(Ok(0), b"ab"), Some(Input::Left));
        let gone = Err(io::ErrorKind::BrokenPipe.into());
        assert_eq!(typed(gone, b"ab"), Some(Input::Left));
    }
}
