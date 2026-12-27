//! A session whose daemon is stopped for a while: it takes nothing and
//! answers nothing, however fast the machine is.

use super::Package;
use climon2_test_term::web::{freeze, kill, thaw};
use serde_json::Value;
use std::fs;

/// The daemon of a session, stopped, which goes on when this is dropped.
pub struct Frozen(u32);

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
        let pid = u32::try_from(metadata["daemon_pid"].as_u64().unwrap()).unwrap();
        freeze(pid);
        #[cfg(unix)]
        stopped(pid);
        Self(pid)
    }

    /// Kills the daemon where it stands, with what it had not answered.
    #[allow(dead_code)]
    pub fn ends(self) {
        kill(self.0);
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        thaw(self.0);
    }
}

/// Waits until the process `pid` is stopped, which a signal does a moment
/// after it is sent. On Windows each thread is once the call returns.
#[cfg(unix)]
fn stopped(pid: u32) {
    climon2_test_term::give_up::wait_for("the daemon to stop", || {
        let output = std::process::Command::new("/bin/ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        let state = String::from_utf8_lossy(&output.stdout);
        state.trim().starts_with('T').then_some(())
    });
}
