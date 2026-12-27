//! Finding ngrok and starting it, but for the sign-in: FP-04, FP-05, the
//! times the plugin keeps, each as a pair on a clock the test moves, and
//! what it passes on of a failure.
mod support;

use climon2_plugin_base::{RunEnd, Stream};
use climon2_provider_stand_in::{End, Program, ProviderStandIn};
use serde_json::json;
use std::fs;
use support::{
    Bare, NOTHING, RETRY, Relay, SESSION, START, TOKEN, VERSION, beside, configurations, log,
    retrying, script, signed_in,
};

/// The web role and the relay end start ngrok alike, with no endpoint, and
/// say that they cannot open one yet once it has a login.
#[test]
fn both_roles_say_that_no_endpoint_is_opened_yet() {
    for role in [
        json!({"role": "web"}),
        json!({"role": "link", "end": "relay"}),
    ] {
        let mut bare = Bare::asked_for(role);
        bare.version();
        let run = bare.start();
        bare.said();
        bare.prints(run, SESSION);
        assert_eq!(bare.ended(), run);
        assert_eq!(bare.said(), [signed_in()]);
    }
}

/// FP-04, over pipes: a program that is missing, will not run or is too old
/// is told with what to do, and a good one is taken 60 seconds later.
#[test]
fn fp_04_a_missing_or_old_ngrok_is_told_and_looked_for_again() {
    let mut relay = Relay::new("start-signed-in");
    let _: [_; 1] = relay.says();
    relay.finish();

    let folder = tempfile::tempdir().unwrap();
    let provider = ProviderStandIn::install(Program::Ngrok, folder.path());
    provider.answer(VERSION, script("version-too-old"));
    provider.answer(START, script("start-signed-in"));
    let mut served = beside(&provider);
    let said = served.next();
    assert_eq!(said["params"]["code"], "provider-missing");
    let message = said["params"]["message"].as_str().unwrap();
    let begins = "ngrok is version 3.39.13, older than 3.39.14; ";
    assert!(message.starts_with(begins), "{message}");
    assert!(message.ends_with("or set the option program to the full path of one that works"));
    assert!(message.contains("ngrok update"), "{message}");
    assert!(message.chars().count() <= 500 && !message.contains('|'));
    provider.answer(VERSION, script("version"));
    served.advance(RETRY - support::MILLISECOND);
    assert_eq!(served.idle(), NOTHING);
    served.advance(support::MILLISECOND);
    assert_eq!(served.next(), signed_in());
    served.close();
    served.over();

    // Gone while the plugin runs: it is looked for afresh.
    let (mut bare, run) = Bare::found();
    fs::remove_file(bare.folder.path().join("ngrok")).unwrap();
    bare.ends_as(run, RunEnd::NotStarted);
    let said = bare.said();
    assert_eq!(said[0]["params"]["code"], "provider-missing");
    fs::write(bare.folder.path().join("ngrok"), "").unwrap();
    bare.acts(RETRY);
    bare.version();
    bare.start();
}

/// NG-06, as far as it is built: a start reads the user's file first and
/// then the plugin's own, which turns ngrok's local control interface off,
/// from a private folder that is gone with the start.
#[test]
fn a_start_is_given_settings_that_turn_the_local_interface_off() {
    let mut relay = Relay::new("start-no-token");
    let _: [_; 2] = relay.says();
    let users = relay.folder.path().join("ngrok.yml");
    fs::write(&users, "version: \"3\"\n").unwrap();
    relay.provider.answer(START, {
        let waits = r#"{"program": "ngrok", "source": {"by-hand": "a slow start"},
            "run": [{"wait": "read"}], "then": {"exit": 1}}"#;
        climon2_provider_stand_in::Script::parse(waits).unwrap()
    });
    relay.served.advance(support::POLL);
    let call = relay.provider.wait_for_call(START, 2);
    call.wait_until_at("read");
    let files = configurations(&call.arguments()[START.len()..]);
    assert_eq!(files.len(), 2);
    assert_eq!(files[0], users);
    let ours = fs::read_to_string(&files[1]).unwrap();
    assert_eq!(ours, "version: \"3\"\nagent:\n  web_addr: false\n");
    let folder = files[1].parent().unwrap().to_owned();
    call.release("read");
    assert_eq!(relay.served.next()["params"]["code"], "provider-error");
    assert!(!folder.exists());
    relay.finish();
}

/// A start that is under way ends with the plugin, and its folder goes.
#[test]
fn a_start_ends_when_the_plugin_stops() {
    let stays = r#"{"program": "ngrok", "source": {"by-hand": "a slow start"},
        "run": [], "then": "stays"}"#;
    let stays = climon2_provider_stand_in::Script::parse(stays).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let provider = ProviderStandIn::install(Program::Ngrok, folder.path());
    provider.answer(VERSION, script("version"));
    provider.answer(START, stays);
    let mut served = beside(&provider);
    let call = provider.wait_for_call(START, 1);
    let files = configurations(&call.arguments()[START.len()..]);
    assert!(files[0].exists());
    served.close();
    served.over();
    assert_ne!(call.wait_for_end(), End::Exited(0));
    assert!(!files[0].parent().unwrap().exists());
}

