//! Which process is the web monitor of a climon2 home, for the one command
//! that may stop it: `c2 web revoke --all`, when that web monitor does
//! not confirm ([`crate::revoke_all`]).
//!
//! A process is stopped only when all of this holds, and otherwise
//! nothing is stopped:
//!
//! - The home's web monitor lock is held, and the note on it names a
//!   process ([`crate::state::holder`]). The note is text in a file, so
//!   it decides nothing by itself.
//! - The home's state file, which only its user can write, names a
//!   command socket in a folder that is this user's alone, and a
//!   connection to it is taken.
//! - The system says which process that is, and it is the one the note
//!   names. On macOS and Linux the system names the user and the process
//!   at the other end of the connection ([`climon2_platform::peer`]), and
//!   nothing that a file says of the process is used. Windows names
//!   nobody there. There the state file names the process, by its process
//!   ID and the moment it was created, and the system is asked whether
//!   the process with that ID was created then (ADR 0025, decision 3): a
//!   later process with the same ID was not. A system that could name the
//!   process and failed to is not such a system, and nobody is known.
//! - That process runs, and its start time is known, so that it is
//!   stopped as the process it is and never as a later one with its
//!   number ([`climon2_platform::process::stop`]).
//! - The connection is still open at that moment: the process that
//!   listened there has not ended since.
use crate::{
    clock::Clock,
    state::{self, Found},
};
use climon2_platform::{
    peer, process,
    runtime::SocketStream,
    waiting::{self, Interest, Watch},
};
use std::{
    io::{self, Read},
    path::Path,
    time::Duration,
};

/// How long one wait for a stopped process to be gone lasts before its
/// connection is looked at again.
const TICK: Duration = Duration::from_millis(20);
const READ_BYTES: usize = 64;

/// What stops the process with a process ID that started at a start
/// time: [`process::stop`], or a test's stand-in for it.
pub(crate) type Stop<'a> = &'a mut dyn FnMut(u32, u64) -> io::Result<bool>;

/// The web monitor of a home, known for certain.
#[derive(Debug)]
pub(crate) struct Known {
    pid: u32,
    /// When it started, as [`process::start_time`] reads it.
    started: u64,
    /// A connection to its command socket, on which nothing is sent: it
    /// is open for as long as that process runs.
    held: SocketStream,
}

/// The web monitor that runs in the `web` folder `folder`, whose lock
/// has the note `note`, when it is known for certain. None when any part
/// of that cannot be shown.
pub(crate) fn known(folder: &Path, note: &str) -> Option<Known> {
    identified(folder, note).filter(Known::runs)
}

/// The process that the note names and that listens on the home's command
/// socket.
fn identified(folder: &Path, note: &str) -> Option<Known> {
    let noted = state::noted_pid(note)?;
    let found = state::found(folder).ok().flatten()?;
    let (held, reported) = reached(&found)?;
    let (pid, started) = listening(reported, &found)?;
    (pid == noted).then_some(Known { pid, started, held })
}

/// A connection to the command socket that the state file `found` names,
/// whose other end is this user's, and the process that the system reports
/// there, when it reports any. Nothing is sent on it, and a read of it does
/// not wait.
fn reached(found: &Found) -> Option<(SocketStream, Option<u32>)> {
    let held = found.connect().ok()?;
    peer::authenticate(&held).ok()?;
    held.set_nonblocking(true).ok()?;
    let reported = peer::process(&held).ok()?;
    Some((held, reported))
}

/// The process that listens on the command socket that the state file
/// `found` names, and when it started: the one the system `reported`
/// there, or, where the system reports nobody, the one the file names, as
/// long as the system says that it runs and started when the file says.
fn listening(reported: Option<u32>, found: &Found) -> Option<(u32, u64)> {
    let pid = reported.unwrap_or(found.pid);
    let started = process::start_time(pid).ok().flatten()?;
    let certain = reported.is_some() || started == found.started;
    certain.then_some((pid, started))
}

/// Whether what a read without waiting gave, `read`, says that the other
/// end is still there: it sent something, or has nothing to send yet. An
/// end, and any failure but a read that would wait or was interrupted,
/// say that it is gone.
fn open(read: &io::Result<usize>) -> bool {
    match read {
        Ok(read) => *read > 0,
        Err(error) => {
            [io::ErrorKind::WouldBlock, io::ErrorKind::Interrupted].contains(&error.kind())
        }
    }
}

impl Known {
    /// Its process ID.
    pub(crate) fn pid(&self) -> u32 {
        self.pid
    }

