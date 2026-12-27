//! The plugin process start on Unix (#2396; spec #2370 "Starting"; PLG-06,
//! WIRE-11 and WIRE-15's own-process cases): what a plugin is given, that
//! no call waits for it, and that a kill ends its whole group.
//! `plugin_process_linux.rs` holds what ends a plugin whose host is gone.
#![cfg(unix)]

#[path = "support/plugin_scripts.rs"]
mod scripts;

use climon2_platform::plugin_process::{self, MOST_READ, ONLY_ARGUMENT, Output};
use scripts::{DEAF, Folder, complained, ended, ready, said, said_to_the_end};
use std::{
    fs,
    io::{self, ErrorKind},
    os::fd::AsRawFd,
};

#[test]
fn a_plugin_gets_one_argument_and_the_folder_its_host_names_to_work_in() {
    let folder = Folder::new();
    let home = Folder::new();
    let plugin = folder.plugin("echo \"$# $1\"; pwd -P; echo \"$PATH\"; echo end");
    let mut process = plugin_process::start(&plugin, &home.path()).unwrap();
    let text = said(&mut process, |text| text.ends_with("end\n"));
    let path = std::env::var("PATH").unwrap();
    let expected = format!(
        "1 {ONLY_ARGUMENT}\n{}\n{path}\nend\n",
        home.path().display()
    );
    assert_eq!(text, expected);
    assert_eq!(ONLY_ARGUMENT, "serve");
}

#[test]
fn a_plugin_is_started_only_by_its_full_path() {
    let folder = Folder::new();
    // `sh` is on `PATH`, and is still no plugin.
    for name in ["sh", "./plugin", "plugins/plugin"] {
        let error = plugin_process::start(name.as_ref(), &folder.path()).err();
        let error = error.expect("a start by a partial path");
        assert_eq!(error.kind(), ErrorKind::InvalidInput, "{name}");
        assert_eq!(error.to_string(), "a plugin is started by its full path");
    }
}

#[test]
fn a_program_that_cannot_be_run_is_an_error() {
    let folder = Folder::new();
    let missing = folder.path().join("missing");
    let error = plugin_process::start(&missing, &folder.path())
        .err()
        .unwrap();
    assert_eq!(error.kind(), ErrorKind::NotFound);

    let plugin = folder.plugin("echo ready");
    scripts::mode(&plugin, 0o644);
    let error = plugin_process::start(&plugin, &folder.path())
        .err()
        .unwrap();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);

    scripts::mode(&plugin, 0o755);
    let error = plugin_process::start(&plugin, &missing).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::NotFound);
}

/// The host holds a descriptor that a program it starts would inherit. A
/// plugin does not get it: once the host has closed its own, nothing holds
/// the pipe open.
#[test]
fn a_plugin_inherits_none_of_its_hosts_descriptors() {
    let folder = Folder::new();
    let (mut reader, writer) = io::pipe().unwrap();
    // fcntl takes no pointers.
    unsafe {
        assert_eq!(libc::fcntl(writer.as_raw_fd(), libc::F_SETFD, 0), 0);
        let never_waits = libc::O_NONBLOCK;
        assert_eq!(
            libc::fcntl(reader.as_raw_fd(), libc::F_SETFL, never_waits),
            0
        );
    }
    let mut process = folder.start("echo ready; read line");
    ready(&mut process);
    drop(writer);
    let closed = climon2_fixtures::poll_for(|| ended(&mut reader).then_some(()));
    closed.expect("the plugin holds a descriptor of its host's");
}

#[test]
fn a_plugin_has_a_process_group_of_its_own() {
    let folder = Folder::new();
    let mut process = folder.start("ps -o pgid= -p $$; echo ready; read line");
    let text = said(&mut process, |text| text.ends_with("ready\n"));
    let group: i32 = text.lines().next().unwrap().trim().parse().unwrap();
    // getpgrp takes no arguments.
    assert_ne!(group, unsafe { libc::getpgrp() });
}

