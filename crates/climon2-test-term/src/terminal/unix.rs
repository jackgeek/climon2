//! The Unix host: a program on a `portable-pty` PTY, reaped with `waitpid`.

use super::{Feed, Options, SharedScreen, Writer, check_size, new_screen, spawn_reader};
use nix::{
    errno::Errno,
    sys::{
        signal::{Signal, killpg},
        wait::{WaitPidFlag, WaitStatus, waitpid},
    },
    unistd::Pid,
};
use portable_pty::{CommandBuilder, MasterPty, PtySize, SlavePty};
use std::{
    env,
    ffi::OsString,
    io,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

pub struct Terminal {
    master: Box<dyn MasterPty + Send>,
    /// Held until the child is reaped and its output read: macOS discards unread output
    /// once the last slave descriptor closes.
    slave: Option<Box<dyn SlavePty + Send>>,
    pub(crate) writer: Writer,
    reader: Option<JoinHandle<()>>,
    pub(crate) screen: SharedScreen,
    pid: Pid,
    exit: Option<i32>,
    /// What checks the program's output once it is over.
    on_drop: Option<OutputCheck>,
}

/// A check of everything a program wrote to its terminal.
type OutputCheck = Box<dyn FnOnce(&[u8]) + Send>;

/// The `SHELL` every harness spawn carries: the test process's own, or
/// `/bin/sh` when it has none. A command without `SHELL` makes portable-pty
/// look the shell up with `getpwuid(3)`, whose static buffer parallel test
/// threads overwrite, so a spawn could see the wrong shell (#170).
pub fn harness_shell() -> OsString {
    env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into())
}

/// A command without `SHELL` makes portable-pty look the shell up with
/// `getpwuid(3)`, which parallel test threads race (#170), so every spawn
/// without one gets the harness's.
fn with_shell(mut command: CommandBuilder) -> CommandBuilder {
    if command.get_env("SHELL").is_none() {
        command.env("SHELL", harness_shell());
    }
    command
}

/// Held while portable-pty turns a command into a process. A command without
/// `HOME` makes it look the home directory up with `getpwuid(3)` and copy it
/// after the call returns; another thread's lookup rewrites that static buffer
/// as it scans the password file, so the copy could be another line's text and
/// the spawn fail to enter it with ENOENT (#1610).
static SPAWNING: Mutex<()> = Mutex::new(());

impl Terminal {
    pub fn spawn(command: CommandBuilder, rows: u16, cols: u16) -> io::Result<Self> {
        Self::spawn_with(command, rows, cols, Options::default())
    }

    pub fn spawn_with(
        command: CommandBuilder,
        rows: u16,
        cols: u16,
        options: Options,
    ) -> io::Result<Self> {
        let mut command = crate::ownership::prepare(with_shell(command));
        let pair = {
            let _allocation = climon2_platform::pty::allocation()?;
            portable_pty::native_pty_system().openpty(pty_size(rows, cols)?)
        }
        .map_err(io::Error::other)?;
        let path = pair.master.tty_name().expect("a PTY has a name");
        let terminal = climon2_platform::process::unix::Terminal::from_path(&path)?;
        crate::inside::host(&mut command, terminal.device())?;
        let input = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer: Writer = Arc::new(Mutex::new(
            pair.master.take_writer().map_err(io::Error::other)?,
        ));
        let (screen, events) = new_screen(rows, cols, options);
        let marker = command
            .get_env(crate::ownership::MARKER)
            .and_then(|marker| marker.to_str())
            .map(str::to_owned);
        climon2_platform::process::unix::before_fork();
        let child = {
            let _spawning = SPAWNING.lock().expect("spawning lock");
            pair.slave.spawn_command(command)
        }
        .map_err(io::Error::other)?;
        let pid = Pid::from_raw(
            i32::try_from(child.process_id().expect("Unix child pid")).expect("pid fits i32"),
        );
        if let Some(marker) = marker {
            crate::ownership::adopt(&marker, pid.as_raw());
        }
        let reader = spawn_reader(
            Feed {
                input,
                screen: screen.clone(),
                writer: writer.clone(),
                events,
                recent: options.recent,
                hang_up: |error| error.raw_os_error() == Some(nix::libc::EIO),
            },
            |_| (),
        );
        Ok(Self {
            master: pair.master,
            slave: Some(pair.slave),
            writer,
            reader: Some(reader),
            screen,
            pid,
            exit: None,
            on_drop: None,
        })
    }

