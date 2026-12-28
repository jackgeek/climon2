//! A fake daemon peer: the Library layer's adversarial fixture (#93). It
//! serves one connection on its own Unix socket, as a scripted session
//! daemon would, with session metadata that names it. It can send
//! malformed, slow, out-of-order, oversized or truncated traffic and lose
//! responses, and it records every frame the library sent it, so tests see
//! exactly what reached the daemon (and what was never replayed).
//!
//! A script is JSON:
//! - `session`: the GUID as 32 hex digits; `release`: the release its
//!   metadata and hello name (default the library's); `metadata`: overrides
//!   of the metadata's fields;
//! - `hello`: the reply (`{"json": ...}` merged over a valid revision-1
//!   reply, less the members `without` names, or `{"frame": action}`, sent
//!   once the file `after` names exists, if it names one), or `"close"`,
//!   `"hold"` or `{"hold_past": n}`;
//! - `open` and `leave`: the actions after the library's Open, and after
//!   each Leave; `leaves`, a list of action lists, overrides `leave` for the
//!   first Leaves in turn, as `<kind>_each` does for any other request
//!   kind; `input`, `resize`, `acquire`, `ready` and
//!   `focus`: the actions after each of those requests (#94); `viewing` and
//!   `acknowledge` after Set viewing and Acknowledge (#95); `break` after a
//!   Break (#326); `set_annotations` after a Set annotations (#607);
//!   `pull_clipboard` after a Pull clipboard (#1273); `yield` and `retake`
//!   after a Yield and a Retake (ADR 0019);
//!   `kill`: the actions after a Kill (#96);
//! - `auxiliary`: a script of its own (its `hello` and actions) for a
//!   second connection, accepted once the first one is and served beside
//!   it, as a Kill on an opened instance needs (#96); the report has its
//!   frames under `auxiliary`.
//!
//! An action is `{"send": {"type": n, "json": value}}` (a JSON body in which
//! the string `"$open"`, `"$leave"` or another request kind's name is that
//! request's latest ID) or
//! `{"send": {"type": n, "hex": body}}` (with `"fill": [byte, count]`, the
//! body is followed by `count` copies of that byte, for bodies too long to
//! spell in an argument), `{"raw": hex}` (bytes as they are),
//! `{"together": [action, ...]}` (several actions' bytes in one write),
//! `{"wait": "<path>"}` (until that file exists, bounded; an expired wait is
//! recorded as `wait_expired`), `{"pause": {"until_ms": n, "after": path,
//! "hold": mark}}` (once the file `after` names exists, if it names one,
//! let the library's time pass until `n` milliseconds past its clock's
//! origin, for its deadlines to measure, #99: in a test build, whose host
//! names the library's clock in `CLIMON2_CLIENT_CLOCK`, the clock is set
//! to stand still there; a release archive's library has no hook clock,
//! so there the release-timing suite holds `mark` for real time instead,
//! as `xtask/src/release_timing/bounds.rs` says, #1798, and in any other
//! archive run no time passes, but the daemon still goes on only once the
//! host has drained what came before),
//! `"close"` (recorded as `closed` once the connection is dropped),
//! `"reset"` (a close once bytes the library sent wait unread, so the
//! library's read meets a reset, as a daemon closing on a request it never
//! read gives it, #292; recorded as `reset_expired` if none arrive), or
//! `"hold"` (stop answering; keep the connection until the library closes
//! it), or `{"hold_past": n}` (the same, and let `n` milliseconds pass on the
//! library's clock, so that a limit of `n` the library set before it sent
//! what it now waits on runs out, #2167; a release archive's library has no
//! hook clock, and waits that long itself).

