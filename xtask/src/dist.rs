use crate::{licences, quality, release};
use climon2_core::{VersionName, layout::ExecutableHome};
use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

struct Platform {
    suffix: &'static str,
    targets: &'static [&'static str],
    /// The client library's file name in the archive, written out here so the
    /// archive check proves the name the core crate builds (#1603).
    library: &'static str,
}

struct BuiltPayload {
    scratch: tempfile::TempDir,
    directory: PathBuf,
    platform: Platform,
}

const MACOS: Platform = Platform {
    suffix: "macos-universal",
    targets: release::MACOS_TARGETS,
    library: "libclimon2_client.dylib",
};

const LINUX: Platform = Platform {
    suffix: "linux-x86_64-gnu",
    targets: release::LINUX_TARGETS,
    library: "libclimon2_client.so",
};

fn host_platform() -> io::Result<Platform> {
    match (env::consts::OS, env::consts::ARCH) {
        ("macos", "aarch64" | "x86_64") => Ok(MACOS),
        ("linux", "x86_64") if cfg!(target_env = "gnu") => Ok(LINUX),
        _ => Err(io::Error::other(
            "dist requires a macOS or x86_64 GNU/Linux host",
        )),
    }
}

/// Why `listing`, an archive's `tar -t` output, is not `version`'s archive
/// for `platform`, if it is not: one folder named `climon2-<version>-<suffix>`
/// holding the installer, the launcher, the license, the third-party crates'
/// licences, the README and a version folder with the programs, the client
/// library and the plugins' metadata files, and nothing else.
fn check_listing(platform: &Platform, version: &str, listing: &str) -> Result<(), String> {
    let root = format!("climon2-{version}-{}", platform.suffix);
    let first = listing.lines().next().unwrap_or_default();
    let named = first.split('/').next().unwrap_or_default();
    if named != root {
        return Err(format!("the archive's folder is {named}, not {root}"));
    }
    let mut expected: BTreeSet<String> = [
        format!("{root}/"),
        format!("{root}/{version}/"),
        format!("{root}/LICENSE"),
        format!("{root}/{}", licences::FILE),
        format!("{root}/README.md"),
        format!("{root}/{version}/{}", platform.library),
    ]
    .into();
    for (_, binary) in release::PACKAGES {
        expected.insert(match *binary {
            climon2_install::LAUNCHER => format!("{root}/{binary}"),
            "climon2-install" => format!("{root}/install"),
            _ => format!("{root}/{version}/{binary}"),
        });
    }
    let metadata = climon2_install::metadata_files();
    expected.extend(metadata.map(|name| format!("{root}/{version}/{name}")));
    let listed: BTreeSet<String> = listing.lines().map(str::to_owned).collect();
    if listed != expected {
        return Err(format!(
            "the archive holds {:?} it should not and lacks {:?}",
            listed.difference(&expected).collect::<Vec<_>>(),
            expected.difference(&listed).collect::<Vec<_>>()
        ));
    }
    Ok(())
}

fn build_payload(root: &Path) -> io::Result<BuiltPayload> {
    let version = env!("CARGO_PKG_VERSION");
    release::validate_versions(root, version, release::PACKAGES)?;
    let platform = host_platform()?;
    let licences = licences::text(root, release::PACKAGES, platform.targets)?;
    fs::create_dir_all(root.join("target"))?;
    let scratch = tempfile::Builder::new()
        .prefix("dist-")
        .tempdir_in(root.join("target"))?;
    let build = release::production_directory(root)?;
    for target in platform.targets {
        let mut messages = String::new();
        for (package, _) in release::PACKAGES {
            messages += &release::build(root, &build, package, Some(target))?;
        }
        licences::verify(root, &licences, &messages, &build, target)?;
    }
    let name = format!("climon2-{version}-{}", platform.suffix);
    let payload = scratch.path().join(&name);
    fs::create_dir_all(payload.join(version))?;
    for (_, binary) in release::PACKAGES {
        let destination = match *binary {
            climon2_install::LAUNCHER => payload.join(climon2_install::LAUNCHER),
            "climon2-install" => payload.join("install"),
            _ => payload.join(version).join(binary),
        };
        package_binary(&platform, &build, binary, &destination)?;
    }
    package_library(&platform, &build, &payload, version)?;
    for name in climon2_install::metadata_files() {
        let source = climon2_install::metadata_source(&root.join("crates"), &name);
        let source = source.expect("a metadata file's name");
        fs::copy(source, payload.join(version).join(&name))?;
    }
    for file in ["LICENSE", "README.md"] {
        fs::copy(root.join(file), payload.join(file))?;
    }
    fs::write(payload.join(licences::FILE), licences)?;
    Ok(BuiltPayload {
        scratch,
        directory: payload,
        platform,
    })
}

