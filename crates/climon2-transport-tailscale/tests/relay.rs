//! The relay end line by line, with no process: what the plugin asks to be
//! run, what it tells its host, and when. `tests/relay_runs.rs` runs it
//! with the provider stand-in.
mod support;

use climon2_plugin_base::{Ask, Run, RunEnd};
use serde_json::{Value, json};
use std::{net::TcpListener, time::Duration};
use support::{
    Bare, NAME, NOTHING, PATIENCE, POLL, PORT, SERVE, SERVES, STATUS, needed, not_the_operator,
    retrying, up_at,
};

const EXITED: RunEnd = RunEnd::Exited(Some(1));
const SECOND: Duration = Duration::from_secs(1);

/// Tailscale in the state `backend`, on a machine of `name` and `address`.
fn status(backend: &str, name: &str, address: &str) -> Value {
    let machine = json!({"DNSName": name, "TailscaleIPs": [address]});
    json!({"BackendState": backend, "Self": machine})
}

/// Tailscale running on a machine whose address there is not this one's.
fn running() -> Value {
    status("Running", &format!("{NAME}."), "100.64.0.5")
}

fn stopped() -> Value {
    status("Stopped", &format!("{NAME}."), "100.64.0.5")
}

const OFF: &str = "Tailscale is turned off on this machine; \
                   turn it on in its app or with: tailscale up";

fn unserved(line: &str) -> Value {
    let message = format!("Tailscale did not serve the port{line}");
    retrying("provider-error", &message)
}

/// The plugin with Tailscale running, and the forward it asked for.
fn asked() -> (Bare, Run) {
    let mut bare = Bare::forwarding(PORT, json!({}));
    assert_eq!(bare.status(&running()), NOTHING);
    let serve = bare.asked(SERVE);
    bare.rests();
    (bare, serve)
}

/// The same, once the forward works.
fn served() -> (Bare, Run) {
    let (mut bare, serve) = asked();
    bare.prints(serve, SERVES);
    assert_eq!(bare.said(), [up_at(NAME, PORT)]);
    (bare, serve)
}

/// The forward asked for `after` from now, not sooner and not later. The
/// statuses asked for in between are answered.
fn serves_again(bare: &mut Bare, after: Duration) -> Run {
    let due = bare.now + after;
    let mut serve = None;
    while serve.is_none() {
        assert!(bare.now < due, "no forward was asked for");
        let wakes = bare.session.wakes().unwrap();
        bare.now = wakes.clamp(bare.now, due);
        bare.session.wake(bare.now);
        while let Some(ask) = bare.session.asked() {
            let Ask::Start(run, command, _) = ask else {
                panic!("a run was ended");
            };
            let arguments: Vec<_> = command.get_args().collect();
            if arguments == STATUS {
                bare.answers(run, &running().to_string());
            } else {
                assert_eq!(arguments, SERVE);
                assert_eq!(bare.now, due);
                serve = Some(run);
            }
        }
    }
    assert_eq!(bare.said(), NOTHING);
    serve.unwrap()
}

/// TS-02: the relay is on loopback, so its port is forwarded, once. Nothing
/// is `up` before Tailscale says that it serves.
#[test]
fn ts_02_the_port_is_forwarded_once_and_reported_when_tailscale_serves() {
    let (mut bare, serve) = asked();
    for line in [
        "",
        "Available within your tailnet:",
        "|-- tcp://elsewhere:1",
    ] {
        bare.prints(serve, line);
    }
    assert_eq!(bare.said(), NOTHING);
    bare.prints(serve, SERVES);
    assert_eq!(bare.said(), [up_at(NAME, PORT)]);
    assert_eq!(bare.poll(&running()), NOTHING);
    bare.rests();
    // What it said before it served is not why it ends.
    bare.ends(serve, EXITED);
    assert_eq!(bare.said(), [unserved("")]);
}

/// TS-02: `funnel` and `https_port` are the web role's: with both the
/// forward is the same.
#[test]
fn ts_02_the_options_of_the_web_role_change_nothing() {
    let options = json!({"funnel": true, "https_port": 8443});
    let mut bare = Bare::forwarding(PORT, options);
    assert_eq!(bare.status(&running()), NOTHING);
    let serve = bare.asked(SERVE);
    bare.prints(serve, SERVES);
    assert_eq!(bare.said(), [up_at(NAME, PORT)]);
    bare.rests();
}

/// TS-02: a relay that listens at the machine's own tailnet address is
/// reported and not forwarded, for as long as it does.
#[test]
fn ts_02_a_relay_in_the_tailnet_itself_is_only_reported() {
    let relay = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = relay.local_addr().unwrap().port();
    let here = status("Running", &format!("{NAME}."), "127.0.0.1");
    let mut bare = Bare::forwarding(port, json!({}));
    assert_eq!(bare.status(&here), [up_at(NAME, port)]);
    bare.rests();
    assert_eq!(bare.poll(&here), NOTHING);
    bare.rests();
    // Something else had the place, and has let go of it.
    drop(relay);
    let starting = support::state(json!({"state": "starting"}));
    assert_eq!(bare.poll(&here), [starting]);
    let forward = [format!("--tcp={port}"), format!("tcp://127.0.0.1:{port}")];
    let serve = bare.asked(&["serve", &forward[0], &forward[1]]);
    bare.prints(serve, SERVES);
    assert_eq!(bare.said(), [up_at(NAME, port)]);
}

