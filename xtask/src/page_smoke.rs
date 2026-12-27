//! `cargo xtask page-smoke --archive <zip>`: the Page tests that run on
//! Windows (docs/for-humans/behaviour/web-monitor/acceptance.md, "Windows"),
//! in Chromium, against the programs of the release zip.
//!
//! It fetches the pinned Node, Playwright and Chromium for Windows, unpacks
//! the zip, installs it with its own installer into a folder of its own, and
//! runs `crates/climon2-e2e/browser/windows` there. The full Page tests run
//! on Linux (`page_tests.rs`), against the same page (`page_build.rs`).
use crate::page_tools::{self, System, succeed};
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// Playwright's configuration for these tests.
const CONFIGURATION: &str = "windows.config.ts";

/// Runs the tests against the archive that `args` name.
pub(crate) fn run(root: &Path, args: &[OsString]) -> io::Result<()> {
    let archive = root.join(archive(args)?);
    let system = supported(env::consts::OS, env::consts::ARCH)?;
    test(root, system, &archive)
}

/// Runs the tests on `system` against the release `archive`.
fn test(root: &Path, system: System, archive: &Path) -> io::Result<()> {
    let target = page_tools::target(root, env::var_os("CARGO_TARGET_DIR"));
    let tools = page_tools::provide(system, &target.join("page-tools"))?;
    let scratch = tempfile::Builder::new()
        .prefix("page-smoke-")
        .tempdir_in(&target)?;
    let home = installed(system, archive, scratch.path())?;
    let results = page_tools::results(&target, env::var_os("CLIMON2_TEST_EVIDENCE"));
    fs::create_dir_all(&results)?;
    let mut playwright = page_tools::playwright(root, &tools, system, &results);
    succeed(
        playwright
            .args(["--config", CONFIGURATION])
            .env("CLIMON2_PAGE_PROGRAMS", home),
    )
}

/// This machine's system, which must be Windows.
fn supported(os: &str, arch: &str) -> io::Result<System> {
    if let Some(System::Windows) = System::of(os, arch) {
        return Ok(System::Windows);
    }
    Err(io::Error::other("page-smoke runs on x86-64 Windows only"))
}

/// Installs the release `archive` below `scratch`, an empty folder, and
/// returns the folder that holds its programs.
fn installed(system: System, archive: &Path, scratch: &Path) -> io::Result<PathBuf> {
    succeed(&mut page_tools::unpack(system, archive, scratch))?;
    let home = scratch.join("executable home");
    succeed(&mut installer(&unpacked(scratch)?, &home))?;
    Ok(home)
}

/// `--archive <zip>`.
fn archive(args: &[OsString]) -> io::Result<&Path> {
    match args {
        [flag, archive] if flag == "--archive" && !archive.is_empty() => Ok(Path::new(archive)),
        _ => Err(io::Error::other("usage: page-smoke --archive <zip>")),
    }
}

/// The one folder that a release archive unpacked to in `scratch`.
fn unpacked(scratch: &Path) -> io::Result<PathBuf> {
    let entries: Result<Vec<_>, _> = fs::read_dir(scratch)?.collect();
    match &entries?[..] {
        [folder] => Ok(folder.path()),
        others => Err(io::Error::other(format!(
            "the archive holds {} folders and files, not one",
            others.len()
        ))),
    }
}

/// The installer of the release in `payload`, which installs it into `home`
/// and leaves the user's `PATH` alone.
fn installer(payload: &Path, home: &Path) -> Command {
    let mut installer = Command::new(payload.join("install.exe"));
    installer.args(["--no-modify-path", "--dir"]).arg(home);
    installer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_archive_is_named_and_nothing_else_is_said() {
        let args = |words: &[&str]| -> Vec<_> { words.iter().map(OsString::from).collect() };
        let named = args(&["--archive", "c2.zip"]);
        assert_eq!(archive(&named).unwrap(), Path::new("c2.zip"));
        for words in [
            &[][..],
            &["c2.zip"],
            &["--archive"],
            &["--archive", ""],
            &["--zip", "c2.zip"],
            &["--archive", "c2.zip", "more"],
        ] {
            let error = archive(&args(words)).unwrap_err().to_string();
            assert_eq!(error, "usage: page-smoke --archive <zip>");
        }
    }

    #[test]
    fn no_other_system_runs_it() {
        assert_eq!(supported("windows", "x86_64").unwrap(), System::Windows);
        for (os, arch) in [("linux", "x86_64"), ("windows", "aarch64")] {
            let error = supported(os, arch).unwrap_err().to_string();
            assert_eq!(error, "page-smoke runs on x86-64 Windows only");
        }
    }

    #[test]
    fn an_archive_holds_one_folder() {
        let scratch = tempfile::tempdir().unwrap();
        assert!(unpacked(scratch.path()).is_err());
        let folder = scratch.path().join("climon2");
        fs::create_dir(&folder).unwrap();
        assert_eq!(unpacked(scratch.path()).unwrap(), folder);
        fs::write(scratch.path().join("more"), "").unwrap();
        let error = unpacked(scratch.path()).unwrap_err().to_string();
        assert!(error.contains("holds 2 folders and files"), "{error}");
    }

    /// The archive is unpacked and its own installer is run, for the folder
    /// that is then the programs'. Here a script stands in for the installer.
    #[cfg(unix)]
    #[test]
    fn the_archive_is_installed_by_its_own_installer() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let release = root.path().join("climon2-1-windows");
        fs::create_dir(&release).unwrap();
        let script = release.join("install.exe");
        fs::write(
            &script,
            "#!/bin/sh\nmkdir \"$3\" && echo \"$1 $2\" > \"$3/c2.exe\"\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let archive = root.path().join("c2.zip");
        succeed(
            Command::new("python3")
                .args(["-m", "zipfile", "-c"])
                .args([&archive, &release]),
        )
        .unwrap();
        let scratch = root.path().join("scratch");
        fs::create_dir(&scratch).unwrap();
        let home = installed(System::Linux, &archive, &scratch).unwrap();
        let program = fs::read_to_string(home.join("c2.exe")).unwrap();
        assert_eq!(program, "--no-modify-path --dir\n");
    }

    /// The release's own installer, told to leave the user's `PATH` alone.
    #[test]
    fn the_release_installs_itself() {
        let command = installer(Path::new("/p"), Path::new("/home"));
        assert_eq!(command.get_program(), Path::new("/p").join("install.exe"));
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["--no-modify-path", "--dir", "/home"]);
    }
}
