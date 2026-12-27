//! The relay end over pipes, with no host's code: a provider stand-in plays
//! `tailscale` 1.104.2, and the plugin's clock is the test's.
//! `tests/relay.rs` holds the forward to its times.
mod support;

use climon2_provider_stand_in::End;
use serde_json::json;
use std::time::Duration;
use support::{
    ADDRESS, LOGIN, NAME, NOTHING, PORT, Relay, SERVE, SIGN_IN, STATUS, needed, not_the_operator,
    retrying, script, show, up_at,
};

/// TS-02 and TS-05: the forward is one foreground `serve` and ends with the
/// plugin, told to stop or not. The tailnet of the script has no HTTPS
/// certificates, and nothing is prompted.
#[test]
fn ts_02_ts_05_the_forward_runs_in_the_foreground_and_ends_with_the_plugin() {
    for stop in [true, false] {
        let mut relay = Relay::new("status-running", "serve");
        assert_eq!(relay.served.next(), up_at(NAME, PORT));
        let serve = relay.provider.wait_for_call(&["serve"], 1);
        assert_eq!(serve.arguments(), SERVE);
        assert_eq!(serve.environment("TAILSCALE_BE_CLI").as_deref(), Some("1"));
        relay.becomes("status-running");
        assert_eq!(relay.served.idle(), NOTHING);
        assert_eq!(serve.end(), None);
        if stop {
            relay.served.notify("stop", json!({}));
        }
        relay.served.close();
        relay.served.over();
        assert_ne!(serve.wait_for_end(), End::Exited(0));
        for call in relay.provider.calls() {
            let arguments = call.arguments();
            let known = [&["version"][..], STATUS, SERVE];
            assert!(
                known.iter().any(|known| arguments == *known),
                "{arguments:?}"
            );
        }
    }
}

/// A machine that is signed out is signed in from here too, and forwards
/// nothing before.
#[test]
fn a_signed_out_machine_is_signed_in_before_it_forwards() {
    let mut relay = Relay::new("status-needs-login", "serve");
    assert_eq!(relay.served.next(), needed(None));
    assert_eq!(relay.served.next(), show(1, SIGN_IN, Some(ADDRESS)));
    let login = relay.provider.wait_for_call(LOGIN, 1);
    login.release("signed-in");
    login.wait_for_end();
    relay.becomes("status-running");
    let said = [(); 3].map(|()| relay.served.next());
    let starting = support::state(json!({"state": "starting"}));
    assert_eq!(said, [support::done(), starting, up_at(NAME, PORT)]);
    relay.served.close();
    relay.served.over();
}

/// Tailscale refuses the forward, and takes it a second later.
#[test]
fn a_forward_that_is_refused_is_tried_again() {
    let taken = "Tailscale did not serve the port: sending serve config: \
                 updating config: listener already exists for port 49152";
    for (refusal, message) in [
        ("serve-denied", not_the_operator()),
        ("serve-taken", taken.to_owned()),
    ] {
        let mut relay = Relay::new("status-running", refusal);
        assert_eq!(relay.served.next(), retrying("provider-error", &message));
        relay.provider.answer(&["serve"], script("serve"));
        relay.served.advance(Duration::from_secs(1));
        assert_eq!(relay.served.next(), up_at(NAME, PORT));
        relay.served.close();
        relay.served.over();
    }
}
