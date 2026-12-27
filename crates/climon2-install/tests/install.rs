//! The Unix installer's contract (#21/#24/#33); the Windows one is in `tests/windows.rs`.
#![cfg(unix)]
mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use support::{COMPANIONS, LIBRARY, METADATA, Workspace, script};

/// Every file of a version folder: the executables, the client library and the
/// plugins' metadata files.
const VERSION_FILES: usize = COMPANIONS.len() + 1 + METADATA.len();

/// Linux must replace a same-version executable without modifying its open inode.
#[cfg(target_os = "linux")]
#[test]
fn reinstall_keeps_an_open_executable_unchanged() {
    use std::io::Read;
    let workspace = Workspace::new();
    let source = workspace.payload("payload", "1.2.3", 17);
    let payload = climon2_install::Payload::from_directory(&source, "1.2.3").unwrap();
    let destination = workspace.root.join("installed");
    climon2_install::install(&payload, &destination).unwrap();
    let mut previous = fs::File::open(destination.join("1.2.3/climon2-cli")).unwrap();
    script(&source.join("1.2.3/climon2-cli"), "exit 44");
    climon2_install::install(&payload, &destination).unwrap();
    let mut contents = String::new();
    previous.read_to_string(&mut contents).unwrap();
    assert_eq!(contents, "#!/bin/sh\nexit 17\n");
    assert_eq!(
        Command::new(destination.join("1.2.3/climon2-cli"))
            .status()
            .unwrap()
            .code(),
        Some(44)
    );
}

trait IsolatedCommand {
    fn isolated(&mut self) -> &mut Self;
}

impl IsolatedCommand for Command {
    fn isolated(&mut self) -> &mut Self {
        self.env_clear();
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            self.env("LLVM_PROFILE_FILE", profile);
        }
        self
    }
}

/// #21 / #24 / #33 / #74: the public library builds runnable layouts from release
/// payloads, publishing every companion, including the monitor, in the version folder.
#[test]
fn fresh_install_publishes_complete_version_launcher_and_current() {
    let workspace = Workspace::new();
    let source = workspace.payload("payload", "1.2.3", 37);
    let payload = climon2_install::Payload::from_directory(&source, "1.2.3").unwrap();
    let destination = workspace.root.join("installed");
    let report = climon2_install::install(&payload, &destination).unwrap();
    assert_eq!(report.executable_home, destination.canonicalize().unwrap());
    assert_eq!(fs::read(destination.join("current")).unwrap(), b"1.2.3\n");
    for binary in COMPANIONS {
        let output = Command::new(destination.join("1.2.3").join(binary))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(37));
    }
    assert!(
        fs::symlink_metadata(destination.join("c2"))
            .unwrap()
            .is_file()
    );
    assert_eq!(
        Command::new(destination.join("c2"))
            .status()
            .unwrap()
            .code(),
        Some(11)
    );
    assert!(fs::symlink_metadata(destination.join("climon2")).is_err());
    assert_eq!(
        fs::read(destination.join("1.2.3").join(LIBRARY)).unwrap(),
        fs::read(source.join("1.2.3").join(LIBRARY)).unwrap()
    );
    assert_eq!(fs::read_dir(destination).unwrap().count(), 3);
}

/// #21.17-19 / #33: identical versions retain their files; differing versions swap.
#[test]
fn reinstall_clobbers_only_different_same_version_and_retains_other_versions() {
    use std::os::unix::fs::MetadataExt;
    let workspace = Workspace::new();
    let source = workspace.payload("payload", "1.2.3", 17);
    let payload = climon2_install::Payload::from_directory(&source, "1.2.3").unwrap();
    let destination = workspace.root.join("installed");
    climon2_install::install(&payload, &destination).unwrap();
    let original_inode = fs::metadata(destination.join("1.2.3/climon2-cli"))
        .unwrap()
        .ino();
    script(&destination.join("c2"), "exit 99");
    climon2_install::install(&payload, &destination).unwrap();
    assert_eq!(
        fs::metadata(destination.join("1.2.3/climon2-cli"))
            .unwrap()
            .ino(),
        original_inode
    );
    assert_eq!(
        Command::new(destination.join("c2"))
            .status()
            .unwrap()
            .code(),
        Some(11)
    );
    let second = workspace.payload("second", "2.0.0", 22);
    let second_payload = climon2_install::Payload::from_directory(&second, "2.0.0").unwrap();
    climon2_install::install(&second_payload, &destination).unwrap();
    fs::write(destination.join("2.0.0/preserve"), "untouched").unwrap();
    fs::write(destination.join("1.2.3/stale"), "must go").unwrap();
    script(&source.join("1.2.3/climon2-cli"), "exit 44");
    climon2_install::install(&payload, &destination).unwrap();
    assert_eq!(fs::read(destination.join("current")).unwrap(), b"1.2.3\n");
    assert!(!destination.join("1.2.3/stale").exists());
    assert_eq!(
        Command::new(destination.join("1.2.3/climon2-cli"))
            .status()
            .unwrap()
            .code(),
        Some(44)
    );
    assert_eq!(
        fs::read(destination.join("2.0.0/preserve")).unwrap(),
        b"untouched"
    );
    assert_eq!(fs::read_dir(destination).unwrap().count(), 4);
}

