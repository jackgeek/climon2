//! NG-01 and FP-07 over pipes, with no host's code: a provider stand-in
//! plays `ngrok` 3.39.14 and the plugin's clock is the test's.
//! `tests/sign_in.rs` holds the sign-in to each line.
mod support;

use std::fs;
use support::{
    MALFORMED, MISSING, NOTHING, POLL, REVOKED, Relay, SAVE, START, TOKEN, VERSION, asked_for,
    begins, beside, by_hand, done, needed, refused, script, show, signed_in, typed, unsaved,
};

/// NG-01, from the first answer to the last: no token, a malformed one, a
/// revoked one, and one that is good. Each is saved once by `ngrok config
/// add-authtoken`, and no other call has it among its arguments.
#[test]
fn ng_01_the_user_pastes_tokens_until_one_is_good() {
    let mut relay = Relay::new("start-no-token");
    let mut said = relay.says();
    assert_eq!(said, asked_for(1, MISSING));
    for (nth, start, wrong) in [
        (1, "start-malformed", MALFORMED),
        (2, "start-revoked", REVOKED),
    ] {
        relay.becomes(start);
        relay.served.answer(&said[1], typed(nth, TOKEN));
        said = relay.says();
        assert_eq!(said, asked_for(nth + 1, wrong));
    }
    relay.becomes("start-signed-in");
    relay.served.answer(&said[1], typed(3, TOKEN));
    assert_eq!(relay.says(), [signed_in()]);
    assert_eq!(relay.served.idle(), NOTHING);

    let saves = relay.calls(SAVE);
    assert_eq!(saves.len(), 3);
    for save in saves {
        assert_eq!(save.arguments(), [SAVE, &[TOKEN]].concat());
    }
    let starts = relay.calls(START);
    assert_eq!((starts.len(), relay.calls(VERSION).len()), (4, 1));
    for call in relay.provider.calls() {
        let holds = call.arguments().concat().contains(TOKEN);
        assert_eq!(holds, begins(&call, SAVE));
        assert_eq!(
            call.environment("NGROK_AUTHTOKEN"),
            std::env::var("NGROK_AUTHTOKEN").ok()
        );
    }
    // The start that learned of the login is not left running.
    starts[3].wait_for_end();
    relay.finish();
}

/// ngrok repeats the token as it fails to save it, and nobody hears it.
#[test]
fn a_token_that_is_not_saved_is_told_in_the_plugins_own_words() {
    let mut relay = Relay::new("start-no-token");
    relay.provider.answer(SAVE, script("save-fails"));
    let said: [_; 2] = relay.says();
    relay.served.answer(&said[1], typed(1, TOKEN));
    assert_eq!(relay.says(), [show(2, &unsaved())]);
    relay.finish();
}

/// NG-01: `cancelled` and `unsupported` leave the state as it is, and a
/// token the user then saves with ngrok itself is noticed.
#[test]
fn ng_01_after_a_cancel_a_token_saved_by_hand_is_noticed() {
    for code in ["cancelled", "unsupported"] {
        let mut relay = Relay::new("start-no-token");
        let said: [_; 2] = relay.says();
        assert_eq!(said[0], needed(&by_hand(MISSING)));
        relay.served.answer(&said[1], refused(1, code));
        assert_eq!(relay.served.idle(), NOTHING);
        relay.becomes("start-signed-in");
        fs::write(relay.folder.path().join("ngrok.yml"), "a token").unwrap();
        relay.served.advance(POLL);
        assert_eq!(relay.says(), [signed_in()]);
        assert!(relay.calls(SAVE).is_empty());
        relay.finish();
    }
}

/// FP-07: two plugins of one user wait for a token. It is pasted into one,
/// and the other notices and withdraws its prompt.
#[test]
fn fp_07_a_token_saved_by_another_instance_withdraws_the_prompt() {
    let mut first = Relay::new("start-no-token");
    let mut second = beside(&first.provider);
    let said: [_; 2] = first.says();
    assert_eq!(said, asked_for(1, MISSING));
    assert_eq!([second.next(), second.next()], said);
    first.becomes("start-signed-in");
    first.served.answer(&said[1], typed(1, TOKEN));
    assert_eq!(first.says(), [signed_in()]);
    // As the real program does when it saves one.
    fs::write(first.folder.path().join("ngrok.yml"), "a token").unwrap();
    second.advance(POLL);
    assert_eq!([second.next(), second.next()], [done(), signed_in()]);
    assert_eq!(first.calls(SAVE).len(), 1);
    second.close();
    second.over();
    first.finish();
}
