#![cfg(target_os = "macos")]
//! What the client-library loader does on macOS alone (#84), against the
//! [client library stand-in](../../../GLOSSARY.md#testing) in a private
//! executable home (`support/library_home.rs`). dyld looks for a library's
//! file name in every `DYLD_LIBRARY_PATH` directory before it opens an
//! absolute path, so the loader checks which file was loaded and refuses
//! another one; and a file dyld refuses is a library for this process only
//! when it has a Mach-O slice dyld would load here. dyld reads
//! `DYLD_LIBRARY_PATH` when a process starts, so each of those tests runs
//! itself again as a child with the variable set. `library_unix.rs` holds
//! what Linux and macOS share.

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;
#[path = "support/library_home.rs"]
mod library_home;

use climon2_core::layout::ExecutableHome;
use climon2_fixtures::stand_in;
use climon2_platform::library::{Failure, Loader};
use library_home::{Home, completes, scratch, version};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Names the requested executable home in the child of
/// `library_substituted_through_dyld_library_path_is_refused_even_without_a_bootstrap`.
const DECOY_CHILD: &str = "CLIMON2_LOADER_DECOY_HOME";

/// LIB-01 Fault, macOS (exact lookup prevails over `DYLD_LIBRARY_PATH`; owner
/// decisions on #84): in a process whose `DYLD_LIBRARY_PATH` names a
/// directory holding a stand-in of the same file name that lacks
/// `climon2_client_get_interface`, dyld loads that decoy for the requested
/// path. The loader checks substitution before blaming a missing symbol on the
/// requested file: it refuses a substituted image, naming the decoy.
#[test]
fn library_substituted_through_dyld_library_path_is_refused_even_without_a_bootstrap() {
    if let Some(home) = std::env::var_os(DECOY_CHILD) {
        let home = ExecutableHome::new(Path::new(&home)).unwrap();
        let Err(error) = Loader::new(home).load(&version("0.1.0")) else {
            panic!("the decoy loaded");
        };
        assert_eq!(error.failure(), Failure::SubstitutedImage, "{error}");
        let decoys = PathBuf::from(std::env::var_os("DYLD_LIBRARY_PATH").unwrap());
        let decoy = decoys.join(climon2_core::layout::client_library_name());
        assert!(
            error.to_string().contains(decoy.to_str().unwrap()),
            "{error}"
        );
        return;
    }
    let home = Home::new();
    home.stand_in("0.1.0", "0.1.0", &[]);
    let decoys = scratch();
    let decoys = decoys.path().canonicalize().unwrap();
    let decoy = decoys.join(climon2_core::layout::client_library_name());
    stand_in::compile(&decoy, "0.1.0", &["-DNO_BOOTSTRAP"]).unwrap();
    completes(
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(fixture::fixture_args(
                "library_substituted_through_dyld_library_path_is_refused_even_without_a_bootstrap",
            ))
            .env(DECOY_CHILD, home.home().path())
            .env("DYLD_LIBRARY_PATH", &decoys),
    );
}

/// Names the requested executable home in the child of
/// `library_substituted_through_dyld_library_path_is_refused_naming_the_file_loaded`.
const SUBSTITUTE_CHILD: &str = "CLIMON2_LOADER_SUBSTITUTE_HOME";

/// LIB-01 Fault, macOS (exact lookup prevails over `DYLD_LIBRARY_PATH`; owner
/// decision on #84): in a process whose `DYLD_LIBRARY_PATH` names a
/// directory holding an exact stand-in of the same file name, dyld loads
/// that one for the requested path, bootstrap and all. The loader asks which
/// image the bootstrap it found belongs to and refuses the substitute,
/// naming both the file requested and the file loaded. Nothing calls the
/// substitute's bootstrap: it describes the release requested, so a loader
/// that called it would have accepted it.
#[test]
fn library_substituted_through_dyld_library_path_is_refused_naming_the_file_loaded() {
    if let Some(home) = std::env::var_os(SUBSTITUTE_CHILD) {
        let home = ExecutableHome::new(Path::new(&home)).unwrap();
        let requested = home.client_library(&version("0.1.0"));
        let Err(error) = Loader::new(home).load(&version("0.1.0")) else {
            panic!("the substitute loaded");
        };
        assert_eq!(error.failure(), Failure::SubstitutedImage, "{error}");
        assert_eq!(error.library(), requested);
        let substitutes = PathBuf::from(std::env::var_os("DYLD_LIBRARY_PATH").unwrap());
        let substitute = substitutes.join(climon2_core::layout::client_library_name());
        let expected = format!(
            "cannot load the client library {}: the dynamic loader loaded {} instead",
            requested.display(),
            substitute.display()
        );
        assert!(error.to_string().contains(&expected), "{error}");
        return;
    }
    let home = Home::new();
    home.stand_in("0.1.0", "0.1.0", &[]);
    let substitutes = scratch();
    let substitutes = substitutes.path().canonicalize().unwrap();
    let substitute = substitutes.join(climon2_core::layout::client_library_name());
    stand_in::compile(&substitute, "0.1.0", &[]).unwrap();
    completes(
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(fixture::fixture_args(
                "library_substituted_through_dyld_library_path_is_refused_naming_the_file_loaded",
            ))
            .env(SUBSTITUTE_CHILD, home.home().path())
            .env("DYLD_LIBRARY_PATH", &substitutes),
    );
}