    /// Whether the process still listens at the other end of the
    /// connection.
    fn runs(&self) -> bool {
        let mut buffer = [u8::default(); READ_BYTES];
        open(&(&self.held).read(&mut buffer))
    }

    /// Stops it with `stop`, and returns once its end of the connection
    /// is gone: the process has ended then, and every connection it held
    /// with it. True when it was stopped, false when it had ended by
    /// itself. Each wait that ends is one more turn of `clock`.
    pub(crate) fn stop(self, stop: Stop<'_>, clock: &mut dyn Clock) -> io::Result<bool> {
        let stopped = stop(self.pid, self.started)?;
        while self.runs() {
            // A wait that failed finds nothing, and the connection is
            // looked at again.
            let _ = waiting::wait(&mut [Watch::new(&self.held, Interest::Read)], TICK);
            clock.turn_ended()?;
        }
        Ok(stopped)
    }
}

#[cfg(test)]
mod tests {
    // WCMD-05 of the web monitor acceptance documents, at Contract: which
    // process `c2 web revoke --all` may stop. Each expectation is written
    // from resolution #1142, items 14 and 15, and from the web-control
    // protocol's page of the socket.
    use super::*;
    use crate::{
        clock::Now,
        key_files,
        revoke::tests::{Folder, THEN},
        state::{Running, StateFile},
    };
    use climon2_platform::runtime::{self, SocketListener};
    use std::{
        sync::mpsc::{self, Sender},
        thread,
    };

    /// The state file of a stand-in that listens in `folder`, and its
    /// listener, which accepts nothing.
    fn stand_in(folder: &Folder) -> (StateFile, SocketListener) {
        let socket = folder.path().join("web.sock");
        let listener = runtime::bind(&socket).unwrap();
        let running = Running {
            pid: std::process::id(),
            port: 7280,
            since: THEN.as_secs(),
            started: 5,
            socket: socket.to_str().unwrap().to_owned(),
        };
        let state = StateFile::write(folder.path(), &running, &[]).unwrap();
        (state, listener)
    }

    fn note(pid: u32) -> String {
        format!("process {pid}, port 7280")
    }

    /// A process is known only as the one the note names and the system
    /// finds at the command socket: this test's own, which listens
    /// there, with its own start time. A note that names another
    /// process, or none, knows nobody.
    #[test]
    fn wcmd_05_a_process_is_known_when_the_note_and_the_system_name_it() {
        let folder = Folder::new();
        let (_state, _listener) = stand_in(&folder);
        let own = std::process::id();
        let web = known(folder.path(), &note(own)).expect("it is known");
        assert_eq!(web.pid(), own);
        assert_eq!(Some(web.started), process::start_time(own).unwrap());
        assert!(web.runs());

        for other in [note(own + 1), note(1), String::new(), own.to_string()] {
            assert!(known(folder.path(), &other).is_none(), "{other:?}");
        }
    }

    /// Where the system names a process at the other end of the command
    /// socket, that one is meant, whatever the state file says of it.
    /// Where it names nobody, as on Windows, the state file names the
    /// process, and only the one that has its process ID and started when
    /// it says: a later process with the same ID, and one that has ended,
    /// are not known.
    #[test]
    fn wcmd_05_a_process_the_system_does_not_name_is_known_by_its_id_and_start() {
        let folder = Folder::new();
        let (_state, _listener) = stand_in(&folder);
        let own = std::process::id();
        let started = process::start_time(own).unwrap().unwrap();
        let says = |pid, started| Found {
            pid,
            started,
            ..state::found(folder.path()).unwrap().unwrap()
        };
        let known = Some((own, started));
        assert_eq!(listening(None, &says(own, started)), known);
        for other in [started - 1, started + 1, 0] {
            assert_eq!(listening(None, &says(own, other)), None, "{other}");
            assert_eq!(listening(Some(own), &says(own, other)), known, "{other}");
        }
        assert_eq!(listening(Some(own), &says(1, 5)), known);
        // No process has this ID: it is above the highest that any system
        // gives.
        let nobody = u32::MAX / 2;
        assert_eq!(listening(None, &says(nobody, started)), None);
        assert_eq!(listening(Some(nobody), &says(own, started)), None);
    }

    /// Without a state file, with one that is damaged and with a socket
    /// that nobody listens on, nobody is known. A process whose end of
    /// the connection is gone is known no longer.
    #[test]
    fn wcmd_05_a_process_that_cannot_be_reached_is_not_known() {
        let own = note(std::process::id());
        let folder = Folder::new();
        assert!(known(folder.path(), &own).is_none(), "no state file");
        let (state, listener) = stand_in(&folder);
        let web = identified(folder.path(), &own).expect("it listens");
        drop(listener);
        assert!(!web.runs(), "its end is gone");
        assert!(known(folder.path(), &own).is_none(), "nobody listens");
        drop(state);
        crate::key_files::owner_only_file_anew(folder.path().join("state.json"), "{");
        assert!(known(folder.path(), &own).is_none(), "a damaged state file");
    }

