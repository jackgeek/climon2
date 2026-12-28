//! The fake client library `tests/local.rs` drives a local instance over:
//! a table of native calls that records each one, and the owner thread of
//! one instance in a climon2 home of its own.
use crate::give_up;
use climon2_core::{
    SessionId,
    keys::ControlKey,
    layout::HomeLayout,
    metadata::SessionMetadata,
    native::{
        self, Bytes, Call, Communication, Control, Created, Delivery, Drained, Error, Instance,
        Metrics, Record, RunReport,
    },
};
use climon2_embed::{
    instance::{Local, Retry},
    owner::{self, Environment, Owner, Role, Signal, Startup},
};
use climon2_platform::library::Functions;
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
    ptr,
    sync::{
        Condvar, Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver},
    },
};

pub const GENERATION: u64 = 7;

/// How one fake instance behaves.
#[derive(Clone, Copy, Default)]
pub struct Script {
    pub create_fails: Option<u32>,
    pub submit_fails: bool,
    /// A release from before `yield-v1` (ADR 0019): it knows neither Yield
    /// nor Retake.
    pub without_yield: bool,
    pub run_fails: Option<u32>,
    pub drain_fails: bool,
    pub notification_fails: bool,
    pub release_delivery_fails: bool,
    pub release_communication_fails: bool,
    pub release_control_fails: bool,
    pub destroy_fails: bool,
}

/// What create was given, copied before it returned.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Started {
    pub generation: u64,
    pub release: Vec<u8>,
    pub metadata: (u32, Vec<u8>),
    pub home: (u32, Vec<u8>),
    pub runtime: (u32, Vec<u8>),
    /// Escape enabled and its byte, take control enabled and its byte.
    pub settings: (u8, u8, u8, u8),
    pub log: (u32, u32, Vec<u8>),
    pub filter: Vec<u8>,
    pub client_bytes: u64,
    pub thread: Option<String>,
}

pub enum Item {
    Delivery(Vec<Record>),
    Terminal,
}

#[derive(Default)]
pub struct State {
    /// Every call made, in order.
    pub calls: Vec<String>,
    pub queue: VecDeque<Item>,
    /// Each delivery's records, kept until the process exits.
    pub delivered: Vec<Vec<Record>>,
    pub shutdown: bool,
}

pub struct Fake {
    pub script: Script,
    pub started: Started,
    pub state: Mutex<State>,
    pub changed: Condvar,
    pub terminal: native::Terminal,
}

// SAFETY: its records point only at static bytes, and its state is locked.
unsafe impl Send for Fake {}
// SAFETY: as above.
unsafe impl Sync for Fake {}

impl Fake {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn called(&self, call: impl Into<String>) {
        self.state().calls.push(call.into());
    }

    pub fn calls(&self) -> Vec<String> {
        self.state().calls.clone()
    }
}

#[derive(Default)]
pub struct World {
    pub scripts: BTreeMap<[u8; 16], Script>,
    pub fakes: BTreeMap<[u8; 16], &'static Fake>,
}

static WORLD: Mutex<World> = Mutex::new(World {
    scripts: BTreeMap::new(),
    fakes: BTreeMap::new(),
});

pub fn world() -> MutexGuard<'static, World> {
    WORLD.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn fake<'a, T>(handle: *mut T) -> &'a Fake {
    // SAFETY: every handle the fake hands out is its leaked `Fake`.
    unsafe { &*handle.cast::<Fake>() }
}

pub const fn bytes_of(text: &'static [u8]) -> Bytes {
    Bytes {
        data: text.as_ptr(),
        length: text.len() as u64,
    }
}

pub const NONE: Bytes = Bytes {
    data: ptr::null(),
    length: 0,
};

pub fn success() -> Call {
    Call {
        code: native::SUCCESS,
        reserved: 0,
        error: Error {
            origin: native::ORIGIN_NONE,
            reserved: 0,
            code: NONE,
            message: NONE,
        },
    }
}

pub fn failure(code: u32, name: &'static [u8], message: &'static [u8]) -> Call {
    Call {
        code,
        reserved: 0,
        error: Error {
            origin: native::ORIGIN_LIBRARY,
            reserved: 0,
            code: bytes_of(name),
            message: bytes_of(message),
        },
    }
}

