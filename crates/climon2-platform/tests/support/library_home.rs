//! What the Unix loader suites share (`library_unix.rs`, `library_linux.rs`,
//! `library_macos.rs`): a private climon2 executable home holding the
//! [client library stand-in](../../../../GLOSSARY.md#testing), and what the
//! dynamic loader says it has loaded. Each suite uses its own part of it.
#![allow(dead_code)]

use climon2_core::{VersionName, layout::ExecutableHome};
use climon2_fixtures::stand_in;
use climon2_platform::library::{Library, LoadError, Loader};
use std::{
    ffi::{CStr, CString, OsStr, c_void},
    fs,
    mem::MaybeUninit,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
};

pub fn scratch() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("loader-")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap()
}

pub fn version(text: &str) -> VersionName {
    text.parse().unwrap()
}

/// Whether the process still has `library` loaded: `RTLD_NOLOAD` only looks
/// it up and never loads it.
pub fn loaded(library: &Path) -> bool {
    let path = CString::new(library.as_os_str().as_bytes()).unwrap();
    // SAFETY: a NUL-terminated path; a handle found is deliberately kept.
    let handle = unsafe {
        libc::dlopen(
            path.as_ptr(),
            libc::RTLD_NOW | libc::RTLD_LOCAL | libc::RTLD_NOLOAD,
        )
    };
    !handle.is_null()
}

/// The file of the loaded image that contains `address`.
pub fn image(address: *const c_void) -> PathBuf {
    let mut info = MaybeUninit::<libc::Dl_info>::zeroed();
    // SAFETY: dladdr only writes the supplied Dl_info.
    assert_ne!(unsafe { libc::dladdr(address, info.as_mut_ptr()) }, 0);
    // SAFETY: dladdr succeeded, so dli_fname is a NUL-terminated path.
    let name = unsafe { CStr::from_ptr(info.assume_init().dli_fname) };
    PathBuf::from(OsStr::from_bytes(name.to_bytes()))
}

/// Runs `command` to its end and requires it to succeed, showing what it
/// printed when it does not. The suites run one of their own tests this way,
/// as a child whose environment the dynamic loader reads when it starts.
pub fn completes(command: &mut Command) {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{command:?}: {output:?}");
}

/// A private climon2 executable home.
pub struct Home {
    directory: tempfile::TempDir,
}

impl Home {
    pub fn new() -> Self {
        Self {
            directory: scratch(),
        }
    }

    /// The canonical home, as the monitor resolves it: dyld names a loaded
    /// image by the path it opened.
    pub fn home(&self) -> ExecutableHome {
        ExecutableHome::new(&self.directory.path().canonicalize().unwrap()).unwrap()
    }

    pub fn library(&self, version: &str) -> PathBuf {
        self.home().client_library(&self::version(version))
    }

    /// `version`'s library path, with its version folder created.
    pub fn folder(&self, version: &str) -> PathBuf {
        let library = self.library(version);
        fs::create_dir_all(library.parent().unwrap()).unwrap();
        library
    }

    /// Installs the stand-in describing `release` as `version`'s library.
    pub fn stand_in(&self, version: &str, release: &str, options: &[&str]) -> PathBuf {
        let library = self.folder(version);
        stand_in::compile(&library, release, options).unwrap();
        library
    }

    /// Installs a stand-in that needs a library found nowhere.
    pub fn stand_in_needing_a_missing_library(&self, version: &str) -> PathBuf {
        let library = self.folder(version);
        let scratch = scratch();
        stand_in::compile_needing_a_missing_library(&library, version, scratch.path()).unwrap();
        library
    }

    /// Installs a stand-in built for another architecture than this
    /// process's: an x86-64 one whose ELF header names AArch64 on Linux, or
    /// a thin library of the other Mac architecture.
    pub fn stand_in_for_another_architecture(&self, version: &str) -> PathBuf {
        let library = self.folder(version);
        stand_in::compile_for_another_architecture(&library, version).unwrap();
        library
    }

    pub fn load(&self, version: &str) -> Result<&'static Library, LoadError> {
        Loader::new(self.home()).load(&self::version(version))
    }

    /// The loader's refusal of `version`, which names that version's library.
    pub fn refusal(&self, version: &str) -> LoadError {
        let Err(error) = self.load(version) else {
            panic!("{version} loaded");
        };
        assert_eq!(error.library(), self.library(version), "{error}");
        error
    }
}
