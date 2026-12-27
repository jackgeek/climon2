//! The terminal on Linux and macOS (#20): termios raw mode, signals through
//! `signal_hook`, file-status flags while bridging, and the nested-start
//! prompt's own signal handlers (#139). What only one of them needs is
//! `super::os::…`: `terminal.linux.rs` and `terminal.macos.rs`.
use crate::waiting::{Interest, Watch};
/// On Unix a lone Escape, or the start of a paste marker, waits for the next
/// byte, as it always has (#328): a program on a Unix terminal reads an
/// Escape followed by a byte that starts no sequence it knows as two keys.
pub(super) const LONE_ESCAPE: Option<std::time::Duration> = None;
use climon2_core::{
    protocol::TerminalSize,
    session::{Answer, Input},
};
use signal_hook::{SigId, consts::signal::*};
use std::{
    fs::File,
    io::{self, Read, Write},
    mem::MaybeUninit,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    sync::{
        Arc, Mutex, Once,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

pub(super) fn require_ttys() -> io::Result<()> {
    if unsafe { libc::isatty(0) == 1 && libc::isatty(1) == 1 } {
        return Ok(());
    }
    Err(io::Error::other("c2 exec needs a terminal"))
}

/// An owned duplicate; closing it never closes the process's stdin.
pub(super) fn input() -> io::Result<File> {
    duplicate(0)
}

fn duplicate(fd: i32) -> io::Result<File> {
    let fd = crate::syscall::checked(unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) })?;
    Ok(unsafe { File::from_raw_fd(fd) })
}

pub(super) fn size(terminal: &File) -> io::Result<TerminalSize> {
    let mut size = MaybeUninit::<libc::winsize>::uninit();
    crate::syscall::checked(unsafe {
        libc::ioctl(terminal.as_raw_fd(), libc::TIOCGWINSZ, size.as_mut_ptr())
    })?;
    let size = unsafe { size.assume_init() };
    Ok(TerminalSize {
        cols: size.ws_col,
        rows: size.ws_row,
    }
    .initial())
}

struct SavedTerminal {
    terminal: File,
    saved: libc::termios,
}

impl SavedTerminal {
    /// Best effort: a drop or the panic hook restores, with no one to report a failure to.
    fn restore(&self) {
        unsafe { libc::tcsetattr(self.terminal.as_raw_fd(), libc::TCSANOW, &self.saved) };
    }
}

static ACTIVE: Mutex<Option<Arc<SavedTerminal>>> = Mutex::new(None);
static PANIC_HOOK: Once = Once::new();

fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            if let Ok(active) = ACTIVE.lock()
                && let Some(saved) = active.as_ref()
            {
                saved.restore();
            }
            previous(panic);
        }));
    });
}

pub(super) struct RawModeGuard(Arc<SavedTerminal>);

impl RawModeGuard {
    /// Enter only after Attached. Restore termios only, never screen state.
    pub(super) fn new(terminal: &File) -> io::Result<Self> {
        install_panic_hook();
        let mut active = ACTIVE
            .lock()
            .map_err(|_| io::Error::other("terminal lock poisoned"))?;
        if active.is_some() {
            return Err(io::Error::other("raw terminal already owned"));
        }
        let saved = Arc::new(enter_raw(terminal)?);
        *active = Some(saved.clone());
        Ok(Self(saved))
    }
}

fn enter_raw(terminal: &File) -> io::Result<SavedTerminal> {
    let saved = save(terminal)?;
    let mut raw = saved.saved;
    unsafe { libc::cfmakeraw(&mut raw) };
    crate::syscall::checked(unsafe {
        libc::tcsetattr(saved.terminal.as_raw_fd(), libc::TCSANOW, &raw)
    })?;
    Ok(saved)
}

fn save(terminal: &File) -> io::Result<SavedTerminal> {
    let terminal = duplicate(terminal.as_raw_fd())?;
    let mut saved = MaybeUninit::uninit();
    crate::syscall::checked(unsafe { libc::tcgetattr(terminal.as_raw_fd(), saved.as_mut_ptr()) })?;
    Ok(SavedTerminal {
        terminal,
        saved: unsafe { saved.assume_init() },
    })
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        self.0.restore();
        if let Ok(mut active) = ACTIVE.lock() {
            *active = None;
        }
    }
}

/// SIGHUP, SIGINT and SIGTERM: what stops a client.
pub(super) const STOPPING_SIGNALS: &[u32] = &[SIGHUP as u32, SIGINT as u32, SIGTERM as u32];