/// A kill ends the plugin and the process it started, and its output is
/// closed.
#[test]
fn a_kill_ends_the_plugins_whole_group() {
    let folder = Folder::new();
    let mut alive = folder.alive();
    let mut process = folder.start("exec 3>\"$0.alive\"; sleep 100000 & echo ready; wait");
    ready(&mut process);
    process.kill();
    alive.gone();
    assert_eq!(process.output(), Output::Closed);
    // Once more is nothing more.
    process.kill();
}

/// #2537: a plugin that exited left a process behind, which holds its
/// output. What the plugin wrote is still read to its last byte, and then
/// the output is closed, so its host ends what was left.
#[test]
fn issue2537_a_plugin_that_exited_is_gone_whatever_holds_its_output() {
    let folder = Folder::new();
    let mut alive = folder.alive();
    let body = "exec 3>\"$0.alive\"; sleep 100000 & echo first; echo last words";
    let mut process = folder.start(body);
    // The process it left does not read its input: once the plugin itself
    // has exited, nothing does.
    let gone = climon2_fixtures::poll_for(|| process.send(b"x").is_err().then_some(()));
    gone.expect("the plugin exits");
    assert_eq!(said_to_the_end(&mut process), b"first\nlast words\n");
    // It stays closed.
    assert_eq!(process.output(), Output::Closed);
    assert_eq!(process.left_running().unwrap(), 1);
    assert!(!alive.is_gone());
    process.kill();
    alive.gone();
    assert_eq!(process.output(), Output::Closed);
}

/// #2537: the process left behind goes on writing, which keeps the output
/// open no longer.
#[test]
fn issue2537_what_a_plugin_left_writing_does_not_keep_its_output_open() {
    let folder = Folder::new();
    let mut alive = folder.alive();
    let chatter = "while echo chatter; do :; done";
    let body = format!("exec 3>\"$0.alive\"; {{ {chatter}; }} & echo last words");
    let mut process = folder.start(&body);
    said(&mut process, |text| text.contains("last words\n"));
    let closed = climon2_fixtures::poll_for(|| (process.output() == Output::Closed).then_some(()));
    closed.expect("what the plugin left keeps its output open");
    assert_eq!(process.output(), Output::Closed);
    assert_eq!(process.left_running().unwrap(), 1);
    process.kill();
    alive.gone();
}

/// A plugin that closed its output and runs on has closed it: its host need
/// not wait for its exit.
#[test]
fn a_plugin_that_closes_its_output_has_closed_it_while_it_runs() {
    let folder = Folder::new();
    let mut process = folder.start("echo said; exec >&-; while read line; do :; done");
    assert_eq!(said_to_the_end(&mut process), b"said\n");
    // It still reads its input, so it runs.
    assert_eq!(process.send(b"a line\n").unwrap(), 7);
    process.close();
}

#[test]
fn dropping_a_plugin_kills_its_group() {
    let folder = Folder::new();
    let mut alive = folder.alive();
    let mut process = folder.start(DEAF);
    ready(&mut process);
    drop(process);
    alive.gone();
}

/// A plugin that reads nothing and writes nothing: every call comes back
/// at once, and a write hands over only what the pipe takes.
#[test]
fn no_call_waits_for_a_plugin_that_neither_reads_nor_writes() {
    let folder = Folder::new();
    let mut process = folder.start("exec sleep 100000");
    assert_eq!(process.output(), Output::Nothing);
    assert_eq!(process.diagnostics(), Output::Nothing);
    let megabyte = vec![b'x'; 1 << 20];
    let mut taken = Vec::new();
    while taken.last() != Some(&0) {
        taken.push(process.send(&megabyte).unwrap());
    }
    let total: usize = taken.iter().sum();
    assert!((1..megabyte.len()).contains(&total), "{taken:?}");
    assert_eq!(process.send(&megabyte).unwrap(), 0);
}

