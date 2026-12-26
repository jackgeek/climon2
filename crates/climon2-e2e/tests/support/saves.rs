//! What stands between a session's daemon and the monitors, and answers
//! their saves of its annotations as a test asks (#1496): it passes every
//! frame on, and refuses or holds back Set annotations. It uses no test
//! hook, so a release archive's monitor and daemon run with it as built.
use super::Package;
use climon2_core::wire::{Frame, FrameLimit, read_frame, write_frame};
use climon2_test_term::give_up;
use serde_json::{Value, json};
use std::{
    fs,
    net::Shutdown,
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

const RESPONSE: u8 = 0x40;
const SET_ANNOTATIONS: u8 = 0x3b;

/// What is done with the saves, and what came.
#[derive(Default)]
struct Told {
    /// The fields of each Set annotations a monitor sent, in order.
    sets: Vec<Value>,
    /// The field whose saves are refused, and the error code it is with.
    refused: Option<(&'static str, &'static str)>,
    holding: bool,
}

type Shared = Arc<(Mutex<Told>, Condvar)>;

/// Stands between one session's daemon and its monitors.
pub struct Saves {
    told: Shared,
    stopped: Arc<AtomicBool>,
    socket: PathBuf,
    accepting: Option<thread::JoinHandle<()>>,
}

impl Saves {
    /// Has the session `id` be reached through this from now on.
    pub fn of(package: &Package, id: &str) -> Self {
        let sessions = package.isolation.climon2_home().join("sessions");
        let metadata = sessions.join(format!("{id}.pty"));
        let mut told: Value = serde_json::from_slice(&fs::read(&metadata).unwrap()).unwrap();
        let daemon = PathBuf::from(told["socket_path"].as_str().unwrap());
        let socket = package.isolation.home().join("saves.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        told["socket_path"] = json!(socket);
        let staged = metadata.with_extension("new");
        fs::write(&staged, told.to_string()).unwrap();
        fs::rename(staged, metadata).unwrap();

        let told = Shared::default();
        let stopped = Arc::<AtomicBool>::default();
        let (telling, stopping) = (told.clone(), stopped.clone());
        // The drop wakes the blocked accept with a connection of its own.
        let accepting = thread::spawn(move || {
            for client in listener.incoming() {
                if stopping.load(Ordering::SeqCst) {
                    return;
                }
                if let (Ok(client), Ok(daemon)) = (client, UnixStream::connect(&daemon)) {
                    passing(client, daemon, telling.clone());
                }
            }
        });
        Self {
            told,
            stopped,
            socket,
            accepting: Some(accepting),
        }
    }

    /// Refuses each save of `field` from now on, with the error `code`.
    pub fn refuse(&self, field: &'static str, code: &'static str) {
        self.told.0.lock().unwrap().refused = Some((field, code));
    }

    /// Has the daemon take every save from now on.
    pub fn accept(&self) {
        self.told.0.lock().unwrap().refused = None;
    }

    /// Holds each save back, unanswered, until [`Saves::release`].
    pub fn hold(&self) {
        self.told.0.lock().unwrap().holding = true;
    }

    pub fn release(&self) {
        self.told.0.lock().unwrap().holding = false;
        self.told.1.notify_all();
    }

    /// The fields of each save so far, in order.
    pub fn sets(&self) -> Vec<Value> {
        self.told.0.lock().unwrap().sets.clone()
    }

    /// Waits until a monitor has sent `count` saves.
    pub fn sent(&self, count: usize) {
        give_up::wait_for(&format!("save {count}"), || {
            (self.sets().len() >= count).then_some(())
        });
    }
}

impl Drop for Saves {
    fn drop(&mut self) {
        self.release();
        self.stopped.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.socket);
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
        let _ = fs::remove_file(&self.socket);
    }
}

fn limit() -> FrameLimit {
    FrameLimit::new(1_048_576).unwrap()
}

/// Passes frames between `client` and `daemon`, both ways, until either
/// closes. A refusal is written among the daemon's own frames.
fn passing(client: UnixStream, daemon: UnixStream, told: Shared) {
    let requests = (client.try_clone().unwrap(), daemon.try_clone().unwrap());
    let answers = Arc::new(Mutex::new(client));
    let refusals = answers.clone();
    thread::spawn(move || {
        let (mut from, mut to) = requests;
        while let Ok(Some(frame)) = read_frame(&mut from, limit()) {
            let passed = match refusal(&frame, &told) {
                Some(refused) => write_frame(&mut *refusals.lock().unwrap(), &refused, limit()),
                None => write_frame(&mut to, &frame, limit()),
            };
            if passed.is_err() {
                break;
            }
        }
        let _ = to.shutdown(Shutdown::Write);
    });
    thread::spawn(move || {
        let mut from = daemon;
        while let Ok(Some(frame)) = read_frame(&mut from, limit()) {
            if write_frame(&mut *answers.lock().unwrap(), &frame, limit()).is_err() {
                break;
            }
        }
        let _ = answers.lock().unwrap().shutdown(Shutdown::Write);
    });
}

/// The answer to `frame` that refuses it, if it is a save to refuse, once
/// none is held back.
fn refusal(frame: &Frame, (told, changed): &(Mutex<Told>, Condvar)) -> Option<Frame> {
    if frame.code() != SET_ANNOTATIONS {
        return None;
    }
    let mut set: Value = serde_json::from_slice(frame.body()).unwrap();
    let request = set.as_object_mut().unwrap().remove("request_id").unwrap();
    let mut told = told.lock().unwrap();
    told.sets.push(set.clone());
    let told = changed.wait_while(told, |told| told.holding).unwrap();
    let (field, code) = told.refused?;
    set.get(field)?;
    let error = json!({"code": code, "message": "refused by the test"});
    let refused = json!({
        "request_id": request,
        "outcome": "rejected",
        "result": null,
        "error": error,
    });
    Some(Frame::new(RESPONSE, refused.to_string().into_bytes()))
}
