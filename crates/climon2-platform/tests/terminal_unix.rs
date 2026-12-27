#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_platform::{terminal, waiting};
use std::{
    fs::File,
    os::fd::{AsRawFd, FromRawFd},
    process::{Child, Command, Stdio},
    sync::Mutex,
};

/// Held by each test that makes a terminal raw or changes the prompt
/// signals, and by each test that panics on purpose: a panic on any thread
/// hands a raw terminal back (the panic hook), which would leave a prompt
/// test beside it waiting for bytes a cooked terminal never gives (#1818).
static RAW_TEST: Mutex<()> = Mutex::new(());

/// How long a wait for something that must come lasts before the test
/// fails.
const GIVE_UP: std::time::Duration = std::time::Duration::from_secs(300);

fn pty() -> (File, File) {
    let (mut master, mut slave) = (-1, -1);
    let _allocation = climon2_platform::pty::allocation().unwrap();
    assert_eq!(
        unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        },
        0
    );
    unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) }
}

fn flags(file: &File) -> libc::tcflag_t {
    let mut state = std::mem::MaybeUninit::uninit();
    assert_eq!(
        unsafe { libc::tcgetattr(file.as_raw_fd(), state.as_mut_ptr()) },
        0
    );
    // Darwin marks pending input when canonical processing is restored.
    unsafe { state.assume_init() }.c_lflag & !libc::PENDIN
}

#[test]
fn issue20_real_pty_raw_mode_restores_on_drop_and_panic_without_screen_sequences() {
    let _lock = RAW_TEST.lock().unwrap();
    let (_master, slave) = pty();
    let original = flags(&slave);
    {
        let _raw = terminal::RawModeGuard::new(&slave).unwrap();
        assert_eq!(flags(&slave) & (libc::ICANON | libc::ECHO | libc::ISIG), 0);
    }
    assert_eq!(flags(&slave), original);
    let raw = terminal::RawModeGuard::new(&slave).unwrap();
    let result = std::panic::catch_unwind(|| {
        panic!("owned terminal panic");
    });
    assert!(result.is_err());
    // The guard is still alive: this checks the panic hook, not Drop again.
    assert_eq!(flags(&slave), original);
    drop(raw);
}

/// #20: one client process owns raw mode once; a second owner is refused without touching termios.
#[test]
fn issue20_second_raw_mode_owner_is_refused() {
    let _lock = RAW_TEST.lock().unwrap();
    let (_master, slave) = pty();
    let (_other_master, other) = pty();
    let original = flags(&other);
    let _raw = terminal::RawModeGuard::new(&slave).unwrap();
    let error = terminal::RawModeGuard::new(&other)
        .err()
        .expect("second raw owner");
    assert_eq!(error.to_string(), "raw terminal already owned");
    assert_eq!(flags(&other), original);
}