/// #21.17-18 / #33: a same-version file differing only in mode is not identical, so it swaps.
#[test]
fn reinstall_swaps_same_version_whose_file_mode_differs() {
    let workspace = Workspace::new();
    let source = workspace.payload("payload", "1.2.3", 17);
    let payload = climon2_install::Payload::from_directory(&source, "1.2.3").unwrap();
    let destination = workspace.root.join("installed");
    climon2_install::install(&payload, &destination).unwrap();
    let daemon = destination.join("1.2.3/climon2-daemon");
    fs::set_permissions(&daemon, fs::Permissions::from_mode(0o700)).unwrap();
    climon2_install::install(&payload, &destination).unwrap();
    assert_eq!(
        fs::metadata(&daemon).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(fs::read(destination.join("current")).unwrap(), b"1.2.3\n");
}

/// #21.17 / #33: a same-version folder missing a companion, or whose companion is not a
/// regular file (even a symlink to identical bytes), is not identical; reinstalling
/// repairs it to real files rather than only repointing `current`.
#[test]
fn reinstall_repairs_same_version_with_missing_or_irregular_companions() {
    let workspace = Workspace::new();
    let source = workspace.payload("payload", "1.2.3", 23);
    let payload = climon2_install::Payload::from_directory(&source, "1.2.3").unwrap();
    let destination = workspace.root.join("installed");
    climon2_install::install(&payload, &destination).unwrap();
    let daemon = destination.join("1.2.3/climon2-daemon");
    fs::remove_file(&daemon).unwrap();
    fs::write(destination.join("1.2.3/unexpected"), "stale").unwrap();
    climon2_install::install(&payload, &destination).unwrap();
    assert_eq!(Command::new(&daemon).status().unwrap().code(), Some(23));
    assert!(!destination.join("1.2.3/unexpected").exists());
    let elsewhere = workspace.root.join("identical-daemon");
    fs::copy(&daemon, &elsewhere).unwrap();
    fs::remove_file(&daemon).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &daemon).unwrap();
    climon2_install::install(&payload, &destination).unwrap();
    assert!(fs::symlink_metadata(&daemon).unwrap().is_file());
    assert_eq!(Command::new(&daemon).status().unwrap().code(), Some(23));
    let library = destination.join("1.2.3").join(LIBRARY);
    fs::remove_file(&library).unwrap();
    climon2_install::install(&payload, &destination).unwrap();
    assert_eq!(fs::read(&library).unwrap(), b"#!/bin/sh\nlibrary 23\n");
    assert_eq!(fs::read(destination.join("current")).unwrap(), b"1.2.3\n");
}

/// #21.15-16 / #24.5 / #33: installer finds its sibling payload and never edits rc files.
#[test]
fn installer_defaults_to_home_and_prints_safe_path_hint_only_when_needed() {
    let workspace = Workspace::new();
    let source = workspace.payload("payload", env!("CARGO_PKG_VERSION"), 31);
    let home = workspace.root.join("home's 雪");
    fs::create_dir(&home).unwrap();
    fs::write(home.join(".profile"), "keep me").unwrap();
    let output = Command::new(source.join("install"))
        .isolated()
        .env("HOME", &home)
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert!(output.stderr.is_empty());
    let destination = home.join(".local/share/climon2");
    assert_eq!(
        fs::read(destination.join("current")).unwrap(),
        format!("{}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
    assert_eq!(fs::read(home.join(".profile")).unwrap(), b"keep me");
    let hint = String::from_utf8(output.stdout).unwrap();
    assert!(hint.starts_with("export PATH='"));
    let output = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!("{hint}\ncommand -v c2"))
        .isolated()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        destination.join("c2").to_str().unwrap()
    );
    let output = Command::new(source.join("install"))
        .arg("--dir")
        .arg(&destination)
        .isolated()
        .env("PATH", &destination)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}

