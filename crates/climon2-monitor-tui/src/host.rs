//! The host terminal while the monitor owns it, through the platform terminal
//! seam: termios and signals there, the monitor's own modes here.
use climon2_core::protocol::TerminalSize;
use climon2_platform::{
    terminal::{self, Bridged, RawModeGuard, Signals},
    waiting::{self, Watch},
};
use std::{
    fs::File,
    io::{self, Read, Write},
    time::Duration,
};

use crate::{
    queries::{self, Asked, Attributes},
    title,
};

/// The monitor's own alternate screen, saving the shell's cursor, then
/// bracketed paste, SGR mouse reporting of buttons and drags, and focus
/// reporting.
const ENTER: &[u8] = b"\x1b[?1049h\x1b[?2004h\x1b[?1000h\x1b[?1002h\x1b[?1006h\x1b[?1004h";
/// Leaves the alternate screen, restoring the shell's cursor.
const LEAVE: &[u8] = b"\x1b[?1049l";
/// How long one wait for host input, or room for host output, lasts before
/// signals are checked again, and the wait for what follows an Escape in
/// [`read_on`].
const TICK: Duration = Duration::from_millis(20);
/// The most one read of host input takes, before [`read_on`] goes on.
const READ_BYTES: usize = 4096;
const ESC: u8 = 0x1b;
/// The least input that fills a host's terminal: macOS holds `TTYHOG - 2`
/// bytes unread, Linux 4,095.
const FULL: usize = 1022;

/// Why the monitor leaves through its clean path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Ending {
    /// Prefix+x.
    Exit,
    /// A catchable termination signal.
    Signal(u32),
}

impl Ending {
    pub(crate) fn status(self) -> u32 {
        match self {
            Self::Exit => 0,
            Self::Signal(signal) => 128 + signal,
        }
    }
}

/// What happened at the host since the last event.
pub(crate) enum Event<'a> {
    End(Ending),
    Resize(TerminalSize),
    /// Ctrl+Break, from a Windows console that reports it as an event.
    Break,
    /// Raw host input, exactly as read.
    Input(&'a [u8]),
    Idle,
}

/// Field order is drop order: what the monitor turned on is undone first,
/// then termios is restored before the signal handlers go, so a late
/// signal cannot strand the host in raw mode.
pub(crate) struct Host {
    restore: Restore,
    _raw: RawModeGuard,
    signals: Signals,
    /// Host input, and stdout, neither of which blocks (#285).
    terminal: Bridged,
    /// The documented normal-shell baseline for the host's size at entry:
    /// the release of a presentation that never entered an alternate
    /// screen.
    baseline: Vec<u8>,
    /// One read, and room for what [`read_on`] adds to it.
    buffer: [u8; 2 * READ_BYTES],
    /// When the monitor's own queries went (#854).
    asked: Asked,
    /// Whether host input read so far held the last answer to them.
    attributes: Attributes,
    /// A termination signal was reported: it stays caught, and later ones
    /// change nothing, so host input is read again (#118).
    signalled: bool,
}

impl Host {
    /// Signals are caught before raw mode, and raw mode precedes any mode
    /// change. The host's title is saved first (#1504), and the monitor's
    /// own `queries` go in the write that enters the alternate screen
    /// (#854).
    pub(crate) fn enter(queries: &[u8]) -> io::Result<(Self, TerminalSize)> {
        let input = terminal::input()?;
        let size = terminal::size(&input)?;
        let mut host = Self::owning(input, size)?;
        let mut output = Output::queued(title::PUSH);
        output.queue(ENTER);
        output.queue(queries);
        host.finish(&mut output)?;
        host.asked = Asked::now(queries::clock());
        Ok((host, size))
    }

    /// `bytes` undo what the monitor's answers turned on so far (#854): every
    /// release sends them before it leaves the alternate screen.
    pub(crate) fn restores(&mut self, bytes: Vec<u8>) {
        self.restore.0 = bytes;
    }

    fn owning(terminal: File, size: TerminalSize) -> io::Result<Self> {
        let signals = Signals::client()?;
        let raw = RawModeGuard::new(&terminal)?;
        Ok(Self {
            restore: Restore::default(),
            _raw: raw,
            signals,
            terminal: Bridged::new(terminal)?,
            baseline: climon2_monitor::baseline(size),
            buffer: [0u8; 2 * READ_BYTES],
            asked: Asked::now(queries::clock()),
            attributes: Attributes::default(),
            // No signal yet. Spelled `bool::default()`, false: a line
            // holding only a literal has no coverage region of its own.
            signalled: bool::default(),
        })
    }