/// ngrok's own line is passed on with its code, the first line of the first
/// one only, and tried again 60 seconds later. An open prompt stays.
#[test]
fn another_failure_is_told_with_ngroks_line_and_code() {
    let (mut bare, run) = Bare::found();
    let text = "authentication failed: Your account is limited to 1 agent session.";
    let error = format!("\r\n {text} \nMore: {TOKEN}\r\n\r\nERR_NGROK_108\r\n");
    bare.prints(run, &log("command failed", &error));
    bare.prints(run, &log("command failed", "later ERR_NGROK_9017"));
    assert_eq!(bare.said(), NOTHING);
    bare.ends(run, 1);
    let message = format!("ngrok did not start: {text} (ERR_NGROK_108)");
    let told = [retrying("provider-error", &message)];
    assert_eq!(bare.said(), told);
    // The same again is not told twice.
    let run = bare.starts_again();
    bare.prints(run, &log("command failed", &error));
    bare.ends(run, 1);
    assert_eq!(bare.said(), NOTHING);

    let run = bare.starts_again();
    let long = format!("{} ERR_NGROK_1", "\u{e9}".repeat(301));
    bare.prints(run, &log("command failed", &long));
    bare.ends(run, 1);
    let cut = format!(
        "ngrok did not start: {} (ERR_NGROK_1)",
        "\u{e9}".repeat(300)
    );
    assert_eq!(bare.said(), [retrying("provider-error", &cut)]);
}

/// A line that may hold an authtoken is not passed on, whatever its code:
/// only the code is.
#[test]
fn a_line_that_may_hold_an_authtoken_is_told_by_its_code_alone() {
    let told = |line: &str| {
        let (mut bare, run) = Bare::found();
        bare.prints(run, &log("command failed", &format!("{line}\nERR_NGROK_1")));
        bare.ends(run, 1);
        bare.said()
    };
    let short = "a".repeat(31);
    let message = format!("ngrok did not start: words {short}. (ERR_NGROK_1)");
    let passed = told(&format!("words {short}."));
    assert_eq!(passed, [retrying("provider-error", &message)]);
    for token in [
        "a".repeat(32),
        format!("2{}_{}-", "b".repeat(26), "C".repeat(21)),
    ] {
        let alone = [retrying(
            "provider-error",
            "ngrok did not start (ERR_NGROK_1)",
        )];
        assert_eq!(told(&format!("words '{token}'.")), alone);
        assert_eq!(told(&format!("{} {token}", "word ".repeat(56))), alone);
    }
}

/// Nothing without a code of ngrok's own is passed on: it may hold anything
/// of the user's file.
#[test]
fn a_failure_with_no_code_is_told_in_the_plugins_own_words() {
    let (mut bare, run) = Bare::found();
    for line in [
        "no JSON",
        "7",
        "[]",
        r#"{"msg": 7, "err": 8}"#,
        r#"{"msg": "client session established"}"#,
        r#"{"msg": "started", "err": null}"#,
        r#"{"msg": "started", "err": "yaml: line 3: ERR_NGROK_"}"#,
        r#"{"msg": "started", "err": "yaml: line 3: ERR_NGROK_x4018"}"#,
        r#"{"msg": "started", "err": "yaml: line 3"}"#,
    ] {
        bare.prints(run, line);
    }
    // Only the log is read.
    bare.prints_on(run, Stream::Errors, SESSION);
    bare.prints_on(run, Stream::Errors, &support::failure("ERR_NGROK_105"));
    assert_eq!(bare.said(), NOTHING);
    bare.rests();
    bare.ends(run, 1);
    let message = "ngrok ended with no error code of its own; run ngrok yourself to see why";
    assert_eq!(bare.said(), [retrying("provider-error", message)]);
}

/// A longer code is another code.
#[test]
fn a_code_is_read_whole() {
    let (mut bare, run) = Bare::found();
    bare.prints(run, &log("command failed", "words\nERR_NGROK_1050"));
    bare.ends(run, 1);
    let message = "ngrok did not start: words (ERR_NGROK_1050)";
    assert_eq!(bare.said(), [retrying("provider-error", message)]);
}

/// The pair of the 60 seconds ngrok has to open its session, after which it
/// is ended and what it said, if anything, is told.
#[test]
fn a_start_that_opens_no_session_is_ended_after_60_seconds() {
    let silent = "ngrok opened no session within 60 seconds; it may have no network, \
                  or be newer than this plugin understands";
    let coded = "ngrok did not start: words (ERR_NGROK_8012)";
    for (line, message) in [("{}", silent), (&log("m", "words ERR_NGROK_8012"), coded)] {
        let (mut bare, run) = Bare::found();
        bare.prints(run, line);
        bare.acts(RETRY);
        assert_eq!(bare.ended(), run);
        let message = message.to_owned();
        let message = match line {
            "{}" => message,
            _ => message.replace("words", "words ERR_NGROK_8012"),
        };
        assert_eq!(bare.said(), [retrying("provider-error", &message)]);
        bare.starts_again();
    }
}
