//! The web monitor's run: its log, its start and how it stops, or restarts
//! in place for an upgrade (`restart`).
use crate::{
    Error, browsers,
    clock::{self, Clock, Now},
    control, edit,
    library::{self, Library, Verdict},
    list,
    log::{self, Log},
    pair,
    push::{self, Subscribers},
    records::Records,
    remembered::Remembered,
    restart, revoke, revoke_all,
    serve::{self, Doors, Ended},
    start::{self, Given, Serving},
    status,
    terminal::Lines,
    transport,
    upgrade::Upgrade,
    visitors,
};
use climon2_core::{
    cli::Usage,
    layout::{ExecutableHome, HomeLayout},
    web::{Browsers, Replaced, Revoked, WebArgs},
};
use climon2_platform::{
    descriptor_limit, home,
    home_lock::Held,
    loopback::Loopback,
    presentation, process,
    terminal::{self, Signals},
    upgrade::{Restart, Watch},
};
use std::{ffi::OsString, fs::File, io, net::TcpListener, path::Path, sync::Arc, time::Duration};

/// Runs a web monitor in the foreground until it is stopped. Arguments
/// exclude argv[0]: the CLI passes on what `c2 web` was given. Returns the
/// exit status of a stop: 128 + signal for Ctrl+C (130), a termination
/// (143) or a hang-up (129). On Windows Ctrl+Break stops it as Ctrl+C
/// does, a console that closes, a sign-out and a shutdown are the hang-up,
/// and nothing gives 143 (ADR 0025, decision 7). A usage error fails with
/// 2, before the climon2 home is touched; any other failure with the
/// climon2 error code.
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error> {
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
        Browsers::Edit {
            browser,
            name,
            notifications_off,
        } => {
            let edits = edit::Edits {
                name: name.as_deref(),
                notifications_off,
            };
            edit::edit(home, &browser, edits)
        }
        Browsers::Revoke(revoked) => revoking(&revoked, home),
    }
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

/// Starts, says so, and serves until a signal stops it, or until a new
/// version is installed, which it restarts into in place and never
/// returns from (`restart`). The signals are caught before anything is
/// written to the home, so a web monitor that is stopped at any moment
/// after that removes its state file. Where it was started from is
/// checked first: without that it could reach no session. `replaced` is
/// what the flags put in place of a setting for this run.
fn web(home: &Path, replaced: &Replaced, log: Log) -> io::Result<u32> {
    let signals = Signals::client()?;
    let mut clock = clock::web_clock();
    let started = clock.now();
    let mut records = Records::since(started, log, printed()?);
    let environment: Vec<_> = std::env::vars_os().collect();
    let signal = library::executables()
        .and_then(|executables| {
            let begun = Begun {
                started,
                signals,
                replaced,
                environment: &environment,
            };
            begun.serve(home, executables, clock.as_mut(), &mut records)
        })
        .inspect_err(|error| tracing::error!(%error, "web monitor failed"))?;
    records.stopped(clock.now(), signal);
    Ok(128 + signal)
}

/// A run that has begun: when it did, the signals that stop it, what the
/// flags put in place of a setting, and the environment it was started
/// in, which says what a web monitor that restarted in place hands it.
struct Begun<'a> {
    started: Now,
    signals: Signals,
    replaced: &'a Replaced,
    environment: &'a [(OsString, OsString)],
}

/// What a web monitor that restarts in place still holds: its listeners
/// and its home's lock.
type Sockets = (Vec<TcpListener>, Held);

impl Begun<'_> {
    /// The signal that stops this run, if one came since the last look.
    fn stopping(&self) -> Option<u32> {
        stopping(self.signals.termination_signal(), self.signals.take_break())
    }

    /// Starts the web monitor of the home `home`, says so, and serves until
    /// a signal stops it, which it returns. A new version that is
    /// installed is restarted into at once: nothing holds that back but
    /// settings that would refuse the start (`upgrade`).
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
        let (handed, recalled) = restart::handed(self.environment);
        let given = Given {
            replaced: self.replaced,
            plugins: plugins.as_ref(),
            handed,
        };
        let serving = start::start(home, &listen, self.started.wall, &given)?;
        records.started(self.started, &serving)?;
        // Settings that stay invalid hold a restart back without end.
        let watch = Watch::watching(Some(&executables), Duration::MAX);
        let reported = serving.reported().to_vec();
        let mut upgrade = Upgrade::new(watch, || given.serves_next(home, &reported));
        let serve = |doors: Doors<'_>| {
            // What the start says of notifications is said before the
            // first turn, so that a stop cannot come before it.
            records.notifications(self.started, &doors.notifications.lines());
            let stopped = || self.stopping();
            let due = |now: Now| upgrade.turn(now.monotonic);
            serve::until_ended(doors, clock, records, stopped, due)
        };
        let monitor = monitor(home, executables, recalled);
        served(serving, monitor, serve, |restart, sockets, remembered| {
            left(self.stopping(), || {
                restart::restarted(&restart, self.replaced, sockets, &remembered)
            })
        })
    }
}

