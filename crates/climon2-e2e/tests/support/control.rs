//! The control and display suites' vocabulary (#94): native constants from
//! the header, control requests, a real session whose application echoes
//! its raw input, and the records the native contract specifies. Expected
//! values are written here by hand from the header, the native contract and
//! the daemon wire reference.

use super::{Package, passive::*};
use climon2_test_term::Terminal;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const INPUT_ACCEPTED: u64 = 2;
pub const RESIZE_ACCEPTED: u64 = 3;
pub const ACQUIRED: u64 = 4;
pub const READY_RESULT: u64 = 5;
pub const FOCUS_RESULT: u64 = 10;
pub const GRANTED: u64 = 7;
pub const REVOKED: u64 = 8;
pub const RESTORATION_BEGIN: u64 = 9;
pub const DISPLAY: u64 = 10;
pub const RESTORATION_COMPLETE: u64 = 11;
pub const GEOMETRY: u64 = 13;
pub const ATTACH: u64 = 1;
pub const TAKE_CONTROL: u64 = 2;
pub const HAND_BACK: u64 = 3;
pub const SUCCESSOR: u64 = 4;
pub const TAKEOVER: u64 = 1;
pub const SESSION_ENDING: u64 = 2;
pub const INTERACTIVE: u64 = 2;

/// The latest and the earlier authority the host drained for an instance.
pub const CURRENT: (&str, &str) = ("$period", "$restoration");
pub const STALE: (&str, &str) = ("$stale_period", "$stale_restoration");

/// An interactive Open with public `id` at `cols` x `rows`, requiring core
/// and asking for titles and focus.
pub fn interactive(id: u64, cols: u64, rows: u64) -> Value {
    json!({
        "tag": "open",
        "request_id": id,
        "open": {
            "mode": INTERACTIVE,
            "geometry": [cols, rows],
            "required": ["daemon-wire-v1"],
            "optional": ["title-v1", "focus-v1"],
        },
    })
}

pub fn acquire(id: u64, generation: u64) -> Value {
    json!({ "tag": "acquire", "request_id": id, "generation": generation })
}

fn authority(generation: u64, (period, restoration): (&str, &str)) -> Value {
    json!([generation, period, restoration])
}

/// Input of the bytes `hex` under the instance's `which` authority.
pub fn input(id: u64, generation: u64, which: (&str, &str), hex: &str) -> Value {
    json!({
        "tag": "input",
        "request_id": id,
        "authority": authority(generation, which),
        "bytes": { "hex": hex },
    })
}

pub fn resize(id: u64, generation: u64, which: (&str, &str), cols: u64, rows: u64) -> Value {
    json!({
        "tag": "resize",
        "request_id": id,
        "authority": authority(generation, which),
        "geometry": [cols, rows],
    })
}

pub fn ready(id: u64, generation: u64, which: (&str, &str)) -> Value {
    json!({ "tag": "ready", "request_id": id, "authority": authority(generation, which) })
}

pub fn focus(id: u64, generation: u64, which: (&str, &str), value: u64) -> Value {
    json!({
        "tag": "focus",
        "request_id": id,
        "authority": authority(generation, which),
        "value": value,
    })
}

/// A real session whose application enables focus reporting, prints
/// `ECHO-READY`, then writes back every raw input byte unchanged until its
/// input contains `END`, and exits 0 once the `end` file exists.
pub struct Session {
    pub terminal: Terminal,
    pub id: String,
    /// The session daemon's process.
    pub pid: u32,
    metadata: PathBuf,
    socket: PathBuf,
    end: PathBuf,
}

impl Session {
    pub fn start(package: &Package, root: &Path) -> Self {
        Self::running(package, root, &["echo-until", "END"], &[], &[])
    }

    /// A session whose application only waits for the `end` file after
    /// `ECHO-READY`, whoever controls it.
    pub fn idle(package: &Package, root: &Path) -> Self {
        Self::running(package, root, &[], &[], &[])
    }

    /// An idle session whose daemon withholds `family` from its hello, by
    /// the test hook `CLIMON2_DAEMON_WITHHOLD` (ADR 0019): a test build's
    /// daemon only.
    pub fn withholding(package: &Package, root: &Path, family: &str) -> Self {
        Self::running(
            package,
            root,
            &[],
            &[],
            &[("CLIMON2_DAEMON_WITHHOLD", family.as_ref())],
        )
    }

    /// A session whose application only waits for the `end` file after
    /// `ECHO-READY`, then follows `then` (#96): for example `exit 143`,
    /// `kill-self TERM` or `await-file` of a file never created.
    pub fn ending(package: &Package, root: &Path, then: &[&str]) -> Self {
        Self::running(package, root, &[], then, &[])
    }

