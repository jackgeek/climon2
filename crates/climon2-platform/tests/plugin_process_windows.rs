//! The plugin process start on Windows (#2441; spec #2370 "Windows"; WPLG-03
//! to WPLG-06 and WIRE-15's own-process cases): what a plugin is given,
//! that no call waits for it, that its job ends whole, and what ends it when
//! its host is gone.
//!
//! The plugin of these tests is this test program, copied as `plugin.exe`:
//! run under that name it is [`plugin::run`] and no test, which does what
//! the lines of its standard input say and keeps none of the plugin
//! contract. That holds however it is run, with `serve` or with nothing.
#![cfg(windows)]

#[path = "support/commanded_plugin.rs"]
mod plugin;

use climon2_platform::plugin_process::{
    self, ENDS_WITH_HOST, MOST_READ, ONLY_ARGUMENT, Output, Process,
};
use climon2_test_term::{fixture_args, give_up};
use std::{
    fs,
    io::{self, BufRead, BufReader, ErrorKind, Read},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, FALSE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0,
    },
    System::{
        Diagnostics::Debug::{GetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX},
        Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    },
};

struct Folder(tempfile::TempDir);

impl Folder {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn plugin(&self) -> PathBuf {
        let program = self.path().join("plugin.exe");
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        program
    }
}

/// A started plugin, and what it said that no test has asked for yet.
struct Started {
    process: Process,
    unheard: String,
    // Dropped after the process, which runs a file of it.
    _folder: Folder,
}

impl Started {
    fn new() -> Self {
        let folder = Folder::new();
        let process = plugin_process::start(&folder.plugin(), folder.path()).unwrap();
        Self::of(process, folder)
    }

    fn of(process: Process, folder: Folder) -> Self {
        Self {
            process,
            unheard: String::new(),
            _folder: folder,
        }
    }

    /// Tells the plugin to do `command`.
    fn tell(&mut self, command: &str) {
        let line = format!("{command}\n");
        assert_eq!(self.process.send(line.as_bytes()).unwrap(), line.len());
    }

    /// The next line the plugin says.
    fn hear(&mut self) -> String {
        give_up::wait_for("a line of the plugin's", || {
            if let Output::Bytes(bytes) = self.process.output() {
                self.unheard.push_str(std::str::from_utf8(&bytes).unwrap());
            }
            let (line, rest) = self.unheard.split_once('\n')?;
            let line = line.to_owned();
            self.unheard = rest.to_owned();
            Some(line)
        })
    }

    fn ask(&mut self, command: &str) -> String {
        self.tell(command);
        self.hear()
    }

    /// Has the plugin start a process, which stays until it is ended.
    fn child(&mut self, command: &str) -> Running {
        let number = self.ask(command);
        Running::new(number.parse().unwrap_or_else(|_| panic!("{number}")))
    }

    fn itself(&mut self) -> Running {
        Running::new(self.ask("number").parse().unwrap())
    }

    /// Everything the plugin says until its output closes.
    fn rest(&mut self) -> String {
        give_up::wait_for("the plugin's output to close", || {
            match self.process.output() {
                Output::Bytes(bytes) => {
                    self.unheard.push_str(std::str::from_utf8(&bytes).unwrap());
                    None
                }
                Output::Nothing => None,
                Output::Closed => Some(()),
            }
        });
        std::mem::take(&mut self.unheard)
    }
}

/// A process that ran when this was made, and so names no other.
struct Running(OwnedHandle);

