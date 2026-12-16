//! The client's console on Windows (#321; ADR 0003, "Client console";
//! docs/for-humans/windows/lifecycle.md, "Client console").
//!
//! `exec` and `attach` need console handles for stdin and stdout. Raw mode
//! turns off processed, line and echo input and quick edit, turns on VT
//! input, window input and extended flags, adds VT processing and no
//! automatic newline to output, and sets both code pages to UTF-8; every exit
//! path, a panic included, puts all four back.
//!
//! While a client bridges the console, one thread reads its input and one
//! writes its output, each through a bounded channel, and each signals a
//! manual-reset event the client's wait watches (ADR 0003, "Multiplexing").
//! Only key-down records become input: their characters are UTF-16, sent on
//! as UTF-8. A window-size record is a resize. Output is cut only between
//! whole UTF-8 characters.
//!
//! Console control events: Ctrl+C is a termination, as SIGINT is on Unix;
//! Ctrl+Break is a break the client passes on to the session (#326); close,
//! logoff and shutdown are a hang-up, which ends the client with 129, and the
//! handler holds the process until the client has ended itself. The key-up
//! record carrying ETX that Windows Terminal sends with Ctrl+Break is
//! ignored with every other key-up record, so it never arrives as Ctrl+C.
use crate::{
    notifier::Notifier,
    waiting::{self, Watch},
};
use climon2_core::{
    protocol::TerminalSize,
    session::{Answer, Input},
    utf8,
};
use std::{
    fs::File,
    io::{self, Read, Write},
    num::NonZeroU32,
    os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle},
    sync::{
        Arc, Mutex, Once,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_BROKEN_PIPE, ERROR_INVALID_HANDLE, FALSE, HANDLE, TRUE, WAIT_OBJECT_0,
            WAIT_TIMEOUT,
        },
        System::{
            Console::{
                CONSOLE_SCREEN_BUFFER_INFO, CTRL_BREAK_EVENT, CTRL_C_EVENT,
                DISABLE_NEWLINE_AUTO_RETURN, ENABLE_ECHO_INPUT, ENABLE_EXTENDED_FLAGS,
                ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT, ENABLE_QUICK_EDIT_MODE,
                ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
                ENABLE_WINDOW_INPUT, FlushConsoleInputBuffer, GetConsoleCP, GetConsoleMode,
                GetConsoleOutputCP, GetConsoleScreenBufferInfo, INPUT_RECORD, KEY_EVENT,
                ReadConsoleInputW, SetConsoleCP, SetConsoleCtrlHandler, SetConsoleMode,
                SetConsoleOutputCP, WINDOW_BUFFER_SIZE_EVENT,
            },
            Threading::{GetCurrentProcess, TerminateProcess, WaitForSingleObject},
        },
    },
    core::BOOL,
};

/// The UTF-8 code page.
const UTF8: u32 = 65001;
/// The Unix signal numbers whose termination statuses Windows events take:
/// 129 for a hang-up and 130 for an interrupt.
const HANGUP: u32 = 1;
const INTERRUPT: u32 = 2;
/// The most input records one read takes.
const RECORDS: usize = 128;
/// How long the input thread waits for input before it looks at its stop
/// flag again.
const INPUT_POLL: Duration = Duration::from_millis(50);
/// The most output one write queues, and how many writes the queue holds:
/// together the 64 KiB of output the bridge lets wait on Unix.
const OUTPUT_CHUNK: usize = 16 * 1024;
const QUEUED: usize = 4;
/// How long the end of a bridge waits for queued output to reach the console.
const DRAIN: Duration = Duration::from_secs(5);
/// How long the client holds a lone Escape, or the start of a paste marker,
/// before it passes it on as keys (#328). The session's pseudoconsole reads
/// an Escape and the byte after it, written together, as Alt with that byte,
/// so a held Escape must go on its own. 50 ms is longer than the gap between
/// the bytes of one sequence and shorter than a typist's next key.
pub const LONE_ESCAPE: Option<Duration> = Some(Duration::from_millis(50));

pub fn require_ttys() -> io::Result<()> {
    if console(&io::stdin()) && console(&io::stdout()) {
        return Ok(());
    }
    Err(io::Error::other("c2 exec needs a terminal"))
}

fn console(handle: &impl AsHandle) -> bool {
    mode(handle.as_handle()).is_ok()
}

fn mode(handle: BorrowedHandle<'_>) -> io::Result<u32> {
    let mut mode = 0u32;
    // SAFETY: a borrowed handle; the call writes one u32.
    check(unsafe { GetConsoleMode(raw(handle), &mut mode) })?;
    Ok(mode)
}

fn set_mode(handle: BorrowedHandle<'_>, mode: u32) -> io::Result<()> {
    // SAFETY: a borrowed handle.
    check(unsafe { SetConsoleMode(raw(handle), mode) })
}

