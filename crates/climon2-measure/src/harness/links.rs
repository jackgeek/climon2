//! A hub monitor's links dialog as the harness drives it (#946; spec #488's
//! links dialog): prefix+l, a prefix action held to PERF-01's 100 ms
//! target, until the dialog is drawn whole, then Escape until it has gone.
//! The dialog is found the way the packaged suites find it
//! (`climon2_test_term::dialog`).

use super::{PREFIX, PROBE, Probes, host};
use crate::evaluate::Probe;
use crate::harness::within::Within;
use climon2_test_term::{
    Terminal,
    dialog::{LINKS, boxed},
};
use std::time::Instant;

/// Prefix+l until the links dialog shows, then Escape until it has gone.
pub(super) fn dialog(terminal: &mut Terminal, probes: &mut Probes) {
    let start = Instant::now();
    let shown = terminal.send(format!("{PREFIX}l")).is_ok()
        && terminal
            .wait_for_screen_within(PROBE, |screen| boxed(screen, LINKS).is_some())
            .is_ok();
    probes.record(Probe::LinksDialog, shown.then(|| start.elapsed()));
    let _ = host::escape(terminal);
    let _ = terminal.wait_for_screen_within(PROBE, |screen| boxed(screen, LINKS).is_none());
}
