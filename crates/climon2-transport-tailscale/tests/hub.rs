//! The hub end over pipes, with no host's code: a provider stand-in plays
//! `tailscale` 1.104.2, and the plugin's clock is the test's.
#[path = "../../climon2-plugin-base/tests/checks/served.rs"]
mod served;

use climon2_plugin_base::{Ask, Event, Next, Run, RunEnd, Session, Stream};
use climon2_provider_stand_in::{Program, ProviderStandIn, Script};
use climon2_transport_tailscale::{PLUGIN, Tailscale};
use serde_json::{Value, json};
use served::Served;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const POLL: Duration = Duration::from_secs(5);
const RECHECK: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(15);
const MILLISECOND: Duration = Duration::from_millis(1);

const STATUS: &[&str] = &["status", "--json"];
const NOTHING: [Value; 0] = [];

fn script(name: &str) -> Script {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scripts");
    Script::read(&scripts.join(format!("{name}.json")))
}

/// A stand-in in `folder` that plays the version 1.104.2 and `status`.
fn provider(folder: &Path, status: &str) -> ProviderStandIn {
    let provider = ProviderStandIn::install(Program::Tailscale, folder);
    provider.answer(&["version"], script("version"));
    provider.answer(STATUS, script(status));
    provider
}

fn state(params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "state", "params": params})
}

fn retrying(code: &str, message: &str) -> Value {
    state(json!({"state": "retrying", "code": code, "message": message}))
}

fn up() -> Value {
    state(json!({"state": "up"}))
}

fn ready() -> Value {
    json!({"jsonrpc": "2.0", "method": "ready"})
}

/// The plugin at the hub end, driving `provider`.
struct Hub {
    served: Served,
    provider: ProviderStandIn,
    _folder: tempfile::TempDir,
}

impl Hub {
    fn new(status: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let provider = provider(folder.path(), status);
        let program = json!({"program": provider.path()});
        let mut served = Served::hub::<Tailscale>(&PLUGIN, program);
        assert_eq!(served.next(), state(json!({"state": "starting"})));
        Self {
            served,
            provider,
            _folder: folder,
        }
    }

    fn running(status: &str) -> Self {
        let mut hub = Self::new(status);
        assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
        hub
    }

    /// The next status plays `status`.
    fn becomes(&mut self, status: &str) {
        self.provider.answer(STATUS, script(status));
        self.served.advance(POLL);
    }

    fn finish(mut self) {
        self.served.close();
        self.served.over();
    }
}

fn resolve(served: &mut Served, address: &str) -> Value {
    let asked = json!({"relay": "5f0c", "address": address, "label": "my box"});
    served.ask("resolve", asked)
}

/// The candidates for `address`, as `host port`.
fn candidates(served: &mut Served, address: &str) -> Vec<String> {
    let answer = resolve(served, address);
    let candidates = answer["result"]["candidates"].as_array();
    let candidates = candidates.unwrap_or_else(|| panic!("{address}: {answer}"));
    let text = |candidate: &Value| {
        format!(
            "{} {}",
            candidate["host"].as_str().unwrap(),
            candidate["port"].as_u64().unwrap()
        )
    };
    candidates.iter().map(text).collect()
}

fn refusal(served: &mut Served, address: &str) -> String {
    let answer = resolve(served, address);
    let code = &answer["error"]["data"]["code"];
    code.as_str()
        .unwrap_or_else(|| panic!("{answer}"))
        .to_owned()
}

