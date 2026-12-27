//! What a running web monitor leaves in its home's `web` folder (spec
//! #1300, Serving; resolution #238, items 2, 3 and 5): the note on its
//! lock, which a second start names it by, and its state file, which the
//! `c2 web` commands read to find it. Both are private to climon2: no other
//! program should read them, and their form may change with any version.
//!
//! The state file names every public address the web monitor serves for
//! this run, those a transport reported among them, so that `c2 web pair`
//! can offer them. It goes when the web monitor stops, and nothing reads
//! it as a setting.
use crate::{json, lock};
use climon2_core::config::web::Origin;
use climon2_platform::{home_lock, patience::Patience, private, process, runtime::SocketStream};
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

/// What begins a lock's note, before the process ID.
const NOTED: &str = "process ";

/// What a running web monitor says of itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Running {
    /// Its process ID.
    pub(crate) pid: u32,
    /// The port it serves on loopback.
    pub(crate) port: u16,
    /// When it started serving, in seconds since the Unix epoch, as the
    /// wall clock had it.
    pub(crate) since: u64,
    /// When its process started, as [`process::start_time`] reads it: with
    /// the process ID it names one process and no later one (ADR 0025,
    /// decision 3).
    pub(crate) started: u64,
    /// Its command socket, in the private runtime directory (web-control
    /// protocol, The socket).
    pub(crate) socket: String,
}

impl Running {
    /// What it notes on its lock, for a second start to name it.
    pub(crate) fn note(&self) -> String {
        format!("{NOTED}{}, port {}", self.pid, self.port)
    }

    /// The state file's content: one line of JSON. `addresses` are the
    /// public addresses served.
    fn text(&self, addresses: &[Origin]) -> String {
        let addresses: Vec<String> = addresses.iter().map(Origin::to_string).collect();
        let state = json!({
            "addresses": addresses,
            "pid": self.pid,
            "port": self.port,
            "since": self.since,
            "socket": self.socket,
            "started": self.started,
            "version": env!("CARGO_PKG_VERSION"),
        });
        format!("{state}\n")
    }
}

/// When this process started, for the state file. A web monitor that cannot
/// tell does not start: no command could tell it from a later process with
/// its process ID.
pub(crate) fn own_start() -> io::Result<u64> {
    let started = process::start_time(std::process::id())?;
    started.ok_or_else(|| io::Error::other("cannot tell when this process started"))
}

/// The most bytes of a state file that are read: far more than one holds.
const STATE_MOST: u64 = 64 * 1024;

/// Where a command finds the web monitor that a state file names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Found {
    /// The process ID it says it has. Alone it proves nothing: a killed web
    /// monitor leaves its state file, and another process may get its ID.
    pub(crate) pid: u32,
    /// When it says it started serving, in seconds since the Unix epoch.
    pub(crate) since: u64,
    /// When it says its process started, as [`process::start_time`] reads
    /// it.
    pub(crate) started: u64,
    /// The port it serves on loopback.
    pub(crate) port: u16,
    /// Its command socket.
    pub(crate) socket: PathBuf,
    /// The public addresses it serves, in the order it lists them.
    pub(crate) addresses: Vec<Origin>,
}

impl Found {
    /// A connection to its command socket, whose other end is not yet
    /// known to be this user's. The folder that holds the socket has to be
    /// this user's alone, as the web monitor found it when it started: one
    /// that is not is refused by its name, left as it is, and nothing is
    /// connected to. On Windows, which reports nobody at the other end,
    /// that folder is all there is to go by (ADR 0025, decision 4).
    pub(crate) fn connect(&self) -> io::Result<SocketStream> {
        let folder = self.socket.parent();
        folder.map_or(Ok(()), private::require_private_directory)?;
        SocketStream::connect(&self.socket)
    }
}

