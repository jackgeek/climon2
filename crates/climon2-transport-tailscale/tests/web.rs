//! The web role line by line, with no process: what the plugin asks to be
//! run, what it tells its host, and when. `tests/web_runs.rs` runs it with
//! the provider stand-in.
mod support;

use climon2_plugin_base::{Ask, Run, RunEnd};
use serde_json::{Value, json};
use std::time::Duration;
use support::{
    Bare, CERTIFICATES, CERTIFICATES_PAGE, NAME, NOTHING, SERVES, STATUS, TARGET, dismissed, done,
    needed, not_the_operator, refused, retrying, show, silent, state, uncertified, up_on,
};

const EXITED: RunEnd = RunEnd::Exited(Some(1));
const ORIGIN: &str = "https://my-laptop.tail0a1b2.ts.net";
const SERVE: &[&str] = &["serve", "--https=443", TARGET];
const FUNNEL: &[&str] = &["funnel", "--https=443", TARGET];

/// Tailscale running on a machine of `name`, with `certificates`, which its
/// policy allows Funnel.
fn status(name: &str, certificates: Value) -> Value {
    let machine = json!({"DNSName": name, "TailscaleIPs": ["100.64.0.5"],
        "Capabilities": ["funnel"], "CapMap": {"funnel": null}});
    json!({"BackendState": "Running", "Self": machine, "CertDomains": certificates})
}

fn certified() -> Value {
    status(&format!("{NAME}."), json!([NAME]))
}

fn uncertified_status() -> Value {
    status(&format!("{NAME}."), Value::Null)
}

fn starting() -> Value {
    state(json!({"state": "starting"}))
}

/// The prompt `id` for the certificates.
fn asks(id: i64) -> Value {
    show(id, CERTIFICATES, Some(CERTIFICATES_PAGE))
}

/// The plugin with `options`, up on `origin` by `command`.
fn served(options: Value, command: &[&str], origin: &str, reach: &str) -> (Bare, Run) {
    let mut bare = Bare::publishing(options);
    assert_eq!(bare.status(&certified()), NOTHING);
    let serve = bare.asked(command);
    bare.rests();
    bare.prints(serve, SERVES);
    assert_eq!(bare.said(), [up_on(origin, reach)]);
    (bare, serve)
}

/// TS-01: the command, the address and the facts of each written option.
/// `funnel` opens the web monitor only when it is written, and `true`.
#[test]
fn ts_01_the_options_choose_the_command_the_address_and_the_facts() {
    let at_8443 = &format!("{ORIGIN}:8443");
    let serve_8443 = ["serve", "--https=8443", TARGET];
    let funnel_8443 = ["funnel", "--https=8443", TARGET];
    for (options, command, origin, reach) in [
        (json!({}), SERVE, ORIGIN, "gated"),
        (json!({"https_port": 443}), SERVE, ORIGIN, "gated"),
        (json!({"https_port": 8443}), &serve_8443, at_8443, "gated"),
        (json!({"funnel": false}), SERVE, ORIGIN, "gated"),
        (json!({"funnel": true}), FUNNEL, ORIGIN, "open"),
        (
            json!({"funnel": true, "https_port": 8443}),
            &funnel_8443,
            at_8443,
            "open",
        ),
    ] {
        let (mut bare, _) = served(options, command, origin, reach);
        assert_eq!(bare.poll(&certified()), NOTHING);
        bare.rests();
    }
}

/// TS-01: no word the command prints is taken for the address, and nothing
/// is up before Tailscale says that it serves.
#[test]
fn ts_01_the_address_is_the_statuss_and_not_the_commands() {
    let mut bare = Bare::publishing(json!({}));
    bare.status(&certified());
    let serve = bare.asked(SERVE);
    for line in ["Available on the internet:", "https://elsewhere.example/"] {
        bare.prints(serve, line);
    }
    assert_eq!(bare.said(), NOTHING);
    bare.prints(serve, SERVES);
    assert_eq!(bare.said(), [up_on(ORIGIN, "gated")]);
}

/// TS-05: nothing is run while there is no certificate name, in either
/// mode. The prompt is withdrawn, and the command run, when there is one.
#[test]
fn ts_05_nothing_serves_before_a_certificate_name_appears() {
    for (options, command, reach) in [
        (json!({}), SERVE, "gated"),
        (json!({"funnel": true}), FUNNEL, "open"),
    ] {
        let mut bare = Bare::publishing(options);
        assert_eq!(bare.status(&uncertified_status()), [asks(1)]);
        bare.rests();
        for none in [json!([]), json!([""]), Value::Null] {
            assert_eq!(bare.poll(&status(NAME, none)), NOTHING);
            bare.rests();
        }
        assert_eq!(bare.poll(&certified()), [done()]);
        let serve = bare.asked(command);
        bare.prints(serve, SERVES);
        assert_eq!(bare.said(), [up_on(ORIGIN, reach)]);
    }
}