fn raw(handle: BorrowedHandle<'_>) -> HANDLE {
    handle.as_raw_handle()
}

fn check(result: BOOL) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// An owned duplicate of the console's input; closing it never closes the
/// process's stdin.
pub fn input() -> io::Result<File> {
    let stdin = io::stdin();
    mode(stdin.as_handle())?;
    Ok(File::from(stdin.as_handle().try_clone_to_owned()?))
}

/// The console window's size. Only a console's output reports it, so this
/// asks stdout, whichever console handle it is given.
pub fn size(_terminal: &File) -> io::Result<TerminalSize> {
    window_size()
}

fn window_size() -> io::Result<TerminalSize> {
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: stdout's handle; the call writes one CONSOLE_SCREEN_BUFFER_INFO.
    check(unsafe { GetConsoleScreenBufferInfo(raw(io::stdout().as_handle()), &mut info) })?;
    let window = info.srWindow;
    Ok(TerminalSize {
        cols: extent(window.Left, window.Right),
        rows: extent(window.Top, window.Bottom),
    }
    .initial())
}

/// The cells from `first` to `last`, both included.
fn extent(first: i16, last: i16) -> u16 {
    u16::try_from(i32::from(last) - i32::from(first) + 1).unwrap_or_default()
}

/// Input mode for raw input: no processed, line or echo input and no quick
/// edit; VT input, window input and the extended flags quick edit needs.
fn raw_input(mode: u32) -> u32 {
    let cooked =
        ENABLE_PROCESSED_INPUT | ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_QUICK_EDIT_MODE;
    (mode & !cooked) | ENABLE_VIRTUAL_TERMINAL_INPUT | ENABLE_WINDOW_INPUT | ENABLE_EXTENDED_FLAGS
}

/// Output mode for raw output: VT processing, and no newline after the
/// last column.
fn raw_output(mode: u32) -> u32 {
    mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING | DISABLE_NEWLINE_AUTO_RETURN
}

/// What raw mode changed, and owned duplicates of the handles it changed.
struct SavedConsole {
    input: File,
    output: File,
    input_mode: u32,
    output_mode: u32,
    input_page: u32,
    output_page: u32,
}

impl SavedConsole {
    fn save(terminal: &File) -> io::Result<Self> {
        let output = File::from(io::stdout().as_handle().try_clone_to_owned()?);
        Ok(Self {
            input_mode: mode(terminal.as_handle())?,
            output_mode: mode(output.as_handle())?,
            input: terminal.try_clone()?,
            output,
            // SAFETY (both): no arguments; they only read the console.
            input_page: unsafe { GetConsoleCP() },
            output_page: unsafe { GetConsoleOutputCP() },
        })
    }

    fn enter_raw(&self) -> io::Result<()> {
        set_mode(self.input.as_handle(), raw_input(self.input_mode))?;
        set_mode(self.output.as_handle(), raw_output(self.output_mode))?;
        // SAFETY (both): code pages only.
        check(unsafe { SetConsoleCP(UTF8) })?;
        check(unsafe { SetConsoleOutputCP(UTF8) })
    }

    /// Best effort: a drop or the panic hook restores, with no one to report
    /// a failure to.
    fn restore(&self) {
        let _ = set_mode(self.input.as_handle(), self.input_mode);
        let _ = set_mode(self.output.as_handle(), self.output_mode);
        // SAFETY (both): code pages only.
        unsafe {
            SetConsoleCP(self.input_page);
            SetConsoleOutputCP(self.output_page);
        }
    }
}

static ACTIVE: Mutex<Option<Arc<SavedConsole>>> = Mutex::new(None);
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

pub struct RawModeGuard(Arc<SavedConsole>);

impl RawModeGuard {
    /// Enter only after Attached. Restores the console's modes and code
    /// pages, never its screen; a raw mode entered only in part is undone.
    pub fn new(terminal: &File) -> io::Result<Self> {
        install_panic_hook();
        let mut active = ACTIVE
            .lock()
            .map_err(|_| io::Error::other("terminal lock poisoned"))?;
        if active.is_some() {
            return Err(io::Error::other("raw terminal already owned"));
        }
        let saved = Arc::new(SavedConsole::save(terminal)?);
        saved.enter_raw().inspect_err(|_| saved.restore())?;
        *active = Some(saved.clone());
        Ok(Self(saved))
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        self.0.restore();
        if let Ok(mut active) = ACTIVE.lock() {
            *active = None;
        }
    }
}

/// Set by the input thread on a window-size record.
static RESIZED: AtomicBool = AtomicBool::new(false);
/// Set by the handler routine on Ctrl+Break.
static BROKE: AtomicBool = AtomicBool::new(false);
/// The Unix signal number of the last console control event that ends a
/// client; zero before any.
static TERMINATION: AtomicU32 = AtomicU32::new(0);

