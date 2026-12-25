//! #1418, #1419 and #1424 (spec #1300): notifications at the Web layer: the
//! packaged web monitor with real session daemons and a relay, browser
//! stand-ins, and the push service stand-in, which receives what the web
//! monitor sends and opens it with its own code. The scenarios are
//! WPUSH-01, WPUSH-02, WPUSH-09 and WLOG-07 of the web monitor acceptance
//! documents (`docs/for-humans/behaviour/web-monitor/`), which are evidence
//! for THR-16, THR-17 and THR-18 of the threat model. Every expectation is written
//! here from those rows, resolutions #927, #1130 and #1132, the pages of
//! the web view protocol's messages, RFC 8030, RFC 8291 and RFC 8292.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    blanket,
    browser_pairing::Browser,
    browser_signin::{HELLO, Heard, Socket, VIOLATION},
    give_up,
    push_service::{ORIGIN, PushService, Received, Subscription},
    web::{WebClock, WebMonitor},
};
use climon2_transport_stand_in::{Headers, Transport};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write as _,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Stdio,
};
use support::{
    Package,
    library::archive,
    remote::{T0, linked},
    scripted,
    view::Page,
    web::{c2, config, listing, next, pair, pair_at, paired, stopped_clock},
};

/// The bytes of every notification's body.
const SIZE: usize = 2048;
/// The setting that lists the host of the stand-in's subscriptions, which
/// is no known push host: a name reserved for examples.
const LISTED: &str = "web.notifications.extra_push_hosts = [\"push.example.net\"]";
/// What RFC 8291 puts around the clear text of a body of one record: a
/// header of 86 bytes, the delimiter and a tag of 16.
const AROUND: usize = 86 + 1 + 16;

