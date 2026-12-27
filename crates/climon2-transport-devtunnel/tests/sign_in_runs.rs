//! DT-01 and FP-07 over pipes, with no host's code: a provider stand-in
//! plays `devtunnel` 1.0.2214, sign-in and all, and the plugin's clock is
//! the test's. `tests/sign_in.rs` holds the sign-in to each line, and to
//! the looks at which nothing changes: here a look is waited for by what
//! the plugin says of it.
mod support;

use climon2_provider_stand_in::End;
use climon2_transport_devtunnel::{Devtunnel, PLUGIN};
use serde_json::json;
use support::{
    BY_HAND, Hub, LOGIN, LOGIN_GITHUB, NOTHING, OFFER, OFFER_GITHUB, POLL, SIGN_IN, SIGN_IN_GITHUB,
    SPENT, Served, UNSHOWN, USER, VERSION, dismissed, done, needed, ready, refused, script, show,
    state, up,
};

/// DT-01, from the first answer to the last: signed out is
/// `sign-in-needed`, the address and the code are one `show`, a login
/// brings `prompt-done`, exit code 3 mid-run brings one more prompt, and
/// the record holds nothing but the version, the user and the sign-in by
/// device code.
#[test]
fn dt_01_the_user_is_signed_in_through_one_show_and_again_after_exit_code_3() {
    let mut hub = Hub::new("user-not-logged-in");
    assert_eq!(hub.served.next(), needed(None));
    assert_eq!(hub.served.next(), show(1, SIGN_IN, Some(OFFER)));
    let login = hub.provider.wait_for_call(LOGIN, 1);
    assert_eq!(login.arguments(), LOGIN);

    login.release("signed-in");
    assert_eq!(login.wait_for_end(), End::Exited(0));
    hub.becomes("user-logged-in");
    let said = [(); 3].map(|()| hub.served.next());
    assert_eq!(said, [done(), up(), ready()]);

    // The login runs out while the plugin runs.
    hub.becomes("user-login-required");
    assert_eq!(hub.served.next(), needed(None));
    assert_eq!(hub.served.next(), show(2, SIGN_IN, Some(OFFER)));
    let login = hub.provider.wait_for_call(LOGIN, 2);
    login.release("signed-in");
    login.wait_for_end();
    hub.becomes("user-logged-in");
    let said = [(); 3].map(|()| hub.served.next());
    assert_eq!(said, [done(), up(), ready()]);
    assert_eq!(hub.served.idle(), NOTHING);

    let calls = hub.provider.calls();
    let logins = calls.iter().filter(|call| call.arguments() == LOGIN);
    assert_eq!(logins.count(), 2);
    for call in calls {
        let arguments = call.arguments();
        let known = [VERSION, USER, LOGIN];
        assert!(
            known.iter().any(|known| arguments == *known),
            "{arguments:?}"
        );
    }
    hub.finish();
}

/// DT-01: `account = "github"` runs the sign-in with `-g`.
#[test]
fn dt_01_a_github_account_is_signed_in_with_g() {
    let mut hub = Hub::with("user-not-logged-in", json!({"account": "github"}));
    assert_eq!(hub.served.next(), needed(None));
    assert_eq!(
        hub.served.next(),
        show(1, SIGN_IN_GITHUB, Some(OFFER_GITHUB))
    );
    let login = hub.provider.wait_for_call(LOGIN_GITHUB, 1);
    assert_eq!(login.arguments(), LOGIN_GITHUB);
    login.release("signed-in");
    login.wait_for_end();
    hub.becomes("user-logged-in");
    let said = [(); 3].map(|()| hub.served.next());
    assert_eq!(said, [done(), up(), ready()]);
    hub.finish();
}

/// DT-01: after a cancel, and after `unsupported`, the plugin stays in
/// `sign-in-needed`, leaves no sign-in running and starts no other. A
/// login made with `devtunnel` itself brings it up.
#[test]
fn dt_01_a_sign_in_the_user_backs_out_of_leaves_nothing_running() {
    for code in ["cancelled", "unsupported"] {
        let mut hub = Hub::new("user-not-logged-in");
        let said = [hub.served.next(), hub.served.next()];
        assert_eq!(said[1], show(1, SIGN_IN, Some(OFFER)));
        hub.served.answer(&said[1], refused(1, code));
        assert_eq!(hub.served.next(), needed(Some(BY_HAND)));
        let login = hub.provider.wait_for_call(LOGIN, 1);
        assert_ne!(login.wait_for_end(), End::Exited(0));
        assert_eq!(hub.served.idle(), NOTHING);
        hub.becomes("user-logged-in");
        assert_eq!([hub.served.next(), hub.served.next()], [up(), ready()]);
        let calls = hub.provider.calls();
        let logins = calls.iter().filter(|call| call.arguments() == LOGIN);
        assert_eq!(logins.count(), 1, "{code}");
        hub.finish();
    }
}

/// A sign-in the user is in the middle of ends with the plugin, at `stop`
/// and when its input closes.
#[test]
fn a_sign_in_ends_when_the_plugin_stops() {
    for stop in [true, false] {
        let mut hub = Hub::new("user-not-logged-in");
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

/// A code nobody used in time is withdrawn, and one that names another
/// place is never shown: its run is ended.
#[test]
fn a_sign_in_that_cannot_complete_tells_the_user_to_sign_in_by_hand() {
    let mut hub = Hub::signed_in();
    hub.provider.answer(LOGIN, script("login-timed-out"));
    hub.becomes("user-not-logged-in");
    assert_eq!(hub.served.next(), needed(None));
    assert_eq!(hub.served.next(), show(1, SIGN_IN, Some(OFFER)));
    let login = hub.provider.wait_for_call(LOGIN, 1);
    login.release("timed-out");
    assert_eq!(login.wait_for_end(), End::Exited(1));
    let said = [(); 3].map(|()| hub.served.next());
    assert_eq!(said, [done(), show(2, SPENT, None), needed(Some(SPENT))]);
    hub.finish();

    let mut hub = Hub::signed_in();
    hub.provider.answer(LOGIN, script("login-elsewhere"));
    hub.becomes("user-not-logged-in");
    assert_eq!(hub.served.next(), needed(None));
    assert_eq!(hub.served.next(), show(1, UNSHOWN, None));
    assert_eq!(hub.served.next(), needed(Some(UNSHOWN)));
    let login = hub.provider.wait_for_call(LOGIN, 1);
    assert_ne!(login.wait_for_end(), End::Exited(0));
    hub.finish();
}

/// FP-07: two plugins of one user wait for the same sign-in. It is
/// completed through one, and the other notices and withdraws its prompt.
/// Neither holds anything the other needs.
#[test]
fn fp_07_a_sign_in_completed_by_another_instance_withdraws_the_prompt() {
    let mut first = Hub::new("user-not-logged-in");
    let program = json!({"program": first.provider.path()});
    let mut second = Served::hub::<Devtunnel>(&PLUGIN, program);
    assert_eq!(second.next(), state(json!({"state": "starting"})));
    for served in [&mut first.served, &mut second] {
        assert_eq!(served.next(), needed(None));
        assert_eq!(served.next(), show(1, SIGN_IN, Some(OFFER)));
    }
    let logins = [1, 2].map(|nth| first.provider.wait_for_call(LOGIN, nth));
    logins[0].release("signed-in");
    assert_eq!(logins[0].wait_for_end(), End::Exited(0));
    first.provider.answer(USER, script("user-logged-in"));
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
