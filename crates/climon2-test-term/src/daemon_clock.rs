//! A session daemon's turn clock (`CLIMON2_DAEMON_CLOCK`, a test hook), made
//! to stand still for as long as the test program runs.
//!
//! An ordinary session ends when its client has not attached within five
//! seconds on that clock, so on a still one a client that a loaded machine
//! starts late still finds its session (#1189). That window is also what ends
//! a session whose test program was killed before the client attached, so once
//! the program is gone, however it went, its clocks run again.

use std::{
    fs,
    io::Write,
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{LazyLock, Mutex},
};

/// Reads clock files, one a line, until its input ends; then moves each that
/// is still there five seconds on every five seconds, until all are gone or
/// ten minutes have passed.
const KEEPER: &str = r#"
while IFS= read -r clock; do set -- "$@" "$clock"; done
at=0
while [ "$at" -lt 600000 ]; do
    at=$((at + 5000)) left=
    for clock; do
        if [ -e "$clock" ]; then left=1; echo "$at" > "$clock"; fi
    done 2>/dev/null
    [ "$left" ] || exit 0
    sleep 5
done
"#;

/// The process that outlives the test program to run its clocks: its input
/// ends when the program does.
struct Keeper(Child);

impl Keeper {
    fn start() -> Self {
        let keeper = Command::new("/bin/sh")
            .args(["-c", KEEPER])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // What kills the test program's process group spares it.
            .process_group(0)
            .spawn()
            .expect("start the clock keeper");
        Self(keeper)
    }

    fn keep(&self, clock: &Path) {
        let mut input = self.0.stdin.as_ref().expect("the keeper's input");
        writeln!(input, "{}", clock.display()).expect("tell the clock keeper");
    }
}

static KEEPER_OF_THIS_PROGRAM: LazyLock<Mutex<Keeper>> =
    LazyLock::new(|| Mutex::new(Keeper::start()));

/// Makes `clock` a daemon's clock that stands still at 0 until the test
/// program ends, or [`fs::write`] moves it.
pub fn stand_still(clock: &Path) {
    fs::write(clock, "0").expect("write the daemon clock");
    KEEPER_OF_THIS_PROGRAM.lock().unwrap().keep(clock);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::give_up;

    #[test]
    fn a_kept_clock_runs_once_the_program_that_kept_it_is_gone() {
        let folder = tempfile::tempdir().unwrap();
        let (gone, clock) = (folder.path().join("gone"), folder.path().join("a clock"));
        fs::write(&clock, "0").unwrap();
        let mut keeper = Keeper::start();
        keeper.keep(&gone);
        keeper.keep(&clock);
        assert_eq!(fs::read_to_string(&clock).unwrap(), "0");
        assert!(keeper.0.try_wait().unwrap().is_none());

        // As the program's end does, however it ends.
        drop(keeper.0.stdin.take());
        // At any time past 0: a slow poll can miss the first step.
        give_up::wait_for("the clock to run", || {
            let at = fs::read_to_string(&clock).unwrap();
            at.trim().parse::<u64>().ok().filter(|at| *at >= 5000)
        });
        assert!(!gone.exists(), "a clock that is gone stays gone");

        fs::remove_file(&clock).unwrap();
        let ended = give_up::wait_for("the keeper to end", || keeper.0.try_wait().unwrap());
        assert!(ended.success());
    }
}
