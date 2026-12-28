use crate::args::Options;
use climon2_core::{
    metadata::{DisplayCommand, SessionMetadata},
    wire::{Annotations, STARTUP_VARIABLE},
};
use climon2_platform::{logging, patience::Patience, private, process, runtime};
use std::{
    fs,
    io::{self, Write},
    num::NonZeroU32,
    path::PathBuf,
};

pub(crate) struct Failure {
    pub code: u32,
    pub message: &'static str,
}

impl Failure {
    pub fn own(message: &'static str) -> Self {
        Self { code: 125, message }
    }
}

/// Takes the annotations `exec` hands this daemon (#600) out of its
/// environment, so the session's command never inherits them. A session
/// never starts without them: any the daemon cannot use fail its startup.
///
/// # Safety
/// No other thread may be running: this changes the process's environment.
pub(crate) unsafe fn annotations() -> Result<Annotations, Failure> {
    let handed = std::env::var_os(STARTUP_VARIABLE);
    unsafe { std::env::remove_var(STARTUP_VARIABLE) };
    Annotations::started(handed.as_deref())
        .ok_or_else(|| Failure::own("cannot set the session's name, colour or note"))
}

pub(crate) struct Resources {
    listener: Option<runtime::SocketListener>,
    metadata: PathBuf,
    socket: PathBuf,
    temporary: PathBuf,
    published: bool,
    temporary_owned: bool,
}

impl Resources {
    pub fn prepare(options: &Options) -> Result<Self, Failure> {
        private_directories(options)?;
        let listener = listen(&options.socket)?;
        let metadata = options
            .home
            .join("sessions")
            .join(format!("{}.pty", options.id));
        let temporary = metadata.with_extension("publishing");
        Ok(Self {
            listener: Some(listener),
            metadata,
            temporary,
            socket: options.socket.clone(),
            published: false,
            temporary_owned: false,
        })
    }

    pub fn publish(&mut self, options: &Options) -> Result<(), Failure> {
        self.write_metadata(options)
            .map_err(|_| Failure::own("cannot publish session metadata"))
    }

    fn write_metadata(&mut self, options: &Options) -> io::Result<()> {
        let bytes = metadata(options)?.to_json().map_err(io::Error::other)?;
        self.write_temporary(&bytes)?;
        self.rename()
    }

    fn write_temporary(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut file = self.create_metadata_file()?;
        file.write_all(bytes)?;
        file.sync_all()
    }

    fn rename(&mut self) -> io::Result<()> {
        if self.metadata.try_exists()? {
            return Err(super::io_error("session metadata already exists"));
        }
        // On Windows a scanner may hold the new file for a moment (#1259).
        Patience::default().attempt(&self.metadata, || {
            fs::rename(&self.temporary, &self.metadata)
        })?;
        // Ownership moves with the file.
        self.published = std::mem::take(&mut self.temporary_owned);
        Ok(())
    }

    /// Metadata first, then any owned temporary, then the session socket.
    pub fn cleanup(&mut self) -> io::Result<()> {
        remove_owned(&self.metadata, &mut self.published)?;
        remove_owned(&self.temporary, &mut self.temporary_owned)?;
        remove(&self.socket)
    }

    pub fn take_listener(&mut self) -> runtime::SocketListener {
        self.listener.take().expect("session listener is present")
    }
    fn create_metadata_file(&mut self) -> io::Result<std::fs::File> {
        let file = private::create_private_file(&self.temporary)?;
        self.temporary_owned = true;
        Ok(file)
    }
}

