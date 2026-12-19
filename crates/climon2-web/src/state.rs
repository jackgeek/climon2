//! What a running web monitor leaves in its home's `web` folder (spec
//! #1300, Serving; resolution #238, items 2, 3 and 5): the note on its
//! lock, which a second start names it by, and its state file, which
//! `c2 web status` will read. Both are private to climon2: no other program
//! should read them, and their form may change with any version.
use climon2_platform::private;
use serde_json::json;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The lock's file in the home's `web` folder.
pub(crate) const LOCK: &str = "web.lock";
/// The state file beside it.
const STATE: &str = "state.json";
/// Where a new state file is written before it takes the state file's name.
const FRESH: &str = "state.json.new";

/// What a running web monitor says of itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Running {
    /// Its process ID.
    pub(crate) pid: u32,
    /// The port it serves on loopback.
    pub(crate) port: u16,
    /// When it started, in seconds since the Unix epoch.
    pub(crate) since: u64,
}

impl Running {
    /// What it notes on its lock, for a second start to name it.
    pub(crate) fn note(&self) -> String {
        format!("process {}, port {}", self.pid, self.port)
    }

    /// The state file's content: one line of JSON.
    fn text(&self) -> String {
        let state = json!({
            "pid": self.pid,
            "port": self.port,
            "since": self.since,
            "version": env!("CARGO_PKG_VERSION"),
        });
        format!("{state}\n")
    }
}

/// The refusal of a second start; `holder` is the running web monitor's
/// note, empty when it has not written one yet.
pub(crate) fn already_running(holder: &str) -> String {
    let web = "a web monitor is already running in this climon2 home";
    if holder.is_empty() {
        return web.to_owned();
    }
    format!("{web} ({holder})")
}

/// The state file of a running web monitor: it is there for as long as
/// this value lives, and removed with it. A web monitor that is killed
/// leaves it behind; only a held lock says that one runs.
#[derive(Debug)]
pub(crate) struct StateFile(PathBuf);

impl StateFile {
    /// Writes `running` as the state file of the `web` folder `folder`,
    /// owner-only, in place of any a killed web monitor left. The caller
    /// holds the folder's lock, so nothing else writes there.
    pub(crate) fn write(folder: &Path, running: &Running) -> io::Result<Self> {
        let fresh = folder.join(FRESH);
        cleared(fs::remove_file(&fresh))?;
        let mut file = private::create_private_file(&fresh)?;
        file.write_all(running.text().as_bytes())?;
        let state = folder.join(STATE);
        fs::rename(&fresh, &state)?;
        Ok(Self(state))
    }
}

impl Drop for StateFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A removal that found nothing to remove is done all the same.
fn cleared(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const RUNNING: Running = Running {
        pid: 41873,
        port: 7280,
        since: 1_797_498_720,
    };

    /// PS3: the note, and the refusal that repeats it, name the running
    /// web monitor's process and port.
    #[test]
    fn a_second_start_is_told_the_firsts_process_and_port() {
        assert_eq!(RUNNING.note(), "process 41873, port 7280");
        assert_eq!(
            already_running(&RUNNING.note()),
            "a web monitor is already running in this climon2 home (process 41873, port 7280)"
        );
        assert_eq!(
            already_running(""),
            "a web monitor is already running in this climon2 home"
        );
    }

    /// PS5: the state file is one line of JSON with the process, the port,
    /// the start time and the version, readable by its owner alone, and it
    /// goes when the web monitor stops.
    #[test]
    fn the_state_file_is_owner_only_and_goes_with_the_web_monitor() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        let state = StateFile::write(folder.path(), &RUNNING).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let expected = format!(
            "{{\"pid\":41873,\"port\":7280,\"since\":1797498720,\"version\":\"{}\"}}\n",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(text, expected);
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o600);
        assert!(!folder.path().join("state.json.new").exists());
        drop(state);
        assert!(!path.exists());
    }

    /// A state file that a killed web monitor left, or a half-written new
    /// one, is replaced, whatever its permissions were.
    #[test]
    fn a_state_file_left_behind_is_replaced() {
        let folder = tempfile::tempdir().unwrap();
        for left in ["state.json", "state.json.new"] {
            let path = folder.path().join(left);
            fs::write(&path, "left behind").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        }
        let state = StateFile::write(folder.path(), &RUNNING).unwrap();
        let path = folder.path().join("state.json");
        assert_eq!(fs::read_to_string(&path).unwrap(), RUNNING.text());
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o600);
        drop(state);
    }

    /// A state file that cannot be written is a failure, and so is a new
    /// one that cannot be cleared away.
    #[test]
    fn a_state_file_that_cannot_be_written_is_a_failure() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("no such folder");
        let failed = StateFile::write(&missing, &RUNNING).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::NotFound);
        // A folder where the new file goes cannot be removed as a file.
        fs::create_dir(folder.path().join("state.json.new")).unwrap();
        assert!(StateFile::write(folder.path(), &RUNNING).is_err());
        assert!(cleared(Ok(())).is_ok());
        assert!(cleared(Err(io::Error::from(io::ErrorKind::NotFound))).is_ok());
        let denied = cleared(Err(io::Error::from(io::ErrorKind::PermissionDenied)));
        assert_eq!(denied.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }
}