#[test]
fn issue20_real_pty_size_and_zero_fallback() {
    let (_master, slave) = pty();
    assert_eq!(terminal::size(&slave).unwrap().cols, 80);
    let size = libc::winsize {
        ws_row: 43,
        ws_col: 132,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    assert_eq!(
        unsafe { libc::ioctl(slave.as_raw_fd(), libc::TIOCSWINSZ, &size) },
        0
    );
    let size = terminal::size(&slave).unwrap();
    assert_eq!((size.cols, size.rows), (132, 43));
    assert!(terminal::RawModeGuard::new(&File::open("/dev/null").unwrap()).is_err());
}

#[test]
fn issue20_signals_coalesce_resize_and_report_exit_signal() {
    // A prompt's signals would hear this test's SIGTERM too.
    let _lock = RAW_TEST.lock().unwrap();
    let signals = terminal::Signals::client().unwrap();
    unsafe {
        libc::raise(libc::SIGWINCH);
        libc::raise(libc::SIGWINCH);
    }
    assert!(signals.take_resize());
    assert!(!signals.take_resize());
    unsafe {
        libc::raise(libc::SIGTERM);
    }
    assert_eq!(signals.termination_signal(), Some(15));
    // Unix terminals have no Ctrl+Break (#326): no signal is one.
    assert!(!signals.take_break());
}

/// The signals that stop a client are HUP, INT and TERM, and a client's
/// signals hear each of them as its termination.
#[test]
fn a_client_hears_each_stopping_signal_as_its_termination() {
    // A prompt's signals would hear these signals too.
    let _lock = RAW_TEST.lock().unwrap();
    assert_eq!(terminal::STOPPING_SIGNALS, [1, 2, 15]);
    let signals = terminal::Signals::client().unwrap();
    for &signal in terminal::STOPPING_SIGNALS {
        assert_eq!(unsafe { libc::raise(signal as libc::c_int) }, 0);
        assert_eq!(signals.termination_signal(), Some(signal));
    }
}

/// Reads `master` until what it has read ends with `text`.
fn read_until(master: &mut File, text: &[u8]) {
    use std::io::Read;
    let mut read = Vec::new();
    while !read.ends_with(text) {
        let mut chunk = [0u8; 64];
        let count = master.read(&mut chunk).unwrap();
        assert_ne!(count, 0, "{read:?}");
        read.extend_from_slice(&chunk[..count]);
    }
}

/// #139: a nested-start prompt discards input typed before it, shows its
/// text on its output, gives typed bytes one at a time, so nothing after an
/// answer is taken, ends its wait on each signal that would end the process,
/// with 128 + signal, and restores the terminal when dropped.
#[test]
fn a_prompt_flushes_type_ahead_reads_bytes_singly_and_ends_on_signals() {
    use climon2_core::session::Input;
    use std::io::Write;
    let _lock = RAW_TEST.lock().unwrap();
    with_handlers(&[libc::SIG_DFL; 4], || {
        let (mut master, slave) = pty();
        let original = flags(&slave);
        master.write_all(b"early\r").unwrap();
        read_until(&mut master, b"early\r\n");
        let mut prompt =
            terminal::Prompt::new(slave.try_clone().unwrap(), slave.try_clone().unwrap()).unwrap();
        prompt.show("SHOWN\r\n").unwrap();
        read_until(&mut master, b"SHOWN\r\n");
        master.write_all(b"yz").unwrap();
        assert_eq!(prompt.read_input().unwrap(), Input::Key(b'y'));
        assert_eq!(prompt.read_input().unwrap(), Input::Key(b'z'));
        for signal in PROMPT_SIGNALS {
            unsafe { libc::raise(signal) };
            assert_eq!(
                prompt.read_input().unwrap(),
                Input::Ended(128 + signal as u32)
            );
        }
        drop(prompt);
        assert_eq!(flags(&slave), original);
    });
}

/// #1435: what was typed before is discarded, a line that has not ended
/// among it, so the line that answers a question is the one typed after it
/// was asked, given once Enter ends it. No byte of it waits before that.
/// An end of the input is an empty read.
#[test]
fn a_line_that_answers_is_the_one_typed_after_the_question() {
    use std::io::{ErrorKind, Read, Write};
    let (mut master, slave) = pty();
    let original = flags(&slave);
    master.write_all(b"early\rhalf").unwrap();
    read_until(&mut master, b"early\r\nhalf");
    let mut line = terminal::LineInput::new(slave.try_clone().unwrap()).unwrap();
    let mut read = [0u8; 64];
    let none = line.read(&mut read).unwrap_err();
    assert_eq!(none.kind(), ErrorKind::WouldBlock);
    let wait = |line: &terminal::LineInput, limit| {
        waiting::wait(&mut [line.watch_input()], limit).unwrap()
    };
    assert_eq!(wait(&line, std::time::Duration::ZERO), 0);
    master.write_all(b"2\r").unwrap();
    assert_eq!(wait(&line, GIVE_UP), 1);
    assert_eq!(line.read(&mut read).unwrap(), 2);
    assert_eq!(read[..2], *b"2\n");
    master.write_all(b"\x04").unwrap();
    assert_eq!(wait(&line, GIVE_UP), 1);
    assert_eq!(line.read(&mut read).unwrap(), 0);
    assert_eq!(flags(&slave), original, "the terminal is never raw");
}

/// #1818 (the cause): a panic on another thread hands the prompt's terminal
/// back, cooked, so bytes typed without a line end are never readable and
/// the prompt waits on. A test that panicked beside the prompt test did
/// this; it hung until a signal ended its wait.
#[test]
fn a_panic_on_another_thread_hands_back_the_prompts_terminal() {
    let _lock = RAW_TEST.lock().unwrap();
    with_handlers(&[libc::SIG_DFL; 4], || {
        let (_master, slave) = pty();
        let original = flags(&slave);
        let prompt =
            terminal::Prompt::new(slave.try_clone().unwrap(), slave.try_clone().unwrap()).unwrap();
        assert_ne!(flags(&slave), original);
        let panicked = std::thread::spawn(|| panic!("a test beside the prompt")).join();
        assert!(panicked.is_err());
        assert_eq!(flags(&slave), original);
        drop(prompt);
    });
}

/// #1818: every test in this program is this file's own, so each one that
/// panics on purpose can hold [`RAW_TEST`]. A shared helper included by
/// `#[path]` brings its own tests along, which run beside these.
#[test]
fn this_program_runs_only_this_files_tests() {
    let listed = Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .output()
        .unwrap();
    assert!(listed.status.success());
    let listed = String::from_utf8(listed.stdout).unwrap();
    let tests: Vec<&str> = listed
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .collect();
    assert!(tests.contains(&"this_program_runs_only_this_files_tests"));
    let others: Vec<&&str> = tests.iter().filter(|name| name.contains("::")).collect();
    assert!(others.is_empty(), "{others:?}");
}

/// #139: a signal the prompt recorded wins over a typed Enter: its answer
/// is the ending, given once the terminal is restored.
#[test]
fn a_prompt_answers_with_a_recorded_signal_over_enter() {
    use climon2_core::session::Answer;
    use std::io::Write;
    let _lock = RAW_TEST.lock().unwrap();
    with_handlers(&[libc::SIG_DFL; 4], || {
        let (mut master, slave) = pty();
        let original = flags(&slave);
        let prompt =
            terminal::Prompt::new(slave.try_clone().unwrap(), slave.try_clone().unwrap()).unwrap();
        master.write_all(b"\r").unwrap();
        unsafe { libc::raise(libc::SIGTERM) };
        assert_eq!(prompt.answer().unwrap(), Answer::Ended(143));
        assert_eq!(flags(&slave), original);
    });
}

const PROMPT_SIGNALS: [libc::c_int; 4] = [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM];

/// Each prompt signal's current disposition.
fn dispositions() -> Vec<libc::sigaction> {
    PROMPT_SIGNALS
        .iter()
        .map(|signal| {
            let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
            assert_eq!(
                unsafe { libc::sigaction(*signal, std::ptr::null(), &mut action) },
                0
            );
            action
        })
        .collect()
}

/// Each prompt signal's current handler.
fn handlers() -> Vec<libc::sighandler_t> {
    dispositions()
        .iter()
        .map(|action| action.sa_sigaction)
        .collect()
}

/// Runs `body` with the prompt signals' handlers set to `handlers`, then
/// puts back the dispositions this process had.
fn with_handlers(handlers: &[libc::sighandler_t; 4], body: impl FnOnce()) {
    let saved = dispositions();
    for (signal, handler) in PROMPT_SIGNALS.iter().zip(handlers) {
        unsafe { libc::signal(*signal, *handler) };
    }
    body();
    for (signal, action) in PROMPT_SIGNALS.iter().zip(&saved) {
        unsafe { libc::sigaction(*signal, action, std::ptr::null_mut()) };
    }
}

/// #139: a prompt handles each signal that is not ignored, leaves ignored
/// ones ignored, as a background job of a non-interactive shell has SIGINT
/// and SIGQUIT, and when dropped puts back exactly what it replaced: the
/// default action, so that the signals end the process again while the
/// session starts.
#[test]
fn a_prompt_keeps_ignored_signals_and_puts_back_each_disposition() {
    let _lock = RAW_TEST.lock().unwrap();
    let (default, ignore) = (libc::SIG_DFL, libc::SIG_IGN);
    for earlier in [
        [default; 4],
        [ignore; 4],
        // SIGHUP, SIGINT, SIGQUIT, SIGTERM.
        [default, ignore, ignore, default],
    ] {
        with_handlers(&earlier, || {
            let (_master, slave) = pty();
            let prompt =
                terminal::Prompt::new(slave.try_clone().unwrap(), slave.try_clone().unwrap())
                    .unwrap();
            for (during, before) in handlers().iter().zip(&earlier) {
                assert_eq!(*during == ignore, *before == ignore, "{earlier:?}");
                assert_ne!(*during, default, "{earlier:?}");
            }
            drop(prompt);
            assert_eq!(handlers(), earlier, "{earlier:?}");
        });
    }
}

/// #139: a prompt whose terminal is lost, its pty master closed, reads it
/// as gone (EIO on Linux), never as a failure.
#[test]
fn a_prompt_reads_a_lost_terminal_as_gone() {
    use climon2_core::session::Input;
    let _lock = RAW_TEST.lock().unwrap();
    let (master, slave) = pty();
    let mut prompt =
        terminal::Prompt::new(slave.try_clone().unwrap(), slave.try_clone().unwrap()).unwrap();
    drop(master);
    assert_eq!(prompt.read_input().unwrap(), Input::Gone);
}

fn terminal_fixture(mode: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(fixture::fixture_args("owned_terminal_fixture"))
        .env("CLIMON2_TERMINAL_FIXTURE", mode);
    command
}

/// Waits for the fixture to exit. Not through the shared give-up helper:
/// included here, its own tests would run in this program, and two of them
/// panic on purpose (#1818). A hung fixture is the test runner's to end.
fn wait_fixture(mut child: Child) {
    let status = child.wait().unwrap();
    assert!(status.success(), "terminal fixture status: {status}");
}

#[test]
#[ignore = "owned subprocess fixture"]
fn owned_terminal_fixture() {
    match std::env::var("CLIMON2_TERMINAL_FIXTURE").unwrap().as_str() {
        "daemon-signals" => {
            for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGPIPE] {
                unsafe {
                    libc::signal(signal, libc::SIG_DFL);
                }
            }
            let signals = terminal::Signals::daemon().unwrap();
            for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGPIPE] {
                assert_eq!(unsafe { libc::raise(signal) }, 0);
                assert_eq!(signals.termination_signal(), None);
            }
            let woken = || {
                let mut watches = [signals.watch()];
                waiting::wait(&mut watches, std::time::Duration::ZERO).unwrap() == 1
            };
            // With nothing to take it does not wait.
            signals.take_wakes();
            assert!(!woken());
            assert_eq!(unsafe { libc::raise(libc::SIGCHLD) }, 0);
            assert!(woken());
            signals.take_wakes();
            assert!(!woken());
            assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
            assert_eq!(signals.termination_signal(), Some(15));
            assert!(woken());
        }
        "tty" => {
            let accepted = std::env::var("CLIMON2_EXPECT_TTY").unwrap() == "yes";
            let result = terminal::require_ttys();
            if accepted {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err().to_string(), "c2 exec needs a terminal");
            }
        }
        "standard" => {
            use std::io::Write;
            // Stdin is a 40 by 100 terminal and stdout another.
            let size = terminal::size(&terminal::input().unwrap()).unwrap();
            assert_eq!((size.cols, size.rows), (100, 40));
            terminal::output().unwrap().write_all(b"OUTPUT").unwrap();
        }
        "last-frame" => {
            use std::io::Write;
            let terminal = terminal::Bridged::new(terminal::input().unwrap()).unwrap();
            let mut output = terminal::screen_output().unwrap();
            output.write_all(&flood()).unwrap();
            output.flush().unwrap();
            drop(output);
            drop(terminal);
            // Nothing follows the last frame: not even the harness's result.
            unsafe { libc::_exit(0) }
        }
        _ => unreachable!(),
    }
}

