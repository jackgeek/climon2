//! The pinned tools of the page tests: Node, Playwright and its browsers,
//! and axe-core, as `pins/page-tests.txt` names them. All are unpacked
//! together into one folder under `target/page-tools`, named after the pin
//! file's hash. The folder appears whole or not at all, and only from
//! archives that match their pins. It holds a list of its files, and one
//! that has lost any of them since is fetched again: CI keeps `target` from
//! run to run, but not every file of it. A changed pin names another folder,
//! and the old one goes.
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    process::Command,
};

/// The list of a tools' folder's files, in that folder.
const FILES: &str = "files.txt";

/// One pinned archive.
#[derive(Debug, Eq, PartialEq)]
struct Tool<'a> {
    /// Where it is unpacked, below the tools' folder.
    folder: &'a Path,
    url: &'a str,
    sha256: &'a str,
}

impl<'a> Tool<'a> {
    fn parse(line: &'a str) -> io::Result<Self> {
        let words: Vec<_> = line.split(' ').collect();
        match words[..] {
            [folder, url, sha256]
                if is_below(Path::new(folder))
                    && url.starts_with("https://")
                    && is_sha256(sha256) =>
            {
                Ok(Self {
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

/// The archives that `pins`, the text of the pin file, names.
fn parse(pins: &str) -> io::Result<Vec<Tool<'_>>> {
    let lines = pins.lines().map(str::trim);
    lines
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(Tool::parse)
        .collect()
}

/// The path, below `folder`, of everything in `folder` that is no folder.
fn files(folder: &Path) -> io::Result<Vec<PathBuf>> {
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

/// The folder below `cache` that holds every tool of `pins`. The first call
/// for these pins fetches them with `download`, which writes a URL to a
/// file; later ones find them there, while none of their files is missing.
pub(super) fn provide(
    pins: &str,
    cache: &Path,
    download: impl Fn(&str, &Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    let tools = parse(pins)?;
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
        fetch(&tool, staging.path(), &unpacked, &download)?;
    }
    list(&unpacked)?;
    fs::rename(&unpacked, &ready)?;
    Ok(ready)
}

/// Downloads `tool`'s archive into `staging`, checks it, and unpacks it into
/// its folder below `unpacked`.
fn fetch(
    tool: &Tool<'_>,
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
    super::succeed(&mut unpack(tool.url, &archive, &folder))
}

/// The command that unpacks `archive`, downloaded from `url`, into `folder`:
/// a zip whole, a tar archive without its one top folder.
fn unpack(url: &str, archive: &Path, folder: &Path) -> Command {
    if url.ends_with(".zip") {
        let mut unzip = Command::new("unzip");
        unzip.arg("-q").arg(archive).arg("-d").arg(folder);
        return unzip;
    }
    let mut tar = Command::new("tar");
    tar.arg("-xf").arg(archive).arg("-C").arg(folder);
    tar.arg("--strip-components=1");
    tar
}

/// Downloads `url` to `to` with `curl`, failing on any HTTP error.
pub(super) fn download(url: &str, to: &Path) -> io::Result<()> {
    super::succeed(
        Command::new("curl")
            .args(["--fail", "--silent", "--show-error", "--location"])
            .args(["--retry", "3", "--output"])
            .arg(to)
            .arg(url),
    )
}

#[cfg(test)]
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
        super::super::succeed(&mut tar).unwrap();
        let hash = sha256(&fs::read(&archive).unwrap());
        (
            archive,
            format!("# A tool.\n\nnode https://h/a.tar {hash}\n"),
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
        let fetched = Cell::new(0);
        let provide = |archive: &Path, pins: &str| {
            provide(pins, &cache, |url, to| {
                assert_eq!(url, "https://h/a.tar");
                fetched.set(fetched.get() + 1);
                fs::copy(archive, to).map(drop)
            })
            .unwrap()
        };
        let (archive, pins) = archived(&folder.path().join("one"), "one");
        let first = provide(&archive, &pins);
        assert_eq!(fs::read_to_string(first.join("node/bin")).unwrap(), "one");
        assert_eq!(provide(&archive, &pins), first);
        assert_eq!(fetched.get(), 1);

        let (archive, pins) = archived(&folder.path().join("two"), "two");
        let second = provide(&archive, &pins);
        assert_eq!(fs::read_to_string(second.join("node/bin")).unwrap(), "two");
        assert_eq!(fetched.get(), 2);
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
        let fetched = Cell::new(0);
        let provide = || {
            provide(&pins, &cache, |_, to| {
                fetched.set(fetched.get() + 1);
                fs::copy(&archive, to).map(drop)
            })
            .unwrap()
        };
        let ready = provide();
        for (lost, fetches) in [("node/bin", 2), (FILES, 3)] {
            fs::remove_file(ready.join(lost)).unwrap();
            assert_eq!(provide(), ready);
            assert_eq!(fetched.get(), fetches, "{lost}");
            assert_eq!(fs::read_to_string(ready.join("node/bin")).unwrap(), "one");
            provide();
            assert_eq!(fetched.get(), fetches, "{lost}");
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
        let error = provide(&pins, &cache, altered).unwrap_err().to_string();
        assert!(
            error.contains("SHA-256 mismatch for https://h/a.tar"),
            "{error}"
        );
        assert_eq!(names(&cache), [""; 0]);
        provide(&pins, &cache, |_, to| fs::copy(&archive, to).map(drop)).unwrap();
    }

    #[test]
    fn a_pin_line_that_is_not_a_folder_an_address_and_a_hash_is_refused() {
        let hash = "0".repeat(64);
        assert!(parse(&format!("node https://h/a {hash}")).is_ok());
        for line in [
            format!("node https://h/a {}", "0".repeat(63)),
            format!("node https://h/a {}", "A".repeat(64)),
            format!("node http://h/a {hash}"),
            format!("../node https://h/a {hash}"),
            format!("/node https://h/a {hash}"),
            format!("node https://h/a {hash} more"),
            "node https://h/a".to_owned(),
        ] {
            assert!(parse(&line).is_err(), "{line}");
        }
    }

    /// The pin file itself: the tools' folders are the ones the page tests
    /// are started from, and Playwright's three packages are one version.
    #[test]
    fn the_pin_file_names_node_playwright_axe_core_and_three_browsers() {
        let tools = parse(super::super::PINS).unwrap();
        let folders: Vec<_> = tools
            .iter()
            .map(|tool| tool.folder.to_str().unwrap())
            .collect();
        let expected = [
            "node",
            "node_modules/@playwright/test",
            "node_modules/playwright",
            "node_modules/playwright-core",
            "node_modules/axe-core",
            "browsers/chromium_headless_shell-",
            "browsers/firefox-",
            "browsers/webkit-",
        ];
        assert_eq!(folders.len(), expected.len(), "{folders:?}");
        for (folder, expected) in folders.iter().zip(expected) {
            assert!(folder.starts_with(expected), "{folder}");
        }
        let version = |tool: &Tool<'_>| tool.url.rsplit_once('-').unwrap().1.to_owned();
        assert_eq!(version(&tools[1]), version(&tools[2]));
        assert_eq!(version(&tools[2]), version(&tools[3]));
    }
}
