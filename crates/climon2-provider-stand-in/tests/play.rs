//! What a plugin sees of a provider stand-in, and what its test reads in
//! the record, on every platform.

mod support;

use climon2_provider_stand_in::{End, Program, ProviderStandIn};
use std::{io::Read, process::Command};
use support::{line, script, script_of, start, tailscale};

#[test]
fn a_script_is_played_exactly_under_each_providers_name() {
    let folder = tempfile::tempdir().unwrap();
    for program in Program::ALL {
        let provider = ProviderStandIn::install(program, folder.path());
        let run = r#""run": [
            { "stdout": "one\r\n" }, { "stderr": "warning\n" },
            { "stdout": "caf\u00e9 \u001b[1m" }, { "stdout": "no line ending" }
        ], "then": { "exit": 3 }"#;
        provider.answer(&[], script_of(program, run));

        let output = Command::new(folder.path().join(program.file_name()))
            .output()
            .unwrap();

        assert_eq!(
            output.stdout,
            "one\r\ncafé \x1b[1mno line ending".as_bytes()
        );
        assert_eq!(output.stderr, b"warning\n");
        assert_eq!(output.status.code(), Some(3));
        let calls = provider.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].end(), Some(End::Exited(3)));
    }
}

#[test]
fn the_record_holds_the_arguments_and_the_environment_asked_for() {
    let (_folder, provider) = tailscale();
    provider.answer(&["serve"], script(r#""run": [], "then": { "exit": 0 }"#));

    let status = Command::new(provider.path())
        .args(["serve", "--https=443", "", "two words"])
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env_remove("NGROK_AUTHTOKEN")
        .status()
        .unwrap();

    assert!(status.success());
    let call = provider.wait_for_call(&["serve"], 1);
    assert_eq!(call.arguments(), ["serve", "--https=443", "", "two words"]);
    assert_eq!(
        call.environment("SSH_ASKPASS_REQUIRE").as_deref(),
        Some("force")
    );
    assert_eq!(call.environment("NGROK_AUTHTOKEN"), None);
}

#[test]
fn a_wait_holds_the_run_until_the_test_releases_it() {
    let (_folder, provider) = tailscale();
    let run = r#""run": [
        { "stdout": "sign in\n" }, { "wait": "signed-in" },
        { "stdout": "up\n" }, { "wait": "lost" }
    ], "then": { "exit": 0 }"#;
    provider.answer(&["login"], script(run));

    let (mut child, mut stdout) = start(provider.path(), &["login"]);
    let call = provider.wait_for_call(&["login"], 1);
    call.wait_until_at("signed-in");
    assert_eq!(line(&mut stdout), "sign in\n");
    assert_eq!(call.end(), None);
    assert!(child.try_wait().unwrap().is_none());

    call.release("signed-in");
    assert_eq!(line(&mut stdout), "up\n");
    call.release("lost");
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_wait_released_before_the_run_gets_there_does_not_hold_it() {
    let (_folder, provider) = tailscale();
    let run = r#""run": [{ "wait": "first" }, { "wait": "second" }], "then": { "exit": 0 }"#;
    provider.answer(&[], script(run));
    let (mut child, _stdout) = start(provider.path(), &[]);
    let call = provider.wait_for_call(&[], 1);
    call.release("second");
    call.release("first");
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_killed_program_is_recorded_as_killed() {
    let (_folder, provider) = tailscale();
    provider.answer(
        &[],
        script(r#""run": [{ "stdout": "up\n" }], "then": "stays""#),
    );
    let (mut child, mut stdout) = start(provider.path(), &[]);
    assert_eq!(line(&mut stdout), "up\n");
    let call = provider.wait_for_call(&[], 1);
    assert_eq!(call.end(), None);
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(call.wait_for_end(), End::Killed);
}

#[test]
fn the_longest_words_that_fit_answer_and_can_be_answered_anew() {
    let (_folder, provider) = tailscale();
    let says = |text: &str| {
        let run = format!(r#""run": [{{ "stdout": "{text}" }}], "then": {{ "exit": 0 }}"#);
        script(&run)
    };
    provider.answer(&["status", "--json"], says("signed out"));
    provider.answer(&["status"], says("table"));
    provider.answer(&[], says("other"));
    let said = |arguments: &[&str]| {
        let output = Command::new(provider.path()).args(arguments).output();
        String::from_utf8(output.unwrap().stdout).unwrap()
    };
    assert_eq!(said(&["status", "--json"]), "signed out");
    assert_eq!(said(&["status"]), "table");
    assert_eq!(said(&["statusx"]), "other");

    provider.answer(&["status", "--json"], says("running"));
    assert_eq!(said(&["status", "--json"]), "running");
    let second = provider.wait_for_call(&["status", "--json"], 2);
    assert_eq!(second.arguments(), ["status", "--json"]);
    assert_eq!(provider.calls().len(), 4);
}

/// Calls the stand-in with words that nothing answers.
fn call_unanswered(provider: &ProviderStandIn) {
    provider.answer(&["status"], script(r#""run": [], "then": "stays""#));
    let output = Command::new(provider.path()).arg("up").output().unwrap();
    assert_eq!(output.status.code(), Some(125));
    let said = String::from_utf8(output.stderr).unwrap();
    assert!(
        said.contains(r#"no script answers a call with ["up"]"#),
        "{said}"
    );
}

#[test]
fn a_call_no_script_answers_fails_and_is_recorded() {
    let (_folder, provider) = tailscale();
    call_unanswered(&provider);
    let end = provider.calls()[0].end();
    assert!(matches!(end, Some(End::Refused(_))), "{end:?}");
}

#[test]
#[should_panic(expected = r#"no script answers a call with ["up"]"#)]
fn a_test_waiting_after_a_call_no_script_answers_fails_at_once() {
    let (_folder, provider) = tailscale();
    call_unanswered(&provider);
    provider.wait_for_call(&["status"], 1);
}

#[test]
#[should_panic(expected = "no wait `gone` in the script")]
fn a_wait_the_script_does_not_have_cannot_be_released() {
    let (_folder, provider) = tailscale();
    provider.answer(&[], script(r#""run": [], "then": "stays""#));
    let (_child, _stdout) = start(provider.path(), &[]);
    provider.wait_for_call(&[], 1).release("gone");
}

#[test]
#[should_panic(expected = "the script's program")]
fn another_programs_script_is_refused() {
    let (_folder, provider) = tailscale();
    provider.answer(
        &[],
        script_of(Program::Ngrok, r#""run": [], "then": "stays""#),
    );
}

#[test]
fn nothing_plays_on_once_the_test_dropped_its_stand_in() {
    let (folder, provider) = tailscale();
    provider.answer(
        &[],
        script(r#""run": [{ "stdout": "up\n" }], "then": "stays""#),
    );
    let (mut child, mut stdout) = start(provider.path(), &[]);
    assert_eq!(line(&mut stdout), "up\n");
    drop(provider);
    assert_eq!(child.wait().unwrap().code(), Some(125));
    assert_eq!(stdout.read(&mut [0]).unwrap(), 0);

    let late = Command::new(folder.path().join(Program::Tailscale.file_name()));
    let output = { late }.output().unwrap();
    assert_eq!(output.status.code(), Some(125));
}

/// What a provider's program starts is a call of its own.
#[test]
fn a_program_can_start_another_which_outlives_it() {
    let (_folder, provider) = tailscale();
    let run = r#""run": [{ "starts": "helper" }, { "stdout": "up\n" }], "then": { "exit": 0 }"#;
    provider.answer(&["serve"], script(run));
    let helps = r#""run": [{ "wait": "more" }], "then": { "exit": 5 }"#;
    provider.answer(&["helper"], script(helps));
    let (mut child, mut stdout) = start(provider.path(), &["serve"]);
    assert_eq!(line(&mut stdout), "up\n");
    assert!(child.wait().unwrap().success());
    let serve = provider.wait_for_call(&["serve"], 1);
    assert_eq!(serve.pid(), child.id());
    let helper = provider.wait_for_call(&["helper"], 1);
    assert_ne!(helper.pid(), serve.pid());
    assert_eq!(helper.end(), None);
    helper.release("more");
    assert_eq!(helper.wait_for_end(), End::Exited(5));
}
