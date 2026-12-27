//! #1329 (spec #1300, ADR 0021): the pinned Bun that builds the page.
//! These tests include the build script's own module (`builder/bun.rs`), so
//! they hold the code that `build.rs` runs: no Bun runs unless its bytes
//! are the pinned program's, whether it was named, kept or just fetched.
#![cfg(unix)]

#[path = "../builder/bun.rs"]
mod bun;
#[allow(dead_code)]
mod support;

use bun::{Pin, Tools};
use std::{
    cell::Cell,
    collections::BTreeSet,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};
use support::{BUN_PIN, held, pinned_bun, scratch, sha256};

const LINUX: (&str, &str) = ("linux", "x86_64");

/// A pin with one platform's line: the archive's hash is that of
/// `archive`, and the program's that of `program`.
fn pin_of(archive: &[u8], program: &[u8]) -> Pin {
    let text = format!(
        "version 1.2.3\nlinux-x64 {} {}\n",
        sha256(archive),
        sha256(program)
    );
    Pin::parse(&text, LINUX.0, LINUX.1).unwrap()
}

/// The repository's pin names one stable release, and for each platform
/// the build runs on an archive of that release and two hashes.
#[test]
fn the_pin_names_one_release_and_an_archive_for_each_platform() {
    for (os, arch, platform) in [
        ("linux", "x86_64", "linux-x64"),
        ("linux", "aarch64", "linux-aarch64"),
        ("macos", "x86_64", "darwin-x64"),
        ("macos", "aarch64", "darwin-aarch64"),
        ("windows", "x86_64", "windows-x64"),
    ] {
        let pin =
            Pin::parse(BUN_PIN, os, arch).unwrap_or_else(|error| panic!("{os} {arch}: {error}"));
        assert_eq!(pin.version, "1.4.5");
        assert_eq!(pin.platform, platform);
        assert_eq!(
            pin.url(),
            format!(
                "https://github.com/oven-sh/bun/releases/download/bun-v1.4.5/bun-{platform}.zip"
            )
        );
    }
    // Five platforms, each with its own archive and its own program.
    let hashes: BTreeSet<_> = BUN_PIN
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(|line| line.split(' ').skip(1))
        .filter(|word| word.len() == 64)
        .collect();
    assert_eq!(hashes.len(), 10);
    for (os, arch) in [
        ("windows", "aarch64"),
        ("linux", "riscv64"),
        ("freebsd", "x86_64"),
    ] {
        let refused = Pin::parse(BUN_PIN, os, arch).unwrap_err();
        assert_eq!(refused, format!("no Bun is pinned for {os} {arch}"));
    }
}

/// A pin is read strictly: one version, a stable release, and one line
/// with two SHA-256 hashes in lowercase hex for the platform.
#[test]
fn a_pin_that_is_not_understood_is_refused() {
    let (a, b) = ("a".repeat(64), "b".repeat(64));
    let parse = |text: &str| Pin::parse(text, LINUX.0, LINUX.1);
    let good = format!("# a comment\n\nversion 1.4.5\n  linux-x64 {a} {b}\ndarwin-x64 {b} {a}\n");
    let pin = parse(&good).unwrap();
    assert_eq!(
        (pin.version.as_str(), pin.platform.as_str()),
        ("1.4.5", "linux-x64")
    );
    assert_eq!(pin, pin_named("1.4.5", &a, &b));
    for (text, refusal) in [
        (
            format!("linux-x64 {a} {b}\n"),
            "pin has no version line".to_owned(),
        ),
        (
            "version 1.4.5\n".to_owned(),
            "pin has no linux-x64 line".to_owned(),
        ),
        (
            format!("version 1.4.5\ndarwin-x64 {a} {b}\n"),
            "pin has no linux-x64 line".to_owned(),
        ),
        (
            format!("version 1.4.5\nversion 1.4.5\nlinux-x64 {a} {b}\n"),
            "pin line appears twice: \"version 1.4.5\"".to_owned(),
        ),
        (
            format!("version 1.4.5\nlinux-x64 {a} {b}\nlinux-x64 {a} {b}\n"),
            format!("pin line appears twice: \"linux-x64 {a} {b}\""),
        ),
        (
            format!("version 1.4.5\nlinux-x64 {a}\n"),
            format!("pin line not understood: \"linux-x64 {a}\""),
        ),
        (
            format!("version 1.4.5\nlinux-x64 {a} {b} {b}\n"),
            format!("pin line not understood: \"linux-x64 {a} {b} {b}\""),
        ),
        (
            format!("version 1.4.5\nlinux-x64 {} {b}\n", &a[1..]),
            format!("pin line not understood: \"linux-x64 {} {b}\"", &a[1..]),
        ),
        (
            format!("version 1.4.5\nlinux-x64 {a} {}\n", "B".repeat(64)),
            format!(
                "pin line not understood: \"linux-x64 {a} {}\"",
                "B".repeat(64)
            ),
        ),
        (
            format!("version 1.4.5\nlinux-x64 {a} {}g\n", &b[1..]),
            format!("pin line not understood: \"linux-x64 {a} {}g\"", &b[1..]),
        ),
        (
            "version\n".to_owned(),
            "pin line not understood: \"version\"".to_owned(),
        ),
    ] {
        assert_eq!(parse(&text).unwrap_err(), refusal, "{text}");
    }
    for version in [
        "1.4",
        "1.4.5.6",
        "1.4.5-canary",
        "1.4.x",
        "1..5",
        "latest",
        "v1.4.5",
    ] {
        let text = format!("version {version}\nlinux-x64 {a} {b}\n");
        let refusal = format!("pinned Bun version {version:?} is not a stable release");
        assert_eq!(parse(&text).unwrap_err(), refusal);
    }
}

