//! What a harness error says about clients that left too early, or not at
//! all, so that one report tells a client that did not do as asked from a
//! session that ended or that still counts a client that has gone (#2122,
//! #2123).

use super::{candidate::Session, sampler::Baseline, within::Within};
use climon2_test_term::Terminal;
use std::{io, time::Duration};

/// Waits up to `bound` for the client `name` to exit; what to report if it
/// has not, its screen included.
pub(super) fn stayed(terminal: &mut Terminal, name: &str, bound: Duration) -> Option<String> {
    let error = terminal.wait_exit_within(bound).err()?;
    Some(format!("{name}: {error}"))
}

/// The error for sessions that still count a client: how many descriptors
/// each `attached` daemon holds and how many it holds with no client, and
/// the clients that `stayed`.
pub(super) fn never_left(
    baseline: &Baseline,
    attached: &[(i32, u32)],
    stayed: &[String],
) -> io::Error {
    let daemons: Vec<String> = attached
        .iter()
        .map(|&(daemon, count)| {
            let idle = baseline.idle(daemon);
            format!("daemon {daemon} holds {count} descriptors, {idle} without a client")
        })
        .collect();
    let clients = match stayed {
        [] => "every client had exited".to_owned(),
        stayed => format!("clients that had not exited: {}", stayed.join("; ")),
    };
    io::Error::other(format!(
        "clients stayed connected after exiting: {}; {clients}",
        daemons.join(", ")
    ))
}

/// `error`, the first client taking no input, with whether its session's
/// daemon still runs and which clients had already exited.
pub(super) fn unready(
    error: io::Error,
    terminals: &mut [Terminal],
    sessions: &[Session],
) -> io::Error {
    let exited: Vec<&str> = terminals
        .iter_mut()
        .zip(sessions)
        .filter_map(|(terminal, session)| {
            let exited = terminal.wait_exit_within(Duration::ZERO).is_ok();
            exited.then_some(session.title.as_str())
        })
        .collect();
    let runs = sessions
        .first()
        .is_some_and(|session| crate::sample::sample(session.daemon).is_some());
    not_ready(&error, runs, &exited, sessions.len())
}

fn not_ready(error: &io::Error, runs: bool, exited: &[&str], clients: usize) -> io::Error {
    let daemon = if runs { "still runs" } else { "has ended" };
    io::Error::other(format!(
        "{error}\nthe session's daemon {daemon}; {} of {clients} clients had exited: {}",
        exited.len(),
        exited.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session that counts a client that has gone, and a client that did
    /// not go, read differently, and both show the counts judged.
    #[test]
    fn the_error_tells_a_client_that_stayed_from_one_that_has_gone() {
        let baseline = Baseline::from_counts(&[(7, 102), (8, 110)], true);
        let gone = never_left(&baseline, &[(7, 104)], &[]).to_string();
        assert_eq!(
            gone,
            "clients stayed connected after exiting: daemon 7 holds 104 descriptors, \
             102 without a client; every client had exited"
        );
        let stayed = ["s001: no exit".to_owned(), "s002: no exit".to_owned()];
        let error = never_left(&baseline, &[(7, 105), (8, 113)], &stayed).to_string();
        assert!(error.contains("daemon 8 holds 113 descriptors, 110 without"));
        assert!(error.ends_with("had not exited: s001: no exit; s002: no exit"));
    }

    /// The first client's failure says whether its session ended, and how
    /// many other clients failed too.
    #[test]
    fn a_client_never_ready_says_whether_its_session_runs() {
        let error = io::Error::other("typed input never echoed");
        assert_eq!(
            not_ready(&error, true, &["s001", "s040"], 100).to_string(),
            "typed input never echoed\nthe session's daemon still runs; \
             2 of 100 clients had exited: s001, s040"
        );
        let ended = not_ready(&error, false, &[], 100).to_string();
        assert!(ended.contains("daemon has ended; 0 of 100 clients"));
    }
}
