//! TS-04, the sign-in, with no process and no loop: the test plays
//! `tailscale` line by line and the host answer by answer, at times it
//! names. `tests/sign_in_runs.rs` has a provider stand-in play it.
mod support;

use climon2_plugin_base::{Ask, Run, RunEnd, Stopping};
use serde_json::{Value, json};
use support::{
    ADDRESS, BY_HAND, Bare, NOTHING, POLL, SIGN_IN, UNAPPROVED, denied, dismissed, done, needed,
    ready, refused, retrying, show, up,
};

fn status(backend: &str) -> Value {
    json!({"BackendState": backend})
}

fn signed_out() -> Value {
    status("NeedsLogin")
}

fn running() -> Value {
    status("Running")
}

fn expired() -> Value {
    json!({"BackendState": "Running", "Self": {"Expired": true}})
}

/// What `tailscale login` prints before it waits.
fn visit(address: &str) -> [String; 5] {
    let lines = [
        "",
        "To authenticate, visit:",
        "",
        &format!("\t{address}"),
        "",
    ];
    lines.map(str::to_owned)
}

impl Bare {
    /// The sign-in it starts now: `tailscale login` and nothing more, to
    /// be ended as a user at a terminal ends it.
    fn login(&mut self) -> Run {
        let Some(Ask::Start(run, command, Stopping::Interrupt)) = self.session.asked() else {
            panic!("no sign-in was started");
        };
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["login"]);
        let set: Vec<_> = command.get_envs().collect();
        let be_cli = (std::ffi::OsStr::new("TAILSCALE_BE_CLI"), Some("1".as_ref()));
        assert_eq!(set, [be_cli]);
        run
    }

    /// Signed out, with the address shown as the prompt 1.
    fn shown() -> (Self, Run) {
        let mut bare = Self::watching();
        assert_eq!(bare.status(&signed_out()), [needed(None)]);
        let login = bare.login();
        for line in visit(ADDRESS) {
            bare.prints(login, &line);
        }
        assert_eq!(bare.said(), [show(1, SIGN_IN, Some(ADDRESS))]);
        bare.rests();
        (bare, login)
    }

    /// The status it asks for 5 seconds from now does not come in its 15
    /// seconds. Gives what it says to that.
    fn misses(&mut self) -> Vec<Value> {
        self.acts(POLL);
        let asked = self.asked(support::STATUS);
        self.acts(support::PATIENCE);
        assert_eq!(self.ended(), asked);
        self.said()
    }

    /// Signed out for the 60 seconds from now, in which no sign-in
    /// begins, and then for the look at which one does.
    fn begins_again(&mut self) -> Run {
        for _ in 0..11 {
            assert_eq!(self.poll(&signed_out()), NOTHING);
            self.rests();
        }
        assert_eq!(self.poll(&signed_out()), NOTHING);
        self.login()
    }
}

/// TS-04: signed out is `sign-in-needed`, the plugin runs `tailscale
/// login` once, the address it prints is a `show`, and `prompt-done`
/// follows when Tailscale runs.
#[test]
fn ts_04_the_sign_in_address_is_shown_and_withdrawn_when_tailscale_runs() {
    let (mut bare, login) = Bare::shown();
    // Still signed out: nothing is said or started twice.
    assert_eq!(bare.poll(&signed_out()), NOTHING);
    bare.rests();
    bare.prints(login, "Success.");
    bare.ends(login, RunEnd::Exited(Some(0)));
    assert_eq!(bare.said(), NOTHING);
    assert_eq!(bare.poll(&running()), [done(), up(), ready()]);
    bare.rests();
    assert_eq!(bare.poll(&running()), NOTHING);
}

/// The user has read the address and is on their way: the sign-in goes on
/// until Tailscale runs, and is then ended with nothing to withdraw.
#[test]
fn a_dismissed_address_leaves_the_sign_in_running() {
    let (mut bare, login) = Bare::shown();
    assert_eq!(bare.hears(&dismissed(1)), NOTHING);
    bare.rests();
    // What they have read is not shown them again.
    bare.prints(login, ADDRESS);
    assert_eq!(bare.said(), NOTHING);
    assert_eq!(bare.poll(&running()), [up(), ready()]);
    assert_eq!(bare.ended(), login);
    bare.rests();
}

