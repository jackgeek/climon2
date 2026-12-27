//! The pinned tools of the page tests: Node, Playwright and its browsers,
//! and axe-core, as `pins/page-tests.txt` names them for Linux, and for
//! Windows, where a small set runs in Chromium alone. All are unpacked
//! together into one folder under `target/page-tools`, named after the pin
//! file's hash. The folder appears whole or not at all, and only from
//! archives that match their pins. It holds a list of its files, and one
//! that has lost any of them since is fetched again: CI keeps `target` from
//! run to run, but not every file of it. A changed pin names another folder,
//! and the old one goes.
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Component, Path, PathBuf},
    process::Command,
};

/// `pins/page-tests.txt`.
const PINS: &str = include_str!("../../pins/page-tests.txt");

/// The list of a tools' folder's files, in that folder.
const FILES: &str = "files.txt";

/// The program of the blanket checks that end every scenario, a
/// test tool that a build leaves beside the others and nothing installs.
pub(crate) const BLANKET: &str = "climon2-blanket";
/// The terminal in which a scenario runs a command such as `c2 web pair`:
/// a test tool as the last is.
pub(crate) const TERMINAL: &str = "climon2-page-terminal";

/// A system that page tests run on, always on x86-64.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum System {
    Linux,
    Windows,
}

impl System {
    /// The system of `os` and `arch`, which are `std::env::consts::OS` and
    /// `ARCH`, if tools are pinned for it.
    pub(crate) fn of(os: &str, arch: &str) -> Option<Self> {
        match (os, arch) {
            ("linux", "x86_64") => Some(Self::Linux),
            ("windows", "x86_64") => Some(Self::Windows),
            _ => None,
        }
    }

    /// Its name in the pin file.
    fn name(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Windows => "windows",
        }
    }

    /// Node's program in its unpacked archive.
    fn node(self) -> &'static str {
        match self {
            Self::Linux => "node/bin/node",
            Self::Windows => "node/node.exe",
        }
    }
}

/// One pinned archive.
#[derive(Debug, Eq, PartialEq)]
struct Tool<'a> {
    /// The one system it is for, or `any`.
    system: &'a str,
    /// Where it is unpacked, below the tools' folder.
    folder: &'a Path,
    url: &'a str,
    sha256: &'a str,
}

impl<'a> Tool<'a> {
    fn parse(line: &'a str) -> io::Result<Self> {
        let words: Vec<_> = line.split(' ').collect();
        match words[..] {
            [system @ ("any" | "linux" | "windows"), folder, url, sha256]
                if is_below(Path::new(folder))
                    && url.starts_with("https://")
                    && is_sha256(sha256) =>
            {
                Ok(Self {
                    system,
                    folder: Path::new(folder),
                    url,
                    sha256,
                })
            }
            _ => Err(io::Error::other(format!(
                "pin line not understood: {line:?}"
            ))),
        }
    }
}

/// Whether `folder` names a folder below the one it is joined to.
fn is_below(folder: &Path) -> bool {
    let mut parts = folder.components().peekable();
    parts.peek().is_some() && parts.all(|part| matches!(part, Component::Normal(_)))
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The archives that `pins`, the text of the pin file, names for `system`.
fn parse(pins: &str, system: System) -> io::Result<Vec<Tool<'_>>> {
    let lines = pins.lines().map(str::trim);
    let named = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
    let mut tools = named.map(Tool::parse).collect::<io::Result<Vec<_>>>()?;
    tools.retain(|tool| ["any", system.name()].contains(&tool.system));
    Ok(tools)
}

/// The path, below `folder`, of everything in `folder` that is no folder.
pub(crate) fn files(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(below) = folders.pop() {
        for entry in fs::read_dir(folder.join(&below))? {
            let entry = entry?;
            let path = below.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                folders.push(path);
            } else {
                found.push(path);
            }
        }
    }
    Ok(found)
}

/// Writes the list of `folder`'s files into it.
fn list(folder: &Path) -> io::Result<()> {
    let mut lines = String::new();
    for file in files(folder)? {
        let name = file
            .to_str()
            .ok_or_else(|| io::Error::other(format!("not UTF-8: {}", file.display())))?;
        lines.push_str(name);
        lines.push('\n');
    }
    fs::write(folder.join(FILES), lines)
}

/// Whether `folder` has its list of files, and every file on it. A link
/// counts as itself, wherever it leads.
fn is_whole(folder: &Path) -> bool {
    fs::read_to_string(folder.join(FILES)).is_ok_and(|list| {
        list.lines()
            .all(|file| folder.join(file).symlink_metadata().is_ok())
    })
}

