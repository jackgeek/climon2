//! The declared environment of a report: what was measured, where and how.

use super::{candidate::Candidate, host, sampler, sufficient};
use crate::{args, report::Environment};
use std::{thread, time::Duration};

/// The declared environment.
pub(super) fn environment(candidate: &Candidate, window: Duration) -> Environment {
    let window = if window == args::WINDOW {
        "60 s per scenario (the owner's decision)".to_owned()
    } else {
        format!(
            "{} s per scenario: REDUCED from the decided 60 s, not qualification evidence",
            window.as_secs()
        )
    };
    let runner = ["RUNNER_NAME", "ImageOS", "ImageVersion", "GITHUB_SHA"]
        .map(|name| format!("{name}={}", std::env::var(name).unwrap_or_default()))
        .join(" ");
    Environment {
        entries: vec![
            ("os", host::os()),
            ("architecture", std::env::consts::ARCH.to_owned()),
            ("hardware", host::hardware()),
            (
                "processors",
                thread::available_parallelism()
                    .map_or(0, usize::from)
                    .to_string(),
            ),
            ("runner", runner),
            (
                "candidate",
                format!("{} (sha256 {})", candidate.archive, candidate.sha256),
            ),
            ("release", candidate.version.to_string()),
            (
                "configuration",
                format!(
                    "monitor defaults; a repeat with {} is disclosed per run; {}",
                    sufficient(),
                    host::descriptor_limit()
                ),
            ),
            (
                "workload",
                "sessions of climon2-measure's workload: background output 720 B/s per \
                 unselected session, selected sustained output 262144 B/s, otherwise silent; \
                 all report OSC 7501 working except the heuristic h001 (STA-02); LIM-13 puts \
                 remote sessions behind a relay in place of half the local ones, each writing \
                 262144 B/s, with the link carrying the relay's bytes at 65536 B/s; \
                 WMEAS-01's 16 sessions and WMEAS-02's second write 262144 B/s, and those of \
                 WMEAS-01 and WMEAS-03 first write 12000 lines of history"
                    .to_owned(),
            ),
            ("duration", window),
            (
                "sampling",
                format!(
                    "every {} ms: {} of the client process trees and the daemons; a session \
                     counts as connected while its daemon holds more descriptors (handles on \
                     Windows) than with no client",
                    sampler::INTERVAL.as_millis(),
                    host::SAMPLING
                ),
            ),
            (
                "latency",
                "from the probe's keys or trigger to the first host bytes or screen state that \
                 show its result, on an emulated host terminal (climon2-test-term); input is the \
                 echo round trip, an upper bound on dispatch; WMEAS-02 and WMEAS-03 are timed in the \
                 browser, from the key event or the start of the navigation to the changed \
                 cells in the page, in the frame that draws them"
                    .to_owned(),
            ),
        ],
    }
}
