#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_core::session::PROMPT;
use climon2_fixtures::second_release;
use climon2_test_term::{
    Terminal, bin_path, controlled_bash, copy_executable, daemon_clock, give_up,
    hook_clock::StillClock,
};
use portable_pty::CommandBuilder;
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::{LIBRARY, Package, forker::Forker, quote, run_installer, type_until};

/// A private package installed while another thread forks ([`Forker`]):
/// every executable it installed runs as soon as it exists.
#[test]
fn a_fork_during_a_private_installation_leaves_its_executables_runnable() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};
    let forker = Forker::start();
    let package = Package::private();
    let home = package.executable_home();
    let version = fs::read_to_string(home.join("current")).unwrap();
    let executables: Vec<_> = [home.join("c2")]
        .into_iter()
        .chain(
            fs::read_dir(home.join(version.trim()))
                .unwrap()
                .map(|entry| entry.unwrap().path()),
        )
        .filter(|path| {
            let metadata = fs::metadata(path).unwrap();
            metadata.is_file()
                && metadata.permissions().mode() & 0o111 != 0
                && path.extension().is_none()
        })
        .collect();
    assert!(executables.len() > 1, "{executables:?}");
    for path in executables {
        let mut run = Command::new(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        run.kill().unwrap();
        run.wait().unwrap();
    }
    drop(forker);
}

/// #21.6/#38: real installer → PATH launcher → CLI → daemon → client, from
/// controlled outer bash to controlled inner bash; a second real PTY lists one
/// session, the command's status reaches the outer shell, then nothing survives.
#[test]
fn installer_built_bash_smoke_lists_one_session_and_preserves_exit_seven() {
    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::new();
    let mut command = unhurried(&package, package.bash(&bash));
    command.env("PS1", "OUTER> ");
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    terminal.wait_for_text("OUTER> ").unwrap();
    terminal.wait_for_input_ready().unwrap();
    terminal
        .send(format!(
            "PS1='INNER> ' c2 exec {} --noprofile --norc -i; status=$?; printf '\\nOUTER-STATUS=%s\\n' \"$status\"; exit \"$status\"\n",
            quote(&bash)
        ))
        .unwrap();
    terminal.wait_for_text("INNER> ").unwrap();
    type_until(&mut terminal, "echo $((6*7))-ok\n", "42-ok");
    let sessions = package.list();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["depth"], 1);
    terminal.send("exit 7\n").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 7);
    terminal.wait_for_text("OUTER-STATUS=7").unwrap();
    drop(terminal);
    assert!(package.list().is_empty());
    package.assert_clean();
    package.assert_archive_default_levels();
}

/// `command` in which every session daemon's turn clock stands still
/// ([`daemon_clock`]), so a session waits for a client that a loaded machine
/// starts late (#1189). A release archive has no such hook: there the
/// five-second attach window stays real.
fn unhurried(package: &Package, mut command: CommandBuilder) -> CommandBuilder {
    if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_none() {
        let clock = package.isolation.home().join("daemon-clock");
        daemon_clock::stand_still(&clock);
        command.env("CLIMON2_DAEMON_CLOCK", clock);
    }
    command
}

fn launch(package: &Package, program: &str, args: &[&str]) -> Terminal {
    let mut command = unhurried(package, package.command("c2"));
    command.args(["exec", program]);
    command.args(args);
    Terminal::spawn(command, 30, 120).unwrap()
}

fn launch_bash(package: &Package, bash: &Path) -> Terminal {
    let mut command = unhurried(package, package.command("c2"));
    command.arg("exec");
    command.arg(bash);
    command.args(["--noprofile", "--norc", "-i"]);
    command.env("PS1", "PACKAGED> ");
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    terminal.wait_for_text("PACKAGED> ").unwrap();
    terminal.wait_for_input_ready().unwrap();
    terminal
}

