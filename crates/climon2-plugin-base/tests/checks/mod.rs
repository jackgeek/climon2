//! The Contract checks every first-party plugin passes, shared by the
//! plugins' own tests, which include this file by its path. Each runs the
//! plugin's real program over pipes, with no host's code: FP-01, FP-02,
//! FP-03 and the runs by hand of OUT-01. Nothing here waits on a clock: a
//! plugin's input is written whole and closed, and it ends.
#![allow(dead_code)]
pub mod served;

use climon2_plugin_base::{End, Fixed, Kind, Opt, Plugin, Shown};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

/// Makes a command that runs the plugin's program, with no argument yet.
pub type Program<'a> = &'a dyn Fn() -> Command;

/// An option as it first shipped. A plugin's test keeps one for every
/// option it has ever shipped, and none is ever removed or changed.
pub struct Shipped {
    pub key: &'static str,
    pub kind: Kind,
    /// Whether it narrows who reaches the transport.
    pub narrows: bool,
}

/// The roles and ends a host can ask for, as `hello` words them.
pub fn servings() -> [(Value, Value); 3] {
    let hello = |role: Value| {
        let mut params = role;
        params["versions"] = json!([1]);
        params["capabilities"] = json!([]);
        params
    };
    let port = json!({"port": 49_152});
    [
        (hello(json!({"role": "web"})), port.clone()),
        (hello(json!({"role": "link", "end": "relay"})), port),
        (hello(json!({"role": "link", "end": "hub"})), json!({})),
    ]
}

/// Runs the program with `arguments`, writes `input` and closes it, and
/// waits for the program to end by itself.
pub fn run(program: Program, arguments: &[&str], input: &str) -> Output {
    let mut child = program()
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // One that never reads its input may be gone already.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

/// Has the program serve a host that says `lines` and closes its input:
/// the messages it answered with, every line of its output being one.
pub fn exchange(program: Program, lines: &[Value]) -> Vec<Value> {
    let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let output = run(program, &["serve"], &input);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    messages(&output.stdout)
}

/// The messages `output` holds: JSON-RPC 2.0, one to a line, and nothing
/// else (OUT-01).
fn messages(output: &[u8]) -> Vec<Value> {
    let text = std::str::from_utf8(output).unwrap();
    assert!(text.is_empty() || text.ends_with('\n'), "{text:?}");
    assert!(!text.contains('\r'), "{text:?}");
    let lines = text.split_terminator('\n');
    lines
        .map(|line| {
            let message: Value = serde_json::from_str(line).unwrap();
            assert_eq!(message["jsonrpc"], "2.0", "{line}");
            message
        })
        .collect()
}

/// `hello` with `hello`'s fields, then `start` with `start`'s and `options`.
pub fn opening(hello: &Value, start: &Value, options: Value) -> [Value; 2] {
    let mut start = start.clone();
    start["options"] = options;
    [
        json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": hello}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "start", "params": start}),
    ]
}

/// FP-01: the metadata file `file` is the one the plugin's source makes,
/// and its `hello` says the same in every role and end.
pub fn hello_agrees_with_the_file(program: Program, plugin: &Plugin, file: &str) {
    assert_eq!(file, plugin.metadata_file());
    let ends: Vec<&str> = plugin.link.iter().copied().map(end).collect();
    let roles = format!("web = {}\nlink = {}\n", plugin.web, spaced(&ends));
    assert!(file.starts_with(&roles), "{file}");
    let result = json!({
        "version": 1, "name": plugin.name, "web": plugin.web, "link": ends, "capabilities": [],
    });
    for (hello, start) in servings() {
        let [hello, _] = opening(&hello, &start, json!({}));
        let expected = json!({"jsonrpc": "2.0", "id": 1, "result": result});
        assert_eq!(exchange(program, &[hello]), [expected]);
    }
}

fn end(end: End) -> &'static str {
    match end {
        End::Hub => "hub",
        End::Relay => "relay",
    }
}

fn spaced(words: &[&str]) -> String {
    let quoted: Vec<String> = words.iter().map(|word| format!("{word:?}")).collect();
    format!("[{}]", quoted.join(", "))
}

