//! The hub end over pipes, with no host's code: a provider stand-in plays
//! `devtunnel` 1.0.2214, and the plugin's clock is the test's.
mod support;

use climon2_provider_stand_in::{Program, ProviderStandIn, Script};
use climon2_transport_devtunnel::{Devtunnel, PLUGIN};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};
use support::{
    Bare, Hub, LOGGED_IN, MILLISECOND, NOT_LOGGED_IN, NOTHING, PATIENCE, POLL, RECHECK, Served,
    USER, VERSION, needed, provider, ready, retrying, script, state, up,
};

/// The code and the message with which a relay is refused.
fn refusal(served: &mut Served) -> (String, String) {
    let asked = json!({"relay": "5f0c", "address": "joyful-horse-4mqvwdx.eun1", "label": "my box"});
    let answer = served.ask("resolve", asked);
    let text = |value: &Value| {
        value
            .as_str()
            .unwrap_or_else(|| panic!("{answer}"))
            .to_owned()
    };
    let error = &answer["error"];
    (text(&error["data"]["code"]), text(&error["message"]))
}

fn not_ready() -> (String, String) {
    ("not-ready".to_owned(), String::new())
}

/// A script nobody recorded, which prints `run` and exits with `code`.
fn written(run: Value, code: i32) -> Script {
    let source = json!({"by-hand": "an answer no devtunnel was seen to give"});
    let script = json!({"program": "devtunnel", "source": source,
        "run": run, "then": {"exit": code}});
    Script::parse(&script.to_string()).unwrap()
}

/// The hub end is `up` once the program is there and a user is signed in,
/// and says `ready` each time it comes up. Until #2424 no relay is reached:
/// one is `not-ready` before that and `unsupported` after it, and nothing
/// is started or left for it.
#[test]
fn the_hub_end_is_up_once_a_user_is_signed_in_and_reaches_no_relay_yet() {
    let mut hub = Hub::new("user-not-logged-in");
    assert_eq!(hub.served.next(), needed(None));
    assert_eq!(hub.served.next()["method"], "show");
    assert_eq!(refusal(&mut hub.served), not_ready());
    hub.becomes("user-logged-in");
    // The prompt of the sign-in is withdrawn first.
    assert_eq!(hub.served.next()["method"], "prompt-done");
    assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
    let (code, message) = refusal(&mut hub.served);
    assert_eq!(code, "unsupported");
    let not_built = "this climon2 cannot reach a relay through a dev tunnel yet";
    assert_eq!(message, not_built);
    hub.served.notify("release", json!({"relay": "5f0c"}));
    assert_eq!(hub.served.idle(), NOTHING);

    hub.becomes("user-unreachable");
    let unreachable = "devtunnel did not answer: \
                       Network is unreachable (global.rel.tunnels.api.visualstudio.com:443)";
    assert_eq!(hub.served.next(), retrying("provider-error", unreachable));
    assert_eq!(refusal(&mut hub.served), not_ready());
    hub.becomes("user-logged-in");
    assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);

    // Nothing it ran creates, changes or opens anything, and no variable
    // of its own went with a run.
    for call in hub.provider.calls() {
        let arguments = call.arguments();
        let known = [VERSION, USER, support::LOGIN];
        assert!(
            known.iter().any(|known| arguments == *known),
            "{arguments:?}"
        );
    }
    hub.finish();
}

/// DT-01: exit code 3 mid-run, and every status but the one, is
/// `sign-in-needed`; never an error.
#[test]
fn dt_01_no_login_is_sign_in_needed_however_devtunnel_says_it() {
    let mut hub = Hub::signed_in();
    hub.becomes("user-login-required");
    assert_eq!(hub.served.next(), needed(None));
    hub.finish();

    for status in ["Not logged in", "Login token expired", "logged in", ""] {
        let mut hub = Hub::signed_in();
        let answer = json!({"status": status, "username": "user@example.com"});
        let answer = format!("{answer:#}\n");
        hub.provider
            .answer(USER, written(json!([{"stdout": answer}]), 0));
        hub.served.advance(POLL);
        assert_eq!(hub.served.next(), needed(None), "{status}");
        hub.finish();
    }
}