/// A kept session on `package`'s machine that shows `title` and does what
/// is written to `$HOME/<file>.do`: `succeed` and `fail` end it with that
/// outcome, and anything else is a state it reports. It has no time limit
/// of its own, and ends when `$HOME/finish` exists.
fn steered(package: &Package, file: &str, title: &str, options: &[&str]) {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; w=; \
         until [ -e \"$HOME/finish\" ]; do r=$(cat \"$HOME/{file}.do\" 2>/dev/null); \
         if [ \"$r\" != \"$w\" ]; then w=$r; case \"$r\" in succeed) exit 0;; fail) exit 3;; \
         *) printf '\\033]7501;state=%s\\033\\\\' \"$r\";; esac; fi; sleep 0.05; done"
    );
    // Its daemon reads a clock that nothing advances, as every kept
    // session of these suites does: only what it reports changes its status.
    let clock = package.isolation.home().join("clock");
    fs::write(&clock, T0.to_string()).unwrap();
    let command = ["--detached", "/bin/bash", "-c", &script];
    let args = [&["exec"], options, &command].concat();
    let hooks = [("CLIMON2_DAEMON_CLOCK", clock.as_path())];
    let output = support::scripted_with(package, "c2", &args, Stdio::piped(), &hooks);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Has the [`steered`] session `file` on `package`'s machine do `what`.
fn steer(package: &Package, file: &str, what: &str) {
    let home = package.isolation.home();
    let staged = home.join(format!("{file}.do.new"));
    fs::write(&staged, what).unwrap();
    fs::rename(staged, home.join(format!("{file}.do"))).unwrap();
}

/// The `web` folder of the package's home.
fn web_folder(package: &Package) -> PathBuf {
    package.isolation.climon2_home().join("web")
}

/// Writes the subscriptions of the package's home, owner-only, as a
/// browser that turns notifications on will have them written: each of
/// `subscribed` is a paired browser's record, its subscription and
/// whether it hides session names.
fn subscribe(package: &Package, subscribed: &[(&Value, &Subscription, bool)]) {
    let entries: Vec<Value> = subscribed
        .iter()
        .map(|(browser, subscription, hide_names)| {
            json!({
                "browser": browser["key"],
                "address": browser["address"],
                "endpoint": subscription.endpoint(),
                "key": subscription.p256dh(),
                "secret": subscription.auth(),
                "hide_names": hide_names,
            })
        })
        .collect();
    let file = json!({ "version": 1, "subscriptions": entries });
    let mut written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(web_folder(package).join("subscriptions.json"))
        .unwrap();
    written.write_all(file.to_string().as_bytes()).unwrap();
}

/// `c2 web` in the package's home again, at the port its `config.toml`
/// already names, on a clock that stands still, told where `service`
/// listens.
fn started_again(package: &Package, service: &PushService) -> WebMonitor {
    let clock = WebClock::stopped(package.isolation.home().join("web-clock-again"));
    let mut command = c2(package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    for (variable, value) in service.variables() {
        command.env(variable, value);
    }
    WebMonitor::start(&package.isolation, &command)
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"))
}

/// What `to` reads in `request`: the notification, after the checks that
/// hold for every request whatever it is about.
fn read(request: &Received, to: &Subscription) -> Value {
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, to.path());
    // N31, C20: one hour, high urgency, no `Topic`, and no header that
    // this list does not have.
    assert_eq!(
        request.header_names(),
        [
            "authorization",
            "connection",
            "content-encoding",
            "content-length",
            "content-type",
            "host",
            "ttl",
            "urgency"
        ]
    );
    assert_eq!(request.header("ttl"), Some("3600"));
    assert_eq!(request.header("urgency"), Some("high"));
    assert_eq!(request.header("content-encoding"), Some("aes128gcm"));
    assert_eq!(
        request.header("content-type"),
        Some("application/octet-stream")
    );
    assert_eq!(request.header("host"), Some("push.example.net"));
    assert_eq!(request.header("content-length"), Some("2048"));
    // N9: one size.
    assert_eq!(request.body.len(), SIZE);
    let opened = to.open(&request.body).expect("its browser opens it");
    assert_eq!(opened.clear.len() + opened.padding, SIZE - AROUND);
    serde_json::from_slice(&opened.clear).expect("JSON")
}

/// The claims of `request`'s token and the key it names, once its
/// signature is found to be that key's.
fn token(request: &Received) -> (Value, String) {
    let (claims, key) = request.vapid().expect("a token its own key signed");
    (serde_json::from_str(&claims).expect("JSON"), key)
}

/// The mode of the file at `path`.
fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// WPUSH-02 (N3, N8-11, N31, K2, C20; THR-17): a named, an unnamed and a
/// remote session need attention and end, one in success and two in
/// failure or success, with a long title and a character that changes
/// the direction of text among them, for one browser that shows names
/// and one that hides them. The stand-in opens each notification with
/// its subscription's keys and no other's. All are the same size. The
/// text is the label and the status, cleaned and cut, or the fixed words.
/// Nothing outside the sealed part tells sessions apart, and the push
/// service is asked to hold each for an hour. The home's key is made by
/// the first notification, owner-only.
///
/// A release archive sends to real push services alone and has no way
/// to be told of the stand-in, which only a test build is
/// (`CLIMON2_WEB_PUSH_STAND_IN`), and no test contacts a real push
/// service: the scenario does not run against one.
#[test]
fn wpush_02_each_notification_is_sealed_for_its_browser_and_all_are_one_size() {
    if archive() {
        return;
    }
    let (hub, relay) = linked(&["laptop"]);
    let long = format!("Zebra-crossing-71-{}", "z".repeat(120));
    for text in [
        "Build-quokka-41",
        "Deploy-walrus-33",
        "Zebra-crossing-71",
        "api-server-52",
    ] {
        blanket::web::session_text(text);
    }
    steered(
        &hub,
        "named",
        "Build-quokka-41",
        &["--name", "api-server-52"],
    );
    // U+202E, which turns the direction of text, after the first word.
    let turned = long.replacen("Zebra-", "Zebra-\\342\\200\\256", 1);
    steered(&hub, "unnamed", &turned, &[]);
    steered(&relay.package, "remote", "Deploy-walrus-33", &[]);

    // Two browsers are paired, and then subscribe: one shows names and
    // one hides them.
    let (web, _clock) = stopped_clock(&hub, LISTED);
    pair(&hub, &web, "phone");
    pair(&hub, &web, "tablet");
    let address = format!("http://localhost:{}", web.port());
    web.stop(Signal::SIGTERM);
    let browsers = paired(&hub);
    assert_eq!(browsers.len(), 2);
    assert!(!web_folder(&hub).join("notification.key").exists());
    let (phone, tablet) = (Subscription::new("phone"), Subscription::new("tablet"));
    subscribe(
        &hub,
        &[(&browsers[0], &phone, false), (&browsers[1], &tablet, true)],
    );
    let service = PushService::start();
    let web = started_again(&hub, &service);
    assert!(service.received().is_empty());
    assert!(!web_folder(&hub).join("notification.key").exists());

    // Each event is awaited before the next, so their order is known.
    let events = [
        (&hub, "named", "blocked"),
        (&hub, "named", "succeed"),
        (&hub, "unnamed", "blocked"),
        (&hub, "unnamed", "fail"),
        (&relay.package, "remote", "blocked"),
        (&relay.package, "remote", "succeed"),
    ];
    for (count, (package, file, what)) in events.into_iter().enumerate() {
        steer(package, file, what);
        let _ = service.awaited(2 * (count + 1));
    }
    let received = service.received();
    assert_eq!(received.len(), 12, "two browsers are told of six events");
    web.check_contacts();
    assert_eq!(mode(&web_folder(&hub).join("notification.key")), 0o600);

    // N8, N9: the label and the status, cleaned and cut.
    let cut: String = long.chars().take(99).collect();
    let expected = [
        (
            "api-server-52 \u{2022} Build-quokka-41",
            "Needs attention",
            "A session needs attention",
        ),
        (
            "api-server-52 \u{2022} Build-quokka-41",
            "Succeeded",
            "A session succeeded",
        ),
        (
            &format!("{cut}…"),
            "Needs attention",
            "A session needs attention",
        ),
        (&format!("{cut}…"), "Failed", "A session failed"),
        (
            "laptop: Deploy-walrus-33",
            "Needs attention",
            "A session needs attention",
        ),
        (
            "laptop: Deploy-walrus-33",
            "Succeeded",
            "A session succeeded",
        ),
    ];
    let mut tags = Vec::new();
    for (pair, (title, status, fixed)) in received.chunks(2).zip(expected) {
        // The two browsers are told in the order they subscribed.
        let (named, hidden) = (read(&pair[0], &phone), read(&pair[1], &tablet));
        let members = |payload: &Value| {
            let notification = payload["notification"].as_object().unwrap();
            assert_eq!(payload.as_object().unwrap().len(), 2);
            assert_eq!(payload["web_push"], 8030);
            assert_eq!(notification.len(), 4, "title, body, navigate and tag alone");
            notification.clone()
        };
        let (named, hidden) = (members(&named), members(&hidden));
        assert_eq!(
            (named["title"].as_str(), named["body"].as_str()),
            (Some(title), Some(status))
        );
        // N10: fixed words, and nothing of the session.
        assert_eq!(
            (hidden["title"].as_str(), hidden["body"].as_str()),
            (Some("climon2"), Some(fixed))
        );
        let shown = named["title"].as_str().unwrap();
        assert!(shown.chars().count() <= 100);
        assert!(
            !shown
                .chars()
                .any(|character| character.is_control() || character == '\u{202e}')
        );
        // K2: one key for the session, the same for both browsers, which
        // is also where a tap goes at the address the browser was paired at.
        let tag = named["tag"].as_str().unwrap().to_owned();
        assert_eq!(hidden["tag"], named["tag"]);
        assert_eq!(named["navigate"], format!("{address}/#notification={tag}"));
        assert_eq!(hidden["navigate"], named["navigate"]);
        assert!(
            tag.parse::<u64>().is_ok(),
            "a number that means nothing: {tag}"
        );
        tags.push(tag);
        // A notification opens with its own subscription's keys alone.
        assert!(tablet.open(&pair[0].body).is_err());
        assert!(phone.open(&pair[1].body).is_err());
    }
    assert_eq!(
        (&tags[0], &tags[2], &tags[4]),
        (&tags[1], &tags[3], &tags[5])
    );
    assert!(tags[0] != tags[2] && tags[2] != tags[4] && tags[0] != tags[4]);

    // THR-17: outside the sealed part, what one browser's push service
    // receives is the same for every session and every event, but for
    // the moment the token ends at.
    let (first_claims, key) = token(&received[0]);
    for request in &received {
        let (claims, named) = token(request);
        assert_eq!(named, key, "one key for the home");
        assert_eq!(claims["aud"], ORIGIN);
        assert_eq!(claims["sub"], first_claims["sub"]);
        assert_eq!(claims.as_object().unwrap().len(), 3);
        assert!(claims["exp"].is_u64());
    }
    for of_one_browser in [0, 1] {
        let outside = |request: &Received| {
            let mut headers = request.headers.clone();
            headers.retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
            (request.method.clone(), request.path.clone(), headers)
        };
        let theirs: Vec<_> = received.iter().skip(of_one_browser).step_by(2).collect();
        assert!(
            theirs
                .iter()
                .all(|request| outside(request) == outside(theirs[0]))
        );
    }
    // No two bodies share their random bytes.
    let mut drawn: Vec<&[u8]> = received.iter().map(|request| &request.body[..86]).collect();
    drawn.sort_unstable();
    drawn.dedup();
    assert_eq!(drawn.len(), 12);

    let log = fs::read_to_string(web.log_file()).unwrap();
    assert!(log.contains("notifications offered"), "{log}");
    assert!(!log.contains("notification not sent"), "{log}");
    web.stop(Signal::SIGTERM);
    drop(relay);
}

/// `c2 web` in the package's home on a free port, on a clock that stands
/// still, told of the push service stand-in by `variables`, with `rest`
/// as the rest of its `config.toml`.
fn told(package: &Package, variables: [(&str, OsString); 2], rest: &str) -> WebMonitor {
    let clock = WebClock::stopped(package.isolation.home().join("web-clock-told"));
    let mut command = c2(package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    for (variable, value) in variables {
        command.env(variable, value);
    }
    WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, rest))
        .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"))
}