/// #17 / #33: all installer errors are one diagnostic line and exit 125.
#[test]
fn installer_failures_are_single_line_and_do_not_create_partial_layouts() {
    let workspace = Workspace::new();
    let source = workspace.payload("payload", env!("CARGO_PKG_VERSION"), 31);
    for args in [
        vec!["--unknown"],
        vec!["--dir"],
        vec!["--dir", ""],
        vec!["--dir", "a", "extra"],
    ] {
        let output = Command::new(source.join("install"))
            .args(args)
            .isolated()
            .output()
            .unwrap();
        assert_installer_failure(output);
    }
    let output = Command::new(source.join("install"))
        .isolated()
        .output()
        .unwrap();
    assert_installer_failure(output);
    let output = Command::new(source.join("install"))
        .isolated()
        .env("HOME", "relative")
        .output()
        .unwrap();
    assert_installer_failure(output);
    fs::remove_file(
        source
            .join(env!("CARGO_PKG_VERSION"))
            .join("climon2-client"),
    )
    .unwrap();
    let destination = workspace.root.join("missing");
    let output = Command::new(source.join("install"))
        .arg("--dir")
        .arg(&destination)
        .isolated()
        .output()
        .unwrap();
    assert_installer_failure(output);
    assert!(!destination.exists());
}

fn assert_installer_failure(output: std::process::Output) {
    assert_eq!(output.status.code(), Some(125));
    assert!(output.stdout.is_empty());
    let diagnostic = String::from_utf8(output.stderr).unwrap();
    assert!(diagnostic.starts_with("climon2: error: "));
    assert_eq!(diagnostic.lines().count(), 1);
}

/// #303: `c2` is the launcher itself. A `c2 -> climon2` symlink from an earlier
/// development install is replaced by the real launcher; the `climon2` it named
/// is not migrated.
#[test]
fn upgrade_replaces_the_old_short_command_symlink_with_the_launcher() {
    let workspace = Workspace::new();
    let destination = workspace.root.join("installed");
    fs::create_dir(&destination).unwrap();
    script(&destination.join("climon2"), "exit 99");
    std::os::unix::fs::symlink("climon2", destination.join("c2")).unwrap();
    let source = workspace.payload("payload", "1.2.3", 37);
    let payload = climon2_install::Payload::from_directory(&source, "1.2.3").unwrap();
    climon2_install::install(&payload, &destination).unwrap();
    assert!(
        fs::symlink_metadata(destination.join("c2"))
            .unwrap()
            .is_file()
    );
    assert_eq!(
        Command::new(destination.join("c2"))
            .status()
            .unwrap()
            .code(),
        Some(11)
    );
    assert_eq!(
        fs::read(destination.join("climon2")).unwrap(),
        b"#!/bin/sh\nexit 99\n"
    );
}