#[test]
fn an_answer_that_does_not_come_is_retrying_with_devtunnels_own_line() {
    let mut hub = Hub::signed_in();
    let long = format!("  {}\n", "x".repeat(301));
    let unknown = "devtunnel's answer is not in a form this plugin knows; \
                   it may be newer than this plugin understands";
    for (run, code, message) in [
        (json!([]), 1, "devtunnel did not answer".to_owned()),
        (
            json!([{"stdout": "{\"status\": \"Logged in\"}\n"}]),
            1,
            "devtunnel did not answer".to_owned(),
        ),
        (
            json!([{"stderr": "\n  \n"}, {"stderr": long}, {"stderr": "more\n"}]),
            2,
            format!("devtunnel did not answer: {}", "x".repeat(300)),
        ),
        (json!([]), 0, unknown.to_owned()),
        (json!([{"stdout": "{}\n"}]), 0, unknown.to_owned()),
        (
            json!([{"stdout": "{\"status\": 1}\n"}]),
            0,
            unknown.to_owned(),
        ),
        (json!([{"stdout": "Logged in\n"}]), 0, unknown.to_owned()),
        (json!([{"stdout": "}{\n"}]), 0, unknown.to_owned()),
    ] {
        hub.provider.answer(USER, written(run, code));
        hub.served.advance(POLL);
        assert_eq!(hub.served.next(), retrying("provider-error", &message));
        assert_eq!(refusal(&mut hub.served), not_ready());
        hub.becomes("user-logged-in");
        assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
    }
    // The answer is read whatever the program prints around it.
    hub.becomes("user-unreachable");
    hub.served.next();
    let noisy = "A newer version is available.\n{\"status\": \"Logged in\"}\nBye.\n";
    hub.provider
        .answer(USER, written(json!([{"stdout": noisy}]), 0));
    hub.served.advance(POLL);
    assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
    hub.finish();
}

/// A program that hangs is ended, and asked again.
#[test]
fn an_answer_that_hangs_counts_as_none_after_15_seconds() {
    let mut hub = Hub::signed_in();
    let hangs = json!({"program": "devtunnel", "source": {"by-hand": "a hung program"},
        "run": [], "then": "stays"});
    hub.provider
        .answer(USER, Script::parse(&hangs.to_string()).unwrap());
    hub.served.advance(POLL);
    let call = hub.provider.wait_for_call(USER, 2);
    hub.served.advance(PATIENCE - MILLISECOND);
    assert_eq!(refusal(&mut hub.served).0, "unsupported");
    assert_eq!(call.end(), None);
    hub.served.advance(MILLISECOND);
    let silent = retrying("provider-error", "devtunnel did not answer");
    assert_eq!(hub.served.next(), silent);
    call.wait_for_end();
    hub.becomes("user-logged-in");
    assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
    hub.finish();
}

/// The sentence FP-04 describes, for a program with `wrong`.
fn missing(wrong: &str) -> Value {
    let fix = match std::env::consts::OS {
        "macos" => {
            "install it with: brew install --cask devtunnel \
             (to upgrade: brew upgrade --cask devtunnel)"
        }
        "windows" => {
            "install it with: winget install Microsoft.devtunnel \
             (to upgrade: winget upgrade Microsoft.devtunnel)"
        }
        _ => {
            "install a recent one as \
             https://learn.microsoft.com/azure/developer/dev-tunnels/get-started says"
        }
    };
    let message =
        format!("{wrong}; {fix}, or set the option program to the full path of one that works");
    assert!(message.chars().count() <= 500 && !message.contains(['\n', '|']));
    retrying("provider-missing", &message)
}