    /// An idle session whose daemon's status clock is the test hook
    /// `CLIMON2_DAEMON_CLOCK`, set to `clock`'s milliseconds before start
    /// (#95).
    pub fn clocked(package: &Package, root: &Path, clock: &Path) -> Self {
        Self::running(
            package,
            root,
            &[],
            &[],
            &[("CLIMON2_DAEMON_CLOCK", clock.as_ref())],
        )
    }

    /// A clocked idle session (see [`Session::clocked`]) whose application
    /// prints `text` once the `go` file exists (#98).
    pub fn clocked_printing(
        package: &Package,
        root: &Path,
        clock: &Path,
        go: &Path,
        text: &str,
    ) -> Self {
        let go = go.to_str().unwrap();
        Self::running(
            package,
            root,
            &["await-file", go, "print", text],
            &[],
            &[("CLIMON2_DAEMON_CLOCK", clock.as_ref())],
        )
    }

    /// A clocked session (see [`Session::clocked`]) whose application,
    /// after `ECHO-READY`, waits for the `work` file and then prints `MORE`,
    /// new agent work for the status heuristic (#102).
    pub fn clocked_working(package: &Package, root: &Path, clock: &Path, work: &Path) -> Self {
        Self::clocked_printing(package, root, clock, work, "MORE")
    }

    fn running(
        package: &Package,
        root: &Path,
        before: &[&str],
        then: &[&str],
        hooks: &[(&str, &std::ffi::OsStr)],
    ) -> Self {
        let end = root.join("end");
        let mut command = package.command("c2");
        for (name, value) in hooks {
            command.env(name, value);
        }
        command.args(["exec", "climon2-fixture", "raw", "print", "\x1b[?1004h"]);
        command.args(["print", "ECHO-READY"]);
        command.args(before);
        command.arg("await-file");
        command.arg(&end);
        command.args(then);
        let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
        terminal.wait_for_text("ECHO-READY").unwrap();
        let metadata = package.metadata();
        let id = metadata.session_id.to_string();
        Self {
            terminal,
            metadata: package
                .isolation
                .climon2_home()
                .join("sessions")
                .join(format!("{id}.pty")),
            socket: PathBuf::from(metadata.socket_path.as_str()),
            pid: metadata.daemon_pid,
            id,
            end,
        }
    }

    /// An idle session, detached by its client's escape prefix once its
    /// application answered typed input. `ECHO-READY` alone does not show
    /// that the client takes keys: it can be part of the restoration, and
    /// the client drops keys typed before that ends, a detach among them
    /// (#2154).
    pub fn detached(package: &Package, root: &Path) -> Self {
        let answering = ["await-input", "PROBE", "print", "TAKES-KEYS"];
        let mut session = Self::running(package, root, &answering, &[], &[]);
        super::type_until(&mut session.terminal, "PROBE", "TAKES-KEYS");
        super::detach(&mut session.terminal, &session.id);
        session
    }

    /// Startup overrides naming this session.
    pub fn startup(&self, package: &Package, generation: u64) -> Value {
        let path = |path: &Path| json!({ "bytes": path.to_str().unwrap() });
        json!({
            "session_id": self.id.replace('-', ""),
            "generation": generation,
            "metadata_path": path(&self.metadata),
            "home_path": path(&package.isolation.climon2_home()),
            "runtime_path": path(self.socket.parent().unwrap()),
        })
    }

    pub fn socket(&self) -> &str {
        self.socket.to_str().unwrap()
    }

    /// Whether the daemon's cleanup removed the session's metadata and
    /// socket (#96).
    pub fn cleaned_up(&self) -> bool {
        !self.metadata.exists() && !self.socket.exists()
    }

    /// Lets the application exit 0 once its input held `END`.
    pub fn end(&self) {
        fs::write(&self.end, b"").unwrap();
    }

    /// The file whose creation lets the application exit, for a `touch`
    /// step.
    pub fn end_path(&self) -> &str {
        self.end.to_str().unwrap()
    }
}

/// A record's active presentation member, after its header.
pub fn presented(record: &Value, tag: u64, generation: u64) -> &Value {
    assert_header(record, tag, generation);
    &record["presentation"]
}

/// `[period, restoration_id]` of a presentation record or authority result.
pub fn ids(value: &Value) -> [u64; 2] {
    [
        value["period"].as_u64().unwrap(),
        value["restoration_id"].as_u64().unwrap(),
    ]
}

/// A successful Response to `id` carrying `result_tag`: its result.
pub fn assert_ok(record: &Value, generation: u64, id: u64, result_tag: u64) -> &Value {
    let response = assert_response(record, generation, id, OK);
    assert_eq!(response["result_tag"], result_tag, "{record:#}");
    assert_eq!(response["error"], no_error(), "{record:#}");
    &response["result"]
}