    /// WCMD-07: whoever listens on a socket in a folder that others than
    /// the user can reach is not known, so nobody is stopped for it.
    #[test]
    fn wcmd_07_nobody_is_known_by_a_socket_in_a_folder_others_can_reach() {
        let (folder, chosen) = (Folder::new(), key_files::private_tempdir());
        let socket = chosen.path().join("web.sock");
        let _listener = runtime::bind(&socket).unwrap();
        let running = Running {
            pid: std::process::id(),
            port: 7280,
            since: THEN.as_secs(),
            started: 5,
            socket: socket.to_str().unwrap().to_owned(),
        };
        let _state = StateFile::write(folder.path(), &running, &[]).unwrap();
        let found = state::found(folder.path()).unwrap().unwrap();
        assert!(reached(&found).is_some(), "it is private");
        key_files::expose_folder(chosen.path());
        assert!(reached(&found).is_none(), "it is not");
        let own = note(std::process::id());
        assert!(known(folder.path(), &own).is_none());
    }

    /// The other end is there while it sends or has nothing to send, and
    /// gone at its end and at any other failure.
    #[test]
    fn an_end_or_a_failure_says_that_the_other_end_is_gone() {
        assert!(open(&Ok(1)));
        assert!(open(&Ok(64)));
        assert!(!open(&Ok(0)));
        assert!(open(&Err(io::Error::from(io::ErrorKind::WouldBlock))));
        assert!(open(&Err(io::Error::from(io::ErrorKind::Interrupted))));
        assert!(!open(&Err(io::Error::from(io::ErrorKind::ConnectionReset))));
        assert!(!open(&Err(io::Error::from(io::ErrorKind::BrokenPipe))));
    }

    /// A clock that says when a turn has ended.
    struct Turns {
        ended: Sender<()>,
        count: u32,
    }

    impl Clock for Turns {
        fn now(&mut self) -> Now {
            panic!("the time is not read");
        }

        fn turn_ended(&mut self) -> io::Result<()> {
            self.count += 1;
            // The listener may be gone already.
            let _ = self.ended.send(());
            Ok(())
        }
    }

    /// A process is stopped by its process ID and its start time, once,
    /// and the command waits until its end of the connection is gone:
    /// here the stand-in ends only once the command has waited a turn.
    #[test]
    fn wcmd_05_a_stop_returns_once_the_process_is_gone() {
        let folder = Folder::new();
        let (_state, listener) = stand_in(&folder);
        let own = std::process::id();
        let web = known(folder.path(), &note(own)).unwrap();
        let started = web.started;
        let (ended, waited) = mpsc::channel();
        let ends = thread::spawn(move || {
            waited.recv().unwrap();
            drop(listener);
        });
        let mut clock = Turns { ended, count: 0 };
        let mut stops = Vec::new();
        let mut stop = |pid: u32, started: u64| {
            stops.push((pid, started));
            Ok(true)
        };
        assert!(web.stop(&mut stop, &mut clock).unwrap());
        assert_eq!(stops, [(own, started)]);
        assert!(clock.count >= 1, "it waited for the process to be gone");
        ends.join().unwrap();
    }

    /// A process that had ended by itself is not said to be stopped, and
    /// a stop that fails is a failure at once, with nothing waited for.
    #[test]
    fn a_stop_says_whether_it_stopped_and_fails_at_once() {
        let folder = Folder::new();
        let (_state, listener) = stand_in(&folder);
        let own = note(std::process::id());
        let (ended, _waited) = mpsc::channel();
        let mut clock = Turns { ended, count: 0 };
        let web = known(folder.path(), &own).unwrap();
        let mut fails = |_: u32, _: u64| Err(io::Error::other("no leave"));
        let failed = web.stop(&mut fails, &mut clock).unwrap_err();
        assert_eq!(failed.to_string(), "no leave");
        assert_eq!(clock.count, 0);

        let web = known(folder.path(), &own).unwrap();
        let listener = std::cell::RefCell::new(Some(listener));
        let mut gone = |_: u32, _: u64| {
            drop(listener.borrow_mut().take());
            Ok(false)
        };
        assert!(!web.stop(&mut gone, &mut clock).unwrap());
        assert_eq!(clock.count, 0, "it was gone already");
    }
}
