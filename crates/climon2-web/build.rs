//! Builds the web monitor's page and compiles it in (ADR 0021): the pinned
//! Bun (`builder/bun.rs`) builds the page of the `page` folder
//! (`builder/page.rs`), and the table of its files is written for
//! `src/page.rs` to include. No built file is in the repository, so
//! building `climon2-web` needs Bun: this fetches the pinned one, or uses
//! the one `CLIMON2_BUN` names if it is the pinned one.
//!
//! On Windows the web monitor serves nothing yet (#1433), and no page is
//! built for it: the table is empty there.
//!
//! The modules are in `builder`, not `build`: the mutator leaves a folder
//! named `build` out of the copy of the workspace that it tests a mutant
//! in.
#[path = "builder/bun.rs"]
mod bun;
#[path = "builder/page.rs"]
mod page;

use std::{env, fs, io, path::PathBuf, process::ExitCode};

const BUN_PIN: &str = "../../pins/bun.txt";
const XTERM_PIN: &str = "../../pins/xterm.txt";

fn main() -> ExitCode {
    for input in ["build.rs", "builder", BUN_PIN, XTERM_PIN] {
        println!("cargo::rerun-if-changed={input}");
    }
    for source in page::SOURCES {
        println!("cargo::rerun-if-changed=page/{source}");
    }
    for variable in [bun::NAMED_VARIABLE, bun::CACHE_VARIABLE] {
        println!("cargo::rerun-if-env-changed={variable}");
    }
    let written = match env::var_os("CARGO_CFG_UNIX") {
        Some(_) => built(),
        None => unbuilt(),
    };
    match written {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("climon2-web: the page could not be built: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The folder that Cargo names in `variable`.
fn folder(variable: &str) -> io::Result<PathBuf> {
    env::var_os(variable)
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other(format!("Cargo set no {variable}")))
}

/// Writes the empty table of a target that no page is built for.
fn unbuilt() -> io::Result<()> {
    fs::write(folder("OUT_DIR")?.join("page.rs"), page::EMPTY_TABLE)
}

fn built() -> io::Result<()> {
    let (out, manifest) = (folder("OUT_DIR")?, folder("CARGO_MANIFEST_DIR")?);
    let pin = fs::read_to_string(manifest.join(BUN_PIN))?;
    let bun = bun::pinned(&pin, |name| env::var_os(name), &out.join("bun"))?;
    let pins = manifest.join(XTERM_PIN);
    let built = page::build(&bun, &manifest.join("page"), &pins, &out.join("page"))?;
    fs::write(out.join("page.rs"), page::table(&built, &out)?)
}