    /// Reads and drops host input until the last answer to the monitor's
    /// own queries, primary device attributes, has arrived, or until
    /// [`queries::WAIT`] after the queries went: an answer that arrived
    /// after the release would reach the shell as typed input, which the
    /// host's terminal echoes (#1044). A failed wait or read ends it, since
    /// that host gives no more input.
    pub(crate) fn await_answers(&mut self) {
        while let Some(left) = self.unanswered() {
            if self.dropped_input(left.min(TICK)).is_err() {
                return;
            }
        }
    }

    /// How much longer the answers may take: none once they have all
    /// arrived or the wait for them is over.
    fn unanswered(&self) -> Option<Duration> {
        if self.attributes.answered() {
            return None;
        }
        queries::WAIT.checked_sub(self.asked.waited())
    }

    /// Waits up to `wait` for host input, and reads and drops any.
    fn dropped_input(&mut self, wait: Duration) -> io::Result<()> {
        if input_within(&self.terminal, wait)? {
            self.dropped_read()?;
        }
        Ok(())
    }

    /// Reads host input and drops it: input a ready slot did not hold
    /// after all is none.
    fn dropped_read(&mut self) -> io::Result<()> {
        dropped(self.read())
    }

    /// Finishes what `output` holds, then returns the host to the
    /// documented normal-shell baseline, then restores termios once the
    /// bytes are out; the caller sends the root clear and restores the
    /// title after it (#114, #1504). The
    /// baseline resets margins and origin mode, which home the cursor, so
    /// it is applied on the monitor's alternate screen and leaving that
    /// screen restores the shell's cursor.
    pub(crate) fn release(mut self, mut output: Output) -> io::Result<()> {
        #[cfg(feature = "test-hooks")]
        climon2_monitor::hooks::stall("release");
        output.queue(&std::mem::take(&mut self.restore.0));
        output.queue(&self.baseline);
        output.queue(LEAVE);
        self.finish(&mut output)
    }

    /// Writes everything `output` holds, waiting for room as long as that
    /// takes: only outside the event loop, whose end the final host phase
    /// bounds.
    fn finish(&mut self, output: &mut Output) -> io::Result<()> {
        loop {
            self.write(output)?;
            if output.idle() {
                return Ok(());
            }
            let mut watches = [output.watch(&self.terminal)];
            waiting::wait(&mut watches, TICK).or_else(interrupted)?;
        }
    }

    /// Writes as much of `output` as the host takes now, without waiting.
    pub(crate) fn write(&mut self, output: &mut Output) -> io::Result<()> {
        output.write(&mut self.terminal)
    }

    /// The next thing to act on: the first termination signal, once, then
    /// resizes, then Ctrl+Break, then host input. Waiting for input also ends once the host
    /// has room for `output`.
    pub(crate) fn next(&mut self, output: &Output) -> io::Result<Event<'_>> {
        let signal = self.signals.termination_signal();
        if let Some(signal) = signal.filter(|_| !self.signalled) {
            self.signalled = true;
            return Ok(Event::End(Ending::Signal(signal)));
        }
        if self.signals.take_resize() {
            return self.terminal.size().map(Event::Resize);
        }
        if self.signals.take_break() {
            return Ok(Event::Break);
        }
        self.input(output)
    }

    /// Host input is read only once its wait slot is ready: a background
    /// job's read fails at once (EIO). Input a ready slot did not hold after
    /// all, as a Windows console slot may not, is idle.
    fn input(&mut self, output: &Output) -> io::Result<Event<'_>> {
        if !self.readable(output)? {
            return Ok(Event::Idle);
        }
        match self.read() {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(Event::Idle),
            read => read.map(Event::Input),
        }
    }

    /// Waits one tick for input, or until the host has room for `output`,
    /// and says whether input is ready. A wait that a signal interrupts
    /// finds none, and the caller checks signals before waiting again.
    fn readable(&self, output: &Output) -> io::Result<bool> {
        let mut watches = [self.terminal.watch_input(), output.watch(&self.terminal)];
        #[cfg(feature = "test-hooks")]
        climon2_monitor::hooks::wait_failure().or_else(interrupted)?;
        waiting::wait(&mut watches, TICK).or_else(interrupted)?;
        Ok(watches[0].ready())
    }

    fn read(&mut self) -> io::Result<&[u8]> {
        let most = READ_BYTES;
        #[cfg(feature = "test-hooks")]
        let most = climon2_monitor::hooks::host_read(most);
        let comes = |terminal: &mut Bridged| input_within(terminal, TICK).unwrap_or_default();
        let count = read_on(&mut self.terminal, &mut self.buffer, most, comes)?;
        self.attributes.read(&self.buffer[..count]);
        match &self.buffer[..count] {
            [] => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the host terminal closed",
            )),
            bytes => Ok(bytes),
        }
    }
}