/// FP-04 and DT-09: absent, not runnable and one version too old. A good
/// program is found at the 60-second check, not before it, with no
/// restart.
#[test]
fn fp_04_a_missing_program_is_looked_for_every_60_seconds() {
    for wrong in [
        "devtunnel was not found",
        "devtunnel cannot be run",
        "devtunnel is version 1.0.2213, older than 1.0.2214",
    ] {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join(Program::Devtunnel.file_name());
        let mut old = None;
        if wrong.contains("run") {
            fs::write(&program, "no program").unwrap();
        } else if wrong.contains("older") {
            let provider = ProviderStandIn::install(Program::Devtunnel, folder.path());
            provider.answer(VERSION, script("version-too-old"));
            old = Some(provider);
        }
        let mut served = Served::hub::<Devtunnel>(&PLUGIN, json!({"program": program}));
        assert_eq!(served.next(), state(json!({"state": "starting"})));
        assert_eq!(served.next(), missing(wrong));
        assert_eq!(refusal(&mut served), not_ready());
        let calls = old.as_ref().map_or(0, |provider| provider.calls().len());
        drop(old);
        let provider = provider(folder.path(), "user-logged-in");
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

/// The version is read from what `devtunnel --version` of 1.0.2214 prints,
/// with the service in reach and without it.
#[test]
fn the_version_is_read_with_and_without_the_service_in_reach() {
    for version in ["version", "version-no-network"] {
        let mut hub = Hub::new("user-logged-in");
        assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
        hub.provider.answer(VERSION, script(version));
        fs::remove_file(hub.provider.path()).unwrap();
        hub.served.advance(POLL);
        assert_eq!(hub.served.next(), missing("devtunnel was not found"));
        let folder = hub.provider.path().parent().unwrap().to_owned();
        let again = ProviderStandIn::install(Program::Devtunnel, &folder);
        again.answer(VERSION, script(version));
        again.answer(USER, script("user-logged-in"));
        hub.served.advance(RECHECK);
        assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
        assert_eq!(again.wait_for_call(VERSION, 1).arguments(), VERSION);
        again.wait_for_call(USER, 1);
        hub.finish();
    }
}

/// The pairs of the 5-second poll and of the 60-second recheck.
#[test]
fn the_user_is_asked_for_every_5_seconds_and_a_missing_program_every_60() {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("devtunnel");
    let mut bare = Bare::started(&program);
    assert!(bare.session.asked().is_none());
    fs::write(&program, "").unwrap();
    bare.acts(RECHECK);
    let run = bare.asked(VERSION);
    assert_eq!(bare.session.wakes(), Some(bare.now + PATIENCE));
    bare.answers(run, "Tunnel CLI version: 1.0.2214+0123456789");
    // Signed out, the sign-in begins and the poll goes on beside it; with
    // a login again, the sign-in is ended.
    for (user, sign_in) in [(LOGGED_IN, false), (NOT_LOGGED_IN, true), (LOGGED_IN, true)] {
        let run = bare.asked(USER);
        assert_eq!(bare.session.wakes(), Some(bare.now + PATIENCE));
        bare.now += Duration::from_secs(2);
        bare.answers(run, user);
        assert_eq!(bare.session.asked().is_some(), sign_in);
        bare.acts(POLL);
    }
}

/// An answer that changes nothing says nothing.
#[test]
fn a_state_is_said_once_and_ready_only_when_a_login_appears() {
    let mut bare = Bare::watching();
    for (user, said) in [
        (LOGGED_IN, vec![up(), ready()]),
        (LOGGED_IN, vec![]),
        (NOT_LOGGED_IN, vec![needed(None)]),
        (NOT_LOGGED_IN, vec![]),
        (LOGGED_IN, vec![up(), ready()]),
    ] {
        assert_eq!(bare.user(user), said, "{user}");
        while bare.session.asked().is_some() {}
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
    let decoys = [here, &bin].map(|folder| ProviderStandIn::install(Program::Devtunnel, folder));
    let provider = provider(on_path, "user-logged-in");
    let path = ["", ".", "bin"].map(PathBuf::from).into_iter();
    let path = std::env::join_paths(path.chain([on_path.to_owned()])).unwrap();
    let mut plugin = Command::new(env!("CARGO_BIN_EXE_climon2-transport-devtunnel"))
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
