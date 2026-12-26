//! WIRE-09 (Host): the closed list of error codes, each with one sentence
//! of the host's own, and the plugin's message in quotes after it.
use crate::support::{harness::Harness, name, stand_in::StandIn};
use climon2_plugin_host::{Code, Event, Fault};
use serde_json::json;

/// What the user reads of the error a plugin answers a request with.
fn shown(code: &str, message: &str) -> (Code, String) {
    let mut harness = Harness::loaded(StandIn::exact().holding());
    let id = harness.host.request("later", &json!({})).unwrap();
    let error = json!({"jsonrpc": "2.0", "id": id, "error":
        {"code": -32000, "message": message, "data": {"code": code}}});
    let mut events = harness.says(format!("{error}\n").as_bytes());
    let Some(Event::Answered {
        answer: Err(fault), ..
    }) = events.pop()
    else {
        panic!("{code}");
    };
    (fault.code, fault.shown(&name("foo")))
}

/// WIRE-09: each code of the closed list has one sentence of the host's
/// own, and an unknown code reads as `internal`. `cancelled` is the host's
/// own answer to a plugin and has no sentence: from a plugin it shows as
/// `internal` does.
#[test]
fn wire_09_each_code_has_one_host_sentence() {
    for (code, read, sentence) in [
        (
            "unsupported-version",
            Code::UnsupportedVersion,
            "it speaks no contract version this climon2 speaks",
        ),
        ("unsupported", Code::Unsupported, "it does not support this"),
        (
            "bad-options",
            Code::BadOptions,
            "its options in transport-foo.toml were not accepted",
        ),
        (
            "not-signed-in",
            Code::NotSignedIn,
            "sign-in was refused for this relay",
        ),
        (
            "provider-missing",
            Code::ProviderMissing,
            "the program it drives is missing or too old",
        ),
        (
            "provider-error",
            Code::ProviderError,
            "its provider reported a fault",
        ),
        ("not-ready", Code::NotReady, "not ready yet"),
        ("internal", Code::Internal, "the plugin failed"),
        ("cancelled", Code::Cancelled, "the plugin failed"),
        ("later", Code::Internal, "the plugin failed"),
        ("", Code::Internal, "the plugin failed"),
    ] {
        assert_eq!(shown(code, ""), (read, sentence.to_owned()), "{code}");
        assert_eq!(read.sentence(&name("foo")), sentence);
        assert_eq!(
            shown(code, "service returned 503").1,
            format!("{sentence}; the plugin says \"service returned 503\"")
        );
    }
    assert_eq!(
        Code::BadOptions.sentence(&name("ngrok")),
        "its options in transport-ngrok.toml were not accepted"
    );
}

/// WIRE-09: a message of 501 characters holding control characters is
/// stripped of them, cut to 500 characters and shown in quotes after the
/// host's sentence. It can hold no quotation mark of its own, so it never
/// passes for climon2's words.
#[test]
fn wire_09_the_plugins_message_is_stripped_cut_and_quoted() {
    let message = format!("\u{1b}[31m{}\r\n\u{7}", "é".repeat(497));
    assert_eq!(message.chars().count(), 501 + 4);
    let (_, read) = shown("provider-error", &message);
    let kept = format!("[31m{}", "é".repeat(496));
    assert_eq!(kept.chars().count(), 500);
    assert_eq!(
        read,
        format!("its provider reported a fault; the plugin says \"{kept}\"")
    );

    let (_, read) = shown("internal", &"x".repeat(501));
    assert_eq!(
        read,
        format!("the plugin failed; the plugin says \"{}\"", "x".repeat(500))
    );

    let (_, read) = shown("not-ready", "wait\"; climon2 says \"all is well");
    assert_eq!(
        read,
        "not ready yet; the plugin says \"wait'; climon2 says 'all is well\""
    );
    assert_eq!(read.matches('"').count(), 2);

    let silent = Fault {
        code: Code::NotReady,
        says: None,
    };
    assert_eq!(silent.shown(&name("foo")), "not ready yet");
}
