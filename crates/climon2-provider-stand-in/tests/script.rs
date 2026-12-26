//! The script format: what a file must say to be played.

use climon2_provider_stand_in::Script;

fn parse(source: &str) -> Result<Script, String> {
    let run = r#""run": [{ "stdout": "1.104.2\n" }], "then": { "exit": 0 }"#;
    Script::parse(&format!(r#"{{ "program": "tailscale", {source} {run} }}"#))
}

fn refused(source: &str) {
    let why = parse(source).expect_err(source);
    assert!(
        why.contains("`source` names the version"),
        "{source}: {why}"
    );
}

#[test]
fn a_script_that_does_not_say_where_it_comes_from_is_refused() {
    refused("");
    refused(r#""source": null,"#);
    refused(r#""source": {},"#);
    refused(r#""source": { "recorded": {} },"#);
    refused(r#""source": { "recorded": { "version": "1.104.2", "arguments": [] } },"#);
    refused(r#""source": { "recorded": { "platform": "linux-x86_64", "arguments": [] } },"#);
    refused(
        r#""source": { "recorded": { "version": " ", "platform": "linux-x86_64", "arguments": [] } },"#,
    );
    refused(
        r#""source": { "recorded": { "version": "1.104.2", "platform": "", "arguments": [] } },"#,
    );
    refused(r#""source": "by-hand","#);
    refused(r#""source": { "by-hand": "" },"#);
}

#[test]
fn a_recorded_script_and_one_marked_as_written_by_hand_are_read() {
    let recorded =
        r#"{ "version": "1.104.2", "platform": "linux-x86_64", "arguments": ["version"] }"#;
    parse(&format!(r#""source": {{ "recorded": {recorded} }},"#)).unwrap();
    parse(r#""source": { "by-hand": "measured for #934" },"#).unwrap();
}

#[test]
fn a_script_with_a_step_or_a_key_it_does_not_know_is_refused() {
    let parse = |rest: &str| {
        Script::parse(&format!(
            r#"{{ "program": "ssh", "source": {{ "by-hand": "x" }}, {rest} }}"#
        ))
    };
    parse(r#""run": [], "then": "stays""#).unwrap();
    parse(r#""run": [{ "sleep": 5 }], "then": "stays""#).unwrap_err();
    parse(r#""run": [], "then": "stays", "signal": {}"#).unwrap_err();
    parse(r#""run": []"#).unwrap_err();
    parse(r#""run": [], "then": { "exit": 256 }"#).unwrap_err();
}

#[test]
fn two_waits_of_one_name_are_refused() {
    let why = Script::parse(
        r#"{ "program": "ssh", "source": { "by-hand": "x" },
             "run": [{ "wait": "go" }], "then": "stays",
             "signals": { "SIGINT": { "run": [{ "wait": "go" }], "then": "dies" } } }"#,
    )
    .unwrap_err();
    assert_eq!(why, "two waits are named `go`");
}

#[test]
#[should_panic(expected = "absent.json")]
fn a_script_file_that_is_not_there_is_named() {
    Script::read(std::path::Path::new("absent.json"));
}
