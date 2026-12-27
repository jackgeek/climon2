//! A session's command that a test writes in Rust. On macOS and Linux such a
//! command is a few lines of shell, which read and write a terminal's bytes.
//! No shell of Windows does that: PowerShell reads keys, not the bytes a
//! terminal sent, and takes half a second to start. So the test binary is run
//! once more, as [`session_program!`](crate::session_program), and has its
//! console set up as a full-screen program does.
//!
//! This is test code, as `windows/outside.rs` is.
use std::{
    fs::File,
    io::{self, Write as _},
    os::windows::io::AsRawHandle as _,
    path::{Path, PathBuf},
    ptr,
    sync::OnceLock,
    thread,
};
use windows_sys::Win32::{
    Foundation::HANDLE,
    Globalization::CP_UTF8,
    System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, CTRL_BREAK_EVENT, ENABLE_EXTENDED_FLAGS,
        ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        ENABLE_WRAP_AT_EOL_OUTPUT, GetConsoleScreenBufferInfo, ReadConsoleW, SetConsoleCP,
        SetConsoleCtrlHandler, SetConsoleMode, SetConsoleOutputCP,
    },
};

/// The name of the test function that
/// [`session_program!`](crate::session_program) declares.
const PROGRAM: &str = "climon2_session_program";

/// Set for the session: which program it runs, as the test names it.
pub const SESSION_PROGRAM: &str = "CLIMON2_TEST_SESSION_PROGRAM";

/// Declares, in a test binary, the copy of it that runs as a session's
/// command. `$run` is given the console and the program's name. Run as an
/// ordinary test it does nothing.
#[macro_export]
macro_rules! session_program {
    ($run:path) => {
        #[test]
        fn climon2_session_program() {
            $crate::session_program($run);
        }
    };
}

/// The command line of a session that runs a program of this test binary.
/// Which one is in [`SESSION_PROGRAM`].
///
/// # Panics
///
/// When this test binary cannot be found, or its path is no text.
pub fn session_command() -> Vec<String> {
    let binary = std::env::current_exe().expect("this test binary");
    let binary = binary.into_os_string().into_string().expect("Unicode");
    let args = crate::fixture_args(PROGRAM).map(str::to_owned);
    std::iter::once(binary).chain(args).collect()
}

/// In the copy that runs as a session's command: `run` with the console and
/// the name of the program, and then this process ends with the status that
/// `run` gives.
///
/// # Panics
///
/// When there is no console, or it cannot be set up.
pub fn session_program(run: impl FnOnce(&Console, &str) -> i32) {
    let Ok(program) = std::env::var(SESSION_PROGRAM) else {
        return;
    };
    let console = Console::open().expect("the session's console");
    // What the test harness wrote before is no part of the program.
    console.write(b"\x1b[2J\x1b[3J\x1b[H");
    let status = run(&console, &program);
    std::process::exit(status);
}

/// Where this program says that it got Ctrl+Break ([`Console::keeps_breaks`]).
static BREAKS: OnceLock<File> = OnceLock::new();

/// Hears a console event, on a thread that Windows makes for it. Windows
/// does with every other event what it does by itself.
unsafe extern "system" fn hears(event: u32) -> i32 {
    let kept = BREAKS.get().filter(|_| event == CTRL_BREAK_EVENT);
    let kept = kept.is_some_and(|mut breaks| breaks.write_all(b"break ").is_ok());
    i32::from(kept)
}

/// A session's console, which passes on what is written and typed as it is.
pub struct Console {
    input: File,
    output: File,
}

impl Console {
    fn open() -> io::Result<Self> {
        let open = |name| File::options().read(true).write(true).open(name);
        let (input, output) = (open("CONIN$")?, open("CONOUT$")?);
        let modes = [
            (
                &input,
                ENABLE_VIRTUAL_TERMINAL_INPUT | ENABLE_EXTENDED_FLAGS,
            ),
            (
                &output,
                ENABLE_PROCESSED_OUTPUT
                    | ENABLE_WRAP_AT_EOL_OUTPUT
                    | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
            ),
        ];
        for (handle, mode) in modes {
            // An open handle of this process's console.
            done(unsafe { SetConsoleMode(raw(handle), mode) })?;
        }
        // Neither call has a precondition.
        done(unsafe { SetConsoleCP(CP_UTF8) })?;
        done(unsafe { SetConsoleOutputCP(CP_UTF8) })?;
        Ok(Self { input, output })
    }

    /// Writes `bytes` as they are.
    ///
    /// # Panics
    ///
    /// When the console does not take them.
    pub fn write(&self, bytes: &[u8]) {
        (&self.output)
            .write_all(bytes)
            .expect("write to the console");
    }

    /// Its rows and its columns.
    ///
    /// # Panics
    ///
    /// When the console does not say.
    pub fn size(&self) -> (i32, i32) {
        let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
        // An open screen buffer, and room for what is said of it.
        done(unsafe { GetConsoleScreenBufferInfo(raw(&self.output), &mut info) })
            .expect("the console's size");
        let shown = info.srWindow;
        (
            i32::from(shown.Bottom - shown.Top) + 1,
            i32::from(shown.Right - shown.Left) + 1,
        )
    }

    /// Writes `break ` to the file `kept` for each Ctrl+Break from now on,
    /// which this process then outlives.
    ///
    /// # Panics
    ///
    /// When the file cannot be made, or this is called twice.
    pub fn keeps_breaks(&self, kept: &Path) {
        let kept = File::create(kept).expect("a file of each Ctrl+Break");
        BREAKS.set(kept).expect("one file for this program");
        // A handler that lives as long as this process.
        done(unsafe { SetConsoleCtrlHandler(Some(hears), 1) }).expect("hear Ctrl+Break");
    }

    /// Writes everything that is typed from now on to the file `kept`, as
    /// UTF-8, for as long as this process runs.
    ///
    /// # Panics
    ///
    /// When the file cannot be made.
    pub fn keeps_input(&self, kept: &Path) {
        let input = self.input.try_clone().expect("the console's input");
        let mut kept = File::create(kept).expect("a file of what is typed");
        thread::spawn(move || {
            let mut room = [0u16; 4096];
            loop {
                let mut read = 0;
                // An open input buffer, and room for as many units as the
                // call is told, of which it writes `read`.
                let taken = done(unsafe {
                    ReadConsoleW(
                        raw(&input),
                        room.as_mut_ptr().cast(),
                        room.len() as u32,
                        &mut read,
                        ptr::null(),
                    )
                });
                taken.expect("read the console");
                let typed = String::from_utf16_lossy(&room[..read as usize]);
                kept.write_all(typed.as_bytes())
                    .expect("keep what is typed");
            }
        });
    }
}

/// The home of the test that started this session.
///
/// # Panics
///
/// When the session has none.
pub fn session_home() -> PathBuf {
    std::env::var_os("HOME").expect("the test's home").into()
}

fn raw(handle: &File) -> HANDLE {
    handle.as_raw_handle()
}

fn done(status: i32) -> io::Result<()> {
    if status == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
