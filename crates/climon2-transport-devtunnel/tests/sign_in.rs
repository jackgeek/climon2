//! DT-01, the sign-in, with no process and no loop: the test plays
//! `devtunnel` line by line and the host answer by answer, at times it
//! names. `tests/sign_in_runs.rs` has a provider stand-in play it.
mod support;

use climon2_plugin_base::{Run, RunEnd, Stopping, Stream};
use serde_json::json;
use support::{
    BY_HAND, Bare, LOGGED_IN, LOGIN, LOGIN_GITHUB, NOT_LOGGED_IN, NOTHING, OFFER, OFFER_GITHUB,
    SENTENCE, SIGN_IN, SIGN_IN_GITHUB, SPENT, UNSHOWN, dismissed, done, needed, ready, refused,
    retrying, show, up,
};

impl Bare {
    /// The sign-in it starts now: by device code and nothing more, to be
    /// ended as a user at a terminal ends it.
    fn login(&mut self) -> Run {
        self.asked_to(LOGIN, Stopping::Interrupt)
    }

    /// Nobody signed in, and a sign-in begun.
    fn signed_out() -> (Self, Run) {
        let mut bare = Self::watching();
        assert_eq!(bare.user(NOT_LOGGED_IN), [needed(None)]);
        let login = bare.login();
        bare.rests();
        (bare, login)
    }

    /// The same, with the address and the code shown as the prompt 1.
    fn shown() -> (Self, Run) {
        let (mut bare, login) = Self::signed_out();
        bare.prints(login, SENTENCE);
        assert_eq!(bare.said(), [show(1, SIGN_IN, Some(OFFER))]);
        bare.rests();
        (bare, login)
    }

    /// Nobody is signed in for a while: nothing is said, and no sign-in
    /// begins.
    fn stays_signed_out(&mut self) {
        for _ in 0..30 {
            assert_eq!(self.poll(NOT_LOGGED_IN), NOTHING);
            self.rests();
        }
    }
}

/// DT-01: signed out is `sign-in-needed`, the plugin runs `devtunnel user
/// login -d` once, the address and the code it prints are one `show`, and
/// `prompt-done` follows when a login appears.
#[test]
fn dt_01_the_address_and_code_are_shown_and_withdrawn_when_a_login_appears() {
    let (mut bare, login) = Bare::shown();
    // Still signed out: nothing is said or started twice.
    assert_eq!(bare.poll(NOT_LOGGED_IN), NOTHING);
    bare.rests();
    // What it says of the user who signed in goes nowhere.
    bare.prints(login, "Logged in as user@example.com using Microsoft.");
    bare.ends(login, RunEnd::Exited(Some(0)));
    assert_eq!(bare.said(), NOTHING);
    assert_eq!(bare.poll(LOGGED_IN), [done(), up(), ready()]);
    bare.rests();
    assert_eq!(bare.poll(LOGGED_IN), NOTHING);
}

/// DT-01: `account = "github"` signs in with `-g`, and shows GitHub's page.
#[test]
fn dt_01_a_github_account_signs_in_with_g() {
    let program = std::env::current_exe().unwrap();
    let mut bare = Bare::watching_with(json!({"program": program, "account": "github"}));
    assert_eq!(bare.user(NOT_LOGGED_IN), [needed(None)]);
    let login = bare.asked_to(LOGIN_GITHUB, Stopping::Interrupt);
    let line = "Browse to https://github.com/login/device and enter the code: ABCD-1234";
    bare.prints_on(login, Stream::Errors, line);
    assert_eq!(bare.said(), [show(1, SIGN_IN_GITHUB, Some(OFFER_GITHUB))]);
    assert_eq!(bare.hears(&refused(1, "cancelled")).len(), 1);
    assert_eq!(bare.ended(), login);
    let by_hand = "Sign in with: devtunnel user login -d -g";
    assert_eq!(bare.poll(LOGGED_IN), [up(), ready()]);
    assert_eq!(bare.poll(NOT_LOGGED_IN), [needed(None)]);
    // Each account has its own provider's page, and no other's.
    let login = bare.asked_to(LOGIN_GITHUB, Stopping::Interrupt);
    bare.prints(login, SENTENCE);
    let unshown =
        format!("devtunnel gave no sign-in address and code that can be shown here. {by_hand}");
    let told = [show(2, &unshown, None), needed(Some(&unshown))];
    assert_eq!(bare.said(), told);
    assert_eq!(bare.ended(), login);

    let (mut bare, login) = Bare::signed_out();
    bare.prints(login, line);
    assert_eq!(bare.said(), [show(1, UNSHOWN, None), needed(Some(UNSHOWN))]);
    assert_eq!(bare.ended(), login);
}