#[test]
fn issue19_daemon_ignores_hup_int_pipe_and_defers_term_in_owned_process() {
    wait_fixture(terminal_fixture("daemon-signals").spawn().unwrap());
}

#[test]
fn issue20_tty_requires_both_stdin_and_stdout_but_not_stderr() {
    for (input_tty, output_tty) in [(true, true), (false, true), (true, false)] {
        let (_master, slave) = pty();
        let mut command = terminal_fixture("tty");
        command
            .env(
                "CLIMON2_EXPECT_TTY",
                if input_tty && output_tty { "yes" } else { "no" },
            )
            .stdin(if input_tty {
                Stdio::from(slave.try_clone().unwrap())
            } else {
                Stdio::null()
            })
            .stdout(if output_tty {
                Stdio::from(slave)
            } else {
                Stdio::null()
            })
            .stderr(Stdio::null());
        wait_fixture(command.spawn().unwrap());
    }
}

/// `input` is stdin's terminal and `output` stdout's, when they are two
/// terminals.
#[test]
fn input_is_stdins_terminal_and_output_stdouts() {
    use std::io::Read;
    let (_input_master, input) = pty();
    let (mut output_master, output) = pty();
    let size = libc::winsize {
        ws_row: 40,
        ws_col: 100,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    assert_eq!(
        unsafe { libc::ioctl(input.as_raw_fd(), libc::TIOCSWINSZ, &size) },
        0
    );
    let mut command = terminal_fixture("standard");
    command
        .stdin(Stdio::from(input))
        .stdout(Stdio::from(output))
        .stderr(Stdio::null());
    let child = command.spawn().unwrap();
    drop(command);
    // The fixture's harness writes its own lines after the output.
    let mut read = Vec::new();
    while !read.windows(6).any(|window| window == b"OUTPUT") {
        let mut chunk = [0u8; 64];
        let count = output_master.read(&mut chunk).unwrap();
        assert_ne!(count, 0, "{read:?}");
        read.extend_from_slice(&chunk[..count]);
    }
    wait_fixture(child);
}

/// #139: a hang-up opening the prompt's terminal, or showing its text on a
/// terminal already lost, answers the prompt as a terminal gone, as a lost
/// terminal does while it waits; any other failure is returned.
#[test]
fn a_hang_up_anywhere_in_a_prompt_answers_gone() {
    use climon2_core::session::Answer;
    use std::io;
    let _lock = RAW_TEST.lock().unwrap();
    let eio = || Err(io::Error::from_raw_os_error(libc::EIO));
    let (_master, slave) = pty();
    assert_eq!(
        terminal::ask(eio(), slave.try_clone(), "text").unwrap(),
        Answer::Gone
    );
    assert_eq!(
        terminal::ask(slave.try_clone(), eio(), "text").unwrap(),
        Answer::Gone
    );
    let ebadf = terminal::ask(
        Err(io::Error::from_raw_os_error(libc::EBADF)),
        slave.try_clone(),
        "text",
    )
    .unwrap_err();
    assert_eq!(ebadf.raw_os_error(), Some(libc::EBADF));
    let (master, slave) = pty();
    drop(master);
    with_handlers(&[libc::SIG_DFL; 4], || {
        assert_eq!(
            terminal::ask(slave.try_clone(), slave.try_clone(), "text").unwrap(),
            Answer::Gone
        );
    });
}

/// Makes `file`'s open file non-blocking, as `Bridged` makes a terminal
/// whose output shares its input's open file.
fn nonblocking(file: &File) {
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    assert!(flags >= 0);
    assert_eq!(
        unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) },
        0
    );
}

