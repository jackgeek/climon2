//! The monitor's exit through the monitor library's own interface when its
//! client supervisor has not reported by the end of the handover grace
//! (#455, #1935).

mod common;

use climon2_monitor::{Clock as _, SessionAt, System as Clock, Verdict};
use common::*;
use std::{sync::Arc, time::Duration};

/// EXT-02 (Fault, #118; #1935): a client supervisor that has not reported
/// once the handover grace is over leaves nothing confirmed of the session
/// it waited for, and the diagnostic says all of it, the missing terminal
/// evidence included, beside the supervisor itself. The supervisor's clock
/// stands still short of its deadline and the relay never ends the
/// session's stream, so it cannot report; only the consumer's reading is
/// past the grace.
#[test]
fn a_supervisor_that_never_reports_leaves_no_terminal_evidence_of_its_session() {
    let (_directory, root) = home();
    let relay = TestRelay::answering(Streams::Withhold);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let deadlines = Manual::new();
    let clocks = Clocks {
        link: Arc::new(Clock),
        look: Arc::new(Clock),
        schedule: Arc::new(Clock),
        shutdown: Arc::new(deadlines.clone()),
    };
    let config = "monitor.limits.deadlines.shutdown_ms = 1500";
    let mut monitor = started_clocked(&root, config, clocks, "info");
    served.say(session(1, "vim"));
    give_up::wait_for("the session's stream to open", || {
        monitor.step(&Clock, &Fake);
        let rows = monitor.rows();
        rows.iter().any(|row| row.status == "Running").then_some(())
    });
    monitor.shut_down();
    give_up::wait_for("the session waited for", || {
        (monitor.waiting(deadlines.now()) == Some(1)).then_some(())
    });
    let graced = deadlines.now() + Duration::from_millis(1500 + 201);
    assert_eq!(monitor.waiting(graced), None);
    let remote = SessionAt::remote(relay.identity.public(), id(1));
    assert_eq!(
        monitor.left(),
        Verdict::FailStop(format!(
            "monitor shutdown unconfirmed: session {remote}: no terminal evidence, handles \
             not released, run not returned, not destroyed, thread not joined; client \
             supervisor unfinished"
        ))
    );
}
