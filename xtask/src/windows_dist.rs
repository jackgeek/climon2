//! `cargo xtask dist` on Windows: the release zip
//! (docs/for-humans/windows/distribution.md, "The archive"). `cargo xtask
//! install` runs the same checked files' installer without making the zip.
//!
//! It builds the shipped packages for x86_64 MSVC, takes `conpty.dll` and
//! `OpenConsole.exe` from the pinned package the harness also uses, lays the
//! files out as the archive holds them and checks each one: every program and
//! library must be x86-64 code of the expected kind that does not import the
//! Visual C++ runtime, and climon2's own builds carry no test hooks. It then
//! zips the folder and checks the zip lists exactly the shipped files, so no
//! `.pdb` or other stray file can ship.
//!
//! This is release tooling: it runs in the Windows Dist job and is outside
//! CRAP and mutation, as the Unix dist is.
use crate::{
    licences,
    pe::{self, Kind},
    quality,
    release::{self, WINDOWS_PACKAGES as PACKAGES, WINDOWS_TARGET as TARGET},
};
use climon2_core::{VersionName, layout::ExecutableHome, native};
use climon2_test_term::ConPty;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

const SUFFIX: &str = "windows-x86_64-msvc";
/// The notice for the ConPTY files, shipped beside them.
const NOTICE: &str = "pins/THIRD-PARTY-NOTICES.txt";
/// The download script, published beside the zip with this release's version.
const SCRIPT: &str = "install.ps1";

/// Where a shipped file comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Source {
    /// This release's build of a climon2 package.
    Built,
    /// This release's build of the installer, which ships as `install.exe`.
    Installer,
    /// The pinned ConPTY package.
    ConPty,
    /// The third-party crates' licences, made for this release.
    Licences,
    /// A checked-in file, by its path in the workspace.
    Workspace(&'static str),
    /// A transport plugin's metadata file, in the plugin's package.
    Metadata,
}

/// One file of the archive.
#[derive(Debug, Eq, PartialEq)]
struct Shipped {
    /// Its path inside the archive's folder, with `/` between components.
    path: String,
    source: Source,
    /// The kind it must have, for a program or a library.
    kind: Option<Kind>,
}

impl Shipped {
    fn new(path: String, source: Source, kind: Option<Kind>) -> Self {
        Self { path, source, kind }
    }

    /// Its file name, which is also its name at its source.
    fn name(&self) -> &str {
        self.path
            .rsplit('/')
            .next()
            .expect("a path has a last component")
    }
}

/// The archive's one folder, which names `version`'s zip.
fn folder(version: &str) -> String {
    format!("climon2-{version}-{SUFFIX}")
}

/// Every file of `version`'s archive.
fn shipped(version: &str) -> Vec<Shipped> {
    let program = |path: String, source| Shipped::new(path, source, Some(Kind::Executable));
    let library = |path: String, source| Shipped::new(path, source, Some(Kind::Library));
    let [launcher, _installer, programs @ ..] = PACKAGES else {
        unreachable!("the launcher and the installer come first")
    };
    let mut files = vec![
        program(format!("{}.exe", launcher.1), Source::Built),
        program("install.exe".into(), Source::Installer),
        Shipped::new("LICENSE".into(), Source::Workspace("LICENSE"), None),
        Shipped::new(licences::FILE.into(), Source::Licences, None),
        Shipped::new("README.md".into(), Source::Workspace("README.md"), None),
    ];
    for (_, binary) in programs {
        files.push(program(format!("{version}/{binary}.exe"), Source::Built));
    }
    files.extend([
        library(
            format!("{version}/{}", climon2_core::layout::client_library_name()),
            Source::Built,
        ),
        library(format!("{version}/conpty.dll"), Source::ConPty),
        program(format!("{version}/OpenConsole.exe"), Source::ConPty),
        Shipped::new(
            format!("{version}/THIRD-PARTY-NOTICES.txt"),
            Source::Workspace(NOTICE),
            None,
        ),
    ]);
    for name in climon2_install::metadata_files() {
        let path = format!("{version}/{name}");
        files.push(Shipped::new(path, Source::Metadata, None));
    }
    files
}

/// The folders the shipped files are copied from.
struct Sources {
    workspace: PathBuf,
    built: PathBuf,
    conpty: PathBuf,
    /// The made file of the crates' licences.
    licences: PathBuf,
}

