//! KIT-04 as its user runs it: `--live` in a terminal of its own, on every
//! platform, and without one.
use crate::support::{Setup, exact};
use climon2_plugin_stand_in::{EVERYTHING, Resolve, Run, wait_for};
use climon2_test_term::Terminal;
use portable_pty::CommandBuilder;
use serde_json::json;
use std::{fs, process::Command};

const LIVE: [&str; 5] = ["plugin", "check", "transport", "foo", "--live"];
/// The number of the live run among the runs of the stand-in, which declares
/// `metadata`: the default checks make all those before it, the one by hand
/// included.
fn live_run(metadata: &str) -> usize {
    let setup = Setup::declaring(metadata);
    assert_eq!(setup.run(&LIVE[..4]).code, Some(0));
    setup.stand_in.runs().len() + 1
}

/// `command` in a terminal wide enough that no line of these tests wraps.
fn in_terminal(command: &Command) -> Terminal {
    let mut builder = CommandBuilder::new(command.get_program());
    builder.args(command.get_args());
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => builder.env(name, value),
            None => builder.env_remove(name),
        }
    }
    Terminal::spawn(builder, 60, 200).unwrap()
}

/// What `terminal` shows, once it shows `text`.
fn shows(terminal: &mut Terminal, text: &str) -> String {
    terminal
        .wait_for_screen(|screen| screen.contains(text))
        .unwrap();
    terminal.screen()
}

/// Waits until `run` has been told a line with `text` in it.
fn heard(run: &Run, text: &str) {
    wait_for(text, || {
        let found = run.heard().iter().any(|line| line.contains(text));
        found.then_some(())
    });
}

/// The whole of it: the default checks, a real start, a prompt answered at
/// the keyboard, an address, Ctrl+C, and the report of what was seen. The
/// status is 0, and nothing is left running.
#[test]
fn kit_04_in_a_terminal_it_runs_until_ctrl_c() {
    let setup = Setup::installed();
    let nth = live_run(EVERYTHING);
    let mut terminal = in_terminal(&setup.command(&LIVE));
    let run = setup.stand_in.wait_for_run(nth);
    shows(&mut terminal, "Started: it accepted your options");
    let ask = json!({"text": "Your name?", "hidden": false});
    run.send(&json!({"jsonrpc": "2.0", "id": 5, "method": "ask", "params": ask}));
    shows(&mut terminal, "Answer: ");
    terminal.send("jo\r").unwrap();
    heard(&run, "{\"answer\":\"jo\"}");
    let address = json!({"origin": "https://a.example", "reads": "devices", "reach": "gated"});
    run.notify("state", &json!({"state": "up", "addresses": [address]}));
    shows(&mut terminal, "https://a.example  (read by");
    terminal.send(b"\x03").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    let screen = shows(&mut terminal, "Not tested: rules");
    setup.has_printed(&screen);
    for line in [
        "ok       files",
        "Running it in the web role, with your options and its real provider. Press Ctrl+C to stop it.",
        "To run it as what else it supports: --role relay or --role hub.",
        "Answer: jo",
        "Stopping it. Press Ctrl+C again to end it at once",
        "ok       `start` with your options",
        "ok       states",
        "ok       addresses",
        "ok       prompts",
        "ok       keeps running",
    ] {
        assert!(screen.contains(line), "no {line:?} in\n{screen}");
    }
    assert!(!screen.contains("FAILED"), "{screen}");
    assert_eq!(screen.matches("ok       processes (rule 21)").count(), 2);
    assert_eq!(setup.stand_in.left_running(), [""; 0]);
}

/// Without a terminal it prints the same lines, each ended as a file's are,
/// and the status is 1 for a plugin that ended by itself.
#[test]
fn kit_04_without_a_terminal_it_reports_a_plugin_that_stopped() {
    let hub = "link = [\"hub\"]\n";
    let nth = live_run(hub);
    let setup = Setup::declaring(hub);
    setup.stand_in.always(exact().resolving(Resolve::Silent));
    let ran = setup.run_while(&["p", "c", "-l", "-a", "my-pc:7222", "t", "foo"], || {
        let run = setup.stand_in.wait_for_run(nth);
        run.wait_for_message("resolve");
        run.offer(&json!([{"host": "100.64.0.1", "port": 7222}]));
        // Once this is answered, all before it has been read.
        let ask = json!({"text": "Who?", "hidden": false});
        run.send(&json!({"jsonrpc": "2.0", "id": 5, "method": "ask", "params": ask}));
        heard(&run, "\"unsupported\"");
        run.crash();
    });
    let live = "
Running it as the hub end, with your options and its real provider. Press Ctrl+C to stop it.
There is no terminal here, so a question or a sign-in message of the plugin's is not shown.

  0:00  Started: it accepted your options
  0:00  Asked where my-pc:7222 is: dial 100.64.0.1:7222
  0:00  Stopped by itself: it exited unexpectedly

ok       `start` with your options
ok       order (rule 2)
ok       messages (rule 1)
skipped  states: it sent none
skipped  prompts: none was shown
ok       `resolve`
FAILED   keeps running: expected a plugin that runs until it is stopped; seen: it exited unexpectedly
skipped  `stop` (rule 21): it was not left to stop by itself
ok       processes (rule 21)

Not tested: ";
    assert!(ran.stdout.contains(live), "{}", ran.stdout);
    assert_eq!((ran.code, ran.stderr.as_str()), (Some(1), ""));
}

/// What a wrong word after `--role` or `--address` is told.
#[test]
fn kit_04_a_role_or_address_that_is_none_is_an_error() {
    let setup = Setup::installed();
    let long = "a".repeat(256);
    let shape = "--address must be 1 to 255 printable ASCII characters with no space";
    for (more, sentence) in [
        (
            ["--role", "server"].as_slice(),
            "unknown role 'server'; the roles are: web, relay, hub",
        ),
        (&["--address", "a b"], shape),
        (&["--address", &long], shape),
        (
            &["--address", "box", "--role", "web"],
            "--address is for the hub end: use it with --role hub",
        ),
        (
            &["--address", "box", "--role", "relay"],
            "--address is for the hub end: use it with --role hub",
        ),
    ] {
        let ran = setup.run(&[&LIVE, more].concat());
        assert_eq!(ran.stderr, format!("climon2: error: {sentence}\n"));
        assert_eq!((ran.code, ran.stdout.as_str()), (Some(125), ""));
    }
    assert!(setup.stand_in.runs().is_empty());
}

/// With no metadata file there is no role to run it in: the report is the
/// default one, and fails.
#[test]
fn kit_04_a_plugin_with_no_role_is_not_run() {
    let setup = Setup::installed();
    fs::remove_file(setup.metadata()).unwrap();
    let ran = setup.run(&LIVE);
    assert_eq!(ran.code, Some(1));
    assert!(ran.stdout.contains("FAILED   files"), "{}", ran.stdout);
    let why = "It was not started: climon2 cannot tell which roles it supports.";
    assert!(ran.stdout.contains(why), "{}", ran.stdout);
}
