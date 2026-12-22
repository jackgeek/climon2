//! The shared client-library loader on Windows against the
//! [client library stand-in](../../../GLOSSARY.md#testing), which
//! `climon2_fixtures::stand_in` compiles with MSVC into a private executable
//! home, exact or with one defect (#1627). No shipped program is built or
//! started. The stand-in's calls abort, so a test process that survives
//! proves nothing called them. The loader opens the library by exact path,
//! finds what it imports only beside it and in System32, never frees it, and
//! classifies every refusal from the loader's own results (library
//! embedding, "Windows").
#![cfg(windows)]
use climon2_core::{VersionName, layout::ExecutableHome};
use climon2_fixtures::stand_in;
use climon2_platform::library::{Failure, LoadError, Loader};
use climon2_test_term::give_up;
use std::{
    ffi::{OsStr, OsString},
    fs,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Child, Command},
};
use windows_sys::Win32::{
    Foundation::HMODULE,
    System::{Diagnostics::Debug::SetErrorMode, LibraryLoader::GetModuleHandleW},
};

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

    /// `release`'s library path, with its version folder created.
    fn library(&self, release: &str) -> PathBuf {
        let library = self.home().client_library(&version(release));
        fs::create_dir_all(library.parent().unwrap()).unwrap();
        library
    }

    /// Installs the stand-in describing `release`, built with `options`, as
    /// `release`'s library.
    fn stand_in(&self, release: &str, options: &[&str]) -> PathBuf {
        let library = self.library(release);
        stand_in::compile(&library, release, options).unwrap();
        library
    }

    /// Installs a stand-in describing `release` that needs a library of its
    /// own, and builds that library in `scratch`: the stand-in's path, then
    /// the needed library's.
    fn stand_in_needing_a_library(&self, release: &str, scratch: &Path) -> (PathBuf, PathBuf) {
        let library = self.library(release);
        let needed = stand_in::compile_needing_a_library(&library, release, scratch).unwrap();
        (library, needed)
    }

    /// Installs `bytes` as `release`'s library.
    fn install(&self, release: &str, bytes: &[u8]) -> PathBuf {
        let library = self.library(release);
        fs::write(&library, bytes).unwrap();
        library
    }

    /// The loader's refusal of `release`, which names that release's library.
    fn refusal(&self, release: &str) -> LoadError {
        let Err(error) = Loader::new(self.home()).load(&version(release)) else {
            panic!("{release} loaded");
        };
        assert_eq!(error.library(), self.library(release), "{error}");
        error
    }
}

/// A scratch folder of this test's own.
fn scratch() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("loader-")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap()
}

/// The module loaded from exactly `path`, if any: a full path names only
/// the module loaded from that file.
fn module(path: &Path) -> Option<HMODULE> {
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a NUL-terminated path; the call only looks the module up.
    let module = unsafe { GetModuleHandleW(name.as_ptr()) };
    (!module.is_null()).then_some(module)
}

