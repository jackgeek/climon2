//! Concurrent PTY allocation through `openpty`. Windows has no PTY: its
//! consoles are ConPTY, tested with the terminal.
#![cfg(unix)]
use climon2_platform::pty;
use std::{
    env,
    io::{self, Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
};

const CHILD: &str = "CLIMON2_PTY_ALLOCATION_CHILD";
const PROCESSES: usize = 32;
/// What a child writes once its pair is open.
const OPENED: &[u8] = b"PAIR-OPENED\n";

/// A child: waits for the parent's go, opens a pair under the lock, says so,
/// and holds the pair until the parent closes its input.
fn allocate_and_hold() {
    let mut input = io::stdin().lock();
    input.read_exact(&mut [0u8]).unwrap();
    let (mut master, mut slave) = (-1, -1);
    let result = {
        let _allocation = pty::allocation().unwrap();
        // The pointers refer to live locals; no name, termios or size is requested.
        unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        }
    };
    assert_eq!(result, 0, "openpty: {}", std::io::Error::last_os_error());
    // Written past the harness's capture, straight to the parent.
    let mut output = io::stdout().lock();
    output.write_all(OPENED).unwrap();
    output.flush().unwrap();
    input.read_to_end(&mut Vec::new()).unwrap();
    // Both descriptors were returned by the successful openpty above.
    unsafe {
        libc::close(master);
        libc::close(slave);
    }
}

/// Reads `output` until a child says its pair is open or its output ends;
/// what was read.
fn until_opened(output: &mut ChildStdout) -> Vec<u8> {
    let mut read = Vec::new();
    let mut byte = [0u8];
    while !read.ends_with(OPENED) && output.read(&mut byte).unwrap() == 1 {
        read.push(byte[0]);
    }
    read
}

/// Whether a child succeeded, and all it printed once it ended: `first`,
/// read before, then the rest of its output.
fn finished(mut child: Child, first: Vec<u8>) -> (bool, String) {
    let mut text = first;
    let mut output = child.stdout.take().unwrap();
    output.read_to_end(&mut text).unwrap();
    let status = child.wait().unwrap();
    (
        status.success(),
        String::from_utf8_lossy(&text).into_owned(),
    )
}

/// #21.5/#38: concurrent climon2 processes never collide in Darwin PTY
/// allocation. Every child starts on the parent's go, and holds its pair
/// open until every child has opened one.
#[test]
fn concurrent_processes_allocate_ptys_without_kernel_races() {
    if env::var_os(CHILD).is_some() {
        allocate_and_hold();
        return;
    }
    let mut children: Vec<_> = (0..PROCESSES)
        .map(|_| {
            Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "concurrent_processes_allocate_ptys_without_kernel_races",
                ])
                .env(CHILD, "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    for child in &mut children {
        child.stdin.as_mut().unwrap().write_all(b"g").unwrap();
    }
    let first: Vec<_> = children
        .iter_mut()
        .map(|child| until_opened(child.stdout.as_mut().unwrap()))
        .collect();
    for child in &mut children {
        drop(child.stdin.take());
    }
    let failures: Vec<_> = children
        .into_iter()
        .zip(first)
        .map(|(child, first)| finished(child, first))
        .filter(|(success, _)| !success)
        .map(|(_, text)| {
            text.lines()
                .find(|line| line.contains("openpty"))
                .unwrap_or(&text)
                .to_owned()
        })
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// #311: a master read failing with EIO, the command's side gone, is the
/// end of the output; one that would block is not.
#[test]
fn only_a_lost_terminal_ends_the_output() {
    assert!(pty::output_ended(&io::Error::from_raw_os_error(libc::EIO)));
    assert!(!pty::output_ended(&io::ErrorKind::WouldBlock.into()));
}
