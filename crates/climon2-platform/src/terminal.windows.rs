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
//!
//! The bridge's threads and the decoding of key records are
//! `terminal.bridge.windows.rs`; the nested-start prompt is
//! `terminal.prompt.windows.rs`, and the wait for one line
//! `terminal.line.windows.rs`.
#[path = "terminal.bridge.windows.rs"]
mod bridge;
#[path = "terminal.line.windows.rs"]
mod line;
#[path = "terminal.prompt.windows.rs"]
mod prompt;

pub(super) use bridge::Bridged;
pub(super) use line::LineInput;
pub(super) use prompt::Prompt;

use climon2_core::protocol::TerminalSize;
use std::{
    fs::File,
    io,
    num::NonZeroU32,
    os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle},
    sync::{
        Arc, Mutex, Once,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_BROKEN_PIPE, ERROR_INVALID_HANDLE, FALSE, HANDLE, TRUE},
        System::{
            Console::{
                CONSOLE_SCREEN_BUFFER_INFO, CONSOLE_SELECTION_IN_PROGRESS, CONSOLE_SELECTION_INFO,
                CTRL_BREAK_EVENT, CTRL_C_EVENT, DISABLE_NEWLINE_AUTO_RETURN, ENABLE_ECHO_INPUT,
                ENABLE_EXTENDED_FLAGS, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT,
                ENABLE_QUICK_EDIT_MODE, ENABLE_VIRTUAL_TERMINAL_INPUT,
                ENABLE_VIRTUAL_TERMINAL_PROCESSING, ENABLE_WINDOW_INPUT, FlushConsoleInputBuffer,
                GetConsoleCP, GetConsoleMode, GetConsoleOutputCP, GetConsoleScreenBufferInfo,
                GetConsoleSelectionInfo, SetConsoleCP, SetConsoleCtrlHandler, SetConsoleMode,
                SetConsoleOutputCP,
            },
            Threading::{GetCurrentProcess, TerminateProcess},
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
/// How long the client holds a lone Escape, or the start of a paste marker,
/// before it passes it on as keys (#328). The session's pseudoconsole reads
/// an Escape and the byte after it, written together, as Alt with that byte,
/// so a held Escape must go on its own. 50 ms is longer than the gap between
/// the bytes of one sequence and shorter than a typist's next key.
pub const LONE_ESCAPE: Option<Duration> = Some(Duration::from_millis(50));

/// What stops a client: 1, a console closed, logged off or shut down, and 2,
/// Ctrl+C.
pub(super) const STOPPING_SIGNALS: &[u32] = &[HANGUP, INTERRUPT];

pub(super) fn require_ttys() -> io::Result<()> {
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
pub(super) fn input() -> io::Result<File> {
    let stdin = io::stdin();
    mode(stdin.as_handle())?;
    Ok(File::from(stdin.as_handle().try_clone_to_owned()?))
}

/// The console window's size. Only a console's output reports it, so this
/// asks stdout, whichever console handle it is given.
pub(super) fn size(_terminal: &File) -> io::Result<TerminalSize> {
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

pub(super) struct RawModeGuard(Arc<SavedConsole>);

impl RawModeGuard {
    /// Enter only after Attached. Restores the console's modes and code
    /// pages, never its screen; a raw mode entered only in part is undone.
    pub(super) fn new(terminal: &File) -> io::Result<Self> {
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
pub(super) struct Signals;

impl Signals {
    pub(super) fn daemon() -> io::Result<Self> {
        Ok(Self)
    }

    /// Listens for console control events with a handler routine, never the
    /// ignore flag, which the client's children would inherit.
    pub(super) fn client() -> io::Result<Self> {
        // SAFETY: a handler routine that lives as long as the process.
        check(unsafe { SetConsoleCtrlHandler(Some(console_event), 1) })?;
        Ok(Self)
    }

    /// Whether the console was resized since the last look.
    pub(super) fn take_resize(&self) -> bool {
        RESIZED.swap(false, Ordering::SeqCst)
    }

    /// Whether Ctrl+Break was pressed since the last look.
    pub(super) fn take_break(&self) -> bool {
        BROKE.swap(false, Ordering::SeqCst)
    }

    /// 1 after close, logoff or shutdown and 2 after Ctrl+C, as Unix reports
    /// SIGHUP and SIGINT; never set in the daemon.
    pub(super) fn termination_signal(&self) -> Option<u32> {
        NonZeroU32::new(TERMINATION.load(Ordering::SeqCst)).map(NonZeroU32::get)
    }

    /// The daemon hears nothing, so nothing wakes it.
    pub(super) fn watch(&self) -> crate::waiting::Watch<'_> {
        crate::waiting::Watch::idle()
    }

    pub(super) fn take_wakes(&self) {}
}

/// The status [`end_on_interrupt`] ends the process with; zero until it is
/// set.
static INTERRUPTED_STATUS: AtomicU32 = AtomicU32::new(0);

/// From now on a Ctrl+C or Ctrl+Break event ends this process at once with
/// `status`, as a waiting prompt's process should (#549): the default
/// handler would end it with `0xC000013A`. It is a handler routine, never
/// the ignore flag, which children would inherit.
pub(super) fn end_on_interrupt(status: u32) -> io::Result<()> {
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
            loop {
                thread::park();
            }
        }
    }
    1
}

/// Drops every record that waits in the console's input.
pub(super) fn discard_input(terminal: &File) -> io::Result<()> {
    // SAFETY: a handle the caller owns.
    check(unsafe { FlushConsoleInputBuffer(raw(terminal.as_handle())) })
}

/// The console's output with UTF-8 as its code page and with VT
/// processing, until it is dropped.
pub(super) struct Utf8Output {
    output: File,
    mode: u32,
    page: u32,
}

impl Utf8Output {
    /// What is changed only in part is put back, by the drop.
    pub(super) fn new(output: &File) -> io::Result<Self> {
        let held = Self::found(output.try_clone()?)?;
        held.shows_utf8()?;
        Ok(held)
    }

    /// The console of `output` as it is now.
    fn found(output: File) -> io::Result<Self> {
        Ok(Self {
            mode: mode(output.as_handle())?,
            output,
            // SAFETY: no arguments; it only reads the console.
            page: unsafe { GetConsoleOutputCP() },
        })
    }

    fn shows_utf8(&self) -> io::Result<()> {
        set_mode(
            self.output.as_handle(),
            self.mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        )?;
        // SAFETY: a code page only.
        check(unsafe { SetConsoleOutputCP(UTF8) })
    }
}

impl Drop for Utf8Output {
    /// Best effort: there is no one to report a failure to.
    fn drop(&mut self) {
        let _ = set_mode(self.output.as_handle(), self.mode);
        // SAFETY: a code page only.
        unsafe { SetConsoleOutputCP(self.page) };
    }
}

/// An owned duplicate of the console's output; closing it never closes the
/// process's stdout.
pub(super) fn output() -> io::Result<File> {
    let stdout = io::stdout();
    mode(stdout.as_handle())?;
    Ok(File::from(stdout.as_handle().try_clone_to_owned()?))
}

/// A console takes no output while its user selects text in it, and says
/// when that is. It does not say that its output is paused, as Ctrl+S
/// pauses it: such a console, and one whose host never tells it of a
/// selection, counts as taking output.
pub(super) fn takes_output(_output: &File) -> bool {
    let mut selection = CONSOLE_SELECTION_INFO::default();
    // SAFETY: the call writes one CONSOLE_SELECTION_INFO. One that fails
    // writes nothing, and then nobody selects text.
    unsafe { GetConsoleSelectionInfo(&mut selection) };
    !selecting(selection.dwFlags)
}

/// Whether the selection flags `flags` say that text is being selected.
fn selecting(flags: u32) -> bool {
    flags & CONSOLE_SELECTION_IN_PROGRESS != 0
}

/// The console's output, which a write already waits for (#1032).
pub(super) type ScreenOutput = File;

/// A console operation failing because the console is gone, a hang-up:
/// its pipe broken or
/// its handle no longer valid.
pub(super) fn hung_up(error: &io::Error) -> bool {
    [ERROR_BROKEN_PIPE, ERROR_INVALID_HANDLE]
        .iter()
        .any(|code| error.raw_os_error() == i32::try_from(*code).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Console::{CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT};

    /// A console takes output unless its user is selecting text in it,
    /// whatever else its flags say of the selection. With no console
    /// nobody is.
    #[test]
    fn an_output_takes_a_line_unless_text_is_being_selected() {
        use windows_sys::Win32::System::Console::{
            CONSOLE_MOUSE_SELECTION, CONSOLE_NO_SELECTION, CONSOLE_SELECTION_NOT_EMPTY,
        };
        assert!(takes_output(&tempfile::tempfile().unwrap()));
        assert!(!selecting(CONSOLE_NO_SELECTION));
        assert!(!selecting(CONSOLE_SELECTION_NOT_EMPTY));
        assert!(selecting(CONSOLE_SELECTION_IN_PROGRESS));
        assert!(selecting(
            CONSOLE_SELECTION_IN_PROGRESS | CONSOLE_MOUSE_SELECTION
        ));
    }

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

    /// What stops a client is a close, logoff or shutdown (1) and Ctrl+C
    /// (2): each console event its handler takes as a termination.
    #[test]
    fn a_client_stops_on_a_close_and_on_ctrl_c() {
        use windows_sys::Win32::System::Console::CTRL_SHUTDOWN_EVENT;
        assert_eq!(STOPPING_SIGNALS, [1, 2]);
        for event in [
            CTRL_C_EVENT,
            CTRL_CLOSE_EVENT,
            CTRL_LOGOFF_EVENT,
            CTRL_SHUTDOWN_EVENT,
        ] {
            let stopping = signal(event).expect("a termination");
            assert!(STOPPING_SIGNALS.contains(&stopping), "{event}");
        }
    }

    #[test]
    fn console_events_stand_for_unix_signals() {
        assert_eq!(signal(CTRL_C_EVENT), Some(2));
        assert_eq!(signal(CTRL_BREAK_EVENT), None);
        assert_eq!(signal(CTRL_CLOSE_EVENT), Some(1));
        assert_eq!(signal(CTRL_LOGOFF_EVENT), Some(1));
    }
}
