//! What the stand-in's tests share: scripts written here by hand, and a
//! caller that stands for the plugin.
#![allow(dead_code)] // Each test file uses only part of it.

use climon2_provider_stand_in::{Program, ProviderStandIn, Script};
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
};

/// A script of `program` whose run, end and signals are `rest`, as JSON
/// members.
pub fn script_of(program: Program, rest: &str) -> Script {
    let name = program.name();
    let source = r#"{ "by-hand": "invented for the stand-in's own tests" }"#;
    let text = format!(r#"{{ "program": "{name}", "source": {source}, {rest} }}"#);
    Script::parse(&text).unwrap()
}

pub fn script(rest: &str) -> Script {
    script_of(Program::Tailscale, rest)
}

/// A folder and the `tailscale` stand-in installed in it.
pub fn tailscale() -> (tempfile::TempDir, ProviderStandIn) {
    let folder = tempfile::tempdir().unwrap();
    let provider = ProviderStandIn::install(Program::Tailscale, folder.path());
    (folder, provider)
}

/// Starts `program`, its output piped.
pub fn start(program: &Path, arguments: &[&str]) -> (Child, BufReader<ChildStdout>) {
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    (child, stdout)
}

pub fn line(from: &mut impl BufRead) -> String {
    let mut line = String::new();
    from.read_line(&mut line).unwrap();
    line
}
