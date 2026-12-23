//! #1418 (spec #1300): notifications at the Web layer: the packaged web
//! monitor with real session daemons and a relay, and the push service
//! stand-in, which receives what the web monitor sends and opens it with
//! its own code. The scenario is WPUSH-02 of the web monitor acceptance
//! documents (`docs/for-humans/behaviour/web-monitor/`), which is evidence
//! for THR-17 of the threat model. Every expectation is written here from
//! that row, resolutions #927 and #1130, RFC 8030, RFC 8291 and RFC 8292.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    blanket,
    browser_pairing::Browser,
    push_service::{ORIGIN, PushService, Received, Subscription, VARIABLE},
    web::{WebClock, WebMonitor},
};
use climon2_transport_stand_in::{Headers, Transport};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use std::{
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
    web::{c2, listing, pair, pair_at, paired, stopped_clock},
};

/// The bytes of every notification's body.
const SIZE: usize = 2048;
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
    command.env(VARIABLE, service.address().to_string());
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
/// A release archive has no way to be told of the stand-in, which only a
/// test build is (`CLIMON2_WEB_PUSH_STAND_IN`), and sends nothing yet: the
/// scenario does not run against one.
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
    let (web, _clock) = stopped_clock(&hub, "");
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
    assert!(log.contains("notifications on"), "{log}");
    assert!(!log.contains("notification not sent"), "{log}");
    web.stop(Signal::SIGTERM);
    drop(relay);
}

/// WPUSH-02 (K2) with WSIGN-12 (P12), at a public address: a tap on a
/// notification goes to the address its browser was paired at. One key
/// that is paired at a public address and at `localhost` is two paired
/// browsers, and each one's notification opens its own address: the
/// public address as `web.addresses` lists it, over HTTPS, for the one
/// that was paired there.
///
/// A release archive has no way to be told of the stand-in, which only a
/// test build is (`CLIMON2_WEB_PUSH_STAND_IN`): the scenario does not run
/// against one.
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
    let (web, _clock) = stopped_clock(&package, &listed);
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
