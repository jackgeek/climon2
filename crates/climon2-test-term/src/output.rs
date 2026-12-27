//! Running a test's command to its end, on every platform.
use crate::give_up;
use std::{
    io::Read,
    process::{ExitStatus, Output, Stdio},
    thread,
};

/// Runs `command` with null stdin and collects its output once it exits. A
/// command still running at the give-up limit, which only ends a hung test,
/// is killed and reaped, and the test fails with a message naming its
/// process ID.
pub fn output(command: &mut std::process::Command) -> Output {
    finished(command, |exited| give_up::poll_for(exited))
}

/// [`output`] of a whole run elsewhere, such as a test run again in a
/// process of its own: that run's own waits give up first
/// ([`give_up::poll_for_run`]).
pub fn output_of_run(command: &mut std::process::Command) -> Output {
    finished(command, |exited| give_up::poll_for_run(exited))
}

/// [`output`], waiting for the child's exit as `wait` does: it polls
/// `exited` and gives the status, or `None` once it gives up.
fn finished(
    command: &mut std::process::Command,
    wait: impl FnOnce(&mut dyn FnMut() -> Option<ExitStatus>) -> Option<ExitStatus>,
) -> Output {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("spawn {command:?}: {error}"));
    let stdout = drain(child.stdout.take().expect("piped stdout"));
    let stderr = drain(child.stderr.take().expect("piped stderr"));
    let Some(status) = wait(&mut || child.try_wait().expect("poll child")) else {
        let _ = child.kill();
        let _ = child.wait();
        panic!(
            "{command:?} (pid {}) did not exit before the give-up limit; killed and reaped",
            child.id()
        );
    };
    Output {
        status,
        stdout: stdout.join().expect("stdout reader"),
        stderr: stderr.join().expect("stderr reader"),
    }
}

fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).expect("read child output");
        bytes
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn a_command_that_exits_gives_its_status_and_output() {
        for run in [output, output_of_run] {
            let mut echo = Command::new("sh");
            echo.args(["-c", "echo out; echo err >&2; exit 3"]);
            let output = run(&mut echo);
            assert_eq!(output.status.code(), Some(3));
            assert_eq!(
                (&output.stdout[..], &output.stderr[..]),
                (&b"out\n"[..], &b"err\n"[..])
            );
        }
    }

    /// #75 bounded waits: a command still running when its wait gives up is
    /// killed and reaped, and the waiting test fails instead of hanging.
    #[test]
    fn a_command_still_running_when_its_wait_gives_up_is_killed_and_reaped() {
        let mut sleeper = Command::new("sleep");
        sleeper.arg("600");
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            finished(&mut sleeper, |exited| exited())
        }))
        .unwrap_err();
        let message = failure.downcast_ref::<String>().unwrap();
        assert!(
            message.ends_with("did not exit before the give-up limit; killed and reaped"),
            "{message}"
        );
        let pid: libc::pid_t = message
            .split_once("(pid ")
            .and_then(|(_, rest)| rest.split_once(')'))
            .map(|(pid, _)| pid.parse().unwrap())
            .unwrap();
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "the sleeper survives");
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
    }
}