/// More than any terminal holds unread: Linux holds tens of kilobytes,
/// macOS about one.
const FLOOD: usize = 1 << 20;

/// `FLOOD` letters in order, which a terminal passes through unchanged.
fn flood() -> Vec<u8> {
    (0..FLOOD).map(|at| b'a' + (at % 26) as u8).collect()
}

/// Reads `master` until it has `count` bytes or the writing side is gone.
fn read_up_to(master: &mut File, count: usize) -> Vec<u8> {
    use std::io::Read;
    let mut read = Vec::new();
    let mut chunk = vec![0u8; 4096];
    while read.len() < count {
        match master.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(taken) => read.extend_from_slice(&chunk[..taken]),
        }
    }
    read
}

/// An output takes something until it is stopped and full, and again once
/// it is let go and read. One whose reader is gone takes it too: the write
/// fails at once.
#[test]
fn a_stopped_full_terminal_takes_no_output_until_it_is_let_go() {
    use std::io::Write;
    let (mut master, mut slave) = pty();
    assert!(terminal::takes_output(&slave));
    nonblocking(&slave);
    let flow = |action| assert_eq!(unsafe { libc::tcflow(slave.as_raw_fd(), action) }, 0);
    flow(libc::TCOOFF);
    let mut taken = 0;
    let refused = loop {
        match (&slave).write(b"xxxxxxxx") {
            Ok(count) => taken += count,
            Err(error) => break error,
        }
    };
    assert_eq!(refused.kind(), std::io::ErrorKind::WouldBlock);
    assert!(!terminal::takes_output(&slave));
    flow(libc::TCOON);
    read_up_to(&mut master, taken);
    assert!(terminal::takes_output(&slave));
    slave.write_all(b"x").unwrap();
    drop(master);
    assert!(terminal::takes_output(&slave));
}

