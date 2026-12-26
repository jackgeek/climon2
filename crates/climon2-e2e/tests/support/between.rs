//! A connection to a real session daemon that a test can lose and mend: a
//! clearly labelled, test-only relay of bytes between a monitor and the
//! daemon of one session. It listens beside the daemon's socket, and the
//! session's metadata names it in place of that socket, so every client that
//! starts later comes through it. It reads nothing of what it hands on.
//!
//! While the connection is lost ([`Between::loses`]) a client that comes
//! again is accepted and told nothing: its daemon is silent. Once it is
//! mended ([`Between::mends`]) that client is handed to the daemon.
use super::Package;
use climon2_test_term::give_up;
use serde_json::{Value, json};
use std::{
    fs, io,
    net::Shutdown,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

/// What the threads of one relay share.
struct Shared {
    /// The session daemon's own socket.
    daemon: PathBuf,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    lost: bool,
    /// Both ends of each connection that is handed on.
    through: Vec<UnixStream>,
    /// The clients that came while the connection was lost.
    waiting: Vec<UnixStream>,
}

/// The connection to the daemon of one session.
pub struct Between {
    shared: Arc<Shared>,
    socket: PathBuf,
}

impl Between {
    /// Every client of `session`, of `package`'s home, that starts from now
    /// on comes through this.
    pub fn on(package: &Package, session: &str) -> Self {
        let sessions = package.isolation.climon2_home().join("sessions");
        let metadata = sessions.join(format!("{session}.pty"));
        let mut record: Value = serde_json::from_slice(&fs::read(&metadata).unwrap()).unwrap();
        let daemon = PathBuf::from(record["socket_path"].as_str().unwrap());
        let socket = daemon.with_extension("between");
        let listener = UnixListener::bind(&socket).unwrap();
        // Its user's alone, as a session daemon's socket is.
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).unwrap();
        record["socket_path"] = json!(socket);
        write(&metadata, &record);
        let shared = Arc::new(Shared {
            daemon,
            now: Mutex::default(),
        });
        let accepting = Arc::clone(&shared);
        thread::spawn(move || {
            for client in listener.incoming().map_while(Result::ok) {
                accepting.accepts(client);
            }
        });
        Self { shared, socket }
    }

    /// The connection is lost: both ends of it hear so at once.
    pub fn loses(&self) {
        let mut now = self.shared.now.lock().unwrap();
        now.lost = true;
        for end in now.through.drain(..) {
            let _ = end.shutdown(Shutdown::Both);
        }
    }

    /// Waits until a client has come again since the connection was lost.
    pub fn retried(&self) {
        give_up::wait_for("a client to come again", || {
            (!self.shared.now.lock().unwrap().waiting.is_empty()).then_some(())
        });
    }

    /// The daemon can be reached again, by those that wait too.
    pub fn mends(&self) {
        let mut now = self.shared.now.lock().unwrap();
        now.lost = false;
        for client in std::mem::take(&mut now.waiting) {
            self.shared.hands_on(client, &mut now);
        }
    }
}

impl Drop for Between {
    /// No client comes through it any more.
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.socket);
    }
}

impl Shared {
    fn accepts(&self, client: UnixStream) {
        let mut now = self.now.lock().unwrap();
        if now.lost {
            now.waiting.push(client);
        } else {
            self.hands_on(client, &mut now);
        }
    }

    /// What either of `client` and the daemon writes goes to the other. The
    /// end of one is the end of both.
    fn hands_on(&self, client: UnixStream, now: &mut Now) {
        let Ok(daemon) = UnixStream::connect(&self.daemon) else {
            return;
        };
        for (from, to) in [(&client, &daemon), (&daemon, &client)] {
            let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
            thread::spawn(move || {
                let _ = io::copy(&mut from, &mut to);
                let _ = to.shutdown(Shutdown::Write);
            });
        }
        now.through.extend([client, daemon]);
    }
}

/// Puts `record` in place of the session's metadata at `path`.
fn write(path: &Path, record: &Value) {
    let staged = path.with_extension("staged");
    fs::write(&staged, record.to_string()).unwrap();
    fs::rename(staged, path).unwrap();
}
