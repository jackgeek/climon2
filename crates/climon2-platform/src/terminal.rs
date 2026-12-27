//! The terminal seam (ADR 0003): the terminal a client, the monitor or the
//! relay runs on, its raw mode, its signals, the terminal a client bridges
//! (#285, #321) and the nested-start prompt (#139). On Windows the terminal
//! is the console, with its own raw mode, threads and control events.
//!
//! - [`require_ttys`], [`input`], [`output`] and [`size`] find the
//!   terminal and its size, and [`takes_output`] whether it is stopped.
//! - [`RawModeGuard`] holds it raw; [`Signals`] hears what would end or
//!   resize the program; [`Bridged`] reads and writes it without blocking;
//!   [`ScreenOutput`] draws whole screens on it.
//! - [`Prompt`] and [`ask`] wait for one answer on it, and [`LineInput`]
//!   for one line; [`discard_input`] drops what was typed before.
//! - [`Utf8Output`] has it show UTF-8 text and terminal sequences while it
//!   is not raw.
//!
//! How each platform does it is its platform file's: `terminal.unix.rs`,
//! with `terminal.linux.rs` and `terminal.macos.rs` for what only one of
//! them needs, and `terminal.windows.rs` with its parts
//! (`terminal.bridge.windows.rs`, `terminal.prompt.windows.rs`). What a
//! caller can see differ is stated on each item below.

use crate::waiting::Watch;
use climon2_core::{
    protocol::TerminalSize,
    session::{Answer, Input},
};
use std::{
    fs::File,
    io::{self, Read, Write},
    time::Duration,
};

/// How long a client holds a lone Escape, or the start of a paste marker,
/// before it passes it on as keys (#328). `None` on Unix: a program on a
/// Unix terminal reads an Escape and a byte that starts no sequence it
/// knows as two keys, so the Escape waits for the next byte, as it always
/// has. 50 ms on Windows: the session's pseudoconsole reads an Escape and
/// the byte after it, written together, as Alt with that byte, so a held
/// Escape must go on its own; 50 ms is longer than the gap between the
/// bytes of one sequence and shorter than a typist's next key.
pub const LONE_ESCAPE: Option<Duration> = os::LONE_ESCAPE;

/// The signal numbers [`Signals::termination_signal`] can report in a
/// client: the ways this platform stops a program on its terminal. On Unix
/// SIGHUP, SIGINT and SIGTERM (1, 2, 15); on Windows 1 for a console
/// closed, logged off or shut down, and 2 for Ctrl+C. A program ended by
/// one exits 128 more than it, as a shell reports it.
pub const STOPPING_SIGNALS: &[u32] = os::STOPPING_SIGNALS;

/// Whether stdin and stdout are both terminals: an error saying
/// "c2 exec needs a terminal" otherwise. Stderr does not count. On Windows
/// a terminal is a console handle.
pub fn require_ttys() -> io::Result<()> {
    os::require_ttys()
}

/// An owned duplicate of stdin; closing it never closes the process's
/// stdin. On Windows, stdin that is no console input is an error.
pub fn input() -> io::Result<File> {
    os::input()
}

/// An owned duplicate of stdout; closing it never closes the process's
/// stdout. On Windows, stdout that is no console output is an error.
pub fn output() -> io::Result<File> {
    os::output()
}

/// Whether `output` takes something written to it now, without waiting. One
/// that is stopped, as by Ctrl+S, or full because nobody reads it does
/// not. One that is lost does, since a write to it fails at once. It is a
/// moment's answer and no promise: a blocking write can still wait, for
/// more room than there is or because the output stopped since. On Windows
/// a console does not while its user selects text in it, which is all it
/// can be asked: one that Ctrl+S paused counts as taking.
pub fn takes_output(output: &File) -> bool {
    os::takes_output(output)
}

/// The size of `terminal`, with core's fallback for a zero size. On
/// Windows only a console's output reports it, so this is the console
/// window's size, whichever console handle it is given.
pub fn size(terminal: &File) -> io::Result<TerminalSize> {
    os::size(terminal)
}

/// Raw mode on a terminal, for as long as this value lives. One owner at a
/// time in a process: a second is refused with "raw terminal already
/// owned", and nothing is changed. Enter only after Attached. Dropping it,
/// or a panic while it lives, restores what raw mode changed and never the
/// screen: termios on Unix; on Windows the console's input and output modes
/// and both code pages, which raw mode sets to UTF-8.
pub struct RawModeGuard {
    _held: os::RawModeGuard,
}

impl RawModeGuard {
    /// Makes `terminal` raw. A raw mode entered only in part is undone.
    pub fn new(terminal: &File) -> io::Result<Self> {
        os::RawModeGuard::new(terminal).map(|held| Self { _held: held })
    }
}

/// What a program has heard that would resize or end it, polled by its
/// event loop, which must reread the size and drop unchanged resizes.
/// Handlers only record; no terminal operation runs in one. On Unix these
/// are signals, unregistered on drop. On Windows they are console control
/// events, which only a client hears: the daemon is detached and has no
/// console.
pub struct Signals(os::Signals);