impl Sources {
    fn of(&self, file: &Shipped) -> PathBuf {
        match file.source {
            Source::Built => self.built.join(file.name()),
            Source::Installer => self.built.join("climon2-install.exe"),
            Source::ConPty => self.conpty.join(file.name()),
            Source::Licences => self.licences.clone(),
            Source::Workspace(path) => self.workspace.join(path),
            Source::Metadata => {
                climon2_install::metadata_source(&self.workspace.join("crates"), file.name())
                    .expect("a metadata file's name")
            }
        }
    }
}

/// A release's files, laid out and checked in a scratch folder under `target`.
struct BuiltPayload {
    scratch: tempfile::TempDir,
    /// The archive's folder name, inside `scratch`.
    name: String,
}

fn build_payload(root: &Path) -> io::Result<BuiltPayload> {
    let version = env!("CARGO_PKG_VERSION");
    release::validate_versions(root, version, PACKAGES)?;
    let conpty = ConPty::provide_files(&root.join("target/conpty"))?;
    let text = licences::text(root, PACKAGES, &[TARGET])?;
    let build = release::production_directory(root)?;
    let mut messages = String::new();
    for (package, _) in PACKAGES {
        messages += &release::build(root, &build, package, Some(TARGET))?;
    }
    licences::verify(root, &text, &messages, &build, TARGET)?;
    let scratch = tempfile::Builder::new()
        .prefix("dist-")
        .tempdir_in(root.join("target"))?;
    let licences = scratch.path().join(licences::FILE);
    fs::write(&licences, text)?;
    let sources = Sources {
        workspace: root.to_owned(),
        built: build.join(TARGET).join("release"),
        conpty,
        licences,
    };
    let name = folder(version);
    lay_out(&sources, &scratch.path().join(&name), &shipped(version))?;
    verify_library(&scratch.path().join(&name), version)?;
    Ok(BuiltPayload { scratch, name })
}

/// `cargo xtask install`: runs the checked payload's `install.exe` with
/// `args`. As on Unix, where the installer never edits shell start-up files,
/// it leaves the user's `PATH` alone and the installer prints the entry to add.
pub fn install(root: &Path, args: &[OsString]) -> io::Result<()> {
    let payload = build_payload(root)?;
    let installer = payload
        .scratch
        .path()
        .join(&payload.name)
        .join("install.exe");
    quality::run(Command::new(installer).arg("--no-modify-path").args(args))
}

pub fn run(root: &Path) -> io::Result<()> {
    let version = env!("CARGO_PKG_VERSION");
    let BuiltPayload { scratch, name } = build_payload(root)?;
    let archive = zip(scratch.path(), version)?;
    let archive_name = format!("{name}.zip");
    let script = stamped_script(&fs::read_to_string(root.join(SCRIPT))?, version)?;
    fs::write(scratch.path().join(SCRIPT), &script)?;
    fs::write(
        scratch.path().join("SHA256SUMS"),
        checksum_line(&archive_name, &fs::read(&archive)?)
            + &checksum_line(SCRIPT, script.as_bytes()),
    )?;
    let destination = root.join("target/dist");
    fs::create_dir_all(&destination)?;
    for file in [archive_name.as_str(), SCRIPT, "SHA256SUMS"] {
        fs::rename(scratch.path().join(file), destination.join(file))?;
    }
    eprintln!("Release artifacts: {}", destination.display());
    Ok(())
}

/// Copies each of `files` from `sources` into `payload` and checks it there.
fn lay_out(sources: &Sources, payload: &Path, files: &[Shipped]) -> io::Result<()> {
    for file in files {
        let destination = payload.join(&file.path);
        fs::create_dir_all(destination.parent().expect("inside the payload"))?;
        fs::copy(sources.of(file), &destination)?;
        if matches!(file.source, Source::Built | Source::Installer) {
            release::unhooked(&destination)?;
        }
        if let Some(kind) = file.kind {
            check(&destination, kind)?;
        }
    }
    Ok(())
}

/// Fails unless the file at `path` may ship as a `kind`.
fn check(path: &Path, kind: Kind) -> io::Result<()> {
    pe::parse(&fs::read(path)?)
        .and_then(|image| shippable(&image, kind))
        .map_err(|reason| io::Error::other(format!("{}: {reason}", path.display())))
}

