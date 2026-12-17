//! #1262 (owner decision, 2026-12-17): the Linux and Windows gates of quality.yml
//! share one PC, so a run's Windows gate starts only once its Linux gate has
//! passed. These tests evaluate the two jobs' `if:` conditions as GitHub does,
//! for the conditions' own small set of operators.

use super::{condition, job, workflow};

/// What one run of quality.yml knows when it decides on its gates.
#[derive(Clone, Copy)]
struct Run {
    /// The base job's result.
    base: &'static str,
    /// The gates the base job selected.
    gates: &'static str,
    /// The repository variable `CLIMON2_OWN_RUNNERS`.
    own_runners: &'static str,
    /// The passed run the prior job found, or empty.
    prior: &'static str,
    cancelled: bool,
}

const RUN: Run = Run {
    base: "success",
    gates: "linux,windows,macos",
    own_runners: "linux,windows,macos",
    prior: "",
    cancelled: false,
};

impl Run {
    /// Whether `condition` holds, with the Linux job's result being `linux`.
    fn holds(&self, condition: &str, linux: &str) -> bool {
        condition.split(" && ").all(|clause| {
            let group = clause
                .strip_prefix('(')
                .and_then(|clause| clause.strip_suffix(')'))
                .unwrap_or(clause);
            group.split(" || ").any(|term| self.term(term, linux))
        })
    }

    fn term(&self, term: &str, linux: &str) -> bool {
        let value = |name: &str| match name {
            "needs.base.result" => self.base,
            "needs.base.outputs.gates" => self.gates,
            "vars.CLIMON2_OWN_RUNNERS" => self.own_runners,
            "needs.prior.outputs.run" => self.prior,
            "needs.linux.result" => linux,
            _ => panic!("unknown value {name}"),
        };
        if term == "!cancelled()" {
            return !self.cancelled;
        }
        if let Some((name, text)) = term.split_once(" == ") {
            return value(name) == text.trim_matches('\'');
        }
        let arguments = term
            .strip_prefix("contains(")
            .and_then(|term| term.strip_suffix(')'));
        let (name, text) = arguments
            .and_then(|arguments| arguments.split_once(", "))
            .unwrap_or_else(|| panic!("unknown term {term}"));
        value(name).contains(text.trim_matches('\''))
    }

    /// Whether the run's Linux and Windows gates run, when a Linux gate that
    /// runs ends with `outcome`.
    fn gates(&self, outcome: &str) -> (bool, bool) {
        let quality = workflow("quality.yml");
        let linux = self.holds(&condition(&job(&quality, "linux")), "");
        let result = if linux { outcome } else { "skipped" };
        let windows = condition(&job(&quality, "windows"));
        (linux, self.holds(&windows, result))
    }
}

#[test]
fn the_windows_gate_runs_only_after_a_linux_gate_that_passed() {
    for (outcome, windows) in [("success", true), ("failure", false), ("cancelled", false)] {
        assert_eq!(RUN.gates(outcome), (true, windows), "{outcome}");
    }
}

#[test]
fn a_run_with_only_a_windows_gate_waits_for_no_linux_gate() {
    for run in [
        Run {
            gates: "windows",
            ..RUN
        },
        Run {
            own_runners: "windows,macos",
            ..RUN
        },
    ] {
        assert_eq!(run.gates("never ran"), (false, true));
    }
}

/// What skips the Linux gate for any reason but having none skips the Windows
/// gate with it, so a skipped Linux gate is never one that was owed.
#[test]
fn what_stops_the_linux_gate_stops_the_windows_gate() {
    for run in [
        Run {
            base: "failure",
            ..RUN
        },
        Run {
            prior: "https://github.com/jackgeek/climon2/actions/runs/1",
            ..RUN
        },
        Run {
            cancelled: true,
            ..RUN
        },
        Run { gates: "", ..RUN },
        Run {
            own_runners: "",
            ..RUN
        },
    ] {
        assert_eq!(run.gates("never ran"), (false, false));
    }
}

#[test]
fn a_run_that_selects_no_windows_gate_runs_none() {
    for run in [
        Run {
            gates: "linux",
            ..RUN
        },
        Run {
            own_runners: "linux,macos",
            ..RUN
        },
    ] {
        assert_eq!(run.gates("success"), (true, false));
    }
}

/// One job runs the Windows gate, under the name merge readiness requires, so a
/// second way for it to run cannot come back unseen.
#[test]
fn one_job_runs_the_windows_gate() {
    let quality = workflow("quality.yml");
    let named = |text: &str| quality.matches(text).count();
    assert_eq!(named("runs-on: [self-hosted, Windows, X64,"), 1);
    assert_eq!(
        named("\n    name: Windows-only CRAP and mutation / own hardware\n"),
        1
    );
}