impl Signals {
    /// A client's: resizes, and each of [`STOPPING_SIGNALS`] deferred to
    /// [`Self::termination_signal`]. On Windows, Ctrl+Break is a break
    /// ([`Self::take_break`]), and after a close, logoff or shutdown the
    /// handler holds the process until the client has ended itself, since
    /// the system ends it as soon as the handler returns.
    pub fn client() -> io::Result<Self> {
        os::Signals::client().map(Self)
    }

    /// The session daemon's: on Unix HUP, INT and PIPE are ignored and TERM
    /// is a termination, as a lost client is. On Windows it hears nothing.
    pub fn daemon() -> io::Result<Self> {
        os::Signals::daemon().map(Self)
    }

    /// Whether the terminal was resized since the last look.
    pub fn take_resize(&self) -> bool {
        self.0.take_resize()
    }

    /// Whether Ctrl+Break was pressed since the last look (#326). Never on
    /// Unix, whose terminals have no Ctrl+Break.
    pub fn take_break(&self) -> bool {
        self.0.take_break()
    }

    /// The last of [`STOPPING_SIGNALS`] heard, or TERM in the daemon; none
    /// before any.
    pub fn termination_signal(&self) -> Option<u32> {
        self.0.termination_signal()
    }

    /// Ready once, in the daemon on Unix, a termination or a child's exit
    /// or stop was heard since the last [`Self::take_wakes`], even one heard
    /// before the wait began, so a wait that watches it never sleeps through
    /// either (#1461). An idle slot in a client and on Windows.
    pub fn watch(&self) -> Watch<'_> {
        self.0.watch()
    }

    /// Forgets the wakes heard so far; what each signal said stays. Call it
    /// before looking at what a signal may have changed: one heard after it
    /// wakes the next wait.
    pub fn take_wakes(&self) {
        self.0.take_wakes();
    }
}

/// From now on, an interrupt ends this process with `status`, as a waiting
/// prompt's process should (#549). On Unix nothing changes: SIGINT already
/// ends the process, and its shell reports 130. On Windows a handler
/// routine ends it on Ctrl+C or Ctrl+Break, where the default handler
/// would end it with `0xC000013A`; never the ignore flag, which children
/// would inherit.
pub fn end_on_interrupt(status: u32) -> io::Result<()> {
    os::end_on_interrupt(status)
}

/// Whether `error` is the terminal lost, which callers treat like end of
/// file: EIO on Unix; a broken pipe or an invalid handle on Windows.
pub fn hung_up(error: &io::Error) -> bool {
    os::hung_up(error)
}

/// The terminal while a client bridges it or the monitor owns it (#285,
/// #321): input read and output written without blocking, each with the
/// wait slot that is ready when it can make progress. Reading 0 bytes
/// means the terminal hung up. On Unix stdin and stdout are made
/// non-blocking, and their file-status flags are given back on drop, both
/// saved before either changes, since they may share one open file. On
/// Windows one thread reads the console's input and one writes its
/// output, each through a bounded queue; dropping it stops reading and
/// gives queued output a few seconds to reach the console.
pub struct Bridged(os::Bridged);

impl Bridged {
    /// Bridges `input`, the terminal's input, and stdout.
    pub fn new(input: File) -> io::Result<Self> {
        os::Bridged::new(input).map(Self)
    }

    /// Ready while input may be read.
    pub fn watch_input(&self) -> Watch<'_> {
        self.0.watch_input()
    }

    /// Ready while output may be written.
    pub fn watch_output(&self) -> Watch<'_> {
        self.0.watch_output()
    }

    /// The terminal's size, as [`size`] reads it.
    pub fn size(&self) -> io::Result<TerminalSize> {
        self.0.size()
    }
}

impl Read for Bridged {
    /// `WouldBlock` while no input waits; 0 bytes once the terminal hung up.
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.0.read(bytes)
    }
}

impl Write for Bridged {
    /// `WouldBlock` while there is no room. On Windows a character split
    /// between two writes is held until its rest comes, so output is only
    /// ever cut between whole UTF-8 characters.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Discards everything typed on `terminal` that nobody has read yet, a
/// line that has not ended among it. What a [`Bridged`] on it has read
/// already is not in it, since on Windows its thread reads at once, so
/// call this before bridging.
pub fn discard_input(terminal: &File) -> io::Result<()> {
    os::discard_input(terminal)
}

/// The one line that answers a question, typed on a terminal that is not
/// raw: the terminal echoes it and lets the user correct it, and gives it
/// once Enter ends it. What was typed before is discarded. Ctrl+C is the
/// interrupt it is anywhere else ([`Signals`]).
///
/// On Unix the line is read as [`Bridged`] reads, and stdin and stdout are
/// non-blocking for as long as this lives. On Windows a thread waits for
/// it, which a program that ends sooner leaves behind: nothing else may
/// read stdin until the line came.
pub struct LineInput(os::LineInput);

impl LineInput {
    /// Waits for a line on `input`, the terminal's input.
    pub fn new(input: File) -> io::Result<Self> {
        discard_input(&input)?;
        os::LineInput::new(input).map(Self)
    }