fn report(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// #16/#29/#38: the generic fixture observes exact argv, cwd and complete
/// inherited environment through the installer-built launcher, not metadata's
/// lossy display projection; initial size, live resize and final status survive.
/// #25: TRACE diagnostics contain neither argument, input nor environment data.
/// Plan 6.1.15: a conflicting inherited `TERM`/`COLORTERM` is replaced.
#[test]
fn installed_generic_fixture_preserves_runtime_contract_and_log_privacy() {
    let package = Package::new();
    let cwd = package
        .isolation
        .home()
        .join("working directory with spaces");
    fs::create_dir(&cwd).unwrap();
    let before = package.isolation.home().join("baseline.json");
    let initial = package.isolation.home().join("initial.json");
    let resized = package.isolation.home().join("resized.json");
    let configure = |command: &mut CommandBuilder| {
        command.cwd(&cwd);
        command.env("CLIMON2_LOG", "trace");
        command.env("E2E_SECRET", "env-secret-not-for-logs-91b");
        command.env("E2E_EMPTY", "");
        // Plan 6.1.15: a conflicting inherited terminal identity.
        command.env("TERM", "vt100");
        command.env("COLORTERM", "24bit");
    };
    let mut direct = unhurried(&package, package.command("climon2-fixture"));
    configure(&mut direct);
    direct.args(["report", before.to_str().unwrap(), "exit", "0"]);
    let mut direct = Terminal::spawn(direct, 30, 120).unwrap();
    assert_eq!(direct.wait_exit().unwrap(), 0);
    drop(direct);

    let args = [
        "report",
        initial.to_str().unwrap(),
        "print",
        "argv-secret ' literal spaces -- -78",
        "print",
        "",
        "print",
        "fixture-ready",
        // Answers the harmless probe, then shows the typed secret reached the command.
        "raw",
        "await-input",
        "probe",
        "print",
        "input-ready",
        "await-input",
        "\r",
        "print",
        "input-received",
        "await-resize",
        "report",
        resized.to_str().unwrap(),
        "exit",
        "23",
    ];
    let mut command = unhurried(&package, package.command("c2"));
    configure(&mut command);
    command.args(["exec", "climon2-fixture"]);
    command.args(args);
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    terminal.wait_for_text("fixture-ready").unwrap();
    type_until(&mut terminal, "probe", "input-ready");
    terminal.send("input-secret-not-for-logs-72c\r").unwrap();
    terminal.wait_for_text("input-received").unwrap();
    terminal.wait_for_text("resize-ready").unwrap();
    terminal.resize(43, 137).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 23, "{}", terminal.screen());
    drop(terminal);
    let actual = report(&initial);
    assert_eq!(actual["argv"], json!(args));
    // getcwd(3) reports the physical directory, e.g. /private/var for /var.
    assert_eq!(actual["cwd"], json!(cwd.canonicalize().unwrap()));
    assert_eq!(actual["size"], json!([30, 120]));
    assert_eq!(actual["isatty"], json!([true, true, true]));
    assert_eq!(report(&resized)["size"], json!([43, 137]));
    let mut environment = actual["env"].as_object().unwrap().clone();
    let id = environment.remove("CLIMON2_SESSION_ID").unwrap();
    assert!(
        id.as_str()
            .unwrap()
            .parse::<climon2_core::SessionId>()
            .is_ok()
    );
    assert_eq!(
        environment.remove("CLIMON2_SESSION_DEPTH"),
        Some(json!("1"))
    );
    assert_eq!(
        environment.remove("CLIMON2_SESSION_INHERITED_DEPTH"),
        Some(json!("1"))
    );
    assert!(environment.remove("CLIMON2_SESSION_TERMINAL").is_some());
    // Plan 1.17: the command's terminal identity is fixed, not inherited.
    assert_eq!(environment.remove("COLORTERM"), Some(json!("truecolor")));
    assert_eq!(environment.remove("TERM"), Some(json!("xterm-256color")));
    let mut inherited = report(&before)["env"].as_object().unwrap().clone();
    assert_eq!(inherited.remove("COLORTERM"), Some(json!("24bit")));
    assert_eq!(inherited.remove("TERM"), Some(json!("vt100")));
    assert_eq!(environment, inherited, "unrelated variables are unchanged");
    for path in package.logs() {
        let log = fs::read_to_string(path).unwrap();
        for secret in [
            "env-secret-not-for-logs-91b",
            "argv-secret",
            "input-secret-not-for-logs-72c",
        ] {
            assert!(!log.contains(secret), "session content leaked: {log}");
        }
    }
    package.assert_clean();
}

/// #16/#29/#38: bash launched from the installed layout can launch another
/// session through PATH; both are live and have distinct GUIDs/depths, and each
/// command's status returns through its own version-matched client.
#[test]
fn installed_nested_bash_sessions_are_both_listed_and_route_exit_status() {
    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::new();
    let mut command = unhurried(&package, package.command("c2"));
    command.args(["exec"]);
    command.arg(&bash);
    command.args(["--noprofile", "--norc", "-i"]);
    command.env("PS1", "ENCLOSING> ");
    let mut terminal = Terminal::spawn(command, 30, 160).unwrap();
    terminal.wait_for_text("ENCLOSING> ").unwrap();
    type_until(&mut terminal, "echo enclosing-$((1+1))\n", "enclosing-2");
    terminal
        .send(format!(
            "PS1='INNER> ' c2 exec {} --noprofile --norc -i; s=$?; printf '\\nNESTED-STATUS=%s\\n' \"$s\"\n",
            quote(&bash)
        ))
        .unwrap();
    // #139: the nested start waits, with its warning on screen, for Enter.
    terminal.wait_for_text(PROMPT).unwrap();
    assert!(
        terminal
            .screen()
            .contains("Starting climon2 session nested for the 1st time"),
        "{}",
        terminal.screen()
    );
    terminal.send("\r").unwrap();
    // The outer terminal's quiet says nothing about the nested client's readiness.
    type_until(
        &mut terminal,
        "echo depth:$CLIMON2_SESSION_DEPTH\n",
        "depth:2",
    );
    let sessions = package.list();
    assert_eq!(sessions.len(), 2);
    assert_ne!(sessions[0]["session_id"], sessions[1]["session_id"]);
    let mut depths: Vec<_> = sessions
        .iter()
        .map(|session| session["depth"].clone())
        .collect();
    depths.sort_by_key(|depth| depth.as_u64().unwrap());
    assert_eq!(depths, [json!(1), json!(2)]);
    terminal.send("exit 7\n").unwrap();
    terminal.wait_for_text("NESTED-STATUS=7").unwrap();
    assert_eq!(package.list().len(), 1);
    terminal.send("exit 9\n").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 9);
    drop(terminal);
    assert!(package.list().is_empty());
    package.assert_clean();
}

