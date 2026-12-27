//! #1789 (owner decision, 2026-12-21): every gate of quality.yml starts at
//! once. The Windows gate no longer waits for the Linux gate (#1262, retired),
//! so each passes or fails on its own. The one exception is a branch
//! `web-monitor/win-*` (#1432), whose Windows gate is a second job that waits
//! for the Linux gate. These tests evaluate the jobs' `if:`
//! conditions as GitHub does, for the conditions' own small set of operators.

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
    /// Whether the branch's Windows gate waits for its Linux gate.
    windows_after_linux: &'static str,
    cancelled: bool,
}

const RUN: Run = Run {
    base: "success",
    gates: "linux,windows,macos",
    own_runners: "linux,windows,macos",
    prior: "",
    windows_after_linux: "false",
    cancelled: false,
};

impl Run {
    /// Whether `condition` holds.
    fn holds(&self, condition: &str) -> bool {
        condition.split(" && ").all(|clause| {
            let group = clause
                .strip_prefix('(')
                .and_then(|clause| clause.strip_suffix(')'))
                .unwrap_or(clause);
            group.split(" || ").any(|term| self.term(term))
        })
    }

    fn term(&self, term: &str) -> bool {
        let value = |name: &str| match name {
            "needs.base.result" => self.base,
            "needs.base.outputs.gates" => self.gates,
            "vars.CLIMON2_OWN_RUNNERS" => self.own_runners,
            "needs.prior.outputs.run" => self.prior,
            "needs.base.outputs.windows_after_linux" => self.windows_after_linux,
            _ => panic!("unknown value {name}"),
        };
        if term == "!cancelled()" {
            return !self.cancelled;
        }
        if let Some((name, text)) = term.split_once(" != ") {
            return value(name) != text.trim_matches('\'');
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

    /// Whether the run's Linux and Windows gates run.
    fn gates(&self) -> (bool, bool) {
        let quality = workflow("quality.yml");
        let linux = self.holds(&condition(&job(&quality, "linux")));
        let windows = self.holds(&condition(&job(&quality, "windows")));
        (linux, windows)
    }

    /// Whether the run's Windows gate that waits for the Linux gate runs.
    fn waiting_gate(&self) -> bool {
        let quality = workflow("quality.yml");
        self.holds(&condition(&job(&quality, "windows-after-linux")))
    }
}

/// The Windows gate's job waits for no other gate, so it starts with them and
/// runs whatever the Linux gate does.
#[test]
fn the_windows_gate_waits_for_no_other_gate() {
    let quality = workflow("quality.yml");
    let windows = job(&quality, "windows");
    assert!(
        windows.contains(&"    needs: [base, prior]"),
        "{windows:#?}"
    );
    assert!(!condition(&windows).contains("needs.linux"));
    assert!(!condition(&windows).contains("needs.macos"));
    assert_eq!(RUN.gates(), (true, true));
}

#[test]
fn a_run_with_only_a_windows_gate_runs_it() {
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
        assert_eq!(run.gates(), (false, true));
    }
}

/// What skips the Linux gate for any reason but having none skips the Windows
/// gate with it: the two share every condition but their platform's name.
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
        assert_eq!(run.gates(), (false, false));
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
        assert_eq!(run.gates(), (true, false));
    }
}

/// A branch whose Windows gate waits has it in the job that needs the Linux
/// gate, whatever that gate's result, and no run has the Windows gate twice.
#[test]
fn a_run_has_one_windows_gate_and_the_one_that_waits_needs_the_linux_gate() {
    let quality = workflow("quality.yml");
    let waiting = job(&quality, "windows-after-linux");
    assert!(
        waiting.contains(&"    needs: [base, prior, linux]"),
        "{waiting:#?}"
    );
    // Without `!cancelled()`, a failed or skipped Linux gate would skip it.
    assert!(condition(&waiting).starts_with("!cancelled() && "));
    assert!(!condition(&waiting).contains("needs.linux"));
    let waits = Run {
        windows_after_linux: "true",
        ..RUN
    };
    assert_eq!((waits.gates(), waits.waiting_gate()), ((true, false), true));
    // An output the base job left empty starts the gate at once.
    for windows_after_linux in ["false", ""] {
        let run = Run {
            windows_after_linux,
            ..RUN
        };
        assert_eq!((run.gates(), run.waiting_gate()), ((true, true), false));
    }
    let output = "      windows_after_linux: ${{ steps.base.outputs.windows_after_linux }}";
    assert!(job(&quality, "base").contains(&output));
}

/// What skips the Windows gate skips the one that waits.
#[test]
fn what_stops_the_windows_gate_stops_the_one_that_waits() {
    let waits = Run {
        windows_after_linux: "true",
        ..RUN
    };
    for run in [
        Run {
            base: "failure",
            ..waits
        },
        Run {
            prior: "https://github.com/jackgeek/climon2/actions/runs/1",
            ..waits
        },
        Run {
            cancelled: true,
            ..waits
        },
        Run {
            gates: "linux",
            ..waits
        },
        Run {
            own_runners: "linux,macos",
            ..waits
        },
    ] {
        assert!(!run.waiting_gate());
    }
}

/// The Windows gate is one gate in two jobs: the waiting one takes its
/// machine, its queue, its limits and every step from the other, so neither
/// can change alone. Each has a name of its own, and merge readiness requires
/// the first. No third way for the gate to run can come back unseen.
#[test]
fn the_two_windows_gate_jobs_are_one_gate() {
    let quality = workflow("quality.yml");
    let named = |text: &str| quality.matches(text).count();
    assert_eq!(named("runs-on: [self-hosted, Windows, X64,"), 2);
    for name in [
        "Windows-only CRAP and mutation / own hardware",
        "Windows-only CRAP and mutation after Linux / own hardware",
    ] {
        assert_eq!(named(&format!("\n    name: {name}\n")), 1, "{name}");
    }
    let gate = job(&quality, "windows");
    let waiting = job(&quality, "windows-after-linux");
    for (key, anchor) in [
        ("concurrency", "windows-machine"),
        ("defaults", "windows-shell"),
        ("env", "windows-limits"),
        ("steps", "windows-gate"),
    ] {
        let (set, used) = (
            format!("    {key}: &{anchor}"),
            format!("    {key}: *{anchor}"),
        );
        assert!(gate.contains(&set.as_str()), "{set}");
        assert!(waiting.contains(&used.as_str()), "{used}");
    }
    for line in [
        "    runs-on: [self-hosted, Windows, X64, climon2-quality]",
        "    timeout-minutes: 240",
    ] {
        assert!(gate.contains(&line) && waiting.contains(&line), "{line}");
    }
}
