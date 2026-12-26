//! Interactive startup orchestration; binaries communicate only through contracts.

mod attach;
mod client;
mod config;
mod deadlines;
mod exec;
mod kill;
pub mod list;
mod ownership;
mod pace;
mod plugin;
mod sibling;

use climon2_core::{
    cli::{CliArgs, CommandArgs, Problem},
    layout::{ExecutableLayout, VersionBinary},
    lifetime::Start,
    monitor::MonitorArgs,
    owner::Refusal,
    relay::RelayArgs,
    selector::Selector,
    session::NestedStart,
    wire::Annotations,
};
use climon2_platform::{
    clock, command, home,
    logging::{self, LogFile},
    owner,
};
use std::{ffi::OsString, io, path::Path, time::UNIX_EPOCH};

/// How the CLI fails: the thin main prints it and exits with its code.
pub use climon2_core::failure::Failure as Error;

/// Arguments exclude argv[0]. Success is a final status, except a successful
/// exec that attaches, or attach, which replace this process with the metadata
/// version's client, and monitor and relay, which replace it with this
/// version's monitor and relay.
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error> {
    let (arguments, force) = parsed(arguments)?.unforced();
    if let Some(action) = home_command(&arguments) {
        return unowned(|home, _, _| ownership::run(home, action));
    }
    match work(arguments) {
        Ok(work) => logged_run(work, force),
        Err(answered) => answered,
    }
}

/// The arguments as parsed, or their usage error, after saying which
/// session bare `c2` runs within.
fn parsed(arguments: impl IntoIterator<Item = OsString>) -> Result<CliArgs, Error> {
    CliArgs::parse(arguments).map_err(|usage| {
        if usage.problem == Problem::NoCommand {
            warn_if_nested();
        }
        Error::from(usage)
    })
}

/// Bare `c2` inside a session first says which session it is within, then
/// shows its usage error.
fn warn_if_nested() {
    if let Some(session) = climon2_platform::enclosing::current() {
        eprintln!("{}", climon2_core::session::within_session(&session));
    }
}

/// `home` and `home release`, which use the home without checking its owner.
fn home_command(arguments: &CliArgs) -> Option<ownership::Action> {
    match arguments {
        CliArgs::Home => Some(ownership::Action::Show),
        CliArgs::HomeRelease { force } => Some(ownership::Action::Release { force: *force }),
        _ => None,
    }
}

/// The subcommands that need a home this host owns; help and version are
/// answered here.
enum Work {
    Exec(Start, NestedStart, Annotations, CommandArgs),
    List { json: bool },
    Handoff(Handoff),
}

/// Subcommands that another executable of a version folder carries out: the
/// client attaches or kills, the monitor monitors and the relay relays.
enum Handoff {
    Attach(Selector),
    Kill(Selector),
    Monitor(MonitorArgs),
    Relay(RelayArgs),
}

/// Runs `work` inside the invocation's climon2 home. An `exec` whose
/// command cannot be given its arguments unchanged is a usage error first,
/// before the home is touched (#322).
fn logged_run(work: Work, force: bool) -> Result<u32, Error> {
    if let Work::Exec(.., command) = &work {
        representable(command)?;
    }
    logged(force, |home, general, filter| {
        work.run(force, home, general, filter)
    })
}

/// Resolves `command` as the daemon will; only an argument a batch file
/// cannot be given unchanged stops `exec` here, which happens only on
/// Windows. The daemon reports a command it cannot find or start.
fn representable(arguments: &CommandArgs) -> Result<(), Error> {
    let cwd = std::env::current_dir().unwrap_or_default();
    if command::representable(&arguments.command, &arguments.args, &cwd) {
        return Ok(());
    }
    Err(Error::new(
        2,
        "cmd.exe cannot pass these arguments to a batch file unchanged",
    ))
}

impl Work {
    fn run(
        self,
        force: bool,
        home: &Path,
        general: &LogFile,
        filter: Option<&str>,
    ) -> Result<u32, Error> {
        match self {
            Self::Exec(start, nested, annotations, command) => exec::run(
                home,
                (start, force),
                nested,
                (annotations, command),
                general,
                filter,
            ),
            Self::List { json } => list(home, json),
            Self::Handoff(handoff) => handoff.run(home),
        }
    }
}

impl Handoff {
    fn run(self, home: &Path) -> Result<u32, Error> {
        match self {
            Self::Attach(selector) => attach::run(home, selector),
            Self::Kill(selector) => kill::run(home, &selector),
            Self::Monitor(arguments) => sibling::monitor(&arguments),
            Self::Relay(arguments) => sibling::relay(&arguments),
        }
    }
}

/// Hands this process's place to `client`: replaces it on Unix, and on
/// Windows starts it, waits and exits with its status. Returns only the
/// reason it could not.
fn hand_off(client: std::process::Command) -> Error {
    Error::from(climon2_platform::handoff::replace(client))
}

