//! A quiet session's daemon at rest (#1461): it takes a turn only when
//! something happens, a handle's input or output, a signal or its next
//! deadline, never a tick at a time, so a home of quiet sessions costs
//! almost nothing. Driven by the `test-hooks` controllable clock, which the
//! tests wake each time they move it, so the daemon's turns are counted
//! exactly, on a timers clock standing still, so nothing but the test ends
//! a daemon's sleep.
use super::{advance, end_by_kill, stand_status_clock, status, status::Watcher, turns};
use crate::Session;
use climon2_core::wire::StatusState;
use climon2_test_term::hook_clock::StillClock;

/// A kept session of `mode` on both clocks standing still, whose daemon
/// was woken once and so sleeps from then on until something happens; and
/// its timers clock.
fn resting(mode: &str) -> (Session, StillClock) {
    let (session, timers) = crate::timed_with(mode, |command, home| {
        stand_status_clock(command, home);
        crate::keep(command);
    });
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