/// The pin that names `version` and these two hashes for Linux on x86-64.
fn pin_named(version: &str, archive: &str, program: &str) -> Pin {
    let text = format!("version {version}\nlinux-x64 {archive} {program}\n");
    Pin::parse(&text, LINUX.0, LINUX.1).unwrap()
}

/// Stand-ins for the download and the unpacking: the archive's bytes, and
/// the program the archive holds. The downloads are counted.
struct Fetched<'a> {
    archive: &'a [u8],
    program: &'a [u8],
    downloads: Cell<u32>,
}

impl<'a> Fetched<'a> {
    fn new(archive: &'a [u8], program: &'a [u8]) -> Self {
        Self {
            archive,
            program,
            downloads: Cell::new(0),
        }
    }

    fn download(&self, url: &str, to: &Path) -> io::Result<()> {
        assert_eq!(
            url,
            "https://github.com/oven-sh/bun/releases/download/bun-v1.2.3/bun-linux-x64.zip"
        );
        self.downloads.set(self.downloads.get() + 1);
        fs::write(to, self.archive)
    }

    fn unpack(&self, archive: &Path, folder: &Path) -> io::Result<()> {
        assert_eq!(fs::read(archive)?, self.archive);
        fs::create_dir(folder.join("bun-linux-x64"))?;
        fs::write(folder.join("bun-linux-x64/bun"), self.program)
    }

    /// The pinned program from `cache`, fetched with these stand-ins.
    fn provide(&self, pin: &Pin, cache: &Path) -> io::Result<PathBuf> {
        let tools = Tools {
            download: &|url, to| self.download(url, to),
            unpack: &|archive, folder| self.unpack(archive, folder),
        };
        bun::provide(pin, None, cache, tools)
    }
}

/// Tools for a use that must fetch nothing.
const NEVER: Tools<'static> = Tools {
    download: &|_, _| panic!("a download that should not be"),
    unpack: &|_, _| panic!("an unpacking that should not be"),
};

/// With no program in the cache, the archive is fetched once, checked,
/// unpacked and checked, and the program is kept in a folder named after
/// the version and the platform. The next use fetches nothing.
#[test]
fn the_pinned_program_is_fetched_once_and_kept() {
    let cache = scratch("fetched-once");
    let pin = pin_of(b"the archive", b"the program");
    let fetched = Fetched::new(b"the archive", b"the program");
    let program = fetched.provide(&pin, &cache).unwrap();
    assert_eq!(program, cache.join("1.2.3-linux-x64/bun"));
    assert_eq!(fs::read(&program).unwrap(), b"the program");
    assert_eq!(held(&cache), ["1.2.3-linux-x64"]);
    let again = fetched.provide(&pin, &cache).unwrap();
    assert_eq!(again, program);
    assert_eq!(fetched.downloads.get(), 1);
}

/// The Windows program has a name of its own, in the archive and in the
/// cache.
#[test]
fn the_windows_program_is_kept_under_its_own_name() {
    let cache = scratch("windows");
    let text = format!(
        "version 1.2.3\nwindows-x64 {} {}\n",
        sha256(b"the archive"),
        sha256(b"the program")
    );
    let pin = Pin::parse(&text, "windows", "x86_64").unwrap();
    let tools = Tools {
        download: &|url, to| {
            assert!(url.ends_with("/bun-v1.2.3/bun-windows-x64.zip"), "{url}");
            fs::write(to, b"the archive")
        },
        unpack: &|_, folder| {
            fs::create_dir(folder.join("bun-windows-x64"))?;
            fs::write(folder.join("bun-windows-x64/bun.exe"), b"the program")
        },
    };
    let program = bun::provide(&pin, None, &cache, tools).unwrap();
    assert_eq!(program, cache.join("1.2.3-windows-x64/bun.exe"));
    assert_eq!(bun::provide(&pin, None, &cache, NEVER).unwrap(), program);
}