/// #16/#20/#38: alternate screen, automatic cursor query replies, SGR mouse,
/// bracketed paste and resize travel through every installed process. The
/// fixture's own final screen survives client exit (the client must not reset).
#[test]
fn installed_tui_roundtrips_queries_mouse_paste_and_resize_without_reset() {
    let package = Package::new();
    let path = package.isolation.home().join("tui.json");
    let mut terminal = launch(&package, "climon2-tui-fixture", &[path.to_str().unwrap()]);
    terminal.wait_for_bytes(b"\x1b[?1049h").unwrap();
    terminal.wait_for_text("cursor-ok").unwrap();
    // The first mouse report is the one recorded, so it is harmless to repeat.
    type_until(&mut terminal, "\x1b[<0;7;9M", "mouse-ok");
    terminal.send("\x1b[200~paste-exact\x1b[201~").unwrap();
    terminal.wait_for_text("mouse-ok paste-ok").unwrap();
    terminal.resize(41, 132).unwrap();
    terminal.send("r").unwrap();
    terminal.wait_for_text("size=41x132").unwrap();
    terminal.send([4]).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    assert!(terminal.screen().contains("tui-done"));
    drop(terminal);
    let actual = report(&path);
    assert_eq!(actual["cursor"], "\x1b[3;5R");
    assert_eq!(actual["mouse"], "\x1b[<0;7;9M");
    assert_eq!(actual["paste"], "paste-exact");
    assert_eq!(actual["size"], json!([41, 132]));
    package.assert_clean();
}

/// #16/#21.10/#38: real macOS vim, not the TUI fixture, edits and saves through
/// the installed launcher and returns normally without client screen resets.
#[test]
fn installed_real_vim_edits_and_saves() {
    let package = Package::new();
    let path = package.isolation.home().join("vim.txt");
    fs::write(&path, "vim-original\n").unwrap();
    let mut terminal = launch(
        &package,
        "/usr/bin/vim",
        &["-Nu", "NONE", "-i", "NONE", "-n", path.to_str().unwrap()],
    );
    terminal.wait_for_text("vim-original").unwrap();
    type_until(&mut terminal, ":echo 'probe-'.(6*7)\r", "probe-42");
    terminal.send("Govim-through-session\x1b:wq\r").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    drop(terminal);
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "vim-original\nvim-through-session\n"
    );
    package.assert_clean();
}

/// #16/#21.10/#38: real macOS less pages a multi-screen document, responds to
/// resize and navigation, and exits through the actual installed client.
#[test]
fn installed_real_less_navigates_and_resizes() {
    let package = Package::new();
    let path = package.isolation.home().join("less.txt");
    fs::write(
        &path,
        format!("less-top\n{}less-bottom\n", "a document line\n".repeat(90)),
    )
    .unwrap();
    let mut terminal = launch(&package, "/usr/bin/less", &["-R", path.to_str().unwrap()]);
    terminal.wait_for_text("less-top").unwrap();
    // `=` shows the file's position until the next key, which less then obeys.
    type_until(&mut terminal, "=", "(press RETURN)");
    terminal.resize(38, 132).unwrap();
    terminal.send("G").unwrap();
    terminal.wait_for_text("less-bottom").unwrap();
    terminal.send("q").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    drop(terminal);
    package.assert_clean();
}

fn kill(pid: u32) {
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(i32::try_from(pid).unwrap()),
        nix::sys::signal::Signal::SIGKILL,
    )
    .unwrap();
}

fn owned_bash(package: &Package, ignore_hangup: bool) -> Terminal {
    owned_bash_timed(package, ignore_hangup, None)
}

/// [`owned_bash`], whose daemon's own deadlines run on `timers`, if given
/// (`CLIMON2_DAEMON_TIMERS_CLOCK`).
fn owned_bash_timed(
    package: &Package,
    ignore_hangup: bool,
    timers: Option<&StillClock>,
) -> Terminal {
    let script = format!(
        "{}printf '%s' \"$$\" > \"$HOME/command.pid\"; printf owned-command-ready; while :; do /bin/sleep 1; done",
        if ignore_hangup { "trap '' HUP; " } else { "" }
    );
    let mut command = unhurried(package, package.command("c2"));
    if let Some(timers) = timers {
        command.env("CLIMON2_DAEMON_TIMERS_CLOCK", timers.file());
    }
    command.args(["exec", "/bin/bash", "--noprofile", "--norc", "-c", &script]);
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    terminal.wait_for_text("owned-command-ready").unwrap();
    terminal
}

