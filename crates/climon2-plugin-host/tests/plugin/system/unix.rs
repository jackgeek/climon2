//! The scenarios' machine on Linux and macOS.
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, Command},
};

/// Copies the program `from`. Only `cp` holds the copy open for writing,
/// never a process that another test's thread may fork.
pub fn copy_program(from: &Path, to: &Path) {
    let copied = Command::new("cp").arg(from).arg(to).status();
    assert!(copied.unwrap().success());
}

/// Makes `path` hold `mode` exactly.
pub fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Every process started from a file under `root`, as `ps` words it.
pub fn processes(root: &Path) -> Vec<String> {
    let output = Command::new("ps").args(["-A", "-o", "args="]).output();
    let output = output.unwrap();
    assert!(output.status.success(), "{output:?}");
    let root = root.to_str().unwrap();
    let processes = String::from_utf8_lossy(&output.stdout);
    let ours = processes.lines().filter(|line| line.starts_with(root));
    ours.map(str::to_owned).collect()
}

/// How [`processes`] shows `program` started as a plugin.
pub fn as_a_plugin(program: &Path) -> String {
    format!("{} serve", program.display())
}

/// No program here has a window of its own.
pub fn windows(_root: &Path) -> Vec<String> {
    Vec::new()
}

/// No program here has a window.
pub fn without_a_window(command: &mut Command) -> &mut Command {
    command
}

/// Ends `child` by a signal it does not handle.
pub fn terminate(child: &Child) {
    signal(child, "-TERM");
}

/// Ends `child` by a kill that cannot be caught.
pub fn kill(child: &Child) {
    signal(child, "-KILL");
}

fn signal(child: &Child, signal: &str) {
    let pid = child.id().to_string();
    let sent = Command::new("kill").args([signal, &pid]).status();
    assert!(sent.unwrap().success());
}
