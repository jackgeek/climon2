//! A thread that forks as other test threads do (#1580, #1594).
//!
//! Linux refuses to execute a file any process holds open for writing
//! (ETXTBSY), and a child forked by another test thread holds every
//! descriptor it inherited until it execs. A [`Forker`] makes that a
//! certainty instead of a chance: a test that writes an executable in its
//! own process while one runs, and then runs that executable, fails at once
//! with "Text file busy" (exit 126) instead of hanging under load.

use nix::sys::{signal, wait};
use nix::unistd::{self, ForkResult, Pid};
use std::collections::VecDeque;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;

/// The one forking thread of this test process, while any [`Forker`] holds
/// it: tests that fork at the same time share it, so a test program never
/// holds more than [`Forking::LIVE`] children, which the process limit of
/// a macOS runner also counts.
static FORKING: Mutex<Weak<Forking>> = Mutex::new(Weak::new());

/// Keeps this process forking until it is stopped or dropped.
///
/// The forking thread keeps `LIVE` children (fewer off Linux: macOS caps the
/// processes one user may run at a few thousand, and the hazard it recreates,
/// ETXTBSY, is Linux's alone), killing the oldest before it forks another, and each child holds what it inherited until it is
/// killed. A step that waits for the end of what this process shares with
/// its children, such as its pipes or a terminal, waits until every child
/// that inherited it is killed: `LIVE` forks later, or when the forking
/// stops.
pub struct Forker {
    forking: Option<Arc<Forking>>,
}

impl Forker {
    /// Starts forking, or joins the forking another test started, and
    /// returns once a child is forked.
    pub fn start() -> Self {
        let mut shared = FORKING.lock().unwrap();
        let forking = shared.upgrade().unwrap_or_else(|| {
            let forking = Arc::new(Forking::start());
            *shared = Arc::downgrade(&forking);
            forking
        });
        Self {
            forking: Some(forking),
        }
    }

    /// Stops forking for this test. The last test to stop ends the forking
    /// and kills every child before this returns.
    pub fn stop(&mut self) {
        // The last forker ends the forking under the lock, so a forker
        // started meanwhile waits for every child of this one to be killed.
        let _shared = FORKING.lock().unwrap();
        self.forking.take();
    }
}

impl Drop for Forker {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The forking thread, which ends when the last [`Forker`] lets go of it.
struct Forking {
    forking: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<VecDeque<Pid>>>,
}

impl Forking {
    const LIVE: usize = if cfg!(target_os = "linux") { 1000 } else { 100 };

    /// Starts forking, and returns once the first child is forked.
    /// Unbounded, it forked tens of thousands of children a second and
    /// reaped none until the end.
    fn start() -> Self {
        let forking = Arc::new(AtomicBool::new(true));
        let (forked, first) = mpsc::channel();
        let thread = {
            let forking = Arc::clone(&forking);
            thread::spawn(move || {
                let mut children = VecDeque::new();
                while forking.load(Ordering::SeqCst) {
                    if children.len() == Self::LIVE {
                        end(children.pop_front().unwrap());
                    }
                    // The child only waits for signals, async-signal-safe,
                    // holding every descriptor it inherited meanwhile, as a
                    // child does until it execs.
                    match unsafe { unistd::fork() }.unwrap() {
                        ForkResult::Child => loop {
                            unistd::pause();
                        },
                        ForkResult::Parent { child } => children.push_back(child),
                    }
                    let _ = forked.send(());
                }
                children
            })
        };
        first.recv().unwrap();
        Self {
            forking,
            thread: Some(thread),
        }
    }
}

impl Drop for Forking {
    fn drop(&mut self) {
        self.forking.store(false, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap().into_iter().for_each(end);
        }
    }
}

/// Kills and reaps `child`.
fn end(child: Pid) {
    signal::kill(child, signal::Signal::SIGKILL).unwrap();
    wait::waitpid(child, None).unwrap();
}