/// The console control events a process has heard of. Only the client
/// listens; the daemon is detached and has no console.
pub struct Signals;

impl Signals {
    pub fn daemon() -> io::Result<Self> {
        Ok(Self)
    }

    /// Listens for console control events with a handler routine, never the
    /// ignore flag, which the client's children would inherit.
    pub fn client() -> io::Result<Self> {
        // SAFETY: a handler routine that lives as long as the process.
        check(unsafe { SetConsoleCtrlHandler(Some(console_event), 1) })?;
        Ok(Self)
    }

    /// Whether the console was resized since the last look.
    pub fn take_resize(&self) -> bool {
        RESIZED.swap(false, Ordering::SeqCst)
    }

    /// Whether Ctrl+Break was pressed since the last look.
    pub fn take_break(&self) -> bool {
        BROKE.swap(false, Ordering::SeqCst)
    }

    /// 1 after close, logoff or shutdown and 2 after Ctrl+C, as Unix reports
    /// SIGHUP and SIGINT; never set in the daemon.
    pub fn termination_signal(&self) -> Option<u32> {
        NonZeroU32::new(TERMINATION.load(Ordering::SeqCst)).map(NonZeroU32::get)
    }
}

/// The status [`end_on_interrupt`] ends the process with; zero until it is
/// set.
static INTERRUPTED_STATUS: AtomicU32 = AtomicU32::new(0);

/// From now on a Ctrl+C or Ctrl+Break event ends this process at once with
/// `status`, as a waiting prompt's process should (#549): the default
/// handler would end it with `0xC000013A`. It is a handler routine, never
/// the ignore flag, which children would inherit.
pub fn end_on_interrupt(status: u32) -> io::Result<()> {
    INTERRUPTED_STATUS.store(status, Ordering::SeqCst);
    // SAFETY: a handler routine that lives as long as the process.
    check(unsafe { SetConsoleCtrlHandler(Some(interrupted), TRUE) })
}

/// Ends the process with the status [`end_on_interrupt`] set on Ctrl+C or
/// Ctrl+Break, and leaves every other event to the next handler.
unsafe extern "system" fn interrupted(event: u32) -> BOOL {
    if !matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        return FALSE;
    }
    // SAFETY: the process's own pseudo-handle; ending it never returns.
    unsafe {
        TerminateProcess(
            GetCurrentProcess(),
            INTERRUPTED_STATUS.load(Ordering::SeqCst),
        )
    };
    TRUE
}

/// The signal a console control event stands for; none for Ctrl+Break.
fn signal(event: u32) -> Option<u32> {
    match event {
        CTRL_C_EVENT => Some(INTERRUPT),
        CTRL_BREAK_EVENT => None,
        _ => Some(HANGUP),
    }
}

/// Records the event. After a hang-up the system ends the process as soon
/// as this returns, so it never does: the client sees the hang-up, restores
/// the console and exits 129 first.
unsafe extern "system" fn console_event(event: u32) -> BOOL {
    BROKE.fetch_or(event == CTRL_BREAK_EVENT, Ordering::SeqCst);
    if let Some(signal) = signal(event) {
        TERMINATION.store(signal, Ordering::SeqCst);
        if signal == HANGUP {
            thread::sleep(Duration::MAX);
        }
    }
    1
}

/// The console while a client bridges it or the monitor owns it (#285):
/// input read and output written without blocking, each with the wait
/// slot that is ready when it can make progress. Reading 0 bytes means
/// the console hung up.
pub struct Bridged {
    keys: Receiver<Vec<u8>>,
    /// Received input not yet read.
    unread: Vec<u8>,
    /// Signalled while input may wait.
    typed: Arc<Notifier>,
    screen: SyncSender<Vec<u8>>,
    /// Signalled while the output queue may have room.
    room: Arc<Notifier>,
    /// The start of a character whose rest has not been written yet.
    carry: Vec<u8>,
    stop: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    writer: Option<JoinHandle<()>>,
}

impl Bridged {
    /// Starts the threads for the console's input, `terminal`, and for
    /// stdout.
    pub fn new(terminal: File) -> io::Result<Self> {
        let output = File::from(io::stdout().as_handle().try_clone_to_owned()?);
        let (typed, room) = (Arc::new(Notifier::new()?), Arc::new(Notifier::new()?));
        let stop = Arc::new(AtomicBool::new(false));
        let (keys, received) = mpsc::sync_channel(QUEUED);
        let reader = Reader {
            console: terminal,
            keys,
            typed: typed.clone(),
            stop: stop.clone(),
        };
        let reader = thread::spawn(move || reader.run());
        let (screen, chunks) = mpsc::sync_channel(QUEUED);
        let space = room.clone();
        let writer = thread::spawn(move || write_console(output, &chunks, &space));
        room.set(true);
        Ok(Self {
            keys: received,
            unread: Vec::new(),
            typed,
            screen,
            room,
            carry: Vec::new(),
            stop,
            reader: Some(reader),
            writer: Some(writer),
        })
    }

