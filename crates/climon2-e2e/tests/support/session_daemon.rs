//! The session daemon stand-in: a clearly labelled, test-only session
//! daemon, never shipped. It stands for a session daemon of another
//! release and for a faulty one: it lists a session in a package's home,
//! answers on that session's socket as a session daemon does, and then
//! reports the annotations its test gives it, which a real session daemon
//! may never report.
//!
//! It speaks the daemon-client protocol with its own code, written from
//! that protocol's pages: the frozen hello, the answer to a monitor's Open,
//! Initial metadata, Annotations changed and the answer to a Leave. Every connection gets the
//! same: a client that comes again after its connection failed is told the
//! same again. It answers nothing else, and never ends a session.
use super::Package;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
};

/// The frame types of the daemon-client protocol that the stand-in reads
/// and writes.
const HELLO: u8 = 0x01;
const OPEN: u8 = 0x30;
const LEAVE: u8 = 0x37;
const RESPONSE: u8 = 0x40;
const INITIAL_METADATA: u8 = 0x41;
const ANNOTATIONS_CHANGED: u8 = 0x4f;

/// What the stand-in says it can do, and what it selects of an Open that
/// asks for it.
const CAPABILITIES: [&str; 8] = [
    "attach",
    "kill",
    "state-v1",
    "client-startup-v1",
    "daemon-wire-v1",
    "monitor-v1",
    "title-v1",
    "annotations-v1",
];
const SELECTABLE: [&str; 4] = ["daemon-wire-v1", "monitor-v1", "title-v1", "annotations-v1"];
/// What a monitor's Open always has selected.
const ALWAYS: [&str; 2] = ["daemon-wire-v1", "monitor-v1"];
/// The connection ID it gives every connection.
const CONNECTION: &str = "57a9d1b0-4455-4677-8899-aabbccddeeff";

/// One session of a session daemon stand-in.
pub struct SessionDaemon {
    /// Its session ID.
    pub session: String,
    socket: PathBuf,
    metadata: PathBuf,
    stopped: Arc<AtomicBool>,
    opened: Arc<AtomicUsize>,
    accepting: Option<JoinHandle<()>>,
}

/// What every connection of one stand-in session is told.
#[derive(Clone)]
struct Told {
    session: String,
    release: String,
    title: String,
    /// The body of its Annotations changed.
    annotations: Value,
    opened: Arc<AtomicUsize>,
}

impl SessionDaemon {
    /// A session in `package`'s home, beside the real session `like`,
    /// whose ID ends in `number`. Its command is `command`, its title is
    /// `title`, and it reports `annotations`, the body of an Annotations
    /// changed, to every client that opens it.
    pub fn start(
        package: &Package,
        like: &str,
        number: u8,
        (command, title): (&str, &str),
        annotations: Value,
    ) -> Self {
        let sessions = package.isolation.climon2_home().join("sessions");
        let real = fs::read(sessions.join(format!("{like}.pty"))).expect("a real session");
        let mut record: Value = serde_json::from_slice(&real).unwrap();
        let session = format!("57a9d1b0-0000-4000-8000-0000000000{number:02x}");
        let real_socket = PathBuf::from(record["socket_path"].as_str().unwrap());
        let socket = real_socket.with_file_name(format!("stand-in-{number:02x}.sock"));
        let listener = UnixListener::bind(&socket).expect("the stand-in binds its socket");
        // Its user's alone, as a session daemon's socket is.
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).unwrap();
        let pid = std::process::id();
        let started = climon2_platform::process::start_time(pid).unwrap().unwrap();
        record["session_id"] = json!(session);
        record["socket_path"] = json!(socket);
        record["daemon_pid"] = json!(pid);
        record["daemon_start_time"] = json!(started);
        record["command"] = json!(command);
        record["args"] = json!([]);
        let metadata = sessions.join(format!("{session}.pty"));
        let staged = metadata.with_extension("staged");
        fs::write(&staged, record.to_string()).unwrap();
        fs::rename(staged, &metadata).unwrap();
        let opened = Arc::new(AtomicUsize::new(0));
        let told = Told {
            session: session.clone(),
            release: record["climon2_version"].as_str().unwrap().to_owned(),
            title: title.to_owned(),
            annotations,
            opened: Arc::clone(&opened),
        };
        let stopped = Arc::new(AtomicBool::new(false));
        let over = Arc::clone(&stopped);
        let accepting = thread::spawn(move || {
            for stream in listener.incoming() {
                if over.load(Ordering::Acquire) {
                    return;
                }
                let told = told.clone();
                if let Ok(stream) = stream {
                    thread::spawn(move || told.serve(stream));
                }
            }
        });
        Self {
            session,
            socket,
            metadata,
            stopped,
            opened,
            accepting: Some(accepting),
        }
    }

    /// How many clients have opened the session and were told its
    /// annotations.
    pub fn opened(&self) -> usize {
        self.opened.load(Ordering::Acquire)
    }
}