pub fn install(root: &Path, args: &[OsString]) -> io::Result<()> {
    let payload = build_payload(root)?;
    quality::run(Command::new(payload.directory.join("install")).args(args))
}

pub fn run(root: &Path) -> io::Result<()> {
    let payload = build_payload(root)?;
    let scratch = payload.scratch;
    let name = payload.directory.file_name().expect("release payload name");
    let platform = payload.platform;
    let version = env!("CARGO_PKG_VERSION");
    let archive_name = format!("{}.tar.gz", name.to_string_lossy());
    quality::run(
        Command::new("tar")
            .arg("-czf")
            .arg(scratch.path().join(&archive_name))
            .arg("-C")
            .arg(scratch.path())
            .arg(name),
    )?;
    fs::write(
        scratch.path().join("install.sh"),
        stamped_script(&fs::read_to_string(root.join("install.sh"))?, version)?,
    )?;
    let listing = quality::output(
        Command::new("tar")
            .arg("-tzf")
            .arg(scratch.path().join(&archive_name)),
    )?;
    check_listing(
        &platform,
        version,
        &String::from_utf8_lossy(&listing.stdout),
    )
    .map_err(|reason| io::Error::other(format!("{archive_name}: {reason}")))?;
    let mut checksum = checksum_command(&platform);
    let sums = quality::output(
        checksum
            .args([&archive_name, "install.sh"])
            .current_dir(scratch.path()),
    )?;
    fs::write(scratch.path().join("SHA256SUMS"), sums.stdout)?;
    let destination = root.join("target/dist");
    fs::create_dir_all(&destination)?;
    for file in [archive_name.as_str(), "install.sh", "SHA256SUMS"] {
        fs::rename(scratch.path().join(file), destination.join(file))?;
    }
    eprintln!("Release artifacts: {}", destination.display());
    Ok(())
}

fn checksum_command(platform: &Platform) -> Command {
    if platform.suffix == "macos-universal" {
        let mut command = Command::new("shasum");
        command.args(["-a", "256"]);
        command
    } else {
        Command::new("sha256sum")
    }
}

fn package_binary(
    platform: &Platform,
    build: &Path,
    binary: &str,
    destination: &Path,
) -> io::Result<()> {
    if platform.targets.len() == 1 {
        fs::copy(
            build.join(platform.targets[0]).join("release").join(binary),
            destination,
        )?;
        verify_linux_binary(destination)?;
    } else {
        let mut lipo = Command::new("lipo");
        lipo.arg("-create");
        for target in platform.targets {
            lipo.arg(build.join(target).join("release").join(binary));
        }
        quality::run(lipo.arg("-output").arg(destination))?;
        quality::run(
            Command::new("codesign")
                .args(["--force", "-s", "-"])
                .arg(destination),
        )?;
        verify_macos_binary(destination)?;
    }
    release::unhooked(destination)
}

/// The client library is packaged like an executable into `payload`'s
/// version folder, then checked as the library of exactly this `version`.
fn package_library(
    platform: &Platform,
    build: &Path,
    payload: &Path,
    version: &str,
) -> io::Result<()> {
    let home = ExecutableHome::new(payload).map_err(io::Error::other)?;
    let version: VersionName = version.parse().map_err(io::Error::other)?;
    let name = climon2_core::layout::client_library_name();
    package_binary(platform, build, &name, &home.client_library(&version))?;
    crate::library::verify(&home, &version)
}

pub(crate) fn verify_linux_binary(path: &Path) -> io::Result<()> {
    if !climon2_platform::library::is_x86_64_elf(&fs::read(path)?) {
        return Err(io::Error::other(format!(
            "{} is not an x86_64 Linux ELF executable",
            path.display()
        )));
    }
    Ok(())
}

pub(crate) fn verify_macos_binary(path: &Path) -> io::Result<()> {
    quality::output_within(
        Command::new("codesign")
            .args(["--verify", "--strict"])
            .arg(path),
        quality::TOOL_TIMEOUT,
    )?;
    let archs = quality::output_within(
        Command::new("lipo").arg("-archs").arg(path),
        quality::TOOL_TIMEOUT,
    )?;
    let archs = String::from_utf8(archs.stdout).map_err(io::Error::other)?;
    if archs.split_whitespace().collect::<BTreeSet<_>>() != BTreeSet::from(["arm64", "x86_64"]) {
        return Err(io::Error::other(format!(
            "{} is not exactly arm64 + x86_64: {archs}",
            path.display()
        )));
    }
    Ok(())
}