pub(super) struct Signals {
    resize: Arc<AtomicBool>,
    termination: Arc<AtomicUsize>,
    registrations: Vec<SigId>,
    /// The daemon's self-pipe: readable once a signal its session loop
    /// waits for arrived.
    wakes: Option<UnixStream>,
}

impl Signals {
    pub(super) fn client() -> io::Result<Self> {
        let mut signals = Self::empty();
        signals.register_resize()?;
        for &signal in STOPPING_SIGNALS {
            signals.register_termination(signal as libc::c_int)?;
        }
        Ok(signals)
    }

    /// The daemon ignores HUP/INT/PIPE and handles TERM like client loss.
    pub(super) fn daemon() -> io::Result<Self> {
        let mut signals = Self::empty();
        for signal in [SIGHUP, SIGINT, SIGPIPE] {
            signals
                .registrations
                .push(unsafe { signal_hook::low_level::register(signal, || {})? });
        }
        signals.register_termination(SIGTERM)?;
        signals.register_wakes(&[SIGTERM, SIGCHLD])?;
        Ok(signals)
    }

    /// Each of `wakes` makes the self-pipe readable. A signal's actions run
    /// in the order they were registered, so a termination is registered
    /// before its wake: a loop the wake starts finds the termination.
    fn register_wakes(&mut self, wakes: &[i32]) -> io::Result<()> {
        let (read, write) = UnixStream::pair()?;
        read.set_nonblocking(true)?;
        self.wakes = Some(read);
        wakes
            .iter()
            .try_for_each(|&signal| self.register_wake(signal, &write))
    }

    fn register_wake(&mut self, signal: i32, write: &UnixStream) -> io::Result<()> {
        let write = write.try_clone()?;
        self.registrations
            .push(signal_hook::low_level::pipe::register(signal, write)?);
        Ok(())
    }

    pub(super) fn watch(&self) -> Watch<'_> {
        self.wakes.as_ref().map_or_else(Watch::idle, |wakes| {
            Watch::new(wakes.as_fd(), Interest::Read)
        })
    }

    pub(super) fn take_wakes(&self) {
        let Some(mut wakes) = self.wakes.as_ref() else {
            return;
        };
        // Ends once the pipe is empty, with the error that says so.
        let _ = io::copy(&mut wakes, &mut io::sink());
    }

    fn empty() -> Self {
        Self {
            resize: Arc::default(),
            termination: Arc::default(),
            registrations: Vec::new(),
            wakes: None,
        }
    }

    fn register_resize(&mut self) -> io::Result<()> {
        self.registrations
            .push(signal_hook::flag::register(SIGWINCH, self.resize.clone())?);
        Ok(())
    }

    fn register_termination(&mut self, signal: i32) -> io::Result<()> {
        let value = usize::try_from(signal).map_err(io::Error::other)?;
        self.registrations.push(signal_hook::flag::register_usize(
            signal,
            self.termination.clone(),
            value,
        )?);
        Ok(())
    }

    pub(super) fn take_resize(&self) -> bool {
        self.resize.swap(false, Ordering::SeqCst)
    }

    /// Unix terminals have no Ctrl+Break (#326).
    pub(super) fn take_break(&self) -> bool {
        false
    }

    pub(super) fn termination_signal(&self) -> Option<u32> {
        let signal = self.termination.load(Ordering::SeqCst);
        std::num::NonZeroU32::new(u32::try_from(signal).ok()?).map(std::num::NonZeroU32::get)
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        for registration in self.registrations.drain(..) {
            signal_hook::low_level::unregister(registration);
        }
    }
}

/// The single owner of the terminal's file-status flags while bridging. Both originals
/// are captured before either changes, because stdin and stdout may share one open-file
/// description, and are restored through owned duplicates, so closing the bridge's
/// descriptors can never skip or misdirect restoration.
struct Nonblocking {
    saved: [(OwnedFd, i32); 2],
}

impl Nonblocking {
    fn new(input: BorrowedFd<'_>, output: BorrowedFd<'_>) -> io::Result<Self> {
        let guard = Self {
            saved: [save_flags(input)?, save_flags(output)?],
        };
        guard.apply()?;
        Ok(guard)
    }

    fn apply(&self) -> io::Result<()> {
        for (fd, flags) in &self.saved {
            set_flags(fd, flags | libc::O_NONBLOCK)?;
        }
        Ok(())
    }
}

/// Each open file gets its flags back, then the platform lets it go:
/// on macOS one left non-blocking waits for its unread output to drain, so
/// a last close at exit cannot throw away the end of the last frame
/// (#1120); Linux keeps that output, so nothing waits.
impl Drop for Nonblocking {
    fn drop(&mut self) {
        for (fd, flags) in self.saved.iter().rev() {
            let _ = set_flags(fd, *flags);
            super::os::drain_unread(fd.as_fd(), *flags);
        }
    }
}