/// An Acquire or Ready result: whether it changed, and the authority.
pub fn assert_authority(result: &Value, changed: u64, authority: [u64; 2]) {
    assert_eq!(result["changed"], changed, "{result:#}");
    assert_eq!(
        result["reserved"],
        json!([0, 0, 0, 0, 0, 0, 0]),
        "{result:#}"
    );
    assert_eq!(ids(result), authority, "{result:#}");
}

/// The records of `tag` among `records`.
pub fn tagged(records: &[Value], tag: u64) -> Vec<&Value> {
    records
        .iter()
        .filter(|record| record["tag"] == tag)
        .collect()
}

/// The Response to `id` among `records`.
pub fn answer(records: &[Value], id: u64) -> &Value {
    records
        .iter()
        .find(|record| record["response"]["request_id"] == id)
        .unwrap_or_else(|| panic!("no Response to {id}: {records:#?}"))
}

/// The Display bytes among `records`, as hex, after checking each names
/// `authority`.
pub fn display(records: &[Value], generation: u64, authority: [u64; 2]) -> String {
    tagged(records, DISPLAY)
        .into_iter()
        .map(|record| {
            let display = presented(record, DISPLAY, generation);
            assert_eq!(ids(display), authority, "{record:#}");
            display["bytes"].as_str().unwrap().to_owned()
        })
        .collect()
}

/// Terminal evidence of an instance that shut down after a confirmed Leave
/// of its attachment.
pub fn assert_detached(terminal: &Value, generation: u64) {
    assert_eq!(terminal["generation"], generation, "{terminal:#}");
    assert_eq!(terminal["client_outcome"], CLIENT_STOPPED, "{terminal:#}");
    assert_eq!(terminal["retry"], RETRY_NONE, "{terminal:#}");
    assert_eq!(terminal["leave"], LEAVE_CONFIRMED, "{terminal:#}");
    assert_eq!(terminal["attachment_detached"], 1, "{terminal:#}");
    assert_eq!(terminal["connection_closed"], 1, "{terminal:#}");
    assert_eq!(terminal["error"], no_error(), "{terminal:#}");
}

/// The presentation records from a grant through its Restoration complete,
/// whatever Responses or metadata interleave: Control granted for `reason`
/// at `geometry`, its Restoration begin at the same authority and geometry,
/// Display chunks of that authority, and the matching complete. The
/// authority, nonzero.
pub fn assert_restored(
    records: &[Value],
    generation: u64,
    reason: u64,
    geometry: [u64; 2],
) -> [u64; 2] {
    let presented_only: Vec<&Value> = records
        .iter()
        .filter(|record| {
            let tag = record["tag"].as_u64().unwrap();
            (GRANTED..=GEOMETRY).contains(&tag) && tag != FINAL
        })
        .collect();
    let granted = presented(presented_only[0], GRANTED, generation);
    let authority = ids(granted);
    assert!(authority.iter().all(|id| *id > 0), "{granted:#}");
    assert_eq!(granted["geometry"], json!(geometry), "{granted:#}");
    assert_eq!(granted["reason"], reason, "{granted:#}");
    assert_eq!(granted["reserved"], 0, "{granted:#}");
    let begin = presented(presented_only[1], RESTORATION_BEGIN, generation);
    assert_eq!(ids(begin), authority, "{begin:#}");
    assert_eq!(begin["geometry"], json!(geometry), "{begin:#}");
    let complete = presented_only
        .iter()
        .position(|record| record["tag"] == RESTORATION_COMPLETE)
        .unwrap();
    for chunk in &presented_only[2..complete] {
        let display = presented(chunk, DISPLAY, generation);
        assert_eq!(ids(display), authority, "{chunk:#}");
        assert!(!display["bytes"].as_str().unwrap().is_empty());
    }
    assert_eq!(
        ids(presented(
            presented_only[complete],
            RESTORATION_COMPLETE,
            generation
        )),
        authority
    );
    authority
}

/// The report of the step `steps` labels `label` with `"as"`, a member the
/// host ignores.
pub fn labelled<'a>(report: &'a Value, steps: &[Value], label: &str) -> &'a Value {
    let index = steps
        .iter()
        .position(|step| step["as"] == label)
        .unwrap_or_else(|| panic!("no step labelled {label}"));
    &report["steps"][index]
}

/// The records the step `steps` labels `label` drained.
pub fn drained(report: &Value, steps: &[Value], label: &str) -> Vec<Value> {
    labelled(report, steps, label)["records"]
        .as_array()
        .unwrap()
        .clone()
}

/// The tags of `records`.
pub fn tags(records: &[Value]) -> Vec<u64> {
    records
        .iter()
        .map(|record| record["tag"].as_u64().unwrap())
        .collect()
}

// The fake daemon's attach, shared by the control (#94) and limits (#99)
// fault suites.

