//! NG-01, the sign-in, with no process and no loop: the test plays `ngrok`
//! line by line and the host answer by answer, at times it names.
//! `tests/sign_in_runs.rs` has a provider stand-in play it.
mod support;

use climon2_plugin_base::{Run, RunEnd, Stream};
use serde_json::Value;
use std::fs;
use support::{
    Bare, MALFORMED, MISSING, NOTHING, POLL, RETRY, REVOKED, SESSION, TOKEN, ask, asked_for,
    by_hand, dismissed, done, failure, needed, paste, refused, show, signed_in, typed, unsaved,
};

/// The plugin when ngrok has no authtoken, with the prompt 1 open.
fn asked() -> Bare {
    let (mut bare, run) = Bare::found();
    assert_eq!(bare.refuses(run, "4018"), asked_for(1, MISSING));
    bare.rests();
    bare
}

/// The same once the user has pasted `line` and ngrok has the token of it.
fn pasted(line: &str) -> (Bare, Run) {
    let mut bare = asked();
    assert_eq!(bare.hears(&typed(1, line)), NOTHING);
    let (run, token) = bare.save();
    assert_eq!(token, TOKEN);
    bare.rests();
    (bare, run)
}

/// `run` opens its session, and is ended.
fn signs_in(bare: &mut Bare, run: Run) -> Vec<Value> {
    bare.prints(run, SESSION);
    assert_eq!(bare.ended(), run);
    bare.said()
}

/// NG-01: with no authtoken the state is `sign-in-needed` and one hidden
/// `ask` names the dashboard page. The answer goes to `ngrok config
/// add-authtoken`, once, and a start that then succeeds is the login.
#[test]
fn ng_01_a_pasted_token_is_saved_by_ngrok_and_tried_at_once() {
    for line in [TOKEN, &format!("  {TOKEN}\t\r")] {
        let (mut bare, save) = pasted(line);
        bare.prints(save, &format!("saved {TOKEN}"));
        bare.ends(save, 0);
        assert_eq!(bare.said(), NOTHING);
        let run = bare.start();
        assert_eq!(signs_in(&mut bare, run), [signed_in()]);
        bare.rests();
        assert_eq!(bare.wakes(), None);
        // Nothing that comes late begins anything.
        bare.ends(run, 0);
        assert_eq!(bare.said(), NOTHING);
        bare.rests();
    }
}

/// NG-01: after a cancel, and where the host did not show it or cannot
/// prompt, the plugin stays in `sign-in-needed` and tries again every 60
/// seconds without asking. A start that succeeds is the login.
#[test]
fn ng_01_a_user_who_backs_out_is_not_asked_again() {
    for code in ["cancelled", "internal", "unsupported"] {
        let mut bare = asked();
        assert_eq!(bare.hears(&refused(1, code)), NOTHING, "{code}");
        for _ in 0..3 {
            let run = bare.starts_again();
            assert_eq!(bare.refuses(run, "4018"), NOTHING, "{code}");
            bare.rests();
        }
        let run = bare.starts_again();
        assert_eq!(signs_in(&mut bare, run), [signed_in()], "{code}");
    }
}

/// NG-01: a host that cannot prompt is not asked for another reason either.
/// The state goes on saying what is wrong.
#[test]
fn ng_01_a_host_that_cannot_prompt_is_never_prompted_again() {
    let mut bare = asked();
    assert_eq!(bare.hears(&refused(1, "unsupported")), NOTHING);
    let run = bare.starts_again();
    assert_eq!(bare.refuses(run, "107"), [needed(&by_hand(REVOKED))]);
    bare.rests();
}

/// NG-01: while the prompt is open the plugin goes on trying, and leaves the
/// prompt alone when nothing is new. A token saved elsewhere withdraws it.
#[test]
fn ng_01_a_login_from_elsewhere_withdraws_the_prompt() {
    let mut bare = asked();
    let run = bare.starts_again();
    assert_eq!(bare.refuses(run, "4018"), NOTHING);
    let run = bare.starts_again();
    assert_eq!(signs_in(&mut bare, run), [done(), signed_in()]);
}

