//! #1357 (spec #1300): `c2 web revoke --all`, at the Web layer: the
//! packaged web monitor, the packaged command and browser stand-ins, with
//! no browser. The scenarios are WREV-02, WCMD-05 and WCMD-06 of the web
//! monitor acceptance documents (`docs/for-humans/behaviour/web-monitor/`),
//! which are the evidence for the threat model's THR-14. Every expectation
//! is written here from those rows, from resolution #1142 (items 1, 4, 5
//! and 14 to 16) and from the web-control protocol's Opening and `reread`.
//!
//! The one process a test here lets the command stop is the web monitor
//! that the test itself started in its own package's home, and holds.
//!
//! WCMD-05's last part, that revoking one browser stops nothing, is in
//! `web_revoke.rs`.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use climon2_test_term::{
    Terminal,
    browser_pairing::Browser,
    browser_passkey::Device,
    browser_signin::{Answering, CLOSE, HELLO, Heard, PONG_MESSAGE, Socket},
    give_up,
    push_service::{PushService, Subscription},
    web::{STOP, WebClock, WebMonitor, was_killed},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    thread,
};
use support::{
    Package, detach,
    library::archive,
    remote::{finish, listed, report_state, watched},
    restart, scripted, scripted_with,
    web::{announced, c2, config, next, pair, paired, quiet, shown_code, terminal, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// The one frame a browser that is not paired gets: a close with code
/// 4003 and nothing more.
const NOT_PAIRED: [u8; 4] = [0x88, 0x02, 0x0f, 0xa3];

/// A device that verifies its user.
const VERIFYING: Device = Device {
    verifies_user: true,
};

/// What the command says once the files are gone.
const REMOVED: &str = "Every paired browser is revoked. Every passkey and notification \
                       subscription is removed, and the notification key with them.\n";
/// What it says of a web monitor that confirmed, and when none runs.
const CONFIRMED: &str = "The web monitor closed every web view and ended any pairing code.\n";
const NONE_RUNS: &str = "No web monitor is running.\n";

/// What `c2 web pair` says when its pairing was cancelled.
const CANCELLED: &str = "climon2: error: the pairing was cancelled; no browser was paired";

/// The most connections that have not signed in (M30).
const MOST: usize = 64;

/// The `web` folder of the package's home.
fn web_folder(package: &Package) -> PathBuf {
    package.isolation.climon2_home().join("web")
}

/// Which of the files that pair a browser, keep a passkey or send a
/// notification the package's home holds.
fn kept(package: &Package) -> Vec<&'static str> {
    let all = [
        "browsers.json",
        "passkeys.json",
        "subscriptions.json",
        "notification.key",
    ];
    let folder = web_folder(package);
    let there = all.into_iter().filter(|file| folder.join(file).exists());
    there.collect()
}

/// A web view of `browser` that has read everything it is told first:
/// its `pairing` comes last.
fn opened(browser: &Browser) -> Socket {
    let mut view = browser.view();
    while next(&mut view)["type"] != "pairing" {}
    view
}

/// The `result` of `request`, which `view` sends: the next `result` it
/// is told.
fn answered(view: &mut Socket, request: &Value) -> Value {
    view.say(&request.to_string());
    loop {
        let message = next(view);
        if message["type"] == "result" {
            return message;
        }
    }
}

fn done(id: u64) -> Value {
    json!({ "type": "result", "id": id, "error": null })
}

/// Adds a passkey under `name` from `view`, a web view of `web`, with
/// the requests `id` and `id + 1`, and gives the credential IDs that
/// were kept before it.
fn add_passkey(view: &mut Socket, web: &WebMonitor, id: u64, name: &str) -> Vec<Value> {
    let begun = answered(view, &json!({ "type": "passkey_begin", "id": id }));
    let challenge = begun["challenge"].as_str().expect("a challenge");
    let challenge = URL_SAFE_NO_PAD.decode(challenge).expect("base64url");
    let here = format!("http://localhost:{}", web.port());
    let made = VERIFYING.create(&challenge, &here);
    assert_eq!(answered(view, &made.request(id + 1, name)), done(id + 1));
    begun["exclude"].as_array().expect("a list").clone()
}

/// Holds that the web monitor closed `view` with 4003, after whatever it
/// had still to tell it, and ended the connection once the close was
/// answered. On a release archive's clock a `ping` may come first, which
/// is answered.
fn assert_closed(view: &mut Socket, what: &str) {
    loop {
        let Heard::Frame(frame) = view.hear() else {
            panic!("{what}: the connection ended with no close");
        };
        if frame.text() == Some("{\"type\":\"ping\"}") {
            view.say(PONG_MESSAGE);
        }
        if frame.text().is_some() {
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

/// `c2 web revoke --all`, run as a script runs it.
fn revoke_all(package: &Package) -> Output {
    scripted(package, "c2", &["web", "revoke", "--all"])
}

/// Holds that `revoked` succeeded, and said that everything is removed
/// and then `then`, and nothing else.
fn assert_done(revoked: &Output, then: &str) {
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");
    let said = format!("{REMOVED}{then}");
    assert_eq!(String::from_utf8_lossy(&revoked.stdout), said);
    assert!(revoked.stderr.is_empty(), "{revoked:?}");
}

/// WREV-02 (P16, C5, C14, C31), evidence for THR-14: with two paired
/// browsers, a passkey, a pairing code out and three web views connected,
/// one of which had not said `hello`, `c2 web revoke --all` asks nothing
/// and returns once every web view is closed with 4003. The code is good
/// no more and its command says that the pairing was cancelled. No
/// pairing and no passkey is left, nothing either browser signs is
/// accepted again, and the web preferences file is as it was. The web
/// monitor runs on, knows no passkey, and pairs a browser anew. With the
/// web monitor stopped the command removes all the same, by its short form
/// too, and the browser is refused when the web monitor runs again. A release archive runs
/// all of it on the system's clock.
#[test]
fn wrev_02_revoke_all_closes_every_web_view_ends_the_code_and_removes_everything() {
    let package = Package::new();
    let mut web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let mut first = opened(&phone);
    let mut silent = phone.sign_in();
    let mut third = opened(&laptop);
    assert_eq!(
        add_passkey(&mut first, &web, 1, "Phone's key"),
        [] as [Value; 0]
    );
    let preferences = package
        .isolation
        .climon2_home()
        .join("web-preferences.toml");
    fs::write(&preferences, "# as it was\n").unwrap();
    let mut pairing = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut pairing);
    assert_eq!(kept(&package), ["browsers.json", "passkeys.json"]);

    assert_done(&revoke_all(&package), CONFIRMED);
    assert_closed(&mut first, "the phone's web view");
    assert_closed(&mut silent, "the one that had not said hello");
    assert_closed(&mut third, "the laptop's web view");
    pairing
        .wait_for_text(CANCELLED)
        .expect("the code's command");
    assert_eq!(pairing.wait_exit().expect("the command ends"), 125);
    let late = Browser::open(web.addresses()[0]);
    assert_eq!(late.enter(&code, "Late"), json!({ "result": "refused" }));
    assert_eq!(kept(&package), [] as [&str; 0]);
    assert_eq!(fs::read_to_string(&preferences).unwrap(), "# as it was\n");
    assert_signs_in_no_more(&phone, "after everything was revoked");
    assert_signs_in_no_more(&laptop, "after everything was revoked");

    // The same web monitor goes on: a browser is paired anew, and no
    // passkey is known to it.
    assert!(web.runs());
    let tablet = pair(&package, &web, "Tablet");
    let mut view = opened(&tablet);
    assert_eq!(
        add_passkey(&mut view, &web, 1, "Tablet's key"),
        [] as [Value; 0]
    );
    assert!(quiet(&mut view));
    assert_eq!(kept(&package), ["browsers.json", "passkeys.json"]);

    // With the web monitor stopped.
    web.stopped();
    assert_done(&revoke_all(&package), NONE_RUNS);
    assert_eq!(kept(&package), [] as [&str; 0]);
    assert_done(&scripted(&package, "c2", &["w", "r", "-a"]), NONE_RUNS);
    assert_eq!(fs::read_to_string(&preferences).unwrap(), "# as it was\n");
    let web = unhurried(&package, "");
    let again = tablet.carried_to_local(web.addresses()[0]);
    assert_signs_in_no_more(&again, "revoked while the web monitor was stopped");
    web.stopped();
    package.isolation.assert_clean();
}

/// Reads what `view` is told until the session that shows `title` has
/// the state `state`.
fn seen(view: &mut Socket, title: &str, state: &str) {
    loop {
        let message = next(view);
        let rows = message["rows"].as_array().into_iter().flatten();
        if rows
            .filter(|row| row["title"] == title)
            .any(|row| row["state"] == state)
        {
            return;
        }
    }
}

/// A web view of `browser` that said `hello`.
fn view_of(browser: &Browser) -> Socket {
    let mut view = browser.sign_in();
    view.say(HELLO);
    assert_eq!(next(&mut view)["type"], "setup");
    view
}

/// The key that sends notifications, as `view` is given it for the
/// request `id`.
fn notification_key(view: &mut Socket, id: u64) -> String {
    let key = answered(view, &json!({ "type": "notifications_key", "id": id }));
    key["key"].as_str().expect("the key").to_owned()
}

/// Connections to `browser`'s web monitor that hold every place of one
/// that has not signed in: they send nothing, and the last opened the
/// socket and does not sign in. All of them are accepted when this
/// returns: the last has its challenge, and the web monitor accepts
/// connections in their order.
fn visitors(browser: &Browser) -> (Vec<TcpStream>, Socket) {
    let silent = (1..MOST).map(|_| {
        let stream = TcpStream::connect(browser.address()).expect("connect");
        give_up::limit_tcp_reads(&stream);
        stream
    });
    let silent: Vec<TcpStream> = silent.collect();
    let mut last = browser.socket();
    last.challenge();
    (silent, last)
}

/// WREV-02, with notifications on and every visitor connection in use
/// (N29, C14, M30), evidence for THR-14: with all 64 places of
/// connections that have not signed in held by visitors that never
/// finish, `c2 web revoke --all` returns as it does without them, and
/// the web view is closed: visitors do not delay it. The subscription
/// and the key that sends notifications are gone from the home, and the
/// web monitor that runs holds them no more: the next event sends
/// nothing to the browser that had subscribed, and the next browser that
/// asks is given a new key. The push service stand-in and the clock that
/// keeps the visitors' time still are compiled into test builds alone,
/// so this does not run against a release archive.
#[test]
fn wrev_02_the_subscriptions_and_the_key_go_and_visitors_cannot_delay_it() {
    if archive() {
        return;
    }
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    watched(&package, "Build-quokka-57");
    let service = PushService::start();
    let clock = WebClock::stopped(package.isolation.home().join("web-clock"));
    let mut command = c2(&package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    for (variable, value) in service.variables() {
        command.env(variable, value);
    }
    // The stand-in's host is listed, as a push host that is not known is.
    let listed = "web.notifications.extra_push_hosts = [\"push.example.net\"]";
    let mut web =
        WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, listed))
            .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    let phone = pair(&package, &web, "Phone");
    let mut view = view_of(&phone);
    let key = notification_key(&mut view, 1);
    let at_phone = Subscription::new("phone");
    let turn_on = json!({
        "type": "notifications_on", "id": 2, "endpoint": at_phone.endpoint(),
        "key": at_phone.p256dh(), "secret": at_phone.auth(),
        "renewal": false,
    });
    assert_eq!(answered(&mut view, &turn_on), done(2));
    assert_eq!(service.awaited(1).len(), 1, "the test notification");
    assert_eq!(
        kept(&package),
        ["browsers.json", "subscriptions.json", "notification.key"]
    );

    let (silent, mut last) = visitors(&phone);
    assert_done(&revoke_all(&package), CONFIRMED);
    assert_closed(&mut view, "with every visitor connection in use");
    assert_eq!(kept(&package), [] as [&str; 0]);
    assert!(last.is_open_and_quiet(), "the visitors are still there");
    assert!(web.runs());
    drop((silent, last));

    // The web monitor that runs lets go of what it held: an event that
    // would have been sent is not, and the key is a new one.
    let tablet = pair(&package, &web, "Tablet");
    let mut view = view_of(&tablet);
    report_state(&package, "Build-quokka-57", "blocked");
    seen(&mut view, "Build-quokka-57", "needs_attention");
    let new = notification_key(&mut view, 1);
    assert_ne!(new, key, "the key that was deleted is used no more");
    assert_eq!(service.received().len(), 1, "nothing after the test");
    web.stopped();
    finish(&package);
    package.assert_clean();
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

/// Holds that the connection of `view` ends, with no close, once what the
/// web monitor had sent before it was kept from answering is read.
fn assert_ends(view: &mut Socket) {
    let last = std::iter::from_fn(|| match view.hear() {
        Heard::Frame(frame) => Some(frame),
        Heard::Ended => None,
    })
    .find(|frame| frame.text().is_none());
    assert_eq!(last, None, "no browser is left connected");
}

/// Holds that `c2 web revoke --all` removes the files of `package`'s home
/// first when `web` is kept from answering, does not stop it at 4,999 ms on
/// the command's clock, and at 5,000 ms kills its process, which it names.
fn killed_at_5_seconds(package: &Package, mut web: WebMonitor) {
    let clock = package.isolation.home().join("revoke-clock");
    move_to(&clock, 0);
    web.freeze();
    let revoked = thread::scope(|scope| {
        let command = scope.spawn(|| {
            let hook = [("CLIMON2_WEB_CLOCK", clock.as_path())];
            let args = ["web", "revoke", "--all"];
            scripted_with(package, "c2", &args, Stdio::piped(), &hook)
        });
        waits_at(&clock, 0);
        assert_eq!(kept(package), [] as [&str; 0], "the files go first");
        move_to(&clock, 4_999);
        waits_at(&clock, 4_999);
        assert!(web.runs(), "not before the 5 seconds are over");
        move_to(&clock, 5_000);
        command.join().expect("the command")
    });
    let killed = format!(
        "The web monitor did not confirm, so its process ({}) was killed. A session that it \
         controlled may have ended with it.\n",
        web.pid()
    );
    assert_done(&revoked, &killed);
    let ended = web.ended();
    assert!(was_killed(ended.status), "{ended:?}");
}

/// WCMD-05 (C14-15, P16), evidence for THR-14: a web monitor that is kept
/// from answering, without being ended, has its files removed first. It
/// is not stopped at 4,999 ms on the command's clock, which the test
/// moves, and is killed at 5,000 ms. The command names the process it
/// killed, says that a session it controlled may have ended with it, and
/// succeeds. No browser is left connected: the web view's connection
/// ends. The kept session runs on, and a terminal attaches to it. A new
/// web monitor then starts in the home, and refuses the browser. A
/// release archive has no clock to move, so this does not run against
/// one.
///
/// The web monitor controls no session yet, so the ordinary session that
/// the row names, which ends with a web monitor that controlled it, is
/// not here.
#[test]
fn wcmd_05_a_web_monitor_that_does_not_confirm_is_killed_at_5_seconds() {
    if archive() {
        return;
    }
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let id = watched(&package, "Alpha");
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let mut view = opened(&phone);
    killed_at_5_seconds(&package, web);
    assert_ends(&mut view);
    assert_eq!(paired(&package), Vec::<Value>::new());

    // The kept session runs on.
    assert_eq!(listed(&package), std::slice::from_ref(&id));
    let attach = c2(&package, &["attach", &id]);
    let mut session = Terminal::spawn(attach, 24, 80).unwrap();
    session.wait_for_text("SIZE 24 80").unwrap();
    report_state(&package, "Alpha", "idle");
    detach(&mut session, &id);

    // Run again, it finds nothing to do, and the home serves again.
    assert_done(&revoke_all(&package), NONE_RUNS);
    let web = unhurried(&package, "");
    let again = phone.carried_to_local(web.addresses()[0]);
    assert_signs_in_no_more(&again, "after the web monitor was killed");
    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// WCMD-05 (C14-15, P16) with WLIFE-03, evidence for THR-14: a web monitor
/// that restarted for an upgrade is known as any other is. One that answers
/// closes its web views and runs on. One that is kept
/// from answering is killed at 5,000 ms: the process that serves, which the
/// command names. On Windows every process that waited for it ends with it,
/// so nothing of the web monitor is left on any system. No browser is left
/// connected, and a new web monitor starts in the home and refuses the
/// browser. A release archive has no clock to move, so this does not run
/// against one.
#[test]
fn wcmd_05_a_web_monitor_that_restarted_is_killed_as_any_other() {
    if archive() {
        return;
    }
    // An installation of its own: no other test sees the new version.
    let package = Package::private();
    let (mut web, clock) = restart::started(&package);
    let phone = pair(&package, &web, "Phone");
    restart::upgraded(&package, &mut web, &clock, restart::LOOK, |_| {});
    // One that answers is asked, and not killed.
    let mut view = opened(&phone);
    assert_done(&revoke_all(&package), CONFIRMED);
    assert_closed(&mut view, "the phone's web view");
    assert!(web.runs());
    let phone = pair(&package, &web, "Phone");
    let mut view = opened(&phone);
    #[cfg(windows)]
    let chain = climon2_test_term::held::Observed::up_to(web.pid(), web.root());
    killed_at_5_seconds(&package, web);
    #[cfg(windows)]
    for one in &chain {
        assert_eq!(one.status(), 1, "{one:?}");
    }
    assert_ends(&mut view);
    assert_eq!(paired(&package), Vec::<Value>::new());

    assert_done(&revoke_all(&package), NONE_RUNS);
    let web = unhurried(&package, "");
    let again = phone.carried_to_local(web.addresses()[0]);
    assert_signs_in_no_more(&again, "after the web monitor was killed");
    web.stopped();
    package.isolation.assert_clean();
}

/// `c2 <args>` from a `c2` that states another build than the web
/// monitor's, as one of another version does.
fn other_version(package: &Package, args: &[&str]) -> Output {
    let hook = [("CLIMON2_WEB_COMMAND_BUILD", Path::new("fedcba9876543210"))];
    scripted_with(package, "c2", args, Stdio::piped(), &hook)
}

/// WCMD-06 (W12), evidence for THR-14: from a `c2` of another version
/// than the web monitor that runs, revoking one browser and revoking
/// everything both work: the web views close and the web monitor
/// confirms, so it is not killed. Its other commands that speak to the
/// web monitor are refused, naming the version that runs: `list`, which
/// asks who is connected, and `pair`. A command states another build
/// only in a test build, so this does not run against a release archive.
#[test]
fn wcmd_06_a_c2_of_another_version_revokes_and_stops_nothing() {
    if archive() {
        return;
    }
    let package = Package::new();
    let mut web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let mut phone_view = opened(&phone);
    let mut laptop_view = opened(&laptop);
    let version = env!("CARGO_PKG_VERSION");

    let revoked = other_version(&package, &["web", "revoke", "Phone"]);
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");
    let said = format!("Revoked \"Phone\" (browser ID {}).\n", phone.browser_id());
    assert_eq!(String::from_utf8_lossy(&revoked.stdout), said);
    assert_closed(&mut phone_view, "revoked by another version's command");
    // The web view that stays is told of it (WTOAST-03).
    let gone = format!(
        "Revoked \"Phone\" ({}) at {}, on this machine",
        phone.browser_id(),
        phone.origin()
    );
    announced(&mut laptop_view, &gone);
    assert!(quiet(&mut laptop_view));

    let listed = other_version(&package, &["web", "list"]);
    assert_eq!(listed.status.code(), Some(125), "{listed:?}");
    let refusal = String::from_utf8_lossy(&listed.stderr).into_owned();
    let names = format!("the web monitor that runs is version \"{version}\" of climon2");
    assert!(refusal.contains(&names), "{refusal}");
    let mut pairing = c2(&package, &["web", "pair"]);
    pairing.env("CLIMON2_WEB_COMMAND_BUILD", "fedcba9876543210");
    let mut pairing = Terminal::spawn(pairing, 30, 120).expect("a terminal");
    let names = format!("the web monitor that is running is climon2 \"{version}\"");
    pairing.wait_for_text(&names).expect("the refusal");
    assert_eq!(pairing.wait_exit().expect("the command ends"), 125);
    assert!(quiet(&mut laptop_view), "a refused command changes nothing");

    assert_done(
        &other_version(&package, &["web", "revoke", "--all"]),
        CONFIRMED,
    );
    assert_closed(&mut laptop_view, "everything revoked by another version");
    assert_eq!(kept(&package), [] as [&str; 0]);
    assert!(web.runs(), "it is not killed for being another version");
    assert_signs_in_no_more(&laptop, "after everything was revoked");
    let mut stream = TcpStream::connect(web.addresses()[0]).expect("it still listens");
    stream.write_all(b"\r\n").expect("send");
    assert_eq!(web.stopped().status.code(), Some(STOP.1));
    package.isolation.assert_clean();
}