/// As [`told`], of the stand-in `service`.
fn told_of(package: &Package, service: &PushService, rest: &str) -> WebMonitor {
    told(package, service.variables(), rest)
}

/// A web view of `browser` that said `hello`, and its `setup`.
fn view_of(browser: &Browser) -> (Socket, Value) {
    let mut view = browser.sign_in();
    view.say(HELLO);
    let setup = next(&mut view);
    assert_eq!(setup["type"], "setup");
    (view, setup)
}

/// The session reference of the session that shows `title`, once `view`
/// is told that its state is `state`, or of any state when `state` is
/// empty.
fn seen(view: &mut Socket, title: &str, state: &str) -> String {
    seen_all(view, &[(title, state)]).remove(0)
}

/// As [`seen`], for several sessions that one message may list: their
/// references, in the order of `wanted`.
fn seen_all(view: &mut Socket, wanted: &[(&str, &str)]) -> Vec<String> {
    let mut found = vec![None; wanted.len()];
    loop {
        let message = next(view);
        for row in message["rows"].as_array().into_iter().flatten() {
            for (at, (title, state)) in wanted.iter().enumerate() {
                if row["title"] == *title && (state.is_empty() || row["state"] == *state) {
                    found[at] = row["session"].as_str().map(str::to_owned);
                }
            }
        }
        if let Some(all) = found.iter().cloned().collect::<Option<Vec<String>>>() {
            return all;
        }
    }
}