/// #21.7,18 / #33: interruption never publishes partial versions or advances current early.
#[cfg(feature = "test-hooks")]
#[test]
fn interruption_cleans_only_own_staging_and_rerun_recovers() {
    for mode in ["fail", "crash"] {
        for boundary in [
            "copy-climon2-cli",
            "version-staged",
            "version-published",
            "launcher-published",
        ] {
            let workspace = Workspace::new();
            let old = workspace.payload("old", "0.0.1", 17);
            let destination = workspace.root.join("installed");
            climon2_install::install(
                &climon2_install::Payload::from_directory(&old, "0.0.1").unwrap(),
                &destination,
            )
            .unwrap();
            let source = workspace.payload("new", env!("CARGO_PKG_VERSION"), 44);
            script(&source.join("c2"), "exit 22");
            fs::create_dir(destination.join(".unrelated-stage")).unwrap();
            fs::write(destination.join(".unrelated-stage/keep"), "safe").unwrap();
            let output = Command::new(source.join("install"))
                .arg("--dir")
                .arg(&destination)
                .isolated()
                .env("CLIMON2_TEST_INSTALL_FAULT", format!("{mode}:{boundary}"))
                .output()
                .unwrap();
            if mode == "fail" {
                assert_installer_failure(output);
                assert!(!destination.join(".climon2-install-stage").exists());
            } else {
                assert_eq!(output.status.code(), Some(86));
                assert!(destination.join(".climon2-install-stage").exists());
            }
            assert_eq!(fs::read(destination.join("current")).unwrap(), b"0.0.1\n");
            let version = destination.join(env!("CARGO_PKG_VERSION"));
            if ["copy-climon2-cli", "version-staged"].contains(&boundary) {
                assert!(!version.exists());
            } else {
                assert_eq!(fs::read_dir(&version).unwrap().count(), VERSION_FILES);
                assert_eq!(
                    Command::new(version.join("climon2-cli"))
                        .status()
                        .unwrap()
                        .code(),
                    Some(44)
                );
            }
            let expected_launcher = if boundary == "launcher-published" {
                22
            } else {
                11
            };
            assert_eq!(
                Command::new(destination.join("c2"))
                    .status()
                    .unwrap()
                    .code(),
                Some(expected_launcher)
            );
            let output = Command::new(source.join("install"))
                .arg("--dir")
                .arg(&destination)
                .isolated()
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert_eq!(
                fs::read(destination.join("current")).unwrap(),
                format!("{}\n", env!("CARGO_PKG_VERSION")).as_bytes()
            );
            assert_eq!(
                fs::read(destination.join(".unrelated-stage/keep")).unwrap(),
                b"safe"
            );
            assert!(!destination.join(".climon2-install-stage").exists());
            assert_eq!(
                Command::new(destination.join("0.0.1/climon2-cli"))
                    .status()
                    .unwrap()
                    .code(),
                Some(17)
            );
        }
    }
}

/// Moves each plugin's metadata file aside in `packages`, and leaves a link
/// to it in its place.
fn links_metadata(packages: &Path) {
    for (plugin, metadata) in std::iter::zip(["climon2-transport-tailscale"], METADATA) {
        let (file, moved) = (
            packages.join(plugin).join(metadata),
            packages.join(metadata),
        );
        fs::rename(&file, &moved).unwrap();
        std::os::unix::fs::symlink(moved, file).unwrap();
    }
}

/// ADR 0004 / #33: packaged consumers reuse sibling binaries, including instrumentation.
#[test]
fn sibling_payload_runs_real_installed_launcher_with_literal_arguments() {
    let workspace = Workspace::new();
    let source = workspace.payload("payload", "3.2.1", 0);
    for binary in COMPANIONS {
        fs::copy(source.join("3.2.1").join(binary), source.join(binary)).unwrap();
    }
    fs::create_dir(source.join("deps")).unwrap();
    fs::copy(
        source.join("3.2.1").join(LIBRARY),
        source.join("deps").join(LIBRARY),
    )
    .unwrap();
    // Cargo builds no metadata file: it is read from the plugin's package.
    let packages = workspace.root.join("packages");
    for (plugin, metadata) in std::iter::zip(["climon2-transport-tailscale"], METADATA) {
        fs::create_dir_all(packages.join(plugin)).unwrap();
        fs::write(packages.join(plugin).join(metadata), "web = true\n").unwrap();
    }
    let launcher = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("c2");
    assert!(
        launcher.is_file(),
        "build sibling launcher with cargo test -p climon2-launcher -p climon2-install"
    );
    fs::copy(launcher, source.join("c2")).unwrap();
    script(
        &source.join("climon2-cli"),
        "printf '%s\\000' \"$@\"; printf '%s' \"$CHECK\"; exit 42",
    );
    let destination = workspace.root.join("exe home 雪");
    for (nth, version) in ["3.2.1", "4.0.0", "4.0.0"].into_iter().enumerate() {
        if nth == 1 {
            // A mutation worker's workspace links to what it leaves unchanged.
            links_metadata(&packages);
        }
        let payload = climon2_install::Payload::from_siblings(&source, &packages, version).unwrap();
        assert_eq!(payload.version().to_string(), version);
        climon2_install::install(&payload, &destination).unwrap();
        assert_eq!(
            fs::read(destination.join(version).join(LIBRARY)).unwrap(),
            b"#!/bin/sh\nlibrary 0\n"
        );
        for metadata in METADATA {
            let installed = destination.join(version).join(metadata);
            assert!(fs::symlink_metadata(&installed).unwrap().is_file());
            assert_eq!(fs::read(installed).unwrap(), b"web = true\n");
        }
        let output = Command::new(destination.join("c2"))
            .args(["exec", "space 雪", "", "--option"])
            .isolated()
            .env("HOME", &workspace.root)
            .env("CHECK", "unchanged")
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(if version == "3.2.1" { 42 } else { 43 })
        );
        assert_eq!(
            output.stdout,
            "exec\0space 雪\0\0--option\0unchanged".as_bytes()
        );
        assert!(output.stderr.is_empty());
        if version == "3.2.1" {
            fs::remove_file(destination.join("c2")).unwrap();
            script(
                &source.join("climon2-cli"),
                "printf '%s\\000' \"$@\"; printf '%s' \"$CHECK\"; exit 43",
            );
        }
    }
}

