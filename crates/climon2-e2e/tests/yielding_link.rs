//! Control follows showing across a monitor link (ADR 0019; #1312),
//! through a packaged hub monitor and a packaged relay in two homes, with
//! real session daemons behind the relay. The hub monitor yields a remote
//! session it stops showing, as it does a local one, and a remote session
//! that ends while yielded shows its last screen.
//!
//! STR-11 and STR-12 in the links' acceptance table.
//! Nothing here waits on real time: each step waits for its effect.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, give_up};
use serde_json::{Value, json};
use std::fs;
use support::{
    Package,
    pair::{hub_monitor, hub_size, leave, lists},
    remote::{RELAYED, enter, finish, kept, linked, received_by, sessions_until, shows, watched},
};

const NO_CONTENT: &str = "No terminal content is available.";

/// What the session daemon says of a session with no attachment: the
/// relay's client is a passive monitor connection, which is none.
fn free() -> Value {
    json!({"lifecycle": "detached", "attachments": 0, "controlled": false})
}

/// What the session daemon says of a session its one attachment, the
/// relay's client, controls for the hub monitor.
fn controlled() -> Value {
    json!({"lifecycle": "attached", "attachments": 1, "controlled": true})
}

/// Waits until the daemon of session `id` reports `expected` as its state.
fn state_is(package: &Package, id: &str, expected: &Value) {
    let state = || {
        let listed = package.list();
        let session = listed.iter().find(|session| session["session_id"] == id);
        session.map(|session| session["state"].clone())
    };
    if give_up::poll_for(|| (state().as_ref() == Some(expected)).then_some(())).is_none() {
        panic!("{id} is {:?}, not {expected}", state());
    }
}

/// Selects the remote session `title` in the hub monitor and waits until
/// it shows the session at the hub monitor's size, which it does only as
/// the session's controller, and its top row says it controls the session:
/// keys typed while it still says Restoring are discarded, whatever the
/// session's daemon reports by then.
fn controls(monitor: &mut Terminal, title: &str) {
    enter(monitor, title);
    let controlling = |screen: &str| {
        let top = screen.lines().next().unwrap_or_default();
        support::names(top, title) && top.contains("   Controlling")
    };
    if monitor.wait_for_screen(controlling).is_err() {
        panic!("{title} not controlled:\n{}", monitor.screen());
    }
    shows(monitor, &hub_size());
}

/// STR-11 (Pair): the hub monitor controls Alpha, then
/// chooses Beta. Alpha's daemon then reports no attachment and no
/// controller, where before #1312 the hub monitor kept its control in the
/// background, and keys reach only the session shown. Choosing Alpha again
/// takes control of it.
#[test]
fn a_remote_session_the_hub_monitor_stops_showing_is_yielded() {
    let (hub, relay) = linked(&["yak"]);
    let alpha = watched(&relay.package, "Alpha");
    let beta = watched(&relay.package, "Beta");
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["Alpha"], &["Beta"], &[RELAYED]]);
    controls(&mut monitor, "Alpha");
    state_is(&relay.package, &alpha, &controlled());

    controls(&mut monitor, "Beta");
    state_is(&relay.package, &alpha, &free());
    state_is(&relay.package, &beta, &controlled());
    monitor.send("b").unwrap();
    received_by(&relay.package, "Beta", b"b");
    received_by(&relay.package, "Alpha", b"");

    controls(&mut monitor, "Alpha");
    state_is(&relay.package, &alpha, &controlled());
    state_is(&relay.package, &beta, &free());
    monitor.send("a").unwrap();
    received_by(&relay.package, "Alpha", b"a");
    received_by(&relay.package, "Beta", b"b");

    leave(monitor);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// A kept session that shows `RUNS` on its second row, as the read-only
/// history tab covers the first, and once `$HOME/<name>` exists shows
/// `LATER` on its next row and ends.
fn ending(package: &Package, title: &str, name: &str) -> String {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007\\r\\nRUNS'; \
         until [ -e \"$HOME/{name}\" ]; do sleep 0.05; done; printf '\\r\\nLATER'"
    );
    kept(package, &script)
}

/// Finds the ended session `title` in the session finder and chooses it.
fn chooses_ended(monitor: &mut Terminal, title: &str) {
    monitor.send("\x07").unwrap();
    monitor.send(title).unwrap();
    lists(monitor, &[&["Succeeded", title]]);
    monitor.send("\x1b[B").unwrap();
    monitor.send("\r").unwrap();
}

/// STR-12 (Pair, #1913 across a link): a remote session
/// whose command ends while the hub monitor has yielded it shows its
/// outcome and its last screen, with what it printed after the yield,
/// read-only as any ended session's.
#[test]
fn a_remote_session_that_ends_while_yielded_shows_its_last_screen() {
    let (hub, relay) = linked(&["yak"]);
    let shown = ending(&relay.package, "Shown", "end");
    watched(&relay.package, "Beta");
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["Beta"], &["Shown"], &[RELAYED]]);
    enter(&mut monitor, "Shown");
    shows(&mut monitor, "RUNS");
    state_is(&relay.package, &shown, &controlled());
    controls(&mut monitor, "Beta");
    state_is(&relay.package, &shown, &free());

    fs::write(relay.package.isolation.home().join("end"), b"").unwrap();
    // Beta and the session the relay's home started with are left.
    sessions_until(&relay.package, |sessions| sessions.len() == 2);
    chooses_ended(&mut monitor, "Shown");
    shows(&mut monitor, "LATER");
    let screen = monitor.screen();
    assert!(screen.contains("RUNS"), "{screen}");
    assert!(!screen.contains(NO_CONTENT), "{screen}");

    leave(monitor);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}
