//! Notifications at the Web layer (spec #1300): sessions that do what a test
//! says, and a web monitor that is told of the push service stand-in.
//!
//! What a session runs, how a hub monitor is paired with a relay and how a
//! browser is paired are Windows' own there: `tests/windows/notifications.rs`.
#[cfg(windows)]
use super::notifications::{T0, program};
#[cfg(unix)]
use super::remote::T0;
use super::{
    Package, scripted_with,
    web::{c2, config},
};
use climon2_platform::private;
use climon2_test_term::{
    push_service::{PushService, Subscription},
    web::{Kept, WebClock, WebMonitor},
};
use serde_json::{Value, json};
use std::{ffi::OsString, fs, io::Write as _, path::Path, process::Stdio};

// Not every test file uses all of them.
#[cfg(windows)]
#[allow(unused_imports)]
pub use super::notifications::{linked, pair, pair_at};
#[cfg(unix)]
#[allow(unused_imports)]
pub use super::{
    remote::linked,
    web::{pair, pair_at},
};

/// The setting that lists the host of the stand-in's subscriptions, which
/// is no known push host: a name reserved for examples.
pub const LISTED: &str = "web.notifications.extra_push_hosts = [\"push.example.net\"]";

/// What a [`steered`] session runs: bash, on macOS and Linux.
#[cfg(unix)]
fn program(_package: &Package, file: &str, title: &str) -> Vec<String> {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; w=; \
         until [ -e \"$HOME/finish\" ]; do r=$(cat \"$HOME/{file}.do\" 2>/dev/null); \
         if [ \"$r\" != \"$w\" ]; then w=$r; case \"$r\" in succeed) exit 0;; fail) exit 3;; \
         *) printf '\\033]7501;state=%s\\033\\\\' \"$r\";; esac; fi; sleep 0.05; done"
    );
    vec!["/bin/bash".to_owned(), "-c".to_owned(), script]
}

/// A kept session on `package`'s machine that shows `title` and does what
/// is written to `$HOME/<file>.do`: `succeed` and `fail` end it with that
/// outcome, and anything else is a state it reports. It has no time limit
/// of its own, and ends when `$HOME/finish` exists ([`ended`]).
pub fn steered(package: &Package, file: &str, title: &str, options: &[&str]) {
    // Its daemon reads a clock that nothing advances, as every kept
    // session of these suites does: only what it reports changes its status.
    let clock = package.isolation.home().join("clock");
    fs::write(&clock, T0.to_string()).unwrap();
    let program = program(package, file, title);
    let mut args = [&["exec"], options, &["--detached"]].concat();
    args.extend(program.iter().map(String::as_str));
    let hooks = [("CLIMON2_DAEMON_CLOCK", clock.as_path())];
    let output = scripted_with(package, "c2", &args, Stdio::piped(), &hooks);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Ends every [`steered`] session on `package`'s machine. On Windows it
/// waits until they have gone. On macOS and Linux the package itself does
/// when it goes.
pub fn ended(package: &Package) {
    fs::write(package.isolation.home().join("finish"), "").unwrap();
    #[cfg(windows)]
    super::notifications::sessions_gone(package);
}

/// Holds that the file at `path` is its user's alone: on macOS and Linux
/// with the mode 0600, on Windows with exactly the private descriptor.
pub fn assert_private(path: &Path) {
    let kept = Kept::at(path).expect("the file is there");
    #[cfg(unix)]
    assert_eq!(kept.mode, 0o600, "{kept:?}");
    #[cfg(windows)]
    assert_eq!(kept.exposed(), None);
}

/// Writes `text` to a new file at `path` that is its user's alone, as
/// climon2 makes one.
pub fn private_file(path: &Path, text: &str) {
    let mut file = private::create_private_file(path).expect("a private file");
    file.write_all(text.as_bytes()).expect("its text");
}

/// Has the [`steered`] session `file` on `package`'s machine do `what`.
pub fn steer(package: &Package, file: &str, what: &str) {
    let home = package.isolation.home();
    let staged = home.join(format!("{file}.do.new"));
    fs::write(&staged, what).unwrap();
    fs::rename(staged, home.join(format!("{file}.do"))).unwrap();
}

/// `c2 web` in the package's home on a free port, on a clock that stands
/// still, told of the push service stand-in by `variables`, with `rest`
/// as the rest of its `config.toml`.
pub fn told(
    package: &Package,
    variables: [(&str, OsString); 2],
    rest: &str,
) -> (WebMonitor, WebClock) {
    let clock = WebClock::stopped(package.isolation.home().join("web-clock-told"));
    let mut command = c2(package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    for (variable, value) in variables {
        command.env(variable, value);
    }
    let web =
        WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, rest))
            .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    (web, clock)
}

/// `c2 web` in the package's home again, at the port that its
/// `config.toml` names already, as [`told`] starts one: the browsers that
/// were paired at that port are paired at an address it serves.
pub fn told_again(package: &Package, variables: [(&str, OsString); 2]) -> (WebMonitor, WebClock) {
    let clock = WebClock::stopped(package.isolation.home().join("web-clock-told-again"));
    let mut command = c2(package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    for (variable, value) in variables {
        command.env(variable, value);
    }
    let web = WebMonitor::start(&package.isolation, &command)
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    (web, clock)
}

/// As [`told`], of the stand-in `service`.
pub fn told_of(package: &Package, service: &PushService, rest: &str) -> (WebMonitor, WebClock) {
    told(package, service.variables(), rest)
}

/// The request `id` that turns notifications on with `subscription`, as
/// a page sends it when its user turned them on.
pub fn turn_on(id: u64, subscription: &Subscription) -> Value {
    json!({
        "type": "notifications_on", "id": id, "endpoint": subscription.endpoint(),
        "key": subscription.p256dh(), "secret": subscription.auth(),
        "renewal": false,
    })
}

/// The request `id` that hands on `subscription` as a page does that
/// made it again by itself, for one that its push service ended.
pub fn renew(id: u64, subscription: &Subscription) -> Value {
    let mut request = turn_on(id, subscription);
    request["renewal"] = json!(true);
    request
}