/// TS-05: once the prompt is gone, however it went, the state says the same
/// and the user is not asked again. It goes on looking.
#[test]
fn ts_05_after_the_prompt_the_state_says_the_same() {
    for answer in [
        dismissed(1),
        refused(1, "cancelled"),
        refused(1, "internal"),
        refused(1, "unsupported"),
    ] {
        let mut bare = Bare::publishing(json!({}));
        assert_eq!(bare.status(&uncertified_status()), [asks(1)]);
        assert_eq!(bare.hears(&answer), [uncertified()], "{answer}");
        assert_eq!(bare.poll(&uncertified_status()), NOTHING);
        bare.rests();
        assert_eq!(bare.poll(&certified()), [starting()]);
        let serve = bare.asked(SERVE);
        bare.prints(serve, SERVES);
        assert_eq!(bare.said(), [up_on(ORIGIN, "gated")]);
    }
}

/// Certificates that are turned off later end what is served, and are asked
/// for anew. A host that has nowhere to show a prompt is sent no other.
#[test]
fn certificates_that_go_away_end_what_is_served() {
    let (mut bare, serve) = served(json!({}), SERVE, ORIGIN, "gated");
    assert_eq!(bare.poll(&uncertified_status()), [asks(1), starting()]);
    assert_eq!(bare.ended(), serve);
    bare.rests();
    assert_eq!(bare.hears(&refused(1, "unsupported")), [uncertified()]);
    assert_eq!(bare.poll(&certified()), [starting()]);
    bare.asked(SERVE);
    assert_eq!(bare.poll(&uncertified_status()), [uncertified()]);
}

/// The sign-in and the certificates share the host's one prompt, and what
/// it said of having nowhere to show it.
#[test]
fn a_host_with_nowhere_to_prompt_is_not_prompted_by_the_other_part() {
    let signed_out = json!({"BackendState": "NeedsLogin"});
    let mut bare = Bare::publishing(json!({}));
    assert_eq!(bare.status(&uncertified_status()), [asks(1)]);
    assert_eq!(bare.hears(&refused(1, "unsupported")), [uncertified()]);
    assert_eq!(bare.poll(&signed_out), [needed(None)]);
    bare.rests();

    let mut bare = Bare::publishing(json!({}));
    let unapproved = json!({"BackendState": "NeedsMachineAuth"});
    assert_eq!(bare.status(&unapproved).len(), 2);
    assert_eq!(bare.hears(&refused(1, "unsupported")), NOTHING);
    assert_eq!(bare.poll(&uncertified_status()), [uncertified()]);
}

/// Tailscale that stops running takes the prompt with it, and it is shown
/// again when it still holds afterwards.
#[test]
fn the_prompt_goes_with_tailscale_and_comes_back_with_it() {
    let mut bare = Bare::publishing(json!({}));
    assert_eq!(bare.status(&uncertified_status()), [asks(1)]);
    let expired = json!({"BackendState": "Running", "Self": {"Expired": true}});
    assert_eq!(bare.poll(&expired), [done(), needed(None)]);
    assert_eq!(bare.poll(&uncertified_status()), [asks(2), starting()]);
}

/// TS-06: a tailnet whose policy does not allow Funnel is served in no
/// other way, and its user is told why. Either form in which Tailscale says
/// what is allowed will do.
#[test]
fn ts_06_without_funnel_in_the_policy_nothing_is_served() {
    let message = "Your tailnet's policy does not let this machine use Funnel, which the option \
                   funnel = true asks for. See https://tailscale.com/s/no-funnel";
    let mut denied = certified();
    denied["Self"]["Capabilities"] = json!(["https"]);
    denied["Self"]["CapMap"] = json!({"https": null, "funnel-ports": [443]});
    let mut bare = Bare::publishing(json!({"funnel": true}));
    assert_eq!(bare.status(&denied), [retrying("provider-error", message)]);
    bare.rests();
    let (mut older, mut newer) = (denied.clone(), denied.clone());
    older["Self"]["Capabilities"] = json!(["funnel"]);
    newer["Self"]["CapMap"] = json!({"funnel": null});
    for allowed in [older, newer] {
        assert_eq!(bare.poll(&allowed), [starting()]);
        let funnel = bare.asked(FUNNEL);
        assert_eq!(bare.poll(&denied), [retrying("provider-error", message)]);
        assert_eq!(bare.ended(), funnel);
        bare.rests();
    }
    // Served to the tailnet, it is not asked for.
    let mut bare = Bare::publishing(json!({}));
    assert_eq!(bare.status(&denied), NOTHING);
    bare.asked(SERVE);
}