/// Whether input is ready at `terminal` within `wait`.
fn input_within(terminal: &Bridged, wait: Duration) -> io::Result<bool> {
    let mut watches = [terminal.watch_input()];
    waiting::wait(&mut watches, wait).or_else(interrupted)?;
    Ok(watches[0].ready())
}

/// Reads up to `most` bytes of host input into `buffer`, then on, a byte at
/// a time, while they end with an Escape and more input waits: the byte
/// after an Escape says whether it was pressed or begins a sequence, so an
/// Escape ends what is read only when nothing waits behind it (#2316). After
/// a read that emptied a full terminal, whose writer goes on only once there
/// is room, `comes` first waits a moment for that byte (#2367). A failure
/// to read on is met again by the next read.
fn read_on<R: Read>(
    input: &mut R,
    buffer: &mut [u8],
    most: usize,
    mut comes: impl FnMut(&mut R) -> bool,
) -> io::Result<usize> {
    let count = input.read(&mut buffer[..most])?;
    let emptied = count >= FULL;
    let more = |input: &mut R| !emptied || comes(input);
    Ok(read_past_escapes(input, buffer, count, more))
}

/// Reads on behind the first `count` bytes of `buffer`, a byte at a time,
/// while they end with an Escape and there may be `more`; gives the new
/// count.
fn read_past_escapes<R: Read>(
    input: &mut R,
    buffer: &mut [u8],
    mut count: usize,
    mut more: impl FnMut(&mut R) -> bool,
) -> usize {
    while buffer[..count].ends_with(&[ESC]) && more(input) {
        let next = buffer.get_mut(count..=count).unwrap_or_default();
        match input.read(next) {
            Ok(1) => count += 1,
            _ => break,
        }
    }
    count
}

/// A `read` of host input, dropped: one that would block read nothing, and
/// any other failure is the host's.
fn dropped(read: io::Result<&[u8]>) -> io::Result<()> {
    match read {
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
        read => read.map(drop),
    }
}

/// What undoes the kitty flag and Alt-sends-Escape the monitor turned on
/// (#854). A host dropped unreleased, as a panic unwinds, still sends it,
/// and its own title back with it (#1504), as well as it can: no one is left
/// to report a failure to. With nothing turned on, nothing is sent.
#[derive(Default)]
struct Restore(Vec<u8>);

impl Restore {
    /// What a host dropped unreleased is sent, if anything.
    fn unreleased(&self) -> Option<Vec<u8>> {
        (!self.0.is_empty()).then(|| [&self.0, title::POP].concat())
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        if let Some(bytes) = self.unreleased() {
            let _ = write_host(&bytes);
        }
    }
}

/// A wait a signal interrupted found nothing ready; any other failed wait
/// ends the monitor.
fn interrupted<T: Default>(error: io::Error) -> io::Result<T> {
    if error.kind() == io::ErrorKind::Interrupted {
        return Ok(T::default());
    }
    Err(io::Error::new(
        error.kind(),
        format!("cannot wait for host input: {error}"),
    ))
}

/// Bytes on their way to the host, in order: once queued, they are written
/// whole, however long the host takes (#285). Nothing here limits them, so
/// each caller of [`Output::queue`] says what bounds what it queues while a
/// host takes nothing (#1905): entering and releasing the host queue a fixed
/// set of writes once each, and the interface queues frames, attention
/// states, bells, clipboard writes and what its own queries' answers turn
/// on.
#[derive(Default)]
pub(crate) struct Output {
    bytes: Vec<u8>,
    written: usize,
}

impl Output {
    fn queued(bytes: &[u8]) -> Self {
        let mut output = Self::default();
        output.queue(bytes);
        output
    }

    /// `bytes` follow everything queued before them.
    pub(crate) fn queue(&mut self, bytes: &[u8]) {
        self.bytes.drain(..self.written);
        self.written = 0;
        self.bytes.extend_from_slice(bytes);
    }

    /// Whether everything queued has been written.
    pub(crate) fn idle(&self) -> bool {
        self.written == self.bytes.len()
    }

    /// What waits to be written.
    #[cfg(test)]
    pub(crate) fn pending(&self) -> &[u8] {
        &self.bytes[self.written..]
    }