/// The forward ends when Tailscale says that it does not run, and begins
/// anew when it does.
#[test]
fn a_forward_ends_when_tailscale_is_turned_off_and_comes_back_with_it() {
    let (mut bare, serve) = served();
    assert_eq!(bare.poll(&stopped()), [retrying("provider-error", OFF)]);
    assert_eq!(bare.ended(), serve);
    bare.rests();
    assert_eq!(bare.poll(&stopped()), NOTHING);
    bare.rests();
    let starting = support::state(json!({"state": "starting"}));
    assert_eq!(bare.poll(&running()), [starting]);
    let serve = bare.asked(SERVE);
    bare.prints(serve, SERVES);
    assert_eq!(bare.said(), [up_at(NAME, PORT)]);
    let expired = json!({"BackendState": "Running", "Self": {"Expired": true}});
    assert_eq!(bare.poll(&expired), [needed(None)]);
    assert_eq!(bare.ended(), serve);
}

/// A status that does not come says nothing of the forward: the links
/// through it are left alone.
#[test]
fn a_status_that_does_not_come_leaves_the_forward_alone() {
    let (mut bare, serve) = served();
    bare.acts(POLL);
    let run = bare.asked(STATUS);
    bare.ends(run, EXITED);
    let silent = retrying("provider-error", "Tailscale did not answer");
    assert_eq!(bare.said(), [silent]);
    bare.rests();
    assert_eq!(bare.poll(&running()), [up_at(NAME, PORT)]);
    bare.rests();
    bare.ends(serve, EXITED);
    assert_eq!(bare.said(), [unserved("")]);
}

/// A new name of the machine's is told, and the forward stays.
#[test]
fn a_new_name_is_reported_and_a_machine_without_one_is_not_up() {
    let (mut bare, _) = served();
    let renamed = status("Running", "New-Name.tail0a1b2.ts.net.", "100.64.0.5");
    let named = up_at("new-name.tail0a1b2.ts.net", PORT);
    assert_eq!(bare.poll(&renamed), [named]);
    let nameless = "Tailscale gives this machine no name in your tailnet";
    let nameless = retrying("provider-error", nameless);
    assert_eq!(bare.poll(&status("Running", "", "100.64.0.5")), [nameless]);
    assert_eq!(bare.poll(&json!({"BackendState": "Running"})), NOTHING);
    bare.rests();
}

/// Tailscale's own last line reaches the user, cut, and the wait before the
/// next forward doubles from 1 second to 60.
#[test]
fn a_forward_that_fails_is_tried_again_after_1_second_doubling_to_60() {
    let (mut bare, mut serve) = asked();
    let taken = "sending serve config: updating config: listener already exists for port 49152";
    let long = "x".repeat(301);
    for (nth, wait) in [1, 2, 4, 8, 16, 32, 60, 60].into_iter().enumerate() {
        bare.prints(serve, "Warning: something else");
        bare.prints(serve, taken);
        bare.prints(serve, "");
        bare.ends(serve, EXITED);
        let said = [unserved(&format!(": {taken}"))];
        assert_eq!(bare.said(), said[..usize::from(nth == 0)]);
        serve = serves_again(&mut bare, wait * SECOND);
    }
    bare.prints(serve, &long);
    bare.ends(serve, EXITED);
    assert_eq!(bare.said(), [unserved(&format!(": {}", &long[1..]))]);
}

/// The wait is the first again only once a forward has lasted 60 seconds.
#[test]
fn a_forward_that_lasted_a_minute_is_tried_again_at_once() {
    let (mut bare, serve) = served();
    bare.now += Duration::from_millis(59_999);
    bare.ends(serve, EXITED);
    assert_eq!(bare.said(), [unserved("")]);
    let serve = serves_again(&mut bare, SECOND);
    bare.prints(serve, SERVES);
    bare.said();
    bare.now += Duration::from_millis(59_999);
    bare.ends(serve, EXITED);
    assert_eq!(bare.said(), [unserved("")]);
    let serve = serves_again(&mut bare, 2 * SECOND);
    bare.prints(serve, SERVES);
    bare.said();
    bare.now += Duration::from_secs(60);
    bare.ends(serve, EXITED);
    assert_eq!(bare.said(), [unserved("")]);
    serves_again(&mut bare, SECOND);
}

/// Tailscale waits for something and never says that it serves.
#[test]
fn a_forward_that_does_not_begin_within_15_seconds_is_ended() {
    let (mut bare, serve) = asked();
    bare.prints(serve, "Serve is not enabled on your tailnet.");
    for _ in 0..2 {
        assert_eq!(bare.poll(&running()), NOTHING);
        bare.rests();
    }
    bare.now += PATIENCE - 2 * POLL - support::MILLISECOND;
    bare.session.wake(bare.now);
    bare.rests();
    bare.now += support::MILLISECOND;
    bare.session.wake(bare.now);
    // The status that is due as well.
    let line = ": Serve is not enabled on your tailnet.";
    let mut runs = [bare.session.asked(), bare.session.asked()];
    runs.sort_by_key(|ask| matches!(ask, Some(Ask::Start(..))));
    assert!(matches!(runs[0], Some(Ask::End(run)) if run == serve));
    assert_eq!(bare.said(), [unserved(line)]);
}

/// A user whom Tailscale lets serve nothing is told what to do, once.
#[test]
fn a_refusal_for_lack_of_permission_names_the_operator_setting() {
    let (mut bare, serve) = asked();
    bare.prints(
        serve,
        "sending serve config: Access denied: serve config denied",
    );
    bare.prints(serve, "Use 'sudo tailscale serve'.");
    bare.ends(serve, EXITED);
    let refused = retrying("provider-error", &not_the_operator());
    assert_eq!(bare.said(), [refused]);
    let serve = serves_again(&mut bare, SECOND);
    bare.prints(serve, SERVES);
    assert_eq!(bare.said(), [up_at(NAME, PORT)]);
}