/// #33: real publication errors preserve current and remove only this transaction.
#[test]
fn publication_failures_do_not_advance_current_and_keep_unrelated_files() {
    for blocked in ["c2", "current"] {
        let workspace = Workspace::new();
        let source = workspace.payload("payload", "1.2.3", 31);
        let payload = climon2_install::Payload::from_directory(&source, "1.2.3").unwrap();
        let destination = workspace.root.join("installed");
        fs::create_dir_all(destination.join(blocked)).unwrap();
        fs::write(destination.join(blocked).join("keep"), "untouched").unwrap();
        if blocked == "c2" {
            fs::write(destination.join("current"), "0.0.1\n").unwrap();
        }
        assert!(climon2_install::install(&payload, &destination).is_err());
        assert_eq!(
            fs::read(destination.join(blocked).join("keep")).unwrap(),
            b"untouched"
        );
        assert!(!destination.join(".climon2-install-stage").exists());
        assert_eq!(
            fs::read_dir(destination.join("1.2.3")).unwrap().count(),
            VERSION_FILES
        );
        if blocked == "c2" {
            assert_eq!(fs::read(destination.join("current")).unwrap(), b"0.0.1\n");
        }
        fs::remove_dir_all(destination.join(blocked)).unwrap();
        climon2_install::install(&payload, &destination).unwrap();
        assert_eq!(fs::read(destination.join("current")).unwrap(), b"1.2.3\n");
    }
}

/// #21.17-18 / #33: crash after a same-version swap leaves a complete runnable version.
#[cfg(feature = "test-hooks")]
#[test]
fn same_version_swap_crash_is_recoverable_without_touching_other_versions() {
    let workspace = Workspace::new();
    let source = workspace.payload("payload", env!("CARGO_PKG_VERSION"), 17);
    let payload =
        climon2_install::Payload::from_directory(&source, env!("CARGO_PKG_VERSION")).unwrap();
    let destination = workspace.root.join("installed");
    climon2_install::install(&payload, &destination).unwrap();
    let old = workspace.payload("other", "0.0.1", 19);
    climon2_install::install(
        &climon2_install::Payload::from_directory(&old, "0.0.1").unwrap(),
        &destination,
    )
    .unwrap();
    script(
        &source.join(env!("CARGO_PKG_VERSION")).join("climon2-cli"),
        "exit 44",
    );
    let output = Command::new(source.join("install"))
        .arg("--dir")
        .arg(&destination)
        .isolated()
        .env("CLIMON2_TEST_INSTALL_FAULT", "crash:version-published")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(86));
    assert_eq!(fs::read(destination.join("current")).unwrap(), b"0.0.1\n");
    assert_eq!(
        Command::new(
            destination
                .join(env!("CARGO_PKG_VERSION"))
                .join("climon2-cli")
        )
        .status()
        .unwrap()
        .code(),
        Some(44)
    );
    let output = Command::new(source.join("install"))
        .arg("--dir")
        .arg(&destination)
        .isolated()
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(!destination.join(".climon2-install-stage").exists());
    assert_eq!(
        Command::new(destination.join("0.0.1/climon2-cli"))
            .status()
            .unwrap()
            .code(),
        Some(19)
    );
}

