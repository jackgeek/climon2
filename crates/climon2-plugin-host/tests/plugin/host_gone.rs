//! WIRE-15, and the misplaced files of PLG-01: a host as a process of its
//! own, which the test ends, or which has a `PATH` and a working
//! directory of its own. The host is this test program run again.
use crate::{
    support::{Kept, PORT, Scenario},
    system,
};
use climon2_core::plugin::PluginName;
use climon2_platform::plugin_process::ENDS_WITH_HOST;
use climon2_plugin_host::{Places, Plugin, Programs, Serving, Snapshot, State};
use climon2_plugin_stand_in::{Behaviour, EVERYTHING, Stop, wait_for};
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    time::Duration,
};

/// Names, to the host this test program runs as, its version folder, its
/// home and the plugins it starts, with a tab between each two.
const HOSTS: &str = "CLIMON2_TEST_PLUGIN_HOST";

/// Set for a host that exits when its standard input closes, without a
/// word to its plugins.
const EXITS: &str = "CLIMON2_TEST_PLUGIN_HOST_EXITS";

/// Set for a host that starts its plugins at the hub end, and not for the
/// web role.
pub const HUB: &str = "CLIMON2_TEST_PLUGIN_HOST_HUB";

/// The host of the tests below, and nothing when run as a test. When it is
/// told to by a line on its standard input, it starts
/// each plugin it is told to, takes turns until each is loaded or not,
/// says which with the host's sentence, then `ready`, and stays.
#[test]
#[ignore = "the tests of this file run it as their host"]
fn a_host_of_plugins() {
    let Ok(told) = env::var(HOSTS) else {
        return;
    };
    std::io::stdin().read_line(&mut String::new()).unwrap();
    let mut told = told.split('\t');
    let [version, home] = [told.next(), told.next()].map(|folder| PathBuf::from(folder.unwrap()));
    let layout = climon2_core::layout::HomeLayout::at(&home).unwrap();
    let places = Places::new(&version, &layout);
    let snapshot = Snapshot::take(&layout);
    let now = Duration::from_millis(345_600_012);
    let mut kept = Vec::new();
    for name in told {
        let launch = Programs::new(&layout);
        let serving = match env::var_os(HUB) {
            Some(_) => Serving::Hub,
            None => Serving::Web { port: PORT },
        };
        let name = PluginName::parse(name).unwrap();
        let mut plugin = Plugin::start(launch, &places, &snapshot, name.clone(), serving, now);
        let standing = wait_for("the plugin to be loaded or not", || {
            plugin.turn(now);
            settled(&mut plugin)
        });
        println!("{name}: {standing}");
        kept.push(plugin);
    }
    println!("ready");
    std::io::stdout().flush().unwrap();
    if env::var_os(EXITS).is_some() {
        let _ = std::io::stdin().read(&mut [0]);
        std::process::exit(0);
    }
    loop {
        std::thread::park();
    }
}

/// `loaded`, or the host's sentence for a plugin that is not, once it is
/// one or the other.
fn settled(plugin: &mut Kept) -> Option<String> {
    if plugin.finished() {
        return Some(crate::support::sentence(plugin));
    }
    let host = plugin.host()?;
    matches!(host.state(), State::Loaded(_)).then(|| "loaded".to_owned())
}

/// A host of the scenario's home, killed when the test ends however it
/// ends.
pub struct Host {
    child: Child,
    /// Held open, so that nothing the host writes fails.
    _output: BufReader<ChildStdout>,
    /// What it said of each plugin, in order.
    pub said: Vec<String>,
}