fn save_flags(fd: BorrowedFd<'_>) -> io::Result<(OwnedFd, i32)> {
    let flags = crate::syscall::checked(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) })?;
    Ok((fd.try_clone_to_owned()?, flags))
}

fn set_flags(fd: &OwnedFd, flags: i32) -> io::Result<()> {
    if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Nothing changes: SIGINT already ends a waiting prompt's process,
/// and its shell reports 130, as Windows' `end_on_interrupt` does.
pub(super) fn end_on_interrupt(_status: u32) -> io::Result<()> {
    Ok(())
}

/// A terminal read failing because the terminal was lost (EIO), which,
/// like EOF, is a hang-up.
pub(super) fn hung_up(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::EIO)
}

/// A terminal read, a lost terminal reading as a hang-up: like EOF, 0
/// bytes.
fn read_terminal(terminal: &mut File, bytes: &mut [u8]) -> io::Result<usize> {
    terminal.read(bytes).or_else(|error| {
        if hung_up(&error) {
            return Ok(0);
        }
        Err(error)
    })
}

/// The terminal while a client bridges it or the monitor owns it (#285):
/// input read and output written without blocking, each with the wait
/// slot that is ready when it can make progress. Reading 0 bytes means
/// the terminal hung up.
pub(super) struct Bridged {
    input: File,
    /// An owned duplicate of stdout: the same open-file description, so
    /// the same flags.
    output: File,
    _flags: Nonblocking,
}

impl Bridged {
    pub(super) fn new(input: File) -> io::Result<Self> {
        let output = File::from(io::stdout().as_fd().try_clone_to_owned()?);
        let flags = Nonblocking::new(input.as_fd(), output.as_fd())?;
        Ok(Self {
            input,
            output,
            _flags: flags,
        })
    }

    pub(super) fn watch_input(&self) -> Watch<'_> {
        Watch::new(self.input.as_fd(), Interest::Read)
    }

    pub(super) fn watch_output(&self) -> Watch<'_> {
        Watch::new(self.output.as_fd(), Interest::Write)
    }

    pub(super) fn size(&self) -> io::Result<TerminalSize> {
        size(&self.input)
    }
}

impl Read for Bridged {
    /// A lost terminal reads as a hang-up error; like EOF it is a silent HUP.
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        read_terminal(&mut self.input, bytes)
    }
}

impl Write for Bridged {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.output.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

/// `tcflush` drops the lines typed and the one that has not ended.
pub(super) fn discard_input(terminal: &File) -> io::Result<()> {
    crate::syscall::checked(unsafe { libc::tcflush(terminal.as_raw_fd(), libc::TCIFLUSH) })
        .map(drop)
}

/// A terminal that is not raw gives whole lines to any reader.
pub(super) type LineInput = Bridged;

/// A terminal here shows UTF-8 text and carries out sequences as it is.
pub(super) struct Utf8Output;

impl Utf8Output {
    pub(super) fn new(_output: &File) -> io::Result<Self> {
        Ok(Self)
    }
}

/// An owned duplicate of stdout; closing it never closes the process's
/// stdout.
pub(super) fn output() -> io::Result<File> {
    duplicate(1)
}

/// `poll` for room, with no wait. A lost terminal or a pipe with no reader
/// is ready, since a write to it fails at once. An output that `poll`
/// cannot answer for is not known to be stopped, so it counts as taking.
pub(super) fn takes_output(output: &File) -> bool {
    let mut room = [Watch::new(output.as_fd(), Interest::Write)];
    let ready = crate::waiting::wait(&mut room, std::time::Duration::ZERO);
    !matches!(ready, Ok(0))
}

/// How long one wait for room on a full terminal lasts before the write
/// is tried again.
const ROOM: std::time::Duration = std::time::Duration::from_millis(250);

/// A terminal's output that waits for room, as a blocking terminal makes
/// a writer wait. Stdin and stdout of a terminal share one open file,
/// so the output is non-blocking whenever [`Bridged`] holds the input,
/// and a terminal that is not read fills: a macOS terminal holds about
/// a kilobyte, less than one frame. A write it has no room for now
/// waits until it has, and carries on where it stopped, instead of
/// failing mid-frame (#1032). Waiting never ends on its own: a
/// terminal that is gone takes its next write as an error.
pub(super) struct ScreenOutput(File);

impl From<File> for ScreenOutput {
    fn from(output: File) -> Self {
        Self(output)
    }
}

impl ScreenOutput {
    /// Waits until the terminal has room, or a while: a wait a signal
    /// interrupts ends early, and the write is tried again either way.
    fn room(&self) -> io::Result<()> {
        let mut watches = [Watch::new(self.0.as_fd(), Interest::Write)];
        match crate::waiting::wait(&mut watches, ROOM) {
            Err(error) if matches!(error.kind(), io::ErrorKind::Interrupted) => Ok(()),
            waited => waited.map(drop),
        }
    }
}

impl Write for ScreenOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        loop {
            match self.0.write(bytes) {
                Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock) => {
                    self.room()?;
                }
                written => return written,
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// How long a prompt waits for input before it looks at its signals
/// again.
const PROMPT_POLL: std::time::Duration = std::time::Duration::from_millis(50);

/// The terminal while `exec` waits for an answer to its nested-start
/// prompt (#139): raw, with input typed before it discarded, read one
/// byte at a time so that nothing after the answer is taken. A hang-up,
/// interrupt, quit or termination signal ends the wait instead of the
/// process, so dropping the prompt always restores the terminal.
/// Fields drop in order: the terminal is restored before the signals'
/// earlier dispositions are.
pub(super) struct Prompt {
    raw: RawModeGuard,
    signals: PromptSignals,
    input: File,
    output: File,
}

impl Prompt {
    /// The handlers go in before raw mode, so a signal in between still
    /// finds one; a failure undoes raw mode, then the dispositions.
    pub(super) fn new(input: File, output: File) -> io::Result<Self> {
        let signals = PromptSignals::install()?;
        let raw = RawModeGuard::new(&input)?;
        discard_input(&input)?;
        Ok(Self {
            raw,
            signals,
            input,
            output,
        })
    }