/// FP-02: every declared option is accepted in every role, and a key the
/// plugin does not declare is `bad-options` naming it, with no `state`. The
/// real provider's program is never found: `program` names none.
pub fn takes_its_options_and_no_other(program: Program, plugin: &Plugin) {
    for (hello, start) in servings() {
        for option in plugin.options {
            let mut written = json!({ option.key: valid(option) });
            if plugin.options.iter().any(|option| option.key == "program") {
                written["program"] = nowhere();
            }
            let said = exchange(program, &opening(&hello, &start, written));
            let accepted = json!({"jsonrpc": "2.0", "id": 2, "result": {}});
            assert_eq!(said[1], accepted, "{}", option.key);

            let written = json!({ option.key: null });
            let said = exchange(program, &opening(&hello, &start, written));
            refused(&said, &format!("{} must be ", option.key));
        }
        let mistyped = json!({"funel": true});
        let said = exchange(program, &opening(&hello, &start, mistyped));
        refused(&said, "unknown option funel");
    }
}

/// A `start` answered `bad-options`, the message beginning with `begins`,
/// and nothing said after it.
fn refused(said: &[Value], begins: &str) {
    assert_eq!(said.len(), 2, "{said:?}");
    let error = &said[1]["error"];
    assert_eq!(error["data"]["code"], "bad-options");
    let message = error["message"].as_str().unwrap();
    assert!(message.starts_with(begins), "{message}");
}

/// A value `option` may hold: the one its metadata file shows, which the
/// plugin must take whatever more than its kind it asks of a value.
fn valid(option: &Opt) -> Value {
    let (Shown::Default(shown) | Shown::Example(shown)) = &option.shown;
    match shown {
        Fixed::Flag(flag) => json!(flag),
        Fixed::Text(text) => json!(text),
        Fixed::Texts(texts) => json!(texts),
        Fixed::Port(port) => json!(port),
    }
}

/// The full path of no file.
pub fn nowhere() -> Value {
    json!(std::env::temp_dir().join("climon2-no-such-program"))
}

/// FP-03: the plugin's options against `shipped`, every one it has ever
/// shipped. None is missing, renamed or retyped, none is new without a line
/// of its own there, and none that narrows access is accepted and ignored.
pub fn keeps_every_option_ever_shipped(plugin: &Plugin, shipped: &[Shipped]) {
    let now = |key| plugin.options.iter().find(|option| option.key == key);
    for option in shipped {
        let key = option.key;
        let now = now(key).unwrap_or_else(|| panic!("the option {key} is gone"));
        assert_eq!(now.kind, option.kind, "the option {key} changed its type");
        assert!(
            !(option.narrows && now.retired),
            "the option {key} narrows access and may not be ignored"
        );
    }
    for option in plugin.options {
        let key = option.key;
        let listed = shipped.iter().any(|shipped| shipped.key == key);
        assert!(listed, "add the new option {key} to the shipped list");
    }
}

/// OUT-01: run by hand it prints one line and exits unless its one argument
/// is `serve`, and with that and no host it prints nothing and ends with
/// its input, a pipe or a terminal.
pub fn does_nothing_by_hand(program: Program, name: &str) {
    let about =
        format!("climon2-transport-{name} is a climon2 transport plugin: climon2 starts it.\n");
    for arguments in [&[][..], &["--help"], &["SERVE"], &["serve", "now"]] {
        let output = run(program, arguments, "");
        assert_eq!(String::from_utf8(output.stdout).unwrap(), about);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stderr.is_empty());
    }
    let output = run(program, &["serve"], "");
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    #[cfg(unix)]
    serves_a_terminal_in_silence(program);
}

/// Started with `serve` at a terminal, whose user then types the key that
/// ends the input.
#[cfg(unix)]
fn serves_a_terminal_in_silence(program: Program) {
    let pty = nix::pty::openpty(None, None).unwrap();
    let child = program()
        .arg("serve")
        .stdin(pty.slave)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    const CONTROL_D: &[u8] = b"\x04";
    let mut keyboard = std::fs::File::from(pty.master);
    keyboard.write_all(CONTROL_D).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
}