#[test]
fn input_reaches_the_plugin_and_closing_it_is_its_end_of_file() {
    let folder = Folder::new();
    let mut process = folder.start("cat; echo closed");
    assert_eq!(process.send(b"a line\n").unwrap(), 7);
    said(&mut process, |text| text == "a line\n");
    process.close();
    assert_eq!(said_to_the_end(&mut process), b"closed\n");
    let error = process.send(b"more\n").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::BrokenPipe);
}

#[test]
fn a_write_to_a_plugin_that_has_gone_is_an_error() {
    let folder = Folder::new();
    let mut process = folder.start("exit 0");
    assert_eq!(said_to_the_end(&mut process), b"");
    let error = process.send(b"a line\n").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::BrokenPipe);
}

#[test]
fn standard_error_is_a_pipe_of_its_own() {
    let folder = Folder::new();
    let mut process = folder.start("echo out; echo err >&2; read line");
    assert_eq!(said(&mut process, |text| text.ends_with('\n')), "out\n");
    let complaint = complained(&mut process, |text| text.ends_with('\n'));
    assert_eq!(complaint, "err\n");
    assert_eq!(process.diagnostics(), Output::Nothing);
}

/// However much a plugin has written, one look gives no more than the
/// bound, and the looks together give all of it. Both streams are looked
/// at in turn, as each gets more than a pipe holds and the plugin waits
/// while either is full.
#[test]
fn one_look_gives_at_most_the_bound() {
    let folder = Folder::new();
    let source = folder.path().join("much");
    fs::write(&source, vec![b'x'; 5 * MOST_READ / 2]).unwrap();
    let mut process = folder.start("cat much; cat much >&2");
    let mut looks = [Vec::new(), Vec::new()];
    let all = climon2_fixtures::poll_for(|| {
        let streams = [process.output(), process.diagnostics()];
        for (looks, seen) in looks.iter_mut().zip(&streams) {
            if let Output::Bytes(bytes) = seen {
                looks.push(bytes.len());
            }
        }
        (streams == [Output::Closed, Output::Closed]).then_some(())
    });
    all.expect("a stream of the plugin's stayed open");
    assert_eq!(MOST_READ, 32_768);
    for looks in looks {
        assert!(looks.iter().all(|&look| look <= MOST_READ), "{looks:?}");
        assert_eq!(looks.iter().sum::<usize>(), 5 * MOST_READ / 2);
    }
}

/// #2435: a start by hand gives the plugin no argument at all, and is
/// otherwise the start every plugin gets.
#[test]
fn a_plugin_started_by_hand_gets_no_argument() {
    let folder = Folder::new();
    let home = Folder::new();
    let plugin = folder.plugin("echo \"$#\"; pwd -P");
    let mut process = plugin_process::start_by_hand(&plugin, &home.path()).unwrap();
    let expected = format!("0\n{}\n", home.path().display());
    assert_eq!(said_to_the_end(&mut process), expected.as_bytes());
    let error = plugin_process::start_by_hand("sh".as_ref(), &home.path()).err();
    assert_eq!(error.unwrap().kind(), ErrorKind::InvalidInput);
}

/// #2435: only what the plugin started and left in its group is counted,
/// never the plugin or what guards it.
#[test]
fn what_a_plugin_left_running_is_counted() {
    let folder = Folder::new();
    let mut alone = folder.start("echo ready; read line");
    ready(&mut alone);
    assert_eq!(alone.left_running().unwrap(), 0);

    let mut process = folder.start("sleep 100000 & sleep 100000 & echo ready; read line");
    ready(&mut process);
    assert_eq!(process.left_running().unwrap(), 2);
    process.close();
    // The plugin itself goes, and what it started stays.
    let gone = climon2_fixtures::poll_for(|| process.send(b"x").is_err().then_some(()));
    gone.expect("the input is closed");
    assert_eq!(process.left_running().unwrap(), 2);
    process.kill();
    assert_eq!(process.left_running().unwrap(), 0);
}
