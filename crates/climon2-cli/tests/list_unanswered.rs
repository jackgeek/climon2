//! #2292: `c2 list` says when a session did not answer, on every platform. The
//! two seconds it waits pass only on the CLI's hook clock, which the test moves.
use climon2_core::{
    metadata::SessionMetadata,
    protocol::{Frame, write_frame},
};
use std::{fs, net::Shutdown, path::Path};

#[path = "support/probed.rs"]
mod probed;
use probed::{Home, Peer, serve};

/// What `c2 list` prints when `silent` has had its hello, `other`'s probe is
/// over, and two seconds then pass. It still waits 1 ms before that.
fn list_after_two_seconds(home: &Home, arguments: &[&str], silent: &Peer, other: Peer) -> String {
    let mut listing = home.start(&[&["list"], arguments].concat());
    silent.hear();
    other.end();
    listing.reach(1_999);
    listing.set(2_000);
    let output = listing.end();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// Serves `session` with a hello reply that carries a state and a name.
fn answering(session: &SessionMetadata) -> Peer {
    let reply = serde_json::json!({
        "session_id": session.session_id, "climon2_version": "0.1.0", "protocol": 1,
        "capabilities": ["state-v1"],
        "state": {"lifecycle": "detached", "attachments": 0, "controlled": false},
        "annotations": {"name": "api", "color": null, "note": null},
    });
    let reply = Frame::new(1, serde_json::to_vec(&reply).unwrap()).unwrap();
    serve(session, move |stream| write_frame(stream, &reply).unwrap())
}

/// A session whose daemon says nothing for two seconds is listed, in its place
/// by age, as one that did not answer; its record and socket are kept.
#[test]
fn a_session_that_does_not_answer_in_two_seconds_is_listed_as_unanswered() {
    let home = Home::new();
    let [live, silent] = [1, 2].map(|suffix| home.record(suffix));
    let ids = [&silent, &live].map(|session| session.session_id.as_str());

    let held = serve(&silent, |_| {});
    let table = list_after_two_seconds(&home, &[], &held, answering(&live));
    held.end();
    fs::remove_file(silent.socket_path.as_str()).unwrap();
    fs::remove_file(live.socket_path.as_str()).unwrap();
    let rows: Vec<Vec<&str>> = table
        .lines()
        .map(|line| line.split_whitespace().collect())
        .collect();
    assert_eq!(rows.len(), 3, "{table}");
    assert_eq!([rows[1][0], rows[2][0]], ids, "{table}");
    // After the ID, the date and the time.
    assert_eq!(rows[1][3..], ["0.1.0", "unanswered", "-", "-", "bash"]);
    assert_eq!(rows[2][3..], ["0.1.0", "detached", "0", "api", "bash"]);

    let held = serve(&silent, |_| {});
    let json = list_after_two_seconds(&home, &["--json"], &held, answering(&live));
    held.end();
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut expected = [&silent, &live].map(|session| serde_json::to_value(session).unwrap());
    for (session, answered) in expected.iter_mut().zip([false, true]) {
        session["answered"] = answered.into();
        for key in ["state", "name", "color", "note"] {
            session[key] = serde_json::Value::Null;
        }
    }
    expected[1]["state"] =
        serde_json::json!({"lifecycle": "detached", "attachments": 0, "controlled": false});
    expected[1]["name"] = "api".into();
    assert_eq!(json, serde_json::json!(expected));

    assert!(home.file(&silent).exists());
    assert!(Path::new(silent.socket_path.as_str()).exists());
}

/// A session that has ended is not one that did not answer: neither one whose
/// daemon closes the connection without an answer, as one that ends during the
/// probe does, nor one whose daemon is gone.
#[test]
fn a_session_that_has_ended_is_not_listed_as_unanswered() {
    let home = Home::new();
    let [mut gone, ending, silent] = [1, 2, 3].map(|suffix| home.record(suffix));
    // This process's PID, but not its start: an earlier process's.
    gone.daemon_start_time = 0;
    if let Some(identity) = &mut gone.daemon_linux_identity {
        identity.start_ticks = 0;
    }
    home.save(&gone);

    let held = serve(&silent, |_| {});
    let ended = serve(&ending, |stream| stream.shutdown(Shutdown::Write).unwrap());
    let table = list_after_two_seconds(&home, &[], &held, ended);
    held.end();

    assert_eq!(table.lines().count(), 2, "{table}");
    assert!(table.contains(silent.session_id.as_str()), "{table}");
    assert!(!home.file(&gone).exists(), "an ended session's record");
}