impl Drop for Resources {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

fn private_directories(options: &Options) -> Result<(), Failure> {
    private::private_directory(&options.home.join("sessions"))
        .map_err(|_| Failure::own("sessions directory is not private or usable"))?;
    let parent = options
        .socket
        .parent()
        .ok_or_else(|| Failure::own("invalid socket path"))?;
    private::private_directory(parent)
        .map_err(|_| Failure::own("socket directory is not private or usable"))
}

fn listen(socket: &std::path::Path) -> Result<runtime::SocketListener, Failure> {
    let listener = runtime::bind(socket).map_err(|_| Failure::own("cannot bind session socket"))?;
    listener
        .set_nonblocking(true)
        .map_err(|_| Failure::own("cannot configure session socket"))?;
    Ok(listener)
}

/// Gives up ownership first: a file is removed at most once, so a later cleanup can never
/// remove a file that has since appeared at the same path.
fn remove_owned(path: &std::path::Path, owned: &mut bool) -> io::Result<()> {
    if std::mem::take(owned) {
        remove(path)?;
    }
    Ok(())
}

fn remove(path: &std::path::Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn metadata(options: &Options) -> io::Result<SessionMetadata> {
    let display = DisplayCommand::from_runtime(&options.command, &options.arguments, &options.cwd)
        .map_err(io::Error::other)?;
    let socket_path = options
        .socket
        .to_string_lossy()
        .parse()
        .map_err(io::Error::other)?;
    let (daemon_start_time, daemon_linux_identity) = daemon_identity()?;
    Ok(SessionMetadata {
        format_version: NonZeroU32::MIN,
        session_id: options.id.clone(),
        socket_path,
        daemon_pid: std::process::id(),
        daemon_start_time,
        daemon_linux_identity,
        daemon_origin: daemon_origin(),
        command: display.command,
        args: display.args,
        cwd: display.cwd,
        depth: inherited_depth(),
        created_at: logging::timestamp()?,
        climon2_version: options.version.clone(),
    })
}

fn daemon_identity() -> io::Result<(u64, Option<climon2_core::metadata::LinuxProcessIdentity>)> {
    let pid = std::process::id();
    let start_time = process::start_time(pid)?
        .ok_or_else(|| super::io_error("daemon process identity unavailable"))?;
    Ok((start_time, process::linux_identity(pid)?))
}

/// Optional and for diagnostics only (#133, ADR 0014), so a failed read is only
/// a warning.
fn daemon_origin() -> Option<climon2_core::metadata::SessionOrigin> {
    climon2_platform::origin::current()
        .inspect_err(|error| {
            tracing::warn!(
                %error,
                errno = error.raw_os_error(),
                "session origin unavailable; the metadata records none"
            )
        })
        .ok()
}

fn inherited_depth() -> NonZeroU32 {
    std::env::var(climon2_core::enclosing::DEPTH_VARIABLE)
        .ok()
        .and_then(|depth| depth.parse().ok())
        .unwrap_or(NonZeroU32::MIN)
}

/// The climon2 home must belong to this host (ADR 0014), unless `exec --force`
/// forced it. The CLI checked it before starting this daemon; the daemon checks
/// again before anything else, logging why it refuses or what it skips.
pub fn owned(options: &Options) -> Result<(), Failure> {
    let checked = climon2_platform::owner::check(&options.home);
    climon2_core::owner::forgive(checked, options.force)
        .map(|skipped| {
            if let Some(refusal) = skipped {
                tracing::warn!(%refusal, "--force uses this climon2 home without claiming it");
            }
        })
        .map_err(|refusal| refused(&refusal))
}

fn refused(refusal: &climon2_core::owner::Refusal) -> Failure {
    tracing::error!(%refusal, "climon2 home refused");
    Failure::own("this climon2 home belongs to another machine or container, or cannot be checked")
}

pub fn fault(_log: &logging::LogFile) -> Result<(), Failure> {
    #[cfg(feature = "test-hooks")]
    if selected_fault("panic") {
        let _capture = capture_diagnostics(_log)?;
        panic!("controlled daemon fault");
    }
    #[cfg(feature = "test-hooks")]
    if selected_fault("never-ready") {
        never_ready();
    }
    Ok(())
}

pub fn capture_diagnostics(log: &logging::LogFile) -> Result<logging::StderrCapture, Failure> {
    log.capture_stderr()
        .map_err(|_| Failure::own("cannot capture daemon diagnostics"))
}

#[cfg(feature = "test-hooks")]
pub(crate) fn selected_fault(name: &str) -> bool {
    std::env::var("CLIMON2_DAEMON_FAULT").is_ok_and(|value| value == name)
}

/// `CLIMON2_DAEMON_HOLD=<path>`: while `<path>` exists the session loop
/// reads no incoming frame, and it announces each held pass by creating
/// `<path>` with its extension replaced by `.held`.
#[cfg(feature = "test-hooks")]
pub(crate) fn held() -> bool {
    let Some(hold) = std::env::var_os("CLIMON2_DAEMON_HOLD").map(std::path::PathBuf::from) else {
        return false;
    };
    if !hold.exists() {
        return false;
    }
    let _ = std::fs::write(hold.with_extension("held"), b"");
    true
}

/// Whether a hook the session loop finds by looking at a file is
/// configured, `CLIMON2_DAEMON_HOLD` or `CLIMON2_DAEMON_TICK_HOLD`: the
/// loop then waits only on the command's output and the daemon's signals, a
/// tick at a time or for as long as ticks are held.
#[cfg(feature = "test-hooks")]
pub(crate) fn polled() -> bool {
    ["CLIMON2_DAEMON_HOLD", "CLIMON2_DAEMON_TICK_HOLD"]
        .into_iter()
        .any(|hook| std::env::var_os(hook).is_some())
}

/// `CLIMON2_DAEMON_TICK_HOLD=<path>`: while `<path>` exists a tick of the
/// session loop lasts an hour while the command's terminal is open, so only
/// the command's output, its end or a termination signal starts the next
/// turn, even one that comes just before the wait (#1872, #2142): a client,
/// or room in its connection, does not. Once a hang-up closed the terminal,
/// ticks are no longer held (#1837).
#[cfg(feature = "test-hooks")]
pub(crate) fn ticks_held() -> bool {
    std::env::var_os("CLIMON2_DAEMON_TICK_HOLD").is_some_and(|hold| PathBuf::from(hold).exists())
}

/// `CLIMON2_DAEMON_ISSUED=<period>,<restoration>`: the session starts as if
/// these were the control period and restoration ID issued last, so a test
/// reaches their exhaustion.
#[cfg(feature = "test-hooks")]
pub(crate) fn issued(control: crate::control::Control) -> crate::control::Control {
    use crate::control::{Authority, Period, Restoration};
    let Ok(value) = std::env::var("CLIMON2_DAEMON_ISSUED") else {
        return control;
    };
    let parsed = value.split_once(',').and_then(|(period, restoration)| {
        Some(Authority {
            period: Period(period.parse().ok()?),
            restoration: Restoration(restoration.parse().ok()?),
        })
    });
    control.issued_after(parsed.expect("CLIMON2_DAEMON_ISSUED is <period>,<restoration>"))
}

#[cfg(feature = "test-hooks")]
fn never_ready() -> ! {
    loop {
        std::thread::park();
    }
}