/// Sets the daemon's timers clock `timers` to `millis` and waits until the
/// daemon's log says that it checked the deadline of `what` at that
/// reading and kept it (`hook_clock::kept`).
fn kept_at(package: &Package, timers: &StillClock, what: &str, millis: u64) {
    timers.set(millis);
    let line = format!("test hook: {what} kept at {millis} ms on a clock standing still");
    give_up::wait_for(&line, || {
        let logged = |path: &std::path::PathBuf| {
            path.file_name().unwrap() == "daemon.log"
                && fs::read_to_string(path).unwrap_or_default().contains(&line)
        };
        package.logs().iter().any(logged).then_some(())
    });
}

/// #19/#21.7/#38: killing the real installed client cannot request session
/// termination; EOF drives the daemon's one leave policy, including the full
/// five-second grace and group kill of a command that ignores hangup.
/// HDL-01 (Monitor layer), ordinary case: kept sessions leave this policy
/// unchanged for ordinary sessions.
#[test]
fn killed_installed_client_uses_daemon_leave_policy_and_leaves_nothing() {
    let package = Package::new();
    let archive = std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some();
    let timers =
        (!archive).then(|| StillClock::stopped(package.isolation.home().join("timers-clock")));
    let mut terminal = owned_bash_timed(&package, true, timers.as_ref());
    // The release-timing suite holds the cleanup to at least the five
    // seconds' grace between these marks (#1820).
    climon2_test_term::release_timing::mark("packaged client to be killed");
    let command: i32 = fs::read_to_string(package.isolation.home().join("command.pid"))
        .unwrap()
        .parse()
        .unwrap();
    kill(package.client_pid().try_into().unwrap());
    assert_eq!(terminal.wait_exit().unwrap(), 137);
    drop(terminal);
    // In a test build the grace runs on the daemon's timers clock, standing
    // still from its start: a millisecond short of five seconds the command
    // that ignores hangup still runs, and at five seconds the group is
    // killed. A release archive has no hook: there the scenario only waits
    // for the cleanup, and the five seconds' real-time bound belongs to the
    // release-timing suite (#1820). The clock moves only once the grace has
    // begun at 0: a daemon that noticed its client's death after the move
    // would count its five seconds from there, and keep the group (#2065).
    if let Some(timers) = &timers {
        kept_at(&package, timers, "hang-up grace", 0);
        kept_at(&package, timers, "hang-up grace", 4_999);
        let alive = nix::sys::signal::kill(nix::unistd::Pid::from_raw(command), None);
        assert!(
            alive.is_ok(),
            "the command was killed before the grace ended"
        );
        timers.set(5_000);
    }
    package.assert_clean();
    climon2_test_term::release_timing::mark("packaged cleaned up");
    assert!(package.list().is_empty());
}

/// #19/#20/#38: command SIGKILL is an exact 128+signal status, not portable-pty's
/// lossy wait result; descendants, metadata and sockets are still owned/cleaned.
#[test]
fn killed_installed_command_returns_137_and_cleans_descendants() {
    let package = Package::new();
    let mut terminal = owned_bash(&package, false);
    let pid = fs::read_to_string(package.isolation.home().join("command.pid")).unwrap();
    kill(pid.parse().unwrap());
    assert_eq!(terminal.wait_exit().unwrap(), 137);
    drop(terminal);
    package.assert_clean();
    assert!(package.list().is_empty());
}

/// #19/#25/#26/#38: daemon SIGKILL yields the installed client's single
/// lost-connection diagnostic with the absolute session-log suffix; the command
/// receives PTY hangup and a subsequent real list removes only stale artifacts.
#[test]
fn killed_installed_daemon_reports_logs_and_list_reclaims_stale_session() {
    let package = Package::new();
    let mut terminal = owned_bash(&package, false);
    let metadata = package.metadata();
    kill(metadata.daemon_pid);
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    let screen = terminal.screen();
    assert_eq!(screen.matches("climon2: error:").count(), 1);
    assert!(screen.contains("lost connection to session"));
    let logs = package
        .isolation
        .climon2_home()
        .canonicalize()
        .unwrap()
        .join("logs")
        .join(metadata.session_id.to_string());
    terminal
        .wait_for_bytes(format!("(logs: {})", logs.display()).as_bytes())
        .unwrap();
    drop(terminal);
    assert!(package.list().is_empty());
    package.assert_clean();
}

/// Waits until a log of `package`'s says that a CLI's wait for its daemon
/// to be ready was kept at `at` milliseconds of its startup clock.
fn startup_kept(package: &Package, at: u64) {
    let line = format!("test hook: daemon readiness kept at {at} ms on a clock standing still");
    give_up::wait_for(&line, || {
        let said = |path: &std::path::PathBuf| {
            fs::read_to_string(path).unwrap_or_default().contains(&line)
        };
        package.logs().iter().any(said).then_some(())
    });
}

