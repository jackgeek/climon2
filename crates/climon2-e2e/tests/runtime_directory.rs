//! #134: the installed product with `runtime.directory` in `config.toml`,
//! on macOS and GNU/Linux: `c2 exec`, the monitor and the relay use the
//! folder it names, refuse an unsafe one, and reach every session by its
//! recorded socket, whatever the setting says by then.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_core::{layout::HomeLayout, metadata::SessionMetadata};
use climon2_test_term::{Terminal, give_up, runtime_directory, temp_root};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Output,
    sync::atomic::{AtomicUsize, Ordering},
};
use support::{
    Package, assert_released, detach, kill_session, outer,
    pair::{RelayHome, hub_monitor, leave, lists, pair, rename},
    remote, scripted, type_until,
};

/// How many times [`attach`] was called.
static ATTACHES: AtomicUsize = AtomicUsize::new(0);

/// A folder whose path is short enough for a socket's, to choose one in.
fn place() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("c2-")
        .tempdir_in(temp_root())
        .unwrap()
}

/// `c2 config set runtime.directory <folder>`.
fn choose(package: &Package, folder: &Path) {
    let args = [
        "config",
        "set",
        "runtime.directory",
        folder.to_str().unwrap(),
    ];
    let output = scripted(package, "c2", &args);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Starts a detached session that prints `name` and answers each line typed
/// with `<name>-<line>`.
fn start(package: &Package, name: &str) -> Output {
    let script =
        format!("echo {name}-READY; while IFS= read -r line; do echo \"{name}-$line\"; done");
    scripted(
        package,
        "c2",
        &["exec", "--detached", "/bin/bash", "-c", &script],
    )
}

/// The metadata of the session [`start`] starts.
fn started(package: &Package, name: &str) -> SessionMetadata {
    let output = start(package, name);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let id = String::from_utf8(output.stdout).unwrap();
    let home = HomeLayout::at(&package.isolation.climon2_home()).unwrap();
    let path = home.metadata(&id.trim_end().parse().unwrap());
    SessionMetadata::from_json(&path, &fs::read(&path).unwrap()).unwrap()
}

/// The folder of the session's socket, which is there.
fn folder(session: &SessionMetadata) -> PathBuf {
    let socket = Path::new(session.socket_path.as_str());
    assert!(socket.exists(), "{}", socket.display());
    socket.parent().unwrap().to_owned()
}

/// The IDs `c2 list` shows.
fn listed(package: &Package) -> BTreeSet<String> {
    let sessions = package.list().into_iter();
    sessions
        .map(|session| session["session_id"].as_str().unwrap().to_owned())
        .collect()
}

fn ids<const N: usize>(sessions: [&SessionMetadata; N]) -> BTreeSet<String> {
    sessions
        .map(|session| session.session_id.to_string())
        .into()
}

/// Attaches to the session named `name`, has it answer and detaches.
///
/// Each call types a word no other call typed. The answer to an earlier
/// attach's word is on the screen this client restores, which it shows while
/// it still discards keys: taken for this one's answer, it let the detach be
/// typed too early and lost (#1875).
fn attach(package: &Package, session: &SessionMetadata, name: &str) {
    let id = session.session_id.as_str();
    let mut command = package.command("c2");
    command.args(["attach", id]);
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    let word = format!("hello-{}", ATTACHES.fetch_add(1, Ordering::Relaxed));
    type_until(
        &mut terminal,
        &format!("{word}\n"),
        &format!("{name}-{word}"),
    );
    detach(&mut terminal, id);
}

fn end(package: &Package, session: &SessionMetadata) {
    kill_session(package, session.session_id.as_str());
    assert!(!Path::new(session.socket_path.as_str()).exists());
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

/// A session keeps the folder it started in. Changing the setting, and
/// removing it, move only the sessions started after that, and `list`,
/// `attach` and `kill` reach them all.
#[test]
fn installed_sessions_stay_reachable_before_and_after_the_folder_changes() {
    let package = Package::new();
    let place = place();
    let chosen = place.path().join("run");
    let own = runtime_directory(&package.isolation.climon2_home());

    let before = started(&package, "BEFORE");
    assert_eq!(folder(&before), own);
    choose(&package, &chosen);
    let after = started(&package, "AFTER");
    assert_eq!(folder(&after), chosen);
    assert_eq!(mode(&chosen), 0o700);
    assert_eq!(listed(&package), ids([&before, &after]));
    attach(&package, &before, "BEFORE");
    attach(&package, &after, "AFTER");

    let unset = ["config", "unset", "runtime.directory"];
    let output = scripted(&package, "c2", &unset);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let last = started(&package, "LAST");
    assert_eq!(folder(&last), own);
    assert_eq!(listed(&package), ids([&before, &after, &last]));
    attach(&package, &after, "AFTER");
    for session in [&before, &after, &last] {
        end(&package, session);
    }
    assert_eq!(fs::read_dir(&chosen).unwrap().count(), 0);
    package.assert_clean();
}

/// A home that chose its folder before its first session never gets the
/// folder climon2 would have made.
#[test]
fn installed_exec_makes_only_the_folder_the_user_chose() {
    let package = Package::new();
    let place = place();
    choose(&package, &place.path().join("run"));
    let session = started(&package, "CHOSEN");
    assert_eq!(folder(&session), place.path().join("run"));
    assert!(!runtime_directory(&package.isolation.climon2_home()).exists());
    end(&package, &session);
    package.assert_clean();
}

/// Two climon2 homes that name the same folder each show, reach, end and
/// clean up only their own sessions, a killed daemon's socket included.
#[test]
fn installed_homes_that_share_a_folder_never_touch_each_others_sockets() {
    let (first, second) = (Package::new(), Package::new());
    let place = place();
    let shared = place.path().join("run");
    choose(&first, &shared);
    choose(&second, &shared);

    let stale = started(&first, "STALE");
    let ours = started(&first, "OURS");
    let theirs = started(&second, "THEIRS");
    for session in [&stale, &ours, &theirs] {
        assert_eq!(folder(session), shared);
    }
    assert_eq!(listed(&first), ids([&stale, &ours]));
    assert_eq!(listed(&second), ids([&theirs]));

    // A daemon killed outright leaves its socket and its metadata.
    let daemon = Pid::from_raw(stale.daemon_pid as i32);
    kill(daemon, Signal::SIGKILL).unwrap();
    give_up::wait_for("the killed daemon to go", || {
        kill(daemon, None).is_err().then_some(())
    });
    let left = Path::new(stale.socket_path.as_str());
    assert_eq!(listed(&second), ids([&theirs]));
    assert!(left.exists(), "another home's stale socket is left alone");
    assert_eq!(listed(&first), ids([&ours]));
    assert!(!left.exists(), "its own home cleans it up");

    attach(&first, &ours, "OURS");
    attach(&second, &theirs, "THEIRS");
    end(&first, &ours);
    assert_eq!(listed(&second), ids([&theirs]));
    attach(&second, &theirs, "THEIRS");
    end(&second, &theirs);
    assert_eq!(fs::read_dir(&shared).unwrap().count(), 0);
    first.assert_clean();
    second.assert_clean();
}

/// What `c2 <command>` shows when it fails with 125 in a terminal.
fn refused(package: &Package, command: &str) -> String {
    let mut terminal = outer(package, Path::new("/bin/bash"), command, 24, 240);
    assert_released(package, &mut terminal, 125);
    terminal.screen()
}

/// A folder others can open and one too long for a socket are refused by
/// `exec`, the monitor and the relay alike, before a session exists; the
/// folder is left as it was. A session that already runs is still reached.
#[test]
fn installed_commands_refuse_an_unsafe_or_too_long_folder_with_125() {
    let package = Package::new();
    let place = place();
    let running = started(&package, "RUNNING");
    let open = place.path().join("open");
    fs::create_dir(&open).unwrap();
    fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
    let long = place.path().join("l".repeat(61));
    let unsafe_folder = format!(
        "climon2: error: cannot use runtime.directory {0}: unsafe runtime directory {0}: \
         group or other permissions",
        open.display()
    );
    let too_long = "climon2: error: config.toml is invalid: runtime.directory must be at most \
                    61 bytes, so that a session's socket fits the system's limit"
        .to_owned();

    for (folder, refusal) in [(&open, unsafe_folder), (&long, too_long)] {
        let config = package.isolation.climon2_home().join("config.toml");
        let text = format!("[runtime]\ndirectory = \"{}\"\n", folder.display());
        fs::write(config, text).unwrap();
        let detached = start(&package, "NEVER");
        assert_eq!(detached.status.code(), Some(125), "{detached:?}");
        assert!(detached.stdout.is_empty());
        let stderr = String::from_utf8(detached.stderr).unwrap();
        assert!(stderr.starts_with(&refusal), "{stderr}");
        for command in [
            "c2 exec /bin/true",
            "c2 monitor",
            "c2 relay --listen 127.0.0.1:0",
        ] {
            let screen = refused(&package, command);
            assert!(screen.contains(&refusal), "{command}: {screen}");
        }
        assert_eq!(listed(&package), ids([&running]));
        attach(&package, &running, "RUNNING");
    }
    assert_eq!(mode(&open), 0o755);
    assert_eq!(fs::read_dir(&open).unwrap().count(), 0);
    assert!(!long.exists());
    end(&package, &running);
    package.assert_clean();
}

/// The monitor shows a session whose socket is in the folder, and makes no
/// other.
#[test]
fn installed_monitor_shows_a_session_in_the_folder() {
    let package = Package::new();
    let place = place();
    choose(&package, &place.path().join("run"));
    let session = started(&package, "SHOWN");
    let bash = Path::new("/bin/bash");
    let mut monitor = outer(&package, bash, "c2 monitor", 30, 120);
    monitor.wait_for_text("SHOWN-READY").unwrap();
    assert!(!runtime_directory(&package.isolation.climon2_home()).exists());
    monitor.send(b"\x1dx").unwrap();
    assert_released(&package, &mut monitor, 0);
    end(&package, &session);
    package.assert_clean();
}

/// A relay whose home chose the folder serves the session in it to a hub
/// monitor, and makes no other.
#[test]
fn installed_relay_serves_a_session_in_the_folder() {
    let hub = Package::new();
    let place = place();
    let chosen = place.path().join("run");
    let config = format!("runtime.directory = \"{}\"\n", chosen.display());
    let mut relay = RelayHome::start_configured(&config);
    let home = relay.package.isolation.climon2_home();
    let socket = chosen.join(format!("{}.sock", relay.session()));
    assert!(socket.exists(), "{}", socket.display());
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["Idle", "yak", remote::RELAYED]]);
    assert!(!runtime_directory(&home).exists());
    leave(monitor);
    relay.stop();
    assert_eq!(fs::read_dir(&chosen).unwrap().count(), 0);
    hub.assert_clean();
}