/// Why `image` may not ship as a `kind`, if it may not: it must be x86-64
/// code of that kind that links the C runtime statically, so it may import
/// neither of the Visual C++ runtime's DLLs. The CI runner has them
/// installed, so only this check would see a file that needs them.
fn shippable(image: &pe::Image, kind: Kind) -> Result<(), String> {
    if image.machine != pe::AMD64 {
        return Err(format!(
            "machine {:#06x} is not x86-64 ({:#06x})",
            image.machine,
            pe::AMD64
        ));
    }
    if image.kind != kind {
        return Err(format!("is {:?}, not {kind:?}", image.kind));
    }
    if let Some(runtime) = image.imports.iter().find(|name| is_c_runtime(name)) {
        return Err(format!(
            "imports {runtime}; every shipped file must link the C runtime statically"
        ));
    }
    Ok(())
}

/// `vcruntime140*.dll` and `msvcp140*.dll`, in any letter case.
fn is_c_runtime(dll: &str) -> bool {
    let dll = dll.to_ascii_lowercase();
    dll.ends_with(".dll") && (dll.starts_with("vcruntime140") || dll.starts_with("msvcp140"))
}

/// The client library in `payload` may ship (`shippable_library`). It is not
/// loaded here: Windows would keep a loaded library's file locked, and the
/// Test job's library tests load the same build.
fn verify_library(payload: &Path, version: &str) -> io::Result<()> {
    let home = ExecutableHome::new(&payload.canonicalize()?).map_err(io::Error::other)?;
    let version: VersionName = version.parse().map_err(io::Error::other)?;
    let library = home.client_library(&version);
    pe::parse(&fs::read(&library)?)
        .and_then(|image| shippable_library(&image, &system_folder()))
        .map_err(|reason| io::Error::other(format!("{}: {reason}", library.display())))
}

/// Why `image` may not ship as the client library, if it may not. Beyond
/// what every shipped library needs, it links the C runtime statically, so
/// it imports neither the Visual C++ runtime nor the Universal C runtime and
/// each loaded release keeps its own C runtime state; it imports only DLLs
/// Windows ships, an API set or a file in `system`, so it loads on a clean
/// Windows 11; and it exports only the frozen bootstrap.
fn shippable_library(image: &pe::Image, system: &Path) -> Result<(), String> {
    for import in &image.imports {
        let name = import.to_ascii_lowercase();
        if is_c_runtime(import)
            || name.starts_with("ucrtbase")
            || name.starts_with("api-ms-win-crt-")
        {
            return Err(format!(
                "imports {import}; the client library must link the C runtime statically"
            ));
        }
    }
    shippable(image, Kind::Library)?;
    let bootstrap = native::BOOTSTRAP.to_string_lossy();
    if image.exports != [&*bootstrap] {
        return Err(format!("must export only {bootstrap}: {:?}", image.exports));
    }
    for import in &image.imports {
        if !(import.to_ascii_lowercase().starts_with("api-ms-win-")
            || system.join(import).is_file())
        {
            return Err(format!("imports {import}, which is not a system DLL"));
        }
    }
    Ok(())
}

/// Zips `version`'s archive folder in `scratch` into `<folder>.zip` beside
/// it, and fails unless the zip holds exactly the shipped files.
fn zip(scratch: &Path, version: &str) -> io::Result<PathBuf> {
    let name = folder(version);
    let archive = scratch.join(format!("{name}.zip"));
    quality::run(
        Command::new(system_tool("tar.exe"))
            .args(["--format", "zip", "-c", "-f"])
            .arg(&archive)
            .arg("-C")
            .arg(scratch)
            .arg(&name),
    )?;
    let listing = quality::output(
        Command::new(system_tool("tar.exe"))
            .arg("-tf")
            .arg(&archive),
    )?;
    let listed: BTreeSet<_> = String::from_utf8_lossy(&listing.stdout)
        .lines()
        .filter(|entry| !entry.ends_with('/'))
        .map(str::to_owned)
        .collect();
    check_listing(&listed, version)
        .map_err(|reason| io::Error::other(format!("{} {reason}", archive.display())))?;
    Ok(archive)
}

/// Why `listed`, the files a zip holds, are not exactly `version`'s shipped
/// files in its named folder, if they are not.
fn check_listing(listed: &BTreeSet<String>, version: &str) -> Result<(), String> {
    let name = folder(version);
    let expected: BTreeSet<_> = shipped(version)
        .iter()
        .map(|file| format!("{name}/{}", file.path))
        .collect();
    if *listed != expected {
        return Err(format!(
            "holds {:?} it should not and lacks {:?}",
            listed.difference(&expected).collect::<Vec<_>>(),
            expected.difference(listed).collect::<Vec<_>>()
        ));
    }
    Ok(())
}

