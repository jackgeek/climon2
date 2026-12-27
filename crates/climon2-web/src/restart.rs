//! The web monitor's upgrade restart (#1415; resolution #238, item 9;
//! resolution #915, item 9). A web monitor runs the version that was
//! current when it started. When `current` names another, it restarts
//! into it at once, in place: nothing holds the restart back. The watch
//! on `current` is shared code (`climon2_platform::upgrade`), and the
//! restart itself is the hand-over seam's (`climon2_platform::handover`):
//! the launcher runs the new version's web monitor in this one's place,
//! started with the same arguments and handed the listeners, still bound,
//! and the home's lock, still held. So the port never closes, and no
//! second web monitor can start in between.
//!
//! One more thing passes, and nothing else of a session: the control
//! periods that the monitor remembers ([`crate::remembered`]), so that the
//! new web monitor retakes a session when it is shown, if nobody
//! controlled it since. They pass in the system's memory
//! (`climon2_platform::memo`): never in a file, an argument or the value
//! of an environment variable. What was drawn, what was typed, who is
//! signed in, a pairing code that is out and what the status counts do
//! not pass: the new web monitor starts as any web monitor does, and
//! reads its files again.
//!
//! A web monitor takes what it is handed only from its own environment,
//! which is its user's to set, as its arguments are. A memo is read only
//! by a start that is handed a lock and listeners too, and one that is
//! not a list of control periods is thrown away whole: the new web
//! monitor then retakes nothing by itself.
use crate::remembered::Remembered;
use climon2_core::web::{Replaced, WebArgs};
use climon2_platform::{
    handover::{self, Handover},
    home_lock::Held,
    memo::{self, Memo},
    upgrade::Restart,
};
use std::{
    ffi::{OsStr, OsString},
    io,
    net::TcpListener,
    process::Command,
};

/// What `environment` hands this start, if a web monitor that restarted
/// in place started it: what names its listeners and its lock, and what
/// its monitor remembered. Nothing is remembered without a hand-over.
pub(crate) fn handed(environment: &[(OsString, OsString)]) -> (Option<&OsStr>, Remembered) {
    let Some(handover) = handover::handed(environment) else {
        return (None, Remembered::default());
    };
    let recalled = memo::handed(environment).map(|value| recalled(value));
    (Some(handover), recalled.unwrap_or_default())
}

/// What the memo that `value` names holds. A memo that cannot be read,
/// or holds anything else than control periods, is nothing remembered.
fn recalled(value: &OsStr) -> Remembered {
    let unread = || io::Error::other("it does not hold control periods");
    let read = Memo::take(value).and_then(|memo| Remembered::read(&memo).ok_or_else(unread));
    read.unwrap_or_else(|error| {
        tracing::warn!(%error, "what the web monitor before remembered was not taken");
        Remembered::default()
    })
}

/// What runs the web monitor of the version that `restart` is into, with
/// the arguments that `replaced` came from, and is passed `remembered`.
fn command(restart: &Restart, replaced: &Replaced, remembered: &Remembered) -> Command {
    let mut command = Command::new(&restart.launcher);
    let arguments = WebArgs::Run(replaced.clone()).arguments();
    command.arg("web").args(arguments);
    if let Err(error) = passing(remembered, &mut command) {
        tracing::warn!(%error, "what the web monitor remembers does not pass the restart");
        // What this web monitor was passed itself is not passed again.
        command.env_remove(memo::VARIABLE);
    }
    command
}

/// Passes `remembered` to the program that `command` runs. What a memo
/// has no room for is left out: the log says how many periods pass, and
/// of how many.
fn passing(remembered: &Remembered, command: &mut Command) -> io::Result<()> {
    let parts = remembered.parts();
    let parts: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
    let (memo, held) = Memo::holding(&parts)?;
    let sessions = parts.len();
    tracing::info!(held, sessions, "control periods pass the restart");
    memo.pass(command)
}

/// Restarts the web monitor into the version `restart` names, in the same
/// terminal: the launcher runs the new version's web monitor in this
/// one's place, handed `sockets` and passed `remembered`
/// ([`Handover::restart`]). Returns only when the restart fails, with the
/// reason. Nothing falls back to this version: it no longer owns the
/// listeners or the lock, which go when its process ends.
pub(crate) fn restarted(
    restart: &Restart,
    replaced: &Replaced,
    (listeners, lock): (Vec<TcpListener>, Held),
    remembered: &Remembered,
) -> io::Error {
    let command = command(restart, replaced, remembered);
    failed(
        restart,
        &Handover::of_sockets(listeners, lock).restart(command),
    )
}