/// TS-03: a machine of the tailnet, by its full name, by its name in this
/// tailnet or by an address of its, becomes its addresses, IPv4 first.
/// MagicDNS plays no part: the names are read from the status.
#[test]
fn ts_03_a_machine_of_the_tailnet_becomes_its_addresses_with_the_stored_port() {
    for status in ["status-running", "status-running-no-magicdns"] {
        let mut hub = Hub::running(status);
        let served = &mut hub.served;
        let my_pc = ["100.64.0.7 7222", "fd7a:115c:a1e0::7 7222"];
        for address in [
            "my-pc.tail0a1b2.ts.net:7222",
            "my-pc.tail0a1b2.ts.net.:7222",
            "My-PC.tail0A1B2.ts.net:7222",
            "my-pc:7222",
            "100.64.0.7:7222",
            "[fd7a:115c:a1e0::7]:7222",
            "[FD7A:115C:A1E0:0::7]:7222",
        ] {
            assert_eq!(candidates(served, address), my_pc, "{address}");
        }
        // This machine is one of them, and another tailnet's machine that
        // is shared with this one has only its full name.
        let own = ["100.64.0.5 80", "fd7a:115c:a1e0::5 80"];
        assert_eq!(candidates(served, "my-laptop:80"), own);
        let shared = ["100.64.0.9 1", "fd7a:115c:a1e0::9 1"];
        assert_eq!(candidates(served, "my-pc.tail9f8e7.ts.net:1"), shared);
        // Nothing was started for the relay, so nothing follows its end.
        served.notify("release", json!({"relay": "5f0c"}));
        assert_eq!(served.idle(), NOTHING);
        hub.finish();
    }
}

#[test]
fn ts_03_a_host_that_is_no_machine_of_the_tailnet_comes_back_unchanged() {
    let mut hub = Hub::running("status-running");
    for (address, candidate) in [
        ("Relay.example.com:7222", "Relay.example.com 7222"),
        ("elsewhere:65535", "elsewhere 65535"),
        ("tail0a1b2.ts.net:7222", "tail0a1b2.ts.net 7222"),
        ("192.0.2.7:1", "192.0.2.7 1"),
        ("127.0.0.1:7222", "127.0.0.1 7222"),
        ("[2001:db8::7]:7222", "2001:db8::7 7222"),
    ] {
        assert_eq!(candidates(&mut hub.served, address), [candidate]);
    }
    hub.finish();
}

/// What names no host and port can never be dialled, whether Tailscale
/// runs or not.
#[test]
fn an_address_with_no_host_and_port_is_unsupported() {
    let mut running = Hub::running("status-running");
    let mut stopped = Hub::new("status-stopped");
    stopped.served.next();
    for address in [
        "",
        "my-pc",
        ":7222",
        "my-pc:",
        "my-pc:0",
        "my-pc:65536",
        "my-pc:+80",
        "my-pc:http",
        "me@my-pc:7222",
        "my pc:7222",
        "fd7a:115c:a1e0::7:7222",
        "[fd7a:115c:a1e0::7:7222",
        "[my-pc]:7222",
        "[]:7222",
    ] {
        for hub in [&mut running, &mut stopped] {
            assert_eq!(
                refusal(&mut hub.served, address),
                "unsupported",
                "{address}"
            );
        }
    }
    let answer = resolve(&mut running.served, "my-pc");
    let message = "a relay's address here is a machine's name and a port, as my-pc:7222";
    assert_eq!(answer["error"]["message"], message);
    running.finish();
    stopped.finish();
}

/// TS-03: `not-ready` while Tailscale does not run, and `ready` each time
/// it starts to. The state says why, once.
#[test]
fn ts_03_no_relay_is_answered_for_until_tailscale_runs_and_then_ready_is_sent() {
    let mut hub = Hub::new("status-stopped");
    let off = "Tailscale is turned off on this machine; \
               turn it on in its app or with: tailscale up";
    let off = retrying("provider-error", off);
    let starting = retrying("provider-error", "Tailscale is still starting");
    let needed = state(json!({"state": "sign-in-needed"}));
    assert_eq!(hub.served.next(), off);
    for (status, said) in [
        ("status-starting", &starting),
        ("status-running", &up()),
        ("status-needs-login", &needed),
        ("status-running", &up()),
        ("status-needs-approval", &needed),
        ("status-running", &up()),
        ("status-expired-key", &needed),
        ("status-running-no-magicdns", &up()),
        ("status-stopped", &off),
    ] {
        assert_eq!(hub.served.idle(), NOTHING);
        hub.becomes(status);
        assert_eq!(&hub.served.next(), said, "{status}");
        if *said == up() {
            assert_eq!(hub.served.next(), ready());
            assert_eq!(candidates(&mut hub.served, "elsewhere:1"), ["elsewhere 1"]);
        } else {
            assert_eq!(refusal(&mut hub.served, "my-pc:7222"), "not-ready");
        }
    }
    // Nothing it ran forwards anything, or turns Tailscale on or off.
    for call in hub.provider.calls() {
        let arguments = call.arguments();
        assert!(
            arguments == ["version"] || arguments == STATUS,
            "{arguments:?}"
        );
        assert_eq!(call.environment("TAILSCALE_BE_CLI").as_deref(), Some("1"));
    }
    hub.finish();
}