    pub fn watch_input(&self) -> Watch<'_> {
        self.typed.watch()
    }

    pub fn watch_output(&self) -> Watch<'_> {
        self.room.watch()
    }

    pub fn size(&self) -> io::Result<TerminalSize> {
        window_size()
    }

    /// Queues `chunk`; a full queue is `WouldBlock`.
    fn queue(&self, chunk: Vec<u8>) -> io::Result<()> {
        // Cleared before the send, so the output thread's next taking sets it
        // again. Spelled `bool::default()`, false: leaving it set would only
        // make the waiter spin until the thread takes a chunk, an equivalent
        // mutant.
        self.room.set(bool::default());
        self.screen
            .try_send(chunk)
            .map_err(|_| io::Error::from(io::ErrorKind::WouldBlock))?;
        self.room.set(true);
        Ok(())
    }

    /// Takes the next chunk of input; `None` when there is none yet, and an
    /// empty chunk once the console hung up.
    fn receive(&mut self) -> Option<Vec<u8>> {
        // Cleared before the look, so the input thread's next send sets it
        // again. Spelled `bool::default()`, false: leaving it set would only
        // make the waiter spin, an equivalent mutant.
        self.typed.set(bool::default());
        match self.keys.try_recv() {
            Ok(chunk) => {
                // More may wait behind it.
                self.typed.set(true);
                Some(chunk)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Vec::new()),
        }
    }

    /// Queues the start of a character that never got its rest, closes the
    /// queue and waits up to `DRAIN` for the output thread to write it all.
    fn drain(&mut self) {
        let carry = std::mem::take(&mut self.carry);
        let _ = self.queue(carry);
        self.screen = mpsc::sync_channel(QUEUED).0;
        let writer = self.writer.take().expect("one drain");
        // A thread's handle is signalled once it has ended.
        let _ = waiting::wait(&mut [Watch::event(writer.as_handle())], DRAIN);
    }
}

impl Read for Bridged {
    /// `WouldBlock` while no input waits; 0 bytes once the console hung up.
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if self.unread.is_empty() {
            self.unread = self.receive().ok_or(io::ErrorKind::WouldBlock)?;
        }
        let count = bytes.len().min(self.unread.len());
        bytes[..count].copy_from_slice(&self.unread[..count]);
        self.unread.drain(..count);
        Ok(count)
    }
}

impl Write for Bridged {
    /// Takes up to one chunk, queueing it up to the last whole character;
    /// the start of a character waits for its rest.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let taken = bytes.len().min(OUTPUT_CHUNK);
        let mut chunk = [self.carry.as_slice(), &bytes[..taken]].concat();
        let rest = chunk.split_off(utf8::whole_characters(&chunk));
        self.queue(chunk)?;
        self.carry = rest;
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Bridged {
    /// Stops reading, then gives queued output its chance to be written.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Unblocks a reader waiting for room in the queue.
        self.keys = mpsc::sync_channel(QUEUED).1;
        let _ = self.reader.take().expect("one drop").join();
        self.drain();
    }
}

/// The input thread's state.
struct Reader {
    console: File,
    keys: SyncSender<Vec<u8>>,
    typed: Arc<Notifier>,
    stop: Arc<AtomicBool>,
}

impl Reader {
    /// Reads until told to stop or nothing receives. A console that fails is
    /// a hang-up, which the bridge reads as 0 bytes.
    fn run(self) {
        let mut decoder = Keys::default();
        while !self.stop.load(Ordering::SeqCst) {
            let Ok(records) = self.records() else {
                // Closed before the signal, so the read it wakes sees the
                // hang-up rather than an empty queue.
                drop(self.keys);
                self.typed.set(true);
                return;
            };
            if self.forward(&records, &mut decoder).is_err() {
                return;
            }
        }
    }

    fn forward(&self, records: &[INPUT_RECORD], decoder: &mut Keys) -> Result<(), ()> {
        RESIZED.fetch_or(resized(records), Ordering::SeqCst);
        let bytes = decoder.feed(records);
        if !bytes.is_empty() {
            self.keys.send(bytes).map_err(drop)?;
            self.typed.set(true);
        }
        Ok(())
    }

    fn records(&self) -> io::Result<Vec<INPUT_RECORD>> {
        wait_records(self.console.as_handle(), RECORDS)
    }
}