pub fn busy(fails: bool) -> Call {
    if fails {
        failure(native::BUSY, b"busy", b"still in use")
    } else {
        success()
    }
}

/// Copies counted bytes the caller owns for this call.
pub fn copied(bytes: Bytes) -> Vec<u8> {
    if bytes.data.is_null() {
        return Vec::new();
    }
    // SAFETY: the caller's buffers outlive the call.
    unsafe { std::slice::from_raw_parts(bytes.data, bytes.length as usize) }.to_vec()
}

/// Whether counted bytes are described as the header requires: an empty
/// buffer as a null pointer and zero length, any other with its pointer.
pub fn described(bytes: Bytes) -> bool {
    bytes.data.is_null() == (bytes.length == 0)
}

pub fn tokens(tokens: native::Tokens) -> Vec<String> {
    // SAFETY: the caller's tokens outlive the call.
    let tokens = unsafe { std::slice::from_raw_parts(tokens.data, tokens.count as usize) };
    let text = |token: &Bytes| String::from_utf8(copied(*token)).unwrap();
    tokens.iter().map(text).collect()
}

extern "C" fn create(startup: *const native::Startup, out: *mut Created) -> Call {
    // SAFETY: the owner passes a complete startup.
    let startup = unsafe { &*startup };
    let id = startup.session_id.bytes;
    let script = world().scripts.get(&id).copied().unwrap_or_default();
    if let Some(code) = script.create_fails {
        return failure(code, b"refused", b"create refused");
    }
    let buffers = [
        startup.expected_release,
        startup.metadata_path.bytes,
        startup.home_path.bytes,
        startup.runtime_path.bytes,
        startup.diagnostics.log_path.value.bytes,
        startup.diagnostics.filter,
    ];
    if !buffers.into_iter().all(described) {
        return failure(
            native::INVALID_ARGUMENT,
            b"invalid_argument",
            b"an empty buffer is not null and zero",
        );
    }
    let path = |path: native::Path| (path.encoding, copied(path.bytes));
    let settings = startup.settings;
    let log = startup.diagnostics.log_path;
    let started = Started {
        generation: startup.generation,
        release: copied(startup.expected_release),
        metadata: path(startup.metadata_path),
        home: path(startup.home_path),
        runtime: path(startup.runtime_path),
        settings: (
            settings.escape_enabled,
            settings.escape_byte,
            settings.take_control_enabled,
            settings.take_control_byte,
        ),
        log: (log.present, log.value.encoding, copied(log.value.bytes)),
        filter: copied(startup.diagnostics.filter),
        client_bytes: startup.limits.client_bytes,
        thread: std::thread::current().name().map(str::to_owned),
    };
    let fake: &'static Fake = Box::leak(Box::new(Fake {
        script,
        started,
        state: Mutex::default(),
        changed: Condvar::new(),
        terminal: native::Terminal {
            generation: GENERATION,
            client_outcome: native::CLIENT_FAILED,
            retry: native::RETRY_PASSIVE,
            leave: native::LEAVE_CONFIRMED,
            attachment_detached: 1,
            connection_closed: 1,
            reserved: [0; 2],
            error: Error {
                origin: native::ORIGIN_DAEMON,
                reserved: 0,
                code: bytes_of(b"io_error"),
                message: bytes_of(b"connection reset"),
            },
        },
    }));
    fake.called("create");
    world().fakes.insert(id, fake);
    let handle = ptr::from_ref(fake).cast_mut();
    // SAFETY: the owner passes an output struct.
    unsafe {
        let out = &mut *out;
        out.instance = handle.cast();
        out.communication = handle.cast();
        out.control = handle.cast();
    }
    success()
}

/// Runs until shutdown, then leaves terminal evidence to drain.
extern "C" fn run(instance: *mut Instance, out: *mut RunReport) -> Call {
    let fake = fake(instance);
    if let Some(cleanup) = fake.script.run_fails {
        // SAFETY: the owner passes an output struct.
        unsafe { (*out).workers_cleanup = cleanup };
        return failure(native::INTERNAL_ERROR, b"internal_error", b"run failed");
    }
    let mut state = fake.state();
    while !state.shutdown {
        state = fake.changed.wait(state).unwrap();
    }
    state.queue.push_back(Item::Terminal);
    state.calls.push("run returned".into());
    success()
}