    /// Reads the answer, then restores the terminal and the signals'
    /// dispositions. A signal recorded any time before that, even after
    /// Enter, ends exec as one during the wait does.
    pub(super) fn answer(mut self) -> io::Result<Answer> {
        let answer = Answer::read(|| self.read_input())?;
        let Self { raw, signals, .. } = self;
        drop(raw);
        Ok(answer.or_ended(signals.restore().map(|signal| 128 + signal)))
    }

    /// Writes `text` to the terminal; raw output needs CR LF.
    pub(super) fn show(&mut self, text: &str) -> io::Result<()> {
        self.output.write_all(text.as_bytes())
    }

    /// The next byte typed, a hang-up, or the status `128 + signal`.
    pub(super) fn read_input(&mut self) -> io::Result<Input> {
        loop {
            if let Some(input) = self.look()? {
                return Ok(input);
            }
        }
    }

    /// The status of a recorded signal, else what comes within one poll.
    fn look(&mut self) -> io::Result<Option<Input>> {
        match received() {
            Some(signal) => Ok(Some(Input::Ended(128 + signal))),
            None => self.wait_key(),
        }
    }

    /// The next key, if one comes within the poll.
    fn wait_key(&mut self) -> io::Result<Option<Input>> {
        let mut watch = [Watch::new(self.input.as_fd(), Interest::Read)];
        if crate::waiting::wait(&mut watch, PROMPT_POLL)? == 0 {
            return Ok(None);
        }
        self.read_key().map(Some)
    }

    fn read_key(&mut self) -> io::Result<Input> {
        let mut key = [0u8];
        match read_terminal(&mut self.input, &mut key)? {
            0 => Ok(Input::Gone),
            _ => Ok(Input::Key(key[0])),
        }
    }
}

/// The signals that would end a prompt's process from the terminal or
/// `kill`.
const PROMPT_SIGNALS: [libc::c_int; 4] = [SIGHUP, SIGINT, SIGQUIT, SIGTERM];

/// The last of [`PROMPT_SIGNALS`] a prompt received; zero before any.
/// One prompt at a time: it owns the raw terminal.
static PROMPT_SIGNAL: AtomicUsize = AtomicUsize::new(0);

extern "C" fn record_prompt_signal(signal: libc::c_int) {
    PROMPT_SIGNAL.store(
        usize::try_from(signal).unwrap_or_default(),
        Ordering::SeqCst,
    );
}

/// The signal a prompt last recorded.
fn received() -> Option<u32> {
    let signal = PROMPT_SIGNAL.load(Ordering::SeqCst);
    std::num::NonZeroU32::new(u32::try_from(signal).ok()?).map(std::num::NonZeroU32::get)
}

/// A prompt's own handler for each of [`PROMPT_SIGNALS`] not ignored on
/// entry, which stays ignored, as POSIX shells leave background jobs'
/// SIGINT and SIGQUIT; and the dispositions it replaced, which dropping
/// it puts back exactly, a default action included. Without
/// `SA_RESTART`, a signal also cuts the prompt's wait short.
struct PromptSignals {
    replaced: Vec<(libc::c_int, libc::sigaction)>,
}

impl PromptSignals {
    fn install() -> io::Result<Self> {
        PROMPT_SIGNAL.store(0, Ordering::SeqCst);
        let mut signals = Self {
            replaced: Vec::new(),
        };
        for signal in PROMPT_SIGNALS {
            signals.replaced.extend(handle(signal)?);
        }
        Ok(signals)
    }

