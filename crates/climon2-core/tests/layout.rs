//! #17/#18/#28 and ADRs 0001/0002: pure native-path install/home contracts.
use climon2_core::layout::*;
use std::{
    env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX},
    ffi::OsStr,
    path::Path,
};

#[test]
fn issue17_home_defaults_only_when_unset_and_never_accepts_empty_or_relative() {
    let user = std::env::current_dir().unwrap().join("user");
    let default = HomeLayout::resolve(None, &user).unwrap();
    assert_eq!(default.root(), user.join(".climon2"));
    let explicit = user.join("custom home");
    let home = HomeLayout::resolve(Some(explicit.as_os_str()), Path::new("ignored")).unwrap();
    assert_eq!(home.root(), explicit);
    assert_eq!(home.general_logs(), explicit.join("logs/general"));
    for bad in ["", ".", "relative", "~/.climon2"] {
        assert!(HomeLayout::resolve(Some(OsStr::new(bad)), &user).is_err());
    }
    assert!(HomeLayout::resolve(None, Path::new("relative")).is_err());
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    assert_eq!(
        home.metadata(&id),
        explicit.join("sessions/550e8400-e29b-41d4-a716-446655440000.pty")
    );
    assert_eq!(
        home.session_logs(&id),
        explicit.join("logs/550e8400-e29b-41d4-a716-446655440000")
    );
}

#[test]
fn adr0001_version_matched_client_has_exact_frozen_invocation() {
    let root = std::env::current_dir().unwrap().join("install");
    let layout = ExecutableLayout::from_cli_path(&root.join("2.0.0/climon2-cli")).unwrap();
    assert_eq!(layout.root(), root);
    assert_eq!(layout.version().as_str(), "2.0.0");
    let metadata = root.join("home/sessions/550e8400-e29b-41d4-a716-446655440000.pty");
    let invocation = layout
        .client_invocation(&"1.0.0".parse().unwrap(), &metadata)
        .unwrap();
    assert_eq!(invocation.program, root.join("1.0.0/climon2-client"));
    assert_eq!(
        invocation.args,
        [
            OsStr::new("attach"),
            OsStr::new("--metadata"),
            metadata.as_os_str()
        ]
    );
    assert!(
        layout
            .client_invocation(&"1.0.0".parse().unwrap(), Path::new("relative.pty"))
            .is_err()
    );
    for bad in [
        "../climon2-cli",
        "not-semver/climon2-cli",
        "1.0.0/other",
        "1.0.0/../climon2-cli",
    ] {
        assert!(
            ExecutableLayout::from_cli_path(&root.join(bad)).is_err(),
            "{bad}"
        );
    }
    let filesystem_root = root.ancestors().last().unwrap();
    assert!(
        ExecutableLayout::from_cli_path(&filesystem_root.join("climon2-cli")).is_err(),
        "#18: a CLI directly under the filesystem root has no version folder"
    );
    for content in ["1.2.3", "1.2.3\n", "1.2.3\r\n"] {
        assert_eq!(parse_current(content).unwrap().as_str(), "1.2.3");
    }
    for bad in ["", "1.2.3\n\n", "1.2.3\n2.0.0", " ../1.2.3", "/1.2.3"] {
        assert!(parse_current(bad).is_err(), "{bad}");
    }
    let windows = ExecutableLayout::from_cli_path(&root.join("1.2.3/climon2-cli.exe")).unwrap();
    assert_eq!(
        windows.binary(windows.version(), VersionBinary::Cli),
        root.join("1.2.3/climon2-cli.exe")
    );
    assert_eq!(
        windows.binary(windows.version(), VersionBinary::Daemon),
        root.join("1.2.3/climon2-daemon.exe")
    );
}

/// #105 and #849 (saved-files.md): the monitor keeps its preferences file at
/// the root of the climon2 home, beside `config.toml`, never inside the
/// configuration.
#[test]
fn issue105_the_monitor_preference_file_is_in_the_climon2_home() {
    let home = std::env::current_dir().unwrap().join("custom home");
    let layout = HomeLayout::resolve(Some(home.as_os_str()), Path::new("ignored")).unwrap();
    assert_eq!(
        layout.monitor_preferences(),
        home.join("monitor-preferences.toml")
    );
}

/// #74: the monitor finds its executable home and version folder from its own
/// canonical path exactly as the CLI does, and the CLI names its own version's
/// monitor with the same layout code.
#[test]
fn issue74_monitor_resolves_the_same_layout_as_the_cli() {
    let root = std::env::current_dir().unwrap().join("install");
    let monitor = root.join("2.0.0/climon2-monitor");
    let layout = ExecutableLayout::from_binary_path(&monitor, VersionBinary::Monitor).unwrap();
    assert_eq!(layout.root(), root);
    assert_eq!(layout.version().as_str(), "2.0.0");
    let cli = ExecutableLayout::from_cli_path(&root.join("2.0.0/climon2-cli")).unwrap();
    assert_eq!(cli.binary(cli.version(), VersionBinary::Monitor), monitor);
    for bad in [
        "2.0.0/climon2-cli",
        "2.0.0/climon2-monitor.app",
        "debug/climon2-monitor",
        "2.0.0/../climon2-monitor",
    ] {
        assert!(
            ExecutableLayout::from_binary_path(&root.join(bad), VersionBinary::Monitor).is_err(),
            "{bad}"
        );
    }
    let windows = ExecutableLayout::from_binary_path(
        &root.join("1.2.3/climon2-monitor.exe"),
        VersionBinary::Monitor,
    )
    .unwrap();
    assert_eq!(
        windows.binary(windows.version(), VersionBinary::Cli),
        root.join("1.2.3/climon2-cli.exe")
    );
}

