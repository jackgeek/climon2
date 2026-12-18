//! #600: `c2 exec --name`, `--color` and `--note` through the packaged CLI
//! and a real session daemon, read back with `c2 list`.
use super::*;

const NAMED: [&str; 6] = [
    "--name",
    "api server",
    "--color",
    "bright-cyan",
    "--note",
    "Deploys from main.\r\nAsk Sam.",
];

/// `c2 <args>` as a script runs it, with no terminal.
fn scripted(layout: &Layout, args: &[&str]) -> std::process::Output {
    layout
        .process()
        .env("PATH", "/usr/bin:/bin")
        .env("CLIMON2_TEST_ID", layout.marker())
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The one session `c2 list` shows has what [`NAMED`] asks for, its note's
/// line ending as the wire allows it, and its table row has the name. The
/// session metadata file (ADR 0005, ADR 0015) has none of the three.
fn assert_named(layout: &Layout) -> String {
    let listed = scripted(layout, &["list", "--json"]);
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    let [session] = sessions.as_array().unwrap().as_slice() else {
        panic!("{sessions}");
    };
    let annotations = ["name", "color", "note"].map(|key| session[key].as_str().unwrap());
    let note = "Deploys from main.\nAsk Sam.";
    assert_eq!(annotations, ["api server", "bright-cyan", note]);
    let table = text(&scripted(layout, &["list"]).stdout);
    assert!(table.lines().last().unwrap().contains("  api server  "));
    let id = session["session_id"].as_str().unwrap();
    let file = layout.home().join("sessions").join(format!("{id}.pty"));
    let metadata = fs::read_to_string(file).unwrap();
    for value in ["api server", "bright-cyan", "Ask Sam"] {
        assert!(!metadata.contains(value), "{metadata}");
    }
    id.to_owned()
}

/// A nested start still asks first, and the session Enter starts has its
/// annotations.
#[test]
fn a_nested_start_asks_first_then_starts_with_its_annotations() {
    let layout = Layout::new();
    let mut terminal = nested_exec(&layout, &NAMED);
    terminal.wait_for_text(PROMPT, TIMEOUT).unwrap();
    assert_eq!(session_traces(&layout), Vec::<String>::new());
    terminal.send("\r").unwrap();
    terminal.wait_for_text("FIXTURE_READY", TIMEOUT).unwrap();
    assert_named(&layout);
    end_hold(&mut terminal);
    layout.clean();
}

/// `--detached` starts the session with its annotations set by the time it
/// prints the ID, and still warns that it is nested.
#[test]
fn a_detached_start_has_its_annotations_once_its_id_is_printed() {
    let layout = Layout::new();
    let [printed, errors] = ["printed", "errors"].map(|name| layout.directory.path().join(name));
    let mut terminal = nested_shell(
        &layout,
        r#"cli=$0 fixture=$1 printed=$2 errors=$3; shift 3; "$cli" exec --detached "$@" "$fixture" hold </dev/null >"$printed" 2>"$errors""#,
        &[
            &[printed.as_os_str(), errors.as_os_str()][..],
            &NAMED.map(OsStr::new),
        ]
        .concat(),
    );
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    assert_eq!(
        fs::read_to_string(errors).unwrap(),
        format!("{NESTED_WARNING}\n")
    );
    let id = assert_named(&layout);
    assert_eq!(fs::read_to_string(printed).unwrap(), format!("{id}\n"));
    assert_eq!(
        kill_session(&layout, &id),
        (0, String::new(), String::new())
    );
    layout.clean();
}

/// A value the daemon would refuse is a usage error before anything is
/// asked, created or logged. The message names the option's annotation and
/// never its value.
#[test]
fn a_bad_annotation_is_refused_before_anything_starts() {
    let layout = Layout::new();
    let long = "SECRET".repeat(700);
    for (option, value, message) in [
        (
            "--name",
            "SECRET\u{1b}[31m",
            "name is not 1 to 64 characters without control characters",
        ),
        ("--color", "SECRET", "color is not a colour token"),
        (
            "--note",
            &long,
            "note is not 1 to 4,096 bytes without control characters but line feed and tab",
        ),
    ] {
        for start in ["--detached", "--keep"] {
            let output = scripted(&layout, &["exec", start, option, value, "true"]);
            assert_eq!(output.status.code(), Some(2), "{option} {start}");
            assert!(output.stdout.is_empty(), "{option} {start}");
            let stderr = text(&output.stderr);
            let first = stderr.lines().next().unwrap();
            assert_eq!(first, format!("climon2: error: {message}"));
            assert!(!stderr.contains("SECRET"), "{stderr}");
            assert!(!layout.home().exists(), "{option} {start}");
        }
    }
    layout.clean();
}

/// A session never starts without its annotations and says nothing: when its
/// daemon cannot use them, `exec` fails, says why, and leaves no session.
#[test]
fn exec_fails_when_the_daemon_cannot_set_the_annotations() {
    use std::os::unix::fs::PermissionsExt;
    let layout = Layout::private();
    let daemon = layout.installation.version().join("climon2-daemon");
    let real = layout.directory.path().join("real-daemon");
    fs::rename(&daemon, &real).unwrap();
    let script = format!(
        "#!/bin/sh\nCLIMON2_SESSION_ANNOTATIONS=unusable exec '{}' \"$@\"\n",
        real.display()
    );
    fs::write(&daemon, script).unwrap();
    fs::set_permissions(&daemon, fs::Permissions::from_mode(0o755)).unwrap();
    let output = scripted(
        &layout,
        &["exec", "--nested", "--detached", "--name", "api", "true"],
    );
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = text(&output.stderr);
    let expected = "climon2: error: cannot set the session's name, colour or note";
    assert!(stderr.starts_with(expected), "{stderr}");
    layout.clean();
}