/// The code `view`'s socket is closed with, after whatever it was told
/// before.
fn closed_with(view: &mut Socket) -> Option<u16> {
    loop {
        match view.hear() {
            Heard::Frame(frame) if frame.close_code().is_some() => return frame.close_code(),
            Heard::Frame(_) => {}
            other => panic!("no close came: {other:?}"),
        }
    }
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

/// The request `id` that turns notifications on with `subscription`.
fn turn_on(id: u64, subscription: &Subscription) -> Value {
    json!({
        "type": "notifications_on", "id": id, "endpoint": subscription.endpoint(),
        "key": subscription.p256dh(), "secret": subscription.auth(),
    })
}

/// The subscriptions the home's file holds. None while there is no file.
fn subscriptions(package: &Package) -> Option<Value> {
    let text = fs::read(web_folder(package).join("subscriptions.json")).ok()?;
    let file: Value = serde_json::from_slice(&text).expect("JSON");
    assert_eq!(file["version"], 1);
    Some(file["subscriptions"].clone())
}

/// What `browser` has in the file of subscriptions when it subscribed
/// with `subscription`.
fn entry(web: &WebMonitor, browser: &Browser, subscription: &Subscription, hide: bool) -> Value {
    json!({
        "browser": browser.key_text(),
        "address": format!("http://localhost:{}", web.port()),
        "endpoint": subscription.endpoint(),
        "key": subscription.p256dh(),
        "secret": subscription.auth(),
        "hide_names": hide,
    })
}

/// What `to` reads in `request`: the title and the body.
fn said(request: &Received, to: &Subscription) -> (String, String) {
    let payload = read(request, to);
    let text = |member: &str| payload["notification"][member].as_str().unwrap().to_owned();
    (text("title"), text("body"))
}

/// WPUSH-01 (N4, N14, N21, N29, N33, C19; THR-18): two browsers are
/// paired and signed in, and a session needs attention, with
/// notifications never turned on: the stand-in receives nothing and the
/// home has no notification key and no subscription. The first browser
/// asks for the key, which makes it, owner-only, and turns notifications
/// on: one test notification goes out, to that browser, and events
/// follow to it alone. Nothing a connection sends before it signed in,
/// and nothing another browser's web view sends, turns a browser's
/// notifications on. With the serving machine's setting off, `setup`
/// offers nothing, every request is refused, and an event sends nothing,
/// though the subscription is still in its file.
///
/// A release archive sends to real push services alone and has no way
/// to be told of the stand-in, which only a test build is
/// (`CLIMON2_WEB_PUSH_STAND_IN`), and no test contacts a real push
/// service: the scenario does not run against one.
#[test]
fn wpush_01_nothing_leaves_the_machine_until_a_browser_turns_notifications_on_itself() {
    if archive() {
        return;
    }
    let hub = Package::new();
    for text in ["Build-quokka-41", "Deploy-walrus-33"] {
        blanket::web::session_text(text);
    }
    steered(&hub, "one", "Build-quokka-41", &[]);
    steered(&hub, "two", "Deploy-walrus-33", &[]);
    let service = PushService::start();
    let web = told_of(&hub, &service, LISTED);
    let phone = pair(&hub, &web, "phone");
    let tablet = pair(&hub, &web, "tablet");
    let (mut phone_view, setup) = view_of(&phone);
    assert_eq!(setup["notifications"], true, "offered, and no key in it");
    let (mut tablet_view, setup) = view_of(&tablet);
    assert_eq!(setup["notifications"], true);

    // An event with notifications never turned on.
    steer(&hub, "one", "blocked");
    seen(&mut phone_view, "Build-quokka-41", "needs_attention");
    let key_file = web_folder(&hub).join("notification.key");
    assert!(!key_file.exists(), "no key for sending");
    assert_eq!(subscriptions(&hub), None);
    assert!(service.received().is_empty());
    web.check_contacts();

    // Nothing that has not signed in turns them on.
    let (at_phone, at_tablet) = (Subscription::new("phone"), Subscription::new("tablet"));
    let mut unsigned = phone.socket();
    let _ = unsigned.challenge();
    unsigned.say(&turn_on(1, &at_phone).to_string());
    assert!(unsigned.closed().close_code().is_some());
    // No message names a browser, so none acts for another: one that
    // tries is a protocol violation.
    let mut naming = turn_on(1, &at_phone);
    naming["browser"] = json!(phone.browser_id());
    tablet_view.say(&naming.to_string());
    assert_eq!(closed_with(&mut tablet_view), Some(VIOLATION));
    assert!(!key_file.exists());
    assert_eq!(subscriptions(&hub), None);

    // The phone asks for the key, and turns its notifications on.
    let key = answered(
        &mut phone_view,
        &json!({ "type": "notifications_key", "id": 1 }),
    );
    let given = key["key"].as_str().expect("the key").to_owned();
    assert_eq!(
        key,
        json!({ "type": "result", "id": 1, "error": null, "key": given })
    );
    assert_eq!(mode(&key_file), 0o600);
    assert!(service.received().is_empty(), "a key is no notification");
    assert_eq!(answered(&mut phone_view, &turn_on(2, &at_phone)), done(2));
    assert_eq!(mode(&web_folder(&hub).join("subscriptions.json")), 0o600);
    let kept = json!([entry(&web, &phone, &at_phone, false)]);
    assert_eq!(subscriptions(&hub), Some(kept.clone()));
    let received = service.awaited(1);
    assert_eq!(
        received.len(),
        1,
        "one test, and nothing of the earlier event"
    );
    let test = ("climon2".to_owned(), "Notifications are on".to_owned());
    assert_eq!(said(&received[0], &at_phone), test);
    assert_eq!(
        token(&received[0]).1,
        given,
        "signed with the key it was given"
    );

    // From now on the phone is told of events, and the tablet of none.
    steer(&hub, "one", "succeed");
    let received = service.awaited(2);
    assert_eq!(received.len(), 2);
    let outcome = ("Build-quokka-41".to_owned(), "Succeeded".to_owned());
    assert_eq!(said(&received[1], &at_phone), outcome);
    assert!(at_tablet.open(&received[1].body).is_err());
    web.check_contacts();
    web.stop(Signal::SIGTERM);

    // The serving machine's setting is off.
    let web = told_of(&hub, &service, "web.notifications.enabled = false");
    let phone = pair(&hub, &web, "phone");
    let (mut view, setup) = view_of(&phone);
    assert_eq!(setup["notifications"], false, "not offered");
    let off = "Notifications are turned off on the serving machine.";
    let requests = [
        json!({ "type": "notifications_key", "id": 1 }),
        turn_on(2, &at_phone),
        json!({ "type": "notifications_off", "id": 3 }),
        json!({ "type": "notifications_hide_names", "id": 4, "hide": true }),
    ];
    for (id, request) in (1..).zip(requests) {
        let error = json!({ "code": "unavailable", "text": off });
        let refused = json!({ "type": "result", "id": id, "error": error });
        assert_eq!(answered(&mut view, &request), refused);
    }
    steer(&hub, "two", "blocked");
    seen(&mut view, "Deploy-walrus-33", "needs_attention");
    assert_eq!(subscriptions(&hub), Some(kept), "kept, and not used");
    assert_eq!(service.received().len(), 2, "nothing is sent");
    web.check_contacts();
    web.stop(Signal::SIGTERM);
    fs::write(hub.isolation.home().join("finish"), "").unwrap();
}

/// The records of sends in `web`'s log, once there are `count`: each a
/// record that says `notification sent` or `notification not sent`.
fn sends(web: &WebMonitor, count: usize) -> Vec<String> {
    give_up::wait_for("the records of the sends", || {
        let log = web.log();
        let sends: Vec<String> = log
            .lines()
            .filter(|line| {
                line.contains("notification sent") || line.contains("notification not sent")
            })
            .map(str::to_owned)
            .collect();
        Some(sends).filter(|sends| sends.len() >= count)
    })
}

/// WLOG-07 (D11): two browsers turn notifications on, a session needs
/// attention and ends, the push service refuses a notification, and then
/// cannot be reached. Each send is one record with the browser's ID, the
/// push host, the kind, the session reference and the result, and holds
/// nothing else of the subscription or the session. A notification that
/// is withheld, because its browser is no longer in the file of paired
/// browsers, is recorded at the most detailed level alone.
///
/// A release archive sends to real push services alone and has no way
/// to be told of the stand-in, which only a test build is
/// (`CLIMON2_WEB_PUSH_STAND_IN`), and no test contacts a real push
/// service: the scenario does not run against one.
#[test]
fn wlog_07_each_send_is_one_record_and_a_withheld_one_only_at_the_most_detailed_level() {
    if archive() {
        return;
    }
    let hub = Package::new();
    blanket::web::session_text("Build-quokka-41");
    blanket::web::session_text("Deploy-walrus-33");
    steered(&hub, "one", "Build-quokka-41", &[]);
    steered(&hub, "two", "Deploy-walrus-33", &[]);
    let service = PushService::start();
    let web = told_of(&hub, &service, LISTED);
    let phone = pair(&hub, &web, "phone");
    let tablet = pair(&hub, &web, "tablet");
    let (at_phone, at_tablet) = (Subscription::new("phone"), Subscription::new("tablet"));
    let (mut phone_view, _) = view_of(&phone);
    let (mut tablet_view, _) = view_of(&tablet);
    let wanted = [("Build-quokka-41", ""), ("Deploy-walrus-33", "")];
    let [one, two]: [String; 2] = seen_all(&mut phone_view, &wanted).try_into().unwrap();
    assert_eq!(answered(&mut phone_view, &turn_on(1, &at_phone)), done(1));
    let _ = service.awaited(1);
    assert_eq!(answered(&mut tablet_view, &turn_on(1, &at_tablet)), done(1));
    let _ = service.awaited(2);

    // Each event is awaited before the next, so the order is known: the
    // two tests, attention to both, then an outcome that is refused.
    steer(&hub, "one", "blocked");
    let _ = service.awaited(4);
    service.answer_with(410);
    steer(&hub, "one", "fail");
    let _ = service.awaited(6);
    let records = sends(&web, 6);
    assert_eq!(records.len(), 6, "one record a send: {records:?}");
    let record = |level: &str, message: &str, browser: &Browser, rest: &str| {
        let id = browser.browser_id();
        (
            format!(" {level} "),
            format!("{message} browser=\"{id}\" host=\"push.example.net\" {rest}"),
        )
    };
    let attention = format!("kind=\"attention\" session=\"{one}\" result=\"accepted\"");
    let refused = format!("kind=\"outcome\" session=\"{one}\" result=\"refused\"");
    let tested = "kind=\"test\" result=\"accepted\"";
    let expected = [
        record("INFO", "notification sent", &phone, tested),
        record("INFO", "notification sent", &tablet, tested),
        record("INFO", "notification sent", &phone, &attention),
        record("INFO", "notification sent", &tablet, &attention),
        record("WARN", "notification not sent", &phone, &refused),
        record("WARN", "notification not sent", &tablet, &refused),
    ];
    for (record, (level, text)) in records.iter().zip(&expected) {
        assert!(
            record.contains(level) && record.ends_with(text),
            "{text}\n{record}"
        );
    }

    // The tablet is no longer among the paired browsers: it is sent
    // nothing, which only the most detailed level records.
    service.answer_with(201);
    let listed = paired(&hub);
    let kept: Vec<&Value> = listed
        .iter()
        .filter(|browser| browser["key"] == phone.key_text())
        .collect();
    assert_eq!(kept.len(), 1);
    let file = web_folder(&hub).join("browsers.json");
    let staged = web_folder(&hub).join("browsers.json.staged");
    let mut written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staged)
        .unwrap();
    let only = json!({ "version": 1, "browsers": kept });
    written.write_all(only.to_string().as_bytes()).unwrap();
    drop(written);
    fs::rename(&staged, &file).unwrap();
    steer(&hub, "two", "blocked");
    let received = service.awaited(7);
    assert_eq!(received.len(), 7, "the phone alone");
    assert!(at_phone.open(&received[6].body).is_ok());
    let withheld = give_up::wait_for("the record of the withheld one", || {
        let log = web.log();
        let found = log
            .lines()
            .find(|line| line.contains("notification withheld"));
        found.map(str::to_owned)
    });
    let id = tablet.browser_id();
    let text = format!(
        "notification withheld browser=\"{id}\" host=\"push.example.net\" kind=\"attention\" \
         session=\"{two}\" reason=\"not paired\""
    );
    assert!(
        withheld.contains(" TRACE ") && withheld.ends_with(&text),
        "{withheld}"
    );
    assert_eq!(sends(&web, 7).len(), 7, "it is no send");
    web.check_contacts();
    let log = web.log();
    web.stop(Signal::SIGTERM);

    // Nothing answers at the stand-in's address any more.
    let variables = service.variables();
    let certificate = fs::read(service.certificate_file()).unwrap();
    let kept = hub.isolation.home().join("stand-in-certificate.der");
    fs::write(&kept, certificate).unwrap();
    drop(service);
    let variables = [variables[0].clone(), (variables[1].0, kept.into())];
    let web = told(&hub, variables, LISTED);
    // The session still needs attention, which this web monitor tells
    // of when it first sees it.
    let records = sends(&web, 1);
    let unreachable = format!("kind=\"attention\" session=\"{two}\" result=\"unreachable\"");
    let (level, text) = record("WARN", "notification not sent", &phone, &unreachable);
    assert!(
        records[0].contains(&level) && records[0].ends_with(&text),
        "{records:?}"
    );
    let log = format!("{log}{}", web.log());
    web.stop(Signal::SIGTERM);

    // No record holds the rest of a subscription's address, its keys or
    // the home's key.
    for subscription in [&at_phone, &at_tablet] {
        for secret in [
            subscription.path().to_owned(),
            subscription.p256dh(),
            subscription.auth(),
        ] {
            assert!(!log.contains(&secret), "{secret}");
        }
    }
    fs::write(hub.isolation.home().join("finish"), "").unwrap();
}

