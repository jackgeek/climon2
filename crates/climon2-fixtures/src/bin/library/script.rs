//! Scripted Library-layer scenarios (#93): instances, each against a real
//! session daemon (startup overrides name its metadata and session) or a
//! fake daemon peer, driven step by step so each test states its own
//! sequence. Every wait is bounded, every call is on the timeline with its
//! thread, and every library object is in the ownership ledger.
//!
//! `climon2-library-host <home> <version> script <json>`, where the JSON has
//! `root`, `steps` and, optionally, `releases`, the other versions the host
//! loads through the same loader (#97), and `"sigpipe": "default"`: the host then
//! lets `SIGPIPE` terminate it, as in a C embedder that never ignored it,
//! where Rust hosts otherwise ignore it. A step is an object with `do` and an optional
//! `instance` (default `"a"`):
//! - `create`, with `startup` overrides and an optional fake `peer` script
//!   (see `peer`), on the instance's own owner thread, through the table of
//!   its `release` (default: the release the host was asked for; see
//!   `releases` below), which every later step of the instance uses;
//! - `submit`, with a `request` (see `requests`) in caller memory scrambled
//!   and unmapped as soon as `submit` returns, or a null one; in it, the
//!   strings `"$period"` and `"$restoration"` are the instance's latest
//!   authority drained so far (from Control granted, Restoration begin, or
//!   an Acquire or Ready result), and `"$stale_period"` and
//!   `"$stale_restoration"` the one before it (#94);
//! - `run`, on the owner thread; `wait_run` for its report, with
//!   `passing_ms` letting that many milliseconds pass on the library's clock
//!   at each look until it comes, for a limit that alone can end the run and
//!   that nothing shows the library has set (#2167);
//! - `library_clock`: stand the library's hook clock still `to_ms` past its
//!   origin and wait, bounded, until the instance's log at `kept_in`, if
//!   named, says it kept a deadline at that time: whether it did; false at
//!   once in a host whose library has no such clock (#2167);
//! - `drain`, `until` `{"records": n}`, `{"tag": t}` (with `"count": n`,
//!   `n` records of that tag), `{"response": id}`,
//!   `{"display": hex}` (the Display bytes drained in this step contain
//!   them), `{"all": [until, ...]}` or `"terminal"` (default: once),
//!   releasing each delivery unless `keep`, and stopping at the first failed
//!   drain or at terminal evidence, after which nothing more can come;
//! - `observe` and `release` the deliveries kept so far;
//! - `snapshot`, `notification`, `shutdown`; `await_snapshot` until its
//!   `gauge` reaches `value`;
//! - `touch` a `path`; `probe` a `socket`'s hello `state`; `signal` a
//!   real daemon's `pid` to `stop`, `continue` or `kill` (#96); `clock`: set
//!   a real daemon's controllable status clock (`CLIMON2_DAEMON_CLOCK`) at
//!   `path` to `value` milliseconds and wait, up to 30 s, until the daemon
//!   writes the value to its `.ack` sibling, once the turn that read it has
//!   queued its records (#95); `await_file`: wait, up to 30 s, until the
//!   test creates `path`, so later steps follow what the test does outside
//!   the host, such as attaching an ordinary client (#102);
//! - `await_peer` until it received `frames` frames;
//! - `limit_descriptors` so that exactly `free` more descriptors can be
//!   created in the host, until `restore_descriptors` (#99);
//! - `destroy` on the owner thread, ahead of `finish` (#96);
//! - `finish`: run's report, drains to terminal evidence, handle releases,
//!   destroy and join.
//!
//! Each step reports its calls. How long a call took is not reported: a
//! bound on it holds only in real time, which this suite does not keep.
//! Instead each `submit`, `drain`, `release_delivery` and `snapshot` step's
//! call is marked as called and as returned for the release-timing suite
//! ([`timed`]), which holds LIB-05's promptness on them (#1820).