/// The failure of a restart into the version `restart` names that could
/// not be made, for the reason `error`.
fn failed(restart: &Restart, error: &io::Error) -> io::Error {
    let into = &restart.into;
    io::Error::new(
        error.kind(),
        format!("cannot restart the web monitor into climon2 {into}: {error}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::config::web::Origin;
    use std::path::PathBuf;

    fn restart(launcher: &str) -> Restart {
        Restart {
            into: "1.2.3".parse().unwrap(),
            launcher: PathBuf::from(launcher),
        }
    }

    fn named(command: &Command, name: &str) -> Option<Option<OsString>> {
        let mut named = command.get_envs().filter(|(key, _)| *key == name);
        named.next().map(|(_, value)| value.map(OsStr::to_owned))
    }

    fn variable(name: &str, value: &OsStr) -> (OsString, OsString) {
        (name.into(), value.to_owned())
    }

    /// WLIFE-03 (PS9, Y9): the restart runs the launcher's `web` with the
    /// arguments of this run, and passes what is remembered so that the
    /// start it hands over to reads the same back. Nothing of it is in an
    /// argument or in the environment, which only names where it is.
    #[test]
    fn wlife_03_the_restart_runs_web_with_the_same_arguments_and_passes_what_is_remembered() {
        let replaced = Replaced {
            port: Some(7391),
            addresses: vec![Origin::parse("https://example.test").unwrap()],
            transport: None,
            no_console: true,
        };
        let reference = "0123abcd-0000-4000-8000-00000000beef";
        let remembered = Remembered::of(vec![(reference.to_owned(), 987_654_321)]);
        let command = command(&restart("/opt/climon2/c2"), &replaced, &remembered);
        assert_eq!(command.get_program(), "/opt/climon2/c2");
        let arguments = command.get_args().collect::<Vec<_>>();
        let expected = "web --port 7391 --address https://example.test --no-console";
        assert_eq!(arguments, expected.split(' ').collect::<Vec<_>>());
        let said = format!("{command:?}");
        assert!(
            !said.contains("beef") && !said.contains("987654321"),
            "{said}"
        );
        let memo = named(&command, memo::VARIABLE).flatten().expect("named");

        let alone = [variable(memo::VARIABLE, &memo)];
        assert_eq!(
            handed(&alone),
            (None, Remembered::default()),
            "no hand-over"
        );
        let environment = [
            variable(handover::VARIABLE, OsStr::new("7,8")),
            variable(memo::VARIABLE, &memo),
        ];
        let (handover, recalled) = handed(&environment);
        assert_eq!(handover, Some(OsStr::new("7,8")));
        assert_eq!(recalled, remembered);
    }

    /// WLIFE-03: a start that is handed listeners and a lock, and no
    /// memo or one that does not hold control periods, remembers nothing.
    #[test]
    fn wlife_03_a_memo_that_holds_anything_else_is_nothing_remembered() {
        let only = [variable(handover::VARIABLE, OsStr::new("7,8"))];
        assert_eq!(handed(&only).1, Remembered::default());
        let mut command = Command::new("climon2-web-never-run");
        let (memo, held) = Memo::holding(&[b"not a period\n"]).unwrap();
        assert_eq!(held, 1);
        memo.pass(&mut command).unwrap();
        let value = named(&command, memo::VARIABLE).flatten().expect("named");
        assert_eq!(recalled(&value), Remembered::default());
        assert_eq!(recalled(OsStr::new("no memo")), Remembered::default());
    }

    /// WLIFE-03: what a memo has no room for is left out, and the rest
    /// passes. A period that cannot be passed at all passes none, and
    /// the memo that this web monitor was passed is not passed on.
    #[test]
    fn wlife_03_what_does_not_fit_is_left_out_and_nothing_stale_is_passed_on() {
        let reference = |index: usize| format!("{index:0>100}");
        let many: Vec<_> = (0..memo::MOST / 100)
            .map(|index| (reference(index), 7))
            .collect();
        let all = many.len();
        let command = command(&restart("c2"), &Replaced::default(), &Remembered::of(many));
        let value = named(&command, memo::VARIABLE).flatten().expect("named");
        let passed = recalled(&value).periods();
        assert!(
            passed.len() < all && passed.len() > all / 2,
            "{}",
            passed.len()
        );
        assert_eq!(passed[0], (reference(0), 7));

        let long = Remembered::of(vec![("x".repeat(memo::PART_MOST), 1)]);
        let command = command_of(&long);
        assert_eq!(named(&command, memo::VARIABLE), Some(None), "removed");
    }

    fn command_of(remembered: &Remembered) -> Command {
        command(&restart("c2"), &Replaced::default(), remembered)
    }

    /// WLIFE-03 (PS9): a restart that could not be made says why, and
    /// names the version. That a real one fails so is proven where a
    /// process of its own can fail it.
    #[test]
    fn wlife_03_a_restart_that_fails_says_why() {
        let error = io::Error::new(io::ErrorKind::NotFound, "no launcher");
        let failed = failed(&restart("c2"), &error);
        assert_eq!(failed.kind(), io::ErrorKind::NotFound);
        assert_eq!(
            failed.to_string(),
            "cannot restart the web monitor into climon2 1.2.3: no launcher"
        );
    }
}
