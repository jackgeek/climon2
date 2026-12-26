//! The exact candidate archive, installed by its own installer, and the
//! isolated users whose sessions and clients are measured.

use super::{
    bounded,
    host::{self, Attention, Local},
    reaped,
};
use climon2_core::{VersionName, layout::ExecutableHome, metadata::SessionMetadata};
use portable_pty::CommandBuilder;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// The host platform's archive suffix; an archive of another platform
/// cannot stand in for this one.
const SUFFIX: &str = host::SUFFIX;

/// A bound for one CLI call.
const CLI: Duration = Duration::from_secs(20);

/// The candidate release, installed from its archive.
pub struct Candidate {
    _directory: tempfile::TempDir,
    pub home: ExecutableHome,
    pub version: VersionName,
    pub archive: String,
    pub sha256: String,
}

impl Candidate {
    /// Extracts `archive` and runs that archive's own `install --dir`.
    pub fn install(archive: &Path) -> io::Result<Self> {
        let bytes = fs::read(archive)?;
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        let directory = tempfile::Builder::new().prefix("c2m-").tempdir()?;
        let extracted = host::quiet(&mut host::extract(archive, directory.path())).output()?;
        check(
            &extracted.status.success(),
            "extract the archive",
            &extracted.stderr,
        )?;
        let root = fs::read_dir(directory.path())?
            .next()
            .ok_or_else(|| io::Error::other("the archive is empty"))??
            .file_name();
        let version = root
            .to_str()
            .and_then(|root| root.strip_prefix("climon2-")?.strip_suffix(SUFFIX))
            .ok_or_else(|| io::Error::other(format!("not a {SUFFIX} release archive: {root:?}")))?
            .parse::<VersionName>()
            .map_err(io::Error::other)?;
        let payload = directory.path().join(&root);
        let home = directory.path().canonicalize()?.join("eh");
        let installed = host::quiet(&mut host::installer(&payload, &home)).output()?;
        check(
            &installed.status.success(),
            "run the archive's installer",
            &installed.stderr,
        )?;
        Ok(Self {
            home: ExecutableHome::new(&home).map_err(io::Error::other)?,
            version,
            archive: archive
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
            sha256,
            _directory: directory,
        })
    }
}

fn check(succeeded: &bool, what: &str, stderr: &[u8]) -> io::Result<()> {
    if *succeeded {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "could not {what}: {}",
        String::from_utf8_lossy(stderr)
    )))
}

/// One created session.
#[derive(Clone, Debug)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub daemon: i32,
    pub(crate) attention: Option<Attention>,
}

/// An isolated user: a HOME and climon2 home of its own, the key
/// introduction already dismissed, and its monitor configuration.
pub struct User {
    directory: tempfile::TempDir,
    executables: PathBuf,
    local: Local,
}

impl User {
    /// A new user of `candidate`, with `limits` as its `monitor.limits`, or
    /// the defaults.
    pub fn new(candidate: &Candidate, limits: Option<&Value>) -> io::Result<Self> {
        Self::of(candidate.home.path(), limits)
    }

    /// A new user of the `c2` installed in `executables`.
    pub(super) fn of(executables: &Path, limits: Option<&Value>) -> io::Result<Self> {
        let local = Local::new()?;
        let directory = tempfile::Builder::new()
            .prefix("c2u-")
            .tempdir_in(local.temp_root())?;
        let user = Self {
            directory,
            executables: executables.to_owned(),
            local,
        };
        fs::create_dir(user.climon2_home())?;
        fs::write(
            user.climon2_home().join("monitor-preferences.toml"),
            "version = 1\nfirst_run_hint_shown = true\n",
        )?;
        let mut config = json!({ "tui": { "show_tips": false } });
        if let Some(limits) = limits {
            config["monitor"] = json!({ "limits": limits });
        }
        fs::write(
            user.climon2_home().join("config.toml"),
            toml::to_string(&config).map_err(io::Error::other)?,
        )?;
        Ok(user)
    }

    pub fn home(&self) -> &Path {
        self.directory.path()
    }

    pub fn climon2_home(&self) -> PathBuf {
        self.home().join("climon2")
    }