fn work(arguments: CliArgs) -> Result<Work, Answered> {
    match arguments {
        CliArgs::Exec {
            start,
            nested,
            annotations,
            command,
        } => Ok(Work::Exec(start, nested, annotations, command)),
        CliArgs::List { json } => Ok(Work::List { json }),
        other => handoff(other).map(Work::Handoff),
    }
}

/// The client's subcommands; the rest go to [`sibling`].
fn handoff(arguments: CliArgs) -> Result<Handoff, Answered> {
    match arguments {
        CliArgs::Attach(selector) => Ok(Handoff::Attach(selector)),
        CliArgs::Kill(selector) => Ok(Handoff::Kill(selector)),
        other => sibling(other),
    }
}

/// A command answered here, without the climon2 home: its exit status.
type Answered = Result<u32, Error>;

/// The subcommands this version's own monitor and relay carry out; the rest
/// are answered here.
fn sibling(arguments: CliArgs) -> Result<Handoff, Answered> {
    match arguments {
        CliArgs::Monitor(arguments) => Ok(Handoff::Monitor(arguments)),
        CliArgs::Relay(arguments) => Ok(Handoff::Relay(arguments)),
        other => Err(answer(&other)),
    }
}

/// The commands that run no home owner check: `config`, which reads
/// `config.toml` (#1055), `config set` and `config unset`, which change it
/// (#1058), `plugin list`, which reads the plugins there are (#2388), and
/// `plugin options`, which reads one of them (#2390).
/// What is left is printed text.
fn answer(arguments: &CliArgs) -> Answered {
    match arguments {
        CliArgs::Config { shown, path, form } => config::run(*shown, path.as_deref(), *form),
        CliArgs::ConfigChange { path, change } => config::change::run(path, change),
        CliArgs::PluginList { json } => plugin::list(*json),
        CliArgs::PluginOptions { kind, name } => plugin::options::print(kind, name),
        other => printed(text(other)),
    }
}

/// Help, or the version.
fn text(arguments: &CliArgs) -> String {
    match arguments {
        CliArgs::Help(command) => climon2_core::cli::help(*command),
        _ => format!("climon2 {}", env!("CARGO_PKG_VERSION")),
    }
}

fn printed(text: String) -> Answered {
    println!("{text}");
    Ok(0)
}

/// Runs `command` inside the invocation's climon2 home, once the home is
/// known to be this host's (ADR 0014), or, with `force`, also when another host
/// owns it or its record cannot be read, with a warning.
fn logged(
    force: bool,
    command: impl FnOnce(&Path, &LogFile, Option<&str>) -> Result<u32, Error>,
) -> Result<u32, Error> {
    in_home(|home| forced(home, force), command)
}

/// The owner check, forgiving what `--force` skips; then, in a home that
/// passed it, the old logs are pruned. Whether another host's process still
/// runs, and so writes its log, cannot be told here (#482).
fn forced(home: &Path, force: bool) -> Result<(), Refusal> {
    match climon2_core::owner::forgive(owner::check(home), force)? {
        Some(refusal) => {
            tracing::warn!(%refusal, "--force uses this climon2 home without claiming it");
            eprintln!("{}", climon2_core::owner::forced_warning(&refusal));
        }
        None => logging::prune(home, UNIX_EPOCH + clock::wall()),
    }
    Ok(())
}

/// Runs `command` inside the invocation's climon2 home whoever owns it: only
/// `c2 home` and `c2 home release`, which diagnose and clear a refusal.
fn unowned(
    command: impl FnOnce(&Path, &LogFile, Option<&str>) -> Result<u32, Error>,
) -> Result<u32, Error> {
    in_home(|_| Ok(()), command)
}

/// Runs `command` inside the invocation's climon2 home, with its general log
/// as the default subscriber and the `CLIMON2_LOG` filter, after `check`; a
/// failure is also logged there. The log is opened before `check`, so a
/// refusal is recorded and names it: a refused command leaves that one log
/// file in a home another host owns, and nothing else (ADR 0014, #441).
fn in_home(
    check: impl FnOnce(&Path) -> Result<(), Refusal>,
    command: impl FnOnce(&Path, &LogFile, Option<&str>) -> Result<u32, Error>,
) -> Result<u32, Error> {
    let home = home::canonical()?;
    let general = LogFile::general(&home)?;
    let filter = std::env::var("CLIMON2_LOG").ok();
    let dispatch = general
        .dispatch(filter.as_deref())
        .map_err(|error| Error::from(error).logged(general.path()))?;
    tracing::dispatcher::with_default(&dispatch, || {
        // Before anything but this command's own log touches the home.
        check(&home).map_err(|refusal| Error::new(125, refusal).logged(general.path()))?;
        command(&home, &general, filter.as_deref()).map_err(|error| error.logged(general.path()))
    })
}

/// `list`, which never needs a version's client.
fn list(home: &Path, json: bool) -> Result<u32, Error> {
    list::run(home, json).map(|()| 0).map_err(Error::from)
}

/// The install layout around this CLI: every sibling it starts, and every
/// client it execs, is found from it.
fn executable_layout() -> io::Result<ExecutableLayout> {
    home::executable_layout(VersionBinary::Cli)?.map_err(io::Error::other)
}