impl Host {
    /// This test program again, told to be a host that starts `names`.
    pub fn command(scenario: &Scenario, names: &[&str]) -> Command {
        let mut told = vec![scenario.version(), scenario.home()];
        told.extend(names.iter().map(PathBuf::from));
        let told: Vec<&str> = told.iter().map(|part| part.to_str().unwrap()).collect();
        let mut command = Command::new(env::current_exe().unwrap());
        command
            .args(["--exact", "host_gone::a_host_of_plugins", "--ignored"])
            .arg("--nocapture")
            .env(HOSTS, told.join("\t"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        command
    }

    /// Starts it, and returns once it has said how each plugin stands.
    pub fn start(command: Command) -> Self {
        Self::start_held(command, |_| {})
    }

    /// The same, with `first` done to the host's process before it starts
    /// any plugin.
    pub fn start_held(mut command: Command, first: impl FnOnce(&Child)) -> Self {
        let mut child = command.spawn().unwrap();
        first(&child);
        child.stdin.as_mut().unwrap().write_all(b"\n").unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut said = Vec::new();
        loop {
            let mut line = String::new();
            assert_ne!(output.read_line(&mut line).unwrap(), 0, "the host ended");
            match line.trim_end() {
                "ready" => break,
                line if line.contains(": ") => said.push(line.to_owned()),
                _ => {}
            }
        }
        Self {
            child,
            _output: output,
            said,
        }
    }

    /// Lets a host that waits for its standard input to close exit, and
    /// waits for that.
    fn exit(&mut self) {
        drop(self.child.stdin.take());
        assert!(self.child.wait().unwrap().success());
    }

    /// Ends it by a kill that cannot be caught.
    pub fn kill(&self) {
        system::kill(&self.child);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How a host comes to its end.
#[derive(Clone, Copy, Debug)]
enum End {
    /// It exits, with its plugins running and never stopped.
    Exit,
    /// A signal it does not handle.
    Signal,
    /// A kill that cannot be caught.
    Kill,
}

/// A host that runs `foo`, doing `behaviour` with a child of its own,
/// comes to `end`. The plugin and its child are gone afterwards.
fn everything_ends(behaviour: Behaviour, end: End) {
    let scenario = Scenario::installed();
    scenario.stand_in.next(behaviour.with_child());
    let mut command = Host::command(&scenario, &["foo"]);
    if matches!(end, End::Exit) {
        command.env(EXITS, "1");
    }
    let mut host = Host::start(command);
    assert_eq!(host.said, ["foo: loaded"]);
    let run = scenario.stand_in.wait_for_run(1);
    let child = run.wait_for_child();
    match end {
        End::Exit => host.exit(),
        End::Signal => system::terminate(&host.child),
        End::Kill => host.kill(),
    }
    run.wait_until_gone();
    child.wait_until_gone();
}

/// The obedient plugin sees its standard input end, stops its child and
/// exits, however its host went.
#[test]
fn wire_15_a_plugin_that_obeys_its_input_closing_ends_with_its_host() {
    for end in [End::Exit, End::Signal, End::Kill] {
        everything_ends(Behaviour::exact(), end);
    }
}

/// The plugin that ignores its input closing, and its child, are gone
/// too, where the system ends a plugin's group or job with its host: Linux
/// and Windows. On macOS that is a known limit, and is not asserted.
#[test]
fn wire_15_a_plugin_that_ignores_its_input_ends_with_its_host_where_the_system_sees_to_it() {
    if !ENDS_WITH_HOST {
        return;
    }
    for end in [End::Exit, End::Signal, End::Kill] {
        everything_ends(Behaviour::exact().stop(Stop::Ignores), end);
    }
}

/// A file with a plugin's name is run only from the one place its name
/// has. The host's `PATH`, its working directory, the home's `plugins`
/// folder for a reserved name and the version folder for any other name
/// each hold a program that would say so if it were ever run.
#[test]
fn plg_01_no_misplaced_file_is_ever_started() {
    let scenario = Scenario::installed();
    let stand_in = &scenario.stand_in;
    stand_in.install(&scenario.plugins(), "tailscale", EVERYTHING);
    stand_in.install(&scenario.version(), "x", EVERYTHING);
    let elsewhere = scenario.elsewhere();
    stand_in.install(&elsewhere, "y", EVERYTHING);

    let mut command = Host::command(&scenario, &["tailscale", "x", "y", "foo"]);
    let mut path = vec![elsewhere.clone()];
    path.extend(env::split_paths(&env::var_os("PATH").unwrap()));
    command
        .env("PATH", env::join_paths(path).unwrap())
        .current_dir(&elsewhere)
        .env(EXITS, "1");
    let mut host = Host::start(command);
    host.exit();
    let said = [
        "tailscale: not installed",
        "x: not installed",
        "y: not installed",
        "foo: loaded",
    ];
    assert_eq!(host.said, said);

    // The one run is the control: `foo`, from the home's `plugins` folder.
    let runs = stand_in.runs();
    let programs: Vec<PathBuf> = runs.iter().map(|run| run.started().program).collect();
    let program = format!("climon2-transport-foo{}", env::consts::EXE_SUFFIX);
    assert_eq!(programs, [scenario.plugins().join(program)]);
    runs[0].wait_until_gone();
}