    /// The process the terminal was spawned with.
    pub fn pid(&self) -> i32 {
        self.pid.as_raw()
    }

    /// Waits until the program on the terminal reads its input raw, as an
    /// interactive program does once it waits for keys. It gives up only as
    /// [`crate::give_up`] does, and fails at once at the end of output.
    pub fn wait_for_input_ready(&self) -> io::Result<()> {
        crate::give_up::poll_for(|| self.input_ready().transpose())
            .unwrap_or_else(|| Err(not_ready(&self.screen.0.lock().expect("screen lock"))))
    }

    /// [`Terminal::wait_for_input_ready`] that fails once `timer` expires,
    /// for a tool that measures time.
    pub fn wait_for_input_ready_timed(&self, timer: &mut impl super::Timer) -> io::Result<()> {
        let (screen, changed) = &*self.screen;
        loop {
            if let Some(ready) = self.input_ready()? {
                return Ok(ready);
            }
            if timer.expired() {
                return Err(not_ready(&screen.lock().expect("screen lock")));
            }
            drop(timer.pause(changed, screen.lock().expect("screen lock")));
        }
    }

    /// `Some` once the program reads its input raw; an error once output
    /// ended without that, or the reader failed.
    fn input_ready(&self) -> io::Result<Option<()>> {
        let fd = self
            .master
            .as_raw_fd()
            .ok_or_else(|| io::Error::other("terminal descriptor unavailable"))?;
        let state = self.screen.0.lock().expect("screen lock");
        state.check()?;
        if terminal_is_raw(fd)? {
            return Ok(Some(()));
        }
        if state.eof {
            return Err(not_ready(&state));
        }
        Ok(None)
    }

    /// How many bytes sent to this terminal are still unread by the
    /// programs on it, as the terminal device itself reports: a test
    /// polls it with `give_up::wait_for`.
    pub fn unread_input(&self) -> io::Result<usize> {
        unread(&self.device()?)
    }

    /// Waits until exactly `count` bytes sent to this terminal are still unread
    /// by the programs on it, as the terminal device itself reports. It gives
    /// up only as [`crate::give_up`] does.
    pub fn wait_for_unread_input(&self, count: usize) -> io::Result<()> {
        let device = self.device()?;
        let mut unread_now = 0;
        let waited = crate::give_up::poll_for(|| match unread(&device) {
            Ok(unread) if unread == count => Some(Ok(())),
            Ok(unread) => {
                unread_now = unread;
                None
            }
            Err(error) => Some(Err(error)),
        });
        waited.unwrap_or_else(|| {
            Err(self.failure(format!("{unread_now} bytes of input unread, not {count}")))
        })
    }

    /// Whether a program's write to this terminal would wait now, its
    /// buffer full while [`Terminal::stop_reading`] holds the host's
    /// reading, as the terminal device itself reports: the poll for
    /// [`crate::give_up::wait_for`] that [`Terminal::wait_for_output_blocked`]
    /// is with a limit of its own (#1032). A program that exited instead
    /// fails the poll: its output will never fill.
    pub fn output_blocked(&mut self) -> io::Result<bool> {
        self.poll_exit()?;
        if let Some(code) = self.exit {
            return Err(io::Error::other(format!(
                "the program exited {code} before its output filled the terminal"
            )));
        }
        self.blocked(&self.opened(std::fs::OpenOptions::new().write(true))?)
    }