use super::{
    abi::{Api, Drain, Handles},
    clock,
    peer::Peer,
    probe, requests,
    scenarios::{Owner, Setup, attempts, create, wait},
    startup::{self, Arena},
};
use climon2_core::{
    native,
    protocol::{self, HelloRequest},
};
use climon2_test_net::release_timing;
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap, fs, ops::ControlFlow, os::unix::net::UnixStream, path::Path,
    sync::mpsc::Receiver,
};

struct Instance {
    /// The table of the release the instance was created through.
    api: Api,
    owner: Option<Owner>,
    handles: Option<Handles>,
    run: Option<Receiver<(Value, Value)>>,
    report: Option<Value>,
    kept: Vec<Drain>,
    peer: Option<Peer>,
    /// Each distinct `[period, restoration_id]` drained, in order.
    authorities: Vec<[u64; 2]>,
}

struct World<'a> {
    setup: &'a Setup,
    instances: BTreeMap<String, Instance>,
    /// The descriptor limit before `limit_descriptors`, until restored.
    descriptors: Option<libc::rlimit>,
}

pub fn script(setup: &Setup) -> Value {
    if setup.input["sigpipe"] == "default" {
        // SAFETY: the host is still single-threaded here.
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    }
    let mut world = World {
        setup,
        instances: BTreeMap::new(),
        descriptors: None,
    };
    let steps = setup.input["steps"].as_array().expect("steps");
    let reports: Vec<Value> = steps.iter().map(|step| world.step(step)).collect();
    let api = setup.api;
    let peers: Map<String, Value> = world
        .instances
        .into_iter()
        .filter_map(|(name, instance)| instance.peer.map(|peer| (name, peer.report())))
        .collect();
    json!({
        "steps": reports,
        "peers": peers,
        "timeline": api.timeline.report(),
        "ledger": api.ledger.report(),
    })
}

impl World<'_> {
    fn step(&mut self, step: &Value) -> Value {
        let name = step["instance"].as_str().unwrap_or("a").to_owned();
        let action = step["do"].as_str().expect("a step's action");
        match action {
            "create" => return self.create(&name, step),
            "touch" => return touch(step),
            "signal" => return signal(step),
            "clock" => return daemon_clock(step),
            "library_clock" => return library_clock(step),
            "await_file" => return await_file(step),
            "probe" => return hello_state(Path::new(step["socket"].as_str().expect("a socket"))),
            "limit_descriptors" => {
                let free = step["free"].as_u64().expect("a count") as usize;
                self.descriptors = Some(probe::limit_descriptors(free));
                return json!("limited");
            }
            "restore_descriptors" => {
                probe::restore_descriptors(self.descriptors.take().expect("a limit"));
                return json!("restored");
            }
            _ => {}
        }
        let instance = self.instances.get_mut(&name).expect("a created instance");
        let api = instance.api;
        match action {
            "submit" => submit(api, instance, &step["request"]),
            "run" => {
                let handles = handles(instance);
                instance.run = Some(owner(instance).start(move || api.run(handles)));
                json!("started")
            }
            "wait_run" => {
                if let Some(millis) = step["passing_ms"].as_u64() {
                    pass_until_run(instance, millis);
                }
                wait_run(instance)
            }
            "drain" => drain(api, instance, step),
            "observe" => Value::Array(instance.kept.iter().map(Drain::observe_again).collect()),
            "release" => release(api, instance),
            "snapshot" => {
                let (call, output) = timed("snapshot", || api.snapshot(handles(instance)));
                json!({ "call": call, "output": output })
            }
            "await_snapshot" => await_snapshot(api, instance, step),
            "notification" => json!(api.notification(handles(instance)).0),
            "shutdown" => api.shutdown(handles(instance)),
            "await_peer" => await_peer(instance, step),
            "destroy" => {
                let handles = handles(instance);
                owner(instance).call(move || api.destroy(handles))
            }
            "finish" => finish(api, instance),
            _ => panic!("unknown step {action}"),
        }
    }

    fn create(&mut self, name: &str, step: &Value) -> Value {
        let setup = self.setup.of(step["release"].as_str());
        let mut overrides = match &step["startup"] {
            Value::Null => json!({}),
            startup => startup.clone(),
        };
        let peer = step.get("peer").map(|script| {
            let root = Path::new(self.setup.input["root"].as_str().expect("a root"));
            Peer::start(root, name, &setup.release, script)
        });
        if let Some(peer) = &peer {
            let path = json!({ "bytes": peer.metadata.to_str().expect("a UTF-8 path") });
            let fake = json!({ "session_id": peer.session, "metadata_path": path });
            overrides = startup::merged(&fake, &overrides);
        }
        let owner = Owner::spawn(&format!("owner-{name}"));
        let (report, handles) = create(&setup, &owner, &overrides);
        self.instances.insert(
            name.to_owned(),
            Instance {
                api: setup.api,
                owner: Some(owner),
                handles,
                run: None,
                report: None,
                kept: Vec::new(),
                peer,
                authorities: Vec::new(),
            },
        );
        report
    }
}

