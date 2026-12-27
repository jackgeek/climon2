//! The plugin stand-in's own tests: the program run with no host, and the
//! record its test keeps of each run.
use climon2_plugin_stand_in::{Behaviour, EVERYTHING, PluginStandIn, Stop};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

/// Run any other way than with `serve`, it prints one line saying what it
/// is and exits, and its test still learns that it was run.
#[test]
fn run_any_other_way_it_says_what_it_is_and_exits() {
    let folder = tempfile::tempdir().unwrap();
    let stand_in = PluginStandIn::new();
    let program = stand_in.install(folder.path(), "foo", EVERYTHING);
    for arguments in [&[][..], &["--help"], &["serve", "now"]] {
        let output = Command::new(&program).args(arguments).output().unwrap();
        let said = String::from_utf8(output.stdout).unwrap();
        let expected = "climon2-transport-foo is a climon2 transport plugin: climon2 starts it.\n";
        assert_eq!(said, expected);
        assert_eq!(output.status.code(), Some(2));
    }
    let runs = stand_in.runs();
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[2].started().arguments, ["serve", "now"]);
    assert!(stand_in.left_running().is_empty());
}

/// An exact stand-in keeps the contract over its standard streams: it
/// replies to `hello` under its file's name, acknowledges `start`, and
/// leaves when its input closes.
#[test]
fn an_exact_stand_in_keeps_the_contract() {
    let folder = tempfile::tempdir().unwrap();
    let stand_in = PluginStandIn::new();
    let program = stand_in.install(folder.path(), "foo", EVERYTHING);
    let mut plugin = Command::new(program)
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let input = plugin.stdin.take().unwrap();
    let mut output = BufReader::new(plugin.stdout.take().unwrap());
    let mut answer = |request: Value| -> Value {
        writeln!(&input, "{request}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };

    let hello = answer(json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": {}}));
    let result = json!({
        "version": 1, "name": "foo", "web": true, "link": ["hub", "relay"], "capabilities": [],
    });
    assert_eq!(hello, json!({"jsonrpc": "2.0", "id": 1, "result": result}));
    let start = answer(json!({"jsonrpc": "2.0", "id": 2, "method": "start", "params": {}}));
    assert_eq!(start, json!({"jsonrpc": "2.0", "id": 2, "result": {}}));
    let unknown = answer(json!({"jsonrpc": "2.0", "id": 3, "method": "later"}));
    assert_eq!(unknown["error"]["code"], -32601);

    let run = stand_in.wait_for_run(1);
    run.wait_for_message("later");
    assert_eq!(run.heard().len(), 3);
    drop(input);
    assert!(plugin.wait().unwrap().success());
    run.wait_until_gone();
}

/// Each start takes the next behaviour its test queued, and what a
/// stand-in started is reported and found running until it is ended.
#[test]
fn a_stand_in_with_a_defect_and_a_child_is_found_running() {
    let folder = tempfile::tempdir().unwrap();
    let stand_in = PluginStandIn::new();
    let program = stand_in.install(folder.path(), "foo", EVERYTHING);
    stand_in.next(Behaviour::exact().stop(Stop::Ignores).with_child());
    let mut plugin = Command::new(program)
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let run = stand_in.wait_for_run(1);
    let child = run.wait_for_child();
    drop(plugin.stdin.take());
    run.wait_for_closed_input();
    assert_eq!(stand_in.left_running().len(), 2);
    assert!(!run.gone() && !child.gone());

    // Its test going is the one thing every stand-in obeys.
    drop(stand_in);
    assert!(plugin.wait().unwrap().success());
}