/// The user has read the code and is on their way: the sign-in goes on
/// until a login appears, and is then ended with nothing to withdraw.
#[test]
fn a_dismissed_prompt_leaves_the_sign_in_running() {
    let (mut bare, login) = Bare::shown();
    assert_eq!(bare.hears(&dismissed(1)), NOTHING);
    bare.rests();
    // What they have read is not shown them again.
    bare.prints(login, SENTENCE);
    assert_eq!(bare.said(), NOTHING);
    assert_eq!(bare.poll(LOGGED_IN), [up(), ready()]);
    assert_eq!(bare.ended(), login);
    bare.rests();
}

/// DT-01: the user backed out, or the host did not show it. The sign-in is
/// ended at once, the state stays, and the plugin goes on asking who is
/// signed in without prompting again. A login that then appears and is
/// lost, as exit code 3 says, brings one more prompt.
#[test]
fn dt_01_a_cancelled_sign_in_is_ended_and_not_offered_again_until_a_login_is_lost() {
    for code in ["cancelled", "not-ready", "internal"] {
        let (mut bare, login) = Bare::shown();
        let told = [needed(Some(BY_HAND))];
        assert_eq!(bare.hears(&refused(1, code)), told, "{code}");
        assert_eq!(bare.ended(), login);
        bare.rests();
        // What the ended run still prints is nothing.
        bare.prints(login, SENTENCE);
        bare.ends(login, RunEnd::Exited(None));
        assert_eq!(bare.said(), NOTHING);
        bare.stays_signed_out();

        // Signed in with `devtunnel` itself: nothing is left to withdraw.
        assert_eq!(bare.poll(LOGGED_IN), [up(), ready()]);
        bare.rests();
        assert_eq!(bare.poll_fails("Login required.", 3), [needed(None)]);
        let again = bare.login();
        assert_ne!(again, login);
        bare.prints(again, SENTENCE);
        assert_eq!(bare.said(), [show(2, SIGN_IN, Some(OFFER))]);
    }
}

/// DT-01: a host with nowhere to prompt. The sign-in is ended and none is
/// ever begun again, since nobody could read its code. The state says how
/// to sign in.
#[test]
fn dt_01_a_host_that_cannot_prompt_is_never_prompted_again() {
    let (mut bare, login) = Bare::shown();
    let told = [needed(Some(BY_HAND))];
    assert_eq!(bare.hears(&refused(1, "unsupported")), told);
    assert_eq!(bare.ended(), login);
    bare.stays_signed_out();
    // Signed in from somewhere else, and the login is lost again.
    assert_eq!(bare.poll(LOGGED_IN), [up(), ready()]);
    assert_eq!(bare.poll(NOT_LOGGED_IN), [needed(Some(BY_HAND))]);
    bare.rests();
    bare.stays_signed_out();
    assert_eq!(bare.poll(LOGGED_IN), [up(), ready()]);
    bare.rests();
}

/// A sign-in that ends with nobody signed in, as when its code was not
/// used in time: the code is withdrawn, the user reads how to sign in, and
/// no other sign-in begins by itself.
#[test]
fn a_sign_in_that_ends_without_a_login_withdraws_its_code() {
    for end in [RunEnd::Exited(Some(1)), RunEnd::Exited(None)] {
        let (mut bare, login) = Bare::shown();
        bare.ends(login, end);
        let told = [done(), show(2, SPENT, None), needed(Some(SPENT))];
        assert_eq!(bare.said(), told, "{end:?}");
        bare.rests();
        // Backing out of a notice abandons nothing, and changes nothing.
        assert_eq!(bare.hears(&refused(2, "cancelled")), NOTHING);
        bare.stays_signed_out();
        assert_eq!(bare.poll(LOGGED_IN), [up(), ready()]);
    }

    // The code was read before it ran out: only the notice follows.
    let (mut bare, login) = Bare::shown();
    bare.hears(&dismissed(1));
    bare.ends(login, RunEnd::Exited(Some(1)));
    assert_eq!(bare.said(), [show(2, SPENT, None), needed(Some(SPENT))]);
    assert_eq!(bare.poll(LOGGED_IN), [done(), up(), ready()]);
}

