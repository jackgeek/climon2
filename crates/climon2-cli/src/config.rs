//! `c2 config` (#1055): every setting, its value and its default, as a
//! commented `config.toml`. It reads the file the environment's climon2
//! home holds and changes nothing: it runs no home owner check, and
//! creates neither the home nor its log.
use crate::Error;
use climon2_core::config::{
    ConfigSource,
    view::{self, Request, Shown},
};
use climon2_platform::home;

/// Prints the view `shown` and `path` ask for. `--defaults` never reads the
/// file.
pub fn run(shown: Shown, path: Option<&str>) -> Result<u32, Error> {
    let home = home::named()?;
    let source = match shown {
        Shown::Defaults => None,
        Shown::Every | Shown::Changed => Some(ConfigSource::read(&home).map_err(failed)?),
    };
    let file = home.config().display().to_string();
    let request = Request {
        version: env!("CARGO_PKG_VERSION"),
        file: &file,
        path,
        shown,
    };
    let text = source.as_ref().and_then(ConfigSource::text);
    print!("{}", view::render(&request, text).map_err(failed)?);
    Ok(0)
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::new(climon2_core::exit::CLIMON2_ERROR, error)
}
