//! The second-release fixture on Windows (#550, #551): the test-only
//! `climon2-second-release` package's daemon and client library, installed
//! in a test's product beside the release under test as release 0.0.97.
use super::{Package, VERSION};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The second-release fixture's version, its release identity.
pub const SECOND: &str = "0.0.97";
/// What every test-hooks build contains, and the second-release fixture's
/// library must not: its missing fault points are its private behaviour.
const HOOK_MARKER: &[u8] = b"CLIMON2_TEST_HOOKS_ENABLED";

/// The second-release fixture's session daemon and client library, as
/// Cargo built them beside this build's binaries.
fn second_release_artifacts() -> (PathBuf, PathBuf) {
    let binaries = Path::new(env!("CARGO_BIN_EXE_climon2-cli"))
        .parent()
        .unwrap()
        .to_owned();
    let daemon = binaries.join("climon2-second-release-daemon.exe");
    let library = binaries.join("deps").join("climon2_second_release.dll");
    for built in [&daemon, &library] {
        assert!(
            built.is_file(),
            "missing {}; build the fixture first (cargo build -p climon2-second-release)",
            built.display()
        );
    }
    (daemon, library)
}

/// Installs the second-release fixture in `package` as release 0.0.97, as a
/// release archive lays one out: a version folder of the installed release's
/// files with the fixture's daemon and client library in place of its own,
/// after checking that the library carries no test-hook marker. `current`
/// still names the release under test.
pub fn install_second_release(package: &Package) {
    let (daemon, library) = second_release_artifacts();
    let bytes = fs::read(&library).unwrap();
    assert!(
        !bytes
            .windows(HOOK_MARKER.len())
            .any(|window| window == HOOK_MARKER),
        "{} carries the test-hook marker",
        library.display()
    );
    let folder = package.folder.join(SECOND);
    fs::create_dir_all(&folder).unwrap();
    for entry in fs::read_dir(package.version()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_owned();
        let source = match name.to_str() {
            Some("climon2-daemon.exe") => daemon.clone(),
            Some("climon2_client.dll") => library.clone(),
            _ => path,
        };
        fs::copy(&source, folder.join(&name)).unwrap();
    }
    assert_eq!(
        fs::read_to_string(package.folder.join("current"))
            .unwrap()
            .trim(),
        VERSION
    );
}

/// Makes `version` the current version of `package`, as an installer does:
/// a new `current` renamed over the old one.
pub fn make_current(package: &Package, version: &str) {
    let staged = package.folder.join("current.new");
    fs::write(&staged, format!("{version}\n")).unwrap();
    fs::rename(staged, package.folder.join("current")).unwrap();
}