use super::{abi::hex, clock};
use climon2_core::{
    protocol::{self, HelloRequest},
    wire::{FrameLimit, read_frame},
};
use climon2_test_net::release_timing;
use serde_json::{Map, Value, json};
use std::{
    fs,
    io::Write,
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

const DEFAULT_SESSION: &str = "0123456789abcdef0123456789abcdef";

/// One fake daemon, serving one connection on its own thread, and an
/// auxiliary one on another if its script names one.
pub struct Peer {
    pub metadata: PathBuf,
    pub session: String,
    received: Arc<Mutex<Vec<Value>>>,
    /// Set once the scenario is over: a peer never connected stops waiting.
    over: Arc<AtomicBool>,
    thread: Option<JoinHandle<Value>>,
    /// The auxiliary connection's thread, once the first connection is
    /// accepted.
    auxiliary: Auxiliary,
}

type Auxiliary = Arc<Mutex<Option<JoinHandle<Value>>>>;

impl Peer {
    pub fn start(root: &Path, name: &str, release: &str, script: &Value) -> Self {
        let session = script["session"]
            .as_str()
            .unwrap_or(DEFAULT_SESSION)
            .to_owned();
        let guid = canonical(&session);
        let socket = root.join(format!("{name}.sock"));
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).expect("the fake daemon binds its socket");
        let directory = root.join(format!("{name}-metadata"));
        fs::create_dir_all(&directory).expect("the fake metadata directory");
        let metadata = directory.join(format!("{guid}.pty"));
        let release = script["release"].as_str().unwrap_or(release).to_owned();
        let mut record = json!({
            "format_version": 1,
            "session_id": guid,
            "socket_path": socket.to_str().expect("a UTF-8 socket path"),
            "daemon_pid": std::process::id(),
            "daemon_start_time": 0,
            "command": "fake-daemon",
            "args": [],
            "cwd": "/",
            "depth": 1,
            "created_at": "2026-11-13T00:00:00.000Z",
            "climon2_version": release,
        });
        merge(&mut record, &script["metadata"]);
        fs::write(&metadata, record.to_string()).expect("the fake metadata is written");
        let received = Arc::new(Mutex::new(Vec::new()));
        let over = Arc::new(AtomicBool::new(false));
        let waiting = Arc::clone(&over);
        let auxiliary = Auxiliary::default();
        let serving = Serving {
            script: script.clone(),
            guid,
            release,
            received: Arc::clone(&received),
            ids: Map::new(),
            closed: false,
        };
        let spawned = Arc::clone(&auxiliary);
        let thread = thread::Builder::new()
            .name(format!("peer-{name}"))
            .spawn(move || {
                let first = accept(&listener, &waiting);
                if first.is_some() {
                    *spawned.lock().unwrap() = serving.auxiliary(&listener, &waiting);
                }
                serving.serve(first)
            })
            .expect("the fake daemon starts");
        Self {
            metadata,
            session,
            received,
            over,
            thread: Some(thread),
            auxiliary,
        }
    }

    /// How many frames the library has sent so far.
    pub fn frames(&self) -> usize {
        self.received.lock().unwrap().len()
    }

    /// Waits until the library has sent `count` frames, bounded.
    pub fn await_frames(&self, count: usize) -> bool {
        climon2_fixtures::poll_for(|| (self.frames() >= count).then_some(())).is_some()
    }

    /// Everything the connection carried, once the library closed it,
    /// with the auxiliary connection's report if the script names one.
    pub fn report(mut self) -> Value {
        self.over.store(true, Ordering::SeqCst);
        let thread = self.thread.take().expect("reported once");
        let mut report = joined(thread).unwrap_or_else(
            || json!({ "finished": false, "frames": *self.received.lock().unwrap() }),
        );
        if let Some(auxiliary) = self.auxiliary.lock().unwrap().take() {
            report["auxiliary"] = joined(auxiliary).unwrap_or(json!({ "finished": false }));
        }
        report
    }
}

/// A serving thread's report, once it ends, waited for as give-up code
/// waits.
fn joined(thread: JoinHandle<Value>) -> Option<Value> {
    climon2_fixtures::poll_for(|| thread.is_finished().then_some(()));
    thread
        .is_finished()
        .then(|| thread.join().expect("the fake daemon ends"))
}

