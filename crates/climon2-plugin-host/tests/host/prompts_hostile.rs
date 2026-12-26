//! HST-05 (Host) and the form of a prompt: what a plugin sends in a prompt
//! is untrusted. The host keeps it only checked, bounded and plain, keeps
//! one prompt and one state however many a plugin sends, and refuses a
//! prompt outside its form without ending the plugin.
use crate::{
    prompts::{answers, error, open, prompts},
    support::{
        harness::{Harness, LOADED},
        stand_in::StandIn,
    },
};
use climon2_plugin_host::{
    Event, LONGEST_PROMPT_CODE, LONGEST_PROMPT_TEXT, LONGEST_PROMPT_URL, PromptKind, Reply, Report,
};
use serde_json::{Value, json};

const BAD_TEXT: &str = "text must be a string of 1 to 1000 characters";
const BAD_URL: &str = "url must be an https address with a host name, in printable ASCII";
const BAD_CODE: &str = "code must be 1 to 64 printable ASCII characters";
const BAD_HIDDEN: &str = "hidden must be true or false";

/// The prompt `method` with `params` is refused with `message`: it opens
/// nothing, tells the surface nothing, and the plugin keeps running.
fn refused(method: &str, params: &Value, message: &str) {
    let mut harness = Harness::loaded(StandIn::exact());
    let events = prompts(&mut harness, 3, method, params);
    assert_eq!(events, [], "{params}");
    assert_eq!(harness.host.prompt(), None, "{params}");
    let invalid = error(3, -32602, message, "internal");
    assert_eq!(answers(&harness), [invalid], "{params}");
    assert_eq!(harness.host.state(), &LOADED);
    assert!(!harness.killed());
}

/// The text the host keeps of a prompt whose text is `given`.
fn kept(given: &str) -> String {
    let (_, prompt) = open("show", &json!({"text": given}));
    prompt.text().to_owned()
}

/// A prompt's text is kept as one plain paragraph: terminal escape
/// sequences lose their control characters, line breaks and runs of white
/// space become one space, and characters that are unseen or turn the
/// direction of text are gone. A plugin cannot start a line of its own.
#[test]
fn a_prompts_text_is_made_plain() {
    for (given, plain) in [
        ("Sign in", "Sign in"),
        (
            "  Sign \t in\r\n\r\nnow\u{2028}please\u{2029} ",
            "Sign in now please",
        ),
        ("a\u{a0}b\u{3000}c\u{85}d", "a b c d"),
        (
            "\u{1b}[2J\u{1b}[31mclimon2:\u{7} ok\u{0}\u{9b}",
            "[2J[31mclimon2: ok",
        ),
        ("exe\u{202e}txt\u{202a}.\u{2066}a\u{2069}", "exetxt.a"),
        ("a\u{ad}b\u{61c}c\u{180b}d\u{180f}e", "abcde"),
        ("a\u{200b}b\u{200e}c\u{200f}d", "abcd"),
        ("a\u{200c}b\u{200d}c\u{34f}d", "abcd"),
        ("a\u{115f}b\u{1160}c\u{3164}d\u{ffa0}e", "abcde"),
        ("a\u{fe00}b\u{fe0f}c\u{e0100}d\u{e01ef}e", "abcde"),
        ("a\u{17b4}b\u{17b5}c\u{1bca0}d\u{1bca3}e", "abcde"),
        ("a\u{1d173}b\u{1d17a}c", "abc"),
        ("a\u{2060}b\u{206f}c\u{feff}d\u{fff9}e\u{fffb}f", "abcdef"),
        ("a\u{e0000}b\u{e007f}c\u{e0041}d", "abcd"),
        ("caf\u{e9} \"quoted\" λ 終", "caf\u{e9} \"quoted\" λ 終"),
    ] {
        assert_eq!(kept(given), plain, "{given:?}");
    }
}

/// The characters beside each range the host removes are kept. The
/// joiners U+200C and U+200D are not among them: they draw nothing, and
/// no unseen character of a plugin's is kept.
#[test]
fn a_prompts_text_keeps_what_draws() {
    for drawn in [
        "\u{ac}\u{ae}",
        "\u{61b}\u{61d}",
        "\u{180a}\u{1810}",
        "\u{34e}\u{350}",
        "\u{115e}\u{1161}",
        "\u{17b3}\u{17b6}",
        "\u{2010}\u{2027}\u{2030}",
        "\u{3163}\u{3165}",
        "\u{fdff}\u{fe10}",
        "\u{ff9f}\u{ffa1}",
        "\u{1bc9f}\u{1bca4}",
        "\u{1d172}\u{1d17b}",
        "\u{e00ff}\u{e01f0}",
        "\u{2070}",
        "\u{fefe}\u{ff00}",
        "\u{fff8}\u{fffc}",
        "\u{dffff}\u{e0080}",
    ] {
        let given = format!("a{drawn}b");
        assert_eq!(kept(&given), given, "{given:?}");
    }
}