/// #1032 (the reproduction): a non-blocking terminal output that nobody
/// reads fills, and an ordinary write of a frame larger than its room then
/// fails part way with "would block", as the relay's frame did on macOS.
#[test]
fn a_full_non_blocking_terminal_refuses_the_rest_of_a_plain_write() {
    use std::io::Write;
    let (_master, mut slave) = pty();
    nonblocking(&slave);
    let error = slave.write_all(&flood()).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
}

/// #1032: the screen output on the same full, non-blocking terminal waits
/// for room instead, carrying on where it stopped once the terminal reads,
/// so every byte arrives in order and the write succeeds.
///
/// The writer keeps the terminal open until every byte is read (#1118): on
/// macOS the last close of a non-blocking terminal throws away what it
/// still holds unread, up to its 1 KiB of room, where Linux keeps it for
/// the reader. A writer that fails closes the terminal at once, so the
/// reader stops and the test shows how many bytes arrived.
#[test]
fn a_screen_output_waits_for_room_on_a_full_non_blocking_terminal() {
    use std::io::Write;
    let (mut master, slave) = pty();
    nonblocking(&slave);
    let (all_read, read_all) = std::sync::mpsc::channel::<()>();
    let writer = std::thread::spawn(move || {
        let mut output = terminal::ScreenOutput::new(slave);
        let written = output.write_all(&flood()).and_then(|()| output.flush());
        if written.is_ok() {
            read_all.recv().ok();
        }
        written
    });
    let read = read_up_to(&mut master, FLOOD);
    all_read.send(()).ok();
    writer.join().unwrap().unwrap();
    assert!(read == flood(), "{} of {FLOOD} bytes arrived", read.len());
}