/// NG-01: a malformed or revoked token gets one fresh prompt that says
/// which, also in place of a prompt that is open.
#[test]
fn ng_01_a_malformed_or_revoked_token_gets_one_fresh_prompt_that_says_which() {
    for (code, wrong) in [("105", MALFORMED), ("107", REVOKED)] {
        let (mut bare, save) = pasted(TOKEN);
        bare.ends(save, 0);
        let run = bare.start();
        assert_eq!(bare.refuses(run, code), asked_for(2, wrong));
        assert_eq!(bare.hears(&refused(2, "cancelled")), NOTHING);
        let run = bare.starts_again();
        assert_eq!(bare.refuses(run, code), NOTHING);

        // Another token that is wrong in the same way is news.
        let (mut bare, run) = Bare::found();
        assert_eq!(bare.refuses(run, code), asked_for(1, wrong));
        bare.hears(&typed(1, TOKEN));
        let (save, _) = bare.save();
        bare.ends(save, 0);
        let run = bare.start();
        assert_eq!(bare.refuses(run, code), [ask(2, &paste(wrong))]);

        let mut bare = asked();
        let run = bare.starts_again();
        let [state, ask] = asked_for(2, wrong);
        assert_eq!(bare.refuses(run, code), [state, done(), ask]);
    }
}

/// An answer in no authtoken's form reaches no command line. One fresh
/// prompt says so.
#[test]
fn an_answer_in_no_tokens_form_is_run_nowhere() {
    let long = "a".repeat(257);
    for line in [
        "",
        "  ",
        "-",
        "--config",
        "-2pasted",
        " --log=/tmp/x",
        "ngrok config add-authtoken 2pasted",
        "2pasted 2pasted",
        "2pasted\n2pasted",
        "2pasted;",
        "2pasted=",
        "$2pasted",
        "2past\u{e9}d",
        "2pasted\u{0}",
        &long,
    ] {
        let mut bare = asked();
        let again = [ask(2, &paste(MALFORMED))];
        assert_eq!(bare.hears(&typed(1, line)), again, "{line:?}");
        bare.rests();
        // The next answer is taken as the first one was.
        assert_eq!(bare.hears(&typed(2, TOKEN)), NOTHING);
        assert_eq!(bare.save().1, TOKEN);
    }
    let longest = "a".repeat(256);
    for token in ["2", "_2-", &longest] {
        let mut bare = asked();
        assert_eq!(bare.hears(&typed(1, token)), NOTHING);
        assert_eq!(bare.save().1, token);
    }
}

/// ngrok could not save it, did not answer in 15 seconds, or is gone. The
/// user is told in the plugin's own words, the token is not handed over
/// again, and the plugin goes on trying.
#[test]
fn a_token_that_ngrok_does_not_save_is_not_handed_over_again() {
    for end in [
        Some(RunEnd::Exited(Some(1))),
        Some(RunEnd::Exited(None)),
        Some(RunEnd::NotStarted),
        None,
    ] {
        let (mut bare, save) = pasted(TOKEN);
        bare.prints_on(save, Stream::Errors, &format!("ERROR: {TOKEN}"));
        match end {
            Some(end) => bare.ends_as(save, end),
            None => {
                bare.acts(std::time::Duration::from_secs(15));
                assert_eq!(bare.ended(), save);
            }
        }
        assert_eq!(bare.said(), [show(2, &unsaved())], "{end:?}");
        assert_eq!(bare.hears(&dismissed(2)), NOTHING);
        let run = bare.starts_again();
        assert_eq!(bare.refuses(run, "4018"), NOTHING);
        let run = bare.starts_again();
        assert_eq!(signs_in(&mut bare, run), [signed_in()]);
    }
}

/// The answer comes while ngrok is being started: that start knows nothing
/// of the token, and makes way for it.
#[test]
fn a_token_pasted_during_a_start_ends_that_start() {
    let mut bare = asked();
    let run = bare.starts_again();
    assert_eq!(bare.hears(&typed(1, TOKEN)), NOTHING);
    assert_eq!(bare.ended(), run);
    let (save, _) = bare.save();
    // What the ended start still says is nothing.
    bare.prints(run, &failure("ERR_NGROK_4018"));
    assert_eq!(bare.said(), NOTHING);
    bare.ends(save, 0);
    let run = bare.start();
    assert_eq!(signs_in(&mut bare, run), [signed_in()]);
}

