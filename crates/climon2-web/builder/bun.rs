//! The pinned Bun (ADR 0021): the one program that builds the page. Its
//! release is pinned in `pins/bun.txt` by the SHA-256 of the archive for
//! each platform and of the program inside it.
//!
//! No Bun runs here unless its bytes are the pinned program's. One named
//! by `CLIMON2_BUN` is checked and used, or refused. Otherwise the archive
//! is downloaded once, checked, unpacked and checked again, and kept in a
//! cache folder named after the version and the platform. The program is
//! checked again before every use, so a cached copy that changed is
//! fetched afresh and never run.
//!
//! The build script (`build.rs`) and the crate's tests (`tests/page.rs`)
//! both include this file.
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{self, Command},
    sync::atomic::{AtomicU32, Ordering},
};

/// Names the Bun program to use in place of a downloaded one. It must be
/// the pinned program.
pub const NAMED_VARIABLE: &str = "CLIMON2_BUN";
/// Overrides the folder that holds one subfolder per pinned Bun.
pub const CACHE_VARIABLE: &str = "CLIMON2_BUN_CACHE";

const RELEASES: &str = "https://github.com/oven-sh/bun/releases/download";

/// The pinned release for one platform.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pin {
    pub version: String,
    /// The platform as Bun's archives name it, such as `linux-x64`.
    pub platform: String,
    archive: String,
    program: String,
}

/// Each machine a page is built on, by its `std::env::consts::OS` and
/// `ARCH`, and the name Bun's archives give it.
const PLATFORMS: [(&str, &str, &str); 5] = [
    ("linux", "x86_64", "linux-x64"),
    ("linux", "aarch64", "linux-aarch64"),
    ("macos", "x86_64", "darwin-x64"),
    ("macos", "aarch64", "darwin-aarch64"),
    ("windows", "x86_64", "windows-x64"),
];

/// The name Bun's archives give the machine of `os` and `arch`.
fn platform(os: &str, arch: &str) -> Option<&'static str> {
    let machine = PLATFORMS
        .iter()
        .find(|machine| (machine.0, machine.1) == (os, arch));
    machine.map(|machine| machine.2)
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

impl Pin {
    /// Reads `pins/bun.txt` for the machine of `os` and `arch`. The file
    /// holds one `version` line, a stable release, and one line for each
    /// platform: its name, the archive's SHA-256 and the program's.
    pub fn parse(text: &str, os: &str, arch: &str) -> Result<Self, String> {
        let wanted =
            platform(os, arch).ok_or_else(|| format!("no Bun is pinned for {os} {arch}"))?;
        let mut version = None;
        let mut hashes = None;
        let lines = text.lines().map(str::trim);
        for line in lines.filter(|line| !line.is_empty() && !line.starts_with('#')) {
            let words: Vec<_> = line.split(' ').collect();
            let twice = match words[..] {
                ["version", value] => version.replace(value).is_some(),
                [name, archive, program] if is_sha256(archive) && is_sha256(program) => {
                    name == wanted && hashes.replace((archive, program)).is_some()
                }
                _ => return Err(format!("pin line not understood: {line:?}")),
            };
            if twice {
                return Err(format!("pin line appears twice: {line:?}"));
            }
        }
        let version = version.ok_or("pin has no version line")?;
        let stable =
            |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        if version.split('.').count() != 3 || !version.split('.').all(stable) {
            return Err(format!(
                "pinned Bun version {version:?} is not a stable release"
            ));
        }
        let (archive, program) = hashes.ok_or_else(|| format!("pin has no {wanted} line"))?;
        Ok(Self {
            version: version.to_owned(),
            platform: wanted.to_owned(),
            archive: archive.to_owned(),
            program: program.to_owned(),
        })
    }

    /// Where the release's archive for this platform is.
    pub fn url(&self) -> String {
        let Self {
            version, platform, ..
        } = self;
        format!("{RELEASES}/bun-v{version}/bun-{platform}.zip")
    }

    /// The folder inside the archive that holds the one program.
    fn folder(&self) -> String {
        format!("bun-{}", self.platform)
    }

    /// The program's file name.
    fn file(&self) -> &'static str {
        if self.platform.starts_with("windows-") {
            "bun.exe"
        } else {
            "bun"
        }
    }
}

/// Fails unless the file at `path` has the SHA-256 `expected`.
pub fn verify(path: &Path, expected: &str) -> io::Result<()> {
    let digest = Sha256::digest(fs::read(path)?);
    let actual: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    if actual == expected {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "SHA-256 mismatch for {}: pinned {expected}, found {actual}",
            path.display()
        ),
    ))
}

/// How an archive is fetched and unpacked. Neither is trusted: what they
/// leave is checked against the pin.
#[derive(Clone, Copy)]
pub struct Tools<'a> {
    /// Downloads a URL to a file.
    pub download: &'a dyn Fn(&str, &Path) -> io::Result<()>,
    /// Unpacks an archive into a folder.
    pub unpack: &'a dyn Fn(&Path, &Path) -> io::Result<()>,
}