/// A sign-in that shows nothing and ends, or cannot be started.
#[test]
fn a_sign_in_that_prints_no_code_tells_the_user_to_sign_in_by_hand() {
    for end in [RunEnd::Exited(Some(1)), RunEnd::NotStarted] {
        let (mut bare, login) = Bare::signed_out();
        bare.prints_on(login, Stream::Errors, "Something else went wrong.");
        bare.ends(login, end);
        let told = [show(1, UNSHOWN, None), needed(Some(UNSHOWN))];
        assert_eq!(bare.said(), told, "{end:?}");
        bare.stays_signed_out();
        // A host that cannot show the notice either.
        assert_eq!(
            bare.hears(&refused(1, "unsupported")),
            [needed(Some(BY_HAND))]
        );
        bare.rests();
    }
}

/// A run that calls itself a success and signed nobody in: the look being
/// taken when it ended may be older than the login, so the second one
/// after it counts, and the user is told as after any other failure.
#[test]
fn a_sign_in_that_ends_well_with_nobody_signed_in_did_not_complete() {
    let ended_well = |mut bare: Bare, login| {
        bare.ends(login, RunEnd::Exited(Some(0)));
        assert_eq!(bare.said(), NOTHING);
        assert_eq!(bare.poll(NOT_LOGGED_IN), NOTHING);
        // A look that shows nothing does not count.
        assert_eq!(bare.poll_fails("Network is unreachable", 1).len(), 1);
        bare
    };
    let (bare, login) = Bare::shown();
    let mut bare = ended_well(bare, login);
    let told = [done(), show(2, SPENT, None), needed(Some(SPENT))];
    assert_eq!(bare.poll(NOT_LOGGED_IN), told);
    bare.stays_signed_out();
    assert_eq!(bare.poll(LOGGED_IN), [done(), up(), ready()]);

    // It never printed an address.
    let (bare, login) = Bare::signed_out();
    let mut bare = ended_well(bare, login);
    let told = [show(1, UNSHOWN, None), needed(Some(UNSHOWN))];
    assert_eq!(bare.poll(NOT_LOGGED_IN), told);
    bare.stays_signed_out();

    // The user backs out before the second look: they are told no more.
    let (mut bare, login) = Bare::shown();
    bare.ends(login, RunEnd::Exited(Some(0)));
    assert_eq!(bare.poll(NOT_LOGGED_IN), NOTHING);
    let told = [needed(Some(BY_HAND))];
    assert_eq!(bare.hears(&refused(1, "cancelled")), told);
    bare.stays_signed_out();

    // A login came between: the next sign-in begins afresh.
    let (mut bare, login) = Bare::shown();
    bare.ends(login, RunEnd::Exited(Some(0)));
    assert_eq!(bare.poll(NOT_LOGGED_IN), NOTHING);
    assert_eq!(bare.poll(LOGGED_IN), [done(), up(), ready()]);
    assert_eq!(bare.poll(NOT_LOGGED_IN), [needed(None)]);
    bare.login();
    bare.stays_signed_out();
}