/// Names the requested executable home in the child of
/// `a_substitute_without_a_bootstrap_is_refused_naming_every_loaded_image_of_its_name`.
const NAMED_CHILD: &str = "CLIMON2_LOADER_NAMED_HOME";
/// Names the file that child runs from.
const NAMED_HOST: &str = "CLIMON2_LOADER_NAMED_HOST";

/// LIB-01 Fault, macOS (a decoy without the bootstrap; owner decision on
/// #84): when the file dyld loaded through `DYLD_LIBRARY_PATH` lacks
/// `climon2_client_get_interface`, no symbol names its image, so the refusal
/// lists every loaded image with the library's file name, the main
/// executable included, in dyld's load order. The child runs as a copy of
/// this test binary named like the library, outside the search path, so the
/// refusal names that copy first and the decoy second.
#[test]
fn a_substitute_without_a_bootstrap_is_refused_naming_every_loaded_image_of_its_name() {
    if let Some(home) = std::env::var_os(NAMED_CHILD) {
        let home = ExecutableHome::new(Path::new(&home)).unwrap();
        let Err(error) = Loader::new(home).load(&version("0.1.0")) else {
            panic!("the decoy loaded");
        };
        assert_eq!(error.failure(), Failure::SubstitutedImage, "{error}");
        let host = PathBuf::from(std::env::var_os(NAMED_HOST).unwrap());
        let decoys = PathBuf::from(std::env::var_os("DYLD_LIBRARY_PATH").unwrap());
        let decoy = decoys.join(climon2_core::layout::client_library_name());
        let expected = format!(
            "loaded a file of the same name ({}, {}) instead",
            host.display(),
            decoy.display()
        );
        assert!(error.to_string().contains(&expected), "{error}");
        return;
    }
    let home = Home::new();
    home.stand_in("0.1.0", "0.1.0", &[]);
    let scratch = scratch();
    let scratch = scratch.path().canonicalize().unwrap();
    let (decoys, hosts) = (scratch.join("search"), scratch.join("host"));
    fs::create_dir(&decoys).unwrap();
    fs::create_dir(&hosts).unwrap();
    let decoy = decoys.join(climon2_core::layout::client_library_name());
    stand_in::compile(&decoy, "0.1.0", &["-DNO_BOOTSTRAP"]).unwrap();
    // `cp` writes the copy, as `climon2_test_term::copy_executable` does.
    let host = hosts.join(climon2_core::layout::client_library_name());
    completes(
        std::process::Command::new("cp")
            .arg(std::env::current_exe().unwrap())
            .arg(&host),
    );
    completes(
        std::process::Command::new(&host)
            .args(fixture::fixture_args(
                "a_substitute_without_a_bootstrap_is_refused_naming_every_loaded_image_of_its_name",
            ))
            .env(NAMED_CHILD, home.home().path())
            .env(NAMED_HOST, &host)
            .env("DYLD_LIBRARY_PATH", &decoys),
    );
}

/// LIB-02 Fault, macOS (incompatible architecture): a thin library of the
/// other Mac architecture, and a file that is no Mach-O file, are refused
/// as "not a Mach-O library with a slice for this process", with dyld's own
/// message quoted after it.
#[test]
fn a_file_without_a_slice_for_this_process_is_refused_as_no_mach_o_library_for_it() {
    let home = Home::new();
    home.stand_in_for_another_architecture("0.1.0");
    fs::write(home.folder("0.2.0"), "not a client library\n").unwrap();
    for version in ["0.1.0", "0.2.0"] {
        let error = home.refusal(version);
        assert_eq!(
            error.failure(),
            Failure::IncompatibleArchitecture,
            "{version}: {error}"
        );
        assert!(
            error.to_string().contains(
                "it is not a Mach-O library with a slice for this process; \
                 the dynamic loader said: "
            ),
            "{version}: {error}"
        );
    }
}
