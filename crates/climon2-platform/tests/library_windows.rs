//! The shared client-library loader on Windows against the
//! [client library stand-in](../../../GLOSSARY.md#testing), which
//! `climon2_fixtures::stand_in` compiles with MSVC into a private executable
//! home, exact or with one defect (#1627). No shipped program is built or
//! started. The stand-in's calls abort, so a test process that survives
//! proves nothing called them.
#![cfg(windows)]
use climon2_core::{VersionName, layout::ExecutableHome};
use climon2_fixtures::stand_in;
use climon2_platform::library::{Failure, Loader};
use std::{fs, path::PathBuf};

/// A private climon2 executable home.
struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        Self(
            tempfile::Builder::new()
                .prefix("loader-")
                .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
                .unwrap(),
        )
    }

    /// The canonical home, as the client executable resolves it.
    fn home(&self) -> ExecutableHome {
        ExecutableHome::new(&self.0.path().canonicalize().unwrap()).unwrap()
    }

    /// Installs the stand-in describing `release`, built with `options`, as
    /// `release`'s library.
    fn stand_in(&self, release: &str, options: &[&str]) -> PathBuf {
        let library = self.home().client_library(&version(release));
        fs::create_dir_all(library.parent().unwrap()).unwrap();
        stand_in::compile(&library, release, options).unwrap();
        library
    }
}

fn version(text: &str) -> VersionName {
    text.parse().unwrap()
}

/// The exact stand-in loads by its path, and the loader reads its
/// description: the requirements and capabilities the stand-in declares.
#[test]
fn the_exact_stand_in_loads_with_its_description() {
    let home = Home::new();
    home.stand_in("0.1.0", &[]);
    let library = Loader::new(home.home()).load(&version("0.1.0")).unwrap();
    let requirements = library.requirements();
    assert_eq!(requirements.instance_bytes, 1_000_000);
    assert_eq!(requirements.workers, 2);
    assert_eq!(library.capabilities(), ["status-v1", "odd-\u{fffd}", ""]);
}

/// A defect macro reaches MSVC's build: with one, the stand-in describes
/// what that macro says.
#[test]
fn a_defect_macro_shapes_the_stand_in() {
    let home = Home::new();
    home.stand_in("0.1.0", &["-DWORKERS=5", "-DNO_CAPABILITIES"]);
    let library = Loader::new(home.home()).load(&version("0.1.0")).unwrap();
    assert_eq!(library.requirements().workers, 5);
    assert!(library.capabilities().is_empty());
}

/// Without the bootstrap export, the stand-in is refused as missing it.
#[test]
fn a_stand_in_without_the_bootstrap_is_refused_as_missing_it() {
    let home = Home::new();
    home.stand_in("0.1.0", &["-DNO_BOOTSTRAP"]);
    let Err(error) = Loader::new(home.home()).load(&version("0.1.0")) else {
        panic!("loaded");
    };
    assert_eq!(error.failure(), Failure::MissingSymbol, "{error}");
}