/// WPUSH-02 (K2) with WSIGN-12 (P12), at a public address: a tap on a
/// notification goes to the address its browser was paired at. One key
/// that is paired at a public address and at `localhost` is two paired
/// browsers, and each one's notification opens its own address: the
/// public address as `web.addresses` lists it, over HTTPS, for the one
/// that was paired there.
///
/// A release archive sends to real push services alone and has no way
/// to be told of the stand-in, which only a test build is
/// (`CLIMON2_WEB_PUSH_STAND_IN`), and no test contacts a real push
/// service: the scenario does not run against one.
#[test]
fn a_notification_opens_the_address_its_browser_was_paired_at() {
    if archive() {
        return;
    }
    let package = Package::new();
    blanket::web::session_text("Build-quokka-41");
    steered(&package, "job", "Build-quokka-41", &[]);
    let transport = Transport::open("web.climon2.example", Headers::UNCHANGED);
    let public = transport.address();
    let listed = listing(std::slice::from_ref(&public));
    let (web, _clock) = stopped_clock(&package, &format!("{listed}\n{LISTED}"));
    transport.forward_to(web.addresses()[0]);
    let there = Browser::open_public(transport.door(), &transport.host());
    pair_at(&package, &there, "phone", &public);
    let here = there.carried_to_local(web.addresses()[0]);
    let local = here.origin();
    pair_at(&package, &here, "phone at localhost", &local);
    web.stop(Signal::SIGTERM);
    let browsers = paired(&package);
    assert_eq!(browsers.len(), 2);
    assert_eq!(browsers[0]["key"], browsers[1]["key"]);
    let addresses = [&browsers[0]["address"], &browsers[1]["address"]];
    assert_eq!(addresses, [&json!(public), &json!(local)]);

    let (public_one, local_one) = (Subscription::new("public"), Subscription::new("local"));
    subscribe(
        &package,
        &[
            (&browsers[0], &public_one, false),
            (&browsers[1], &local_one, false),
        ],
    );
    let service = PushService::start();
    let web = started_again(&package, &service);
    steer(&package, "job", "blocked");
    let received = service.awaited(2);
    assert_eq!(received.len(), 2);
    let navigate = |request: &Received, to: &Subscription| {
        let notification = read(request, to)["notification"].clone();
        let tag = notification["tag"].as_str().expect("a tag").to_owned();
        let navigate = notification["navigate"].as_str().expect("an address");
        (navigate.to_owned(), tag)
    };
    let (to_public, tag) = navigate(&received[0], &public_one);
    assert_eq!(to_public, format!("{public}/#notification={tag}"));
    let (to_local, tag) = navigate(&received[1], &local_one);
    assert_eq!(to_local, format!("{local}/#notification={tag}"));
    web.stop(Signal::SIGTERM);
}

/// The request `id` that turns notifications on at `endpoint`, with the
/// keys of `subscription`.
fn turn_on_at(id: u64, endpoint: &str, subscription: &Subscription) -> Value {
    json!({
        "type": "notifications_on", "id": id, "endpoint": endpoint,
        "key": subscription.p256dh(), "secret": subscription.auth(),
    })
}

/// The lines `web` printed until it was stopped, without their dates.
fn printed(web: WebMonitor) -> Vec<String> {
    let output = web.stop(Signal::SIGTERM);
    climon2_test_term::web::lines(&output.stdout)
}

/// What the terminal says of a push host that is not known, when `name`,
/// the browser `id`, tried to turn notifications on at it.
fn not_known(name: &str, id: &str, host: &str) -> String {
    format!(
        "c2 web: notifications not turned on in \"{name}\" ({id}): the push host {host} is not \
         known. To allow it, add it to web.notifications.extra_push_hosts and start c2 web again."
    )
}

/// What `c2 web status` says of notifications: the lines of its text
/// from `notifications:` to the counts, and the member of its JSON. Both
/// forms exit with 0.
fn standing(package: &Package) -> (String, Value) {
    let said = |args: &[&str]| {
        let output = support::scripted(package, "c2", args);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        String::from_utf8(output.stdout).expect("UTF-8")
    };
    let text = said(&["web", "status"]);
    let from = text
        .find("notifications: ")
        .expect("the line of notifications");
    let to = text.rfind('\n').and_then(|end| text[..end].rfind('\n'));
    let lines = text[from..=to.expect("the line of the counts")].to_owned();
    let json: Value = serde_json::from_str(&said(&["web", "status", "-j"])).expect("JSON");
    (lines, json["notifications"].clone())
}

/// What `c2 web status` says under its line of notifications of how a
/// push host is allowed.
const ALLOWING: &str = "  To allow a push host, add it to web.notifications.extra_push_hosts and start c2 web again.\n";

