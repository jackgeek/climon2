//! #1256: the packaged monitor raises its own soft limit on open
//! descriptors to what its limits need, within the hard limit, and nothing
//! else gets the raised limit. The relay's part, and its upgrade restart,
//! are in `upgrade.rs`.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, give_up};
use std::{fs, path::Path, process::Command};
use support::{Package, TIMEOUT, assert_released, outer, remote::logged, wait_file};

/// What the large sessions drawer says of a session it has connected.
const ROW: &str = "Idle";

/// A session's command: it writes its soft limit to `$HOME/session` and
/// goes on until `$HOME/finish` appears.
const SESSION: &str = "ulimit -Sn >\"$HOME/part\"; mv \"$HOME/part\" \"$HOME/session\"; \
                       until [ -e \"$HOME/finish\" ]; do sleep 0.1; done";

/// A shell limited by `ulimit`, which starts a session that runs
/// [`SESSION`], then runs the monitor, and writes its own soft limit to
/// `$HOME/shell` once the monitor has left.
fn monitor_under(package: &Package, ulimit: &str) -> Terminal {
    let command = format!(
        "{ulimit} && c2 exec --detached /bin/sh -c '{SESSION}' && c2 monitor; \
         ulimit -Sn >\"$HOME/part\"; mv \"$HOME/part\" \"$HOME/shell\""
    );
    outer(package, Path::new("/bin/bash"), &command, 33, 120)
}

/// What the process or command that wrote `$HOME/<name>` read.
fn read(package: &Package, name: &str) -> String {
    wait_file(&package.isolation.home().join(name))
        .trim()
        .to_owned()
}

/// Waits until the monitor has logged the line that says how it raised its
/// limit, and gives the line from its message on.
fn raised(package: &Package) -> String {
    const MESSAGE: &str = "descriptor limit";
    give_up::wait_for("the monitor logs its descriptor limit", || {
        let log = logged(package, "monitor-");
        let line = log.lines().find(|line| line.contains(MESSAGE))?;
        Some(line[line.find(MESSAGE)?..].to_owned())
    })
}

/// The running monitor's process.
fn monitor(package: &Package) -> i32 {
    let [pid] = package.monitor_pids()[..] else {
        panic!("one monitor runs");
    };
    pid
}

/// The processes whose parent is `pid`.
fn children(pid: i32) -> Vec<String> {
    let output = Command::new("/bin/ps")
        .args(["-A", "-o", "ppid=,args="])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.split_whitespace().next() == Some(&pid.to_string()))
        .map(str::to_owned)
        .collect()
}

/// The soft limit the kernel holds for `pid`.
#[cfg(target_os = "linux")]
fn soft_limit(pid: i32) -> String {
    let limits = fs::read_to_string(format!("/proc/{pid}/limits")).unwrap();
    let row = limits
        .lines()
        .find(|line| line.starts_with("Max open files"));
    row.unwrap().split_whitespace().nth(3).unwrap().to_owned()
}

/// Leaves the monitor, checks that its shell still has the soft limit of
/// 256, and ends the session.
fn leave(package: &Package, mut terminal: Terminal) {
    terminal.send("\x1dx").unwrap();
    assert_eq!(read(package, "shell"), "256");
    assert_released(package, &mut terminal, 0);
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    package.assert_clean();
}

/// From a shell with a soft limit of 256, the monitor raises its own to the
/// 1,240 its default limits need. A connected session's daemon and command
/// and the shell keep 256, and the monitor has started no process that
/// could inherit its limit.
#[test]
fn issue1256_the_monitor_alone_gets_the_limit_it_raised() {
    let package = Package::new();
    let mut terminal = monitor_under(&package, "ulimit -Sn 256");
    assert_eq!(
        raised(&package),
        "descriptor limit needed=1240 from=256 to=1240"
    );
    terminal.send("\x1dg").unwrap();
    terminal.wait_for_text(ROW, TIMEOUT).unwrap();
    assert_eq!(read(&package, "session"), "256");
    let monitor = monitor(&package);
    assert_eq!(children(monitor), [""; 0]);
    #[cfg(target_os = "linux")]
    {
        assert_eq!(soft_limit(monitor), "1240");
        let daemon = package.metadata().daemon_pid;
        assert_eq!(soft_limit(i32::try_from(daemon).unwrap()), "256");
    }
    leave(&package, terminal);
}

/// A hard limit below what is needed is as far as the monitor raises its
/// own, and it connects its session as before.
#[test]
fn issue1256_the_monitor_goes_on_within_a_low_hard_limit() {
    let package = Package::new();
    let mut terminal = monitor_under(&package, "ulimit -Sn 256 && ulimit -Hn 600");
    assert_eq!(
        raised(&package),
        "descriptor limit needed=1240 from=256 to=600"
    );
    terminal.send("\x1dg").unwrap();
    terminal.wait_for_text(ROW, TIMEOUT).unwrap();
    assert_eq!(read(&package, "session"), "256");
    leave(&package, terminal);
}