/// Up to `most` of the records waiting, after waiting up to `INPUT_POLL`
/// for any.
fn wait_records(console: BorrowedHandle<'_>, most: usize) -> io::Result<Vec<INPUT_RECORD>> {
    let handle = raw(console);
    let milliseconds = u32::try_from(INPUT_POLL.as_millis()).unwrap_or_default();
    // SAFETY: a console input handle the caller owns.
    match unsafe { WaitForSingleObject(handle, milliseconds) } {
        WAIT_OBJECT_0 => read_records(handle, most),
        WAIT_TIMEOUT => Ok(Vec::new()),
        _ => Err(io::Error::last_os_error()),
    }
}

fn read_records(handle: HANDLE, most: usize) -> io::Result<Vec<INPUT_RECORD>> {
    let mut records = vec![INPUT_RECORD::default(); most];
    let mut count = 0u32;
    let length = u32::try_from(most).unwrap_or(u32::MAX);
    // SAFETY: room for `most` records; the call writes `count` of them.
    check(unsafe { ReadConsoleInputW(handle, records.as_mut_ptr(), length, &mut count) })?;
    records.truncate(count as usize);
    Ok(records)
}

/// An owned duplicate of the console's output; closing it never closes the
/// process's stdout.
pub fn output() -> io::Result<File> {
    let stdout = io::stdout();
    mode(stdout.as_handle())?;
    Ok(File::from(stdout.as_handle().try_clone_to_owned()?))
}

/// [`output`] for a program that draws whole screens on it: a console
/// write waits for the console, so it is the console's output as it is
/// (#1032).
pub fn screen_output() -> io::Result<ScreenOutput> {
    output()
}

/// The console's output, which a write already waits for.
pub type ScreenOutput = File;

/// A console operation failing because the console is gone, a hang-up:
/// its pipe broken or
/// its handle no longer valid.
pub fn hung_up(error: &io::Error) -> bool {
    [ERROR_BROKEN_PIPE, ERROR_INVALID_HANDLE]
        .iter()
        .any(|code| error.raw_os_error() == i32::try_from(*code).ok())
}

/// What a failed console read means to a prompt: a hang-up is the console
/// gone; any other failure is returned.
fn failed_read(error: io::Error) -> io::Result<Option<Input>> {
    if hung_up(&error) {
        return Ok(Some(Input::Gone));
    }
    Err(error)
}

/// What Ctrl+Break, or any program ended by a console event, exits with:
/// `STATUS_CONTROL_C_EXIT`.
const CONTROL_C_EXIT: u32 = 0xC000_013A;

/// The console while `exec` waits for an answer to its nested-start prompt
/// (#139): raw, with input typed before it discarded, read one record at a
/// time so that no record after the answer is taken. A record is read whole:
/// keys decoded from it beyond the answer, a held key's repeats or a
/// surrogate half, are discarded with the prompt. Ctrl+Break and a close end
/// the wait instead of the process, so dropping the prompt always restores
/// the console.
pub struct Prompt {
    /// Until the prompt restores the console.
    raw: Option<RawModeGuard>,
    /// Until the prompt removes its handler routine, after `raw`.
    handler: Option<ConsoleHandler>,
    input: File,
    output: File,
    keys: Keys,
    /// Bytes decoded from a record and not yet given out.
    typed: std::collections::VecDeque<u8>,
}

impl Prompt {
    /// The handler routine goes in before raw mode, so an event in between
    /// still finds it; a failure undoes raw mode, then the handler.
    pub fn new(input: File, output: File) -> io::Result<Self> {
        let handler = ConsoleHandler::add()?;
        let guard = RawModeGuard::new(&input)?;
        // SAFETY: the console's input handle, which this prompt owns.
        check(unsafe { FlushConsoleInputBuffer(raw(input.as_handle())) })?;
        Ok(Self {
            raw: Some(guard),
            handler: Some(handler),
            input,
            output,
            keys: Keys::default(),
            typed: std::collections::VecDeque::new(),
        })
    }

    /// Writes `text` to the console; raw output needs CR LF.
    pub fn show(&mut self, text: &str) -> io::Result<()> {
        self.output.write_all(text.as_bytes())
    }

    /// Reads the answer, then restores the console and removes the handler
    /// routine. A console event recorded any time before that, even after
    /// Enter, ends exec as one during the wait does.
    pub fn answer(mut self) -> io::Result<Answer> {
        let answer = Answer::read(|| self.read_input())?;
        self.restore();
        Ok(answer.or_ended(self.ended()))
    }

    /// Restores the console's modes and code pages, then removes the
    /// handler routine, as Unix restores the terminal before the signals'
    /// dispositions; once only.
    fn restore(&mut self) {
        drop(self.raw.take());
        drop(self.handler.take());
    }