/// The user backed out, or the host did not show it: the sign-in is ended
/// at once, the state stays, and the next begins 60 seconds later and not
/// a look sooner.
#[test]
fn an_abandoned_sign_in_is_ended_and_begins_again_after_60_seconds() {
    for code in ["cancelled", "not-ready", "internal"] {
        let (mut bare, login) = Bare::shown();
        assert_eq!(bare.hears(&refused(1, code)), NOTHING, "{code}");
        assert_eq!(bare.ended(), login);
        bare.rests();
        // What the ended run still prints is nothing.
        bare.prints(login, ADDRESS);
        bare.ends(login, RunEnd::Exited(None));
        assert_eq!(bare.said(), NOTHING);
        let again = bare.begins_again();
        assert_ne!(again, login);
        // The same address is shown again: the user never read it through.
        bare.prints(again, ADDRESS);
        assert_eq!(bare.said(), [show(2, SIGN_IN, Some(ADDRESS))]);
    }
}

/// A host with nowhere to prompt: the sign-in is ended and none is begun
/// again, since nobody could read its address. The state says the rest.
#[test]
fn a_host_that_cannot_prompt_is_never_prompted_again() {
    let (mut bare, login) = Bare::shown();
    assert_eq!(bare.hears(&refused(1, "unsupported")), NOTHING);
    assert_eq!(bare.ended(), login);
    for _ in 0..30 {
        assert_eq!(bare.poll(&signed_out()), NOTHING);
        bare.rests();
    }
    let waits = [needed(Some(UNAPPROVED))];
    assert_eq!(bare.poll(&status("NeedsMachineAuth")), waits);
    assert_eq!(bare.poll(&signed_out()), [needed(None)]);
    bare.rests();
    // Signed in from somewhere else.
    assert_eq!(bare.poll(&running()), [up(), ready()]);
    bare.rests();
}

/// TS-04: Tailscale refuses this user the sign-in. The user reads what to
/// run, once, and the plugin tries again every 60 seconds.
#[test]
fn ts_04_a_refused_sign_in_names_sudo_tailscale_login() {
    let mut bare = Bare::watching();
    bare.status(&signed_out());
    let login = bare.login();
    bare.prints(login, "Access denied: login access denied");
    bare.prints(login, "");
    bare.prints(login, "Use 'sudo tailscale login'.");
    assert_eq!(bare.said(), NOTHING);
    bare.ends(login, RunEnd::Exited(Some(1)));
    let told = [show(1, denied(), None), needed(Some(denied()))];
    assert_eq!(bare.said(), told);
    bare.rests();
    assert_eq!(denied().contains("sudo tailscale login"), cfg!(unix));

    // Refused again: nothing is said twice, read or not.
    let again = bare.begins_again();
    bare.prints(again, "Access denied: login access denied");
    bare.ends(again, RunEnd::Exited(Some(1)));
    assert_eq!(bare.said(), NOTHING);
    // Backing out of a notice abandons nothing.
    assert_eq!(bare.hears(&refused(1, "cancelled")), NOTHING);
    bare.rests();

    // The operator is set meanwhile: the address takes the notice's place.
    let third = bare.begins_again();
    bare.prints(third, ADDRESS);
    let told = [show(2, SIGN_IN, Some(ADDRESS)), needed(None)];
    assert_eq!(bare.said(), told);
}

/// A sign-in that ends in any other way with no login: the user is told
/// to sign in with Tailscale itself.
#[test]
fn a_sign_in_that_fails_tells_the_user_to_sign_in_by_hand() {
    for end in [
        RunEnd::Exited(Some(1)),
        RunEnd::Exited(None),
        RunEnd::NotStarted,
    ] {
        let (mut bare, login) = Bare::shown();
        // The address is dead with its run: the notice takes its place.
        bare.ends(login, end);
        let told = [done(), show(2, BY_HAND, None), needed(Some(BY_HAND))];
        assert_eq!(bare.said(), told, "{end:?}");
        bare.rests();
        // An earlier run's refusal is not this one's.
        let again = bare.begins_again();
        bare.ends(again, RunEnd::Exited(Some(1)));
        assert_eq!(bare.said(), NOTHING);
    }
}

/// A run that calls itself a success and signed nobody in is tried again
/// 60 seconds later, with nothing said.
#[test]
fn a_sign_in_that_ends_well_with_nobody_signed_in_begins_again() {
    let mut bare = Bare::watching();
    bare.status(&signed_out());
    let login = bare.login();
    bare.ends(login, RunEnd::Exited(Some(0)));
    assert_eq!(bare.said(), NOTHING);
    bare.begins_again();
}

