//! TS-04 and FP-07 over pipes, with no host's code: a provider stand-in
//! plays `tailscale` 1.104.2, sign-in and all, and the plugin's clock is
//! the test's. `tests/sign_in.rs` holds the sign-in to its times.
mod support;

use climon2_provider_stand_in::End;
use climon2_transport_tailscale::{PLUGIN, Tailscale};
use serde_json::json;
use support::{
    ADDRESS, Hub, LOGIN, NOTHING, POLL, SIGN_IN, STATUS, Served, UNAPPROVED, denied, dismissed,
    done, needed, ready, refused, retrying, script, show, state, up,
};

/// TS-04, from the first status to the last: the states, the `show`, the
/// `prompt-done`, and a record with no `up` and no `down` in it.
#[test]
fn ts_04_the_states_follow_tailscale_and_the_sign_in_goes_through_prompts() {
    let mut hub = Hub::running("status-running");
    hub.becomes("status-needs-login");
    assert_eq!(hub.served.next(), needed(None));
    assert_eq!(hub.served.next(), show(1, SIGN_IN, Some(ADDRESS)));
    let login = hub.provider.wait_for_call(LOGIN, 1);
    assert_eq!(login.arguments(), LOGIN);
    assert_eq!(login.environment("TAILSCALE_BE_CLI").as_deref(), Some("1"));

    // An expired key: the same state, said once, and no sign-in run.
    hub.becomes("status-expired-key");
    assert_eq!(hub.served.next(), done());
    login.wait_for_end();
    assert_eq!(hub.served.idle(), NOTHING);

    hub.becomes("status-needs-approval");
    assert_eq!(hub.served.next(), show(2, UNAPPROVED, None));
    assert_eq!(hub.served.next(), needed(Some(UNAPPROVED)));

    let off = "Tailscale is turned off on this machine; \
               turn it on in its app or with: tailscale up";
    hub.becomes("status-stopped");
    assert_eq!(hub.served.next(), done());
    assert_eq!(hub.served.next(), retrying("provider-error", off));
    hub.becomes("status-no-service");
    let said = hub.served.next();
    assert_eq!(said["params"]["state"], "retrying");
    let message = said["params"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("Tailscale did not answer: "),
        "{message}"
    );

    // Signed out again, and this time the user signs in.
    hub.becomes("status-needs-login");
    assert_eq!(hub.served.next(), needed(None));
    assert_eq!(hub.served.next(), show(3, SIGN_IN, Some(ADDRESS)));
    let login = hub.provider.wait_for_call(LOGIN, 2);
    login.release("signed-in");
    assert_eq!(login.wait_for_end(), End::Exited(0));
    hub.becomes("status-running");
    let said = [(); 3].map(|()| hub.served.next());
    assert_eq!(said, [done(), up(), ready()]);
    assert_eq!(hub.served.idle(), NOTHING);

    let calls = hub.provider.calls();
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.arguments() == LOGIN)
            .count(),
        2
    );
    for call in calls {
        let arguments = call.arguments();
        let known = [&["version"][..], STATUS, LOGIN];
        assert!(
            known.iter().any(|known| arguments == *known),
            "{arguments:?}"
        );
    }
    hub.finish();
}

/// TS-04: the daemon refuses for lack of permission, and the message names
/// `sudo tailscale login`.
#[test]
fn ts_04_a_refusal_for_lack_of_permission_names_sudo_tailscale_login() {
    let mut hub = Hub::running("status-running");
    hub.provider.answer(LOGIN, script("login-denied"));
    hub.becomes("status-needs-login");
    assert_eq!(hub.served.next(), needed(None));
    assert_eq!(hub.served.next(), show(1, denied(), None));
    assert_eq!(hub.served.next(), needed(Some(denied())));
    hub.finish();
}

/// A sign-in the user abandons leaves no program behind, and one the user
/// is in the middle of ends with the plugin.
#[test]
fn a_sign_in_ends_when_the_user_backs_out_and_when_the_plugin_stops() {
    let mut hub = Hub::running("status-running");
    hub.becomes("status-needs-login");
    let said = [hub.served.next(), hub.served.next()];
    assert_eq!(said[1], show(1, SIGN_IN, Some(ADDRESS)));
    hub.served.answer(&said[1], refused(1, "cancelled"));
    let login = hub.provider.wait_for_call(LOGIN, 1);
    assert_ne!(login.wait_for_end(), End::Exited(0));
    assert_eq!(hub.served.idle(), NOTHING);
    hub.finish();

    for stop in [true, false] {
        let mut hub = Hub::running("status-running");
        hub.becomes("status-needs-login");
        let said = [hub.served.next(), hub.served.next()];
        hub.served.answer(&said[1], dismissed(1));
        assert_eq!(hub.served.idle(), NOTHING);
        let login = hub.provider.wait_for_call(LOGIN, 1);
        assert_eq!(login.end(), None);
        if stop {
            hub.served.notify("stop", json!({}));
        }
        hub.served.close();
        hub.served.over();
        assert_ne!(login.wait_for_end(), End::Exited(0));
    }
}

/// FP-07: two plugins of one user wait for the same sign-in. It is
/// completed through one, and the other notices and withdraws its prompt.
/// Neither holds anything the other needs.
#[test]
fn fp_07_a_sign_in_completed_by_another_instance_withdraws_the_prompt() {
    let mut first = Hub::new("status-needs-login");
    let program = json!({"program": first.provider.path()});
    let mut second = Served::hub::<Tailscale>(&PLUGIN, program);
    assert_eq!(second.next(), state(json!({"state": "starting"})));
    for served in [&mut first.served, &mut second] {
        assert_eq!(served.next(), needed(None));
        assert_eq!(served.next(), show(1, SIGN_IN, Some(ADDRESS)));
    }
    let logins = [1, 2].map(|nth| first.provider.wait_for_call(LOGIN, nth));
    logins[0].release("signed-in");
    assert_eq!(logins[0].wait_for_end(), End::Exited(0));
    first.provider.answer(STATUS, script("status-running"));
    for served in [&mut first.served, &mut second] {
        served.advance(POLL);
        let said = [(); 3].map(|()| served.next());
        assert_eq!(said, [done(), up(), ready()]);
    }
    // The one that waited ends the sign-in it had started.
    assert_ne!(logins[1].wait_for_end(), End::Exited(0));
    second.close();
    second.over();
    first.finish();
}