impl Running {
    fn new(number: u32) -> Self {
        // Opening by PID has no preconditions.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, FALSE, number) };
        assert!(!handle.is_null(), "{}", io::Error::last_os_error());
        // A new handle nothing else owns.
        Self(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    fn gone(&self) -> bool {
        // The handle is open with SYNCHRONIZE.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) == WAIT_OBJECT_0 }
    }

    fn wait_until_gone(&self) {
        give_up::wait_for("a process to be gone", || self.gone().then_some(()));
    }
}

#[test]
fn a_plugin_gets_one_argument_and_the_folder_its_host_names_to_work_in() {
    let (folder, home) = (Folder::new(), Folder::new());
    // The form a climon2 home and its plugins' paths have on Windows.
    let [program, place] =
        [&folder.plugin(), home.path()].map(|path| fs::canonicalize(path).unwrap());
    let process = plugin_process::start(&program, &place).unwrap();
    let mut plugin = Started::of(process, folder);
    assert_eq!(plugin.ask("arguments"), format!("[{ONLY_ARGUMENT:?}]"));
    assert_eq!(ONLY_ARGUMENT, "serve");
    assert_eq!(plugin.ask("folder"), place.display().to_string());
    assert_eq!(plugin.ask("program"), program.display().to_string());
    let environment: Vec<_> = std::env::vars_os().collect();
    assert_eq!(plugin.ask("environment"), format!("{environment:?}"));
}

/// The path and the folder may hold what a command line splits at.
#[test]
fn a_plugin_is_started_from_a_path_with_spaces() {
    let folder = Folder::new();
    let place = folder.path().join("a b").join("c d");
    fs::create_dir_all(&place).unwrap();
    let program = place.join("plugin.exe");
    fs::copy(folder.plugin(), &program).unwrap();
    let process = plugin_process::start(&program, &place).unwrap();
    let mut plugin = Started::of(process, folder);
    assert_eq!(plugin.ask("arguments"), "[\"serve\"]");
    assert_eq!(plugin.ask("program"), program.display().to_string());
}

#[test]
fn a_plugin_started_by_hand_gets_no_argument() {
    let folder = Folder::new();
    let process = plugin_process::start_by_hand(&folder.plugin(), folder.path()).unwrap();
    let mut plugin = Started::of(process, folder);
    assert_eq!(plugin.ask("arguments"), "[]");
    let error = plugin_process::start_by_hand("cmd.exe".as_ref(), Path::new(r"C:\")).err();
    assert_eq!(error.unwrap().kind(), ErrorKind::InvalidInput);
}

#[test]
fn a_plugin_is_started_only_by_its_full_path() {
    let folder = Folder::new();
    // `cmd.exe` is on `PATH`, and is still no plugin.
    for name in ["cmd.exe", r".\plugin.exe", r"C:plugin.exe", r"\plugin.exe"] {
        let error = plugin_process::start(name.as_ref(), folder.path()).err();
        let error = error.expect("a start by a partial path");
        assert_eq!(error.kind(), ErrorKind::InvalidInput, "{name}");
        assert_eq!(error.to_string(), "a plugin is started by its full path");
    }
}

/// WPLG-01's file that Windows cannot run, among others.
#[test]
fn a_program_that_cannot_be_run_is_an_error() {
    let folder = Folder::new();
    let missing = folder.path().join("missing.exe");
    let error = plugin_process::start(&missing, folder.path()).err();
    assert_eq!(error.unwrap().kind(), ErrorKind::NotFound);

    let text = folder.path().join("text.exe");
    fs::write(&text, "no program").unwrap();
    assert!(plugin_process::start(&text, folder.path()).is_err());

    let plugin = folder.plugin();
    assert!(plugin_process::start(&plugin, &folder.path().join("missing")).is_err());
}

/// WPLG-04: the host holds a handle that any program it starts could
/// inherit. Neither the plugin nor what it starts has it: once the host
/// has closed its own, nothing holds the pipe open.
#[test]
fn a_plugin_inherits_none_of_its_hosts_handles() {
    let (mut reader, writer) = io::pipe().unwrap();
    inheritable(writer.as_raw_handle());
    let mut plugin = Started::new();
    let _child = plugin.child("child");
    drop(writer);
    // Returns at once unless a process of the plugin's holds the pipe: then
    // it would wait for as long as the plugin runs.
    let (told, closed) = std::sync::mpsc::channel();
    std::thread::spawn(move || told.send(reader.read(&mut [0]).unwrap()));
    let closed = give_up::wait_for("the pipe to close", || closed.try_recv().ok());
    assert_eq!(closed, 0);
}

fn inheritable(handle: RawHandle) {
    // The handle is open.
    let set = unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
    assert_ne!(set, 0);
}

/// WPLG-05: the plugin and a console child of it share a console that is
/// theirs alone and has no window. The host's own is not among it.
#[test]
fn a_plugin_has_a_console_of_its_own_with_no_window() {
    let mut plugin = Started::new();
    let itself = plugin.ask("number");
    assert_eq!(plugin.ask("window"), "none");
    assert_eq!(plugin.ask("console"), format!("[{itself}]"));
    let child = plugin.ask("child");
    let shared = give_up::wait_for("the child to join the console", || {
        let console = plugin.ask("console");
        (console != format!("[{itself}]")).then_some(console)
    });
    assert!(
        [
            format!("[{itself}, {child}]"),
            format!("[{child}, {itself}]")
        ]
        .contains(&shared)
    );
}

/// Neither a missing library nor a crash of the plugin's shows a box of the
/// system's, and the host's own error mode is as it was.
#[test]
fn a_plugin_shows_no_error_box() {
    // The call takes nothing.
    let own = unsafe { GetErrorMode() };
    let mut plugin = Started::new();
    let quiet = SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX;
    assert_eq!(plugin.ask("errors"), (own | quiet).to_string());
}

/// WPLG-03: what the plugin starts is in its job, asked to or not, and
/// nothing may leave it.
#[test]
fn nothing_breaks_away_from_a_plugins_job() {
    let mut plugin = Started::new();
    let refused = format!("refused {ERROR_ACCESS_DENIED}");
    assert_eq!(plugin.ask("child-away"), refused);
}

/// WPLG-03: each start has a job of its own: the end of one leaves the
/// other running.
#[test]
fn a_kill_ends_the_plugins_whole_job_and_no_other() {
    let mut plugin = Started::new();
    let mut other = Started::new();
    let processes = [
        plugin.itself(),
        plugin.child("child"),
        plugin.child("child"),
    ];
    let others = [other.itself(), other.child("child")];
    plugin.process.kill();
    // The kill waits for the plugin's own process.
    assert!(processes[0].gone());
    processes.iter().for_each(Running::wait_until_gone);
    // Once more is nothing more.
    plugin.process.kill();
    assert!(!others.iter().any(Running::gone));
    assert_eq!(other.ask("arguments"), "[\"serve\"]");
}

/// A plugin that exited left a process behind, which holds its output and
/// goes on writing. The output closes all the same once what the plugin
/// itself wrote is read, so its host ends the job.
#[test]
fn a_plugin_that_exited_is_gone_whatever_it_left_behind() {
    let mut plugin = Started::new();
    let itself = plugin.itself();
    let child = plugin.child("chatty-child");
    plugin.tell("last-words");
    itself.wait_until_gone();
    let rest = plugin.rest();
    assert!(rest.contains("last words\n"), "{rest}");
    // It stays closed.
    assert_eq!(plugin.process.output(), Output::Closed);
    assert!(!child.gone());
    assert_eq!(plugin.process.left_running().unwrap(), 1);
    plugin.process.kill();
    child.wait_until_gone();
}

#[test]
fn dropping_a_plugin_kills_its_job() {
    let mut plugin = Started::new();
    let processes = [plugin.itself(), plugin.child("child")];
    drop(plugin);
    assert!(processes[0].gone());
    processes[1].wait_until_gone();
}

/// #2435: only what the plugin started is counted, never the plugin, or the
/// console the system runs for it.
#[test]
fn what_a_plugin_left_running_is_counted() {
    let mut plugin = Started::new();
    plugin.itself();
    assert_eq!(plugin.process.left_running().unwrap(), 0);
    let children = [plugin.child("child"), plugin.child("child")];
    assert_eq!(plugin.process.left_running().unwrap(), 2);
    plugin.process.close();
    plugin.rest();
    assert_eq!(plugin.process.left_running().unwrap(), 2);
    assert!(!children.iter().any(Running::gone));
}

/// A plugin that reads nothing and writes nothing: every call comes back
/// at once, and a write hands over only what the pipe takes.
#[test]
fn no_call_waits_for_a_plugin_that_neither_reads_nor_writes() {
    let mut plugin = Started::new();
    assert_eq!(plugin.ask("deaf"), "deaf");
    let process = &mut plugin.process;
    assert_eq!(process.output(), Output::Nothing);
    assert_eq!(process.diagnostics(), Output::Nothing);
    let megabyte = vec![b'x'; 1 << 20];
    let mut taken = Vec::new();
    while taken.last() != Some(&0) {
        taken.push(process.send(&megabyte).unwrap());
    }
    let total: usize = taken.iter().sum();
    assert!((1..megabyte.len()).contains(&total), "{taken:?}");
    // An empty pipe takes all it has room for at once, not a piece of it.
    assert_eq!(taken[0], total, "{taken:?}");
    assert_eq!(process.send(&megabyte).unwrap(), 0);
}

/// Much more than a pipe holds arrives whole and in order, as the plugin
/// reads it.
#[test]
fn a_long_line_reaches_the_plugin_whole() {
    let mut plugin = Started::new();
    let line: String = (0..60_000).map(|number| format!("{number},")).collect();
    let mut left = format!("length {line}\n").into_bytes();
    give_up::wait_for("the plugin to take the line", || {
        let taken = plugin.process.send(&left).unwrap();
        left.drain(..taken);
        left.is_empty().then_some(())
    });
    let sum: u64 = line.bytes().map(u64::from).sum();
    assert_eq!(plugin.hear(), format!("{} {sum}", line.len()));
}

/// The host's lines arrive as they were written, and closing the input is
/// the plugin's end of file.
#[test]
fn input_reaches_the_plugin_and_closing_it_is_its_end_of_file() {
    let mut plugin = Started::new();
    assert_eq!(plugin.ask("echo a line"), "\"echo a line\\n\"");
    plugin.process.close();
    assert_eq!(plugin.rest(), "closed\n");
    let error = plugin.process.send(b"more\n").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::BrokenPipe);
}

#[test]
fn a_write_to_a_plugin_that_has_gone_is_an_error() {
    let mut plugin = Started::new();
    plugin.tell("last-words");
    assert_eq!(plugin.rest(), "last words\n");
    let error = plugin.process.send(b"a line\n").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::BrokenPipe);
}

#[test]
fn standard_error_is_a_pipe_of_its_own() {
    let mut plugin = Started::new();
    assert_eq!(plugin.ask("complain"), "complained");
    let complaint = give_up::wait_for("the complaint", || match plugin.process.diagnostics() {
        Output::Bytes(bytes) => Some(bytes),
        _ => None,
    });
    assert_eq!(complaint, b"a complaint\n");
    assert_eq!(plugin.process.diagnostics(), Output::Nothing);
}

/// However much a plugin has written, one look gives no more than the
/// bound, and the looks together give all of it. Both streams are looked
/// at in turn, as each gets more than a pipe holds and the plugin waits
/// while either is full.
#[test]
fn one_look_gives_at_most_the_bound() {
    let mut plugin = Started::new();
    plugin.tell("much");
    let process = &mut plugin.process;
    let mut looks = [Vec::new(), Vec::new()];
    give_up::wait_for("both streams to close", || {
        let streams = [process.output(), process.diagnostics()];
        for (looks, seen) in looks.iter_mut().zip(&streams) {
            if let Output::Bytes(bytes) = seen {
                looks.push(bytes.len());
            }
        }
        (streams == [Output::Closed, Output::Closed]).then_some(())
    });
    assert_eq!(MOST_READ, 32_768);
    for looks in looks {
        assert!(looks.iter().all(|&look| look <= MOST_READ), "{looks:?}");
        assert_eq!(looks.iter().sum::<usize>(), plugin::MUCH);
    }
}

/// Names, to the host this test program runs as, the plugin it starts.
const PLUGIN: &str = "CLIMON2_TEST_PLUGIN_HOST";

/// The host of the test below, and nothing when run as a test: it starts
/// the plugin it is told to and a child of the plugin's, says their
/// numbers, and stays until its standard input closes. Then it exits
/// without a word to the plugin.
#[test]
#[ignore = "the tests of this file run it as their host"]
fn a_host_of_one_plugin() {
    let Some(program) = std::env::var_os(PLUGIN).map(PathBuf::from) else {
        return;
    };
    let home = program.parent().unwrap();
    let process = plugin_process::start(&program, home).unwrap();
    let mut plugin = Started::of(process, Folder::new());
    let numbers = [plugin.ask("number"), plugin.ask("child")];
    assert_eq!(plugin.ask("deaf"), "deaf");
    println!("\nstarted {} {}", numbers[0], numbers[1]);
    let _ = io::stdin().read(&mut [0]);
    std::process::exit(0);
}

/// The host, its plugin and the plugin's child, all running. Neither of
/// the last two reads its input or ends by itself.
fn hosted(folder: &Folder) -> (Child, [Running; 2]) {
    let mut host = Command::new(std::env::current_exe().unwrap())
        .args(fixture_args("a_host_of_one_plugin"))
        .env(PLUGIN, folder.plugin())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let lines = BufReader::new(host.stdout.take().unwrap()).lines();
    let mut lines = lines.map(Result::unwrap);
    let numbers = lines
        .find_map(|line| Some(line.strip_prefix("started ")?.to_owned()))
        .expect("the host ended");
    let mut numbers = numbers.split(' ').map(|number| number.parse().unwrap());
    let running = [(); 2].map(|()| Running::new(numbers.next().unwrap()));
    (host, running)
}

/// WIRE-15 and WPLG-03: a plugin that ignores its input closing, and its
/// child, end with their host, by an exit and by `TerminateProcess`.
#[test]
fn a_plugin_ends_with_its_host_however_the_host_goes() {
    const { assert!(ENDS_WITH_HOST) };
    for killed in [false, true] {
        let folder = Folder::new();
        let (mut host, running) = hosted(&folder);
        assert!(!running.iter().any(Running::gone));
        if killed {
            host.kill().unwrap();
        } else {
            drop(host.stdin.take());
        }
        host.wait().unwrap();
        running.iter().for_each(Running::wait_until_gone);
    }
}
