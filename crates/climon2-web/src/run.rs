//! The web monitor's run on macOS and Linux: its start, its one line on
//! the terminal and how it stops.
use crate::{Error, clock, serve, start};
use climon2_core::{cli::Usage, web::WebArgs};
use climon2_platform::{home, logging::LogFile, loopback::Loopback, terminal::Signals};
use std::{
    ffi::OsString,
    io::{self, Write},
};

/// Runs a web monitor in the foreground until it is stopped. Arguments
/// exclude argv[0]: the CLI passes on what `c2 web` was given. Returns the
/// exit status of a stop: 128 + signal for Ctrl+C (130), a termination
/// (143) or a hang-up (129). A usage error fails with 2, before the climon2
/// home is touched; any other failure with the climon2 error code.
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error> {
    WebArgs::parse(arguments).map_err(|_| Usage::wrong("web"))?;
    let home = home::canonical()?;
    Ok(logged(&home, || web(&home))?)
}

/// Runs `work` with the web monitor's log, one for each run, as the
/// subscriber of every thread, with the `CLIMON2_LOG` filter. A log that
/// cannot be opened leaves the web monitor serving without one.
fn logged(home: &std::path::Path, work: impl FnOnce() -> io::Result<u32>) -> io::Result<u32> {
    let filter = std::env::var("CLIMON2_LOG").ok();
    let log = LogFile::web(home).and_then(|log| log.dispatch(filter.as_deref()));
    let Ok(dispatch) = log else {
        return work();
    };
    // One web monitor runs in a process, so nothing else has set it.
    let _ = tracing::dispatcher::set_global_default(dispatch.clone());
    tracing::dispatcher::with_default(&dispatch, work)
}

/// Starts, says so, and serves until a signal stops it. The signals are
/// caught before anything is written to the home, so a web monitor that is
/// stopped at any moment after that removes its state file.
fn web(home: &std::path::Path) -> io::Result<u32> {
    let signals = Signals::client()?;
    let mut clock = clock::web_clock();
    let started = clock.now();
    let serving = start::start(
        home,
        &|family: Loopback, port| family.listen(port),
        started.wall,
    )?;
    // A terminal that is gone does not stop the web monitor.
    let _ = writeln!(io::stdout(), "{}", serving.announcement()?);
    let signal = serve::until_stopped(serving.listeners(), clock.as_mut(), started, || {
        signals.termination_signal()
    })?;
    Ok(128 + signal)
}