/// #19/#21.7/#25/#38: only hook-enabled debug siblings inject named pre-command
/// panic and never-ready startup faults. Both cross the actual launcher/CLI
/// readiness boundary, preserve production deadlines, report logs and clean up.
/// The no-hooks final archive runs all black-box tests, never these injections.
#[test]
fn debug_hook_startup_panic_and_never_ready_report_and_clean_up() {
    if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
        return;
    }
    for fault in ["panic", "never-ready"] {
        let package = Package::new();
        let report = package.isolation.home().join("must-not-spawn.json");
        let mut command = package.command("c2");
        command.args(["exec", "climon2-fixture", "report"]);
        command.arg(&report);
        command.env("CLIMON2_DAEMON_FAULT", fault);
        let startup = package.isolation.home().join("startup-clock");
        let clock = (fault == "never-ready").then(|| StillClock::stopped(startup.clone()));
        if fault == "never-ready" {
            // The product's own five seconds, on a clock that stands still until
            // the scenario moves it: the CLI keeps its readiness deadline on its
            // own clock (#1796).
            command.env("CLIMON2_CLI_CLOCK", &startup);
        }
        let mut terminal = Terminal::spawn(command, 40, 240).unwrap();
        if let Some(clock) = &clock {
            // A millisecond short of the five seconds the CLI still waits
            // for the daemon to be ready; at the five seconds it gives up.
            startup_kept(&package, 0);
            clock.set(4_999);
            startup_kept(&package, 4_999);
            assert!(
                !terminal.screen().contains("climon2: error:"),
                "gave up early"
            );
            clock.set(5_000);
        }
        assert_eq!(terminal.wait_exit().unwrap(), 125);
        assert_eq!(terminal.screen().matches("climon2: error:").count(), 1);
        assert!(terminal.screen().contains("(logs: "));
        drop(terminal);
        assert!(!report.exists(), "startup fault must precede the command");
        if fault == "panic" {
            assert!(package.logs().iter().any(|path| {
                path.file_name().unwrap() == "daemon.log"
                    && fs::read_to_string(path).unwrap().contains("panic")
            }));
        }
        package.assert_clean();
    }
}

/// #25/#28/#38: each installed role writes a header, CLI→client exec retains
/// PID, daemon links to that PID, and the general/session link survives exec.
/// TRACE enables real lifecycle events; WARN suppresses those same events in
/// both daemon and client without changing the always-present headers.
#[test]
fn installed_log_headers_links_and_filters_survive_exec_handoffs() {
    for filter in ["trace", "warn"] {
        let package = Package::new();
        let mut command = unhurried(&package, package.command("c2"));
        command.args(["exec", "climon2-fixture", "await-resize", "exit", "0"]);
        command.env("CLIMON2_LOG", filter);
        let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
        terminal.wait_for_text("resize-ready").unwrap();
        let client_pid = package.client_pid();
        let metadata = package.metadata();
        terminal.resize(31, 121).unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), 0);
        drop(terminal);
        let directory = package
            .isolation
            .climon2_home()
            .join("logs")
            .join(metadata.session_id.to_string());
        let cli = fs::read_to_string(directory.join("cli.log")).unwrap();
        let daemon = fs::read_to_string(directory.join("daemon.log")).unwrap();
        let clients: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("client"))
            .collect();
        assert_eq!(clients.len(), 1, "{clients:?}");
        assert!(clients[0].starts_with("client-"), "{clients:?}");
        assert!(
            clients[0].ends_with(&format!("Z-{client_pid}.log")),
            "{clients:?}"
        );
        let client = fs::read_to_string(directory.join(&clients[0])).unwrap();
        for (role, pid, log) in [
            ("cli", client_pid.to_string(), &cli),
            ("client", client_pid.to_string(), &client),
            ("daemon", metadata.daemon_pid.to_string(), &daemon),
        ] {
            let header = log.lines().next().unwrap();
            assert!(header.contains(&format!("role={role} pid={pid}")));
            assert!(header.contains(&format!("version={}", env!("CARGO_PKG_VERSION"))));
        }
        assert!(daemon.contains(&format!("cli_pid={client_pid}")));
        assert!(cli.contains("general_log="));
        let general: Vec<_> = package
            .logs()
            .into_iter()
            .filter(|path| path.parent().unwrap().file_name().unwrap() == "general")
            .collect();
        assert_eq!(general.len(), 1);
        assert!(cli.contains(general[0].to_str().unwrap()));
        let general = fs::read_to_string(&general[0]).unwrap();
        assert!(general.contains(&format!(
            "session {} started; continuing in",
            metadata.session_id
        )));
        assert!(general.contains(directory.join("cli.log").to_str().unwrap()));
        assert_eq!(client.contains("client attached"), filter == "trace");
        assert_eq!(daemon.contains("session ready"), filter == "trace");
        assert_eq!(
            cli.contains("handing off to version-matched client"),
            filter == "trace"
        );
        package.assert_clean();
    }
}