    /// The wait slot that is ready once `terminal` has room for what waits:
    /// idle while nothing does.
    fn watch<'a>(&self, terminal: &'a Bridged) -> Watch<'a> {
        if self.idle() {
            return Watch::idle();
        }
        terminal.watch_output()
    }

    /// Writes until everything is written or `to` takes no more now. A
    /// write to a terminal of a nonempty buffer never returns 0.
    pub(crate) fn write(&mut self, to: &mut impl Write) -> io::Result<()> {
        while !self.idle() {
            match to.write(&self.bytes[self.written..]) {
                Ok(count) => self.written += count,
                Err(error) if later(&error) => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

/// A write that the host refused for now, to be tried again once it has
/// room.
fn later(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// Only the root clear and the title's restoration, once the host is
/// released, and what an unreleased host is sent ([`Restore`]) are written
/// to stdout directly: nothing else writes to it.
pub(crate) fn write_host(bytes: &[u8]) -> io::Result<()> {
    let mut output = io::stdout().lock();
    output.write_all(bytes)?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A host with room for `room` more bytes, taking at most `chunk` a
    /// write, then refusing with `refusal`.
    struct Slow {
        taken: Vec<u8>,
        room: usize,
        chunk: usize,
        refusal: io::ErrorKind,
    }

    impl Slow {
        fn new(room: usize, refusal: io::ErrorKind) -> Self {
            Self {
                taken: Vec::new(),
                room,
                chunk: 3,
                refusal,
            }
        }
    }

    impl Write for Slow {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.room == 0 {
                return Err(self.refusal.into());
            }
            let count = bytes.len().min(self.chunk).min(self.room);
            self.taken.extend_from_slice(&bytes[..count]);
            self.room -= count;
            Ok(count)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// #285 (pure supplement): queued bytes reach the host whole and in
    /// order, as much as it has room for at each write and never waiting
    /// for more: what it refuses for now waits, idle only once everything
    /// was written, and bytes queued meanwhile follow it.
    #[test]
    fn queued_bytes_are_written_in_order_as_the_host_takes_them() {
        for refusal in [io::ErrorKind::WouldBlock, io::ErrorKind::Interrupted] {
            let mut host = Slow::new(4, refusal);
            let mut output = Output::queued(b"frame-1");
            assert!(!output.idle());
            output.write(&mut host).unwrap();
            assert_eq!(host.taken, b"fram");
            assert!(!output.idle());
            output.queue(b"BEL");
            host.room = 5;
            output.write(&mut host).unwrap();
            assert_eq!(host.taken, b"frame-1BE");
            host.room = 100;
            output.write(&mut host).unwrap();
            assert_eq!(host.taken, b"frame-1BEL");
            assert!(output.idle());
            output.queue(b"frame-2");
            output.write(&mut host).unwrap();
            assert_eq!(host.taken, b"frame-1BELframe-2");
            assert!(output.idle());
        }
    }

    /// #854, #1504 (pure supplement): a host dropped unreleased is sent
    /// what undoes the modes turned on, then its own title back; nothing
    /// when none was turned on or the release already sent it.
    #[test]
    fn an_unreleased_host_gets_its_keyboard_and_title_back() {
        let mut restore = Restore(b"\x1b[<u".to_vec());
        assert_eq!(restore.unreleased().unwrap(), b"\x1b[<u\x1b[23;0t");
        restore.0.clear();
        assert_eq!(restore.unreleased(), None);
    }

    /// #1044 (pure supplement): host input read while waiting out the
    /// answers is dropped; a read that would block read nothing, and any
    /// other failure ends the wait.
    #[test]
    fn a_dropped_read_fails_only_with_the_host() {
        assert!(dropped(Ok(b"\x1b[?6c")).is_ok());
        assert!(dropped(Err(io::ErrorKind::WouldBlock.into())).is_ok());
        let failed = dropped(Err(io::ErrorKind::UnexpectedEof.into())).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::UnexpectedEof);
    }

    /// Host input that arrives as `chunks`, none of which one read crosses;
    /// then a read would block, or fails with `end`.
    struct Typed {
        chunks: VecDeque<&'static [u8]>,
        end: io::ErrorKind,
    }

    impl Read for Typed {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            let Some(chunk) = self.chunks.front_mut() else {
                return Err(self.end.into());
            };
            let count = chunk.read(bytes)?;
            if chunk.is_empty() {
                self.chunks.pop_front();
            }
            Ok(count)
        }
    }

    /// Everything the reads of `chunks` give, at most `most` bytes and the
    /// bytes read on each, until one fails with `end`.
    fn reads(chunks: &[&'static [u8]], most: usize, end: io::ErrorKind) -> Vec<Vec<u8>> {
        let mut input = Typed {
            chunks: chunks.iter().copied().collect(),
            end,
        };
        let mut buffer = [0u8; 8];
        let mut reads = Vec::new();
        loop {
            match read_on(&mut input, &mut buffer, most, |_| panic!("no wait")) {
                Ok(count) => reads.push(buffer[..count].to_vec()),
                Err(error) => {
                    assert_eq!(error.kind(), end);
                    return reads;
                }
            }
        }
    }

    /// INP-02 (pure supplement, #2316): a read that ends with an Escape
    /// goes on while more input waits, so no Escape of a report or a key is
    /// taken for a pressed one; with nothing behind it, or a host that
    /// failed, the Escape is given at once. Any other read stays as it is,
    /// and a run of Escapes longer than the buffer ends with it.
    #[test]
    fn inp_02_a_read_ends_with_an_escape_only_when_nothing_waits_behind_it() {
        let blocked = io::ErrorKind::WouldBlock;
        assert_eq!(
            reads(&[b"ab\x1b[<65;1;2M"], 3, blocked),
            [&b"ab\x1b["[..], b"<65", b";1;", b"2M"]
        );
        assert_eq!(
            reads(&[b"a\x1b", b"[A"], 4, blocked),
            [&b"a\x1b["[..], b"A"]
        );
        assert_eq!(reads(&[b"\x1b\x1bq"], 1, blocked), [b"\x1b\x1bq"]);
        for end in [blocked, io::ErrorKind::UnexpectedEof] {
            assert_eq!(reads(&[b"a\x1b"], 4, end), [b"a\x1b"]);
        }
        assert_eq!(reads(&[b"abcd"], 2, blocked), [b"ab", b"cd"]);
        assert_eq!(reads(&[&[ESC; 9]], 4, blocked), [&[ESC; 8][..], &[ESC][..]]);
    }

    /// What [`read_on`] gives of a read of `length` bytes ending with an
    /// Escape, and then of `rest`, which comes only while it is waited for;
    /// and how often it waited. A read past `rest` fails with `end`.
    fn waited(length: usize, rest: &[&'static [u8]], end: io::ErrorKind) -> (Vec<u8>, usize) {
        let mut first = vec![b'a'; length - 1];
        first.push(ESC);
        let mut input = Typed {
            chunks: VecDeque::from([&*first.leak()]),
            end,
        };
        let mut rest = rest.iter().copied();
        let mut waits = 0;
        let mut buffer = [0u8; 2 * READ_BYTES];
        let count = read_on(&mut input, &mut buffer, READ_BYTES, |input| {
            waits += 1;
            input.chunks.extend(rest.next());
            !input.chunks.is_empty()
        })
        .unwrap();
        (buffer[length - 1..count].to_vec(), waits)
    }

    /// INP-02 (pure supplement, #2367): an Escape that ends a read which
    /// emptied a full terminal is given after one wait that brings nothing,
    /// also where the host failed meanwhile, and what comes during the wait
    /// goes with it: the rest of a sequence, a separate key, or another
    /// Escape, which is waited behind in turn. Behind a shorter read nothing
    /// is waited for.
    #[test]
    fn inp_02_an_escape_that_empties_a_full_terminal_waits_once_for_its_rest() {
        let (blocked, closed) = (io::ErrorKind::WouldBlock, io::ErrorKind::UnexpectedEof);
        for length in [1022, 4095, 4096] {
            for end in [blocked, closed] {
                assert_eq!(waited(length, &[], end), (b"\x1b".to_vec(), 1));
            }
            let whole = waited(length, &[b"["], blocked);
            assert_eq!(whole, (b"\x1b[".to_vec(), 1));
            assert_eq!(waited(length, &[b"q"], blocked), (b"\x1bq".to_vec(), 1));
            let twice = waited(length, &[b"\x1b"], blocked);
            assert_eq!(twice, (b"\x1b\x1b".to_vec(), 2));
        }
        for length in [1, 1021] {
            assert_eq!(waited(length, &[b"["], blocked), (b"\x1b".to_vec(), 0));
        }
    }

    /// #285 (pure supplement): any other failure to write is the host's
    /// failure, and nothing more is written.
    #[test]
    fn a_failed_host_write_is_returned() {
        let mut host = Slow::new(2, io::ErrorKind::BrokenPipe);
        let mut output = Output::queued(b"frame");
        let error = output.write(&mut host).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(host.taken, b"fr");
        assert!(!output.idle());
        assert!(Output::default().idle());
    }
}
