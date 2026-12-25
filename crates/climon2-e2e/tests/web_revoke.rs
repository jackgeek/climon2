//! #1355 (spec #1300): revoking one paired browser, at the Web layer: the
//! packaged web monitor, the packaged `c2 web revoke` and browser
//! stand-ins, with no browser. The scenario is WREV-01 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`), which
//! is evidence for the threat model's THR-01, with the ticket's own bound:
//! a web monitor that does not answer is left as it is. Every expectation
//! is written here from that row, from resolutions #236 (item 16), #1142
//! (items 2, 4, 5 and 16) and #1143 (items 2 and 12), and from the
//! protocol's pages of `browser_revoke` and `reread`.
//!
//! What the page shows of a revocation is the Page layer's
//! (`browser/tests/revoked.spec.ts`).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    browser_pairing::Browser,
    browser_signin::{Answering, CLOSE, Heard, PONG_MESSAGE, Socket},
    give_up,
    web::WebMonitor,
};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    thread,
};
use support::{
    Package,
    library::archive,
    scripted, scripted_with,
    web::{announced, c2, next, pair, paired, quiet, started, unhurried},
};

/// The one frame a browser that is not paired gets: a close with code
/// 4003 and nothing more.
const NOT_PAIRED: [u8; 4] = [0x88, 0x02, 0x0f, 0xa3];

/// What a web view is told after its `hello`, in this order.
const FIRST: [&str; 6] = [
    "setup",
    "monitor",
    "sessions",
    "selection",
    "preferences",
    "pairing",
];

/// A web view of `browser` that has read everything it is told at first.
fn opened(browser: &Browser) -> Socket {
    let mut view = browser.view();
    assert_eq!(FIRST.map(|_| next(&mut view)["type"].clone()), FIRST);
    view
}

/// Holds that the web monitor closed `view` with 4003 and told it nothing
/// before that but the list of paired browsers, which is told whenever
/// a browser connects or leaves, and ended the connection once the close
/// was answered. On a release archive's clock a `ping` may come first,
/// which is answered.
fn assert_closed(view: &mut Socket, what: &str) {
    loop {
        let Heard::Frame(frame) = view.hear_past_lists() else {
            panic!("{what}: the connection ended with no close");
        };
        if archive() && frame.text() == Some("{\"type\":\"ping\"}") {
            view.say(PONG_MESSAGE);
            continue;
        }
        assert_eq!(frame.bytes, NOT_PAIRED, "{what}: {frame:?}");
        let _ = view.send(CLOSE, &frame.payload);
        assert_eq!(view.hear(), Heard::Ended, "{what}: after the close");
        return;
    }
}

/// Holds that `browser` signs in no more: its good signature of a new
/// challenge gets the close of a browser that is not paired.
fn assert_signs_in_no_more(browser: &Browser, what: &str) {
    let mut socket = browser.socket();
    let nonce = socket.challenge();
    socket.say(&browser.answer(&socket, &nonce, Answering::Rightly));
    assert_closed(&mut socket, what);
}

/// `c2 web revoke <named>`, run as a script runs it.
fn revoke(package: &Package, named: &str) -> Output {
    scripted(package, "c2", &["web", "revoke", named])
}

/// Holds that `revoked` succeeded and said that it revoked `browser`,
/// paired under `name`, and nothing else.
fn assert_revoked(revoked: &Output, name: &str, browser: &Browser) {
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");
    let said = format!(
        "Revoked \"{name}\" (browser ID {}).\n",
        browser.browser_id()
    );
    assert_eq!(String::from_utf8_lossy(&revoked.stdout), said);
    assert!(revoked.stderr.is_empty(), "{revoked:?}");
}

/// What a failed `revoked` said on stderr, after the climon2 error code.
fn refusal(revoked: &Output) -> String {
    assert_eq!(revoked.status.code(), Some(125), "{revoked:?}");
    String::from_utf8(revoked.stderr.clone()).expect("UTF-8 on stderr")
}