/// `call`, marked for the release-timing suite as `library <name> called`
/// before it and `library <name> returned` after it.
fn timed<T>(name: &str, call: impl FnOnce() -> T) -> T {
    release_timing::mark(&format!("library {name} called"));
    let returned = call();
    release_timing::mark(&format!("library {name} returned"));
    returned
}

fn handles(instance: &Instance) -> Handles {
    instance.handles.expect("the instance was created")
}

fn owner(instance: &Instance) -> &Owner {
    instance
        .owner
        .as_ref()
        .expect("the owner thread is not joined yet")
}

/// Submits `request` from caller memory, or a null request for `null`.
fn submit(api: Api, instance: &Instance, request: &Value) -> Value {
    let mut arena = Arena::new();
    let built = if request.is_null() {
        std::ptr::null()
    } else {
        requests::build(&mut arena, &substituted(instance, request))
    };
    let call = timed("submit", || api.submit(handles(instance), built));
    arena.scramble_and_unmap();
    call
}

/// `request` with the instance's drained authorities in place of
/// `"$period"`, `"$restoration"`, `"$stale_period"` and
/// `"$stale_restoration"`.
fn substituted(instance: &Instance, request: &Value) -> Value {
    let back = |by: usize| {
        let count = instance.authorities.len();
        let index = count.checked_sub(by).unwrap_or_else(|| {
            panic!(
                "{by} drained authorities needed: {:?}",
                instance.authorities
            )
        });
        instance.authorities[index]
    };
    match request {
        Value::String(text) => match text.as_str() {
            "$period" => json!(back(1)[0]),
            "$restoration" => json!(back(1)[1]),
            "$stale_period" => json!(back(2)[0]),
            "$stale_restoration" => json!(back(2)[1]),
            _ => request.clone(),
        },
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| substituted(instance, item))
                .collect(),
        ),
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(key, member)| (key.clone(), substituted(instance, member)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The authority a drained record gives its role, if any.
fn authority(record: &Value) -> Option<[u64; 2]> {
    let tag = record["tag"].as_u64()? as u32;
    let source = match tag {
        native::GRANTED | native::RESTORATION_BEGIN => &record["presentation"],
        native::RESPONSE => &record["response"]["result"],
        _ => return None,
    };
    Some([
        source["period"].as_u64()?,
        source["restoration_id"].as_u64()?,
    ])
}

fn track(instance: &mut Instance, records: &[Value]) {
    for found in records.iter().filter_map(authority) {
        if instance.authorities.last() != Some(&found) {
            instance.authorities.push(found);
        }
    }
}

/// The Display bytes among `records`, as hex.
fn displayed(records: &[Value]) -> String {
    records
        .iter()
        .filter(|record| record["tag"] == native::DISPLAY)
        .filter_map(|record| record["presentation"]["bytes"].as_str())
        .collect()
}

/// Lets `millis` more pass on the library's clock at each look, bounded,
/// until `run` has returned.
fn pass_until_run(instance: &mut Instance, millis: u64) {
    let Some(run) = instance.run.take() else {
        return;
    };
    let ended = climon2_fixtures::poll_for(|| {
        clock::pass(millis);
        run.try_recv().ok()
    });
    let (call, report) = ended.expect("run returns once its limit has passed");
    instance.report = Some(json!({ "call": call, "report": report }));
}

fn wait_run(instance: &mut Instance) -> Value {
    if let Some(run) = instance.run.take() {
        let (call, report) = wait(&run);
        instance.report = Some(json!({ "call": call, "report": report }));
    }
    instance.report.clone().unwrap_or(Value::Null)
}

/// Whether the drains so far meet `until`: terminal evidence, `records`
/// records, `count` records (default one) of `tag`, or, by default, one
/// drain.
fn met(until: &Value, drains: &[Value], records: &[Value], terminal: bool) -> bool {
    if until == "terminal" {
        return terminal;
    }
    if let Some(all) = until["all"].as_array() {
        return all
            .iter()
            .all(|until| met(until, drains, records, terminal));
    }
    if let Some(count) = until["records"].as_u64() {
        return records.len() as u64 >= count;
    }
    if let Some(tag) = until["tag"].as_u64() {
        let count = until["count"].as_u64().unwrap_or(1);
        let tagged = records.iter().filter(|record| record["tag"] == tag);
        return tagged.count() as u64 >= count;
    }
    if let Some(id) = until["response"].as_u64() {
        return records
            .iter()
            .any(|record| record["response"]["request_id"] == id);
    }
    if let Some(hex) = until["display"].as_str() {
        return displayed(records).contains(hex);
    }
    !drains.is_empty()
}

/// Drains until `until` is met or the stream ends, waiting on the
/// descriptor while nothing is ready, bounded; each delivery is released
/// unless `keep`.
fn drain(api: Api, instance: &mut Instance, step: &Value) -> Value {
    let handles = handles(instance);
    let descriptor = api.notification(handles).1;
    let keep = step["keep"].as_bool().unwrap_or(false);
    let (mut drains, mut records, mut terminal) = (Vec::new(), Vec::new(), false);
    climon2_fixtures::step_until_done(descriptor, || {
        if terminal || met(&step["until"], &drains, &records, terminal) {
            return ControlFlow::Break(());
        }
        let (call, drained) = timed("drain", || api.drain(handles));
        let ok = call["code"] == native::SUCCESS;
        if let Some(found) = drained.observed["records"].as_array() {
            track(instance, found);
            records.extend(found.iter().cloned());
        }
        terminal |= drained.kind == native::TERMINAL;
        let mut entry = json!({ "call": call, "drained": drained.observed.clone() });
        match drained.delivery {
            Some(delivery) if !keep => {
                let (released, ()) = timed("release", || {
                    attempts(|| (api.release_delivery(delivery), ()))
                });
                entry["release"] = json!({ "calls": released });
            }
            Some(_) => instance.kept.push(drained),
            None => {}
        }
        drains.push(entry);
        if !ok {
            return ControlFlow::Break(());
        }
        let waits = drained_nothing(&drains) && !met(&step["until"], &drains, &records, terminal);
        ControlFlow::Continue(waits)
    });
    json!({ "drains": drains, "records": records, "terminal": terminal })
}

fn drained_nothing(drains: &[Value]) -> bool {
    drains
        .last()
        .is_some_and(|last| last["drained"]["kind"] == native::EMPTY)
}

fn release(api: Api, instance: &mut Instance) -> Value {
    let released: Vec<Value> = instance
        .kept
        .drain(..)
        .filter_map(|drain| drain.delivery)
        .map(|delivery| timed("release", || api.release_delivery(delivery)))
        .collect();
    Value::Array(released)
}

/// Snapshots until `gauge` reaches `value`, bounded: the last snapshot.
fn await_snapshot(api: Api, instance: &Instance, step: &Value) -> Value {
    let gauge = step["gauge"].as_str().expect("a gauge");
    climon2_fixtures::until(|gave_up| {
        let (call, output) = api.snapshot(handles(instance));
        (output[gauge] == step["value"] || gave_up)
            .then(|| json!({ "call": call, "output": output }))
    })
}

fn touch(step: &Value) -> Value {
    let path = step["path"].as_str().expect("a path");
    fs::write(path, b"").expect("the trigger file is written");
    json!("touched")
}

/// Whether `path` appeared before give-up code gave up: the test made it
/// once what the following steps wait for happened outside the host.
fn await_file(step: &Value) -> Value {
    let path = Path::new(step["path"].as_str().expect("a path"));
    json!(climon2_fixtures::poll_for(|| path.exists().then_some(())).is_some())
}

/// Stops, resumes or kills a process, such as a real session daemon.
fn signal(step: &Value) -> Value {
    let pid = step["pid"].as_i64().expect("a pid") as libc::pid_t;
    let signal = match step["signal"].as_str() {
        Some("stop") => libc::SIGSTOP,
        Some("continue") => libc::SIGCONT,
        Some("kill") => libc::SIGKILL,
        other => panic!("unknown signal {other:?}"),
    };
    // SAFETY: kill has no memory-safety preconditions.
    let sent = unsafe { libc::kill(pid, signal) } == 0;
    assert!(sent, "signal {pid}: {}", std::io::Error::last_os_error());
    json!("signalled")
}

/// Sets the controllable clock and waits for the daemon's acknowledgement:
/// whether it came.
fn daemon_clock(step: &Value) -> Value {
    let path = step["path"].as_str().expect("a clock path");
    let value = step["value"].as_u64().expect("milliseconds").to_string();
    let staged = format!("{path}.staged");
    fs::write(&staged, &value).expect("the clock value is written");
    fs::rename(&staged, path).expect("the clock value is published");
    let acknowledged = format!("{path}.ack");
    // A daemon turn under the gate's parallel load can take seconds.
    let acknowledge = || fs::read_to_string(&acknowledged).unwrap_or_default() == value;
    json!(climon2_fixtures::poll_for(|| acknowledge().then_some(())).is_some())
}

/// Stands the library's clock still and waits for the log's word that a
/// deadline was looked at then and kept: whether it came.
fn library_clock(step: &Value) -> Value {
    let millis = step["to_ms"].as_u64().expect("milliseconds");
    if !clock::set(millis) {
        return json!(false);
    }
    let Some(log) = step["kept_in"].as_str() else {
        return json!(true);
    };
    let kept = format!("deadline kept at {millis} ms on a clock standing still");
    let said = || fs::read_to_string(log).is_ok_and(|log| log.contains(&kept));
    json!(climon2_fixtures::poll_for(|| said().then_some(())).is_some())
}

fn await_peer(instance: &Instance, step: &Value) -> Value {
    let count = step["frames"].as_u64().expect("a frame count") as usize;
    let peer = instance.peer.as_ref().expect("a fake peer");
    json!(peer.await_frames(count))
}

/// The session's hello `state`, as `c2 list` reads it.
fn hello_state(socket: &Path) -> Value {
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return json!({ "error": "connect" });
    };
    climon2_fixtures::limit_reads(&stream);
    let hello = HelloRequest {
        protocol: protocol::PROTOCOL_VERSION,
    }
    .to_frame()
    .expect("a hello frame");
    protocol::write_frame(&mut stream, &hello).expect("hello is sent");
    let reply = protocol::read_frame(&mut stream).expect("a hello reply");
    let body: Value = serde_json::from_slice(reply.body()).expect("a JSON reply");
    json!({ "state": body["state"], "capabilities": body["capabilities"] })
}

/// Waits for run, drains to terminal evidence, releases both handles,
/// destroys the instance and joins its owner thread.
fn finish(api: Api, instance: &mut Instance) -> Value {
    let handles = handles(instance);
    let drained = drain(api, instance, &json!({ "until": "terminal" }));
    let run = wait_run(instance);
    let released = release(api, instance);
    let release_communication = api.release_communication(handles);
    let release_control = api.release_control(handles);
    let destroy = owner(instance).call(move || api.destroy(handles));
    let joined = instance.owner.take().is_some_and(Owner::join);
    json!({
        "drained": drained,
        "run": run,
        "released": released,
        "release_communication": release_communication,
        "release_control": release_control,
        "destroy": destroy,
        "joined": joined,
    })
}
