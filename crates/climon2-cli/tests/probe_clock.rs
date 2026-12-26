//! #2324: `c2 attach` and `c2 kill` wait two seconds for the session they are
//! given to answer, on every platform. The two seconds pass only on the CLI's
//! hook clock, which the test moves, so a loaded machine cannot use them up.
use climon2_core::protocol::{Frame, write_frame};
use std::sync::mpsc::channel;

#[path = "support/probed.rs"]
mod probed;
use probed::{Home, serve};

#[test]
fn attach_waits_two_seconds_for_its_session_to_answer() {
    assert_waits_two_seconds("attach", "does not support attach and client startup");
}

#[test]
fn kill_waits_two_seconds_for_its_session_to_answer() {
    assert_waits_two_seconds("kill", "does not support kill");
}

/// `c2 <command>` finds a session whose daemon answers 1 ms short of two
/// seconds, and says of one that has not answered at two seconds that it did
/// not. The first answers as an old daemon does, with no capabilities, so the
/// command refuses it as `unsupported` and starts no client.
fn assert_waits_two_seconds(command: &str, unsupported: &str) {
    let home = Home::new();
    let [late, silent] = [1, 2].map(|suffix| home.record(suffix));

    let (release, released) = channel();
    let reply = serde_json::json!({
        "session_id": late.session_id, "climon2_version": "0.1.0", "protocol": 1,
    });
    let reply = Frame::new(1, serde_json::to_vec(&reply).unwrap()).unwrap();
    let peer = serve(&late, move |stream| {
        // A test that has failed never releases it.
        if released.recv().is_ok() {
            write_frame(stream, &reply).unwrap();
        }
    });
    let mut running = home.start(&[command, late.session_id.as_str()]);
    peer.hear();
    running.reach(1_999);
    release.send(()).unwrap();
    assert_refused(running.end(), &format!("{} {unsupported}", late.session_id));
    peer.end();

    let peer = serve(&silent, |_| {});
    let mut running = home.start(&[command, silent.session_id.as_str()]);
    peer.hear();
    running.reach(1_999);
    running.set(2_000);
    let unanswered = format!(
        "{} did not answer: session probe timed out",
        silent.session_id
    );
    assert_refused(running.end(), &unanswered);
    peer.end();
}

/// The command ended with 125, saying `why` of its session.
fn assert_refused(output: std::process::Output, why: &str) {
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    let error = String::from_utf8(output.stderr).unwrap();
    let expected = format!("climon2: error: session {why}");
    assert!(error.starts_with(&expected), "{error}");
}