fn merge(base: &mut Value, overrides: &Value) {
    if let (Some(base), Some(overrides)) = (base.as_object_mut(), overrides.as_object()) {
        for (key, value) in overrides {
            base.insert(key.clone(), value.clone());
        }
    }
}

/// The canonical text of 32 hex digits.
fn canonical(hex: &str) -> String {
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

struct Serving {
    script: Value,
    guid: String,
    release: String,
    received: Arc<Mutex<Vec<Value>>>,
    /// The ID of each request kind the library sent, for `"$open"` and
    /// `"$leave"`.
    ids: Map<String, Value>,
    /// Whether a script's `"close"` ended the conversation.
    closed: bool,
}

/// How the connection went on after an action.
#[derive(PartialEq)]
enum Next {
    Continue,
    Close,
    Hold,
}

impl Serving {
    /// The script's auxiliary connection, served on a thread of its own
    /// once accepted: the next connection after the first.
    fn auxiliary(
        &self,
        listener: &UnixListener,
        over: &Arc<AtomicBool>,
    ) -> Option<JoinHandle<Value>> {
        let serving = Self {
            script: self.script.get("auxiliary")?.clone(),
            guid: self.guid.clone(),
            release: self.release.clone(),
            received: Arc::default(),
            ids: Map::new(),
            closed: false,
        };
        let listener = listener.try_clone().expect("the fake daemon's socket");
        let over = Arc::clone(over);
        let thread = thread::Builder::new()
            .name("peer-auxiliary".to_owned())
            .spawn(move || serving.serve(accept(&listener, &over)))
            .expect("the auxiliary connection's server starts");
        Some(thread)
    }

    fn serve(mut self, accepted: Option<UnixStream>) -> Value {
        let Some(mut stream) = accepted else {
            return json!({ "accepted": false, "frames": [] });
        };
        let next = self.hello(&mut stream);
        let closed_by_library = match next {
            Next::Continue => self.converse(&mut stream),
            Next::Hold => hold(&mut stream, &self.received),
            Next::Close => false,
        };
        drop(stream);
        if self.closed {
            self.record(json!({ "closed": true }));
        }
        json!({
            "accepted": true,
            "finished": true,
            "frames": *self.received.lock().unwrap(),
            "closed_by_library": closed_by_library,
        })
    }

    fn record(&self, entry: Value) {
        self.received.lock().unwrap().push(entry);
    }

    /// Waits, bounded, for the file at `path`; an expired wait is recorded.
    fn wait(&self, path: &str) {
        if !wait_file(Path::new(path)) {
            self.record(json!({ "wait_expired": path }));
        }
    }

    /// The frozen hello: the library's request, then the scripted reply.
    fn hello(&mut self, stream: &mut UnixStream) -> Next {
        let Ok(request) = protocol::read_frame(stream) else {
            return Next::Close;
        };
        let protocol = HelloRequest::from_frame(&request).ok();
        self.record(json!({ "hello": format!("{protocol:?}") }));
        let reply = self.script["hello"].clone();
        if let Some(path) = reply["after"].as_str() {
            self.wait(path);
        }
        match &reply {
            Value::String(word) if word == "close" => Next::Close,
            Value::String(word) if word == "hold" => Next::Hold,
            Value::Object(held) if held.contains_key("hold_past") => hold_past(&reply),
            Value::Object(reply) if reply.contains_key("frame") => {
                self.act(stream, &reply["frame"])
            }
            reply => {
                let mut body = json!({
                    "session_id": self.guid,
                    "climon2_version": self.release,
                    "protocol": 1,
                    "capabilities": ["attach", "kill", "state-v1", "client-startup-v1",
                        "daemon-wire-v1", "monitor-v1", "title-v1"],
                    "state": { "lifecycle": "attached", "attachments": 1, "controlled": true },
                    "daemon_wire_v1": {
                        "max_request_frame_bytes": 1_048_576,
                        "max_server_frame_bytes": 1_048_576,
                    },
                });
                merge(&mut body, &reply["json"]);
                for member in reply["without"].as_array().into_iter().flatten() {
                    body.as_object_mut()
                        .expect("an object")
                        .remove(member.as_str().expect("a member name"));
                }
                self.write(stream, &frame(1, body.to_string().as_bytes()))
            }
        }
    }

    /// Revision-1 frames until the library closes the connection or the
    /// script ends it: whether the library closed it.
    fn converse(&mut self, stream: &mut UnixStream) -> bool {
        let limit = FrameLimit::new(u32::MAX).expect("positive");
        loop {
            let frame = match read_frame(stream, limit) {
                Ok(Some(frame)) => frame,
                Ok(None) => return true,
                Err(_) => return false,
            };
            let kind = match frame.code() {
                0x30 => "open",
                0x31 => "input",
                0x32 => "resize",
                0x33 => "acquire",
                0x34 => "ready",
                0x35 => "viewing",
                0x36 => "acknowledge",
                0x37 => "leave",
                0x38 => "kill",
                0x39 => "focus",
                0x3a => "break",
                0x3b => "set_annotations",
                0x3c => "yield",
                0x3d => "retake",
                0x3e => "pull_clipboard",
                _ => "other",
            };
            let body: Value = serde_json::from_slice(frame.body())
                .unwrap_or_else(|_| json!({ "hex": hex(frame.body()) }));
            self.ids
                .insert(kind.to_owned(), request_id(&body, frame.body()));
            self.record(json!({ "type": frame.code(), "kind": kind, "body": body }));
            let actions = self.actions(kind);
            match self.script_actions(stream, &actions) {
                Next::Continue => {}
                Next::Close => {
                    self.closed = true;
                    return false;
                }
                Next::Hold => return hold(stream, &self.received),
            }
        }
    }

    /// The actions after a frame of `kind`: the n-th Leave's own, if the
    /// script lists one.
    fn actions(&self, kind: &str) -> Value {
        let received = self.received.lock().unwrap();
        let count = received
            .iter()
            .filter(|frame| frame["kind"] == kind)
            .count();
        let each = match kind {
            "leave" => "leaves".to_owned(),
            kind => format!("{kind}_each"),
        };
        let own = self.script[each].get(count.saturating_sub(1)).cloned();
        own.unwrap_or_else(|| self.script[kind].clone())
    }

    fn script_actions(&mut self, stream: &mut UnixStream, actions: &Value) -> Next {
        for action in actions.as_array().into_iter().flatten() {
            let next = self.act(stream, action);
            if next != Next::Continue {
                return next;
            }
        }
        Next::Continue
    }

    fn act(&mut self, stream: &mut UnixStream, action: &Value) -> Next {
        match action {
            Value::String(word) if word == "close" => Next::Close,
            Value::String(word) if word == "reset" => {
                if !unread(stream) {
                    self.record(json!({ "reset_expired": true }));
                }
                Next::Close
            }
            Value::String(word) if word == "hold" => Next::Hold,
            action => {
                if let Some(path) = action["wait"].as_str() {
                    self.wait(path);
                    return Next::Continue;
                }
                if let Some(pause) = action.get("pause") {
                    self.pause(pause);
                    return Next::Continue;
                }
                if action.get("hold_past").is_some() {
                    return hold_past(action);
                }
                let bytes = self.bytes(action);
                self.write(stream, &bytes)
            }
        }
    }

    fn bytes(&self, action: &Value) -> Vec<u8> {
        if let Some(raw) = action["raw"].as_str() {
            return from_hex(raw);
        }
        if let Some(actions) = action["together"].as_array() {
            return actions
                .iter()
                .flat_map(|action| self.bytes(action))
                .collect();
        }
        let send = &action["send"];
        let code = send["type"].as_u64().expect("a frame type") as u8;
        let mut body = match send["hex"].as_str() {
            Some(hex) => from_hex(hex),
            None => self.substitute(&send["json"]).to_string().into_bytes(),
        };
        if let Some([byte, count]) = send["fill"].as_array().map(Vec::as_slice) {
            let byte = byte.as_u64().expect("a fill byte") as u8;
            let count = count.as_u64().expect("a fill count") as usize;
            body.resize(body.len() + count, byte);
        }
        frame(code, &body)
    }

    /// `"$open"` and `"$leave"` become the IDs the library sent.
    fn substitute(&self, value: &Value) -> Value {
        match value {
            Value::String(text) if text.starts_with('$') => {
                self.ids.get(&text[1..]).cloned().unwrap_or(Value::Null)
            }
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| self.substitute(item)).collect())
            }
            Value::Object(members) => Value::Object(
                members
                    .iter()
                    .map(|(key, member)| (key.clone(), self.substitute(member)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn write(&self, stream: &mut UnixStream, bytes: &[u8]) -> Next {
        match stream.write_all(bytes) {
            Ok(()) => Next::Continue,
            Err(_) => Next::Close,
        }
    }

    /// Once the file `after` names exists, lets the library's time pass to
    /// `pause`'s `until_ms`: on the hook clock a test build's host names,
    /// or, against a release archive, as long as the release-timing suite
    /// holds `hold`. The wait for `after` holds in every build, so the
    /// host drains each record before the next is sent.
    fn pause(&self, pause: &Value) {
        if let Some(path) = pause["after"].as_str() {
            self.wait(path);
        }
        clock::set(pause["until_ms"].as_u64().expect("a time"));
        if let Some(mark) = pause["hold"].as_str() {
            release_timing::hold(mark);
        }
    }
}

/// A JSON request's ID, or a binary Input's: its first big-endian u64,
/// as the wire's decimal string.
fn request_id(body: &Value, bytes: &[u8]) -> Value {
    match (&body["request_id"], bytes.first_chunk::<8>()) {
        (Value::Null, Some(word)) => json!(u64::from_be_bytes(*word).to_string()),
        (id, _) => id.clone(),
    }
}

fn frame(code: u8, body: &[u8]) -> Vec<u8> {
    let length = (body.len() + 1) as u32;
    [&length.to_be_bytes()[..], &[code], body].concat()
}

fn from_hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).expect("hex byte"))
        .collect()
}