/// The keys of the browsers that the home's file of paired browsers holds.
fn keys(package: &Package) -> Vec<String> {
    let paired = paired(package);
    let keys = paired.iter().map(|browser| browser["key"].as_str());
    keys.map(|key| key.expect("a key").to_owned()).collect()
}

/// Asks on `view`, as request `id`, for the browser with the browser ID
/// `browser` to be revoked.
fn ask(view: &mut Socket, id: u64, browser: &str) {
    let request = json!({ "type": "browser_revoke", "id": id, "browser": browser });
    view.say(&request.to_string());
}

/// WREV-01 (P16, L28-29, D19, C4-5), evidence for THR-01: a browser that
/// is revoked from the serving machine, from another paired browser or
/// from itself has its every web view closed at once with 4003, one that
/// had not said `hello` among them, and nothing it signs is accepted
/// again. Nothing is asked first, the command returns only once the web
/// views are closed, and no other browser's web view is touched. With the
/// web monitor stopped the command revokes all the same, and the browser
/// is refused when the web monitor runs again. A release archive runs all
/// of it on the system's clock.
#[test]
fn wrev_01_a_revoked_browser_is_closed_at_once_and_signs_in_no_more() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let tablet = pair(&package, &web, "Tablet");

    // From the serving machine, by its name.
    let mut views = [opened(&phone), opened(&phone)];
    let mut greeting = phone.sign_in();
    let mut other = opened(&laptop);
    assert_revoked(&revoke(&package, "Phone"), "Phone", &phone);
    for view in &mut views {
        assert_closed(view, "a web view, revoked by the command");
    }
    assert_closed(&mut greeting, "a web view that had not said hello");
    assert_signs_in_no_more(&phone, "revoked by the command");
    assert_eq!(keys(&package), [laptop.key_text(), tablet.key_text()]);
    // Another browser's web view stays, and is told of it (WTOAST-03).
    let gone = format!(
        "Revoked \"Phone\" ({}) at {}, on this machine",
        phone.browser_id(),
        phone.origin()
    );
    announced(&mut other, &gone);
    assert!(quiet(&mut other), "another browser's web view stays");

    // From another paired browser, by its browser ID.
    let mut views = [opened(&tablet), opened(&tablet)];
    ask(&mut other, 1, &tablet.browser_id());
    let result = json!({ "type": "result", "id": 1, "error": null });
    assert_eq!(next(&mut other), result);
    let gone = format!(
        "Revoked \"Tablet\" ({}) at {}, in \"Laptop\" ({})",
        tablet.browser_id(),
        tablet.origin(),
        laptop.browser_id()
    );
    announced(&mut other, &gone);
    for view in &mut views {
        assert_closed(view, "a web view, revoked by another browser");
    }
    assert_signs_in_no_more(&tablet, "revoked by another browser");
    assert_eq!(keys(&package), [laptop.key_text()]);
    // A browser that is gone cannot be revoked again, and nobody is closed.
    ask(&mut other, 2, &tablet.browser_id());
    let gone = json!({ "code": "gone", "text": null });
    assert_eq!(next(&mut other)["error"], gone);
    assert!(quiet(&mut other));

    // From itself: every web view of it, the one that asked too, which is
    // told nothing more.
    let mut beside = opened(&laptop);
    ask(&mut other, 3, &laptop.browser_id());
    assert_closed(&mut other, "the web view that revoked its own browser");
    assert_closed(&mut beside, "another web view of that browser");
    assert_signs_in_no_more(&laptop, "revoked by itself");
    assert_eq!(paired(&package), Vec::<Value>::new());

    // With the web monitor stopped, by its browser ID.
    let again = pair(&package, &web, "Again");
    let kept = pair(&package, &web, "Kept");
    web.stop(Signal::SIGTERM);
    assert_revoked(&revoke(&package, &again.browser_id()), "Again", &again);
    assert_eq!(keys(&package), [kept.key_text()]);
    let unknown = refusal(&revoke(&package, "Again"));
    let nobody = "climon2: error: no paired browser has the name or the browser ID \"Again\", and \
                  no passkey has that passkey ID\n";
    assert_eq!(unknown, nobody);
    let web = WebMonitor::start(&package.isolation, &c2(&package, &["web"]))
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    assert_signs_in_no_more(&again, "revoked while the web monitor was stopped");
    assert!(kept.sign_in().is_open_and_quiet(), "the other stays paired");
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// C2: a name that two paired browsers share revokes neither, and the
/// command lists their browser IDs, by which each is revoked alone.
#[test]
fn a_name_that_two_browsers_share_revokes_neither() {
    let package = Package::new();
    let web = started(&package, "");
    let one = pair(&package, &web, "Phone");
    let two = pair(&package, &web, "Phone");
    let mut ids = [one.browser_id(), two.browser_id()];
    ids.sort();
    let shared = format!(
        "climon2: error: the name \"Phone\" is shared by the paired browsers with the browser \
         IDs {} and {}; name one by its browser ID\n",
        ids[0], ids[1]
    );
    assert_eq!(refusal(&revoke(&package, "Phone")), shared);
    assert_eq!(keys(&package), [one.key_text(), two.key_text()]);
    assert!(one.sign_in().is_open_and_quiet());
    assert_revoked(&revoke(&package, &two.browser_id()), "Phone", &two);
    assert_eq!(keys(&package), [one.key_text()]);
    assert!(one.sign_in().is_open_and_quiet());
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// Moves the clock of a command, in `file`, to `millis` past its start.
fn move_to(file: &Path, millis: u64) {
    let written = file.with_extension("new");
    fs::write(&written, millis.to_string()).expect("write the clock");
    fs::rename(&written, file).expect("replace the clock");
}

/// Waits until the command whose clock is in `file` has ended a wait at
/// `millis` and waits on.
fn waits_at(file: &Path, millis: u64) {
    let acknowledged = PathBuf::from(format!("{}.ack", file.display()));
    let what = format!("the command to wait on at {millis} ms");
    give_up::wait_for(&what, || {
        let read = fs::read_to_string(&acknowledged).ok();
        (read == Some(millis.to_string())).then_some(())
    });
}

/// C16, a part of WCMD-05: a web monitor that does not answer is not
/// stopped by revoking one browser. The browser is revoked in the file,
/// and the command waits 5 seconds on the test's clock for the answer,
/// and not a millisecond less. Then it fails with the climon2 error code
/// and names what shuts every browser out. The web monitor is the same
/// process afterwards, and closes the web view once it goes on. A release
/// archive has no clock to move, so this does not run against one.
#[test]
fn revoking_one_browser_stops_no_web_monitor_that_does_not_answer() {
    if archive() {
        return;
    }
    let package = Package::new();
    let mut web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let mut view = opened(&phone);
    let clock = package.isolation.home().join("revoke-clock");
    move_to(&clock, 0);
    web.signal(Signal::SIGSTOP);
    let revoked = thread::scope(|scope| {
        let command = scope.spawn(|| {
            let hook = [("CLIMON2_WEB_CLOCK", clock.as_path())];
            let args = ["web", "revoke", "Phone"];
            scripted_with(&package, "c2", &args, Stdio::piped(), &hook)
        });
        waits_at(&clock, 0);
        assert_eq!(
            paired(&package),
            Vec::<Value>::new(),
            "the file is changed first"
        );
        move_to(&clock, 4_999);
        waits_at(&clock, 4_999);
        move_to(&clock, 5_000);
        command.join().expect("the command")
    });
    assert_eq!(
        refusal(&revoked),
        "climon2: error: the web monitor did not answer, so a web view of that browser may \
         still be connected. Nothing was stopped. To shut every browser out, run c2 web revoke \
         --all\n"
    );
    let said = format!("Revoked \"Phone\" (browser ID {}).\n", phone.browser_id());
    assert_eq!(String::from_utf8_lossy(&revoked.stdout), said);

    // Nothing was stopped: the same web monitor goes on, and then does
    // what it was asked.
    web.signal(Signal::SIGCONT);
    assert_closed(&mut view, "once the web monitor goes on");
    assert!(web.runs());
    assert_signs_in_no_more(&phone, "revoked while the web monitor stood still");
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}
