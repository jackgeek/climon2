//! Test-only fixture, never shipped (#1580): the installer of the
//! [second-release fixture](../../../../GLOSSARY.md#testing). Run as
//! `install --dir DIRECTORY`, it installs the release beside it, as this
//! package's version, into the executable home DIRECTORY with the
//! `climon2-install` library, as the second release's own installer would.
//! A test that installs that release over a live executable home runs it as
//! a process of its own: an installation in the test's process holds each
//! file open for writing while the test's other threads fork, and Linux
//! refuses to execute a file any process holds open for writing (ETXTBSY).
//! Only the Unix installer has that library form, so on Windows it refuses.

use std::process::ExitCode;

/// This installer's release identity, compiled in.
#[cfg(unix)]
const RELEASE: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    match install(std::env::args_os().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("climon2: error: {error}");
            ExitCode::from(125)
        }
    }
}

#[cfg(unix)]
fn install(arguments: Vec<std::ffi::OsString>) -> std::io::Result<()> {
    let [option, destination] = arguments.as_slice() else {
        return Err(std::io::Error::other("usage: install --dir DIRECTORY"));
    };
    if option != "--dir" {
        return Err(std::io::Error::other("usage: install --dir DIRECTORY"));
    }
    let executable = std::env::current_exe()?.canonicalize()?;
    let release = executable.parent().expect("an executable is in a folder");
    let payload = climon2_install::Payload::from_directory(release, RELEASE)?;
    climon2_install::install(&payload, std::path::Path::new(destination)).map(drop)
}

#[cfg(windows)]
fn install(_: Vec<std::ffi::OsString>) -> std::io::Result<()> {
    Err(std::io::Error::other(
        "the second-release installer runs only on Unix",
    ))
}
