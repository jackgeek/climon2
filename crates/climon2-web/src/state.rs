//! What a running web monitor leaves in its home's `web` folder (spec
//! #1300, Serving; resolution #238, items 2, 3 and 5): the note on its
//! lock, which a second start names it by, and its state file, which the
//! `c2 web` commands read to find it. Both are private to climon2: no other
//! program should read them, and their form may change with any version.
use crate::json;
use climon2_platform::private;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

/// The lock's file in the home's `web` folder.
pub(crate) const LOCK: &str = "web.lock";
/// The state file beside it.
const STATE: &str = "state.json";
/// Where a new state file is written before it takes the state file's name.
const FRESH: &str = "state.json.new";

/// What a running web monitor says of itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Running {
    /// Its process ID.
    pub(crate) pid: u32,
    /// The port it serves on loopback.
    pub(crate) port: u16,
    /// When it started, in seconds since the Unix epoch.
    pub(crate) since: u64,
    /// Its command socket, in the private runtime directory (web-control
    /// protocol, The socket).
    pub(crate) socket: String,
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
            "socket": self.socket,
            "version": env!("CARGO_PKG_VERSION"),
        });
        format!("{state}\n")
    }
}

/// The most bytes of a state file that are read: far more than one holds.
const STATE_MOST: u64 = 64 * 1024;

/// Where a command finds the web monitor that a state file names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Found {
    /// The port it serves on loopback.
    pub(crate) port: u16,
    /// Its command socket.
    pub(crate) socket: PathBuf,
}

/// What the state file of the `web` folder `folder` says, and none when
/// there is no such file: no web monitor runs, or one was never started. A
/// file that is there and is not a state file is a failure. The file is
/// opened only when it is a plain file, never through a link.
pub(crate) fn found(folder: &Path) -> io::Result<Option<Found>> {
    let mut file = match private::open_plain_file(&folder.join(STATE)) {
        Ok(file) => file.take(STATE_MOST),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    let unreadable = || io::Error::new(io::ErrorKind::InvalidData, "the state file is damaged");
    read(&text).map(Some).ok_or_else(unreadable)
}

/// What the state file's `text` names.
fn read(text: &str) -> Option<Found> {
    let state: Value = serde_json::from_str(text).ok()?;
    let port = json::number(&state, "port").and_then(|port| u16::try_from(port).ok());
    let port = port.filter(|port| *port != 0)?;
    let [socket] = json::texts(&state, ["socket"])?;
    let socket = PathBuf::from(socket);
    socket.is_absolute().then_some(Found { port, socket })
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
pub(crate) fn cleared(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key_files;

    const SOCKET: &str = "/tmp/climon2-1000-0a1b2c3d/web.sock";

    fn running() -> Running {
        Running {
            pid: 41873,
            port: 7280,
            since: 1_797_498_720,
            socket: SOCKET.to_owned(),
        }
    }

    /// PS3: the note, and the refusal that repeats it, name the running
    /// web monitor's process and port.
    #[test]
    fn a_second_start_is_told_the_firsts_process_and_port() {
        assert_eq!(running().note(), "process 41873, port 7280");
        assert_eq!(
            already_running(&running().note()),
            "a web monitor is already running in this climon2 home (process 41873, port 7280)"
        );
        assert_eq!(
            already_running(""),
            "a web monitor is already running in this climon2 home"
        );
    }

    /// PS5: the state file is one line of JSON with the process, the port,
    /// the start time, the command socket and the version, readable by its
    /// owner alone, and it goes when the web monitor stops. A command finds
    /// the port and the socket in it, and nothing once it is gone.
    #[test]
    fn the_state_file_is_owner_only_and_goes_with_the_web_monitor() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        let state = StateFile::write(folder.path(), &running()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let expected = format!(
            "{{\"pid\":41873,\"port\":7280,\"since\":1797498720,\
             \"socket\":\"{SOCKET}\",\"version\":\"{}\"}}\n",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(text, expected);
        key_files::assert_owner_only_file(&path);
        assert!(!folder.path().join("state.json.new").exists());
        let named = Found {
            port: 7280,
            socket: PathBuf::from(SOCKET),
        };
        assert_eq!(found(folder.path()).unwrap(), Some(named));
        drop(state);
        assert!(!path.exists());
        assert_eq!(found(folder.path()).unwrap(), None);
    }

    /// A state file that is damaged, names no port or names a socket by a
    /// path that is not absolute is a failure, never "no web monitor". So
    /// is one that is no plain file.
    #[test]
    fn a_state_file_that_is_no_state_file_is_a_failure() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        for damaged in [
            "",
            "{",
            "[]",
            "{\"port\":7280}",
            "{\"socket\":\"/tmp/web.sock\"}",
            "{\"port\":0,\"socket\":\"/tmp/web.sock\"}",
            "{\"port\":65536,\"socket\":\"/tmp/web.sock\"}",
            "{\"port\":\"7280\",\"socket\":\"/tmp/web.sock\"}",
            "{\"port\":7280,\"socket\":\"web.sock\"}",
            "{\"port\":7280,\"socket\":7}",
        ] {
            fs::write(&path, damaged).unwrap();
            let failed = found(folder.path()).unwrap_err();
            assert_eq!(failed.kind(), io::ErrorKind::InvalidData, "{damaged}");
            assert_eq!(failed.to_string(), "the state file is damaged");
        }
        fs::write(&path, "{\"port\":1,\"socket\":\"/s\",\"later\":true}").unwrap();
        let named = found(folder.path()).unwrap().unwrap();
        assert_eq!((named.port, named.socket), (1, PathBuf::from("/s")));
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(found(folder.path()).is_err());
    }

    /// A state file that a killed web monitor left, or a half-written new
    /// one, is replaced, whatever its permissions were.
    #[test]
    fn a_state_file_left_behind_is_replaced() {
        let folder = tempfile::tempdir().unwrap();
        for left in ["state.json", "state.json.new"] {
            let path = folder.path().join(left);
            key_files::hand_made_file(&path, b"left behind");
        }
        let state = StateFile::write(folder.path(), &running()).unwrap();
        let path = folder.path().join("state.json");
        assert_eq!(fs::read_to_string(&path).unwrap(), running().text());
        key_files::assert_owner_only_file(&path);
        drop(state);
    }

    /// A state file that cannot be written is a failure, and so is a new
    /// one that cannot be cleared away.
    #[test]
    fn a_state_file_that_cannot_be_written_is_a_failure() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("no such folder");
        let failed = StateFile::write(&missing, &running()).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::NotFound);
        // A folder where the new file goes cannot be removed as a file.
        fs::create_dir(folder.path().join("state.json.new")).unwrap();
        assert!(StateFile::write(folder.path(), &running()).is_err());
        assert!(cleared(Ok(())).is_ok());
        assert!(cleared(Err(io::Error::from(io::ErrorKind::NotFound))).is_ok());
        let denied = cleared(Err(io::Error::from(io::ErrorKind::PermissionDenied)));
        assert_eq!(denied.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }
}
