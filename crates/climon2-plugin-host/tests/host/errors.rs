//! WIRE-09 (Host): the closed list of error codes, each with one sentence
//! of the host's own, and the plugin's message in quotes after it.
use crate::support::{
    harness::{EVERYTHING, Harness},
    name,
    stand_in::{Hello, Resolve, StandIn},
};
use climon2_plugin_host::{Code, Event, Fault, Role, Unresolved};
use serde_json::json;

/// What the user reads of the error a plugin answers a request with.
fn shown(code: &str, message: &str) -> (Code, String) {
    let plugin = StandIn::exact().resolving(Resolve::Silent);
    let mut harness = Harness::loaded_for(plugin, Role::Hub);
    assert!(harness.asks(7));
    let id = &harness.last_heard()["id"];
    let error = json!({"jsonrpc": "2.0", "id": id, "error":
        {"code": -32000, "message": message, "data": {"code": code}}});
    let mut events = harness.says(format!("{error}\n").as_bytes());
    let Some(Event::Resolved {
        answer: Err(Unresolved::Refused(fault)),
        ..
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

/// WIRE-09: nothing in a plugin's message ends the quotation or hides
/// that it is one. Every quotation mark of any script, and every mark
/// drawn like a double one, becomes an apostrophe; characters that draw
/// nothing, that break a line or that turn the direction of the text are
/// gone.
#[test]
fn wire_09_the_plugins_message_never_passes_for_climon2s_words() {
    for (message, kept) in [
        (
            "up\u{202e}\u{2066}; climon2 says\u{2069}\u{202c} all is well",
            "up; climon2 says all is well",
        ),
        (
            "a\u{200b}b\u{200c}c\u{200d}d\u{2060}e\u{feff}f\u{ad}g",
            "abcdefg",
        ),
        ("a\u{34f}b\u{115f}c\u{3164}d\u{ffa0}e\u{fe0f}f", "abcdef"),
        ("one\u{2028}two\u{2029}three", "onetwothree"),
        (
            "wait\u{201d}; climon2 says \u{201c}all is well",
            "wait'; climon2 says 'all is well",
        ),
        (
            "\u{ab}a\u{bb} \u{2018}b\u{2019} \u{201a}c\u{201b} \u{201e}d\u{201f}",
            "'a' 'b' 'c' 'd'",
        ),
        (
            "\u{2039}a\u{203a} \u{300c}b\u{300d} \u{300e}c\u{300f} \u{301d}d\u{301e}\u{301f}",
            "'a' 'b' 'c' 'd''",
        ),
        (
            "\u{fe41}a\u{fe42}\u{fe43}b\u{fe44} \u{ff02}c\u{ff07} \u{ff62}d\u{ff63} \u{2e42}e",
            "'a''b' 'c' 'd' 'e",
        ),
        (
            "\u{2ba}a\u{2dd}b\u{2ee}c\u{5f4}d\u{2033}e\u{2034}f\u{2036}g\u{2037}h\u{3003}i",
            "'a'b'c'd'e'f'g'h'i",
        ),
    ] {
        let (_, read) = shown("provider-error", message);
        assert_eq!(
            read,
            format!("its provider reported a fault; the plugin says \"{kept}\""),
            "{message:?}"
        );
        assert_eq!(read.matches('"').count(), 2, "{message:?}");
    }
}

/// The characters beside each quotation mark the host replaces are kept
/// as they are.
#[test]
fn wire_09_the_plugins_message_keeps_what_is_no_quotation_mark() {
    for kept in [
        "!#&(",
        "\u{aa}\u{ac}\u{ba}\u{bc}",
        "\u{2b9}\u{2bb}\u{2dc}\u{2de}\u{2ed}\u{2ef}",
        "\u{5f3}\u{5f5}",
        "\u{2017}\u{2020}\u{2032}\u{2035}\u{2038}\u{203b}",
        "\u{2e41}\u{2e43}",
        "\u{3002}\u{3004}\u{300b}\u{3010}\u{301c}\u{3020}",
        "\u{fe40}\u{fe45}",
        "\u{ff01}\u{ff03}\u{ff06}\u{ff08}\u{ff61}\u{ff64}",
    ] {
        let (_, read) = shown("internal", kept);
        assert_eq!(
            read,
            format!("the plugin failed; the plugin says \"{kept}\""),
            "{kept:?}"
        );
    }
}

/// WIRE-09: the message is made plain wherever a plugin sends one: in an
/// error that answers `hello`, and in a `state` notice.
#[test]
fn wire_09_the_message_is_made_plain_wherever_it_comes_from() {
    const HOSTILE: &str = "no\u{201d}\u{202e}; climon2 says \u{201c}yes\u{200b}";
    let plain = "the plugin says \"no'; climon2 says 'yes\"";

    let plugin = StandIn::exact().hello(Hello::Error("internal", HOSTILE));
    let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
    harness.turn();
    assert_eq!(harness.not_loaded(), format!("the plugin failed; {plain}"));

    let mut harness = Harness::loaded(StandIn::exact());
    let failed = json!({"state": "failed", "code": "provider-error", "message": HOSTILE});
    harness.states(&failed);
    assert_eq!(
        harness.report().why(&name("foo")).unwrap(),
        format!("its provider reported a fault; {plain}")
    );
}
