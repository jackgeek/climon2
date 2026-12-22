#![cfg(target_os = "linux")]
//! What the client-library loader does on Linux alone (#84), against the
//! [client library stand-in](../../../GLOSSARY.md#testing) in a private
//! executable home (`support/library_home.rs`): no other file is ever loaded
//! for the path requested, and a file the dynamic loader refuses is a
//! library for this process only when it starts with an x86-64 ELF header.
//! `library_unix.rs` holds what Linux and macOS share.

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;
#[path = "support/library_home.rs"]
mod library_home;

use climon2_core::layout::ExecutableHome;
use climon2_fixtures::stand_in;
use climon2_platform::library::{Failure, Loader};
use library_home::{Home, completes, image, loaded, scratch, version};
use std::{
    ffi::c_void,
    fs,
    path::{Path, PathBuf},
};

/// Names the requested executable home in the child of
/// `a_library_of_the_same_name_on_a_search_path_is_never_loaded_instead`.
const SEARCHED_CHILD: &str = "CLIMON2_LOADER_SEARCHED_HOME";

/// LIB-01 Fault, Linux (exact lookup prevails over `LD_LIBRARY_PATH`): "the
/// loader loaded another file" cannot happen here. In a process whose
/// `LD_LIBRARY_PATH` names a directory holding a library of the same file
/// name, one that describes another release, the requested file is the one
/// loaded: its calls are its own image's, and the other file is never
/// loaded at all.
#[test]
fn a_library_of_the_same_name_on_a_search_path_is_never_loaded_instead() {
    if let Some(home) = std::env::var_os(SEARCHED_CHILD) {
        let home = ExecutableHome::new(Path::new(&home)).unwrap();
        let requested = home.client_library(&version("0.1.0"));
        let library = match Loader::new(home).load(&version("0.1.0")) {
            Ok(library) => library,
            Err(error) => panic!("{:?}: {error}", error.failure()),
        };
        assert_eq!(
            image(library.functions().create as *const c_void),
            requested
        );
        let searched = PathBuf::from(std::env::var_os("LD_LIBRARY_PATH").unwrap());
        assert!(!loaded(
            &searched.join(climon2_core::layout::client_library_name())
        ));
        return;
    }
    let home = Home::new();
    home.stand_in("0.1.0", "0.1.0", &[]);
    let searched = scratch();
    let searched = searched.path().canonicalize().unwrap();
    let other = searched.join(climon2_core::layout::client_library_name());
    stand_in::compile(&other, "9.9.9", &[]).unwrap();
    completes(
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(fixture::fixture_args(
                "a_library_of_the_same_name_on_a_search_path_is_never_loaded_instead",
            ))
            .env(SEARCHED_CHILD, home.home().path())
            .env("LD_LIBRARY_PATH", &searched),
    );
}

/// LIB-02 Fault, Linux (incompatible architecture): a library whose ELF
/// header names another machine, and a file shorter than an ELF header, are
/// refused as "not an x86-64 ELF library", with the dynamic loader's own
/// message quoted after it.
#[test]
fn a_file_without_an_x86_64_elf_header_is_refused_as_no_x86_64_elf_library() {
    let home = Home::new();
    home.stand_in_for_another_architecture("0.1.0");
    fs::write(home.folder("0.2.0"), b"\x7fELF\x02\x01\x01").unwrap();
    for version in ["0.1.0", "0.2.0"] {
        let error = home.refusal(version);
        assert_eq!(
            error.failure(),
            Failure::IncompatibleArchitecture,
            "{version}: {error}"
        );
        assert!(
            error
                .to_string()
                .contains("it is not an x86-64 ELF library; the dynamic loader said: "),
            "{version}: {error}"
        );
    }
}
