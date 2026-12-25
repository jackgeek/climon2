//! The web monitor's run: its log, its start and how it stops.
use crate::{
    Error,
    clock::{self, Clock, Now},
    control, edit,
    library::{self, Library, Verdict},
    list,
    log::{self, Log},
    pair,
    push::{self, Subscribers},
    records::Records,
    revoke, revoke_all,
    serve::{self, Doors},
    start::{self, Given, Serving},
    status,
    terminal::Lines,
    transport, visitors,
};
use climon2_core::{
    cli::Usage,
    layout::{ExecutableHome, HomeLayout},
    web::{Browsers, Replaced, Revoked, WebArgs},
};
use climon2_platform::{
    descriptor_limit, home,
    loopback::{self, Loopback},
    presentation, process,
    terminal::{self, Signals},
};
use std::{ffi::OsString, io, path::Path, time::Duration};

/// Runs a web monitor in the foreground until it is stopped. Arguments
/// exclude argv[0]: the CLI passes on what `c2 web` was given. Returns the
/// exit status of a stop: 128 + signal for Ctrl+C (130), a termination
/// (143) or a hang-up (129). A usage error fails with 2, before the climon2
/// home is touched; any other failure with the climon2 error code. Where
/// climon2 does not serve yet it only says so, whatever the arguments.
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error> {
    available(loopback::served())?;
    let arguments = WebArgs::parse(arguments).map_err(|_| Usage::wrong("web"))?;
    carry_out(arguments, &home::canonical()?)
}

/// Does what `arguments` ask for in the canonical climon2 home `home`:
/// runs the web monitor, or a verb for the one that runs.
fn carry_out(arguments: WebArgs, home: &Path) -> Result<u32, Error> {
    match arguments {
        WebArgs::Run(replaced) => {
            logged(home, |log| web(home, &replaced, log)).map_err(Error::from)
        }
        WebArgs::Pair(address) => pair::pair(home, address.as_ref()),
        WebArgs::Status { json } => status::status(home, json),
        WebArgs::Browsers(asked) => browsers(asked, home),
    }
}

/// Revokes what `revoked` says in the canonical climon2 home `home`.
fn revoking(revoked: &Revoked, home: &Path) -> Result<u32, Error> {
    match revoked {
        Revoked::One(named) => revoke::revoke(home, named),
        Revoked::All => revoke_all::revoke_all(home),
    }
}

/// Lists the paired browsers of the canonical climon2 home `home`, renames
/// one, or revokes, as `asked` says.
fn browsers(asked: Browsers, home: &Path) -> Result<u32, Error> {
    match asked {
        Browsers::List { json } => list::list(home, json),
        Browsers::Edit { browser, name } => edit::edit(home, &browser, &name),
        Browsers::Revoke(revoked) => revoking(&revoked, home),
    }
}

/// Refuses, with the climon2 error code, on a system where climon2 does not
/// serve yet: on Windows, until
/// [#1433](https://github.com/jackgeek/climon2/issues/1433).
fn available(served: bool) -> Result<(), Error> {
    if served {
        return Ok(());
    }
    Err(Error::new(
        climon2_core::exit::CLIMON2_ERROR,
        "the web monitor is not yet available on Windows",
    ))
}

/// Runs `work` with the log of this run as the subscriber of every thread,
/// with the `CLIMON2_LOG` filter.
fn logged(home: &Path, work: impl FnOnce(Log) -> io::Result<u32>) -> io::Result<u32> {
    let filter = std::env::var("CLIMON2_LOG").ok();
    let (dispatch, log) = log::open(home, filter.as_deref());
    // One web monitor runs in a process, so nothing else has set it.
    let _ = tracing::dispatcher::set_global_default(dispatch.clone());
    tracing::dispatcher::with_default(&dispatch, || work(log))
}

/// Starts, says so, and serves until a signal stops it. The signals are
/// caught before anything is written to the home, so a web monitor that is
/// stopped at any moment after that removes its state file. Where it was
/// started from is checked first: without that it could reach no session.
/// `replaced` is what the flags put in place of a setting for this run.
fn web(home: &Path, replaced: &Replaced, log: Log) -> io::Result<u32> {
    let signals = Signals::client()?;
    let mut clock = clock::web_clock();
    let started = clock.now();
    let mut records = Records::since(started, log, printed()?);
    let signal = library::executables()
        .and_then(|executables| {
            let begun = Begun {
                started,
                signals,
                replaced,
            };
            begun.serve(home, executables, clock.as_mut(), &mut records)
        })
        .inspect_err(|error| tracing::error!(%error, "web monitor failed"))?;
    records.stopped(clock.now(), signal);
    Ok(128 + signal)
}

/// A run that has begun: when it did, the signals that stop it, and what
/// the flags put in place of a setting.
struct Begun<'a> {
    started: Now,
    signals: Signals,
    replaced: &'a Replaced,
}