impl Drop for SessionDaemon {
    /// The session is listed no longer, and nothing is accepted any more.
    /// A connection that is still open ends when its client closes it.
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.metadata);
        self.stopped.store(true, Ordering::Release);
        // Wakes the thread that accepts.
        let _ = UnixStream::connect(&self.socket);
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
        let _ = fs::remove_file(&self.socket);
    }
}

/// A frame: the length of what follows as four bytes, the most significant
/// first, then its type and its body.
fn frame(kind: u8, body: &Value) -> Vec<u8> {
    let body = body.to_string().into_bytes();
    let length = u32::try_from(body.len() + 1).unwrap();
    [&length.to_be_bytes()[..], &[kind], &body].concat()
}

/// The next frame of `stream`: its type and its body. None when the
/// client closed the connection.
fn read(stream: &mut UnixStream) -> Option<(u8, Vec<u8>)> {
    let mut length = [0; 4];
    stream.read_exact(&mut length).ok()?;
    let mut rest = vec![0; u32::from_be_bytes(length) as usize];
    stream.read_exact(&mut rest).ok()?;
    let (kind, body) = rest.split_first()?;
    Some((*kind, body.to_vec()))
}

/// The answer to the Leave with the body `body`: the client has left.
fn left(body: &[u8]) -> Vec<u8> {
    let leave: Value = serde_json::from_slice(body).unwrap_or_default();
    let answer = json!({
        "request_id": leave["request_id"], "outcome": "ok", "error": null,
        "result": { "kind": "left", "attachment_detached": false },
    });
    frame(RESPONSE, &answer)
}

impl Told {
    /// Serves one connection until its client closes it: the hello, and
    /// then for each Open its answer, Initial metadata and the
    /// annotations.
    fn serve(self, mut stream: UnixStream) {
        if !matches!(read(&mut stream), Some((HELLO, _))) {
            return;
        }
        let hello = json!({
            "session_id": self.session,
            "climon2_version": self.release,
            "protocol": 1,
            "capabilities": CAPABILITIES,
            "state": { "lifecycle": "detached", "attachments": 0, "controlled": false },
            "daemon_wire_v1": {
                "max_request_frame_bytes": 1_048_576,
                "max_server_frame_bytes": 1_048_576,
            },
        });
        if stream.write_all(&frame(HELLO, &hello)).is_err() {
            return;
        }
        while let Some((kind, body)) = read(&mut stream) {
            let answer = match kind {
                OPEN => self.opening(&body),
                LEAVE => left(&body),
                _ => continue,
            };
            if stream.write_all(&answer).is_err() {
                return;
            }
        }
    }

    /// What follows the Open with the body `body`.
    fn opening(&self, body: &[u8]) -> Vec<u8> {
        let open: Value = serde_json::from_slice(body).unwrap_or_default();
        let asked = ["required_capabilities", "optional_capabilities"];
        let asked = asked.iter().filter_map(|list| open[*list].as_array());
        let asked: Vec<&str> = asked.flatten().filter_map(Value::as_str).collect();
        let selected: Vec<&str> = SELECTABLE
            .into_iter()
            .filter(|family| ALWAYS.contains(family) || asked.contains(family))
            .collect();
        let answer = json!({
            "request_id": open["request_id"], "outcome": "ok", "error": null,
            "result": { "kind": "opened", "connection_id": CONNECTION,
                "selected_capabilities": selected },
        });
        let initial = json!({
            "title": { "available": true, "value": self.title },
            "status": { "available": false, "value": null },
            "progress": { "available": false, "value": null },
            "command_result": null,
        });
        self.opened.fetch_add(1, Ordering::AcqRel);
        [
            frame(RESPONSE, &answer),
            frame(INITIAL_METADATA, &initial),
            frame(ANNOTATIONS_CHANGED, &self.annotations),
        ]
        .concat()
    }
}
