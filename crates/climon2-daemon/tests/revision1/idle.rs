//! A quiet session's daemon at rest (#1461): it takes a turn only when
//! something happens, a handle's input or output, a signal or its next
//! deadline, never a tick at a time, so a home of quiet sessions costs
//! almost nothing. Driven by the `test-hooks` controllable clock, which the
//! tests wake each time they move it, so the daemon's turns are counted
//! exactly, on a timers clock standing still, so nothing but the test ends
//! a daemon's sleep.
use super::{
    advance, end_by_kill, exited, fixture_pid,
    interactive::{Attached, geometry},
    rested, stand_status_clock, status,
    status::Watcher,
    turns,
};
use crate::Session;
use climon2_core::wire::StatusState;
use climon2_test_term::hook_clock::StillClock;
use std::process::Command;

/// A kept session of `mode` on both clocks standing still, whose daemon
/// was woken once and so sleeps from then on until something happens; and
/// its timers clock.
fn resting(mode: &str) -> (Session, StillClock) {
    resting_with(mode, |_| ())
}

/// [`resting`], its daemon's command configured by `configure` too.
fn resting_with(mode: &str, configure: impl FnOnce(&mut Command)) -> (Session, StillClock) {
    let (session, timers) = crate::timed_with(mode, |command, home| {
        stand_status_clock(command, home);
        crate::keep(command);
        configure(command);
    });
    rested(&session);
    advance(&session, 1);
    (session, timers)
}

/// #1461 (Contract, controllable clock): the daemon of a kept session that
/// prints nothing, watched by a passive monitor connection as a monitor at
/// capacity watches each of its sessions, sleeps between turns. Over a
/// minute moved in 250 ms steps on both its clocks, past dozens of job
/// looks and status samples, each step costs exactly the one turn that read
/// it, with every deadline it passed served there, and each turn ends in a
/// sleep with nothing under way, which only the next step ends. A daemon
/// that looked every tick would take no such sleep. It still answers at
/// once afterwards.
#[test]
fn a_quiet_sessions_daemon_takes_one_turn_per_clock_step_and_none_between() {
    let (session, timers) = resting("silent");
    let (mut watcher, initial) = Watcher::open(&session);
    assert_eq!(initial, status(StatusState::Idle, 0, None));
    advance(&session, 2);
    let (turned, slept) = turns(&session);
    for step in 1..=240 {
        timers.set(step * 250);
        advance(&session, 2 + step * 250);
        let expected = (turned + step, slept + step);
        assert_eq!(turns(&session), expected, "turns and sleeps by step {step}");
    }
    watcher.quiet();
    drop(watcher);
    end_by_kill(session);
}

/// #1461: a session that still waits for its first client sleeps between
/// turns as any quiet session does. Its wait ends at a deadline on the
/// session's clock, which a turn reads when the clock moves: over four of
/// that wait's five seconds, in 250 ms steps, each step costs the one turn
/// that read it. A daemon that looked every tick while it waited would
/// take no such sleep.
#[test]
fn a_session_waiting_for_its_first_client_sleeps_between_turns() {
    let (session, timers) = crate::timed_with("silent", |command, home| {
        stand_status_clock(command, home);
    });
    rested(&session);
    advance(&session, 1);
    advance(&session, 2);
    let (turned, slept) = turns(&session);
    for step in 1..=16 {
        timers.set(step * 250);
        advance(&session, 2 + step * 250);
        let expected = (turned + step, slept + step);
        assert_eq!(turns(&session), expected, "turns and sleeps by step {step}");
    }
    end_by_kill(session);
}

/// Has the command of `closes-terminal` do `word`.
fn tell(session: &Session, word: &str) {
    std::fs::write(session.directory.path().join("go"), format!("{word}\n")).unwrap();
}