/// WPUSH-03 at Web, and WCMD-02 for the refused host (N30; K7, K10-16;
/// C12, C17; THR-18): a paired browser gives subscriptions at a name that
/// only resembles a known push host, at a host over plain HTTP, at a
/// loopback and a private address, at a known and a listed host with a
/// port, a dot after the name or a capital in it, and at a host nobody
/// listed: each is refused with nothing stored or sent, the web view
/// learns only that it did not work, and the serving machine's terminal
/// and `c2 web status` name the host and the setting that would allow
/// it. At each known push host and at a host the setting lists, the
/// subscription is taken and its test notification is sent. An answer
/// that redirects is not followed. With the listed host removed from the
/// setting later, its subscription is kept, marked `not working` and
/// sent nothing. With the host listed again it is sent to as before.
///
/// A release archive sends to real push services alone and has no way
/// to be told of the stand-in, which only a test build is
/// (`CLIMON2_WEB_PUSH_STAND_IN`), and no test contacts a real push
/// service: the scenario does not run against one.
#[test]
fn wpush_03_only_a_known_or_listed_push_host_is_ever_sent_to() {
    if archive() {
        return;
    }
    let hub = Package::new();
    blanket::web::session_text("Build-quokka-41");
    steered(&hub, "one", "Build-quokka-41", &[]);
    let service = PushService::start();
    let both =
        "web.notifications.extra_push_hosts = [\"push.example.net\", \"listed.example.org\"]";
    let web = told_of(&hub, &service, both);
    let port = web.port();
    let phone = pair(&hub, &web, "phone");
    let (mut view, setup) = view_of(&phone);
    assert_eq!(setup["notifications"], true);
    let at = Subscription::new("phone");
    let path = at.path().to_owned();

    // Each of these is refused, and the web view is told no reason.
    let refused = [
        ("https://webpush.apple.com", Some("webpush.apple.com")),
        ("https://push.apple.com", Some("push.apple.com")),
        ("https://www.googleapis.com", Some("www.googleapis.com")),
        (
            "https://fcm.googleapis.com.example.org",
            Some("fcm.googleapis.com.example.org"),
        ),
        ("https://unlisted.example.org", Some("unlisted.example.org")),
        ("https://localhost", Some("localhost")),
        ("https://127.0.0.1", None),
        ("https://192.168.1.5", None),
        ("https://192.168.1.5:8443", None),
        ("http://web.push.apple.com", None),
        ("http://listed.example.org", None),
        ("https://[::1]", None),
        ("https://fcm.googleapis.com:8443", None),
        ("https://listed.example.org:443", None),
        ("https://web.push.apple.com.", None),
        ("https://listed.example.org.", None),
        ("https://Web.push.apple.com", None),
        ("https://LISTED.example.org", None),
    ];
    let mut id = 0;
    for (origin, _) in refused {
        id += 1;
        let result = answered(&mut view, &turn_on_at(id, &format!("{origin}{path}"), &at));
        let error = json!({ "code": "push_host", "text": null });
        let expected = json!({ "type": "result", "id": id, "error": error });
        assert_eq!(result, expected, "{origin}");
    }
    assert_eq!(subscriptions(&hub), None, "nothing is stored");
    assert!(!web_folder(&hub).join("notification.key").exists());
    assert!(service.received().is_empty(), "nothing is sent");
    web.check_contacts();

    // `c2 web status` names each refused host that the setting would
    // allow, with the browser and the setting, and nothing else of an
    // address.
    let browser = phone.browser_id();
    let hosts: Vec<&str> = refused.iter().filter_map(|(_, host)| *host).collect();
    assert_eq!(hosts.len(), 6);
    let named: String = hosts
        .iter()
        .map(|host| {
            format!("  browser {browser}: not turned on, its push host {host} is not known\n")
        })
        .collect();
    let refused_hosts: Vec<Value> = hosts
        .iter()
        .map(|host| json!({ "browser": browser, "host": host }))
        .collect();
    let stands = |on: u64, not_working: Value| {
        json!({
            "offered": true, "why": null, "on": on, "not_working": not_working,
            "refused": refused_hosts, "setting": "web.notifications.extra_push_hosts",
        })
    };
    let (text, member) = standing(&hub);
    assert_eq!(
        text,
        format!("notifications: on in 0 browsers\n{named}{ALLOWING}")
    );
    assert_eq!(member, stands(0, json!([])));
    assert!(!text.contains(&path) && !member.to_string().contains(&path));

    // Each known push host, and each listed one, is taken.
    let taken = [
        "web.push.apple.com",
        "fcm.googleapis.com",
        "jmt17.google.com",
        "wns2-by3p.notify.windows.com",
        "updates.push.services.mozilla.com",
        "push.example.net",
        "listed.example.org",
    ];
    for (sent, host) in (1..).zip(taken) {
        id += 1;
        let endpoint = at.endpoint_at(host);
        assert_eq!(
            answered(&mut view, &turn_on_at(id, &endpoint, &at)),
            done(id)
        );
        let received = service.awaited(sent);
        assert_eq!(received.len(), sent, "one test notification each");
        assert_eq!(received[sent - 1].header("host"), Some(host));
        assert_eq!(received[sent - 1].path, path);
        at.open(&received[sent - 1].body)
            .expect("its browser opens it");
        let (claims, _) = token(&received[sent - 1]);
        assert_eq!(claims["aud"], format!("https://{host}"));
    }
    let kept = subscriptions(&hub).expect("the subscription");
    assert_eq!(kept.as_array().map(Vec::len), Some(1));
    assert_eq!(kept[0]["endpoint"], at.endpoint_at("listed.example.org"));
    let (text, member) = standing(&hub);
    assert_eq!(
        text,
        format!("notifications: on in 1 browser\n{named}{ALLOWING}")
    );
    assert_eq!(member, stands(1, json!([])));

    // The push service answers with a redirect: it is not followed. The
    // one request is recorded as refused, and nothing goes to the address
    // the answer names, though the stand-in would take it.
    service.answer_as(307, "Location: https://push.example.net/elsewhere\r\n");
    steer(&hub, "one", "blocked");
    let session = seen(&mut view, "Build-quokka-41", "needs_attention");
    let refused_send = format!(
        "notification not sent browser=\"{}\" host=\"listed.example.org\" kind=\"attention\" \
         session=\"{session}\" result=\"refused\"",
        phone.browser_id()
    );
    give_up::wait_for("the record of the send that was redirected", || {
        web.log().contains(&refused_send).then_some(())
    });
    let received = service.received();
    assert_eq!(
        received.len(),
        taken.len() + 1,
        "one request, and no second"
    );
    assert!(received.iter().all(|request| request.path == path));
    service.answer_with(201);
    web.check_contacts();

    // The terminal named each refused host with the setting, and at the
    // start the companies and the listed hosts. It never said the rest
    // of an address.
    let lines = printed(web);
    let start = "c2 web: notifications: browsers that have them on: 0. They go only to the push \
                 services of Apple, Google, Microsoft and Mozilla and to the hosts that \
                 web.notifications.extra_push_hosts lists: push.example.net, listed.example.org.";
    assert!(lines.iter().any(|line| line == start), "{lines:?}");
    let mut said: Vec<String> = hosts
        .iter()
        .map(|host| not_known("phone", &browser, host))
        .collect();
    let no_address = format!(
        "c2 web: notifications not turned on in \"phone\" ({browser}): its push address is not \
         an https address of a host name with no port."
    );
    let unnamed = refused.iter().filter(|(_, host)| host.is_none()).count();
    assert_eq!(unnamed, 12);
    said.extend(vec![no_address; unnamed]);
    let about: Vec<&String> = lines
        .iter()
        .filter(|line| line.contains("notifications not turned on"))
        .collect();
    assert_eq!(about, said.iter().collect::<Vec<_>>());
    assert!(lines.iter().all(|line| !line.contains(&path)), "{lines:?}");

    // The host is removed from the setting: the subscription is kept,
    // marked `not working`, and sent nothing, though its session still
    // needs attention, which a web monitor tells of when it first sees it.
    let config_file = hub.isolation.climon2_home().join("config.toml");
    fs::write(&config_file, config(port, LISTED)).unwrap();
    let web = started_again(&hub, &service);
    let withheld = format!(
        "notification withheld browser=\"{browser}\" host=\"listed.example.org\" \
         kind=\"attention\""
    );
    let log = give_up::wait_for("the record of the notification that is withheld", || {
        Some(web.log()).filter(|log| log.contains(&withheld))
    });
    let record = log.lines().find(|line| line.contains(&withheld)).unwrap();
    assert!(record.contains(" TRACE "), "{record}");
    assert!(
        record.ends_with("reason=\"push host not known\""),
        "{record}"
    );
    let not_working = format!(
        "notifications not working: the push host is not known browser=\"{browser}\" \
         host=\"listed.example.org\" setting=\"web.notifications.extra_push_hosts\""
    );
    assert!(log.contains(&not_working), "{log}");
    assert!(!log.contains("notification sent"), "{log}");
    assert_eq!(
        service.received().len(),
        taken.len() + 1,
        "nothing more is sent"
    );
    assert_eq!(subscriptions(&hub), Some(kept.clone()), "it is kept");
    web.check_contacts();
    // `c2 web status` marks it, with its host and the setting. What an
    // earlier web monitor refused is not remembered.
    let (text, member) = standing(&hub);
    assert_eq!(
        text,
        format!(
            "notifications: on in 0 browsers\n  \
               browser {browser}: not working, its push host listed.example.org is not known\n\
             {ALLOWING}"
        )
    );
    let expected = json!({
        "offered": true, "why": null, "on": 0,
        "not_working": [{ "browser": browser, "host": "listed.example.org" }],
        "refused": [], "setting": "web.notifications.extra_push_hosts",
    });
    assert_eq!(member, expected);
    let lines = printed(web);
    let line = format!(
        "c2 web: notifications of browser {browser} are not working: its push host \
         listed.example.org is not known. To allow it, add it to \
         web.notifications.extra_push_hosts and start c2 web again."
    );
    assert!(lines.contains(&line), "{lines:?}");

    // The host is listed again: the same subscription works as before.
    // The session still needs attention, and its notification is sent.
    fs::write(&config_file, config(port, both)).unwrap();
    let web = started_again(&hub, &service);
    let received = service.awaited(taken.len() + 2);
    assert_eq!(received.len(), taken.len() + 2, "one notification");
    let last = &received[taken.len() + 1];
    assert_eq!(last.header("host"), Some("listed.example.org"));
    assert_eq!(last.path, path);
    at.open(&last.body).expect("its browser opens it");
    assert_eq!(
        subscriptions(&hub),
        Some(kept),
        "it is the one that was kept"
    );
    let (text, member) = standing(&hub);
    assert_eq!(text, "notifications: on in 1 browser\n");
    let expected = json!({
        "offered": true, "why": null, "on": 1, "not_working": [], "refused": [],
        "setting": "web.notifications.extra_push_hosts",
    });
    assert_eq!(member, expected);
    web.check_contacts();
    let lines = printed(web);
    assert!(
        lines.iter().all(|line| !line.contains("not working")),
        "{lines:?}"
    );
    fs::write(hub.isolation.home().join("finish"), "").unwrap();
}