/// A machine with another name is served by a new command, since Tailscale
/// serves it by its name. One without a name is not served.
#[test]
fn another_name_is_served_anew_and_none_is_not_served() {
    let (mut bare, serve) = served(json!({}), SERVE, ORIGIN, "gated");
    let renamed = status("New-Name.tail0a1b2.ts.net.", json!(["new-name"]));
    assert_eq!(bare.poll(&renamed), [starting()]);
    assert_eq!(bare.ended(), serve);
    let serve = bare.asked(SERVE);
    bare.rests();
    bare.prints(serve, SERVES);
    let origin = "https://new-name.tail0a1b2.ts.net";
    assert_eq!(bare.said(), [up_on(origin, "gated")]);
    let nameless = "Tailscale gives this machine no name in your tailnet";
    let nameless = retrying("provider-error", nameless);
    assert_eq!(bare.poll(&status("", json!([NAME]))), [nameless]);
    assert_eq!(bare.ended(), serve);
    bare.rests();
}

/// What is served ends when Tailscale says that it does not run, and is
/// left alone when no status comes.
#[test]
fn what_is_served_ends_with_tailscale_and_not_with_a_lost_status() {
    let (mut bare, serve) = served(json!({"funnel": true}), FUNNEL, ORIGIN, "open");
    bare.acts(support::POLL);
    let look = bare.asked(STATUS);
    bare.ends(look, EXITED);
    assert_eq!(bare.said(), [silent()]);
    bare.rests();
    assert_eq!(bare.poll(&certified()), [up_on(ORIGIN, "open")]);
    bare.rests();
    assert_eq!(bare.poll(&json!({"BackendState": "Stopped"})).len(), 1);
    assert_eq!(bare.ended(), serve);
    bare.rests();
    assert_eq!(bare.poll(&certified()), [starting()]);
    bare.asked(FUNNEL);
}

/// #2536: a status that does not come in its 15 seconds says nothing of what
/// is served, nor of the certificates. However many do not, the command goes
/// on, the prompt stays, and the user is not asked again.
#[test]
fn ts_05_a_status_that_does_not_come_ends_neither_the_command_nor_the_prompt() {
    let (mut bare, serve) = served(json!({}), SERVE, ORIGIN, "gated");
    three_missed(&mut bare);
    assert_eq!(bare.poll(&certified()), [up_on(ORIGIN, "gated")]);
    bare.rests();

    // The same command, and the prompt it is ended for.
    assert_eq!(bare.poll(&uncertified_status()), [asks(1), starting()]);
    assert_eq!(bare.ended(), serve);
    three_missed(&mut bare);
    assert_eq!(bare.poll(&uncertified_status()), [starting()]);
    bare.rests();

    // One the user has read is not shown again either.
    assert_eq!(bare.hears(&dismissed(1)), [uncertified()]);
    three_missed(&mut bare);
    assert_eq!(bare.poll(&uncertified_status()), [uncertified()]);
    bare.rests();
}

/// Three statuses in a row do not come. The state alone says so, once.
fn three_missed(bare: &mut Bare) {
    for said in [vec![silent()], NOTHING.to_vec(), NOTHING.to_vec()] {
        assert_eq!(bare.misses(), said);
        bare.rests();
    }
}

/// TS-06: a user whom Tailscale lets serve nothing is told what to do, and
/// it is tried again a second later, by the same command.
#[test]
fn ts_06_a_refusal_is_told_and_tried_again() {
    for (options, command) in [(json!({}), SERVE), (json!({"funnel": true}), FUNNEL)] {
        let mut bare = Bare::publishing(options);
        bare.status(&certified());
        let serve = bare.asked(command);
        bare.prints(serve, "Access denied: serve config denied");
        bare.ends(serve, EXITED);
        let mut message = not_the_operator();
        if cfg!(windows) {
            message = message.replace("sending serve config: ", "");
        }
        assert_eq!(bare.said(), [retrying("provider-error", &message)]);
        bare.acts(Duration::from_secs(1));
        let Some(Ask::Start(_, again, _)) = bare.session.asked() else {
            panic!("nothing was tried again");
        };
        assert_eq!(again.get_args().collect::<Vec<_>>(), command);
    }
}