/// The signal number of an interrupt, which Ctrl+C sends.
const INTERRUPT: u32 = 2;

/// What stops the web monitor or a command that waits on its terminal, if
/// anything came: the `signal` that was heard, or a Ctrl+Break, which only
/// a Windows console has and which stops them as Ctrl+C does (ADR 0025,
/// decision 7). A signal comes first.
pub(crate) fn stopping(signal: Option<u32>, broke: bool) -> Option<u32> {
    signal.or(broke.then_some(INTERRUPT))
}

/// What a web monitor that gave its place up ends with: a signal that
/// came meanwhile, `stopped`, stops it instead, with its number. Otherwise
/// `restart` runs the new version in its place, and returns only the
/// reason when that fails.
fn left(stopped: Option<u32>, restart: impl FnOnce() -> io::Error) -> io::Result<u32> {
    match stopped {
        Some(signal) => {
            tracing::info!(signal, "web monitor stopped during its upgrade restart");
            Ok(signal)
        }
        None => Err(restart()),
    }
}

/// The connections a web monitor has room for beside its monitor's: its
/// visitors, as many web views again, and its commands.
const CONNECTIONS: usize = 2 * visitors::MOST + control::MOST;

/// What starts the monitor library's thread for the home `home`, once the
/// web monitor holds its lock. `recalled` is what the web monitor that
/// this one took the place of remembered, if one did.
fn monitor(
    home: &Path,
    executables: ExecutableHome,
    recalled: Remembered,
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
        let board = serving.board().clone();
        let lines = board.lines().clone();
        let given = push::Given {
            hosts,
            hold,
            clock: Arc::new(move || lines.now()),
            life: browsers::Life::days(config.web().pairing_days),
            served: serving.addresses()?,
        };
        let (notifier, subscribers) = push::start(&home.web(), notifications.enabled, given)?;
        let library = Library::start(home, executables, config, (board, recalled), notifier)?;
        Ok((library, subscribers))
    }
}