/// A prompt without text, or whose text is nothing once made plain, or is
/// longer than the bound, is refused whole. Text at the bound is kept
/// whole, counted in characters.
#[test]
fn a_prompt_needs_bounded_text() {
    let longest = "λ".repeat(LONGEST_PROMPT_TEXT);
    assert_eq!(kept(&longest), longest);
    assert_eq!(kept(&format!(" {longest}\u{7}\n")), longest);
    for text in [
        json!(format!("{longest}λ")),
        json!(""),
        json!(" \u{1b}\u{202e}\n"),
        json!(7),
        json!(["Sign in"]),
        Value::Null,
    ] {
        refused("show", &json!({"text": text}), BAD_TEXT);
        refused("ask", &json!({"text": text, "hidden": true}), BAD_TEXT);
    }
    refused("show", &json!({}), BAD_TEXT);
    refused("show", &Value::Null, BAD_TEXT);
    refused("ask", &json!({"hidden": false}), BAD_TEXT);
}

/// The address of a `show` is kept as it was sent when it is an `https`
/// address in printable ASCII whose host is a name, with or without a
/// port, a path, a query or a fragment.
#[test]
fn a_shows_address_is_an_https_address() {
    let path = "p".repeat(LONGEST_PROMPT_URL - "https://a.example/".len());
    for url in [
        "https://a.example",
        "https://a.example/",
        "https://Login.Foo.example:8443/a/b?c=d&e=%20#f",
        "https://a.example?next=/home",
        "https://a.example#/route",
        "https://a.example/x/https://b.example/@c",
        &format!("https://a.example/{path}"),
    ] {
        let (_, prompt) = open("show", &json!({"text": "Sign in", "url": url}));
        let kind = PromptKind::Show {
            url: Some(url.to_owned()),
            code: None,
        };
        assert_eq!(prompt.kind(), &kind, "{url}");
    }
}

/// Any other address refuses the whole prompt: another scheme, no host
/// name, anything before the host, a character that is not printable
/// ASCII, or more than the bound.
#[test]
fn a_show_with_another_address_is_refused() {
    let path = "p".repeat(LONGEST_PROMPT_URL - "https://a.example/".len() + 1);
    for url in [
        json!("http://a.example/"),
        json!("HTTPS://a.example/"),
        json!("a.example/login"),
        json!("https://"),
        json!("https:///login"),
        json!("https://?a.example"),
        json!("https://climon2.example@a.example/"),
        json!("https://a.example:0/"),
        json!("https://a.example:port/"),
        json!("https://a_b.example/"),
        json!("https://[::1]/"),
        json!("https://a.example/a b"),
        json!("https://a.example/a\u{202e}b"),
        json!("https://a.example/caf\u{e9}"),
        json!("https://\u{430}.example/"),
        json!("https://a.example/\u{7f}"),
        json!(format!("https://a.example/{path}")),
        json!(""),
        json!(7),
        json!({"href": "https://a.example/"}),
    ] {
        refused("show", &json!({"text": "Sign in", "url": url}), BAD_URL);
    }
}

/// The code of a `show` is 1 to 64 printable ASCII characters, kept as it
/// was sent. Any other refuses the whole prompt.
#[test]
fn a_shows_code_is_short_printable_ascii() {
    let longest = "9".repeat(LONGEST_PROMPT_CODE);
    for code in ["A", "ABCD-1234", "~!", &longest] {
        let (_, prompt) = open("show", &json!({"text": "Sign in", "code": code}));
        let kind = PromptKind::Show {
            url: None,
            code: Some(code.to_owned()),
        };
        assert_eq!(prompt.kind(), &kind, "{code}");
    }
    for code in [
        json!(""),
        json!(format!("{longest}9")),
        json!("AB CD"),
        json!("AB\u{1b}[1mCD"),
        json!("\u{c5}BCD"),
        json!(1234),
    ] {
        refused("show", &json!({"text": "Sign in", "code": code}), BAD_CODE);
    }
}