    /// Puts the dispositions back: the signal recorded until then.
    fn restore(self) -> Option<u32> {
        drop(self);
        received()
    }
}

/// Records `signal` unless it is ignored: the disposition replaced.
fn handle(signal: libc::c_int) -> io::Result<Option<(libc::c_int, libc::sigaction)>> {
    if disposition(signal)?.sa_sigaction == libc::SIG_IGN {
        return Ok(None);
    }
    Ok(Some((signal, record(signal)?)))
}

fn disposition(signal: libc::c_int) -> io::Result<libc::sigaction> {
    // SAFETY: an all-zero sigaction is a valid, empty one, which the
    // call overwrites.
    let mut current: libc::sigaction = unsafe { std::mem::zeroed() };
    crate::syscall::checked(unsafe { libc::sigaction(signal, std::ptr::null(), &mut current) })?;
    Ok(current)
}

/// Makes the prompt's handler record `signal`: the disposition it
/// replaced.
fn record(signal: libc::c_int) -> io::Result<libc::sigaction> {
    // SAFETY: an all-zero sigaction is a valid, empty one.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = record_prompt_signal as *const () as libc::sighandler_t;
    let mut replaced: libc::sigaction = unsafe { std::mem::zeroed() };
    // SAFETY: both point at live sigactions; the handler only stores an
    // atomic.
    crate::syscall::checked(unsafe {
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(signal, &action, &mut replaced)
    })?;
    Ok(replaced)
}

impl Drop for PromptSignals {
    fn drop(&mut self) {
        for (signal, replaced) in self.replaced.iter().rev() {
            // SAFETY: a disposition sigaction itself reported.
            unsafe { libc::sigaction(*signal, replaced, std::ptr::null_mut()) };
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::{File, FromRawFd, Input, Prompt, Write};
    use std::io;

    /// #139: a prompt nobody answers looks at its signals again after each
    /// poll, and still reads a key typed later. Nothing is typed until the
    /// poll has ended empty, so a slow machine only makes it longer (#1189).
    #[test]
    fn a_prompts_poll_ends_with_nothing_typed_and_a_later_key_is_read() {
        let (mut master, slave) = pty();
        let mut prompt = Prompt::new(slave.try_clone().unwrap(), slave).unwrap();
        assert_eq!(prompt.look().unwrap(), None);
        master.write_all(b"y").unwrap();
        assert_eq!(prompt.read_input().unwrap(), Input::Key(b'y'));
    }

    /// A new pseudoterminal: its master, then its slave.
    pub(in crate::terminal) fn pty() -> (File, File) {
        let (mut master, mut slave) = (-1, -1);
        let _allocation = crate::pty::allocation().unwrap();
        let null = std::ptr::null_mut();
        // SAFETY: openpty writes both descriptors, which are then owned
        // by the files alone; it accepts null for the rest.
        unsafe {
            let opened = libc::openpty(&mut master, &mut slave, null, null.cast(), null.cast());
            assert_eq!(opened, 0, "{}", io::Error::last_os_error());
            (File::from_raw_fd(master), File::from_raw_fd(slave))
        }
    }

    /// EXT-03: a terminal read that fails because the terminal is lost
    /// reads 0 bytes, as end of file does: a pseudoterminal's master read
    /// fails with EIO on Linux once its slave is closed.
    #[test]
    fn a_lost_terminal_reads_nothing() {
        let (mut master, slave) = pty();
        drop(slave);
        let mut bytes = [0u8; 8];
        assert_eq!(super::read_terminal(&mut master, &mut bytes).unwrap(), 0);
    }

    /// EXT-03 (Monitor layer): a terminal read failing with EIO, as Linux
    /// fails it while hanging a terminal up, is a hang-up; any other
    /// failure is not.
    #[test]
    fn only_eio_is_a_hang_up() {
        assert!(super::hung_up(&io::Error::from_raw_os_error(libc::EIO)));
        assert!(!super::hung_up(&io::Error::from_raw_os_error(libc::EBADF)));
        assert!(!super::hung_up(&io::Error::other("no OS error")));
    }
}