#[test]
fn a_status_that_does_not_come_is_retrying_with_tailscales_own_line() {
    let mut hub = Hub::running("status-running");
    hub.becomes("status-no-service");
    let said = hub.served.next();
    let message = said["params"]["message"].as_str().unwrap();
    let begins = "Tailscale did not answer: failed to connect to local tailscaled (which";
    assert!(message.starts_with(begins), "{message}");
    assert_eq!(said, retrying("provider-error", message));
    let written = |run: Value, code: i32| {
        let source = json!({"by-hand": "a status no Tailscale prints"});
        let script = json!({"program": "tailscale", "source": source,
            "run": run, "then": {"exit": code}});
        Script::parse(&script.to_string()).unwrap()
    };
    let long = format!("{}\n", "x".repeat(301));
    let unknown = r#"{"BackendState": "Dreaming"}"#;
    for (run, code, message) in [
        (json!([]), 1, "Tailscale did not answer".to_owned()),
        (
            json!([{"stderr": "\n  \n"}, {"stderr": long}]),
            2,
            format!("Tailscale did not answer: {}", "x".repeat(300)),
        ),
        (
            json!([{"stdout": "{}\n"}]),
            0,
            "Tailscale's status is not in a form this plugin knows".to_owned(),
        ),
        (
            json!([{"stdout": unknown}]),
            0,
            "Tailscale is in a state this plugin does not know".to_owned(),
        ),
    ] {
        hub.provider.answer(STATUS, written(run, code));
        hub.served.advance(POLL);
        assert_eq!(hub.served.next(), retrying("provider-error", &message));
    }
    // The least a running Tailscale says: no machine at all.
    let bare = json!([{"stdout": r#"{"BackendState": "Running"}"#}]);
    hub.provider.answer(STATUS, written(bare, 0));
    hub.served.advance(POLL);
    assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
    assert_eq!(candidates(&mut hub.served, "my-pc:7222"), ["my-pc 7222"]);
    hub.finish();
}

/// A program that hangs is ended, and asked again.
#[test]
fn a_status_that_hangs_counts_as_no_answer_after_15_seconds() {
    let mut hub = Hub::running("status-running");
    let hangs = json!({"program": "tailscale", "source": {"by-hand": "a hung program"},
        "run": [], "then": "stays"});
    let hangs = Script::parse(&hangs.to_string()).unwrap();
    hub.provider.answer(STATUS, hangs);
    hub.served.advance(POLL);
    let call = hub.provider.wait_for_call(STATUS, 2);
    hub.served.advance(PATIENCE - MILLISECOND);
    assert_eq!(candidates(&mut hub.served, "my-pc:1").len(), 2);
    assert_eq!(call.end(), None);
    hub.served.advance(MILLISECOND);
    let silent = retrying("provider-error", "Tailscale did not answer");
    assert_eq!(hub.served.next(), silent);
    assert_eq!(refusal(&mut hub.served, "my-pc:1"), "not-ready");
    call.wait_for_end();
    hub.becomes("status-running");
    assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
    hub.finish();
}

/// The sentence FP-04 describes, for a program with `wrong`.
fn missing(wrong: &str) -> Value {
    let page = match std::env::consts::OS {
        "macos" => "https://tailscale.com/download/mac",
        "windows" => "https://tailscale.com/download/windows",
        _ => "https://pkgs.tailscale.com/stable/",
    };
    let message = format!(
        "{wrong}; install a recent Tailscale from {page}, \
         or set the option program to the full path of one that works"
    );
    assert!(message.chars().count() <= 500 && !message.contains(['\n', '|']));
    retrying("provider-missing", &message)
}

/// FP-04: absent, not runnable and one version too old. A good program is
/// found at the 60-second check, not before it, with no restart.
#[test]
fn fp_04_a_missing_program_is_looked_for_every_60_seconds() {
    for wrong in [
        "tailscale was not found",
        "tailscale cannot be run",
        "tailscale is version 1.104.1, older than 1.104.2",
    ] {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join(Program::Tailscale.file_name());
        let mut old = None;
        if wrong.contains("run") {
            fs::write(&program, "no program").unwrap();
        } else if wrong.contains("older") {
            let provider = ProviderStandIn::install(Program::Tailscale, folder.path());
            provider.answer(&["version"], script("version-too-old"));
            old = Some(provider);
        }
        let mut served = Served::hub::<Tailscale>(&PLUGIN, json!({"program": program}));
        assert_eq!(served.next(), state(json!({"state": "starting"})));
        assert_eq!(served.next(), missing(wrong));
        assert_eq!(refusal(&mut served, "my-pc:7222"), "not-ready");
        let calls = old.as_ref().map_or(0, |provider| provider.calls().len());
        drop(old);
        let provider = provider(folder.path(), "status-running");
        served.advance(RECHECK - MILLISECOND);
        assert_eq!(served.idle(), NOTHING);
        assert_eq!(calls, usize::from(wrong.contains("older")));
        assert!(provider.calls().is_empty());
        served.advance(MILLISECOND);
        assert_eq!([served.next(), served.next()], [up(), ready()]);
        served.close();
        served.over();
    }
}

/// A program that goes away while the plugin runs is missing again.
#[test]
fn a_program_that_is_removed_is_looked_for_again() {
    let mut hub = Hub::running("status-running");
    let program = hub.provider.path().to_owned();
    fs::remove_file(&program).unwrap();
    hub.served.advance(POLL);
    assert_eq!(hub.served.next(), missing("tailscale was not found"));
    assert_eq!(refusal(&mut hub.served, "my-pc:7222"), "not-ready");
    let again = provider(program.parent().unwrap(), "status-running");
    hub.served.advance(RECHECK);
    assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
    again.wait_for_call(STATUS, 1);
    hub.finish();
}

/// The plugin with no loop and no process: the test plays its loop.
struct Bare {
    session: Session<Tailscale>,
    now: Duration,
}

impl Bare {
    fn started(program: &Path) -> Self {
        let mut bare = Self {
            session: Session::new(&PLUGIN),
            now: Duration::from_millis(86_400_123),
        };
        let hello = json!({"versions": [1], "role": "link", "end": "hub"});
        let start = json!({"options": {"program": program}});
        for (id, method, params) in [(1, "hello", hello), (2, "start", start)] {
            let line = json!({"id": id, "method": method, "params": params}).to_string();
            let next = bare.session.hear(bare.now, line.as_bytes());
            assert_eq!(next, Ok(Next::Goes));
        }
        bare
    }

    /// The run it asks for with `arguments`.
    fn asked(&mut self, arguments: &[&str]) -> Run {
        let Some(Ask::Start(run, command, _)) = self.session.asked() else {
            panic!("no run was asked for");
        };
        assert_eq!(command.get_args().collect::<Vec<_>>(), arguments);
        run
    }

    fn answers(&mut self, run: Run, output: &str) {
        for line in output.lines() {
            let (stream, line) = (Stream::Output, line.to_owned());
            self.session
                .ran(self.now, Event::Printed { run, stream, line });
        }
        let end = RunEnd::Exited(Some(0));
        self.session.ran(self.now, Event::Ended { run, end });
    }

    /// Holds that it next acts `after` from now, not a millisecond sooner.
    fn acts(&mut self, after: Duration) {
        let due = self.now + after;
        assert_eq!(self.session.wakes(), Some(due));
        self.session.wake(due - MILLISECOND);
        assert!(self.session.asked().is_none());
        assert_eq!(self.session.wakes(), Some(due));
        self.now = due;
        self.session.wake(due);
    }
}

/// The pairs of the 5-second poll and of the 60-second recheck.
#[test]
fn the_status_is_asked_for_every_5_seconds_and_a_missing_program_every_60() {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("tailscale");
    let mut bare = Bare::started(&program);
    assert!(bare.session.asked().is_none());
    fs::write(&program, "").unwrap();
    bare.acts(RECHECK);
    let run = bare.asked(&["version"]);
    assert_eq!(bare.session.wakes(), Some(bare.now + PATIENCE));
    bare.answers(run, "1.104.2");
    for _ in 0..3 {
        let run = bare.asked(STATUS);
        assert_eq!(bare.session.wakes(), Some(bare.now + PATIENCE));
        bare.now += Duration::from_secs(2);
        bare.answers(run, r#"{"BackendState": "Running"}"#);
        assert!(bare.session.asked().is_none());
        bare.acts(POLL);
    }
}

/// A status that changes nothing says nothing.
#[test]
fn a_state_is_said_once_and_ready_only_when_tailscale_starts_to_run() {
    let mut bare = Bare::started(&std::env::current_exe().unwrap());
    let run = bare.asked(&["version"]);
    bare.answers(run, "1.104.2");
    bare.session.said();
    for (backend, said) in [
        ("Running", vec![up(), ready()]),
        ("Running", vec![]),
        (
            "NeedsLogin",
            vec![state(json!({"state": "sign-in-needed"}))],
        ),
        ("NeedsMachineAuth", vec![]),
        ("Running", vec![up(), ready()]),
    ] {
        let run = bare.asked(STATUS);
        bare.answers(run, &format!("{{\"BackendState\": {backend:?}}}"));
        let lines = String::from_utf8(bare.session.said()).unwrap();
        let lines = lines
            .lines()
            .map(|line| serde_json::from_str(line).unwrap());
        assert_eq!(lines.collect::<Vec<Value>>(), said, "{backend}");
        bare.acts(POLL);
    }
}

/// FP-05: with no `program` it is found on `PATH`, and never in the working
/// directory, whatever `PATH` says of that.
#[test]
fn fp_05_the_program_is_found_on_path_and_never_in_the_working_directory() {
    let folders = [(); 2].map(|()| tempfile::tempdir().unwrap());
    let [here, on_path] = folders.each_ref().map(|folder| folder.path());
    let bin = here.join("bin");
    fs::create_dir(&bin).unwrap();
    let decoys = [here, &bin].map(|folder| ProviderStandIn::install(Program::Tailscale, folder));
    let provider = provider(on_path, "status-running");
    let path = ["", ".", "bin"].map(PathBuf::from).into_iter();
    let path = std::env::join_paths(path.chain([on_path.to_owned()])).unwrap();
    let mut plugin = Command::new(env!("CARGO_BIN_EXE_climon2-transport-tailscale"))
        .arg("serve")
        .current_dir(here)
        .env("PATH", path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = plugin.stdin.take().unwrap();
    let hello = json!({"versions": [1], "role": "link", "end": "hub"});
    for (id, method, params) in [(1, "hello", hello), (2, "start", json!({"options": {}}))] {
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        input.write_all(format!("{line}\n").as_bytes()).unwrap();
    }
    let mut lines = BufReader::new(plugin.stdout.take().unwrap()).lines();
    let is_up = |line: &String| serde_json::from_str::<Value>(line).unwrap() == up();
    assert!(lines.by_ref().map(Result::unwrap).any(|line| is_up(&line)));
    drop(input);
    assert!(plugin.wait().unwrap().success());
    assert!(!provider.calls().is_empty());
    assert!(decoys.iter().all(|decoy| decoy.calls().is_empty()));
}
