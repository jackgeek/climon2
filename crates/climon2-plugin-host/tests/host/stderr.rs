//! WIRE-13 (Host): a plugin's standard error reaches the host's log
//! stripped of control characters and capped in size, as lines the host
//! hands its own code and shows nowhere.
use crate::support::{
    harness::Harness,
    stand_in::{StandIn, Stop},
};
use climon2_plugin_host::{Event, LONGEST_DIAGNOSTIC, MOST_DIAGNOSTICS, State};

/// The lines for the log among `events`, which hold nothing else.
fn logged(events: Vec<Event>) -> Vec<String> {
    let line = |event| match event {
        Event::Diagnostic(line) => line,
        other => panic!("{other:?}"),
    };
    events.into_iter().map(line).collect()
}

/// What the host logs when a loaded plugin writes `bytes` to its standard
/// error.
fn complained(bytes: &[u8]) -> Vec<String> {
    let mut harness = Harness::loaded(StandIn::exact());
    harness.plugin.borrow_mut().complain(bytes);
    logged(harness.turn())
}

/// WIRE-13: megabytes of text with escape sequences reach the log
/// without one control character, and capped: no more than the cap is
/// ever kept of one plugin process, however much it writes.
#[test]
fn wire_13_megabytes_of_escape_sequences_are_stripped_and_capped() {
    assert_eq!(MOST_DIAGNOSTICS, 65_536);
    let mut harness = Harness::loaded(StandIn::exact());
    let line = b"\x1b[31mfailed\x1b[0m to \x07reach\x00 the \x1b]0;title\x07service\r\n";
    let mut kept = Vec::new();
    for _ in 0..64 {
        harness.plugin.borrow_mut().complain(&line.repeat(1024));
        kept.extend(logged(harness.turn()));
    }
    let plain = "[31mfailed[0m to reach the ]0;titleservice";
    assert_eq!(kept.len(), MOST_DIAGNOSTICS / plain.len());
    assert!(kept.iter().all(|line| line == plain));
    assert_eq!(
        harness.host.state(),
        &State::Loaded(climon2_plugin_host::Report::Starting)
    );
}

/// The cap is exact: lines that fill it to the byte are kept, and the
/// first line that does not fit ends the keeping, even for a shorter line
/// after it.
#[test]
fn wire_13_the_cap_is_exact() {
    let line = [b"a".repeat(255), b"\n".to_vec()].concat();
    let fill = line.repeat(MOST_DIAGNOSTICS / 255 - 1);
    let rest = MOST_DIAGNOSTICS - (MOST_DIAGNOSTICS / 255 - 1) * 255;
    let mut harness = Harness::loaded(StandIn::exact());
    harness.plugin.borrow_mut().complain(&fill);
    assert_eq!(logged(harness.turn()).len(), MOST_DIAGNOSTICS / 255 - 1);
    let last = [b"b".repeat(rest), b"\n".to_vec()].concat();
    harness.plugin.borrow_mut().complain(&last);
    assert_eq!(logged(harness.turn()), ["b".repeat(rest)]);
    harness.plugin.borrow_mut().complain(b"c\n");
    assert!(harness.turn().is_empty());

    let mut harness = Harness::loaded(StandIn::exact());
    harness.plugin.borrow_mut().complain(&fill);
    harness.turn();
    let over = [b"b".repeat(rest + 1), b"\nc\n".to_vec()].concat();
    harness.plugin.borrow_mut().complain(&over);
    assert!(harness.turn().is_empty());
    harness.plugin.borrow_mut().complain(b"d\n");
    assert!(harness.turn().is_empty());
}

/// Every control character goes, of whatever kind and however encoded,
/// and text in any script stays.
#[test]
fn wire_13_control_characters_of_every_kind_are_stripped() {
    let written = "tab\there, \u{7f}delete, \u{85}next line, \u{9b}31m, \u{1b}[2J: Grüße, 世界\n";
    let plain = "tabhere, delete, next line, 31m, [2J: Grüße, 世界";
    assert_eq!(complained(written.as_bytes()), [plain]);
    assert_eq!(complained(b"not \xff UTF-8\n"), ["not \u{fffd} UTF-8"]);
}

/// Characters that draw nothing or turn the direction of text go as
/// control characters do, so a line in the log reads as it is written.
#[test]
fn wire_13_unseen_characters_are_stripped() {
    let written = "file\u{202e}gpj.exe \u{200b}\u{200d}\u{2066}ok\u{2069}\u{feff}\u{2028}end\n";
    assert_eq!(complained(written.as_bytes()), ["filegpj.exe okend"]);
    assert!(complained("\u{200b}\u{202e}\n".as_bytes()).is_empty());
}