/// #1909: a command that closed its terminal and goes on costs no more than
/// one that prints nothing: over 60 steps of the clock its daemon takes one
/// turn each and sleeps in between, though nothing has the terminal open. A
/// daemon whose waits the closed terminal ends takes turn after turn. The
/// command's end is noticed at once, with its status: the clocks stand
/// still, so only that can wake the daemon.
#[test]
fn a_command_that_closed_its_terminal_leaves_its_daemon_asleep_until_something_happens() {
    let (mut session, timers) = resting("closes-terminal");
    fixture_pid(&session);
    let (mut watcher, initial) = Watcher::open(&session);
    assert_eq!(initial, status(StatusState::Idle, 0, None));
    advance(&session, 2);
    let (turned, slept) = turns(&session);
    for step in 1..=60 {
        timers.set(step * 250);
        advance(&session, 2 + step * 250);
        let expected = (turned + step, slept + step);
        assert_eq!(turns(&session), expected, "turns and sleeps by step {step}");
    }
    watcher.quiet();
    tell(&session, "exit");
    watcher.ended(&exited(7), 15_002);
    session.finish();
}

/// #1909: what a command prints once it opened the terminal again, after it
/// had closed it, reaches the controller. The clocks stand still, so only
/// that output can wake the daemon.
#[test]
fn a_command_that_opens_its_closed_terminal_again_is_heard() {
    let (session, _timers) = resting("closes-terminal");
    fixture_pid(&session);
    let size = geometry(91, 37);
    let mut attached = Attached::open(&session, size, &[], size);
    attached.confirm_ready();
    advance(&session, 2);
    for word in ["first", "second"] {
        tell(&session, word);
        attached.until_displayed(word.as_bytes(), 1);
    }
    drop(attached);
    end_by_kill(session);
}

/// #1461: input the terminal did not take whole is written on, a tick at a
/// time, by a daemon that nothing else wakes: the clocks stand still, and
/// the command prints nothing for what it reads. The `pty-write-partial`
/// hook has each write take one byte.
#[test]
fn input_still_on_its_way_to_the_command_is_written_while_nothing_else_happens() {
    let (mut session, _timers) = resting_with("paste-record", |command| {
        command.env("CLIMON2_DAEMON_FAULT", "pty-write-partial");
    });
    let size = geometry(91, 37);
    let mut attached = Attached::open(&session, size, &[], size);
    attached.confirm_ready();
    attached.typed(b"one byte at a time END");
    attached.ended(&exited(0));
    session.finish();
}

