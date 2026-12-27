//! The signals of an installed stand-in: held from its first moment and
//! taken one at a time, so that none is lost and each is recorded.

use crate::Signal;
use nix::sys::signal::{self, SigHandler, SigSet};

impl Signal {
    const ALL: [Self; 3] = [Self::SigHup, Self::SigInt, Self::SigTerm];

    fn native(self) -> signal::Signal {
        match self {
            Self::SigHup => signal::SIGHUP,
            Self::SigInt => signal::SIGINT,
            Self::SigTerm => signal::SIGTERM,
            Self::CtrlBreak => unreachable!("only Windows has Ctrl+Break"),
        }
    }
}

/// Holds `signals` back from this thread and those it starts later. A
/// starter's choice to ignore them is undone, since a held signal that is
/// also ignored may never arrive.
pub fn hold(signals: &[Signal]) {
    for signal in signals {
        default(*signal);
    }
    set(signals).thread_block().expect("hold the signals");
}

/// Holds every signal a script can name.
pub fn hold_all() {
    hold(&Signal::ALL);
}

/// Calls `take` with each of the held `signals` as it comes, for ever.
pub fn each(signals: &[Signal], mut take: impl FnMut(Signal)) -> ! {
    let set = set(signals);
    loop {
        let came = set.wait().expect("wait for a signal");
        if let Some(signal) = signals.iter().find(|signal| signal.native() == came) {
            take(*signal);
        }
    }
}

/// [`each`] of every signal a script can name.
pub fn each_of_all(take: impl FnMut(Signal)) -> ! {
    each(&Signal::ALL, take)
}

/// Ends this process by `signal`, as if it had never been held.
pub fn die_of(signal: Signal) -> ! {
    set(&[signal]).thread_unblock().expect("let the signal in");
    signal::raise(signal.native()).expect("raise the signal");
    unreachable!("a default SIGHUP, SIGINT or SIGTERM ends the process");
}

fn default(signal: Signal) {
    // SAFETY: the default action runs no code of this process.
    unsafe { signal::signal(signal.native(), SigHandler::SigDfl) }.expect("reset a signal");
}

fn set(signals: &[Signal]) -> SigSet {
    signals.iter().map(|signal| signal.native()).collect()
}

/// Sends SIGINT to the process `id`. One that is gone needs none.
pub fn interrupt(id: u32) {
    let id = i32::try_from(id).expect("a process ID");
    let _ = signal::kill(nix::unistd::Pid::from_raw(id), signal::SIGINT);
}
