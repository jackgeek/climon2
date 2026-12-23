//! #1748: a quality job sweeps its workspace's `target` before and after each gate with
//! `tools/test-mutation.py sweep`. A cancelled gate's runner killed the processes it had
//! listed, one at a time, while a test process kept forking: the children it forked after
//! the listing, a thousand of them, outlived the job by hours, re-parented to PID 1. The
//! sweep must end every process whose executable lies in the folders it is given, orphans
//! included, however many a live parent forks meanwhile.
#![cfg(unix)]

#[path = "../../crates/climon2-test-term/src/give_up.rs"]
mod give_up;

use give_up::wait_for;
use std::{
    env, fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
};

/// Set for the stand-in test process: `launch` starts the forking one and exits at once,
/// so it is an orphan; `fork` forks until it is killed.
const STAND_IN: &str = "LEFTOVER_SWEEP_STAND_IN";

/// What the forking stand-in writes once its first children are forked.
const FORKING: &str = "forking";

/// How many children the forking stand-in keeps.
const LIVE: usize = 20;

/// Not a test: the stand-in test process, a copy of this binary in the swept folder.
#[test]
#[ignore = "the stand-in test process that the test below starts"]
fn stand_in_test_process() {
    match env::var(STAND_IN).as_deref() {
        Ok("launch") => {
            // Not waited for: the launcher exits at once, leaving it an orphan.
            #[allow(clippy::zombie_processes)]
            Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "stand_in_test_process",
                    "--ignored",
                    "--nocapture",
                ])
                .env(STAND_IN, "fork")
                .spawn()
                .unwrap();
        }
        Ok("fork") => fork_forever(),
        _ => {}
    }
}

/// Keeps [`LIVE`] children, each forked without exec and waiting forever, as a test's
/// forker does, and forks another for each that is killed.
fn fork_forever() {
    let mut live = 0;
    loop {
        if live == LIVE {
            // SAFETY: waits for any child, all of them this process's own.
            unsafe { libc::waitpid(-1, std::ptr::null_mut(), 0) };
            live -= 1;
        }
        climon2_platform::process::unix::before_fork();
        // SAFETY: the child only waits for signals, async-signal-safe.
        match unsafe { libc::fork() } {
            0 => loop {
                unsafe { libc::pause() };
            },
            -1 => panic!("fork: {}", std::io::Error::last_os_error()),
            _ => live += 1,
        }
        if live == LIVE {
            println!("{FORKING}");
        }
    }
}

fn python() -> PathBuf {
    env::var_os("CLIMON2_QUALITY_PYTHON")
        .unwrap_or_else(|| "python3".into())
        .into()
}

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tools/test-mutation.py")
}

/// A process the test started, killed when the test ends however it ends.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn issue1748_the_sweep_ends_orphans_in_its_folder_while_their_parent_forks() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("target");
    fs::create_dir(&target).unwrap();
    let stand_in = target.join("upgrade-stand-in");
    fs::copy(env::current_exe().unwrap(), &stand_in).unwrap();

    let mut launcher = Started(
        Command::new(&stand_in)
            .args([
                "--exact",
                "stand_in_test_process",
                "--ignored",
                "--nocapture",
            ])
            .env(STAND_IN, "launch")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    // The forking stand-in and every child it forks hold the launcher's output: it ends
    // only once the last of them has. The launcher's libtest writes its own line there in
    // pieces, so FORKING may come in the middle of one.
    let mut output = BufReader::new(launcher.0.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains(FORKING) {
        line.clear();
        assert_ne!(
            output.read_line(&mut line).unwrap(),
            0,
            "the stand-in ended"
        );
    }
    let (ended, end) = mpsc::channel();
    thread::spawn(move || {
        let _ = output.read_to_end(&mut Vec::new());
        let _ = ended.send(());
    });
    assert!(launcher.0.wait().unwrap().success());

    let mut sweep = Started(
        Command::new(python())
            .arg(script())
            .arg("sweep")
            .arg(&target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let status = wait_for("the sweep's end", || sweep.0.try_wait().unwrap());
    assert!(
        status.success(),
        "the sweep left processes behind: {status}"
    );

    wait_for("every process in the swept folder to end", || {
        end.try_recv().ok()
    });
}
