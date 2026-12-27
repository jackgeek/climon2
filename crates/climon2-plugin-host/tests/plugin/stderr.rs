//! WIRE-13 at the Plugin layer: a real plugin program's standard error
//! and a stray line on its standard output.
use crate::support::{LOADED, Scenario, seconds};
use climon2_plugin_host::{Crash, Event, MOST_DIAGNOSTICS, Standing};

/// Megabytes of text with escape sequences reach the host's log stripped
/// of control characters and capped in size, and no turn waits for them.
#[test]
fn wire_13_megabytes_of_standard_error_are_stripped_and_capped() {
    let scenario = Scenario::installed();
    let (mut plugin, run) = scenario.loaded();
    let line = b"\x1b[31mred\x1b[0m and \x07a bell\r\n";
    let kept = "[31mred[0m and a bell";
    let written = run.complain(line, 100_000);
    assert!(line.len() * 100_000 > 2 << 20);

    let mut events = scenario.until(&mut plugin, "all of it to be written", |_, _| {
        run.done(written)
    });
    // What a pipe still held when the last of it was written.
    for _ in 0..8 {
        events.extend(scenario.turn(&mut plugin));
    }
    let lines: Vec<&str> = events
        .iter()
        .map(|event| match event {
            Event::Diagnostic(line) => line.as_str(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(
        lines.iter().all(|&line| line == kept),
        "{:?}",
        lines.first()
    );
    assert_eq!(lines.len(), MOST_DIAGNOSTICS / kept.len());
    assert_eq!(plugin.standing(), LOADED);

    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
}

/// A stray line of text on standard output breaks the contract: the
/// plugin is killed and, having had its good start, started again.
#[test]
fn wire_13_a_stray_line_on_standard_output_is_a_protocol_violation() {
    let mut scenario = Scenario::installed();
    let (mut plugin, run) = scenario.loaded();
    run.say(b"listening on port 8080\n");

    scenario.until(&mut plugin, "the stray line to be read", |plugin, _| {
        plugin.standing() != LOADED
    });
    let Standing::Restarting(crash @ Crash::Broke(_)) = plugin.standing() else {
        panic!("{:?}", plugin.standing());
    };
    assert_eq!(crash.to_string(), "it broke the contract");
    run.wait_until_gone();

    scenario.later(seconds(1));
    scenario.load(&mut plugin);
    assert_eq!(scenario.stand_in.runs().len(), 2);
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
}
