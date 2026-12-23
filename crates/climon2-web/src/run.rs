//! The web monitor's run: its log, its start and how it stops.
use crate::{
    Error, clock,
    log::{self, Log},
    pair,
    records::Records,
    serve, start,
    terminal::Lines,
};
use climon2_core::{cli::Usage, web::WebArgs};
use climon2_platform::{
    home,
    loopback::{self, Loopback},
    presentation,
    terminal::{self, Signals},
};
use std::{ffi::OsString, io, path::Path};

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
        WebArgs::Run => Ok(logged(home, |log| web(home, log))?),
        WebArgs::Pair => pair::pair(home),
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
/// stopped at any moment after that removes its state file.
fn web(home: &Path, log: Log) -> io::Result<u32> {
    let signals = Signals::client()?;
    let mut clock = clock::web_clock();
    let started = clock.now();
    let mut records = Records::since(started, log, printed()?);
    let listen = |family: Loopback, port| family.listen(port);
    let signal = start::start(home, &listen, started.wall)
        .and_then(|mut serving| {
            records.started(started, &serving)?;
            serve::until_stopped(serving.doors(), clock.as_mut(), &mut records, || {
                signals.termination_signal()
            })
        })
        .inspect_err(|error| tracing::error!(%error, "web monitor failed"))?;
    records.stopped(clock.now(), signal);
    Ok(128 + signal)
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