/// A page of `browser` with the identifier `id` that a tap on a
/// notification opened, which carried `number`: it says so in its `hello`,
/// and reports that it is seen at 80 by 24.
fn tapped(browser: &Browser, id: u8, number: u64) -> Page {
    let hello = json!({
        "type": "hello", "opened": "notification", "page": format!("{id:032x}"),
        "session": null, "notification": number,
        "report": {
            "visible": true, "focused": true, "presence": "viewed",
            "size": { "columns": 80, "rows": 24 }, "scrolled": false, "highlighted": null,
        },
    });
    Page::with(browser.view_saying(&hello.to_string()))
}

/// The session of every `selection` that `page` was told from its text
/// message `from` on.
fn selections(page: &Page, from: usize) -> Vec<Value> {
    let read = |text: &String| serde_json::from_str::<Value>(text).expect("JSON");
    let told = page.texts[from..].iter().map(read);
    let told = told.filter(|message| message["type"] == "selection");
    told.map(|message| message["session"].clone()).collect()
}

/// Has `page` say that its user tapped the notification that carried
/// `number`.
fn taps(page: &mut Page, number: u64) {
    let tap = json!({ "type": "notification_tap", "notification": number });
    page.view.say(&tap.to_string());
}

/// WPUSH-09 at Web (N6, N26-27; threat model, THR-16): a notification
/// names its session by a number alone, in the fragment of the address it
/// opens and as its tag. A page that a tap opened says the number once it
/// has signed in, and goes to that session, whatever its browser showed
/// last. A page that is open on another session says the number and goes
/// there too. A number that nobody was sent, in a `hello` or from an open
/// page, changes nothing: the web view opens as any other does, with no
/// session, and is told nothing of what the number stands for. A session
/// that is gone gives the sessions list. A browser that is paired no
/// longer signs in no more, with a number as without. The tap is no
/// choice that is remembered: a page that its user opens next goes where
/// the browser was by its user's own choice.
///
/// A release archive sends to real push services alone and has no way
/// to be told of the stand-in, which only a test build is
/// (`CLIMON2_WEB_PUSH_STAND_IN`), and no test contacts a real push
/// service: the scenario does not run against one.
#[test]
fn wpush_09_a_tap_goes_to_its_notifications_session_and_a_made_up_one_nowhere() {
    if archive() {
        return;
    }
    let hub = Package::new();
    let titles = ["Build-quokka-41", "Deploy-walrus-33"];
    for text in titles {
        blanket::web::session_text(text);
    }
    steered(&hub, "one", titles[0], &[]);
    steered(&hub, "two", titles[1], &[]);
    let service = PushService::start();
    let web = told_of(&hub, &service, LISTED);
    let phone = pair(&hub, &web, "phone");

    // The browser turns its notifications on and shows the second session.
    let mut page = Page::open(&phone, 80, 24);
    let at_phone = Subscription::new("phone");
    let key = json!({ "type": "notifications_key", "id": 1 });
    page.view.say(&key.to_string());
    assert_eq!(page.result(1), Value::Null);
    let on = |page: &Page| {
        let lists = page.texts.iter().rev();
        let mut lists = lists.filter(|text| text.starts_with("{\"browsers\":"));
        let last: Value = serde_json::from_str(lists.next()?).expect("JSON");
        let own = &last["browsers"][0];
        Some((own["notifications"].clone(), own["hide_names"].clone()))
    };
    page.until("its list of browsers", |page| on(page).is_some());
    assert_eq!(on(&page), Some((json!(false), json!(false))));
    page.view.say(&turn_on(2, &at_phone).to_string());
    assert_eq!(page.result(2), Value::Null);
    // Every web view is told that this browser's notifications are on.
    page.until("that they are on", |page| {
        on(page) == Some((json!(true), json!(false)))
    });
    assert_eq!(service.awaited(1).len(), 1, "the test notification");
    let known = |page: &Page, title: &str| {
        let mut found = page.titles.iter().filter(|(_, known)| *known == title);
        found.next().map(|(session, _)| session.clone())
    };
    page.until("both sessions", |page| {
        titles.iter().all(|title| known(page, title).is_some())
    });
    let [one, two] = titles.map(|title| known(&page, title).expect("listed"));
    assert_eq!(page.selects(3, &two), Value::Null);
    page.until("the second session", |page| {
        page.selection["session"] == two
    });

    // The first session needs attention: its notification carries a number.
    steer(&hub, "one", "blocked");
    let received = service.awaited(2);
    let notification = read(&received[1], &at_phone)["notification"].clone();
    assert_eq!(notification["title"], titles[0]);
    let tag = notification["tag"].as_str().expect("a tag").to_owned();
    let number: u64 = tag.parse().expect("a whole number");
    assert!(number < 1 << 53, "{number}");
    let navigate = format!("{}/#notification={tag}", phone.origin());
    assert_eq!(notification["navigate"], navigate);
    // The number is neither session's reference, nor part of one.
    assert!(!tag.contains(&one) && !one.contains(&tag), "{tag} {one}");

    // The page is closed, and a tap opens one: it goes to the first
    // session, and at no time to the one that the browser showed last.
    drop(page);
    let mut opened = tapped(&phone, 1, number);
    opened.until("the session of the notification", |page| {
        page.selection["session"] == one
    });
    let went = selections(&opened, 0);
    assert!(
        went.iter()
            .all(|session| *session == json!(one) || session.is_null()),
        "{went:?}"
    );
    assert_eq!(
        opened.selection["view"], "live",
        "it is taken, as a choice is"
    );

    // The page is open on another session, and its user taps again.
    assert_eq!(opened.selects(1, &two), Value::Null);
    opened.until("the second session", |page| {
        page.selection["session"] == two
    });
    taps(&mut opened, number);
    opened.until("the session of the notification", |page| {
        page.selection["session"] == one
    });

    // Numbers that nobody was sent, from the open page: nothing changes,
    // and what the page asks next is done as ever.
    assert_eq!(opened.selects(2, &two), Value::Null);
    opened.until("the second session", |page| {
        page.selection["session"] == two
    });
    let before = opened.texts.len();
    for made_up in [number ^ 1, 0, (1 << 53) - 1, u64::MAX] {
        taps(&mut opened, made_up);
    }
    // A choice that is made after them is done after them.
    assert_eq!(opened.selects(3, &two), Value::Null);
    opened.caught_up();
    let went = selections(&opened, before);
    assert!(
        went.iter().all(|session| *session == json!(two)),
        "{went:?}"
    );
    assert_eq!(opened.selection["session"], two);
    drop(opened);

    // A made-up notification opens a page: the web view is there, with the
    // sessions list and no session, and works as any other.
    let mut made_up = tapped(&phone, 2, number ^ 1);
    made_up.until("what it shows", |page| !page.selection.is_null());
    made_up.until("the sessions", |page| page.listed.len() == 2);
    assert_eq!(made_up.selection["view"], "none");
    // Until its user chooses a session, as in any web view.
    assert_eq!(made_up.selects(1, &two), Value::Null);
    made_up.until("the second session", |page| {
        page.selection["session"] == two
    });
    let went = selections(&made_up, 0);
    assert_eq!(went.first(), Some(&Value::Null), "no session at first");
    assert!(!went.contains(&json!(one)), "{went:?}");
    let told = made_up.texts.join("\n");
    assert!(!told.contains(&tag), "it is told nothing of any number");
    drop(made_up);

    // The tap was no choice that the browser's record keeps: a page that
    // its user opens goes where they chose to be.
    let mut by_hand = Page::by_hand(&phone, 80, 24);
    by_hand.until("the second session", |page| {
        page.selection["session"] == two
    });
    assert!(!selections(&by_hand, 0).contains(&json!(one)));

    // The first session ends and is removed. Its outcome is told under
    // the same number, which asks a device to replace the older one.
    steer(&hub, "one", "succeed");
    let received = service.awaited(3);
    let outcome = read(&received[2], &at_phone)["notification"].clone();
    assert_eq!(outcome["body"], "Succeeded");
    assert_eq!(outcome["tag"], tag.as_str());
    assert_eq!(outcome["navigate"], navigate.as_str());
    by_hand.lists(&one, "delete", &json!("remove"));
    assert_eq!(by_hand.deletes(1, &one, "remove"), Value::Null);
    by_hand.unlists(&one);
    drop(by_hand);
    // A tap on its notification gives the sessions list.
    let mut gone = tapped(&phone, 3, number);
    gone.until("what it shows", |page| !page.selection.is_null());
    gone.until("the sessions", |page| page.listed.len() == 1);
    assert_eq!(gone.selection["view"], "none");
    assert!(gone.listed.contains_key(&two));
    // What its user chooses next is done after the tap was.
    assert_eq!(gone.selects(1, &two), Value::Null);
    gone.until("the second session", |page| {
        page.selection["session"] == two
    });
    let went = selections(&gone, 0);
    assert_eq!(went.first(), Some(&Value::Null), "no session at first");
    assert!(!went.contains(&json!(one)), "{went:?}");
    drop(gone);
    web.check_contacts();

    // The browser is revoked: it signs in no more, whatever it would say.
    let revoked = scripted(&hub, "c2", &["web", "revoke", "phone"]);
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");
    let mut socket = phone.sign_in();
    assert_eq!(socket.closed().close_code(), Some(4003));
    assert_eq!(service.received().len(), 3, "and nothing more was sent");
    web.stop(Signal::SIGTERM);
    fs::write(hub.isolation.home().join("finish"), "").unwrap();
}