/// #19/#20/#38 and COM-01 (Contract after retirement): a slow pre-hello
/// peer plus invalid framing on unrelated raw sockets cannot starve the
/// actual installed client's input/output or the installed list's
/// concurrent probe. No raw peer becomes a controlling client, and the peer
/// that never sends a hello is closed at its deadline without a byte.
#[test]
fn installed_session_survives_raw_socket_abuse_and_pending_hello() {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::new();
    let mut terminal = launch_bash(&package, &bash);
    type_until(&mut terminal, "echo $((40+2))-raw\n", "42-raw");
    let metadata = package.metadata();
    let mut pending = UnixStream::connect(metadata.socket_path.to_string()).unwrap();
    give_up::limit_reads(&pending);
    for bytes in [
        vec![0, 0, 0, 0],
        vec![0, 16, 0, 1],
        vec![0, 0, 0, 2, 1, b'!'],
    ] {
        let mut attacker = UnixStream::connect(metadata.socket_path.to_string()).unwrap();
        give_up::limit_reads(&attacker);
        attacker.write_all(&bytes).unwrap();
        let mut response = Vec::new();
        attacker.read_to_end(&mut response).unwrap();
    }
    assert_eq!(package.list().len(), 1);
    terminal.send("echo $((6*9))-still-live\n").unwrap();
    terminal.wait_for_text("54-still-live").unwrap();
    let mut response = Vec::new();
    pending.read_to_end(&mut response).unwrap();
    assert_eq!(response, b"", "the pending peer was answered");
    drop(pending);
    terminal.send("exit 0\n").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    drop(terminal);
    package.assert_clean();
}

/// ADRs 0001/0002/0005/#26/#38/#39: from release two, the *actual* published
/// previous archive starts a held session, the current archive installs beside
/// it, and each real CLI lists both versions while their own real clients keep
/// returning exact statuses. First release has no invented previous binary.
#[test]
fn actual_previous_release_remains_live_across_current_archive_install() {
    let Some(package) = Package::previous_archive() else {
        eprintln!("first-release gate: no previous archive supplied; no compatibility fabricated");
        return;
    };
    let Some(bash) = controlled_bash() else {
        return;
    };
    let start = || {
        let mut terminal = launch_bash(&package, &bash);
        type_until(
            &mut terminal,
            "echo $((6*7))-upgrade-ready\n",
            "42-upgrade-ready",
        );
        terminal
    };
    let mut previous = start();
    let old = package.metadata();
    let old_client = package.client_pid();
    assert_ne!(old.climon2_version.to_string(), env!("CARGO_PKG_VERSION"));
    package.install_current_release();
    assert_eq!(package.client_pid(), old_client);
    let sessions = package.list();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["session_id"], old.session_id.to_string());
    let mut current = start();
    let sessions = package.list();
    assert_eq!(sessions.len(), 2);
    assert!(
        sessions
            .iter()
            .any(|session| session["climon2_version"] == old.climon2_version.to_string())
    );
    assert!(
        sessions
            .iter()
            .any(|session| session["climon2_version"] == env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        package
            .list_with_version(&old.climon2_version.to_string())
            .len(),
        2
    );
    previous.send("exit 7\n").unwrap();
    assert_eq!(previous.wait_exit().unwrap(), 7);
    drop(previous);
    assert_eq!(package.list().len(), 1);
    current.send("exit 9\n").unwrap();
    assert_eq!(current.wait_exit().unwrap(), 9);
    drop(current);
    assert!(package.list().is_empty());
    package.assert_clean();
    package.assert_archive_default_levels();
}

/// ADR 0001/#19/#25/#38: removing the installed version's client is detected
/// after genuine daemon readiness; the CLI's failed handoff names the version
/// and logs, and its armed startup owner does not leave a command or session.
#[test]
fn missing_installed_client_after_ready_is_diagnostic_and_cleans_command() {
    let package = Package::private();
    let client = package
        .executable_home()
        .join(env!("CARGO_PKG_VERSION"))
        .join("climon2-client");
    let saved = client.with_file_name("client-held-away");
    fs::rename(&client, &saved).unwrap();
    let script = "trap '' HUP; while :; do /bin/sleep 1; done";
    let mut terminal = launch(
        &package,
        "/bin/bash",
        &["--noprofile", "--norc", "-c", script],
    );
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    // Logged right after the daemon reports readiness, before it handles the CLI's SIGTERM.
    // A marker written by the command proves nothing: Ready follows its exec, not its script.
    let daemon_log = package
        .logs()
        .into_iter()
        .find(|path| path.ends_with("daemon.log"))
        .expect("session log");
    assert!(
        fs::read_to_string(daemon_log)
            .unwrap()
            .contains("session ready")
    );
    let screen = terminal.screen();
    assert_eq!(screen.matches("climon2: error:").count(), 1);
    terminal
        .wait_for_bytes(env!("CARGO_PKG_VERSION").as_bytes())
        .unwrap();
    terminal.wait_for_bytes(b"(logs: ").unwrap();
    drop(terminal);
    fs::rename(saved, client).unwrap();
    package.assert_clean();
    assert!(package.list().is_empty());
}