/// Runs a program that bridges `slave`, as the relay, the monitor and a
/// client do, writes one `FLOOD`-byte frame through its screen output and
/// exits as the terminal's last holder; returns all its terminal received,
/// read until the terminal closed.
fn last_frame_of_a_program_exiting_on(mut master: File, slave: File) -> Vec<u8> {
    for end in [&master, &slave] {
        // Only the program holds the terminal: no other child inherits it.
        assert_eq!(
            unsafe { libc::fcntl(end.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) },
            0
        );
    }
    let mut command = terminal_fixture("last-frame");
    command
        .stdin(Stdio::from(slave.try_clone().unwrap()))
        .stdout(Stdio::from(slave))
        .stderr(Stdio::null());
    let mut child = command.spawn().unwrap();
    drop(command);
    let received = read_up_to(&mut master, usize::MAX);
    assert!(child.wait().unwrap().success());
    received
}

/// The last frame is the last thing the terminal received, every byte of
/// it, after whatever the test harness printed first.
fn assert_whole_last_frame(received: &[u8]) {
    let frame = flood();
    let start = received
        .windows(26)
        .position(|letters| letters == &frame[..26])
        .expect("the frame never started");
    let arrived = &received[start..];
    assert!(
        arrived == frame,
        "{} of {FLOOD} bytes arrived",
        arrived.len()
    );
}

/// #1120: a program on a terminal it found non-blocking leaves it
/// non-blocking, and on macOS the last close of a non-blocking terminal
/// throws away what it holds unread; letting go of the terminal waits for
/// it to drain first, so the whole last frame arrives. Linux keeps it.
#[test]
fn a_program_on_a_terminal_it_found_non_blocking_delivers_its_whole_last_frame() {
    let (master, slave) = pty();
    nonblocking(&slave);
    assert_whole_last_frame(&last_frame_of_a_program_exiting_on(master, slave));
}

/// #1120: a program that made a blocking terminal non-blocking gives its
/// flags back before it exits, so the last close waits for the unread end
/// of its last frame to drain.
#[test]
fn a_program_on_a_blocking_terminal_delivers_its_whole_last_frame() {
    let (master, slave) = pty();
    assert_whole_last_frame(&last_frame_of_a_program_exiting_on(master, slave));
}