/// The library's connection, with every read bounded, unless the scenario
/// ends without one.
fn accept(listener: &UnixListener, over: &AtomicBool) -> Option<UnixStream> {
    listener.set_nonblocking(true).ok()?;
    let stream = climon2_fixtures::poll_for(|| {
        if over.load(Ordering::SeqCst) {
            return Some(None);
        }
        listener.accept().ok().map(|(stream, _)| Some(stream))
    })??;
    stream.set_nonblocking(false).ok()?;
    climon2_fixtures::limit_reads(&stream);
    Some(stream)
}

/// Answers nothing more and keeps the connection until the library closes
/// it, bounded by the stream's read timeout: whether it did. A frame the
/// library sends meanwhile is still recorded, so a replay would show.
fn hold(stream: &mut UnixStream, received: &Mutex<Vec<Value>>) -> bool {
    let limit = FrameLimit::new(u32::MAX).expect("positive");
    loop {
        match read_frame(stream, limit) {
            Ok(Some(frame)) => received
                .lock()
                .unwrap()
                .push(json!({ "type": frame.code(), "held": hex(frame.body()) })),
            Ok(None) => return true,
            Err(_) => return false,
        }
    }
}

/// Waits, bounded, until bytes the library sent wait unread: whether they
/// do.
fn unread(stream: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    climon2_fixtures::readable(stream.as_raw_fd())
}

/// Lets the library's time pass a limit of `hold_past` milliseconds, and
/// answers nothing more.
fn hold_past(held: &Value) -> Next {
    clock::pass(held["hold_past"].as_u64().expect("milliseconds"));
    Next::Hold
}

/// Waits, bounded, for `path` to exist: whether it does.
fn wait_file(path: &Path) -> bool {
    climon2_fixtures::poll_for(|| path.exists().then_some(())).is_some()
}