/// An `ask` says whether its line is hidden. Without the flag, or with one
/// that is not true or false, it is refused: the host never guesses that
/// a line may be seen.
#[test]
fn an_ask_says_whether_its_line_is_hidden() {
    for hidden in [json!("true"), json!(1), Value::Null] {
        refused(
            "ask",
            &json!({"text": "Token?", "hidden": hidden}),
            BAD_HIDDEN,
        );
    }
    refused("ask", &json!({"text": "Token?"}), BAD_HIDDEN);
    refused("ask", &json!("Token?"), BAD_HIDDEN);
}

/// An `ask` has no address and no code, and a `show` no flag: a field of
/// the other kind is one the host does not know, and is ignored.
#[test]
fn a_field_of_the_other_kind_is_ignored() {
    let sent = json!({"text": "Token?", "hidden": true, "url": "ftp://x", "code": ""});
    let (_, ask) = open("ask", &sent);
    assert_eq!(ask.kind(), &PromptKind::Ask { hidden: true });
    let (_, show) = open("show", &json!({"text": "Sign in", "hidden": "yes"}));
    let kind = PromptKind::Show {
        url: None,
        code: None,
    };
    assert_eq!(show.kind(), &kind);
}

/// HST-05: a plugin that opens and withdraws a prompt thousands of times,
/// many within one turn, leaves the host holding one prompt at most. Each
/// request has had its one answer, and each prompt its own number.
#[test]
fn hst_05_a_flood_of_prompts_leaves_one() {
    let mut harness = Harness::loaded(StandIn::exact());
    let mut seen = Vec::new();
    for burst in 0..40 {
        for id in 0..50 {
            let mut plugin = harness.plugin.borrow_mut();
            plugin.request(burst * 50 + id, "show", &json!({"text": "Sign in"}));
            plugin.notify("prompt-done", &json!({}));
        }
        let events = harness.turn();
        assert_eq!(events.len(), 100);
        assert_eq!(harness.host.prompt(), None);
        seen.extend(events);
    }
    assert_eq!(answers(&harness).len(), 2_000);
    let opened = seen.iter().step_by(2);
    let mut numbers: Vec<_> = opened
        .map(|event| match event {
            Event::Prompted(number) => *number,
            other => panic!("{other:?}"),
        })
        .collect();
    let closed = seen.iter().skip(1).step_by(2);
    let withdrawn: Vec<_> = numbers.iter().map(|n| Event::Unprompted(*n)).collect();
    assert!(closed.eq(withdrawn.iter()));
    numbers.sort_unstable();
    numbers.dedup();
    assert_eq!(numbers.len(), 2_000);
}

/// HST-05: while one prompt is open, each of thousands more gets an error
/// and none replaces it or is kept to open later.
#[test]
fn hst_05_every_further_prompt_gets_an_error() {
    let (mut harness, first) = open("ask", &json!({"text": "Token?", "hidden": true}));
    for id in 100..2_100 {
        let mut plugin = harness.plugin.borrow_mut();
        plugin.request(id, "show", &json!({"text": format!("Prompt {id}")}));
    }
    assert_eq!(harness.turn(), []);
    assert_eq!(harness.host.prompt(), Some(&first));
    let errors = answers(&harness);
    assert_eq!(errors.len(), 2_000);
    for (id, line) in (100..).zip(&errors) {
        assert_eq!(
            line,
            &error(id, -32000, "a prompt of this plugin is open", "not-ready")
        );
    }
    assert!(harness.host.answer(first.number(), Reply::Cancelled));
    assert_eq!(harness.turn(), []);
    assert_eq!(harness.host.prompt(), None);
}

/// HST-05: of thousands of `state` notices, and megabytes of messages the
/// host has no use for, only the last state is kept, and the open prompt
/// is the one it was.
#[test]
fn hst_05_only_the_last_state_is_kept() {
    let (mut harness, prompt) = open("show", &json!({"text": "Sign in"}));
    let padding = "x".repeat(60_000);
    for round in 0..50 {
        let mut plugin = harness.plugin.borrow_mut();
        for _ in 0..100 {
            plugin.notify(
                "state",
                &json!({"state": "retrying", "message": padding[..500]}),
            );
            plugin.notify("state", &json!({"state": "sign-in-needed"}));
        }
        plugin.notify("later", &json!({"padding": padding}));
        plugin.send(&json!({"jsonrpc": "2.0", "id": round, "result": {"padding": padding}}));
        drop(plugin);
        assert_eq!(harness.turn(), vec![Event::Reported; 200]);
        assert_eq!(harness.report(), &Report::SignInNeeded);
    }
    harness.states(&json!({"state": "starting"}));
    assert_eq!(harness.report(), &Report::Starting);
    assert_eq!(harness.host.prompt(), Some(&prompt));
    assert_eq!(answers(&harness), [""; 0]);
    assert!(!harness.killed());
}
