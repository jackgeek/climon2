//! A session whose daemon is stopped for a while: it takes nothing and
//! answers nothing, however fast the machine is.

use super::Package;
use climon2_test_term::give_up;
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::Value;
use std::{fs, process::Command};

/// The daemon of a session, stopped, which goes on when this is dropped.
pub struct Frozen(Pid);

impl Frozen {
    /// Stops the daemon of the session `id` on `package`'s machine, and
    /// returns once it is stopped.
    ///
    /// # Panics
    ///
    /// When the session has no daemon that can be stopped.
    pub fn daemon(package: &Package, id: &str) -> Self {
        let sessions = package.isolation.climon2_home().join("sessions");
        let metadata = fs::read(sessions.join(format!("{id}.pty"))).unwrap();
        let metadata: Value = serde_json::from_slice(&metadata).unwrap();
        let pid = metadata["daemon_pid"].as_i64().unwrap();
        let frozen = Self(Pid::from_raw(i32::try_from(pid).unwrap()));
        kill(frozen.0, Signal::SIGSTOP).unwrap();
        give_up::wait_for("the daemon to stop", || {
            let output = Command::new("/bin/ps")
                .args(["-o", "stat=", "-p", &pid.to_string()])
                .output()
                .unwrap();
            let state = String::from_utf8_lossy(&output.stdout);
            state.trim().starts_with('T').then_some(())
        });
        frozen
    }

    /// Kills the daemon where it stands, with what it had not answered.
    #[allow(dead_code)]
    pub fn ends(self) {
        kill(self.0, Signal::SIGKILL).unwrap();
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        let _ = kill(self.0, Signal::SIGCONT);
    }
}