    /// The next byte typed, a console that is gone, or the status a console
    /// event ends with: 129 for a close, `STATUS_CONTROL_C_EXIT` for
    /// Ctrl+Break. Any other failure is returned.
    pub fn read_input(&mut self) -> io::Result<Input> {
        loop {
            if let Some(input) = self.next_input()? {
                return Ok(input);
            }
        }
    }

    /// What is pending, else what the next record brings, if anything.
    fn next_input(&mut self) -> io::Result<Option<Input>> {
        match self.pending() {
            Some(input) => Ok(Some(input)),
            None => self.take_record(),
        }
    }

    /// An ending recorded, else a key already decoded.
    fn pending(&mut self) -> Option<Input> {
        self.ended()
            .map(Input::Ended)
            .or_else(|| self.typed.pop_front().map(Input::Key))
    }

    /// Decodes the next record, if one comes within the poll; a console
    /// that is gone instead.
    fn take_record(&mut self) -> io::Result<Option<Input>> {
        match wait_records(self.input.as_handle(), 1) {
            Ok(records) => {
                #[cfg(feature = "test-hooks")]
                trace(&records);
                self.typed.extend(self.keys.feed(&records));
                Ok(None)
            }
            Err(error) => failed_read(error),
        }
    }

    fn ended(&self) -> Option<u32> {
        ending(Signals.take_break(), Signals.termination_signal())
    }
}

/// The status a prompt's recorded console event ends with: Ctrl+Break's
/// `STATUS_CONTROL_C_EXIT`, else 128 + the signal a termination stands for,
/// 129 for a close.
fn ending(broke: bool, signal: Option<u32>) -> Option<u32> {
    if broke {
        return Some(CONTROL_C_EXIT);
    }
    signal.map(|signal| 128 + signal)
}

/// The client's handler routine, added for a prompt and removed when this
/// drops, so a later Ctrl+C or close acts as it did before.
struct ConsoleHandler;

impl ConsoleHandler {
    fn add() -> io::Result<Self> {
        Signals::client()?;
        Ok(Self)
    }
}

impl Drop for ConsoleHandler {
    fn drop(&mut self) {
        // SAFETY: removes the routine `Signals::client` added.
        unsafe { SetConsoleCtrlHandler(Some(console_event), 0) };
    }
}

/// Raw mode goes before the handler routine, as on Unix the terminal is
/// restored before the signals' dispositions.
impl Drop for Prompt {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Test hook: appends one line for each record a prompt took to the file
/// `CLIMON2_PROMPT_TRACE` names, so a test whose key started nothing can
/// say whether the key reached the prompt.
#[cfg(feature = "test-hooks")]
fn trace(records: &[INPUT_RECORD]) {
    let Some(path) = std::env::var_os("CLIMON2_PROMPT_TRACE") else {
        return;
    };
    let lines: String = records.iter().map(described).collect();
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(lines.as_bytes());
    }
}

/// One line saying what `record` is: a key with its direction, character,
/// virtual key and repeat count; a window size; or another type's number.
#[cfg(feature = "test-hooks")]
fn described(record: &INPUT_RECORD) -> String {
    match u32::from(record.EventType) {
        KEY_EVENT => {
            // SAFETY: a key record's active member is its key event.
            let key = unsafe { record.Event.KeyEvent };
            // SAFETY: the character is UTF-16 under ReadConsoleInputW.
            let unit = unsafe { key.uChar.UnicodeChar };
            format!(
                "key down={} unit={unit:04x} vk={:02x} repeat={}\n",
                key.bKeyDown, key.wVirtualKeyCode, key.wRepeatCount
            )
        }
        WINDOW_BUFFER_SIZE_EVENT => "size\n".to_owned(),
        other => format!("other {other}\n"),
    }
}

/// Whether any record is a window-size record.
fn resized(records: &[INPUT_RECORD]) -> bool {
    records
        .iter()
        .any(|record| u32::from(record.EventType) == WINDOW_BUFFER_SIZE_EVENT)
}

/// The characters a key-down record types, once per repeat; none for any
/// other record.
fn typed(record: &INPUT_RECORD) -> Vec<u16> {
    if u32::from(record.EventType) != KEY_EVENT {
        return Vec::new();
    }
    // SAFETY: a key record's active member is its key event, whose character
    // is UTF-16 under ReadConsoleInputW.
    let (key, unit) = unsafe {
        (
            record.Event.KeyEvent,
            record.Event.KeyEvent.uChar.UnicodeChar,
        )
    };
    let count = if key.bKeyDown != 0 && unit != 0 {
        key.wRepeatCount
    } else {
        0
    };
    vec![unit; usize::from(count)]
}

/// Turns key records into UTF-8, keeping a high surrogate that ends one read
/// for the low surrogate that starts the next.
#[derive(Default)]
struct Keys {
    high: Option<u16>,
}

