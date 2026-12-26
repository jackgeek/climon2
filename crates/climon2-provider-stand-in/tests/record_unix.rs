//! The recording command, run on provider stand-ins and never on a real
//! provider program.
#![cfg(unix)]

mod support;

use climon2_provider_stand_in::{ProviderStandIn, Script};
use nix::{sys::signal, unistd::Pid};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufReader, Write},
    path::Path,
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio},
};
use support::{line, script, tailscale};

struct Recorder {
    child: Child,
    marks: ChildStdin,
    stdout: BufReader<ChildStdout>,
    stderr: BufReader<ChildStderr>,
}

impl Recorder {
    /// Records `serve` of `provider`, whose version is 1.104.2, to `file`.
    fn start(provider: &ProviderStandIn, file: &Path) -> Self {
        let version = r#""run": [{ "stdout": "\n1.104.2\n  go1.26\n" }], "then": { "exit": 0 }"#;
        provider.answer(&["version"], script(version));
        let mut child = Command::new(env!("CARGO_BIN_EXE_climon2-provider-record"))
            .arg(file)
            .arg(provider.path())
            .args(["serve", "--https=443"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            marks: child.stdin.take().unwrap(),
            stdout: BufReader::new(child.stdout.take().unwrap()),
            stderr: BufReader::new(child.stderr.take().unwrap()),
            child,
        }
    }

    fn mark(&mut self, name: &str) -> String {
        writeln!(self.marks, "{name}").unwrap();
        line(&mut self.stderr)
    }

    fn interrupt(&self) {
        let id = Pid::from_raw(self.child.id().try_into().unwrap());
        signal::kill(id, signal::SIGINT).unwrap();
    }
}

fn written(file: &Path) -> Value {
    Script::read(file);
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

fn source() -> Value {
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    json!({ "recorded": {
        "version": "1.104.2", "platform": platform, "arguments": ["serve", "--https=443"]
    } })
}

#[test]
fn a_run_that_ends_is_recorded_with_its_marked_waits_and_plays_again() {
    let (folder, provider) = tailscale();
    let run = r#""run": [
        { "stdout": "sign in\r\n" }, { "wait": "held" },
        { "stderr": "signed in\n" }, { "wait": "held again" }, { "stdout": "no ending" }
    ], "then": { "exit": 4 }"#;
    provider.answer(&["serve"], script(run));
    let file = folder.path().join("recorded.json");
    let mut recorder = Recorder::start(&provider, &file);
    assert_eq!(line(&mut recorder.stdout), "sign in\r\n");
    assert_eq!(recorder.mark("signed-in"), "[wait: signed-in]\n");
    for unusable in ["signed-in", ""] {
        assert!(recorder.mark(unusable).starts_with("[not marked"));
    }
    let call = provider.wait_for_call(&["serve"], 1);
    call.release("held");
    assert_eq!(line(&mut recorder.stderr), "signed in\n");
    call.release("held again");
    assert!(recorder.child.wait().unwrap().success());

    let expected = json!({
        "program": "tailscale",
        "source": source(),
        "run": [
            { "stdout": "sign in\r\n" }, { "wait": "signed-in" },
            { "stderr": "signed in\n" }, { "stdout": "no ending" }
        ],
        "then": { "exit": 4 }
    });
    assert_eq!(written(&file), expected);

    provider.answer(&["again"], Script::read(&file));
    let again = Command::new(provider.path())
        .arg("again")
        .stdout(Stdio::piped())
        .spawn();
    provider.wait_for_call(&["again"], 1).release("signed-in");
    let output = again.unwrap().wait_with_output().unwrap();
    assert_eq!(output.stdout, b"sign in\r\nno ending");
    assert_eq!(output.status.code(), Some(4));
}

/// Records a run that stays, with `signals`, interrupting it `times`.
fn interrupted(signals: &str, times: usize) -> Value {
    let (folder, provider) = tailscale();
    let run = r#""run": [{ "stdout": "up\n" }], "then": "stays""#;
    provider.answer(&["serve"], script(&format!("{run}{signals}")));
    let file = folder.path().join("recorded.json");
    let mut recorder = Recorder::start(&provider, &file);
    assert_eq!(line(&mut recorder.stdout), "up\n");
    recorder.interrupt();
    for _ in 1..times {
        assert_eq!(line(&mut recorder.stdout), "closing\n");
        recorder.interrupt();
    }
    assert!(recorder.child.wait().unwrap().success());
    let mut script = written(&file);
    assert_eq!(script["source"], source());
    assert_eq!(script["run"], json!([{ "stdout": "up\n" }]));
    assert_eq!(script["then"], "stays");
    script["signals"]["SIGINT"].take()
}

#[test]
fn an_interrupted_run_records_what_the_interrupt_did() {
    let closes = r#", "signals": { "SIGINT": { "run": [{ "stdout": "closing\n" }], "then": { "exit": 0 } } }"#;
    let closing = json!([{ "stdout": "closing\n" }]);
    assert_eq!(
        interrupted(closes, 1),
        json!({ "run": closing, "then": { "exit": 0 } })
    );
    assert_eq!(interrupted("", 1), json!({ "then": "dies" }));
    let ignores =
        r#", "signals": { "SIGINT": { "run": [{ "stdout": "closing\n" }], "then": "goes-on" } }"#;
    assert_eq!(
        interrupted(ignores, 2),
        json!({ "run": closing, "then": "goes-on" })
    );
}

#[test]
fn an_existing_script_is_kept_and_nothing_is_run() {
    let (folder, provider) = tailscale();
    let file = folder.path().join("recorded.json");
    fs::write(&file, "kept").unwrap();
    let mut recorder = Recorder::start(&provider, &file);
    assert_eq!(recorder.child.wait().unwrap().code(), Some(1));
    assert_eq!(fs::read_to_string(&file).unwrap(), "kept");
    assert!(provider.calls().is_empty());
}

#[test]
fn a_program_that_is_no_provider_is_not_run() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("recorded.json");
    let output = Command::new(env!("CARGO_BIN_EXE_climon2-provider-record"))
        .arg(&file)
        .arg("true")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!file.exists());
}