/// A line is kept up to its first 500 bytes, counted without the control
/// bytes dropped on the way, and an empty line is not kept at all.
#[test]
fn wire_13_a_line_is_cut_and_an_empty_one_dropped() {
    assert_eq!(LONGEST_DIAGNOSTIC, 500);
    let exact = [b"a".repeat(500), b"\n".to_vec()].concat();
    assert_eq!(complained(&exact), ["a".repeat(500)]);
    let long = [b"a".repeat(500), b"b\nnext\n".to_vec()].concat();
    assert_eq!(complained(&long), ["a".repeat(500), "next".to_owned()]);
    let escaped = [b"\x1b".repeat(4_000), b"a".repeat(499), b"bc\n".to_vec()].concat();
    assert_eq!(complained(&escaped), [format!("{}b", "a".repeat(499))]);
    let wide = format!("{}x\n", "é".repeat(250));
    assert_eq!(complained(wide.as_bytes()), ["é".repeat(250)]);
    let cut = format!("{}é\n", "a".repeat(499));
    assert_eq!(complained(cut.as_bytes()), ["a".repeat(499) + "\u{fffd}"]);
    assert!(complained(b"\n\r\n\x1b\x1b\n\n").is_empty());
    assert!(complained("\u{85}\u{9b}\n".as_bytes()).is_empty());
    assert_eq!(complained(b"\n\none\n\ntwo\n"), ["one", "two"]);
}

/// A line comes whole however the bytes arrive, and an unfinished one
/// waits for its end.
#[test]
fn wire_13_a_line_split_across_reads_is_one_line() {
    let mut harness = Harness::loaded(StandIn::exact());
    harness.plugin.borrow_mut().complain("half a li".as_bytes());
    assert!(harness.turn().is_empty());
    harness.plugin.borrow_mut().complain("ne\nand ".as_bytes());
    assert_eq!(logged(harness.turn()), ["half a line"]);
    harness.plugin.borrow_mut().complain("more\n".as_bytes());
    assert_eq!(logged(harness.turn()), ["and more"]);
}

/// A plugin's last words are kept: what it wrote before it crashed, or
/// before it broke the contract, reaches the log with the turn that ends
/// it, an unfinished line included.
#[test]
fn wire_13_what_a_plugin_wrote_before_it_ended_is_kept() {
    let mut harness = Harness::loaded(StandIn::exact());
    harness
        .plugin
        .borrow_mut()
        .complain(b"thread 'main' panicked\nat src/main.rs");
    harness.plugin.borrow_mut().exit();
    let events = harness.turn();
    assert_eq!(logged(events), ["thread 'main' panicked", "at src/main.rs"]);
    assert_eq!(harness.host.state(), &State::Exited);
    assert!(harness.turn().is_empty());

    let mut harness = Harness::loaded(StandIn::exact());
    harness.plugin.borrow_mut().complain(b"about to misbehave");
    assert_eq!(logged(harness.says(b"\r\n")), ["about to misbehave"]);
    assert!(harness.killed());
}

/// A plugin killed with no warning, or stopped, has its standard error
/// read until it is killed and never after.
#[test]
fn wire_13_standard_error_is_read_until_the_plugin_is_killed() {
    let mut harness = Harness::loaded(StandIn::exact());
    harness.plugin.borrow_mut().complain(b"working");
    harness.host.kill();
    harness.plugin.borrow_mut().complain(b" still\n");
    assert_eq!(logged(harness.turn()), ["working"]);
    assert!(harness.turn().is_empty());

    let mut harness = Harness::loaded(StandIn::exact().stop(Stop::Ignores));
    harness.host.stop(harness.now);
    harness
        .plugin
        .borrow_mut()
        .complain(b"closing the tunnel\n");
    assert_eq!(logged(harness.turn()), ["closing the tunnel"]);
    harness.plugin.borrow_mut().complain(b"closed");
    harness.plugin.borrow_mut().exit();
    assert_eq!(logged(harness.turn()), ["closed"]);
    assert!(harness.killed());
}

/// Standard error is read from the first message on, before the plugin
/// is loaded.
#[test]
fn wire_13_standard_error_is_read_before_the_plugin_is_loaded() {
    let plugin = StandIn::exact().hello(crate::support::stand_in::Hello::Silent);
    let mut harness = Harness::start(plugin, climon2_plugin_host::Role::Web, "web = true");
    harness.plugin.borrow_mut().complain(b"starting up\n");
    assert_eq!(logged(harness.turn()), ["starting up"]);
    assert_eq!(harness.host.state(), &State::Greeting);
}
