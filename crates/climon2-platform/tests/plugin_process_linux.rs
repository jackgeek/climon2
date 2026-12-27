//! What ends a plugin on Linux when its host is gone (#2396; WIRE-15): the
//! guard, which ends the plugin's whole group however the host went. Each
//! test here runs this test program again as a host that starts a plugin,
//! and ends that host.
#![cfg(target_os = "linux")]

#[path = "support/plugin_scripts.rs"]
mod scripts;

use climon2_platform::plugin_process::{self, ENDS_WITH_HOST};
use scripts::{DEAF, Folder, ready, said_to_the_end};
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

/// Names, to the host this test program runs as, the plugin it starts.
const PLUGIN: &str = "CLIMON2_TEST_PLUGIN_HOST";

/// Names what else that host does: one of the words below.
const DOES: &str = "CLIMON2_TEST_PLUGIN_HOST_DOES";

/// The host closes its standard input before it starts the plugin.
const NO_INPUT: &str = "no-input";

/// The host closes its standard input, output and error once the plugin
/// runs.
const NO_STREAMS: &str = "no-streams";

/// The host exits once the plugin runs, without a word to it.
const EXITS: &str = "exits";

/// The host of the tests below, and nothing when run as a test: it starts
/// the plugin it is told to, says `ready` when the plugin has, and stays.
#[test]
#[ignore = "the tests of this file run it as their host"]
fn a_host_of_one_plugin() {
    let Some(plugin) = env::var_os(PLUGIN).map(PathBuf::from) else {
        return;
    };
    let does = env::var(DOES).unwrap();
    if does == NO_INPUT {
        // Descriptor 0 is this process's own and is used no more.
        drop(unsafe { OwnedFd::from_raw_fd(0) });
    }
    let mut process = plugin_process::start(&plugin, plugin.parent().unwrap()).unwrap();
    ready(&mut process);
    println!("ready");
    std::io::stdout().flush().unwrap();
    if does == EXITS {
        std::process::exit(0);
    }
    if does == NO_STREAMS {
        // Descriptors 0 to 2 are this process's own and are used no more.
        drop(unsafe { [0, 1, 2].map(|stream| OwnedFd::from_raw_fd(stream)) });
    }
    loop {
        std::thread::park();
    }
}

/// The guard leads the group, so a plugin can leave it for a session of its
/// own. A kill still ends it, and does not wait for ever.
#[test]
fn a_kill_ends_a_plugin_that_left_its_group() {
    let folder = Folder::new();
    let mut process = folder.start("exec setsid sh -c 'echo ready; exec sleep 100000'");
    ready(&mut process);
    process.kill();
    said_to_the_end(&mut process);
}

/// A host that runs the plugin `body`, killed when the test ends however
/// it ends.
struct Host {
    child: Child,
    output: BufReader<ChildStdout>,
}

impl Host {
    /// Starts it, and returns once its plugin runs.
    fn start(folder: &Folder, body: &str, does: &str) -> Self {
        let mut child = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "a_host_of_one_plugin",
                "--ignored",
                "--nocapture",
            ])
            .env(PLUGIN, folder.plugin(body))
            .env(DOES, does)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        while line != "ready\n" {
            line.clear();
            assert_ne!(output.read_line(&mut line).unwrap(), 0, "the host ended");
        }
        Self { child, output }
    }

    fn signal(&self, signal: libc::c_int) {
        let pid = self.child.id().cast_signed();
        // kill takes no pointers, and the host is not waited for yet.
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Whether no process can read what is written to `pipe` any more.
fn unread(pipe: &ChildStdin) -> bool {
    let mut look = libc::pollfd {
        fd: pipe.as_raw_fd(),
        events: 0,
        revents: 0,
    };
    // poll writes to the one entry it is given, and does not wait.
    unsafe { libc::poll(&raw mut look, 1, 0) };
    look.revents & libc::POLLERR != 0
}

#[test]
fn linux_ends_a_plugin_with_its_host() {
    const { assert!(ENDS_WITH_HOST) };
}

/// A kill that cannot be caught: the plugin that ignores its input, and
/// its child, are gone.
#[test]
fn a_killed_hosts_plugin_and_its_child_are_gone() {
    let folder = Folder::new();
    let mut alive = folder.alive();
    let host = Host::start(&folder, DEAF, "");
    host.signal(libc::SIGKILL);
    alive.gone();
}

#[test]
fn a_host_ended_by_a_signal_takes_its_plugins_group_with_it() {
    let folder = Folder::new();
    let mut alive = folder.alive();
    let host = Host::start(&folder, DEAF, "");
    host.signal(libc::SIGTERM);
    alive.gone();
}

/// The host exits with the plugin running and never stopped.
#[test]
fn a_host_that_exits_takes_its_plugins_group_with_it() {
    let folder = Folder::new();
    let mut alive = folder.alive();
    let mut host = Host::start(&folder, DEAF, EXITS);
    assert!(host.child.wait().unwrap().success());
    alive.gone();
}

/// A host with no standard input has a guard all the same.
#[test]
fn a_host_without_standard_input_takes_its_plugins_group_with_it() {
    let folder = Folder::new();
    let mut alive = folder.alive();
    let host = Host::start(&folder, DEAF, NO_INPUT);
    host.signal(libc::SIGKILL);
    alive.gone();
}

/// What the host closes is closed: the guard, a copy of the host, keeps
/// none of the host's descriptors open. Here the host closes its standard
/// streams while it and its plugin run: the test reads the output's end, and
/// nothing is left that reads the input.
#[test]
fn the_guard_holds_nothing_of_its_hosts_open() {
    let folder = Folder::new();
    let mut alive = folder.alive();
    let mut host = Host::start(&folder, DEAF, NO_STREAMS);
    let mut rest = Vec::new();
    host.output.read_to_end(&mut rest).unwrap();
    let input = host.child.stdin.take().unwrap();
    let unread = climon2_fixtures::poll_for(|| unread(&input).then_some(()));
    unread.expect("the guard holds its host's standard input");
    host.signal(libc::SIGKILL);
    alive.gone();
}

/// A plugin signals its own group, as one that tidies up may. The guard
/// takes no signal, so it still ends the group when the host is gone.
#[test]
fn a_signal_to_the_plugins_group_does_not_end_the_guard() {
    let folder = Folder::new();
    let mut alive = folder.alive();
    let body = format!("trap '' TERM; kill -TERM 0; {DEAF}");
    let host = Host::start(&folder, &body, "");
    host.signal(libc::SIGKILL);
    alive.gone();
}