    /// Whether the terminal's buffer, asked through `device`, is full and
    /// stays so: the host's reader has stopped, so no late read of its own
    /// makes room again.
    fn blocked(&self, device: &std::fs::File) -> io::Result<bool> {
        Ok(self.parked() && full(device)?)
    }

    /// Waits until a program's write to this terminal would wait, its
    /// buffer full while [`Terminal::stop_reading`] holds the host's
    /// reading, as the terminal device itself reports. A program that waits
    /// inside its write holds the terminal's write lock until the host
    /// reads, so this suits programs that write without waiting, as the
    /// monitor does (#285).
    pub fn wait_for_output_blocked(&self) -> io::Result<()> {
        let device = self.opened(std::fs::OpenOptions::new().write(true))?;
        let waited = crate::give_up::poll_for(|| match self.blocked(&device) {
            Ok(true) => Some(Ok(())),
            Ok(false) => None,
            Err(error) => Some(Err(error)),
        });
        waited.unwrap_or_else(|| Err(self.failure("the terminal's output never filled".into())))
    }

    /// A timed-out wait's error, showing the screen.
    fn failure(&self, what: String) -> io::Error {
        self.screen
            .0
            .lock()
            .expect("screen lock")
            .failure(io::Error::new(io::ErrorKind::TimedOut, what))
    }

    /// The terminal device the programs read, opened without becoming anyone's
    /// controlling terminal.
    fn device(&self) -> io::Result<std::fs::File> {
        self.opened(std::fs::OpenOptions::new().read(true))
    }