/// What `devtunnel user login -d` prints is untrusted in form: only a
/// device sign-in page of the account's provider and a code in a code's
/// form are ever shown.
#[test]
fn only_the_providers_own_sign_in_page_and_a_code_are_shown() {
    let pages = [
        "https://microsoft.com/devicelogin",
        "https://login.microsoft.com/device",
        "https://www.microsoft.com/link",
    ];
    let lines = pages.map(|page| (format!("Browse to {page} and enter the code: AB12"), page));
    let longest = "ABCDEFGH-1234567";
    let spaced = format!(" \t open {} then type the code {longest} \r", pages[0]);
    let lines = lines.into_iter().chain([(spaced, pages[0])]);
    for (line, page) in lines {
        let (mut bare, login) = Bare::signed_out();
        bare.prints(login, &line);
        let code = line.split_whitespace().last().unwrap();
        assert_eq!(
            bare.said(),
            [show(1, SIGN_IN, Some((page, code)))],
            "{line}"
        );
        bare.rests();
    }

    // No place at all: the run goes on, and nothing is shown.
    let (mut bare, login) = Bare::signed_out();
    for line in [
        "",
        "Device code flow:",
        "open microsoft.com/devicelogin and enter the code ABCD12345",
        "enter the code ABCD12345 to authenticate.",
        "Logged in as user@example.com using Microsoft.",
    ] {
        bare.prints(login, line);
        assert_eq!(bare.said(), NOTHING, "{line}");
        bare.rests();
    }

    // Another place, another form, or more than is meant: nothing of the
    // line is shown, the run is ended, and the user is told to sign in
    // with `devtunnel` itself.
    let page = pages[0];
    let places = [
        "https://microsoft.com.example.net/devicelogin",
        "https://example.net/devicelogin",
        "https://github.com/login/device",
        "https://MICROSOFT.com/devicelogin",
        "http://microsoft.com/devicelogin",
        "ssh://microsoft.com/devicelogin",
        "https://microsoft.com:8443/devicelogin",
        "https://user@microsoft.com/devicelogin",
        "https://microsoft.com@example.net/devicelogin",
        "https://microsoft.com/devicelogin/",
        "https://microsoft.com/devicelogin.",
        "https://microsoft.com/devicelogin?otc=ABCD12345",
        "https://microsoft.com/devicelogin#top",
        "https://microsoft.com/device",
        "https://login.microsoft.com/devicelogin",
        "https://www.microsoft.com/devicelogin",
        "https://microsoft.com/link",
        "https://microsoft.com/",
        "https://microsoft.com",
        "https://microsoft.com/devicelogin\u{1b}[2J",
        "\u{1b}]8;;https://microsoft.com/devicelogin\u{7}",
        "(https://microsoft.com/devicelogin)",
    ];
    let places = places.map(|place| format!("open {place} and enter the code ABCD12345"));
    let codes = [
        "",
        "ABC",
        "ABCDEFGH-12345678",
        "-ABCD",
        "ABCD-",
        "ABCD_1234",
        "abcd12345",
        "shown below",
        "ABCD12345.",
        "ABCD\u{1b}[2J",
        "ÀBCD1234",
        "https://example.net/",
    ];
    let codes = codes.map(|code| format!("open {page} and enter the code {code}"));
    let others = [
        format!("open {page}"),
        format!("open {page} and enter ABCD12345"),
        format!("the code ABCD12345 is for {page}"),
        format!("open {page} and enter the Code ABCD12345"),
        format!("open {page} or {page} and enter the code ABCD12345"),
        format!("open {page} and enter the code ABCD12345 or see https://example.net/"),
        format!("see https://example.net/ or open {page} and enter the code ABCD12345"),
    ];
    for line in places.iter().chain(&codes).chain(&others) {
        let (mut bare, login) = Bare::signed_out();
        bare.prints(login, line);
        let told = [show(1, UNSHOWN, None), needed(Some(UNSHOWN))];
        assert_eq!(bare.said(), told, "{line}");
        assert_eq!(bare.ended(), login, "{line}");
        // The run that was ended is not listened to any more.
        bare.prints(login, SENTENCE);
        bare.ends(login, RunEnd::Exited(Some(1)));
        assert_eq!(bare.said(), NOTHING);
        bare.stays_signed_out();
    }
}

/// The code is in the prompt and nowhere else: no state carries it.
#[test]
fn the_code_is_in_no_state() {
    let (mut bare, login) = Bare::shown();
    let mut said = bare.hears(&refused(1, "cancelled"));
    assert_eq!(bare.ended(), login);
    said.extend(bare.poll(NOT_LOGGED_IN));
    bare.ends(login, RunEnd::Exited(Some(1)));
    said.extend(bare.said());
    said.extend(bare.poll_fails("Network is unreachable (example.net:443)", 1));
    assert_eq!(said.len(), 2);
    for message in said {
        assert_eq!(message["method"], "state");
        assert!(!message.to_string().contains(OFFER.1), "{message}");
    }
}

/// A look that shows nothing, as when the service cannot be asked, is
/// `retrying` and leaves the sign-in as it is: its prompt stays, its run
/// goes on, and no other begins.
#[test]
fn a_look_that_fails_leaves_the_sign_in_as_it_is() {
    let (mut bare, login) = Bare::shown();
    let unreachable = "Network is unreachable (example.net:443)";
    let silent = retrying(
        "provider-error",
        &format!("devtunnel did not answer: {unreachable}"),
    );
    assert_eq!(bare.poll_fails(unreachable, 1), [silent]);
    bare.rests();
    assert_eq!(bare.poll(NOT_LOGGED_IN), [needed(None)]);
    bare.rests();
    bare.ends(login, RunEnd::Exited(Some(0)));
    assert_eq!(bare.poll(LOGGED_IN), [done(), up(), ready()]);
    bare.rests();
}