    /// The user's environment, and whether it is the whole of it.
    fn environment(&self) -> (bool, Vec<(&'static str, std::ffi::OsString)>) {
        host::environment(
            &self.local,
            self.home(),
            &self.climon2_home(),
            &self.executables,
        )
    }

    /// The installed `c2` with `args`, for a terminal.
    pub fn terminal_command(&self, args: &[&str]) -> CommandBuilder {
        let mut command = CommandBuilder::new(self.executables.join(host::LAUNCHER));
        let (whole, environment) = self.environment();
        if whole {
            command.env_clear();
        }
        command.cwd(self.home());
        for (name, value) in environment {
            command.env(name, value);
        }
        command.args(args);
        command
    }

    /// The installed `c2` with `args`, as a script runs it.
    fn script(&self, args: &[&OsStr]) -> Command {
        let mut command = Command::new(self.executables.join(host::LAUNCHER));
        host::quiet(&mut command);
        let (whole, environment) = self.environment();
        if whole {
            command.env_clear();
        }
        command
            .args(args)
            .envs(environment)
            .current_dir(self.home())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// The installed `c2` with `args`, as a script runs it; its
    /// standard output once it exits successfully within its bound.
    pub fn cli(&self, args: &[&OsStr]) -> io::Result<String> {
        let mut command = self.script(args);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let output = bounded(command, CLI)?;
        check(
            &output.status.success(),
            &format!("run c2 {args:?}"),
            &output.stderr,
        )?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    /// The installed `c2` with `args` and `input` on its standard input, as
    /// a script runs it; its standard output once it exits successfully
    /// within its bound.
    pub fn piped(&self, args: &[&str], input: &str) -> io::Result<String> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let mut command = self.script(&args);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input.as_bytes())?;
        }
        let deadline = Instant::now() + CLI;
        while child.try_wait()?.is_none() {
            if Instant::now() >= deadline {
                child.kill()?;
                child.wait()?;
                return Err(io::Error::other(format!("c2 {args:?} outlived {CLI:?}")));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let output = child.wait_with_output()?;
        check(
            &output.status.success(),
            &format!("run c2 {args:?}"),
            &output.stderr,
        )?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    /// A kept session of `measure`'s workload titled `title`, writing
    /// `rate` bytes a second, with an attention channel if asked for.
    pub fn start(
        &self,
        measure: &Path,
        title: &str,
        rate: u32,
        attention: bool,
        heuristic: bool,
    ) -> io::Result<Session> {
        self.start_with_history(measure, title, rate, 0, attention, heuristic)
    }

    /// As [`Self::start`], for a session that writes `history` lines at once
    /// when it starts.
    pub fn start_with_history(
        &self,
        measure: &Path,
        title: &str,
        rate: u32,
        history: u32,
        attention: bool,
        heuristic: bool,
    ) -> io::Result<Session> {
        let attention = attention
            .then(|| Attention::create(self.home(), title))
            .transpose()?;
        let (rate, history) = (rate.to_string(), history.to_string());
        let mut args: Vec<&OsStr> = ["exec", "--detached"].map(OsStr::new).to_vec();
        args.push(measure.as_os_str());
        args.extend(["workload", "--title", title, "--rate", &rate].map(OsStr::new));
        args.extend(["--history", &history].map(OsStr::new));
        if let Some(attention) = &attention {
            args.extend([OsStr::new("--attention"), attention.argument()]);
        }
        if heuristic {
            args.push(OsStr::new("--heuristic"));
        }
        let id = self.cli(&args)?;
        let metadata = self
            .climon2_home()
            .join("sessions")
            .join(format!("{id}.pty"));
        let parsed = SessionMetadata::from_json(&metadata, &fs::read(&metadata)?)
            .map_err(io::Error::other)?;
        Ok(Session {
            id,
            title: title.to_owned(),
            daemon: i32::try_from(parsed.daemon_pid).map_err(io::Error::other)?,
            attention,
        })
    }

    /// Ends every session it started, by `c2 kill`, and any daemon
    /// that outlives that.
    /// Every `c2 kill` runs at once: each waits out the session's
    /// hang-up grace.
    pub fn end(&self, sessions: &[Session]) {
        let kills: Vec<_> = sessions
            .iter()
            .map(|session| {
                host::resume(&[session.daemon]);
                self.script(&[OsStr::new("kill"), OsStr::new(&session.id)])
                    .spawn()
            })
            .collect();
        let deadline = Instant::now() + CLI;
        for (session, kill) in sessions.iter().zip(kills) {
            if !kill.is_ok_and(|child| reaped(child, deadline)) {
                host::kill(session.daemon);
            }
        }
    }
}