impl Keys {
    fn feed(&mut self, records: &[INPUT_RECORD]) -> Vec<u8> {
        let mut units: Vec<u16> = self.high.take().into_iter().collect();
        units.extend(records.iter().flat_map(typed));
        if units
            .last()
            .is_some_and(|unit| (0xD800..0xDC00).contains(unit))
        {
            self.high = units.pop();
        }
        String::from_utf16_lossy(&units).into_bytes()
    }
}

/// The output thread: writes each queued chunk, in full, until the queue
/// closes. Taking a chunk makes room. Once the console fails, chunks are
/// only taken: a failed console has hung up, which its input reports.
fn write_console(mut console: File, chunks: &Receiver<Vec<u8>>, room: &Notifier) {
    let mut working = true;
    for chunk in chunks {
        room.set(true);
        working = working && console.write_all(&chunk).is_ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only Ctrl+C and Ctrl+Break end a waiting prompt's process; a close,
    /// sign-out or shutdown goes on to the next handler.
    #[test]
    fn an_interrupt_handler_leaves_every_other_event_alone() {
        use windows_sys::Win32::System::Console::{
            CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
        };
        // A handler that ended the process anyway would end it with this,
        // not with the 0 that passes a test run.
        INTERRUPTED_STATUS.store(130, Ordering::SeqCst);
        for event in [CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT] {
            // SAFETY: none of these events ends the process.
            assert_eq!(unsafe { interrupted(event) }, FALSE, "{event}");
        }
    }

    /// Ending on an interrupt adds the handler, with its status, which
    /// only then can be removed again.
    #[test]
    fn ending_on_an_interrupt_adds_the_handler() {
        // SAFETY: a handler routine that lives as long as the process.
        let remove = || unsafe { SetConsoleCtrlHandler(Some(interrupted), FALSE) };
        assert_eq!(remove(), FALSE, "no handler was added yet");
        end_on_interrupt(130).unwrap();
        assert_eq!(INTERRUPTED_STATUS.load(Ordering::SeqCst), 130);
        assert_eq!(remove(), TRUE);
    }
    use windows_sys::Win32::System::Console::{CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT};

    fn key(unit: u16, down: bool, repeat: u16) -> INPUT_RECORD {
        let mut record = INPUT_RECORD {
            EventType: KEY_EVENT as u16,
            ..INPUT_RECORD::default()
        };
        record.Event.KeyEvent.bKeyDown = BOOL::from(down);
        record.Event.KeyEvent.wRepeatCount = repeat;
        record.Event.KeyEvent.uChar.UnicodeChar = unit;
        record
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn a_traced_record_says_what_it_is() {
        assert_eq!(
            described(&key(0x0d, true, 1)),
            "key down=1 unit=000d vk=00 repeat=1\n"
        );
        assert_eq!(described(&resize()), "size\n");
        let focus = INPUT_RECORD {
            EventType: 0x10,
            ..INPUT_RECORD::default()
        };
        assert_eq!(described(&focus), "other 16\n");
    }

    fn resize() -> INPUT_RECORD {
        INPUT_RECORD {
            EventType: WINDOW_BUFFER_SIZE_EVENT as u16,
            ..INPUT_RECORD::default()
        }
    }

    /// #139: only a broken pipe or an invalid handle means the prompt's
    /// console is gone; any other failure is the prompt's to report.
    #[test]
    fn only_a_broken_pipe_or_invalid_handle_is_a_hang_up() {
        for code in [ERROR_BROKEN_PIPE, ERROR_INVALID_HANDLE] {
            assert!(hung_up(&io::Error::from_raw_os_error(code as i32)));
        }
        // ERROR_ACCESS_DENIED and ERROR_NOT_ENOUGH_MEMORY.
        for code in [5, 8] {
            assert!(!hung_up(&io::Error::from_raw_os_error(code)));
        }
        assert!(!hung_up(&io::Error::other("no OS error")));
    }

    /// #139: a prompt's recorded console close ends it with 129, an
    /// interrupt with 130, and Ctrl+Break, whatever else was recorded, with
    /// `STATUS_CONTROL_C_EXIT`.
    #[test]
    fn a_prompt_ends_with_129_on_a_close_and_0xc000013a_on_ctrl_break() {
        assert_eq!(ending(false, None), None);
        assert_eq!(ending(false, Some(HANGUP)), Some(129));
        assert_eq!(ending(false, Some(INTERRUPT)), Some(130));
        assert_eq!(ending(true, None), Some(0xC000_013A));
        assert_eq!(ending(true, Some(HANGUP)), Some(0xC000_013A));
    }

    /// #139: a prompt reads a failed console read that is a hang-up as the
    /// console gone, and returns any other.
    #[test]
    fn a_prompt_reads_a_hang_up_as_gone_and_returns_other_failures() {
        let gone = failed_read(io::Error::from_raw_os_error(ERROR_BROKEN_PIPE as i32));
        assert_eq!(gone.unwrap(), Some(Input::Gone));
        // ERROR_ACCESS_DENIED.
        let denied = failed_read(io::Error::from_raw_os_error(5)).unwrap_err();
        assert_eq!(denied.raw_os_error(), Some(5));
    }

    #[test]
    fn only_key_down_characters_are_typed_once_per_repeat() {
        let mut keys = Keys::default();
        let records = [
            key(u16::from(b'a'), true, 1),
            key(u16::from(b'a'), false, 1),
            key(u16::from(b'b'), true, 3),
            // A modifier alone types nothing.
            key(0, true, 1),
            resize(),
            key(0x03, true, 1),
            key(0x03, false, 1),
        ];
        assert_eq!(keys.feed(&records), b"abbb\x03");
    }

    #[test]
    fn the_key_up_record_that_accompanies_ctrl_break_types_nothing() {
        // Windows Terminal sends no key-down for Ctrl+Break, only a key-up
        // carrying ETX (#326).
        let mut keys = Keys::default();
        assert_eq!(keys.feed(&[key(0x03, false, 1)]), b"");
    }

    #[test]
    fn a_surrogate_pair_split_across_reads_is_one_character() {
        let mut keys = Keys::default();
        assert_eq!(
            keys.feed(&[key(u16::from(b'x'), true, 1), key(0xD83D, true, 1)]),
            b"x"
        );
        assert_eq!(keys.feed(&[key(0xDE00, true, 1)]), "\u{1F600}".as_bytes());
        // A lone surrogate is a replacement character, not held for good.
        assert_eq!(keys.feed(&[key(0xDE00, true, 1)]), "\u{FFFD}".as_bytes());
        assert_eq!(keys.feed(&[key(0xD83D, true, 1)]), b"");
        assert_eq!(
            keys.feed(&[key(u16::from(b'y'), true, 1)]),
            "\u{FFFD}y".as_bytes()
        );
        assert_eq!(keys.feed(&[key(0xDBFF, true, 1)]), b"");
        assert_eq!(keys.feed(&[key(0xDFFF, true, 1)]), "\u{10FFFF}".as_bytes());
        assert_eq!(keys.feed(&[key(0xDC00, true, 1)]), "\u{FFFD}".as_bytes());
    }

    #[test]
    fn a_window_size_record_is_a_resize() {
        assert!(resized(&[key(u16::from(b'a'), true, 1), resize()]));
        assert!(!resized(&[key(u16::from(b'a'), true, 1)]));
    }

    #[test]
    fn raw_modes_change_only_the_agreed_flags() {
        // Insert mode and mouse input are left alone; quick edit goes.
        let cooked = 0x1F7;
        assert_eq!(raw_input(cooked), 0x3B8);
        assert_eq!(raw_input(0), 0x288);
        // Processed output and wrapping stay.
        assert_eq!(raw_output(0x3), 0xF);
        assert_eq!(raw_output(0), 0xC);
    }

    #[test]
    fn an_extent_counts_both_ends() {
        assert_eq!(extent(0, 79), 80);
        assert_eq!(extent(5, 5), 1);
        assert_eq!(extent(10, 9), 0);
        assert_eq!(extent(0, i16::MAX), 32768);
        assert_eq!(extent(i16::MIN, i16::MAX), 0);
    }

    #[test]
    fn a_break_is_taken_once() {
        BROKE.store(true, Ordering::SeqCst);
        assert!(Signals.take_break());
        assert!(!Signals.take_break());
    }

    #[test]
    fn a_resize_is_taken_once() {
        RESIZED.store(true, Ordering::SeqCst);
        assert!(Signals.take_resize());
        assert!(!Signals.take_resize());
    }

    #[test]
    fn a_failing_console_wakes_the_waiter_and_reads_as_a_hang_up() {
        // A file is no console: it is always signalled, and reading console
        // input from it fails.
        let path =
            std::env::temp_dir().join(format!("climon2-not-a-console-{}", std::process::id()));
        let file = File::create(&path).expect("a file");
        let mut bridged = Bridged::new(file).expect("a bridge");
        let woken = waiting::wait(&mut [bridged.watch_input()], Duration::from_secs(10));
        assert_eq!(woken.expect("a wait"), 1);
        assert_eq!(bridged.read(&mut [0u8; 8]).expect("a read"), 0);
        drop(bridged);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn console_events_stand_for_unix_signals() {
        assert_eq!(signal(CTRL_C_EVENT), Some(2));
        assert_eq!(signal(CTRL_BREAK_EVENT), None);
        assert_eq!(signal(CTRL_CLOSE_EVENT), Some(1));
        assert_eq!(signal(CTRL_LOGOFF_EVENT), Some(1));
    }
}