extern "C" fn destroy(instance: *mut Instance) -> Call {
    let fake = fake(instance);
    fake.called("destroy");
    busy(fake.script.destroy_fails)
}

extern "C" fn submit(communication: *mut Communication, request: *const native::Request) -> Call {
    let fake = fake(communication);
    // SAFETY: the caller passes a complete request for this call.
    let request = unsafe { &*request };
    // SAFETY (each arm): the tag names the active member.
    let args = match request.tag {
        native::OPEN => {
            let open = unsafe { request.args.open };
            format!(
                "mode {} geometry {}x{} required {:?} optional {:?}",
                open.mode,
                open.geometry.cols,
                open.geometry.rows,
                tokens(open.required),
                tokens(open.optional)
            )
        }
        native::INPUT => {
            let input = unsafe { request.args.input };
            let held = input.authority;
            format!(
                "authority {}/{}/{} bytes {:?}",
                held.generation,
                held.period,
                held.restoration_id,
                copied(input.bytes)
            )
        }
        native::RESIZE => {
            let resize = unsafe { request.args.resize };
            format!(
                "restoration {} geometry {}x{}",
                resize.authority.restoration_id, resize.geometry.cols, resize.geometry.rows
            )
        }
        native::ACQUIRE | native::YIELD => {
            format!("generation {}", unsafe { request.args.generation })
        }
        native::RETAKE => {
            let retake = unsafe { request.args.retake };
            format!("generation {} period {}", retake.generation, retake.period)
        }
        native::KILL => format!("required {}", unsafe { request.args.required }.count),
        _ => String::new(),
    };
    fake.called(format!(
        "submit tag {} id {} reserved {}: {args}",
        request.tag, request.request_id, request.reserved
    ));
    if fake.script.without_yield && request.tag > native::PULL_CLIPBOARD {
        return failure(
            native::UNSUPPORTED_OPERATION,
            b"unsupported_operation",
            b"unknown request",
        );
    }
    busy(fake.script.submit_fails)
}

extern "C" fn drain(communication: *mut Communication, out: *mut Drained) -> Call {
    let fake = fake(communication);
    fake.called("drain");
    if fake.script.drain_fails {
        return failure(native::INTERNAL_ERROR, b"internal_error", b"drain failed");
    }
    let mut state = fake.state();
    // SAFETY: the caller passes an output struct.
    let out = unsafe { &mut *out };
    match state.queue.pop_front() {
        Some(Item::Delivery(records)) => {
            state.delivered.push(records);
            let records = state.delivered.last().unwrap();
            out.kind = native::DELIVERY;
            out.delivery = ptr::from_ref(fake).cast_mut().cast();
            out.records = records.as_ptr();
            out.count = records.len() as u64;
        }
        Some(Item::Terminal) => {
            out.kind = native::TERMINAL;
            out.terminal = &fake.terminal;
        }
        None => out.kind = native::EMPTY,
    }
    success()
}

extern "C" fn release_delivery(delivery: *mut Delivery) -> Call {
    let fake = fake(delivery);
    fake.called("release_delivery");
    busy(fake.script.release_delivery_fails)
}

extern "C" fn shutdown(control: *mut Control) -> Call {
    let fake = fake(control);
    let mut state = fake.state();
    state.calls.push("shutdown".into());
    state.shutdown = true;
    fake.changed.notify_all();
    success()
}

extern "C" fn release_communication(communication: *mut Communication) -> Call {
    let fake = fake(communication);
    fake.called("release_communication");
    busy(fake.script.release_communication_fails)
}

extern "C" fn release_control(control: *mut Control) -> Call {
    let fake = fake(control);
    fake.called("release_control");
    busy(fake.script.release_control_fails)
}

extern "C" fn notification(communication: *mut Communication, out: *mut i32) -> Call {
    let fake = fake(communication);
    fake.called("notification");
    if fake.script.notification_fails {
        return failure(native::INTERNAL_ERROR, b"internal_error", b"no descriptor");
    }
    // SAFETY: the caller passes an output integer.
    unsafe { *out = 41 };
    success()
}

extern "C" fn snapshot(_: *mut Communication, _: *mut Metrics) -> Call {
    success()
}

pub static FAKE: Functions = Functions {
    create,
    run,
    destroy,
    submit,
    drain,
    release_delivery,
    shutdown,
    release_communication,
    release_control,
    notification,
    snapshot,
};