/// Windows names its system folder, and its own `tar` there unpacks the
/// archive: it has no `unzip`. Every other system has `unzip` do it.
#[test]
fn an_archive_is_unpacked_with_what_the_system_has() {
    let command = |windows: Option<&str>| {
        let windows = windows.map(OsString::from);
        let command = bun::unpacking(windows, Path::new("/a.zip"), Path::new("/to"));
        let args = command.get_args().map(|arg| arg.to_str().unwrap());
        let mut words = vec![command.get_program().to_str().unwrap().to_owned()];
        words.extend(args.map(str::to_owned));
        words
    };
    assert_eq!(command(None), ["unzip", "-q", "-o", "/a.zip", "-d", "/to"]);
    let tar = "/windows/System32/tar.exe";
    assert_eq!(
        command(Some("/windows")),
        [tar, "-xf", "/a.zip", "-C", "/to"]
    );
}

/// A download whose hash is not the pinned archive's is refused before it
/// is unpacked, and a program whose hash is not the pinned program's is
/// refused after. Neither leaves anything in the cache.
#[test]
fn a_download_with_another_hash_is_refused_and_leaves_nothing() {
    let pin = pin_of(b"the archive", b"the program");
    let cache = scratch("another-archive");
    let fetched = Fetched::new(b"another archive", b"the program");
    let tools = Tools {
        download: &|url, to| fetched.download(url, to),
        unpack: NEVER.unpack,
    };
    let refused = bun::provide(&pin, None, &cache, tools).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    let said = refused.to_string();
    assert!(said.starts_with("SHA-256 mismatch for "), "{said}");
    assert!(
        said.contains(&format!("pinned {}", sha256(b"the archive"))),
        "{said}"
    );
    assert!(
        said.ends_with(&format!("found {}", sha256(b"another archive"))),
        "{said}"
    );
    assert_eq!(held(&cache), [""; 0]);

    let cache = scratch("another-program");
    let fetched = Fetched::new(b"the archive", b"another program");
    let refused = fetched.provide(&pin, &cache).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    assert!(
        refused.to_string().contains("bun-linux-x64/bun"),
        "{refused}"
    );
    assert_eq!(held(&cache), [""; 0]);

    // A download that fails leaves nothing either.
    let cache = scratch("no-download");
    let tools = Tools {
        download: &|_, _| Err(io::Error::other("no network")),
        unpack: NEVER.unpack,
    };
    let refused = bun::provide(&pin, None, &cache, tools).unwrap_err();
    assert_eq!(refused.to_string(), "no network");
    assert_eq!(held(&cache), [""; 0]);
}

/// A program in the cache that is not the pinned one is never returned:
/// it is replaced by a fetched one, or the fetch's failure is the result.
#[test]
fn a_kept_program_that_changed_is_fetched_again() {
    let cache = scratch("changed");
    let pin = pin_of(b"the archive", b"the program");
    let kept = cache.join("1.2.3-linux-x64");
    fs::create_dir_all(&kept).unwrap();
    fs::write(kept.join("bun"), b"a changed program").unwrap();
    fs::write(kept.join("left"), b"").unwrap();

    let none = Fetched::new(b"the archive", b"a changed program");
    let refused = none.provide(&pin, &cache).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(kept.join("bun")).unwrap(), b"a changed program");

    let fetched = Fetched::new(b"the archive", b"the program");
    let program = fetched.provide(&pin, &cache).unwrap();
    assert_eq!(fs::read(&program).unwrap(), b"the program");
    assert_eq!(fetched.downloads.get(), 1);
    // The folder was replaced whole.
    assert_eq!(held(&kept), ["bun"]);
    assert_eq!(held(&cache), ["1.2.3-linux-x64"]);
}

/// A program that is named is used only if it is the pinned one. Named,
/// nothing is fetched and the cache is not touched, whatever it holds.
#[test]
fn a_named_program_must_be_the_pinned_one() {
    let folder = scratch("named");
    let pin = pin_of(b"the archive", b"the program");
    let cache = folder.join("cache");
    let named = folder.join("my-bun");
    fs::write(&named, b"the program").unwrap();
    assert_eq!(
        bun::provide(&pin, Some(&named), &cache, NEVER).unwrap(),
        named
    );
    fs::write(&named, b"another program").unwrap();
    let refused = bun::provide(&pin, Some(&named), &cache, NEVER).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    let missing = bun::provide(&pin, Some(&folder.join("none")), &cache, NEVER).unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    assert!(!cache.exists());
}

