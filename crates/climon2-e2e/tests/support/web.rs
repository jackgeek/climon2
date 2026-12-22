//! The Web layer (spec #1300, Testing Decisions): the packaged web monitor,
//! started by `c2 web` in a package's test home, with real programs and no
//! browser. The harness itself is `climon2_test_term::web`; this adds the
//! package: every start here goes through the installed launcher.
use super::Package;
use climon2_test_term::web::WebMonitor;
use portable_pty::CommandBuilder;
use std::{fs, process::Output};

/// `c2 <args>` of the package's executable home, for its test home.
pub fn c2(package: &Package, args: &[&str]) -> CommandBuilder {
    let mut command = package.command(package.executable_home().join("c2"));
    command.args(args);
    command
}

/// The `config.toml` that sets `web.port` and then holds `rest`, which
/// names its settings by their whole paths, such as `web.pairing_days = 1`.
pub fn config(port: u16, rest: &str) -> String {
    format!("web.port = {port}\n{rest}\n")
}

/// A web monitor that `c2 web` started in the package's home, on a free
/// port, with `rest` as the rest of its `config.toml` (see [`config`]).
///
/// # Panics
///
/// When it does not start.
pub fn started(package: &Package, rest: &str) -> WebMonitor {
    let command = c2(package, &["web"]);
    WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, rest))
        .unwrap_or_else(|refused| panic!("c2 web did not start with {rest:?}: {refused:?}"))
}

/// What `c2 <args>` left when the home's `config.toml` is `config` and the
/// web monitor does not start.
///
/// # Panics
///
/// When it starts.
pub fn refused(package: &Package, args: &[&str], config: &str) -> Output {
    let file = package.isolation.climon2_home().join("config.toml");
    fs::write(file, config).expect("write config.toml");
    match WebMonitor::start(&package.isolation, &c2(package, args)) {
        Ok(web) => panic!("c2 {args:?} started on port {} with {config:?}", web.port()),
        Err(refused) => refused,
    }
}

/// What a refused start printed on stderr, which is all it printed, after
/// it failed with the climon2 error code.
pub fn refusal(refused: &Output) -> String {
    assert_eq!(refused.status.code(), Some(125), "{refused:?}");
    assert!(refused.stdout.is_empty(), "{refused:?}");
    String::from_utf8(refused.stderr.clone()).expect("UTF-8 on stderr")
}