/// The program went away while the user was asked. There is nothing to hand
/// the token to, and it is not kept for later.
#[test]
fn a_token_pasted_while_ngrok_is_gone_is_dropped() {
    let mut bare = asked();
    let run = bare.starts_again();
    fs::remove_file(bare.folder.path().join("ngrok")).unwrap();
    bare.ends_as(run, RunEnd::NotStarted);
    assert_eq!(bare.said().len(), 1);
    assert_eq!(bare.hears(&typed(1, TOKEN)), [show(2, &unsaved())]);
    bare.rests();
    fs::write(bare.folder.path().join("ngrok"), "").unwrap();
    bare.acts(RETRY);
    bare.version();
    bare.start();
}

/// NG-01: ngrok's configuration file changes, appears or goes: ngrok is
/// started at the next look, 5 seconds after the last, and not sooner.
#[test]
fn ng_01_a_change_of_ngroks_configuration_brings_the_next_start_forward() {
    let mut bare = asked();
    let file = bare.configuration();
    let changes: [&dyn Fn(); 3] = [
        &|| fs::write(&file, "one").unwrap(),
        &|| fs::write(&file, "another").unwrap(),
        &|| fs::remove_file(&file).unwrap(),
    ];
    for change in changes {
        bare.acts(POLL);
        bare.rests();
        change();
        bare.acts(POLL);
        let run = bare.start();
        assert_eq!(bare.refuses(run, "4018"), NOTHING);
    }
    // A change made while ngrok is running is seen after it.
    let run = bare.starts_again();
    fs::write(&file, "in between").unwrap();
    assert_eq!(bare.refuses(run, "4018"), NOTHING);
    bare.acts(POLL);
    bare.start();
}

/// NG-01: ngrok uses `NGROK_AUTHTOKEN` before its file. A wrong one is told
/// once as what it is: a token saved in the file would not help.
#[test]
fn ng_01_a_wrong_token_in_the_variable_is_told_and_no_other_is_asked_for() {
    let tail = "It comes from the variable NGROK_AUTHTOKEN, which ngrok uses before its own \
                configuration: correct or remove it, then start climon2 again.";
    for (code, wrong) in [("105", MALFORMED), ("107", REVOKED)] {
        let (mut bare, run) = Bare::with_variable();
        let says = format!("{wrong} {tail}");
        assert_eq!(bare.refuses(run, code), [needed(&says), show(1, &says)]);
        assert_eq!(bare.hears(&dismissed(1)), NOTHING);
        let run = bare.starts_again();
        assert_eq!(bare.refuses(run, code), NOTHING);
    }
    let (mut bare, run) = Bare::with_variable();
    assert_eq!(bare.refuses(run, "4018"), asked_for(1, MISSING));
    let (mut bare, run) = Bare::with_variable();
    assert_eq!(signs_in(&mut bare, run), [signed_in()]);
}

/// An answer to a prompt that is over is nothing.
#[test]
fn an_answer_that_comes_twice_is_taken_once() {
    let (mut bare, save) = pasted(TOKEN);
    assert_eq!(bare.hears(&typed(1, TOKEN)), NOTHING);
    bare.rests();
    bare.ends(save, 0);
    bare.start();
    assert_eq!(bare.hears(&typed(1, TOKEN)), NOTHING);
    bare.rests();
}

/// The token is in the arguments of the one run that saves it, and in
/// nothing else the plugin says or runs, whatever ngrok repeats.
#[test]
fn the_token_is_in_no_message_and_in_no_other_run() {
    let (mut bare, save) = pasted(TOKEN);
    bare.prints(save, &format!("saved {TOKEN}"));
    bare.ends(save, 0);
    let mut said = Vec::new();
    for code in ["105", "107", "4018", "108"] {
        // `asked` holds that no run has a variable set for it.
        let (run, arguments) = bare.asked();
        assert!(!arguments.concat().contains(TOKEN), "{arguments:?}");
        bare.prints(run, &failure(&format!("ERR_NGROK_{code}")));
        bare.prints_on(run, Stream::Errors, &format!("ERROR: {TOKEN}"));
        bare.ends(run, 1);
        said.extend(bare.said());
        if code != "108" {
            assert_eq!(bare.ended(), run);
        }
        for _ in 0..12 {
            bare.acts(POLL);
        }
    }
    assert!(said.len() > 6, "{said:?}");
    for message in said {
        assert!(!message.to_string().contains(TOKEN), "{message}");
    }
}