/// What the fake daemon advertises: the real one's families, focus too.
pub const ADVERTISED: [&str; 8] = [
    "attach",
    "kill",
    "state-v1",
    "client-startup-v1",
    "daemon-wire-v1",
    "monitor-v1",
    "title-v1",
    "focus-v1",
];
/// What an interactive Open of `interactive` selects from it.
pub const ATTACHED: [&str; 3] = ["daemon-wire-v1", "title-v1", "focus-v1"];
pub const PERIOD: u64 = 2;

pub fn counter(value: u64) -> String {
    value.to_string()
}

pub fn granted(period: u64, restoration: u64, reason: &str) -> Value {
    send(
        0x46,
        json!({
            "period": counter(period),
            "restoration_id": counter(restoration),
            "geometry": { "cols": 80, "rows": 24 },
            "reason": reason,
        }),
    )
}

pub fn begin(period: u64, restoration: u64) -> Value {
    send(
        0x48,
        json!({
            "period": counter(period),
            "restoration_id": counter(restoration),
            "geometry": { "cols": 80, "rows": 24 },
            "last_screen": false,
        }),
    )
}

pub fn complete(period: u64, restoration: u64) -> Value {
    send(
        0x4a,
        json!({ "period": counter(period), "restoration_id": counter(restoration) }),
    )
}

pub fn revoked(period: u64, restoration: u64, reason: &str) -> Value {
    send(
        0x47,
        json!({
            "period": counter(period),
            "restoration_id": counter(restoration),
            "reason": reason,
        }),
    )
}

pub fn geometry(period: u64, cols: u64, rows: u64) -> Value {
    send(
        0x4b,
        json!({ "period": counter(period), "geometry": { "cols": cols, "rows": rows } }),
    )
}

/// A binary Display: two big-endian counters, then the bytes `hex`.
pub fn shown(period: u64, restoration: u64, hex: &str) -> Value {
    json!({ "send": { "type": 0x49, "hex": format!("{period:016x}{restoration:016x}{hex}") } })
}

/// The fake daemon's Response to the latest request of `kind`.
pub fn answered(kind: &str, outcome: &str, result: Value, error: Value) -> Value {
    response(&format!("${kind}"), outcome, result, error)
}

/// An attach as a real daemon sends it: Response, Initial metadata, then the
/// grant of period 2, restoration 2 at 80x24, its restoration with the
/// Display `41`, and the complete.
pub fn attach_records(selected: &[&str]) -> Vec<Value> {
    vec![
        opened(selected),
        initial(json!("t")),
        granted(PERIOD, 2, "attach"),
        begin(PERIOD, 2),
        shown(PERIOD, 2, "41"),
        complete(PERIOD, 2),
    ]
}

/// A fake daemon that attaches with `ATTACHED`, answers a Leave detaching,
/// and does `then` after each request of the kinds it names.
pub fn attached_peer(then: Value) -> Value {
    let mut peer = json!({
        "hello": { "json": { "capabilities": ADVERTISED } },
        "open": attach_records(&ATTACHED),
        "leave": [leave_answer("ok", true, Value::Null)],
    });
    for (kind, actions) in then.as_object().unwrap() {
        peer[kind] = actions.clone();
    }
    peer
}

/// One instance's steps: create against `peer` with `startup`, Open
/// interactively, run, and drain through the attach's Restoration complete
/// (labelled `attached-<name>`), then `then`.
pub fn attached(name: &str, peer: Value, startup: Value, then: &[Value]) -> Vec<Value> {
    let mut steps = vec![
        json!({ "do": "create", "peer": peer, "startup": startup }),
        json!({ "do": "submit", "request": interactive(1, 80, 24) }),
        json!({ "do": "run" }),
        json!({ "do": "drain", "until": { "tag": RESTORATION_COMPLETE },
                "as": format!("attached-{name}") }),
    ];
    steps.extend(then.iter().cloned());
    steps
        .into_iter()
        .map(|mut step| {
            step["instance"] = json!(name);
            step
        })
        .collect()
}

/// Where each instance's `finish` step is, by name, as steps are added.
#[derive(Default)]
pub struct Plan {
    pub steps: Vec<Value>,
    pub finishes: Vec<(String, usize)>,
}

impl Plan {
    pub fn new() -> Self {
        Self {
            steps: Vec::new(),
            finishes: Vec::new(),
        }
    }

    /// Adds an instance's steps, then its `finish`.
    pub fn add(&mut self, name: &str, steps: Vec<Value>) {
        self.steps.extend(steps);
        self.finishes.push((name.to_owned(), self.steps.len()));
        self.steps.push(json!({ "do": "finish", "instance": name }));
    }

    pub fn run(self, package: &Package) -> (Value, Vec<(String, usize)>) {
        let root = root(package);
        (script(package, &root, json!(self.steps)), self.finishes)
    }
}
