//! `c2 config` (#1055): every setting, its value and its default, as a
//! commented `config.toml` or as JSON (#1056). It reads the file the
//! environment's climon2 home holds and changes nothing: it runs no home
//! owner check, and creates neither the home nor its log. A file some
//! command would refuse is still shown, and exits 125.
pub mod change;

use crate::Error;
use climon2_core::{
    config::{
        ConfigSource,
        view::{self, Form, Request, Shown},
    },
    exit::CLIMON2_ERROR,
    layout::HomeLayout,
};
use climon2_platform::{home, runtime};

/// Prints the view `shown`, `path` and `form` ask for. `--defaults` never
/// reads the file.
pub fn run(shown: Shown, path: Option<&str>, form: Form) -> Result<u32, Error> {
    let home = home::named()?;
    let source = read(&home, shown)?;
    let file = home.config().display().to_string();
    let request = Request {
        version: env!("CARGO_PKG_VERSION"),
        file: &file,
        path,
        shown,
        form,
        held: climon2_config::admissible,
        folder: runtime::EXAMPLE_DIRECTORY,
    };
    let text = source.as_ref().and_then(ConfigSource::text);
    let view = view::render(&request, text)?;
    print!("{}", view.text);
    Ok([0, CLIMON2_ERROR][usize::from(view.refused)])
}

/// The home's `config.toml`, unless `--defaults` never reads it.
fn read(home: &HomeLayout, shown: Shown) -> Result<Option<ConfigSource>, Error> {
    match shown {
        Shown::Defaults => Ok(None),
        Shown::Every | Shown::Changed => ConfigSource::read(home).map(Some).map_err(failed),
    }
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::new(CLIMON2_ERROR, error)
}