/// What `tailscale login` prints is untrusted in form: only Tailscale's
/// own sign-in address, alone on its line, is ever shown.
#[test]
fn only_tailscales_own_sign_in_address_is_shown() {
    let longest = format!("https://login.tailscale.com/a/{}", "a".repeat(64));
    for (line, address) in [
        (ADDRESS, ADDRESS),
        (
            "  https://login.tailscale.com/a/Z \r",
            "https://login.tailscale.com/a/Z",
        ),
        (&format!("\t{longest}"), &longest),
    ] {
        let mut bare = Bare::watching();
        bare.status(&signed_out());
        let login = bare.login();
        bare.prints(login, line);
        assert_eq!(bare.said(), [show(1, SIGN_IN, Some(address))], "{line}");
        bare.rests();
    }

    // No address at all: the run goes on, and nothing is shown.
    let mut bare = Bare::watching();
    bare.status(&signed_out());
    let login = bare.login();
    for line in [
        "",
        "To authenticate, visit:",
        "visit https://login.tailscale.com/a/1a2b3c4d5e6f now",
        "https://login.tailscale.com/a/1a2b3c4d5e6f and wait",
        "login.tailscale.com/a/1a2b3c4d5e6f",
        "Success.",
    ] {
        bare.prints(login, line);
        assert_eq!(bare.said(), NOTHING, "{line}");
        bare.rests();
    }

    // Another place: it is not shown, the run is ended, and the user is
    // told to sign in with Tailscale itself.
    let too_long = format!("{longest}a");
    for line in [
        "https://login.tailscale.com.example.net/a/1a2b3c4d5e6f",
        "https://example.net/a/1a2b3c4d5e6f",
        "https://tailscale.com/a/1a2b3c4d5e6f",
        "https://LOGIN.tailscale.com/a/1a2b3c4d5e6f",
        "http://login.tailscale.com/a/1a2b3c4d5e6f",
        "ssh://login.tailscale.com/a/1a2b3c4d5e6f",
        "https://login.tailscale.com:8443/a/1a2b3c4d5e6f",
        "https://user@login.tailscale.com/a/1a2b3c4d5e6f",
        "https://login.tailscale.com@example.net/a/1a2b3c4d5e6f",
        "https://login.tailscale.com/a/",
        "https://login.tailscale.com/a",
        "https://login.tailscale.com/",
        "https://login.tailscale.com/b/1a2b3c4d5e6f",
        "https://login.tailscale.com//a/1a2b3c4d5e6f",
        "https://login.tailscale.com/a/1a2b-3c4d",
        "https://login.tailscale.com/a/1a2b/3c4d",
        "https://login.tailscale.com/a/1a2b?next=https://example.net",
        "https://login.tailscale.com/a/1a2b#top",
        "https://login.tailscale.com/a/1a2b\u{1b}[2J",
        "\u{1b}]8;;https://login.tailscale.com/a/1a2b\u{7}",
        "https://login.tailscale.com/a/é",
        &too_long,
    ] {
        let mut bare = Bare::watching();
        bare.status(&signed_out());
        let login = bare.login();
        bare.prints(login, line);
        let told = [show(1, BY_HAND, None), needed(Some(BY_HAND))];
        assert_eq!(bare.said(), told, "{line}");
        assert_eq!(bare.ended(), login, "{line}");
        // The run that was ended is not listened to any more.
        bare.prints(login, ADDRESS);
        assert_eq!(bare.said(), NOTHING);
        bare.begins_again();
    }
}

/// TS-04: waiting for approval is `sign-in-needed` with a message, which
/// the user reads in a prompt. No sign-in is run for it.
#[test]
fn ts_04_waiting_for_approval_is_said_in_the_state_and_shown() {
    let unapproved = status("NeedsMachineAuth");
    let mut bare = Bare::watching();
    let told = [show(1, UNAPPROVED, None), needed(Some(UNAPPROVED))];
    assert_eq!(bare.status(&unapproved), told);
    bare.rests();
    assert_eq!(bare.poll(&unapproved), NOTHING);
    assert_eq!(bare.hears(&dismissed(1)), NOTHING);
    assert_eq!(bare.poll(&unapproved), NOTHING);
    bare.rests();

    // Signed out again: the notice is over, and the sign-in begins.
    assert_eq!(bare.poll(&signed_out()), [needed(None)]);
    let login = bare.login();
    bare.prints(login, ADDRESS);
    assert_eq!(bare.said(), [show(2, SIGN_IN, Some(ADDRESS))]);
    // The user signs in, and the machine waits to be approved.
    let told = [done(), show(3, UNAPPROVED, None), needed(Some(UNAPPROVED))];
    assert_eq!(bare.poll(&unapproved), told);
    assert_eq!(bare.ended(), login);
    assert_eq!(bare.poll(&signed_out()), [done(), needed(None)]);
    // No run failed before this one: it begins at once.
    let login = bare.login();
    assert_eq!(bare.poll(&unapproved).len(), 2);
    assert_eq!(bare.ended(), login);
    assert_eq!(bare.poll(&running()), [done(), up(), ready()]);
    bare.rests();
}