/// Serves with `serve` beside the monitor that `monitor` starts, and then
/// stops that monitor, however serving ended. The signal that stopped the
/// web monitor, unless its sessions could not all be left.
///
/// A web monitor that ended to restart in place gives its place up
/// instead: its monitor gives every session up and is stopped, and
/// `restart` is given the listeners, the lock and what the monitor
/// remembers. By then what sends notifications here is told to end.
/// `restart` returns only when the web monitor does not
/// restart after all, and then this run ends as any other does.
fn served(
    mut serving: Serving,
    monitor: impl FnOnce(&Serving) -> io::Result<(Library, Subscribers)>,
    serve: impl FnOnce(Doors<'_>) -> io::Result<Ended>,
    restart: impl FnOnce(Restart, Sockets, Remembered) -> io::Result<u32>,
) -> io::Result<u32> {
    let (library, mut subscribers) = monitor(&serving)?;
    let served = match serve(serving.doors(&mut subscribers)) {
        Ok(Ended::Restarting(into)) => {
            let sockets = serving.restarts();
            let (verdict, remembered) = library.restart();
            // Where the system starts the new web monitor beside this
            // process, which waits for it, nothing may send notifications
            // here any longer: a revocation reaches the new one alone.
            drop(subscribers);
            // The lock goes with the sockets, before the verdict is
            // looked at.
            return judged(restart(into, sockets, remembered), verdict, fail_stop);
        }
        Ok(Ended::Stopped(signal)) => Ok(signal),
        Err(error) => Err(error),
    };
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
    let takes = room(terminal::output().ok(), terminal::takes_output);
    Lines::new(io::stdout(), takes, presentation::utc_offset)
}

/// Says, each time it is asked, whether `output` takes a line now, as
/// `takes` answers for one that is there. With
/// no output to ask, every line counts as taken, as it does for an output
/// that cannot answer: standard output that is closed, or on Windows one
/// that is no console, which the platform gives no copy of. A write to
/// either never holds the web monitor up, since a thread of their own
/// writes the lines (`terminal.rs`).
fn room(output: Option<File>, takes: impl Fn(&File) -> bool) -> impl Fn() -> bool {
    move || output.as_ref().is_none_or(&takes)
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

    /// ADR 0025, decision 7: a Ctrl+Break stops the web monitor as a
    /// Ctrl+C does, with 130. A signal that was heard comes first, and
    /// with neither nothing stops it.
    #[test]
    fn a_break_stops_the_web_monitor_as_an_interrupt_does() {
        assert_eq!(stopping(None, true), Some(2));
        assert_eq!(stopping(Some(1), true), Some(1));
        assert_eq!(stopping(Some(15), false), Some(15));
        assert_eq!(stopping(None, false), None);
    }

    /// An output is asked whether it takes a line, and one that is not
    /// there to ask counts as taking every line.
    #[test]
    fn an_output_that_cannot_be_asked_counts_as_taking_lines() {
        assert!(room(None, |_| false)());
        for answer in [true, false] {
            let file = tempfile::tempfile().unwrap();
            assert_eq!(room(Some(file), |_| answer)(), answer);
        }
    }

    /// A monitor on the home at `home`, as a run starts it.
    fn library(home: &Path) -> impl FnOnce(&Serving) -> io::Result<(Library, Subscribers)> {
        let executables = home.join("executables");
        std::fs::create_dir_all(&executables).unwrap();
        let recalled = Remembered::of(vec![("not-listed".to_owned(), 3)]);
        monitor(home, ExecutableHome::new(&executables).unwrap(), recalled)
    }

    /// WLIFE-03 (PS9): a web monitor that ends to restart in place gives
    /// its listeners up still bound and its lock still held, with its
    /// state file gone, and ends with what the restart came to when it
    /// did not restart after all. One that a signal stopped restarts
    /// nothing, and lets the lock go.
    #[test]
    fn wlife_03_a_web_monitor_that_restarts_gives_up_its_sockets_and_its_lock() {
        let home = start::tests::home();
        let root = std::fs::canonicalize(home.path()).unwrap();
        let into = || Restart {
            into: "1.2.3".parse().unwrap(),
            launcher: "c2".into(),
        };
        let serving = start::tests::plain(&root);
        let address = serving.listeners()[0].local_addr().unwrap();
        let state = root.join("web/state.json");
        let ended = served(
            serving,
            library(&root),
            |_| Ok(Ended::Restarting(into())),
            |restart, (listeners, lock), remembered| {
                assert_eq!(restart, into());
                assert_eq!(listeners[0].local_addr().unwrap(), address);
                std::net::TcpStream::connect(address).expect("the port is open");
                assert!(!state.exists(), "the state file is gone");
                let second = start::tests::refused(&root);
                assert!(second.contains("already running"), "{second}");
                assert_eq!(remembered, Remembered::default(), "nothing was controlled");
                drop(lock);
                Ok(15)
            },
        );
        assert_eq!(ended.unwrap(), 15);

        let serving = start::tests::plain(&root);
        let never = |_, _, _| panic!("a web monitor that is stopped does not restart");
        let ended = served(serving, library(&root), |_| Ok(Ended::Stopped(2)), never);
        assert_eq!(ended.unwrap(), 2);
        let serving = start::tests::plain(&root);
        let failed = |_: Doors<'_>| Err(io::Error::other("no turn"));
        let ended = served(serving, library(&root), failed, never);
        assert_eq!(ended.unwrap_err().to_string(), "no turn");
        drop(start::tests::plain(&root));
    }

    /// WLIFE-03-W: when the new web monitor is started, the thread that
    /// sends notifications in this process ends, and lets the subscriptions
    /// and the notification key go with it. On Windows this process waits
    /// for the new one, and must send nothing meanwhile.
    #[test]
    fn wlife_03_nothing_sends_notifications_once_the_web_monitor_restarts() {
        let home = start::tests::home();
        let root = std::fs::canonicalize(home.path()).unwrap();
        // The thread that sends holds the clock for as long as it runs.
        let clock: push::Clock = Arc::new(|| Duration::ZERO);
        let given = push::Given {
            clock: Arc::clone(&clock),
            ..push::tests::given(push::tests::hosts())
        };
        let web = root.join("web");
        let ended = served(
            start::tests::plain(&root),
            |serving| {
                let (library, _) = library(&root)(serving)?;
                let (_, subscribers) = push::start(&web, true, given)?;
                assert_eq!(Arc::strong_count(&clock), 2, "it runs");
                Ok((library, subscribers))
            },
            |_| {
                Ok(Ended::Restarting(Restart {
                    into: "1.2.3".parse().unwrap(),
                    launcher: "c2".into(),
                }))
            },
            |_, _, _| {
                climon2_test_term::give_up::wait_for("the thread that sends to end", || {
                    (Arc::strong_count(&clock) == 1).then_some(())
                });
                Ok(15)
            },
        );
        assert_eq!(ended.unwrap(), 15);
    }

    /// WLIFE-03: a signal that came while the web monitor gave its place
    /// up stops it, and nothing is restarted. Without one the restart is
    /// made, and its failure is the run's.
    #[test]
    fn wlife_03_a_signal_that_came_meanwhile_stops_the_web_monitor_instead() {
        let never = || panic!("a web monitor that is stopped restarts nothing");
        assert_eq!(left(Some(15), never).unwrap(), 15);
        let failed = left(None, || io::Error::other("no launcher"));
        assert_eq!(failed.unwrap_err().to_string(), "no launcher");
    }
}