fn stamped_script(template: &str, version: &str) -> io::Result<String> {
    let mut found = 0;
    let mut output = String::new();
    for line in template.lines() {
        if line.starts_with("VERSION=") {
            output.push_str(&format!("VERSION='{version}'"));
            found += 1;
        } else {
            output.push_str(line);
        }
        output.push('\n');
    }
    if found != 1 {
        return Err(io::Error::other(
            "install.sh must contain one VERSION assignment",
        ));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// This workspace's monitor test build: an executable of this host's one
    /// architecture.
    fn built_monitor() -> PathBuf {
        let built = env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("climon2-monitor");
        assert!(built.is_file(), "run cargo test --workspace first");
        built
    }

    /// The monitor test build, with the test-hook marker only if `hooked`,
    /// whatever features built it: a stand-in that differs from a release
    /// build in at most that one respect.
    fn monitor_stand_in(hooked: bool) -> Vec<u8> {
        const MARKER: &[u8] = b"CLIMON2_TEST_HOOKS_ENABLED";
        let mut bytes = fs::read(built_monitor()).unwrap();
        while let Some(start) = bytes
            .windows(MARKER.len())
            .position(|window| window == MARKER)
        {
            bytes[start..start + MARKER.len()].fill(b'-');
        }
        if hooked {
            bytes.extend_from_slice(MARKER);
        }
        bytes
    }

    /// #74 (Linux amendment): packaging for the Linux release archive accepts
    /// an x86-64 monitor without test hooks, and rejects one-defect stand-ins:
    /// an AArch64 ELF, and an x86-64 binary carrying the test-hook marker.
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    #[test]
    fn linux_packaging_rejects_a_non_x86_64_or_hooked_monitor() {
        const AARCH64: u16 = 183;
        let platform = host_platform().unwrap();
        let scratch = tempfile::tempdir_in(built_monitor().parent().unwrap()).unwrap();
        let build = scratch.path().join("build");
        let release = build.join(platform.targets[0]).join("release");
        fs::create_dir_all(&release).unwrap();
        let packaged = scratch.path().join("climon2-monitor");
        let package = |bytes: &[u8]| {
            fs::write(release.join("climon2-monitor"), bytes).unwrap();
            package_binary(&platform, &build, "climon2-monitor", &packaged)
                .map_err(|error| error.to_string())
        };
        let plain = monitor_stand_in(false);
        package(&plain).unwrap();
        assert_eq!(fs::read(&packaged).unwrap(), plain);
        let mut arm = plain;
        arm[18..20].copy_from_slice(&AARCH64.to_le_bytes());
        assert_eq!(
            package(&arm).unwrap_err(),
            format!(
                "{} is not an x86_64 Linux ELF executable",
                packaged.display()
            )
        );
        assert_eq!(
            package(&monitor_stand_in(true)).unwrap_err(),
            format!("{} contains test hooks", packaged.display())
        );
    }

    /// A release archive's `tar -t` listing: its two folders, then `files`
    /// under `root`.
    fn listing(root: &str, files: &[&str]) -> String {
        let mut lines = vec![format!("{root}/"), format!("{root}/1.2.3/")];
        lines.extend(files.iter().map(|file| format!("{root}/{file}")));
        lines.join("\n") + "\n"
    }

    const MACOS_FILES: &[&str] = &[
        "install",
        "c2",
        "LICENSE",
        "THIRD-PARTY-LICENSES.txt",
        "README.md",
        "1.2.3/climon2-cli",
        "1.2.3/climon2-daemon",
        "1.2.3/climon2-client",
        "1.2.3/climon2-monitor",
        "1.2.3/climon2-relay",
        "1.2.3/libclimon2_client.dylib",
        "1.2.3/climon2-transport-tailscale",
        "1.2.3/climon2-transport-tailscale.toml",
        "1.2.3/climon2-transport-devtunnel",
        "1.2.3/climon2-transport-devtunnel.toml",
        "1.2.3/climon2-transport-ngrok",
        "1.2.3/climon2-transport-ngrok.toml",
    ];

    /// #1629: the macOS archive holds exactly its agreed files, the client
    /// library as a `.dylib`, under its `-macos-universal` name.
    #[test]
    fn the_macos_archive_holds_its_agreed_files_under_its_universal_name() {
        let root = "climon2-1.2.3-macos-universal";
        check_listing(&MACOS, "1.2.3", &listing(root, MACOS_FILES)).unwrap();
    }

    #[test]
    fn a_macos_archive_of_another_name_is_refused() {
        for root in ["climon2-1.2.3-macos-arm64", "climon2-1.2.4-macos-universal"] {
            assert_eq!(
                check_listing(&MACOS, "1.2.3", &listing(root, MACOS_FILES)).unwrap_err(),
                format!("the archive's folder is {root}, not climon2-1.2.3-macos-universal")
            );
        }
    }

    #[test]
    fn a_macos_archive_with_a_stray_or_missing_file_is_refused() {
        let root = "climon2-1.2.3-macos-universal";
        let mut stray = MACOS_FILES.to_vec();
        stray.push("1.2.3/libclimon2_client.dylib.dSYM/Contents/Info.plist");
        assert_eq!(
            check_listing(&MACOS, "1.2.3", &listing(root, &stray)).unwrap_err(),
            format!(
                "the archive holds [\"{root}/1.2.3/libclimon2_client.dylib.dSYM/\
                 Contents/Info.plist\"] it should not and lacks []"
            )
        );
        let licences = MACOS_FILES.iter().copied();
        let without: Vec<_> = licences
            .filter(|file| *file != "THIRD-PARTY-LICENSES.txt")
            .collect();
        assert_eq!(
            check_listing(&MACOS, "1.2.3", &listing(root, &without)).unwrap_err(),
            format!(
                "the archive holds [] it should not and lacks \
                 [\"{root}/THIRD-PARTY-LICENSES.txt\"]"
            )
        );
        let mut so = MACOS_FILES.to_vec();
        so[10] = "1.2.3/libclimon2_client.so";
        assert_eq!(
            check_listing(&MACOS, "1.2.3", &listing(root, &so)).unwrap_err(),
            format!(
                "the archive holds [\"{root}/1.2.3/libclimon2_client.so\"] it should not \
                 and lacks [\"{root}/1.2.3/libclimon2_client.dylib\"]"
            )
        );
    }

    #[test]
    fn the_linux_archive_holds_its_agreed_files_and_a_shared_object() {
        let root = "climon2-1.2.3-linux-x86_64-gnu";
        let mut files = MACOS_FILES.to_vec();
        files[10] = "1.2.3/libclimon2_client.so";
        check_listing(&LINUX, "1.2.3", &listing(root, &files)).unwrap();
        assert_eq!(
            check_listing(&LINUX, "1.2.3", &listing(root, MACOS_FILES)).unwrap_err(),
            format!(
                "the archive holds [\"{root}/1.2.3/libclimon2_client.dylib\"] it should not \
                 and lacks [\"{root}/1.2.3/libclimon2_client.so\"]"
            )
        );
    }

    /// #74: the universal-binary check rejects a monitor that is not exactly
    /// arm64 plus x86_64, such as this host's single-architecture test build.
    #[cfg(target_os = "macos")]
    #[test]
    fn binary_check_rejects_a_single_architecture_monitor() {
        let built = built_monitor();
        let scratch = tempfile::tempdir_in(built.parent().unwrap()).unwrap();
        let thin = scratch.path().join("climon2-monitor");
        fs::write(&thin, monitor_stand_in(false)).unwrap();
        quality::run(
            Command::new("codesign")
                .args(["--force", "-s", "-"])
                .arg(&thin),
        )
        .unwrap();
        let error = verify_macos_binary(&thin).unwrap_err().to_string();
        assert!(error.contains("is not exactly arm64 + x86_64"), "{error}");
    }

    /// #74: the release binary check accepts a monitor without the test-hook
    /// marker and rejects the same binary carrying it.
    #[cfg(target_os = "macos")]
    #[test]
    fn binary_check_rejects_a_hooked_monitor() {
        let scratch = tempfile::tempdir_in(built_monitor().parent().unwrap()).unwrap();
        let monitor = scratch.path().join("climon2-monitor");
        fs::write(&monitor, monitor_stand_in(false)).unwrap();
        release::unhooked(&monitor).unwrap();
        fs::write(&monitor, monitor_stand_in(true)).unwrap();
        let error = release::unhooked(&monitor).unwrap_err().to_string();
        assert_eq!(error, format!("{} contains test hooks", monitor.display()));
    }
}