#[test]
fn issue18_runtime_hash_is_sha256_of_exact_canonical_home_and_socket_is_bounded() {
    assert_eq!(home_hash8(b"/home/example/.climon2"), "64c3a98c");
    let root = std::env::current_dir().unwrap();
    let runtime = RuntimeLayout::new(&root, Some(501), &root.join("home")).unwrap();
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    let socket = runtime.socket_path(&id, 10_000).unwrap();
    assert_eq!(
        socket.file_name().unwrap(),
        "550e8400-e29b-41d4-a716-446655440000.sock"
    );
    assert!(
        runtime
            .directory()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("climon2-501-")
    );
    let length = socket.as_os_str().as_encoded_bytes().len();
    assert_eq!(runtime.socket_path(&id, length).unwrap(), socket);
    assert!(runtime.socket_path(&id, length - 1).is_err());
    assert!(RuntimeLayout::new(Path::new("relative"), Some(501), &root).is_err());
}

/// #316: Windows has no numeric uid, so its runtime directory is named by the
/// home hash alone, under its own root (`%LOCALAPPDATA%\c2`).
#[test]
fn issue316_runtime_directory_without_a_uid_is_the_home_hash_alone() {
    let root = std::env::current_dir().unwrap();
    let home = root.join("home");
    let hash = home_hash8(home.as_os_str().as_encoded_bytes());
    let windows = RuntimeLayout::new(&root, None, &home).unwrap();
    assert_eq!(windows.directory(), root.join(&hash));
    let unix = RuntimeLayout::new(&root, Some(7), &home).unwrap();
    assert_eq!(unix.directory(), root.join(format!("climon2-7-{hash}")));
}

/// #84 LIB-01 (absolute exact-release lookup): an executable home is absolute
/// and canonical by construction, as a loader needs, and names each version's
/// client library inside that version's folder; the CLI's layout hands out
/// its own home.
#[test]
fn issue84_executable_home_is_absolute_and_names_each_versions_client_library() {
    let root = std::env::current_dir().unwrap().join("install");
    let library = format!("{DLL_PREFIX}climon2_client{DLL_SUFFIX}");
    let home = ExecutableHome::new(&root).unwrap();
    assert_eq!(home.path(), root);
    let version = "1.2.3".parse().unwrap();
    assert_eq!(
        home.client_library(&version),
        root.join("1.2.3").join(library)
    );
    let layout = ExecutableLayout::from_cli_path(&root.join("2.0.0/climon2-cli")).unwrap();
    assert_eq!(layout.home(), home);
    for bad in ["", "relative", "./install"] {
        assert!(ExecutableHome::new(Path::new(bad)).is_err(), "{bad}");
    }
    assert!(ExecutableHome::new(&root.join("..")).is_err());
}

/// ADR 0002, #509: an executable home's launcher and its `current` file sit
/// at its top, where the launcher reads `current` and the relay's upgrade
/// restart finds both.
#[test]
fn issue509_an_executable_home_names_its_launcher_and_current() {
    let root = std::env::current_dir().unwrap().join("install");
    let home = ExecutableHome::new(&root).unwrap();
    assert_eq!(home.current(), root.join("current"));
    let launcher = format!("c2{EXE_SUFFIX}");
    assert_eq!(home.launcher(), root.join(launcher));
}

/// #155: a climon2 home an invocation already resolved and canonicalized is its
/// own layout, whatever the user's home; a relative or empty root is refused.
#[test]
fn issue155_a_resolved_climon2_home_is_its_own_layout() {
    let home = std::env::current_dir().unwrap().join("canonical home");
    let layout = HomeLayout::at(&home).unwrap();
    assert_eq!(layout.root(), home);
    assert_eq!(layout.config(), home.join("config.toml"));
    for bad in ["", "relative", "./home"] {
        assert_eq!(
            HomeLayout::at(Path::new(bad)).unwrap_err().to_string(),
            "path must be nonempty and absolute",
            "{bad:?}"
        );
    }
}

/// #2388: the two folders plugins are looked up in: the version folder of
/// the running binary, and `plugins` in the climon2 home.
#[test]
fn issue2388_the_layouts_name_the_two_folders_plugins_are_in() {
    let root = std::env::current_dir().unwrap().join("install");
    let layout = ExecutableLayout::from_cli_path(&root.join("2.0.0/climon2-cli")).unwrap();
    assert_eq!(layout.version_folder(), root.join("2.0.0"));
    let home = HomeLayout::at(&root).unwrap();
    assert_eq!(home.plugins(), root.join("plugins"));
}