/// `name`'s line in `SHA256SUMS`, as `sha256sum` prints it.
fn checksum_line(name: &str, contents: &[u8]) -> String {
    format!("{:x}  {name}\n", Sha256::digest(contents))
}

/// `install.ps1` with `version` in its one `$Version` assignment.
fn stamped_script(template: &str, version: &str) -> io::Result<String> {
    let mut found = 0;
    let mut output = String::new();
    for line in template.lines() {
        let assignment = line.trim_start();
        if assignment.starts_with("$Version = ") {
            let indent = &line[..line.len() - assignment.len()];
            output.push_str(&format!("{indent}$Version = '{version}'"));
            found += 1;
        } else {
            output.push_str(line);
        }
        output.push('\n');
    }
    if found != 1 {
        return Err(io::Error::other(format!(
            "{SCRIPT} must contain one $Version assignment"
        )));
    }
    Ok(output)
}

/// The folder of the DLLs and tools Windows ships, `System32`.
fn system_folder() -> PathBuf {
    let root = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Path::new(&root).join("System32")
}

/// A tool Windows ships in System32, by absolute path.
fn system_tool(name: &str) -> PathBuf {
    system_folder().join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// docs/for-humans/windows/distribution.md, "The archive".
    #[test]
    fn the_archive_holds_the_agreed_files_and_no_debug_symbols() {
        let files = shipped("1.2.3");
        let paths: Vec<_> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "c2.exe",
                "install.exe",
                "LICENSE",
                "THIRD-PARTY-LICENSES.txt",
                "README.md",
                "1.2.3/climon2-cli.exe",
                "1.2.3/climon2-daemon.exe",
                "1.2.3/climon2-client.exe",
                "1.2.3/climon2-monitor.exe",
                "1.2.3/climon2-relay.exe",
                "1.2.3/climon2-transport-tailscale.exe",
                "1.2.3/climon2-transport-devtunnel.exe",
                "1.2.3/climon2-transport-ngrok.exe",
                "1.2.3/climon2_client.dll",
                "1.2.3/conpty.dll",
                "1.2.3/OpenConsole.exe",
                "1.2.3/THIRD-PARTY-NOTICES.txt",
                "1.2.3/climon2-transport-tailscale.toml",
                "1.2.3/climon2-transport-devtunnel.toml",
                "1.2.3/climon2-transport-ngrok.toml",
            ]
        );
        let kinds: Vec<_> = files.iter().map(|file| file.kind).collect();
        let (program, library) = (Some(Kind::Executable), Some(Kind::Library));
        assert_eq!(
            kinds,
            [
                program, program, None, None, None, program, program, program, program, program,
                program, program, program, library, library, program, None, None, None, None
            ]
        );
        assert_eq!(files[1].source, Source::Installer);
    }

    /// The installer installs exactly the version folder the archive holds.
    #[test]
    fn the_installer_takes_every_file_of_the_version_folder() {
        let files = shipped("1.2.3");
        let folder: Vec<_> = files
            .iter()
            .filter_map(|file| file.path.strip_prefix("1.2.3/"))
            .collect();
        assert_eq!(folder, climon2_install::version_files());
    }

    #[test]
    fn the_download_script_is_stamped_with_the_release_version() {
        let template = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(SCRIPT),
        )
        .unwrap();
        let stamped = stamped_script(&template, "1.2.3").unwrap();
        assert!(stamped.contains("\n    $Version = '1.2.3'\n"), "{stamped}");
        assert_eq!(stamped.lines().count(), template.lines().count());
        for broken in ["no assignment\n", "$Version = '1'\n  $Version = '2'\n"] {
            assert_eq!(
                stamped_script(broken, "1.2.3").unwrap_err().to_string(),
                "install.ps1 must contain one $Version assignment"
            );
        }
    }

    /// The archive folder for `files`, with each file's path as its contents.
    fn payload(scratch: &Path, files: &[Shipped]) -> PathBuf {
        let payload = scratch.join("climon2-1.2.3-windows-x86_64-msvc");
        for file in files {
            let path = payload.join(&file.path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, &file.path).unwrap();
        }
        payload
    }

    #[test]
    fn a_zip_with_a_debug_symbol_file_or_without_a_shipped_file_is_refused() {
        let scratch = tempfile::tempdir().unwrap();
        let name = "climon2-1.2.3-windows-x86_64-msvc";
        let files = shipped("1.2.3");
        let payload = payload(scratch.path(), &files);
        let archive = zip(scratch.path(), "1.2.3").unwrap();
        assert_eq!(archive, scratch.path().join(format!("{name}.zip")));

        fs::write(payload.join("1.2.3/climon2_client.pdb"), b"symbols").unwrap();
        let error = zip(scratch.path(), "1.2.3").unwrap_err().to_string();
        assert!(
            error.ends_with(&format!(
                "holds [\"{name}/1.2.3/climon2_client.pdb\"] it should not and lacks []"
            )),
            "{error}"
        );

        fs::remove_file(payload.join("1.2.3/climon2_client.pdb")).unwrap();
        fs::remove_file(payload.join("1.2.3/OpenConsole.exe")).unwrap();
        fs::remove_file(payload.join("THIRD-PARTY-LICENSES.txt")).unwrap();
        let error = zip(scratch.path(), "1.2.3").unwrap_err().to_string();
        assert!(
            error.ends_with(&format!(
                "holds [] it should not and lacks [\"{name}/1.2.3/OpenConsole.exe\", \
                 \"{name}/THIRD-PARTY-LICENSES.txt\"]"
            )),
            "{error}"
        );
    }

    /// This test executable: an x86-64 program built as every Windows build
    /// is, with the C runtime linked statically.
    fn this_program() -> Vec<u8> {
        fs::read(env::current_exe().unwrap()).unwrap()
    }

    fn refusal(bytes: &[u8], kind: Kind) -> String {
        shippable(&pe::parse(bytes).unwrap(), kind).unwrap_err()
    }

    #[test]
    fn a_program_of_another_machine_or_kind_is_refused() {
        let program = this_program();
        shippable(&pe::parse(&program).unwrap(), Kind::Executable).unwrap();
        assert_eq!(
            refusal(&program, Kind::Library),
            "is Executable, not Library"
        );
        let coff = u32::from_le_bytes(program[0x3c..0x40].try_into().unwrap()) as usize + 4;
        let mut x86 = program;
        x86[coff..coff + 2].copy_from_slice(&0x014cu16.to_le_bytes());
        assert_eq!(
            refusal(&x86, Kind::Executable),
            "machine 0x014c is not x86-64 (0x8664)"
        );
    }

    /// `program` with its import of `from` renamed to `to`.
    fn renamed_import(program: &[u8], from: &str, to: &str) -> Vec<u8> {
        assert!(to.len() <= from.len());
        let mut needle = from.as_bytes().to_vec();
        needle.push(0);
        // Every copy: the name may also stand outside the import table,
        // before it, where the program's own strings are.
        let places: Vec<usize> = program
            .windows(needle.len())
            .enumerate()
            .filter(|(_, window)| *window == needle)
            .map(|(at, _)| at)
            .collect();
        assert!(!places.is_empty(), "{from} is not in the program");
        let mut renamed = program.to_vec();
        for at in places {
            renamed[at..at + from.len()].fill(0);
            renamed[at..at + to.len()].copy_from_slice(to.as_bytes());
        }
        renamed
    }

    #[test]
    fn a_program_importing_the_visual_cpp_runtime_is_refused() {
        let program = this_program();
        let imports = pe::parse(&program).unwrap().imports;
        assert!(
            !imports.iter().any(|name| is_c_runtime(name)),
            "{imports:?}"
        );
        let long = imports
            .iter()
            .find(|name| name.len() >= "api-ms-win-crt-heap-l1-1-0.dll".len())
            .expect("an import with a long name");
        for runtime in [
            "vcruntime140.dll",
            "VCRUNTIME140_1.dll",
            "msvcp140.dll",
            "MSVCP140_2.dll",
        ] {
            assert_eq!(
                refusal(&renamed_import(&program, long, runtime), Kind::Executable),
                format!("imports {runtime}; every shipped file must link the C runtime statically")
            );
        }
        let universal = renamed_import(&program, long, "api-ms-win-crt-heap-l1-1-0.dll");
        shippable(&pe::parse(&universal).unwrap(), Kind::Executable).unwrap();
    }

    #[test]
    fn the_pinned_conpty_files_may_ship() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/conpty");
        let folder = ConPty::provide_files(&root).unwrap();
        check(&folder.join("conpty.dll"), Kind::Library).unwrap();
        check(&folder.join("OpenConsole.exe"), Kind::Executable).unwrap();
        let error = check(&folder.join("conpty.dll"), Kind::Executable)
            .unwrap_err()
            .to_string();
        assert!(
            error.ends_with("conpty.dll: is Library, not Executable"),
            "{error}"
        );
    }

    /// The archive's listing of `files` under the folder `root`.
    fn listed(root: &str, files: &[Shipped]) -> BTreeSet<String> {
        files
            .iter()
            .map(|file| format!("{root}/{}", file.path))
            .collect()
    }

    /// #1629: the zip's folder is named for this release and x86-64 MSVC.
    #[test]
    fn a_zip_of_another_name_is_refused() {
        let files = shipped("1.2.3");
        assert_eq!(folder("1.2.3"), "climon2-1.2.3-windows-x86_64-msvc");
        check_listing(
            &listed("climon2-1.2.3-windows-x86_64-msvc", &files),
            "1.2.3",
        )
        .unwrap();
        let error = check_listing(
            &listed("climon2-1.2.3-windows-aarch64-msvc", &files),
            "1.2.3",
        )
        .unwrap_err();
        assert!(
            error
                .starts_with("holds [\"climon2-1.2.3-windows-aarch64-msvc/1.2.3/OpenConsole.exe\""),
            "{error}"
        );
    }

    /// A client library as the build makes it: x86-64, exporting only the
    /// bootstrap, importing system DLLs and no C runtime.
    fn client_library() -> pe::Image {
        pe::Image {
            machine: pe::AMD64,
            kind: Kind::Library,
            imports: vec![
                "KERNEL32.dll".to_owned(),
                "api-ms-win-core-synch-l1-2-0.dll".to_owned(),
            ],
            exports: vec![native::BOOTSTRAP.to_string_lossy().into_owned()],
        }
    }

    /// A stand-in System32 holding only `KERNEL32.dll`.
    fn system() -> tempfile::TempDir {
        let system = tempfile::tempdir().unwrap();
        fs::write(system.path().join("KERNEL32.dll"), b"").unwrap();
        system
    }

    #[test]
    fn the_client_library_may_ship_exporting_the_bootstrap_and_importing_system_dlls() {
        shippable_library(&client_library(), system().path()).unwrap();
    }

    #[test]
    fn a_client_library_with_another_export_is_refused() {
        let system = system();
        for exports in [
            vec![],
            vec![
                "climon2_client_get_interface".to_owned(),
                "extra".to_owned(),
            ],
            vec!["climon2_client_get_interfaces".to_owned()],
        ] {
            let image = pe::Image {
                exports: exports.clone(),
                ..client_library()
            };
            assert_eq!(
                shippable_library(&image, system.path()).unwrap_err(),
                format!("must export only climon2_client_get_interface: {exports:?}")
            );
        }
    }

    /// The library links the C runtime statically: it imports neither the
    /// Visual C++ runtime nor the Universal C runtime, so each loaded
    /// release keeps its own C runtime state.
    #[test]
    fn a_client_library_importing_a_c_runtime_is_refused() {
        let system = system();
        for runtime in [
            "VCRUNTIME140.dll",
            "msvcp140.dll",
            "ucrtbase.dll",
            "api-ms-win-crt-heap-l1-1-0.dll",
        ] {
            fs::write(system.path().join(runtime), b"").unwrap();
            let mut image = client_library();
            image.imports.push(runtime.to_owned());
            assert_eq!(
                shippable_library(&image, system.path()).unwrap_err(),
                format!("imports {runtime}; the client library must link the C runtime statically")
            );
        }
    }

    #[test]
    fn a_client_library_importing_a_dll_windows_does_not_ship_is_refused() {
        let mut image = client_library();
        image.imports.push("climon2_helper.dll".to_owned());
        assert_eq!(
            shippable_library(&image, system().path()).unwrap_err(),
            "imports climon2_helper.dll, which is not a system DLL"
        );
    }

    #[test]
    fn a_client_library_of_another_machine_is_refused() {
        let image = pe::Image {
            machine: 0x014c,
            ..client_library()
        };
        assert_eq!(
            shippable_library(&image, system().path()).unwrap_err(),
            "machine 0x014c is not x86-64 (0x8664)"
        );
    }

    #[test]
    fn the_checksum_line_is_in_sha256sum_format() {
        assert_eq!(
            checksum_line("climon2-1.2.3-windows-x86_64-msvc.zip", b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  \
             climon2-1.2.3-windows-x86_64-msvc.zip\n"
        );
    }
}
