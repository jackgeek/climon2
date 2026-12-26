//! WIRE-02 (Host), up to the kill: which lines of a plugin's the host
//! accepts, and that it never writes a carriage return itself.
use crate::support::{
    harness::{EVERYTHING, Harness, LOADED},
    stand_in::{Hello, Resolve, StandIn},
};
use climon2_plugin_host::{LONGEST_LINE, Role, State, Violation};
use serde_json::json;

/// A good reply to `hello` that is `length` bytes long with its line feed.
fn reply_of(length: usize) -> Vec<u8> {
    let reply = |padding: &str| {
        let result = json!({"version": 1, "name": "foo", "web": true,
            "link": ["hub", "relay"], "padding": padding});
        format!("{}\n", json!({"jsonrpc": "2.0", "id": 1, "result": result}))
    };
    let padded = reply(&"p".repeat(length - reply("").len()));
    assert_eq!(padded.len(), length);
    padded.into_bytes()
}

/// A notification that is `length` bytes long with its line feed.
fn notice_of(length: usize) -> Vec<u8> {
    let notice = |padding: &str| {
        format!(
            "{}\n",
            json!({"jsonrpc": "2.0", "method": "later", "params": padding})
        )
    };
    let padded = notice(&"p".repeat(length - notice("").len()));
    assert_eq!(padded.len(), length);
    padded.into_bytes()
}

/// WIRE-02: a line of exactly 65,536 bytes is accepted, as the reply to
/// `hello` and after it.
#[test]
fn wire_02_a_line_of_65_536_bytes_is_accepted() {
    assert_eq!(LONGEST_LINE, 65_536);
    let plugin = StandIn::exact().hello(Hello::Raw(reply_of(65_536)));
    let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
    harness.greet();
    harness.turn();
    assert_eq!(harness.host.state(), &LOADED);
    harness.says(&notice_of(65_536));
    harness.says(&notice_of(65_536));
    assert_eq!(harness.host.state(), &LOADED);
    assert!(!harness.killed());
}

/// WIRE-02: a line of 65,537 bytes is a protocol violation, and the host
/// kills the plugin.
#[test]
fn wire_02_a_line_of_65_537_bytes_breaks_the_contract() {
    let plugin = StandIn::exact().hello(Hello::Raw(reply_of(65_537)));
    let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
    harness.turn();
    assert_eq!(harness.host.state(), &State::Broken(Violation::TooLong));
    assert!(harness.killed());

    let mut harness = Harness::loaded(StandIn::exact());
    harness.says(&notice_of(65_537));
    assert_eq!(harness.host.state(), &State::Broken(Violation::TooLong));
    assert!(harness.killed());
}

/// The lines of WIRE-02 that break the contract however long they are.
fn bad_lines() -> Vec<(&'static str, Vec<u8>, Violation)> {
    let good = r#"{"jsonrpc":"2.0","method":"later"}"#;
    let line = |text: String| text.into_bytes();
    vec![
        (
            "a carriage return before the line feed",
            line(format!("{good}\r\n")),
            Violation::ControlByte,
        ),
        (
            "a raw tab",
            line(format!("{{\t{}\n", &good[1..])),
            Violation::ControlByte,
        ),
        (
            "a raw byte 01",
            line(format!("{{\u{1}{}\n", &good[1..])),
            Violation::ControlByte,
        ),
        (
            "a raw byte 00",
            line(format!("{good}\0\n")),
            Violation::ControlByte,
        ),
        (
            "a raw byte 1f in a string",
            line(good.replace("later", "la\u{1f}ter") + "\n"),
            Violation::ControlByte,
        ),
        (
            "a byte-order mark",
            line(format!("\u{feff}{good}\n")),
            Violation::NotJson,
        ),
        (
            "bytes that are not UTF-8",
            [
                &good.as_bytes()[..30],
                b"\xff\xfe",
                &good.as_bytes()[30..],
                b"\n",
            ]
            .concat(),
            Violation::NotUtf8,
        ),
        (
            "half a UTF-8 character",
            [
                &good.as_bytes()[..30],
                b"\xc3",
                &good.as_bytes()[30..],
                b"\n",
            ]
            .concat(),
            Violation::NotUtf8,
        ),
        (
            "a line that is not JSON",
            line("hello\n".into()),
            Violation::NotJson,
        ),
        (
            "half a JSON object",
            line(format!("{}\n", &good[..20])),
            Violation::NotJson,
        ),
        ("an empty line", line("\n".into()), Violation::NotJson),
        (
            "two objects on a line",
            line(format!("{good}{good}\n")),
            Violation::NotJson,
        ),
    ]
}

/// WIRE-02: each bad line is a protocol violation in place of the reply to
/// `hello`: the host kills the plugin and writes nothing more.
#[test]
fn wire_02_each_bad_line_breaks_the_contract_at_hello() {
    for (case, bytes, violation) in bad_lines() {
        let plugin = StandIn::exact().hello(Hello::Raw(bytes));
        let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
        harness.turn();
        assert_eq!(harness.host.state(), &State::Broken(violation), "{case}");
        assert!(harness.killed(), "{case}");
        assert_eq!(harness.heard().len(), 1, "{case}");
    }
}

/// WIRE-02: each bad line is a protocol violation from a loaded plugin
/// too, and what follows it is never read: a request there gets no answer.
#[test]
fn wire_02_each_bad_line_breaks_the_contract_after_hello() {
    let request = "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"later\"}\n";
    for (case, bytes, violation) in bad_lines() {
        let mut harness = Harness::loaded(StandIn::exact());
        harness.says(&[&bytes[..], request.as_bytes()].concat());
        assert_eq!(harness.host.state(), &State::Broken(violation), "{case}");
        assert!(harness.killed(), "{case}");
        assert_eq!(harness.heard().len(), 2, "{case}");
    }
}

/// WIRE-02: the host itself never writes a carriage return, nor any other
/// raw byte below 0x20 but the one line feed that ends each line, whatever
/// text its messages carry.
#[test]
fn wire_02_the_host_never_writes_a_carriage_return() {
    let mut harness = Harness::loaded_for(StandIn::exact().resolving(Resolve::Silent), Role::Hub);
    let (address, label) = ("one\r\ntwo\ttab\u{0}nul\u{1b}[31m", "é\u{85}\u{2028}");
    assert!(harness.host.resolve(harness.now, 7, address, label));
    assert_eq!(harness.last_heard()["params"]["address"], json!(address));
    harness.says(b"{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"la\\r\\nter\"}\n");
    let heard = harness.heard();
    assert_eq!(heard.len(), 4);
    for line in heard {
        let (last, rest) = line.as_bytes().split_last().unwrap();
        assert_eq!(*last, b'\n');
        assert!(rest.iter().all(|&byte| byte >= 0x20), "{line:?}");
        assert!(line.len() <= LONGEST_LINE);
    }
}