impl Begun<'_> {
    /// Starts the web monitor of the home `home`, says so, and serves until
    /// a signal stops it, which it returns.
    fn serve(
        &self,
        home: &Path,
        executables: ExecutableHome,
        clock: &mut dyn Clock,
        records: &mut Records,
    ) -> io::Result<u32> {
        let listen = |family: Loopback, port| family.listen(port);
        // No transport plugin can be installed yet: the transport plugin
        // specification brings them (#895).
        let plugins = transport::installed();
        let given = Given {
            replaced: self.replaced,
            plugins: plugins.as_ref(),
        };
        let serving = start::start(home, &listen, self.started.wall, &given)?;
        records.started(self.started, &serving)?;
        served(serving, monitor(home, executables), |doors| {
            // What the start says of notifications is said before the
            // first turn, so that a stop cannot come before it.
            records.notifications(self.started, &doors.notifications.lines());
            let stopped = || self.signals.termination_signal();
            serve::until_stopped(doors, clock, records, stopped)
        })
    }
}

/// The connections a web monitor has room for beside its monitor's: its
/// visitors, as many web views again, and its commands.
const CONNECTIONS: usize = 2 * visitors::MOST + control::MOST;

/// What starts the monitor library's thread for the home `home`, once the
/// web monitor holds its lock.
fn monitor(
    home: &Path,
    executables: ExecutableHome,
) -> impl FnOnce(&Serving) -> io::Result<(Library, Subscribers)> {
    let home = HomeLayout::at(home);
    move |serving| {
        let config = serving.config();
        let limits = &config.monitor().settings().limits;
        descriptor_limit::raise(library::descriptors(limits, CONNECTIONS));
        let home = home.map_err(io::Error::other)?;
        let notifications = &config.web().notifications;
        let hosts = push::Hosts::with(&notifications.extra_push_hosts);
        let hold = Duration::from_secs(notifications.hold_seconds.into());
        let (notifier, subscribers) =
            push::start(&home.web(), notifications.enabled, (hosts, hold))?;
        let board = serving.board().clone();
        let library = Library::start(home, executables, config, board, notifier)?;
        Ok((library, subscribers))
    }
}

/// Serves with `serve` beside the monitor that `monitor` starts, and then
/// stops that monitor, however serving ended. The signal that stopped the
/// web monitor, unless its sessions could not all be left.
fn served(
    mut serving: Serving,
    monitor: impl FnOnce(&Serving) -> io::Result<(Library, Subscribers)>,
    serve: impl FnOnce(Doors<'_>) -> io::Result<u32>,
) -> io::Result<u32> {
    let (library, mut subscribers) = monitor(&serving)?;
    let served = serve(serving.doors(&mut subscribers));
    let lock = serving.closes();
    let verdict = library.stop();
    // The lock goes first: a fail-stop runs nothing after it.
    drop(lock);
    judged(served, verdict, fail_stop)
}

/// What a web monitor ends with that was `served` and whose monitor's
/// shutdown came to `verdict`: a departure that is not confirmed fails it,
/// and a cleanup that is not calls `stop`, which ends the process. Either
/// way what failed before is said first.
fn judged(
    served: io::Result<u32>,
    verdict: Verdict,
    stop: impl FnOnce(io::Error) -> io::Error,
) -> io::Result<u32> {
    match verdict {
        Verdict::Clean => served,
        Verdict::Failed(why) => Err(also(served, &why)),
        Verdict::FailStop(why) => Err(stop(also(served, &why))),
    }
}

/// `why`, after the failure `served` holds, if any.
fn also(served: io::Result<u32>, why: &str) -> io::Error {
    let earlier = served.err().map(|error| format!("{error}; "));
    io::Error::other(format!("{}{why}", earlier.unwrap_or_default()))
}

/// Ends the whole process at once, as the TUI monitor does when a client
/// may still run (ADR 0011): no exit handler and no library's destructor
/// runs under it. Says `error` as the thin main would.
fn fail_stop(error: io::Error) -> io::Error {
    tracing::error!(%error, "web monitor failed");
    eprintln!("climon2: error: {error}");
    process::exit_immediately(climon2_core::exit::CLIMON2_ERROR as i32)
}

/// The lines printed on standard output.
fn printed() -> io::Result<Lines> {
    let output = terminal::output()?;
    let takes = move || terminal::takes_output(&output);
    Lines::new(io::stdout(), takes, presentation::utc_offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Verdict::{Clean, FailStop, Failed};

    /// What failed is all said, the serving's failure first, and only a
    /// cleanup that is not confirmed ends the process.
    #[test]
    fn a_shutdown_that_is_not_confirmed_fails_the_run() {
        let failed = || Err(io::Error::other("no turn"));
        let said = |served, verdict| {
            let mut stopped = false;
            let ended = judged(served, verdict, |error| {
                stopped = true;
                error
            });
            (ended.map_err(|error| error.to_string()), stopped)
        };
        let left = || Failed("not left".to_owned());
        let runs = || FailStop("still runs".to_owned());
        assert_eq!(said(Ok(2), Clean), (Ok(2), false));
        assert_eq!(said(failed(), Clean), (Err("no turn".to_owned()), false));
        assert_eq!(said(Ok(2), left()), (Err("not left".to_owned()), false));
        let both = "no turn; still runs".to_owned();
        assert_eq!(said(failed(), runs()), (Err(both), true));
    }

    /// Where climon2 does not serve yet, the run is refused before
    /// anything else.
    #[test]
    fn a_system_climon2_does_not_serve_on_refuses_the_run() {
        assert!(available(true).is_ok());
        let refused = available(false).unwrap_err();
        assert_eq!(refused.code, 125);
        assert_eq!(
            refused.to_string(),
            "the web monitor is not yet available on Windows"
        );
    }
}