pub fn session(index: u8) -> SessionId {
    format!("e3bed000-0000-4000-8000-0000000000{index:02x}")
        .parse()
        .unwrap()
}

pub fn guid(id: &SessionId) -> [u8; 16] {
    id.as_str()
        .parse::<climon2_core::wire::Guid>()
        .unwrap()
        .bytes()
}

pub fn metadata(id: &SessionId) -> SessionMetadata {
    serde_json::from_value(serde_json::json!({
        "format_version": 1, "session_id": id.as_str(), "socket_path": "/tmp/s",
        "daemon_pid": 1, "daemon_start_time": 0, "command": "fake", "args": [],
        "cwd": "/", "depth": 1, "created_at": "2026-11-13T10:00:00.000Z",
        "climon2_version": "0.1.0"
    }))
    .unwrap()
}

/// What the test's reader copies from each record: its session, tag and
/// generation, and a display record's bytes, read before its release.
pub type Read = (String, u32, u64, Vec<u8>);

pub fn read(id: &SessionId, record: &Record) -> Vec<Read> {
    world().fakes[&guid(id)].called("read");
    let bytes = match record.tag {
        // SAFETY: the tag names the active member.
        native::DISPLAY => copied(unsafe { record.data.display }.bytes),
        _ => Vec::new(),
    };
    vec![(id.as_str().to_owned(), record.tag, record.generation, bytes)]
}

pub fn record(tag: u32) -> Record {
    // SAFETY: an all-zero record is a valid plain value.
    let mut record: Record = unsafe { std::mem::zeroed() };
    record.tag = tag;
    record.generation = GENERATION;
    record
}

pub fn display(bytes: &'static [u8]) -> Record {
    let mut record = record(native::DISPLAY);
    record.data.display = native::Display {
        authority: native::Barrier {
            period: 1,
            restoration_id: 1,
        },
        bytes: bytes_of(bytes),
    };
    record
}

/// One instance's owner thread in a climon2 home of its own.
pub struct Running {
    pub id: SessionId,
    pub home: tempfile::TempDir,
    pub owner: Owner,
    pub signals: Receiver<Signal<Read>>,
}

impl Running {
    pub fn fake(&self) -> &'static Fake {
        world().fakes[&guid(&self.id)]
    }

    pub fn signal(&self) -> Signal<Read> {
        give_up::received("an owner signal", &self.signals)
    }

    pub fn published(&self) -> (Local<Read>, Option<String>) {
        match self.signal() {
            Signal::Published(local, refused) => (local, refused),
            _ => panic!("the handles are published first"),
        }
    }

    pub fn stopped(&self) -> (Result<(), (String, Retry)>, Result<(), String>) {
        match self.signal() {
            Signal::Stopped(ran, workers) => (ran, workers.result()),
            _ => panic!("run's return is signalled next"),
        }
    }

    pub fn done(&self) -> Result<(), String> {
        match self.signal() {
            Signal::Done(destroyed) => destroyed,
            _ => panic!("the owner's end is signalled last"),
        }
    }
}

pub fn environment<'a>(home: &'a HomeLayout, runtime: &'a Path) -> Environment<'a> {
    Environment {
        home,
        runtime,
        escape: ControlKey::from_byte(0x1d).unwrap(),
        take_control: None,
        limits: climon2_core::config::Limits::default().library(),
        filter: "debug",
    }
}

pub fn layout(directory: &Path) -> HomeLayout {
    HomeLayout::resolve(Some(directory.as_os_str()), Path::new("/")).unwrap()
}

pub fn start(index: u8, role: Role, script: Script) -> Running {
    let id = session(index);
    world().scripts.insert(guid(&id), script);
    let home = tempfile::tempdir().unwrap();
    let layout = layout(home.path());
    let runtime = home.path().join("run");
    let startup = Startup::new(&environment(&layout, &runtime), &metadata(&id), GENERATION);
    let (tell, signals) = mpsc::channel();
    let tell = move |signal| {
        let _ = tell.send(signal);
    };
    let owner = owner::spawn(
        &FAKE,
        1 << 20,
        startup.unwrap(),
        id.clone(),
        role,
        read,
        tell,
    );
    Running {
        id,
        home,
        owner: owner.unwrap(),
        signals,
    }
}