/// A file is verified by its whole content.
#[test]
fn a_file_is_verified_by_its_sha_256() {
    let folder = scratch("verify");
    let file = folder.join("file");
    fs::write(&file, b"abc").unwrap();
    // The SHA-256 of "abc" (FIPS 180-4, appendix B.1).
    let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    bun::verify(&file, abc).unwrap();
    assert_eq!(sha256(b"abc"), abc);
    fs::write(&file, b"abd").unwrap();
    let refused = bun::verify(&file, abc).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        refused.to_string(),
        format!(
            "SHA-256 mismatch for {}: pinned {abc}, found {}",
            file.display(),
            sha256(b"abd")
        )
    );
    let missing = bun::verify(&folder.join("none"), abc).unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
}

/// The cache is the folder the environment names, else `climon2/bun` in
/// the user's cache folder, else the fallback. An empty value names none.
#[test]
fn the_cache_is_the_users_unless_the_environment_names_one() {
    let root = |set: &[(&str, &str)]| {
        let variable = |name: &str| {
            let found = set.iter().find(|(set, _)| *set == name);
            found.map(|(_, value)| OsString::from(value))
        };
        bun::cache_root(variable, Path::new("/fallback"))
    };
    let all = [
        ("CLIMON2_BUN_CACHE", "/named"),
        ("XDG_CACHE_HOME", "/xdg"),
        ("HOME", "/home/user"),
    ];
    assert_eq!(root(&all), Path::new("/named"));
    assert_eq!(root(&all[1..]), Path::new("/xdg/climon2/bun"));
    assert_eq!(root(&all[2..]), Path::new("/home/user/.cache/climon2/bun"));
    // Git Bash on Windows sets a HOME too.
    let windows = [("HOME", "/home/user"), ("LOCALAPPDATA", "/local")];
    assert_eq!(root(&windows), Path::new("/local/climon2/bun"));
    assert_eq!(root(&[]), Path::new("/fallback"));
    let empty = [
        ("CLIMON2_BUN_CACHE", ""),
        ("XDG_CACHE_HOME", ""),
        ("LOCALAPPDATA", ""),
        ("HOME", ""),
    ];
    assert_eq!(root(&empty), Path::new("/fallback"));
    assert_eq!(
        root(&[("CLIMON2_BUN_CACHE", ""), ("HOME", "/home/user")]),
        Path::new("/home/user/.cache/climon2/bun")
    );
}

/// A command that fails is an error that says what it printed, and one
/// that does not start says so.
#[test]
fn a_failed_command_says_what_it_printed() {
    bun::run(Command::new("sh").args(["-c", "exit 0"])).unwrap();
    let failed = bun::run(Command::new("sh").args(["-c", "echo out; echo err >&2; exit 3"]));
    let said = failed.unwrap_err().to_string();
    assert!(said.contains("exit status: 3"), "{said}");
    assert!(said.ends_with("err\nout\n"), "{said}");
    let missing = bun::run(&mut Command::new("/nonexistent/climon2-no-such-program"));
    let missing = missing.unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    assert!(missing.to_string().contains("did not start"), "{missing}");
}

/// The Bun that builds the page is the pinned release, and a Bun that is
/// named and is not the pinned program is refused with what to do.
#[test]
fn the_bun_that_builds_the_page_is_the_pinned_one() {
    let bun = pinned_bun();
    let version = Command::new(&bun).arg("--version").output().unwrap();
    assert_eq!(String::from_utf8(version.stdout).unwrap(), "1.4.5\n");

    let folder = scratch("not-pinned");
    let other = folder.join("bun");
    fs::write(&other, b"#!/bin/sh\necho 1.4.5\n").unwrap();
    let variable = |name: &str| (name == "CLIMON2_BUN").then(|| other.clone().into_os_string());
    let refused = bun::pinned(BUN_PIN, variable, &folder.join("cache")).unwrap_err();
    let said = refused.to_string();
    assert!(said.starts_with("no pinned Bun 1.4.5 for "), "{said}");
    assert!(said.contains("SHA-256 mismatch for "), "{said}");
    assert!(
        said.contains("https://github.com/oven-sh/bun/releases/download/bun-v1.4.5/"),
        "{said}"
    );
    assert!(
        said.ends_with("or set CLIMON2_BUN to that release's program"),
        "{said}"
    );
    assert!(!folder.join("cache").exists());
}