    /// Ready once the line may be read.
    pub fn watch_input(&self) -> Watch<'_> {
        self.0.watch_input()
    }
}

impl Read for LineInput {
    /// The line, with what ended it. `WouldBlock` until it came; 0 bytes
    /// when the terminal hung up or the user ended its input, with Ctrl+D
    /// on Unix and Ctrl+Z on Windows.
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.0.read(bytes)
    }
}

/// While this lives, a terminal shows the UTF-8 text written to it as that
/// text, and carries out the terminal sequences in it, though it is not
/// raw. Terminals on Unix always do. On Windows a console does when its
/// output's code page is UTF-8 and VT processing is on: both are set, and
/// put back on drop as they were.
pub struct Utf8Output {
    _held: os::Utf8Output,
}

impl Utf8Output {
    /// Has `output`, the terminal's output, show UTF-8 text.
    pub fn new(output: &File) -> io::Result<Self> {
        os::Utf8Output::new(output).map(|held| Self { _held: held })
    }
}

/// [`output`] for a program that draws whole screens on it while
/// [`Bridged`] reads its input (#1032).
pub fn screen_output() -> io::Result<ScreenOutput> {
    output().map(ScreenOutput::new)
}

/// A terminal's output that waits for room, as a blocking terminal makes a
/// writer wait, and carries on where it stopped, instead of failing
/// mid-frame (#1032). Waiting never ends on its own: a terminal that is
/// gone takes its next write as an error. On Unix the output is
/// non-blocking whenever [`Bridged`] holds the input, since both share one
/// open file, and a terminal that is not read fills: a macOS terminal holds
/// about a kilobyte, less than one frame. On Windows a console write
/// already waits for the console.
pub struct ScreenOutput(os::ScreenOutput);

impl ScreenOutput {
    /// Draws on `output`.
    pub fn new(output: File) -> Self {
        Self(os::ScreenOutput::from(output))
    }
}

impl Write for ScreenOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// The terminal while `exec` waits for an answer to its nested-start prompt
/// (#139): raw, with input typed before it discarded, read one key at a
/// time so that nothing after the answer is taken. What would end the
/// process ends the wait instead, so dropping the prompt always restores
/// the terminal, then the handling it added.
///
/// On Unix a key is one byte, and HUP, INT, QUIT and TERM each end the wait
/// with 128 + the signal: the prompt handles each not ignored on entry (an
/// ignored one stays ignored) and puts back exactly the dispositions it
/// replaced, default actions included. On Windows a key is one console
/// record, read whole: keys decoded from it beyond the answer are
/// discarded. A close ends the wait with 129, Ctrl+C with 130 and
/// Ctrl+Break with `0xC000013A`.
pub struct Prompt(os::Prompt);

impl Prompt {
    /// Handles what would end the process before going raw, so that one in
    /// between still finds the handling; a failure undoes raw mode, then
    /// the handling.
    pub fn new(input: File, output: File) -> io::Result<Self> {
        os::Prompt::new(input, output).map(Self)
    }

    /// Writes `text` to the terminal; raw output needs CR LF.
    pub fn show(&mut self, text: &str) -> io::Result<()> {
        self.0.show(text)
    }

    /// The next key typed, the terminal gone, or the status an ending
    /// recorded ends with. Any other failure is returned.
    pub fn read_input(&mut self) -> io::Result<Input> {
        self.0.read_input()
    }

    /// Reads the answer, then restores the terminal and the handling. An
    /// ending recorded any time before that, even after Enter, wins over
    /// the answer, as one during the wait does.
    pub fn answer(self) -> io::Result<Answer> {
        self.0.answer()
    }
}

/// Opens a nested-start prompt (#139) on `input` and `output`, shows `text`
/// and answers it. A hang-up anywhere, in opening either terminal, going raw,
/// showing the text or reading, answers [`Answer::Gone`], as a lost terminal
/// does; any other failure is returned.
pub fn ask(input: io::Result<File>, output: io::Result<File>, text: &str) -> io::Result<Answer> {
    open_and_ask(input, output, text).or_else(|error| {
        if hung_up(&error) {
            Ok(Answer::Gone)
        } else {
            Err(error)
        }
    })
}

fn open(input: io::Result<File>, output: io::Result<File>) -> io::Result<Prompt> {
    Prompt::new(input?, output?)
}

fn open_and_ask(
    input: io::Result<File>,
    output: io::Result<File>,
    text: &str,
) -> io::Result<Answer> {
    let mut prompt = open(input, output)?;
    prompt.show(text)?;
    prompt.answer()
}

#[cfg(target_os = "linux")]
#[path = "terminal.linux.rs"]
mod linux;
#[cfg(unix)]
#[path = "terminal.unix.rs"]
mod unix;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "terminal.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "terminal.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