/// #21.17-20/#38: a hooked real installer crashes after publishing the launcher
/// while a real client owns a session; current still routes correctly, the
/// session remains usable, and the next real installer removes its staging.
/// This internal-only fault never substitutes binaries into final archives.
#[test]
fn debug_hook_mid_install_crash_recovers_without_stranding_live_client() {
    if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
        return;
    }
    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::private();
    let installer = package.executable_home().join("install");
    copy_executable(&climon2_test_term::bin_path("climon2-install"), &installer);
    let mut terminal = launch_bash(&package, &bash);
    type_until(
        &mut terminal,
        "echo $((6*7))-install-ready\n",
        "42-install-ready",
    );
    let session = package.metadata().session_id.to_string();
    let current = fs::read(package.executable_home().join("current")).unwrap();
    let invoke = |fault: Option<&str>| {
        let mut command = std::process::Command::new(&installer);
        command
            .env_clear()
            .env("HOME", package.isolation.home())
            .env("PATH", "/usr/bin:/bin")
            .args(["--dir"])
            .arg(package.executable_home());
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            command.env("LLVM_PROFILE_FILE", profile);
        }
        if let Some(fault) = fault {
            command.env("CLIMON2_TEST_INSTALL_FAULT", fault);
        }
        command.output().unwrap()
    };
    let failed = invoke(Some("crash:launcher-published"));
    assert_eq!(failed.status.code(), Some(86), "{failed:?}");
    assert_eq!(
        fs::read(package.executable_home().join("current")).unwrap(),
        current
    );
    assert!(
        package
            .executable_home()
            .join(".climon2-install-stage")
            .exists()
    );
    assert_eq!(package.list()[0]["session_id"], session);
    let recovered = invoke(None);
    assert!(recovered.status.success(), "{recovered:?}");
    assert!(
        !package
            .executable_home()
            .join(".climon2-install-stage")
            .exists()
    );
    terminal.send("echo $((7*8))-after-recovery\n").unwrap();
    terminal.wait_for_text("56-after-recovery").unwrap();
    terminal.send("exit 7\n").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 7);
    drop(terminal);
    assert!(package.list().is_empty());
    package.assert_clean();
}

/// Makes `path` an executable `script`. The script is written where nothing
/// runs it, and [`copy_executable`] copies it to `path`, so this process never
/// holds `path` open for writing.
fn executable_script(path: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let source = tempfile::NamedTempFile::new().unwrap();
    fs::write(source.path(), script).unwrap();
    fs::set_permissions(source.path(), fs::Permissions::from_mode(0o755)).unwrap();
    copy_executable(source.path(), path);
}

fn frozen_client_fixture(package: &Package, real: &Path, version: &str) -> String {
    format!(
        "#!/bin/bash\nset -eu\n[ \"$#\" -eq 3 ]\n[ \"$1\" = attach ]\n[ \"$2\" = --metadata ]\ncase \"$3\" in /*) ;; *) exit 77 ;; esac\n[ \"$CLIMON2_HOME\" = {} ]\n[ \"$CLIMON2_LOG\" = warn ]\nprintf '%s\\n' \"$1\" \"$2\" \"$3\" > \"$HOME/frozen-client-{version}\"\nexec {} \"$@\"\n",
        quote(&package.isolation.climon2_home().canonicalize().unwrap()),
        quote(real),
    )
}

