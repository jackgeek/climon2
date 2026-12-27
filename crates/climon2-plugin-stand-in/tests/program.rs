//! The plugin stand-in's own tests: the program run with no host, and the
//! record its test keeps of each run.
use climon2_plugin_stand_in::{Behaviour, ByHand, Defect, EVERYTHING, PluginStandIn, Stop};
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

/// Run with `serve` and then told `messages`, the stand-in prints this
/// before it exits. Its input is closed once it has them all.
fn printed(program: &std::path::Path, messages: &[Value]) -> Vec<Value> {
    let mut plugin = Command::new(program)
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = plugin.stdin.take().unwrap();
    for message in messages {
        // One that has exited reads no more, as some here do.
        let _ = writeln!(input, "{message}");
    }
    drop(input);
    let output = plugin.wait_with_output().unwrap();
    let lines = String::from_utf8(output.stdout).unwrap();
    let lines = lines.lines();
    lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn hello(params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": params})
}

/// What a line answers: its error's code, or the kind of message it is.
fn said(line: &Value) -> &str {
    let kinds = ["result", "method"];
    let kind = kinds.into_iter().find(|kind| line.get(kind).is_some());
    kind.unwrap_or_else(|| line["error"]["data"]["code"].as_str().unwrap())
}

/// Each defect of the default run of `c2 plugin check` (#2435) that shows
/// in what the stand-in prints, beside what an exact one prints.
#[test]
fn a_defect_changes_what_is_printed_and_an_exact_one_keeps_the_contract() {
    let folder = tempfile::tempdir().unwrap();
    let stand_in = PluginStandIn::new();
    let program = stand_in.install(folder.path(), "foo", EVERYTHING);
    let later = json!({"jsonrpc": "2.0", "id": 2, "method": "later"});
    let news = json!({"jsonrpc": "2.0", "method": "news"});
    let start = json!({
        "jsonrpc": "2.0", "id": 2, "method": "start", "params": {"options": {"b": 1}},
    });
    let greeted = hello(json!({"versions": [1]}));
    let cases = [
        (
            Defect::PicksAnyVersion,
            vec![hello(json!({"versions": [2]}))],
            &["unsupported-version"][..],
            &["result"][..],
        ),
        (
            Defect::RefusesNewFields,
            vec![hello(json!({"versions": [1], "later": 1}))],
            &["result"],
            &["internal"],
        ),
        (
            Defect::AnswersEveryRequest,
            vec![greeted.clone(), later.clone()],
            &["result", "unsupported"],
            &["result", "result"],
        ),
        (
            Defect::ExitsAtNewNotification,
            vec![greeted.clone(), news, later.clone()],
            &["result", "unsupported"],
            &["result"],
        ),
        (
            Defect::StatesFirst,
            vec![greeted.clone(), start],
            &["result", "bad-options"],
            &["result", "method", "bad-options"],
        ),
    ];
    for (defect, messages, exact, broken) in cases {
        let knowing = Behaviour::exact().knowing(&["a"]);
        for (behaviour, expected) in [(knowing.clone(), exact), (knowing.with(defect), broken)] {
            stand_in.next(behaviour);
            let lines = printed(&program, &messages);
            let said: Vec<&str> = lines.iter().map(said).collect();
            assert_eq!(said, expected, "{defect:?}");
        }
    }
    stand_in.always(Behaviour::exact().with(Defect::NumbersItsOwnWay));
    let lines = printed(&program, &[greeted, later]);
    assert_eq!(lines[1]["error"]["code"], -1);
    assert_eq!(said(&lines[1]), "unsupported");
}

/// An option it knows is taken, and the refusal of another names it.
#[test]
fn a_stand_in_told_its_options_refuses_any_other() {
    let folder = tempfile::tempdir().unwrap();
    let stand_in = PluginStandIn::new();
    let program = stand_in.install(folder.path(), "foo", EVERYTHING);
    stand_in.always(Behaviour::exact().knowing(&["a"]));
    let start = |options| json!({"jsonrpc": "2.0", "id": 2, "method": "start", "params": {"options": options}});
    let taken = printed(&program, &[start(json!({"a": 1}))]);
    assert_eq!(taken[0]["result"], json!({}));
    let refused = printed(&program, &[start(json!({"a": 1, "b": 2}))]);
    assert_eq!(refused[0]["error"]["message"], "unknown option b");
}

/// `HangsAtStop` and `OutlivesItsInput` go on where an exact stand-in
/// exits, until their test ends them, and `LeavesAProcess` exits alone.
#[test]
fn a_stand_in_that_does_not_end_as_told_is_found_running() {
    let stop = json!({"jsonrpc": "2.0", "method": "stop"});
    for (defect, messages) in [
        (Defect::HangsAtStop, vec![stop]),
        (Defect::OutlivesItsInput, vec![]),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let stand_in = PluginStandIn::new();
        let program = stand_in.install(folder.path(), "foo", EVERYTHING);
        stand_in.next(Behaviour::exact().with(defect));
        std::thread::scope(|scope| {
            let ran = scope.spawn(|| printed(&program, &messages));
            let run = stand_in.wait_for_run(1);
            run.wait_for_closed_input();
            assert!(!ran.is_finished(), "{defect:?}");
            assert_eq!(stand_in.left_running().len(), 1);
            run.crash();
            assert_eq!(ran.join().unwrap(), [Value::Null; 0]);
        });
    }
    let folder = tempfile::tempdir().unwrap();
    let stand_in = PluginStandIn::new();
    let program = stand_in.install(folder.path(), "foo", EVERYTHING);
    stand_in.next(Behaviour::exact().with(Defect::LeavesAProcess));
    // On Windows the process it leaves holds its output open as well, so
    // nothing here waits for the end of that.
    let ran = Command::new(&program)
        .arg("serve")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status();
    assert!(ran.unwrap().success());
    stand_in.wait_for_run(1).wait_for_child();
    assert!(!stand_in.left_running().is_empty());
}

/// Run with no `serve`, it does as its test says.
#[test]
fn run_by_hand_it_prints_what_its_test_says() {
    let folder = tempfile::tempdir().unwrap();
    let stand_in = PluginStandIn::new();
    let program = stand_in.install(folder.path(), "foo", EVERYTHING);
    for (does, out, err) in [
        (ByHand::Explains, 1, 0),
        (ByHand::ExplainsOnError, 0, 1),
        (ByHand::Rambles, 2, 0),
        (ByHand::Serves, 0, 0),
    ] {
        stand_in.by_hand(does);
        let output = Command::new(&program)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let lines = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().lines().count();
        assert_eq!(
            (lines(output.stdout), lines(output.stderr)),
            (out, err),
            "{does:?}"
        );
    }
    stand_in.by_hand(ByHand::Stays);
    let stays = Command::new(&program)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    stand_in.wait_for_run(5).crash();
    let output = stays.wait_with_output().unwrap();
    assert_eq!(output.stdout.split(|&byte| byte == b'\n').count(), 2);
}
