//! This platform's qualified requirements, measured in the monitor before
//! the cases (PERF-01; owner, 2026-11-16).

use super::{Bench, Fleet, SETUP, connected, monitor::exit};
use super::{candidate::User, host, sampler::Baseline};
use crate::harness::within::Within;
use crate::{evaluate::Requirement, matrix::Case, report::Qualification, sample};
use climon2_platform::library::Loader;
use std::{
    io,
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// The descriptors a daemon holds without a client, from sessions no client
/// ever sees, in `user`'s home of their own. They end with their fleet, also
/// when one of them does not start (#1220).
pub(super) fn unseen(measure: &Path, user: User) -> io::Result<Baseline> {
    let mut fleet = Fleet::of(user, Baseline::default());
    // Two: on Windows the first daemon in a home holds more handles than
    // those after it, and the qualified fleet's daemons all come after the
    // monitor; the mode's tie goes to the fewer (#388).
    for title in ["b001", "b002"] {
        let session = fleet.user.start(measure, title, 0, false, false)?;
        fleet.sessions.push(session);
    }
    let mode = Baseline::settled(&fleet.daemons(), SETUP)?.mode;
    Ok(Baseline::from_counts(&[(0, mode)], false))
}

impl Bench {
    /// Measures this platform's requirements in the monitor: descriptors
    /// and threads with no session, one and eleven, each once every session
    /// is connected and a second has passed.
    pub fn qualify(&self, case: &Case) -> io::Result<Qualification> {
        let baseline = unseen(&self.measure, User::new(&self.candidate, None)?)?;
        let mut fleet = Fleet::of(User::new(&self.candidate, None)?, baseline);
        let mut terminal = self.spawn(case, &fleet, &["monitor"])?;
        terminal.wait_for_text_within("No sessions to show.", SETUP)?;
        let mut counts = Vec::new();
        for target in [0, 1, 11] {
            while fleet.sessions.len() < target {
                let title = format!("s{:03}", fleet.sessions.len() + 1);
                let session = fleet.user.start(&self.measure, &title, 0, false, false)?;
                fleet.sessions.push(session);
            }
            let daemons = fleet.daemons();
            let (held, _) = connected(&fleet.baseline, &daemons, target as u32, Instant::now());
            let count = held.len();
            if count < target {
                return Err(io::Error::other(format!(
                    "{count} of {target} sessions connected"
                )));
            }
            thread::sleep(Duration::from_secs(1));
            let own = sample::sample(host::client(&terminal))
                .ok_or_else(|| io::Error::other("the monitor is gone"))?;
            counts.push((own.descriptors, own.threads));
        }
        let _ = exit(&mut terminal);
        let embedded = *Loader::new(self.candidate.home.clone())
            .load(&self.candidate.version)
            .map_err(io::Error::other)?
            .requirements();
        let [(fd0, th0), (fd1, th1), (fd11, th11)] = counts[..] else {
            unreachable!("three counts")
        };
        let per = |more: u32, fewer: u32| u64::from(more.saturating_sub(fewer)).div_ceil(10);
        let instance_descriptors = per(fd11, fd1);
        let threads = per(th11, th1);
        let load_descriptors =
            u64::from(fd1.saturating_sub(fd0)).saturating_sub(instance_descriptors);
        Ok(Qualification {
            requirements: vec![
                Requirement {
                    field: "workers",
                    measured: threads.saturating_sub(1),
                    embedded: embedded.workers.into(),
                },
                Requirement {
                    field: "instance_descriptors",
                    measured: instance_descriptors,
                    embedded: embedded.instance_descriptors.into(),
                },
                Requirement {
                    field: "load_descriptors",
                    measured: load_descriptors,
                    embedded: embedded.load_descriptors.into(),
                },
            ],
            evidence: vec![
                format!(
                    "Monitor at {}: descriptors {fd0}/{fd1}/{fd11} and threads {th0}/{th1}/{th11} \
                     with 0/1/11 connected sessions. Per session: the 10-session difference over \
                     10, rounded up; workers are threads per session less the owner thread; load \
                     descriptors are the first session's increase less one session's.",
                    case.geometry
                ),
                format!(
                    "Not measured from outside the monitor (owner question on #121): release_bytes \
                     {}, instance_bytes {}, owner_stack_bytes {}, worker_stack_bytes {} stay as \
                     embedded.",
                    embedded.release_bytes,
                    embedded.instance_bytes,
                    embedded.owner_stack_bytes,
                    embedded.worker_stack_bytes
                ),
            ],
        })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::PermissionsExt as _,
        process::{Command, Stdio},
    };

    const ID: &str = "12345678-1234-4234-8234-123456789a01";

    /// A run whose second session does not start leaves the first one
    /// running no longer (#1220). The stand-in `c2` starts `b001`, refuses
    /// `b002` and keeps each call it gets.
    #[test]
    fn a_session_that_does_not_start_leaves_none_behind() {
        let directory = tempfile::tempdir().unwrap();
        let mut daemon = Command::new("cat").stdin(Stdio::piped()).spawn().unwrap();
        let calls = directory.path().join("calls");
        let record = serde_json::json!({
            "format_version": 1, "session_id": ID, "socket_path": "/unused",
            "daemon_pid": daemon.id(), "daemon_start_time": 1,
            "command": "measure", "args": [], "cwd": "/", "depth": 1,
            "created_at": "2026-12-17T05:00:00.000Z", "climon2_version": "0.1.0",
        });
        let script = format!(
            "#!/bin/sh\n\
             echo \"$1 $2 $6\" >> '{}'\n\
             case \"$6\" in\n\
             b001) mkdir -p \"$CLIMON2_HOME/sessions\"\n\
             echo '{record}' > \"$CLIMON2_HOME/sessions/{ID}.pty\"\n\
             echo {ID} ;;\n\
             b002) echo 'daemon readiness timed out' >&2; exit 1 ;;\n\
             esac\n",
            calls.display()
        );
        let written = directory.path().join("script");
        fs::write(&written, script).unwrap();
        fs::set_permissions(&written, fs::Permissions::from_mode(0o755)).unwrap();
        climon2_test_term::copy_executable(&written, &directory.path().join("c2"));

        let user = User::of(directory.path(), None).unwrap();
        let error = unseen(Path::new("measure"), user).err();

        daemon.kill().unwrap();
        daemon.wait().unwrap();
        let error = error.expect("b002 did not start").to_string();
        assert!(error.contains("daemon readiness timed out"), "{error}");
        let calls = fs::read_to_string(&calls).unwrap();
        let calls: Vec<&str> = calls.lines().map(str::trim_end).collect();
        let kill = format!("kill {ID}");
        let expected = ["exec --detached b001", "exec --detached b002", &kill];
        assert_eq!(calls, expected);
    }
}