/// TS-04: an expired key is `sign-in-needed`. `tailscale login` is run
/// only for a machine that is signed out, and a sign-in that was going on
/// is over.
#[test]
fn ts_04_an_expired_key_needs_a_sign_in_and_runs_none() {
    let mut bare = Bare::watching();
    assert_eq!(bare.status(&expired()), [needed(None)]);
    bare.rests();
    assert_eq!(bare.poll(&running()), [up(), ready()]);

    let (mut bare, login) = Bare::shown();
    assert_eq!(bare.poll(&expired()), [done()]);
    assert_eq!(bare.ended(), login);
    bare.rests();
}

/// TS-04: stopped is `retrying`, and nothing of a sign-in is left: no
/// prompt, no run, and no wait before the next.
#[test]
fn ts_04_a_sign_in_is_over_when_tailscale_stops() {
    let off = "Tailscale is turned off on this machine; \
               turn it on in its app or with: tailscale up";
    let (mut bare, login) = Bare::shown();
    let stopped = [done(), retrying("provider-error", off)];
    assert_eq!(bare.poll(&status("Stopped")), stopped);
    assert_eq!(bare.ended(), login);
    bare.rests();

    // Signed out again at once: no earlier failure holds the sign-in up.
    let (mut bare, login) = Bare::shown();
    bare.ends(login, RunEnd::Exited(Some(1)));
    bare.said();
    bare.poll(&status("Stopped"));
    assert_eq!(bare.poll(&signed_out()), [needed(None)]);
    let login = bare.login();
    bare.prints(login, ADDRESS);
    assert_eq!(bare.said(), [show(3, SIGN_IN, Some(ADDRESS))]);
}

fn silent() -> Value {
    retrying("provider-error", "Tailscale did not answer")
}

/// #2536: a status that does not come in its 15 seconds is `retrying`, and
/// the sign-in goes on through it: its run, its prompt, and what the user
/// has read. Two in a row are borne, and an answer starts the count again.
#[test]
fn ts_04_a_missed_status_neither_ends_a_sign_in_nor_asks_again() {
    let (mut bare, login) = Bare::shown();
    for _ in 0..3 {
        assert_eq!(bare.misses(), [silent()]);
        bare.rests();
        assert_eq!(bare.misses(), NOTHING);
        bare.rests();
        assert_eq!(bare.poll(&signed_out()), [needed(None)]);
        bare.rests();
    }
    // The user signs in meanwhile, and the run ends before a look says so.
    assert_eq!(bare.misses(), [silent()]);
    bare.ends(login, RunEnd::Exited(Some(0)));
    assert_eq!(bare.poll(&running()), [done(), up(), ready()]);
    bare.rests();

    // A notice is not shown twice either, and a sign-in that failed is not
    // tried again any sooner.
    let (mut bare, login) = Bare::shown();
    bare.ends(login, RunEnd::Exited(Some(1)));
    let told = [done(), show(2, BY_HAND, None), needed(Some(BY_HAND))];
    assert_eq!(bare.said(), told);
    assert_eq!(bare.misses(), [silent()]);
    assert_eq!(bare.poll(&signed_out()), [needed(Some(BY_HAND))]);
    bare.rests();
}

/// #2536: what ends a sign-in after all is the third status in a row that
/// does not come. The next begins as soon as Tailscale says that it is
/// signed out.
#[test]
fn ts_04_the_third_missed_status_in_a_row_ends_a_sign_in() {
    let (mut bare, login) = Bare::shown();
    assert_eq!(bare.misses(), [silent()]);
    assert_eq!(bare.misses(), NOTHING);
    bare.rests();
    assert_eq!(bare.misses(), [done()]);
    assert_eq!(bare.ended(), login);
    bare.rests();
    assert_eq!(bare.misses(), NOTHING);
    assert_eq!(bare.poll(&signed_out()), [needed(None)]);
    let again = bare.login();
    bare.prints(again, ADDRESS);
    assert_eq!(bare.said(), [show(2, SIGN_IN, Some(ADDRESS))]);
}

/// #2536: a `tailscale` that is gone ends a sign-in at once: there is
/// nothing left to sign in to.
#[test]
fn ts_04_a_sign_in_ends_at_once_when_tailscale_is_gone() {
    let (mut bare, login) = Bare::shown();
    bare.acts(POLL);
    let asked = bare.asked(support::STATUS);
    bare.ends(asked, RunEnd::NotStarted);
    assert_eq!(bare.said(), NOTHING);
    let version = bare.asked(&["version"]);
    bare.ends(version, RunEnd::NotStarted);
    let said = bare.said();
    assert_eq!((said.len(), &said[0]), (2, &done()));
    assert_eq!(said[1]["params"]["code"], "provider-missing");
    assert_eq!(bare.ended(), login);
    bare.rests();
}
