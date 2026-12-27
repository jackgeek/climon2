//! Ctrl+Break of an installed stand-in: held from its first moment and taken
//! one at a time, as `signals.rs` does with the signals of Unix. It is the
//! one thing Windows can send a program to ask it to end that can be sent to
//! one program alone.

use crate::Signal;
use std::sync::{
    Mutex, OnceLock,
    mpsc::{Receiver, Sender, channel},
};
use windows_sys::{
    Win32::{
        Foundation::{FALSE, STATUS_CONTROL_C_EXIT, TRUE},
        System::Console::{CTRL_BREAK_EVENT, SetConsoleCtrlHandler},
    },
    core::BOOL,
};

/// Each Ctrl+Break that came and was not taken yet.
static CAME: OnceLock<(Sender<()>, Mutex<Receiver<()>>)> = OnceLock::new();

/// Holds Ctrl+Break back from ending this process.
pub fn hold_all() {
    CAME.get_or_init(|| {
        let (sender, receiver) = channel();
        (sender, Mutex::new(receiver))
    });
    // SAFETY: the handler is a function of this program, there for as long
    // as the process.
    let held = unsafe { SetConsoleCtrlHandler(Some(came), TRUE) };
    assert_ne!(held, FALSE, "hold Ctrl+Break");
}

/// Windows calls it on a thread of its own.
unsafe extern "system" fn came(event: u32) -> BOOL {
    match CAME.get() {
        Some((sender, _)) if event == CTRL_BREAK_EVENT => {
            let _ = sender.send(());
            TRUE
        }
        _ => FALSE,
    }
}

/// Calls `take` with each held Ctrl+Break as it comes, for ever.
pub fn each_of_all(mut take: impl FnMut(Signal)) -> ! {
    let (_, came) = CAME.get().expect("held signals");
    let came = came.lock().expect("one listener");
    loop {
        came.recv().expect("a sender that stays");
        take(Signal::CtrlBreak);
    }
}

/// Ends this process with the code of one that Ctrl+Break ended.
pub fn die_of(_: Signal) -> ! {
    std::process::exit(STATUS_CONTROL_C_EXIT)
}