    /// The terminal device the programs use, opened as `options` say,
    /// without becoming anyone's controlling terminal.
    fn opened(&self, options: &mut std::fs::OpenOptions) -> io::Result<std::fs::File> {
        use std::os::unix::fs::OpenOptionsExt;
        let path = self
            .master
            .tty_name()
            .ok_or_else(|| io::Error::other("terminal device unnamed"))?;
        options
            .custom_flags(nix::libc::O_NOCTTY | nix::libc::O_NONBLOCK | nix::libc::O_CLOEXEC)
            .open(path)
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> io::Result<()> {
        let size = pty_size(rows, cols)?;
        let mut screen = self.screen.0.lock().expect("screen lock");
        self.master
            .resize(size)
            .map_err(|error| screen.failure(io::Error::other(error)))?;
        screen.resize(rows, cols);
        Ok(())
    }

    fn poll_exit(&mut self) -> io::Result<()> {
        if self.exit.is_none() {
            self.exit = match waitpid(self.pid, Some(WaitPidFlag::WNOHANG)) {
                Ok(WaitStatus::Exited(_, code)) => Some(code),
                Ok(WaitStatus::Signaled(_, signal, _)) => Some(128 + signal as i32),
                Ok(_) | Err(Errno::EINTR) => None,
                Err(error) => return Err(io::Error::from_raw_os_error(error as i32)),
            };
        }
        Ok(())
    }

    fn output_pending(&self) -> bool {
        let mut master = nix::libc::pollfd {
            fd: self.master.as_raw_fd().expect("Unix PTY master"),
            events: nix::libc::POLLIN,
            revents: 0,
        };
        // poll reads one pollfd and returns at once with a zero timeout.
        let ready = unsafe { nix::libc::poll(&mut master, 1, 0) };
        ready != 0 && (ready < 0 || master.revents & nix::libc::POLLIN != 0)
    }

    /// Waits until the program exited and its output ended, giving its
    /// exit code (128 plus the signal that ended it). It gives up only as
    /// [`crate::give_up`] does, after minutes.
    pub fn wait_exit(&mut self) -> io::Result<i32> {
        crate::give_up::poll_for(|| self.exited().transpose())
            .unwrap_or_else(|| Err(self.not_exited()))
    }

    /// [`Terminal::wait_exit`] that fails once `timer` expires, for a tool
    /// that measures time.
    pub fn wait_exit_timed(&mut self, timer: &mut impl super::Timer) -> io::Result<i32> {
        loop {
            if let Some(code) = self.exited()? {
                return Ok(code);
            }
            if timer.expired() {
                return Err(self.not_exited());
            }
            let (screen, changed) = &*self.screen;
            drop(timer.pause(changed, screen.lock().expect("screen lock")));
        }
    }

    /// The program's exit code once it exited and its output ended; the
    /// terminal's side of the program's terminal is closed once the
    /// program exited and nothing is left to read, so its output ends.
    fn exited(&mut self) -> io::Result<Option<i32>> {
        self.poll_exit()
            .map_err(|error| self.screen.0.lock().expect("screen lock").failure(error))?;
        let (screen, _) = &*self.screen;
        let state = screen.lock().expect("screen lock");
        state.check()?;
        if self.exit.is_some() && !self.output_pending() {
            self.slave = None;
        }
        Ok(self.exit.filter(|_| state.eof))
    }

    /// The error of a wait for an exit that did not come, showing the screen.
    fn not_exited(&self) -> io::Error {
        self.screen
            .0
            .lock()
            .expect("screen lock")
            .failure(io::Error::new(
                io::ErrorKind::TimedOut,
                "child did not exit and close its PTY",
            ))
    }
}

/// The error of a wait for raw input that did not come, showing the screen.
fn not_ready(state: &super::Screen) -> io::Error {
    state.failure(io::Error::new(
        io::ErrorKind::TimedOut,
        "terminal input did not become ready",
    ))
}

/// A second terminal that a command opens by path as its input, and that the
/// test hangs up while the command's own terminal stays open.
pub struct InputTerminal {
    master: Box<dyn MasterPty + Send>,
    _slave: Box<dyn SlavePty + Send>,
    path: std::path::PathBuf,
}

impl InputTerminal {
    pub fn open(rows: u16, cols: u16) -> io::Result<Self> {
        let pair = {
            let _allocation = climon2_platform::pty::allocation()?;
            portable_pty::native_pty_system().openpty(pty_size(rows, cols)?)
        }
        .map_err(io::Error::other)?;
        let path = pair
            .master
            .tty_name()
            .ok_or_else(|| io::Error::other("terminal device unnamed"))?;
        Ok(Self {
            master: pair.master,
            _slave: pair.slave,
            path,
        })
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Closes the master side: every reader of the terminal sees it hang up.
    pub fn hang_up(self) {
        drop(self.master);
    }
}

/// Input queued on a terminal device that no reader has taken yet.
fn unread(device: &std::fs::File) -> io::Result<usize> {
    use std::os::fd::AsRawFd;
    let mut count: nix::libc::c_int = 0;
    // FIONREAD writes one int, the count of bytes queued for reading.
    if unsafe { nix::libc::ioctl(device.as_raw_fd(), nix::libc::FIONREAD, &mut count) } == -1 {
        return Err(io::Error::last_os_error());
    }
    usize::try_from(count).map_err(io::Error::other)
}

/// Whether the terminal's buffer is full: no write to it is under way,
/// yet a write would take nothing. Linux reports a terminal unwritable
/// while any write to it is under way, holding its write lock, however much
/// room is left, and a loaded host can deschedule that write midway for
/// milliseconds. A write of nothing through the nonblocking `device` is
/// refused while one is, and writes nothing otherwise.
fn full(device: &std::fs::File) -> io::Result<bool> {
    match nix::unistd::write(device, &[]) {
        Ok(_) => Ok(!writable(device)?),
        Err(Errno::EAGAIN) => Ok(false),
        Err(error) => Err(io::Error::from(error)),
    }
}

/// Whether a write to `device` would take bytes now.
fn writable(device: &std::fs::File) -> io::Result<bool> {
    use std::os::fd::AsRawFd;
    let mut entry = nix::libc::pollfd {
        fd: device.as_raw_fd(),
        events: nix::libc::POLLOUT,
        revents: 0,
    };
    // poll reads and updates one pollfd and returns at once with a zero
    // timeout.
    if unsafe { nix::libc::poll(&mut entry, 1, 0) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(entry.revents & nix::libc::POLLOUT != 0)
}

fn terminal_is_raw(fd: i32) -> io::Result<bool> {
    let mut termios = std::mem::MaybeUninit::<nix::libc::termios>::uninit();
    if unsafe { nix::libc::tcgetattr(fd, termios.as_mut_ptr()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let termios = unsafe { termios.assume_init() };
    Ok(termios.c_lflag & (nix::libc::ICANON | nix::libc::ECHO) == 0)
}

fn pty_size(rows: u16, cols: u16) -> io::Result<PtySize> {
    check_size(rows, cols)?;
    Ok(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    })
}

impl Terminal {
    /// Runs `check` on the most recent output bytes ([`Terminal::received`])
    /// when this terminal is dropped, unless the test has already failed:
    /// the blanket checks of a hub monitor's output (#515).
    pub fn check_on_drop(&mut self, check: impl FnOnce(&[u8]) + Send + 'static) {
        self.on_drop = Some(Box::new(check));
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if let Some(check) = self.on_drop.take()
            && !thread::panicking()
        {
            check(&self.received());
        }
        if let Err(error) = self.poll_exit() {
            eprintln!("PTY child {} status failed: {error}", self.pid);
        }
        match killpg(self.pid, Signal::SIGKILL) {
            Ok(()) | Err(Errno::ESRCH) => (),
            Err(error) => eprintln!("PTY group {} cleanup failed: {error}", self.pid),
        }
        if self.exit.is_none() {
            match waitpid(self.pid, None) {
                Ok(_) | Err(Errno::ECHILD) => (),
                Err(error) => eprintln!("PTY child {} reap failed: {error}", self.pid),
            }
        }
        self.slave = None;
        // A reader that already ended is joined, so its panic fails the
        // test; one still reading ends by itself once the last holder of
        // the PTY's other side lets it go, which no test waits for.
        if let Some(reader) = self.reader.take()
            && reader.is_finished()
        {
            reader.join().expect("PTY reader panicked");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::give_up;
    use std::io::Write;

    /// #2017: output is blocked once the reader is parked and the buffer is
    /// full, and not with either alone: a reader not yet parked may still
    /// take a chunk of a full buffer, and a parked one leaves room in a
    /// buffer nothing filled.
    #[test]
    fn output_is_blocked_only_with_the_reader_parked_and_the_buffer_full() {
        let mut command = CommandBuilder::new("/bin/sh");
        command.args(["-c", "read line"]);
        let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
        let mut device = terminal
            .opened(std::fs::OpenOptions::new().write(true))
            .unwrap();
        terminal.stop_reading();
        give_up::wait_for("the reader to park", || {
            if terminal.parked() {
                return Some(());
            }
            // Ends a read under way.
            device.write_all(b"x").unwrap();
            None
        });
        assert!(!terminal.output_blocked().unwrap(), "blocked with room");
        give_up::wait_for("the buffer to fill", || match device.write(&[b'x'; 1024]) {
            Ok(_) => None,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                terminal.output_blocked().unwrap().then_some(())
            }
            Err(error) => panic!("{error}"),
        });
        terminal.wait_for_output_blocked().unwrap();
        // As while a read that began before the stop is still to come.
        terminal.screen.0.lock().unwrap().parked = false;
        assert!(!terminal.output_blocked().unwrap(), "blocked, not parked");
        // An open device would keep the output from ending.
        drop(device);
        terminal.resume_reading();
        terminal.send("\n").unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), 0);
    }
}