/// FP-01, PLG-03: climon2 starts a plugin only from files and a folder that
/// its user alone may write, so the installer makes them so whatever the
/// umask is and however the payload was unpacked. The metadata file is not
/// an executable, and must be a regular file.
#[test]
fn plugins_are_installed_as_climon2_wants_them_under_any_umask() {
    let workspace = Workspace::new();
    let source = workspace.payload("payload", env!("CARGO_PKG_VERSION"), 0);
    let version = source.join(env!("CARGO_PKG_VERSION"));
    let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    for file in COMPANIONS.iter().chain(&METADATA) {
        let path = version.join(file);
        fs::set_permissions(&path, fs::Permissions::from_mode(mode(&path) | 0o022)).unwrap();
    }
    let destination = workspace.root.join("installed");
    let installed = Command::new("sh")
        .args(["-c", "umask 000; exec \"$0\" --dir \"$1\""])
        .arg(source.join("install"))
        .arg(&destination)
        .isolated()
        .output()
        .unwrap();
    assert!(installed.status.success(), "{installed:?}");
    let folder = destination.join(env!("CARGO_PKG_VERSION"));
    assert_eq!(mode(&folder), 0o755);
    for binary in COMPANIONS {
        assert_eq!(mode(&folder.join(binary)), 0o755, "{binary}");
    }
    for metadata in METADATA {
        assert_eq!(mode(&folder.join(metadata)), 0o644, "{metadata}");
        let packaged = version.join(metadata);
        fs::remove_file(&packaged).unwrap();
        fs::create_dir(&packaged).unwrap();
        let refused = climon2_install::Payload::from_directory(&source, env!("CARGO_PKG_VERSION"));
        assert!(refused.is_err());
    }
}

/// #24 / #33: malformed or symlinked payload files are rejected before writes.
#[test]
fn invalid_payloads_and_version_targets_never_escape_their_layout() {
    use std::os::unix::fs::symlink;
    let workspace = Workspace::new();
    let source = workspace.payload("payload", "1.2.3", 31);
    for version in ["", "../escape", "/absolute", "1.2.3\n", "v1.2.3"] {
        assert!(climon2_install::Payload::from_directory(&source, version).is_err());
    }
    let library = source.join("1.2.3").join(LIBRARY);
    fs::rename(&library, workspace.root.join(LIBRARY)).unwrap();
    assert!(climon2_install::Payload::from_directory(&source, "1.2.3").is_err());
    fs::rename(workspace.root.join(LIBRARY), &library).unwrap();
    let cli = source.join("1.2.3/climon2-cli");
    fs::remove_file(&cli).unwrap();
    symlink(source.join("1.2.3/climon2-client"), &cli).unwrap();
    assert!(climon2_install::Payload::from_directory(&source, "1.2.3").is_err());
    fs::remove_file(&cli).unwrap();
    script(&cli, "exit 31");
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(climon2_install::Payload::from_directory(&source, "1.2.3").is_err());
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
    let metadata = source.join("1.2.3").join(METADATA[0]);
    let moved = workspace.root.join(METADATA[0]);
    fs::rename(&metadata, &moved).unwrap();
    symlink(&moved, &metadata).unwrap();
    assert!(climon2_install::Payload::from_directory(&source, "1.2.3").is_err());
    fs::remove_file(&metadata).unwrap();
    fs::rename(&moved, &metadata).unwrap();
    let payload = climon2_install::Payload::from_directory(&source, "1.2.3").unwrap();
    let destination = workspace.root.join("installed");
    fs::create_dir(&destination).unwrap();
    let outside = workspace.root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), "untouched").unwrap();
    symlink(&outside, destination.join("1.2.3")).unwrap();
    assert!(climon2_install::install(&payload, &destination).is_err());
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"untouched");
    assert!(!destination.join("current").exists());
    assert!(!destination.join(".climon2-install-stage").exists());
}

/// #17 / #33: a failed PATH-hint write is an installer error, not a panic.
#[test]
fn installer_output_failure_uses_own_error_contract() {
    let workspace = Workspace::new();
    let source = workspace.payload("payload", env!("CARGO_PKG_VERSION"), 31);
    let destination = workspace.root.join("installed");
    // Closing the only reader before the installer starts fails its write under any scheduling.
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = Command::new(source.join("install"))
        .arg("--dir")
        .arg(destination)
        .isolated()
        .stdout(writer)
        .output()
        .unwrap();
    assert_installer_failure(output);
}
