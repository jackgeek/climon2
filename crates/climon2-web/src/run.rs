//! The web monitor's run on macOS and Linux: its start, its one line on
//! the terminal and how it stops.
use crate::{Error, serve, start};
use climon2_core::{cli::Usage, web::WebArgs};
use climon2_platform::{clock, home, loopback::Loopback, terminal::Signals};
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
    Ok(web(&home)?)
}

/// Starts, says so, and serves until a signal stops it. The signals are
/// caught before anything is written to the home, so a web monitor that is
/// stopped at any moment after that removes its state file.
fn web(home: &std::path::Path) -> io::Result<u32> {
    let signals = Signals::client()?;
    let serving = start::start(
        home,
        &|family: Loopback, port| family.listen(port),
        clock::wall(),
    )?;
    // A terminal that is gone does not stop the web monitor.
    let _ = writeln!(io::stdout(), "{}", serving.announcement()?);
    let signal = serve::until_stopped(serving.listeners(), || signals.termination_signal())?;
    Ok(128 + signal)
}