/// The folder below `cache` that holds every pinned tool for `system`,
/// fetched when it is not there whole.
pub(crate) fn provide(system: System, cache: &Path) -> io::Result<PathBuf> {
    fetched(PINS, system, cache, download)
}

/// The folder below `cache` that holds every tool of `pins` for `system`.
/// The first call for these pins fetches them with `download`, which writes
/// a URL to a file; later ones find them there, while none of their files is
/// missing.
fn fetched(
    pins: &str,
    system: System,
    cache: &Path,
    download: impl Fn(&str, &Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    let tools = parse(pins, system)?;
    let ready = cache.join(&sha256(pins.as_bytes())[..16]);
    if is_whole(&ready) {
        return Ok(ready);
    }
    if cache.exists() {
        fs::remove_dir_all(cache)?;
    }
    fs::create_dir_all(cache)?;
    let staging = tempfile::tempdir_in(cache)?;
    let unpacked = staging.path().join("tools");
    for tool in tools {
        eprintln!("> fetch {}", tool.url);
        fetch(&tool, system, staging.path(), &unpacked, &download)?;
    }
    list(&unpacked)?;
    fs::rename(&unpacked, &ready)?;
    Ok(ready)
}

/// Downloads `tool`'s archive into `staging`, checks it, and unpacks it into
/// its folder below `unpacked`.
fn fetch(
    tool: &Tool<'_>,
    system: System,
    staging: &Path,
    unpacked: &Path,
    download: impl Fn(&str, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let archive = staging.join("archive");
    download(tool.url, &archive)?;
    let found = sha256(&fs::read(&archive)?);
    if found != tool.sha256 {
        return Err(io::Error::other(format!(
            "SHA-256 mismatch for {}: pinned {}, found {found}",
            tool.url, tool.sha256
        )));
    }
    let folder = unpacked.join(tool.folder);
    fs::create_dir_all(&folder)?;
    succeed(&mut unpacking(tool, system, &archive, &folder))
}

/// The command that unpacks `tool`'s `archive` into its `folder`: a browser
/// whole, as it is looked for in the folder its archive holds, and any other
/// tool without its archive's one top folder.
fn unpacking(tool: &Tool<'_>, system: System, archive: &Path, folder: &Path) -> Command {
    if tool.folder.starts_with("browsers") {
        return unpack(system, archive, folder);
    }
    let mut tar = tar(system, archive, folder);
    tar.arg("--strip-components=1");
    tar
}

/// The command that unpacks the zip `archive` whole into `folder`.
pub(crate) fn unpack(system: System, archive: &Path, folder: &Path) -> Command {
    if system == System::Windows {
        return tar(system, archive, folder);
    }
    let mut unzip = Command::new("unzip");
    unzip.arg("-q").arg(archive).arg("-d").arg(folder);
    unzip
}

/// The `tar` that unpacks `archive` into `folder`. On Windows it is the
/// system's own, which reads a zip too: Git Bash finds another first.
fn tar(system: System, archive: &Path, folder: &Path) -> Command {
    let mut tar = match system {
        System::Linux => Command::new("tar"),
        System::Windows => {
            let windows = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
            Command::new(Path::new(&windows).join("System32").join("tar.exe"))
        }
    };
    tar.arg("-xf").arg(archive).arg("-C").arg(folder);
    tar
}

/// Cargo's target folder, which `named` overrides as `CARGO_TARGET_DIR` does.
pub(crate) fn target(root: &Path, named: Option<OsString>) -> PathBuf {
    root.join(named.unwrap_or_else(|| "target".into()))
}

/// Where what a failed test leaves goes: below the folder `evidence`, which
/// `CLIMON2_TEST_EVIDENCE` names, or else below `target`.
pub(crate) fn results(target: &Path, evidence: Option<OsString>) -> PathBuf {
    evidence
        .map_or_else(|| target.join("page-tests"), PathBuf::from)
        .join("browser")
}

/// Playwright's test run in the folder of the page tests, on the pinned
/// Node, with the browsers of `tools`. What it leaves of a failed test goes
/// to `results`.
pub(crate) fn playwright(root: &Path, tools: &Path, system: System, results: &Path) -> Command {
    let modules = tools.join("node_modules");
    let mut command = Command::new(tools.join(system.node()));
    command
        .arg(modules.join("@playwright/test/cli.js"))
        .arg("test")
        .current_dir(root.join("crates/climon2-e2e/browser"))
        // The tests are not below the tools, so their imports find
        // Playwright here.
        .env("NODE_PATH", modules)
        .env("PLAYWRIGHT_BROWSERS_PATH", tools.join("browsers"))
        .env("CLIMON2_PAGE_RESULTS", results);
    match system {
        // The builds that are pinned, whatever Linux this is.
        System::Linux => command.env("PLAYWRIGHT_HOST_PLATFORM_OVERRIDE", "ubuntu24.04-x64"),
        // Playwright looks for missing libraries with a program that is not
        // pinned. A browser that lacks one does not start, and says so.
        System::Windows => command.env("PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS", "1"),
    };
    command
}

/// Runs `command` to its end, its output on this terminal, and fails unless
/// it succeeds.
pub(crate) fn succeed(command: &mut Command) -> io::Result<()> {
    let program = command.get_program().to_owned();
    let named =
        |error: io::Error| io::Error::new(error.kind(), format!("{}: {error}", program.display()));
    let status = command.status().map_err(named)?;
    if status.success() {
        return Ok(());
    }
    Err(named(io::Error::other(format!("failed with {status}"))))
}

/// Downloads `url` to `to` with `curl`, failing on any HTTP error.
fn download(url: &str, to: &Path) -> io::Result<()> {
    succeed(
        Command::new("curl")
            .args(["--fail", "--silent", "--show-error", "--location"])
            .args(["--retry", "3", "--output"])
            .arg(to)
            .arg(url),
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A folder with a tar archive of `top/bin`, and the pin file for it.
    fn archived(folder: &Path, text: &str) -> (PathBuf, String) {
        fs::create_dir_all(folder.join("top")).unwrap();
        fs::write(folder.join("top/bin"), text).unwrap();
        let archive = folder.join("a.tar");
        let mut tar = Command::new("tar");
        tar.arg("-cf")
            .arg(&archive)
            .arg("-C")
            .arg(folder)
            .arg("top");
        succeed(&mut tar).unwrap();
        let hash = sha256(&fs::read(&archive).unwrap());
        (
            archive,
            format!("# A tool.\n\nany node https://h/a.tar {hash}\n"),
        )
    }

    fn names(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).unwrap();
        entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    /// The tools are fetched once, from the pinned address, and a changed
    /// pin fetches its own and leaves nothing of the old ones.
    #[test]
    fn tools_are_fetched_once_for_each_pin_file() {
        let folder = tempfile::tempdir().unwrap();
        let cache = folder.path().join("cache");
        let downloads = Cell::new(0);
        let provide = |archive: &Path, pins: &str| {
            fetched(pins, System::Linux, &cache, |url, to| {
                assert_eq!(url, "https://h/a.tar");
                downloads.set(downloads.get() + 1);
                fs::copy(archive, to).map(drop)
            })
            .unwrap()
        };
        let (archive, pins) = archived(&folder.path().join("one"), "one");
        let first = provide(&archive, &pins);
        assert_eq!(fs::read_to_string(first.join("node/bin")).unwrap(), "one");
        assert_eq!(provide(&archive, &pins), first);
        assert_eq!(downloads.get(), 1);

        let (archive, pins) = archived(&folder.path().join("two"), "two");
        let second = provide(&archive, &pins);
        assert_eq!(fs::read_to_string(second.join("node/bin")).unwrap(), "two");
        assert_eq!(downloads.get(), 2);
        let name = second.file_name().unwrap().to_str().unwrap();
        assert_eq!(names(&cache), [name]);
    }

    /// CI keeps `target` between runs without every file of it, so a tools'
    /// folder can come back hollow. One that lacks a file, or its list of
    /// files, is fetched again.
    #[test]
    fn tools_that_lost_a_file_are_fetched_again() {
        let folder = tempfile::tempdir().unwrap();
        let cache = folder.path().join("cache");
        let (archive, pins) = archived(&folder.path().join("one"), "one");
        let downloads = Cell::new(0);
        let provide = || {
            fetched(&pins, System::Linux, &cache, |_, to| {
                downloads.set(downloads.get() + 1);
                fs::copy(&archive, to).map(drop)
            })
            .unwrap()
        };
        let ready = provide();
        for (lost, fetches) in [("node/bin", 2), (FILES, 3)] {
            fs::remove_file(ready.join(lost)).unwrap();
            assert_eq!(provide(), ready);
            assert_eq!(downloads.get(), fetches, "{lost}");
            assert_eq!(fs::read_to_string(ready.join("node/bin")).unwrap(), "one");
            provide();
            assert_eq!(downloads.get(), fetches, "{lost}");
        }
    }

    /// An archive that is not the pinned one is never unpacked, and the next
    /// run fetches again.
    #[test]
    fn an_archive_that_differs_from_its_pin_is_refused_and_not_kept() {
        let folder = tempfile::tempdir().unwrap();
        let cache = folder.path().join("cache");
        let (archive, pins) = archived(&folder.path().join("one"), "one");
        let altered = |_: &str, to: &Path| fs::write(to, "something else");
        let error = fetched(&pins, System::Linux, &cache, altered)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("SHA-256 mismatch for https://h/a.tar"),
            "{error}"
        );
        assert_eq!(names(&cache), [""; 0]);
        fetched(&pins, System::Linux, &cache, |_, to| {
            fs::copy(&archive, to).map(drop)
        })
        .unwrap();
    }

    #[test]
    fn a_pin_line_that_is_not_a_system_a_folder_an_address_and_a_hash_is_refused() {
        let hash = "0".repeat(64);
        assert!(parse(&format!("any node https://h/a {hash}"), System::Linux).is_ok());
        for line in [
            format!("any node https://h/a {}", "0".repeat(63)),
            format!("any node https://h/a {}", "A".repeat(64)),
            format!("any node http://h/a {hash}"),
            format!("any ../node https://h/a {hash}"),
            format!("any /node https://h/a {hash}"),
            format!("any node https://h/a {hash} more"),
            "any node https://h/a".to_owned(),
            format!("node https://h/a {hash}"),
            format!("macos node https://h/a {hash}"),
        ] {
            assert!(parse(&line, System::Linux).is_err(), "{line}");
        }
    }

    /// The pin file itself: the tools' folders are the ones the page tests
    /// are started from, and on Windows Chromium is the only browser.
    #[test]
    fn the_pin_file_names_each_systems_node_playwright_axe_core_and_browsers() {
        let shared = [
            "node_modules/@playwright/test",
            "node_modules/playwright",
            "node_modules/playwright-core",
            "node_modules/axe-core",
        ];
        for (system, node, browsers) in [
            (
                System::Linux,
                "linux-x64.tar.xz",
                &["chromium_headless_shell-", "firefox-", "webkit-"][..],
            ),
            (
                System::Windows,
                "win-x64.zip",
                &["chromium_headless_shell-"],
            ),
        ] {
            let tools = parse(PINS, system).unwrap();
            let named = |start: &str| -> Vec<_> {
                let folders = tools.iter().map(|tool| tool.folder.to_str().unwrap());
                folders
                    .filter_map(|folder| folder.strip_prefix(start))
                    .collect()
            };
            assert_eq!(tools.len(), 1 + shared.len() + browsers.len());
            assert_eq!(
                named("")
                    .iter()
                    .filter(|folder| shared.contains(folder))
                    .count(),
                4
            );
            assert_eq!(tools[0].folder, Path::new("node"));
            assert!(tools[0].url.ends_with(node), "{}", tools[0].url);
            let held = named("browsers/");
            assert_eq!(held.len(), browsers.len());
            for (browser, expected) in held.iter().zip(browsers) {
                assert!(browser.starts_with(expected), "{browser}");
            }
        }
    }

    /// Playwright's three packages are one version, and each system has the
    /// same Node and the same Chromium.
    #[test]
    fn each_system_has_the_same_versions() {
        let [linux, windows] =
            [System::Linux, System::Windows].map(|system| parse(PINS, system).unwrap());
        let url = |tools: &[Tool<'_>], folder: &str| {
            let named = |tool: &&Tool<'_>| tool.folder.to_str().unwrap().starts_with(folder);
            tools.iter().find(named).unwrap().url.to_owned()
        };
        let packages = ["@playwright/test", "playwright", "playwright-core"].map(|package| {
            let url = url(&linux, &format!("node_modules/{package}"));
            url.rsplit_once('-').unwrap().1.to_owned()
        });
        assert_eq!(packages[0], packages[1]);
        assert_eq!(packages[1], packages[2]);
        for (folder, linux_name, windows_name) in [
            ("node", "linux-x64.tar.xz", "win-x64.zip"),
            (
                "browsers/chromium",
                "linux64/chrome-headless-shell-linux64.zip",
                "win64/chrome-headless-shell-win64.zip",
            ),
        ] {
            assert_eq!(
                url(&linux, folder).strip_suffix(linux_name).unwrap(),
                url(&windows, folder).strip_suffix(windows_name).unwrap()
            );
        }
    }

    #[test]
    fn tools_are_pinned_for_two_systems() {
        assert_eq!(System::of("linux", "x86_64"), Some(System::Linux));
        assert_eq!(System::of("windows", "x86_64"), Some(System::Windows));
        for (os, arch) in [("linux", "aarch64"), ("macos", "x86_64")] {
            assert_eq!(System::of(os, arch), None);
        }
    }

    fn words(command: &Command) -> Vec<&str> {
        let program = [command.get_program()];
        let words = program.into_iter().chain(command.get_args());
        words.map(|word| word.to_str().unwrap()).collect()
    }

    /// Windows's own `tar` unpacks a zip there, and is run by its whole path.
    #[test]
    fn a_zip_is_unpacked_with_what_the_system_has() {
        let (archive, folder) = (Path::new("/a.zip"), Path::new("/to"));
        let linux = unpack(System::Linux, archive, folder);
        assert_eq!(words(&linux), ["unzip", "-q", "/a.zip", "-d", "/to"]);
        let windows = unpack(System::Windows, archive, folder);
        let windows = words(&windows);
        assert!(windows[0].ends_with("/System32/tar.exe"), "{windows:?}");
        assert_eq!(windows[1..], ["-xf", "/a.zip", "-C", "/to"]);
    }

    /// Playwright looks for a browser in the folder its archive holds, and
    /// every other tool is started from the folder the pin file names.
    #[test]
    fn only_a_browser_is_unpacked_with_its_top_folder() {
        for system in [System::Linux, System::Windows] {
            for tool in parse(PINS, system).unwrap() {
                let command = unpacking(&tool, system, Path::new("/a"), Path::new("/to"));
                assert_eq!(
                    words(&command).contains(&"--strip-components=1"),
                    !tool.folder.starts_with("browsers"),
                    "{}",
                    tool.url
                );
            }
        }
    }

    #[test]
    fn the_target_folder_is_cargos_and_holds_the_results_unless_another_is_named() {
        let root = Path::new("/w");
        assert_eq!(target(root, None), Path::new("/w/target"));
        assert_eq!(target(root, Some("other".into())), Path::new("/w/other"));
        assert_eq!(target(root, Some("/t".into())), Path::new("/t"));
        assert_eq!(results(root, None), Path::new("/w/page-tests/browser"));
        assert_eq!(results(root, Some("/e".into())), Path::new("/e/browser"));
    }

    /// Nothing but the pinned tools is run or found: Node by its whole path,
    /// and Playwright and the browsers by the folders named to it.
    #[test]
    fn playwright_runs_on_the_pinned_tools() {
        for (system, node, name, value) in [
            (
                System::Linux,
                "/t/node/bin/node",
                "PLAYWRIGHT_HOST_PLATFORM_OVERRIDE",
                "ubuntu24.04-x64",
            ),
            (
                System::Windows,
                "/t/node/node.exe",
                "PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS",
                "1",
            ),
        ] {
            let command = playwright(
                Path::new("/w"),
                Path::new("/t"),
                system,
                Path::new("/results"),
            );
            let cli = "/t/node_modules/@playwright/test/cli.js";
            assert_eq!(words(&command), [node, cli, "test"]);
            let folder = Path::new("/w/crates/climon2-e2e/browser");
            assert_eq!(command.get_current_dir(), Some(folder));
            let named: Vec<_> = command
                .get_envs()
                .map(|(name, value)| (name.to_str().unwrap(), value.unwrap().to_str().unwrap()))
                .collect();
            assert_eq!(
                named,
                [
                    ("CLIMON2_PAGE_RESULTS", "/results"),
                    ("NODE_PATH", "/t/node_modules"),
                    ("PLAYWRIGHT_BROWSERS_PATH", "/t/browsers"),
                    (name, value),
                ]
            );
        }
    }

    #[test]
    fn a_command_that_fails_or_does_not_start_is_an_error_that_names_it() {
        assert!(succeed(&mut Command::new("true")).is_ok());
        for program in ["false", "/nonexistent/program"] {
            let error = succeed(&mut Command::new(program)).unwrap_err();
            assert!(error.to_string().starts_with(program), "{error}");
        }
    }
}