/// What the state file of the `web` folder `folder` says, and none when
/// there is no such file: no web monitor runs, or one was never started. A
/// file that is there and is not a state file is a failure. The file is
/// opened only when it is a plain file, never through a link, and it and
/// its folder are its user's alone: whoever could change it could send a
/// command elsewhere.
pub(crate) fn found(folder: &Path) -> io::Result<Option<Found>> {
    let mut file = match private::open_private_file(&folder.join(STATE)) {
        Ok(file) => file.take(STATE_MOST),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    let unreadable = || io::Error::new(io::ErrorKind::InvalidData, "the state file is damaged");
    read(&text).map(Some).ok_or_else(unreadable)
}

/// What a command says when the state file of the `web` folder `folder`
/// cannot be read, for `error`.
pub(crate) fn unreadable(folder: &Path, error: &io::Error) -> String {
    let file = folder.join(STATE);
    format!(
        "cannot tell whether a web monitor runs: {}: {error}",
        file.display()
    )
}

/// What a command says when the command socket that the state file names
/// cannot be connected to, for `error`, though a web monitor may run.
pub(crate) fn unreached(error: &io::Error) -> String {
    format!("cannot reach the web monitor: {error}")
}

/// What the state file's `text` names.
fn read(text: &str) -> Option<Found> {
    named(&serde_json::from_str(text).ok()?)
}

/// What the state file `state` names.
fn named(state: &Value) -> Option<Found> {
    let (pid, since, started) = named_process(state)?;
    Some(Found {
        pid,
        since,
        started,
        port: port(state)?,
        socket: socket(state)?,
        addresses: addresses(state)?,
    })
}

/// The path of the command socket that the state file `state` names. None
/// when it is no absolute one.
fn socket(state: &Value) -> Option<PathBuf> {
    let [socket] = json::texts(state, ["socket"])?;
    let socket = PathBuf::from(socket);
    socket.is_absolute().then_some(socket)
}

/// The process ID that the state file `state` names, since when that process
/// serves, and when it started.
fn named_process(state: &Value) -> Option<(u32, u64, u64)> {
    let pid = u32::try_from(json::number(state, "pid")?).ok()?;
    let since = json::number(state, "since")?;
    Some((pid, since, json::number(state, "started")?))
}

/// The port that the state file `state` names. None when it is no port.
fn port(state: &Value) -> Option<u16> {
    let port = u16::try_from(json::number(state, "port")?).ok()?;
    (port != 0).then_some(port)
}

/// The public addresses that the state file `state` lists. None when it
/// lists none, or when one of them is no public address.
fn addresses(state: &Value) -> Option<Vec<Origin>> {
    let listed = state.get("addresses")?.as_array()?.iter();
    listed
        .map(|address| Origin::parse(address.as_str()?))
        .collect()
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
    /// Writes `running`, which serves the public addresses `addresses`,
    /// as the state file of the `web` folder `folder`, owner-only, in
    /// place of any a killed web monitor left. The caller holds the
    /// folder's lock, so nothing else writes there. A program that holds
    /// one of the two names is waited for ([`Patience`]).
    pub(crate) fn write(
        folder: &Path,
        running: &Running,
        addresses: &[Origin],
    ) -> io::Result<Self> {
        let fresh = folder.join(FRESH);
        let state = folder.join(STATE);
        Patience::default().attempt(&state, || {
            gone(fs::remove_file(&fresh))?;
            let mut file = private::create_private_file(&fresh)?;
            file.write_all(running.text(addresses).as_bytes())?;
            fs::rename(&fresh, &state)
        })?;
        Ok(Self(state))
    }
}

impl Drop for StateFile {
    fn drop(&mut self) {
        let _ = removed(&self.0, &mut Patience::default());
    }
}

/// Whether a removal removed something: not when there was nothing to
/// remove, which is no failure.
pub(crate) fn gone(removed: io::Result<()>) -> io::Result<bool> {
    match removed {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Removes `file`, waiting with `patience` for another program that holds
/// it. True when it was there.
pub(crate) fn removed(file: &Path, patience: &mut Patience) -> io::Result<bool> {
    gone(patience.attempt(file, || fs::remove_file(file)))
}

/// Removes `file`, whatever becomes of the lock `lock` under which others
/// change it: a change that somebody has begun must not keep it. True
/// when it was there. The lock is tried until it is had or `waits` says
/// that it is over ([`crate::lock::had`]). The file is removed then too,
/// and it is a failure that names the lock: whoever holds it may still
/// write what it read before. Another program that holds the file itself is
/// waited for with `patience`, and the lock is let go of meanwhile.
pub(crate) fn remove(
    file: &Path,
    lock: &Path,
    waits: &mut dyn FnMut() -> bool,
    patience: &mut Patience,
) -> io::Result<bool> {
    let mut locked = Ok(());
    let removed = lock::patiently(file, lock, waits, patience, |alone| {
        let removed = fs::remove_file(file);
        locked = alone.map(drop);
        removed
    });
    let gone = gone(removed)?;
    locked.map(|()| gone)
}

/// The most bytes of a lock's note that are read: far more than one holds.
const NOTE_MOST: u64 = 4096;

/// The note of the web monitor that runs in the `web` folder `folder`:
/// the one that holds its lock. None when nobody holds the lock, or the
/// home has none: no web monitor runs then, whatever a state file says.
/// The lock is only tried shared, and never taken from a web monitor. A
/// lock that cannot be looked at is a failure, never read as nobody.
pub(crate) fn holder(folder: &Path) -> io::Result<Option<String>> {
    let lock = folder.join(LOCK);
    if !lock.exists() {
        return Ok(None);
    }
    match home_lock::shared(&lock)? {
        None => noted(&lock).map(Some),
        Some(_free) => Ok(None),
    }
}

/// The note in the lock file `lock`, which is opened only when it is a
/// plain file that is its user's alone, in a folder that is.
fn noted(lock: &Path) -> io::Result<String> {
    let mut note = String::new();
    let file = private::open_private_file(lock)?;
    file.take(NOTE_MOST).read_to_string(&mut note)?;
    Ok(note)
}

/// The process ID that `note` names, as [`Running::note`] writes it. None
/// for anything else. A note alone names no process for certain: it is
/// text in a file.
pub(crate) fn noted_pid(note: &str) -> Option<u32> {
    let (pid, _port) = note.strip_prefix(NOTED)?.split_once(", port ")?;
    pid.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key_files;

    /// An absolute path on every platform: to Windows it names a share.
    const SOCKET: &str = "//climon2/run/web.sock";

    fn running() -> Running {
        Running {
            pid: 41873,
            port: 7280,
            since: 1_797_498_720,
            started: 1_797_498_719_250_000,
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

    fn served() -> Vec<Origin> {
        let listed = ["https://web.example.com", "https://tunnel.example.net:8443"];
        listed
            .map(|address| Origin::parse(address).unwrap())
            .to_vec()
    }

    /// PS5: the state file is one line of JSON with the public addresses
    /// served, the process, the port, the start time, the command socket
    /// and the version, readable by its owner alone, and it goes when the
    /// web monitor stops. A command finds the port, the socket and the
    /// addresses in it, in their order, and nothing once it is gone.
    #[test]
    fn the_state_file_is_owner_only_and_goes_with_the_web_monitor() {
        let folder = crate::key_files::private_tempdir();
        let path = folder.path().join("state.json");
        let state = StateFile::write(folder.path(), &running(), &served()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let expected = format!(
            "{{\"addresses\":[\"https://web.example.com\",\
             \"https://tunnel.example.net:8443\"],\"pid\":41873,\"port\":7280,\"since\":1797498720,\
             \"socket\":\"{SOCKET}\",\"started\":1797498719250000,\"version\":\"{}\"}}\n",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(text, expected);
        key_files::assert_owner_only_file(&path);
        assert!(!folder.path().join("state.json.new").exists());
        let named = Found {
            pid: 41873,
            since: 1_797_498_720,
            started: 1_797_498_719_250_000,
            port: 7280,
            socket: PathBuf::from(SOCKET),
            addresses: served(),
        };
        assert_eq!(found(folder.path()).unwrap(), Some(named));
        drop(state);
        assert!(!path.exists());
        assert_eq!(found(folder.path()).unwrap(), None);

        // A web monitor with no public address lists none.
        let state = StateFile::write(folder.path(), &running(), &[]).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.starts_with("{\"addresses\":[],\"pid\":41873,"),
            "{text}"
        );
        let named = found(folder.path()).unwrap().unwrap();
        assert_eq!(named.addresses, []);
        drop(state);
    }

    /// A state file that is damaged, names no process,
    /// no start of it, no time it serves since or no port, names a socket by a
    /// path that is not absolute, or lists no addresses or one that is no
    /// public address is a failure, never "no web monitor". So is one that
    /// is no plain file.
    #[test]
    fn a_state_file_that_is_no_state_file_is_a_failure() {
        let folder = crate::key_files::private_tempdir();
        let path = folder.path().join("state.json");
        for damaged in [
            "",
            "{",
            "[]",
            "{\"since\":5,\"started\":4,\"port\":1,\"socket\":\"//climon2/run/s\",\"addresses\":[]}",
            "{\"pid\":1,\"started\":4,\"port\":1,\"socket\":\"//climon2/run/s\",\"addresses\":[]}",
            "{\"pid\":1,\"since\":5,\"port\":1,\"socket\":\"//climon2/run/s\",\"addresses\":[]}",
            "{\"pid\":1,\"since\":5,\"started\":-4,\"port\":1,\"socket\":\"//climon2/run/s\",\"addresses\":[]}",
            "{\"pid\":4294967296,\"since\":5,\"started\":4,\"port\":1,\"socket\":\"//climon2/run/s\",\"addresses\":[]}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":7280}",
            "{\"pid\":1,\"since\":5,\"socket\":\"//climon2/run/web.sock\"}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":0,\"socket\":\"//climon2/run/web.sock\",\"addresses\":[]}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":65536,\"socket\":\"//climon2/run/web.sock\",\"addresses\":[]}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":\"7280\",\"socket\":\"//climon2/run/web.sock\",\"addresses\":[]}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":7280,\"socket\":\"web.sock\",\"addresses\":[]}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":7280,\"socket\":7,\"addresses\":[]}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":7280,\"socket\":\"//climon2/run/web.sock\"}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":7280,\"socket\":\"//climon2/run/web.sock\",\"addresses\":\"https://a.example\"}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":7280,\"socket\":\"//climon2/run/web.sock\",\"addresses\":[7]}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":7280,\"socket\":\"//climon2/run/web.sock\",\"addresses\":[\"http://a.example\"]}",
            "{\"pid\":1,\"since\":5,\"started\":4,\"port\":7280,\"socket\":\"//climon2/run/web.sock\",\
             \"addresses\":[\"https://a.example\",\"http://localhost:7280\"]}",
        ] {
            crate::key_files::owner_only_file_anew(&path, damaged);
            let failed = found(folder.path()).unwrap_err();
            assert_eq!(failed.kind(), io::ErrorKind::InvalidData, "{damaged}");
            assert_eq!(failed.to_string(), "the state file is damaged");
        }
        let later = "{\"pid\":1,\"since\":5,\"started\":4,\"port\":1,\"socket\":\"//climon2/run/s\",\"addresses\":[],\"later\":true}";
        crate::key_files::owner_only_file_anew(&path, later);
        let named = found(folder.path()).unwrap().unwrap();
        assert_eq!(
            (named.port, named.socket),
            (1, PathBuf::from("//climon2/run/s"))
        );
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(found(folder.path()).is_err());
    }

    /// A state file that a killed web monitor left, or a half-written new
    /// one, is replaced, whatever its permissions were.
    #[test]
    fn a_state_file_left_behind_is_replaced() {
        let folder = crate::key_files::private_tempdir();
        for left in ["state.json", "state.json.new"] {
            let path = folder.path().join(left);
            key_files::hand_made_file(&path, b"left behind");
        }
        let state = StateFile::write(folder.path(), &running(), &[]).unwrap();
        let path = folder.path().join("state.json");
        assert_eq!(fs::read_to_string(&path).unwrap(), running().text(&[]));
        key_files::assert_owner_only_file(&path);
        drop(state);
    }

    /// A state file that cannot be written is a failure, and so is a new
    /// one that cannot be cleared away.
    #[test]
    fn a_state_file_that_cannot_be_written_is_a_failure() {
        let folder = crate::key_files::private_tempdir();
        let missing = folder.path().join("no such folder");
        let failed = StateFile::write(&missing, &running(), &[]).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::NotFound);
        // A folder where the new file goes cannot be removed as a file.
        fs::create_dir(folder.path().join("state.json.new")).unwrap();
        assert!(StateFile::write(folder.path(), &running(), &[]).is_err());
    }

    /// A removal says whether something went: nothing to remove is no
    /// failure, and any other failure is one.
    #[test]
    fn a_removal_says_whether_something_went() {
        assert!(gone(Ok(())).unwrap());
        assert!(!gone(Err(io::Error::from(io::ErrorKind::NotFound))).unwrap());
        let denied = gone(Err(io::Error::from(io::ErrorKind::PermissionDenied)));
        assert_eq!(denied.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    /// PS3, C14: a web monitor runs in a home exactly while its lock is
    /// held, and is known by the note it left there. A home without a
    /// lock, and a lock that nobody holds, whatever note a web monitor
    /// that is gone left in it, have none.
    #[test]
    fn a_web_monitor_runs_while_its_lock_is_held() {
        let parent = crate::key_files::private_tempdir();
        let folder = parent.path().join("web");
        assert_eq!(holder(&folder).unwrap(), None, "no folder");
        private::private_directory(&folder).unwrap();
        assert_eq!(holder(&folder).unwrap(), None, "no lock");
        crate::key_files::owner_only_file_anew(folder.join(LOCK), running().note());
        assert_eq!(holder(&folder).unwrap(), None, "nobody holds it");

        let home_lock::Taken::Held(mut held) = home_lock::take(&folder.join(LOCK)).unwrap() else {
            panic!("the lock was busy");
        };
        assert_eq!(holder(&folder).unwrap(), Some(String::new()));
        held.note(&running().note()).unwrap();
        let note = holder(&folder).unwrap();
        assert_eq!(note.as_deref(), Some("process 41873, port 7280"));
        // Only the first bytes of a note are read.
        held.note(&"7".repeat(5000)).unwrap();
        assert_eq!(holder(&folder).unwrap().unwrap().len(), 4096);
        drop(held);
    }

    /// A note names its process only in the form a web monitor writes.
    #[test]
    fn a_note_names_its_process_only_as_a_web_monitor_writes_it() {
        assert_eq!(noted_pid(&running().note()), Some(41873));
        assert_eq!(noted_pid("process 1, port 2"), Some(1));
        for other in [
            "",
            "41873",
            "process 41873",
            "process , port 7280",
            "process x, port 7280",
            "process -1, port 7280",
            "process 4294967296, port 7280",
            " process 41873, port 7280",
            "Process 41873, port 7280",
            "process 41873 port 7280",
        ] {
            assert_eq!(noted_pid(other), None, "{other:?}");
        }
    }

    /// The state file and the lock's note, each read by its own reader:
    /// what it says when it refuses.
    fn read_by(name: &str, folder: &Path) -> Result<(), String> {
        let read = if name == STATE {
            found(folder).map(drop)
        } else {
            noted(&folder.join(name)).map(drop)
        };
        read.map_err(|error| error.to_string())
    }

    /// WREV-07: a state file, and a lock with its note, whose access was
    /// changed is refused by its name and left as it is, however it was
    /// changed.
    #[test]
    fn wrev_07_a_state_file_or_a_lock_whose_access_was_changed_is_refused() {
        for name in [STATE, LOCK] {
            for (change, expose) in key_files::exposures() {
                let folder = key_files::private_tempdir();
                let path = folder.path().join(name);
                key_files::owner_only_file(&path, running().text(&[]).as_bytes());
                assert_eq!(read_by(name, folder.path()), Ok(()), "{name}");
                expose(&path);
                let exposed = key_files::access(&path);

                let refused = format!("{} is not private to its user", path.display());
                assert_eq!(read_by(name, folder.path()), Err(refused), "{change}");
                assert_eq!(key_files::access(&path), exposed, "{change}");
            }
        }
    }

    /// WREV-07: neither is read in a folder whose access was changed. The
    /// folder is named and left as it is.
    #[test]
    fn wrev_07_nothing_is_read_in_a_folder_whose_access_was_changed() {
        let folder = key_files::private_tempdir();
        for name in [STATE, LOCK] {
            let text = running().text(&[]);
            key_files::owner_only_file(&folder.path().join(name), text.as_bytes());
        }
        key_files::expose_folder(folder.path());
        let exposed = key_files::access(folder.path());
        let refused = format!(
            "unsafe runtime directory {}: {}",
            folder.path().display(),
            key_files::LOOSE
        );
        for name in [STATE, LOCK] {
            assert_eq!(read_by(name, folder.path()), Err(refused.clone()), "{name}");
        }
        assert_eq!(key_files::access(folder.path()), exposed);
    }
}
