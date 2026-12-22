//! The web monitor's run: its start, its one line on the terminal and how
//! it stops.
use crate::{Error, clock, serve, start};
use climon2_core::{cli::Usage, web::WebArgs};
use climon2_platform::{
    home,
    logging::LogFile,
    loopback::{self, Loopback},
    terminal::Signals,
};
use std::{
    ffi::OsString,
    io::{self, Write},
};

/// Runs a web monitor in the foreground until it is stopped. Arguments
/// exclude argv[0]: the CLI passes on what `c2 web` was given. Returns the
/// exit status of a stop: 128 + signal for Ctrl+C (130), a termination
/// (143) or a hang-up (129). A usage error fails with 2, before the climon2
/// home is touched; any other failure with the climon2 error code. Where
/// climon2 does not serve yet it only says so, whatever the arguments.
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error> {
    available(loopback::served())?;
    WebArgs::parse(arguments).map_err(|_| Usage::wrong("web"))?;
    let home = home::canonical()?;
    Ok(logged(&home, || web(&home))?)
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

#[cfg(test)]
mod tests {
    use super::*;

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