/// A little-endian integer of `N` bytes at `offset`.
fn le<const N: usize>(bytes: &[u8], offset: usize) -> u64 {
    let mut value = [0u8; 8];
    value[..N].copy_from_slice(&bytes[offset..offset + N]);
    u64::from_le_bytes(value)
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

/// The stand-in loads from the exact path requested and is never freed: the
/// module of that file is still loaded after the load.
#[test]
fn the_stand_in_loads_by_its_exact_path_and_stays_loaded() {
    let home = Home::new();
    let library = home.stand_in("0.1.0", &[]);
    Loader::new(home.home()).load(&version("0.1.0")).unwrap();
    assert!(module(&library).is_some());
}

/// Two releases' libraries share a file name: Windows must load each from
/// its own file rather than reuse the first by name.
#[test]
fn two_stand_ins_of_one_name_load_as_two_modules() {
    let (first, second) = (Home::new(), Home::new());
    let paths = [&first, &second].map(|home| home.stand_in("0.1.0", &[]));
    for home in [&first, &second] {
        Loader::new(home.home()).load(&version("0.1.0")).unwrap();
    }
    let [one, two] = paths.map(|path| module(&path).unwrap());
    assert_ne!(one, two);
}

/// A version folder without its library is refused as a missing library,
/// naming the file requested.
#[test]
fn a_missing_library_is_refused_as_missing() {
    let home = Home::new();
    let library = home.library("0.1.0");
    let error = home.refusal("0.1.0");
    assert_eq!(error.failure(), Failure::MissingLibrary, "{error}");
    assert!(
        error.to_string().contains(&library.display().to_string()),
        "{error}"
    );
}

/// A stand-in without the bootstrap is refused naming the export it lacks,
/// and stays loaded: nothing is ever freed.
#[test]
fn a_stand_in_without_the_bootstrap_names_the_export_and_stays_loaded() {
    let home = Home::new();
    let library = home.stand_in("0.1.0", &["-DNO_BOOTSTRAP"]);
    let error = home.refusal("0.1.0");
    assert_eq!(error.failure(), Failure::MissingSymbol, "{error}");
    assert!(
        error.to_string().contains("climon2_client_get_interface"),
        "{error}"
    );
    assert!(module(&library).is_some());
}

/// A 32-bit DLL, a file that is no image at all, an empty file and a
/// truncated x86-64 DLL are each another architecture's or none, and none
/// of them is left loaded. The truncated one still names x86-64 in its PE
/// header, so it is Windows's own refusal of its format that decides.
#[test]
fn a_file_that_is_no_x86_64_dll_is_refused_as_another_architecture() {
    let system = Path::new(&std::env::var_os("SystemRoot").unwrap()).join("SysWOW64");
    let x86 = fs::read(system.join("version.dll")).unwrap();
    assert_eq!(le::<2>(&x86, le::<4>(&x86, 0x3C) as usize + 4), 0x14C);
    let built = Home::new();
    let whole = fs::read(built.stand_in("0.1.0", &[])).unwrap();
    assert_eq!(le::<2>(&whole, le::<4>(&whole, 0x3C) as usize + 4), 0x8664);
    let truncated = whole[..4096].to_vec();
    for (what, bytes) in [
        ("an x86 DLL", x86),
        ("text", b"not a library".to_vec()),
        ("an empty file", Vec::new()),
        ("a truncated x86-64 DLL", truncated),
    ] {
        let home = Home::new();
        let library = home.install("0.1.0", &bytes);
        let error = home.refusal("0.1.0");
        assert_eq!(
            error.failure(),
            Failure::IncompatibleArchitecture,
            "{what}: {error}"
        );
        assert!(
            error.to_string().contains("it is not an x86-64 DLL"),
            "{what}: {error}"
        );
        assert!(module(&library).is_none(), "{what}");
    }
}

/// Set in the copy of this test binary that
/// `a_file_that_is_no_image_is_refused_without_a_hard_error_dialog` starts.
const HARD_ERRORS_SHOWN: &str = "CLIMON2_TEST_HARD_ERRORS_SHOWN";

/// A process may run where Windows shows a hard error as a modal dialog,
/// as one started from an interactive console does. A file that is no image
/// is still refused with an error there, never by a dialog that holds the
/// load until someone clicks OK. The load runs in a copy of this test binary
/// that lets hard errors show; this one waits for it to end.
#[test]
fn a_file_that_is_no_image_is_refused_without_a_hard_error_dialog() {
    if std::env::var_os(HARD_ERRORS_SHOWN).is_some() {
        // SAFETY: only this process's error mode changes.
        unsafe { SetErrorMode(0) };
        let home = Home::new();
        home.install("0.1.0", b"not a library");
        assert_eq!(
            home.refusal("0.1.0").failure(),
            Failure::IncompatibleArchitecture
        );
        return;
    }
    let mut copy = Killed(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "a_file_that_is_no_image_is_refused_without_a_hard_error_dialog",
            ])
            .env(HARD_ERRORS_SHOWN, "1")
            .spawn()
            .unwrap(),
    );
    let status = give_up::wait_for("the copy's refusal, not a hard-error dialog", || {
        copy.0.try_wait().unwrap()
    });
    assert!(status.success(), "the copy's refusal");
}

/// A child process, killed if its test ends before it does, so a copy held
/// by a hard-error dialog does not outlive a test given up as hung.
struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

/// The working directory and `PATH` a load would search if it searched them,
/// restored on drop so no directory stays in use. No other test of this
/// file depends on either: each names every file it loads or builds by full
/// path, and a build started meanwhile finds its compiler without `PATH`.
struct Searched {
    directory: PathBuf,
    path: OsString,
}

impl Searched {
    fn from(directory: &Path, path: &OsStr) -> Self {
        let searched = Self {
            directory: std::env::current_dir().unwrap(),
            path: std::env::var_os("PATH").unwrap(),
        };
        // SAFETY: no other thread of this file's tests reads or writes the
        // environment in Rust meanwhile; a child started meanwhile gets
        // either value whole.
        unsafe { std::env::set_var("PATH", path) };
        std::env::set_current_dir(directory).unwrap();
        searched
    }
}

impl Drop for Searched {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.directory);
        // SAFETY: as above.
        unsafe { std::env::set_var("PATH", &self.path) };
    }
}

/// A library the stand-in needs is found beside the stand-in or in
/// System32, never in the working directory or on `PATH`. With the needed
/// library only in the working directory, which is also first on `PATH`,
/// the stand-in is refused as missing a dependency and is not left loaded;
/// with it beside the stand-in, the stand-in loads. System32 is where every
/// stand-in finds the system libraries it imports.
#[test]
fn a_dependency_resolves_only_beside_the_library_or_in_system32() {
    let elsewhere = scratch();
    let missing = Home::new();
    let (library, needed) = missing.stand_in_needing_a_library("0.1.0", elsewhere.path());
    assert!(needed.is_file(), "{}", needed.display());
    let path = std::env::join_paths(
        std::iter::once(elsewhere.path().to_owned())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    {
        let _restored = Searched::from(elsewhere.path(), &path);
        let error = missing.refusal("0.1.0");
        assert_eq!(error.failure(), Failure::MissingDependency, "{error}");
        assert!(module(&library).is_none());
    }

    let beside = Home::new();
    let scratch = scratch();
    let (library, needed) = beside.stand_in_needing_a_library("0.1.0", scratch.path());
    fs::copy(&needed, library.with_file_name(needed.file_name().unwrap())).unwrap();
    Loader::new(beside.home()).load(&version("0.1.0")).unwrap();
    assert!(module(&library).is_some());
}