/// The pinned Bun program, verified. `named` is the program `CLIMON2_BUN`
/// names: it is used if it is the pinned program and refused otherwise,
/// and nothing is downloaded. With none named, the program is the one in
/// `cache`, fetched with `tools` when it is missing or differs.
pub fn provide(
    pin: &Pin,
    named: Option<&Path>,
    cache: &Path,
    tools: Tools<'_>,
) -> io::Result<PathBuf> {
    if let Some(named) = named {
        verify(named, &pin.program)?;
        return Ok(named.to_owned());
    }
    let folder = cache.join(format!("{}-{}", pin.version, pin.platform));
    let program = folder.join(pin.file());
    if verify(&program, &pin.program).is_ok() {
        return Ok(program);
    }
    static STAGINGS: AtomicU32 = AtomicU32::new(0);
    let staging = cache.join(format!(
        ".staging-{}-{}",
        process::id(),
        STAGINGS.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&staging)?;
    let fetched = fetch(pin, &staging, &folder, tools);
    let _ = fs::remove_dir_all(&staging);
    fetched.map(|()| program)
}

/// Fetches the pinned archive into `staging`, and moves the folder it
/// holds to `folder` once the archive and the program in it are verified.
fn fetch(pin: &Pin, staging: &Path, folder: &Path, tools: Tools<'_>) -> io::Result<()> {
    let archive = staging.join("bun.zip");
    (tools.download)(&pin.url(), &archive)?;
    verify(&archive, &pin.archive)?;
    (tools.unpack)(&archive, staging)?;
    let ready = staging.join(pin.folder());
    verify(&ready.join(pin.file()), &pin.program)?;
    // A folder that is there holds a program that differs: it was checked
    // before the fetch. Another build may have replaced it meanwhile.
    let installed = |()| verify(&folder.join(pin.file()), &pin.program);
    if folder.exists() && installed(()).is_err() {
        fs::remove_dir_all(folder)?;
    }
    fs::rename(&ready, folder).or_else(|error| installed(()).map_err(|_| error))
}

/// Downloads `url` to `to` with `curl`, failing on any HTTP error.
pub fn download(url: &str, to: &Path) -> io::Result<()> {
    run(Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--retry", "3", "--output"])
        .arg(to)
        .arg(url))
}

/// Unpacks the zip `archive` into `folder`.
pub fn unpack(archive: &Path, folder: &Path) -> io::Result<()> {
    run(&mut unpacking(env::var_os("SystemRoot"), archive, folder))
}

/// The command that unpacks the zip `archive` into `folder`: `unzip`, or
/// where `windows` is, the system folder that only Windows names, its own
/// `tar`, which reads a zip. Windows has no `unzip`, and the `tar` that Git
/// Bash finds first there reads none.
pub fn unpacking(windows: Option<OsString>, archive: &Path, folder: &Path) -> Command {
    let Some(windows) = windows else {
        let mut unzip = Command::new("unzip");
        unzip.args(["-q", "-o"]).arg(archive).arg("-d").arg(folder);
        return unzip;
    };
    let tar = Path::new(&windows).join("System32").join("tar.exe");
    let mut tar = Command::new(tar);
    tar.arg("-xf").arg(archive).arg("-C").arg(folder);
    tar
}

/// Runs `command` to its end, failing with what it wrote on stderr and on
/// stdout unless it succeeds.
pub fn run(command: &mut Command) -> io::Result<()> {
    let output = command.output().map_err(|error| {
        io::Error::new(error.kind(), format!("{command:?} did not start: {error}"))
    })?;
    if output.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{command:?} failed with {}: {}{}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    )))
}

/// The pinned Bun for the machine this runs on, verified: the program
/// that `pin`, the text of `pins/bun.txt`, names for it. `variable` reads
/// the environment, for [`NAMED_VARIABLE`] and the cache folder, which is
/// `fallback` when the environment names none.
pub fn pinned(
    pin: &str,
    variable: impl Fn(&str) -> Option<OsString>,
    fallback: &Path,
) -> io::Result<PathBuf> {
    use std::env::consts::{ARCH, OS};
    let pin = Pin::parse(pin, OS, ARCH).map_err(io::Error::other)?;
    let named = variable(NAMED_VARIABLE).map(PathBuf::from);
    let cache = cache_root(&variable, fallback);
    let tools = Tools {
        download: &download,
        unpack: &unpack,
    };
    provide(&pin, named.as_deref(), &cache, tools).map_err(|error| {
        io::Error::other(format!(
            "no pinned Bun {} for {}: {error}. The build downloads {} with curl \
             and unpacks it into {}; or set {NAMED_VARIABLE} to that release's program",
            pin.version,
            pin.platform,
            pin.url(),
            cache.display(),
        ))
    })
}

/// The folder that holds one subfolder per pinned Bun: `CLIMON2_BUN_CACHE`,
/// else `climon2/bun` in the user's cache folder, which on Windows is
/// `LOCALAPPDATA`, else `fallback`.
/// `variable` reads the environment.
pub fn cache_root(variable: impl Fn(&str) -> Option<OsString>, fallback: &Path) -> PathBuf {
    let set = |name| {
        variable(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(root) = set(CACHE_VARIABLE) {
        return root;
    }
    let caches = set("XDG_CACHE_HOME")
        .or_else(|| set("LOCALAPPDATA"))
        .or_else(|| Some(set("HOME")?.join(".cache")));
    caches.map_or_else(
        || fallback.to_owned(),
        |caches| caches.join("climon2").join("bun"),
    )
}