/// What comes after a turn looked for work and before its wait begins, the
/// one moment at which it interrupts no wait (#1872), still ends that wait.
/// Each daemon here sleeps without a limit: nothing but what the test did
/// at that moment can wake it, and one that missed it would sleep on.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod just_before_the_wait {
    use super::{
        super::{
            T0, await_clock, clipboard, clock_file, exited_unreaped, fixture_pid, message, monitor,
            move_clock,
        },
        Session, end_by_kill, resting, resting_with,
    };
    use climon2_core::protocol::{HANGUP_GRACE, PTY_DRAIN_CAP};
    use climon2_test_term::{give_up, ptrace::Tracer};
    use std::{
        io::{ErrorKind, Read},
        os::unix::{ffi::OsStrExt, net::UnixStream},
        path::PathBuf,
        time::Duration,
    };

    /// A resting session whose command, and a job it leaves behind, ignore
    /// SIGHUP: neither the command's end nor a hang-up's signal closes the
    /// terminal, so the daemon hears of either only by its own signals.
    const MODE: &str = "holds-terminal";

    /// Moves the daemon's clock to 2 ms and stops the daemon in the turn
    /// that reads it, once it opened the file that says the turn ended, the
    /// last thing before its wait; does `act` there, and lets the daemon go.
    fn just_before_a_wait(session: &Session, act: impl FnOnce()) {
        let tracer = Tracer::seize(session.pid);
        until_turn_ended(session, &tracer, || ());
        act();
        tracer.detach();
    }

    /// Moves the clock of the daemon `tracer` holds to 2 ms, and lets it run
    /// until it opened the file that says the turn that read it ended.
    /// `each` is done before every system call it makes on the way.
    fn until_turn_ended(session: &Session, tracer: &Tracer, mut each: impl FnMut()) {
        let ended = clock_file(session).with_extension("ack");
        let ended = ended.as_os_str().as_bytes();
        move_clock(session, 2);
        loop {
            let call = tracer.next_entry();
            each();
            if call.number == libc::SYS_openat as u64
                && tracer.memory(call.arguments[1], ended.len() as u64) == ended
            {
                break;
            }
        }
        tracer.finish_syscall();
    }

    fn millis(duration: Duration) -> u64 {
        duration.as_millis().try_into().unwrap()
    }

    /// SIGTERM hangs the command up: the daemon logs that the hang-up's
    /// grace has begun, on its standing clock, and ends once it passed.
    #[test]
    fn sigterm_just_before_an_idle_wait_ends_it() {
        let (mut session, timers) = resting(MODE);
        fixture_pid(&session);
        just_before_a_wait(&session, || {
            // To the session loop's thread: a plain kill gives a signal to
            // another thread while this one is stopped.
            let loops = session.pid as libc::pid_t;
            let sent = unsafe { libc::syscall(libc::SYS_tgkill, loops, loops, libc::SIGTERM) };
            assert_eq!(sent, 0);
        });
        crate::logged(
            session.directory.path(),
            "test hook: hang-up grace kept at 0 ms on a clock standing still",
        );
        timers.set(millis(HANGUP_GRACE));
        session.finish();
    }

    /// The command's end, with its terminal still open: the daemon reaps
    /// it, and the session ends once its drain and its wait for a first
    /// client are over.
    #[test]
    fn the_commands_end_just_before_an_idle_wait_ends_it() {
        let (mut session, timers) = resting(MODE);
        let command = fixture_pid(&session);
        just_before_a_wait(&session, || {
            assert_eq!(unsafe { libc::kill(command as i32, libc::SIGKILL) }, 0);
            exited_unreaped(command);
        });
        // A zombie keeps its folder here until its parent reaps it.
        let zombie = PathBuf::from(format!("/proc/{command}"));
        give_up::wait_for("the daemon to reap its command", || {
            (!zombie.exists()).then_some(())
        });
        timers.set(millis(PTY_DRAIN_CAP));
        move_clock(&session, 5_000);
        session.finish();
    }

    /// A client's connection and hello: the daemon answers.
    #[test]
    fn a_client_just_before_an_idle_wait_ends_it() {
        let (session, _timers) = resting(MODE);
        let mut client = None;
        just_before_a_wait(&session, || {
            let mut connected = UnixStream::connect(&session.socket).unwrap();
            crate::send_hello(&mut connected);
            client = Some(connected);
        });
        let mut client = client.unwrap();
        give_up::limit_reads(&client);
        crate::receive_hello(&mut client);
        drop(client);
        end_by_kill(session);
    }

    /// #1461: the rest of a clipboard copy follows when its reader took all
    /// that was queued of it: the daemon then has nothing to write and hears
    /// of nothing. The reader empties the connection before each of the
    /// daemon's system calls, so the turn that starts the pull writes the
    /// 1 MiB it queues whole.
    #[test]
    fn a_copy_whose_reader_took_all_that_was_queued_goes_on() {
        const SIZE: u64 = 1_200_000;
        let (session, _timers) = resting_with("script", |command| {
            command.args(["--clipboard-kib", "2048"]);
        });
        let (mut passive, _) = monitor(&session, &["clipboard-v1"]);
        clipboard::followed(&session, &format!("copy {SIZE}"));
        assert_eq!(message(&mut passive), clipboard::copied(1, SIZE));

        let tracer = Tracer::seize(session.pid);
        clipboard::pull(&mut passive, 2);
        let mut taken = Vec::new();
        passive.set_nonblocking(true).unwrap();
        until_turn_ended(&session, &tracer, || {
            let emptied = passive.read_to_end(&mut taken).unwrap_err();
            assert_eq!(emptied.kind(), ErrorKind::WouldBlock);
        });
        passive.set_nonblocking(false).unwrap();
        tracer.detach();
        let queued = 1024 * 1024..usize::try_from(SIZE).unwrap();
        assert!(queued.contains(&taken.len()), "{} bytes", taken.len());

        let mut stream = taken.as_slice().chain(&passive);
        let copy = clipboard::pulled_bytes(&mut stream, 2, clipboard::held(1, SIZE));
        let whole = copy == crate::patterned(SIZE.try_into().unwrap());
        assert!(whole, "the pulled bytes differ from the copy");
        drop(passive);
        end_by_kill(session);
    }

    /// The clock moved on: the daemon takes the turn that reads it.
    #[test]
    fn a_clock_step_just_before_an_idle_wait_ends_it() {
        let (session, _timers) = resting(MODE);
        just_before_a_wait(&session, || move_clock(&session, 3));
        await_clock(&clock_file(&session), &(T0 + 3).to_string(), 3);
        end_by_kill(session);
    }
}