/// ADRs 0001/0002/#28/#38: controlled compatibility fixtures independently reject
/// any client argv beyond `attach --metadata ABSOLUTE`, require home/filter in
/// environment, and identify which version was selected. A current handoff
/// retains a running client's old version; new sessions use their own version.
/// These explicitly synthetic fixtures are not a previous-release gate and are
/// never substituted into the final no-hooks archive.
#[test]
fn controlled_versions_route_their_own_frozen_client_across_current_handoff() {
    if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
        return;
    }
    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::private();
    // Every executable this test makes, and the installation, runs even
    // while another test thread forks (#1580).
    let mut forker = Forker::start();
    let old_version = env!("CARGO_PKG_VERSION");
    let old_folder = package.executable_home().join(old_version);
    // The real clients attach through their own version folder's library
    // (#101), so each one lives as `climon2-client` in a folder of its
    // session's release, beside that release's library.
    let real_home = package.isolation.home().join("real-clients");
    let real_client = |version: &str, library: &Path| {
        let folder = real_home.join(version);
        fs::create_dir_all(&folder).unwrap();
        copy_executable(
            &old_folder.join("client-real"),
            &folder.join("climon2-client"),
        );
        copy_executable(library, &folder.join(LIBRARY));
        folder.join("climon2-client")
    };
    fs::rename(
        old_folder.join("climon2-client"),
        old_folder.join("client-real"),
    )
    .unwrap();
    let real_old = real_client(old_version, &old_folder.join(LIBRARY));
    executable_script(
        &old_folder.join("climon2-client"),
        &frozen_client_fixture(&package, &real_old, old_version),
    );
    let start = || {
        let mut command = unhurried(&package, package.command("c2"));
        command.arg("exec");
        command.arg(&bash);
        command.args(["--noprofile", "--norc", "-i"]);
        command.env("CLIMON2_LOG", "warn");
        command.env("PS1", "PACKAGED> ");
        let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
        terminal.wait_for_text("PACKAGED> ").unwrap();
        type_until(
            &mut terminal,
            "echo $((6*7))-version-ready\n",
            "42-version-ready",
        );
        terminal
    };
    let mut old = start();
    let old_id = package.metadata().session_id.to_string();
    assert_eq!(
        fs::read_to_string(
            package
                .isolation
                .home()
                .join(format!("frozen-client-{old_version}"))
        )
        .unwrap(),
        format!(
            "attach\n--metadata\n{}\n",
            package
                .isolation
                .climon2_home()
                .canonicalize()
                .unwrap()
                .join("sessions")
                .join(format!("{old_id}.pty"))
                .display()
        )
    );
    // The second-release fixture's library describes its own release.
    let fixture_version = second_release::VERSION;
    let fixture_library = second_release::library(bin_path("climon2-cli").parent().unwrap());
    let payload_root = package.isolation.home().join("controlled-payload");
    let fixture_folder = payload_root.join(fixture_version);
    fs::create_dir_all(&fixture_folder).unwrap();
    copy_executable(
        &package.executable_home().join("c2"),
        &payload_root.join("c2"),
    );
    for binary in [
        "climon2-cli",
        "climon2-daemon",
        "climon2-monitor",
        "climon2-relay",
        "climon2-transport-tailscale",
        "climon2-transport-tailscale.toml",
        "climon2-transport-devtunnel",
        "climon2-transport-devtunnel.toml",
        "climon2-transport-ngrok",
        "climon2-transport-ngrok.toml",
    ] {
        copy_executable(&old_folder.join(binary), &fixture_folder.join(binary));
    }
    copy_executable(&fixture_library, &fixture_folder.join(LIBRARY));
    let real_fixture = real_client(fixture_version, &fixture_library);
    executable_script(
        &fixture_folder.join("climon2-client"),
        &frozen_client_fixture(&package, &real_fixture, fixture_version),
    );
    // That release's own installer, a process of its own, installs it.
    copy_executable(
        &bin_path(second_release::INSTALLER),
        &payload_root.join("install"),
    );
    run_installer(&payload_root, &package.executable_home());
    assert_eq!(package.list()[0]["session_id"], old_id);
    let mut new = start();
    forker.stop();
    let sessions = package.list();
    assert_eq!(sessions.len(), 2);
    assert!(
        sessions
            .iter()
            .any(|session| session["climon2_version"] == fixture_version)
    );
    assert_eq!(package.list_with_version(old_version).len(), 2);
    let proof = fs::read_to_string(
        package
            .isolation
            .home()
            .join(format!("frozen-client-{fixture_version}")),
    )
    .unwrap();
    let invocation: Vec<_> = proof.lines().collect();
    assert_eq!(invocation.len(), 3);
    assert_eq!(&invocation[..2], ["attach", "--metadata"]);
    assert!(Path::new(invocation[2]).is_absolute());
    let routed = climon2_core::metadata::SessionMetadata::from_json(
        Path::new(invocation[2]),
        &fs::read(invocation[2]).unwrap(),
    )
    .unwrap();
    assert_eq!(routed.climon2_version.to_string(), fixture_version);
    old.send("exit 7\n").unwrap();
    assert_eq!(old.wait_exit().unwrap(), 7);
    drop(old);
    assert_eq!(package.list().len(), 1);
    new.send("exit 9\n").unwrap();
    assert_eq!(new.wait_exit().unwrap(), 9);
    drop(new);
    assert!(package.list().is_empty());
    package.assert_clean();
}

/// #19/#25/#28/#38: a hooked client panic after the real exec handoff is a
/// single safe diagnostic with the session-log suffix; static panic capture
/// survives and the actual daemon applies leave policy without an orphan.
#[test]
fn debug_hook_client_panic_after_exec_logs_and_uses_daemon_leave_policy() {
    if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
        return;
    }
    let package = Package::new();
    let mut command = unhurried(&package, package.command("c2"));
    command.args(["exec", "climon2-fixture", "await-resize", "exit", "0"]);
    command.env("CLIMON2_CLIENT_FAULT", "panic");
    let mut terminal = Terminal::spawn(command, 30, 240).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    assert_eq!(terminal.screen().matches("climon2: error:").count(), 1);
    terminal.wait_for_bytes(b"client panicked").unwrap();
    terminal.wait_for_bytes(b"(logs: ").unwrap();
    drop(terminal);
    package.assert_clean();
    assert!(package.logs().iter().any(|path| {
        let name = path.file_name().unwrap().to_str().unwrap();
        name.starts_with("client-") && fs::read_to_string(path).unwrap().contains("client panic")
    }));
}

/// #1556: a scenario on a program built without its test hooks waits out
/// [`TIMEOUT`] for a fault or a hook clock that never acts, so a workspace
/// installation names every such program at once. The workspace's own
/// holds none, a release archive's holds only plain ones, and a version
/// folder with one plain program names that one.
#[test]
fn an_installation_names_its_programs_built_without_test_hooks() {
    let package = Package::new();
    let installed = package.executable_home().join(env!("CARGO_PKG_VERSION"));
    let plain = support::unhooked(&installed);
    let archive = std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some();
    let files = support::hooked_files();
    assert_eq!(plain.len(), [0, files.len()][usize::from(archive)]);
    let folder = package.isolation.home().join("version");
    fs::create_dir(&folder).unwrap();
    for name in &files {
        let marker =
            [&b"CLIMON2_TEST_HOOKS_ENABLED"[..], b""][usize::from(name == "climon2-monitor")];
        fs::write(folder.join(name), [b"program ", marker].concat()).unwrap();
    }
    assert_eq!(support::unhooked(&folder), [folder.join("climon2-monitor")]);
    package.assert_clean();
}
