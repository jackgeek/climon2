//! #1423 (spec #1300): notifications follow the pairing, at the Web layer:
//! the packaged web monitor beside real sessions, the packaged `c2 web`
//! commands, browser stand-ins, and the push service stand-in, which
//! receives what the web monitor sends and opens it with its own code. The
//! scenarios are WPUSH-07, WPUSH-08 and WPUSH-11 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`), the
//! muting of WCMD-04, and what WREV-02, WREV-04 and WREV-07 say of
//! notifications. They are evidence for THR-05 and THR-18 of the threat
//! model. Every expectation is written here from those rows, from
//! resolution #927 (items 12, 13, 22 to 24, 29 and 33), resolution #1130
//! (item 16), resolution #1142 (items 3, 11 and 12) and the protocol's
//! pages, never taken from the code under test.
//!
//! Every period is on the web monitor's clock, which the test moves: nothing
//! here waits for time to pass. That a browser was sent nothing is shown by
//! what is sent next: the stand-in keeps every request it was ever sent, in
//! order, and each test counts them all.
//!
//! A release archive sends to real push services alone and has no clock that
//! a test moves, so these scenarios do not run against one.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    blanket,
    browser_pairing::Browser,
    give_up,
    push_service::{PushService, Received, Subscription},
    web::{WebClock, WebMonitor, ask, lines},
};
use climon2_transport_stand_in::{Headers, Transport};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Output};
use support::{
    Package,
    library::archive,
    looks::{View, hidden},
    push::{LISTED, assert_private, ended, private_file, steer, steered},
    scene::{Device, PAIRED, Scene},
    scripted,
    view::closed,
    web::{c2, config, listing, pair, pair_at, paired, stopped_clock},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();

const ATTENTION: &str = "Needs attention";
const TEST: &str = "Notifications are on";
/// A day on the web monitor's clock, in milliseconds.
const DAY: u64 = 24 * 60 * 60 * 1000;
/// How long before the end of a pairing a web monitor that was started again
/// stands. Each start takes its date from the system's clock, so that date is
/// later by as long as the test has run: far less than this.
const HOUR: u64 = DAY / 24;

/// The `web` folder of the package's home.
fn web_folder(package: &Package) -> PathBuf {
    package.isolation.climon2_home().join("web")
}

/// The subscriptions the home's file holds, which is owner-only. None
/// while there is no file.
fn subscriptions(package: &Package) -> Option<Vec<Value>> {
    let file = web_folder(package).join("subscriptions.json");
    let text = fs::read(&file).ok()?;
    // WREV-07: whoever wrote it last, only the user can open it.
    assert_private(&file);
    let file: Value = serde_json::from_slice(&text).expect("JSON");
    assert_eq!(file["version"], 1);
    Some(file["subscriptions"].as_array().expect("a list").clone())
}

/// The keys of the browsers that the home's file holds a subscription
/// for, in its order. None while there is no file.
fn subscribed(package: &Package) -> Option<Vec<String>> {
    let key = |entry: &Value| entry["browser"].as_str().expect("a key").to_owned();
    Some(subscriptions(package)?.iter().map(key).collect())
}

/// Waits until the home's file holds a subscription for the browsers
/// with the keys `keys` and no other.
fn subscribed_are(package: &Package, keys: &[String]) {
    give_up::wait_for("the file of subscriptions to follow the pairings", || {
        (subscribed(package).as_deref() == Some(keys)).then_some(())
    });
}

/// `c2 web <args>`, run as a script runs it.
fn web(package: &Package, args: &[&str]) -> Output {
    let args: Vec<&str> = ["web"].into_iter().chain(args.iter().copied()).collect();
    scripted(package, "c2", &args)
}

/// What a `done` command printed, which succeeded and said nothing on
/// stderr.
fn printed(done: &Output) -> String {
    assert_eq!(done.status.code(), Some(0), "{done:?}");
    assert!(done.stderr.is_empty(), "{done:?}");
    String::from_utf8(done.stdout.clone()).expect("UTF-8 on stdout")
}

/// How `c2 web list` says the notifications of each browser stand: its
/// name and the cell under `NOTIFICATIONS`, and the same from `-j`, which
/// must agree with the table.
fn standing(package: &Package) -> Vec<(String, String)> {
    let table = printed(&web(package, &["list"]));
    let cells = |line: &str| -> Vec<String> {
        let cells = line.split("  ").map(str::trim);
        cells
            .filter(|cell| !cell.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let mut rows = table.lines().map(cells);
    let header = rows.next().expect("a header");
    assert_eq!(header[5], "NOTIFICATIONS", "{table}");
    let rows: Vec<Vec<String>> = rows.take_while(|row| !row.is_empty()).collect();
    let said = rows.iter().map(|row| (row[0].clone(), row[5].clone()));
    let said: Vec<(String, String)> = said.collect();

    let json = printed(&web(package, &["list", "-j"]));
    let json: Value = serde_json::from_str(&json).expect("JSON");
    let word = |row: &Value| {
        let flags = ["notifications", "notifications_working"].map(|flag| row[flag].as_bool());
        let word = match flags {
            [Some(false), Some(false)] => "off",
            [Some(true), Some(true)] => "on",
            [Some(true), Some(false)] => "not working",
            other => panic!("{other:?} in {row}"),
        };
        let name = format!("\"{}\"", row["name"].as_str().expect("a name"));
        (name, word.to_owned())
    };
    let listed: Vec<(String, String)> = json["browsers"]
        .as_array()
        .unwrap()
        .iter()
        .map(word)
        .collect();
    assert_eq!(said, listed, "the table and -j say the same");
    said
}

/// `standing` as pairs of plain words.
fn stands(package: &Package, expected: &[(&str, &str)]) {
    let expected: Vec<(String, String)> = expected
        .iter()
        .map(|(name, word)| (format!("\"{name}\""), (*word).to_owned()))
        .collect();
    assert_eq!(standing(package), expected);
}

/// `c2 web` in the package's home again, at the port its `config.toml`
/// names, told where `service` listens, on a clock that stands still at
/// `millis` past its start.
fn started_again(package: &Package, service: &PushService, millis: u64) -> (WebMonitor, WebClock) {
    let file = format!("web-clock-again-{millis}");
    let clock = WebClock::stopped(package.isolation.home().join(file));
    clock.set(millis);
    let mut command = c2(package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    for (variable, value) in service.variables() {
        command.env(variable, value);
    }
    let web = WebMonitor::start(&package.isolation, &command)
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    (web, clock)
}

/// What `to` reads in `request`: the title and the body. None when it is
/// sealed for another browser.
fn said(request: &Received, to: &Subscription) -> Option<(String, String)> {
    let opened = to.open(&request.body).ok()?;
    let payload: Value = serde_json::from_slice(&opened.clear).expect("JSON");
    let text = |member: &str| payload["notification"][member].as_str().unwrap().to_owned();
    Some((text("title"), text("body")))
}

/// The warning that a pairing ends, `when` it does.
fn warning(when: &str) -> (String, String) {
    let body = format!("This browser's pairing ends {when}. Open climon2 to keep it");
    ("climon2".to_owned(), body)
}

/// Pairs a browser named `name` at `scene`'s web monitor, which turns
/// its notifications on only once its web view has seen that the session
/// `title` is `state`: nothing of that change is told to it.
fn pairs_after(scene: &mut Scene, name: &str, (title, state): (&str, &str)) {
    let browser = pair(&scene.hub, &scene.web, name);
    let mut view = View::open(&browser, &hidden());
    view.sees(title, state);
    scene.devices.push(Device {
        name: name.to_owned(),
        view,
        at: Subscription::new(name),
        browser,
    });
    scene.turns_on(name);
}

/// WPUSH-07 (N22, N29, C14; THR-18), with the web monitor running: four
/// browsers have notifications on. One is revoked by the command, one from
/// another browser's web view, and one forgets itself. The subscription of
/// each is deleted from the file, which stays owner-only (WREV-07), and
/// the next event is told to the one that is left alone. "Revoke all"
/// then deletes the file and the key that sends (WREV-02), and the event
/// after it is told to nobody: a browser that is paired afterwards is sent
/// its own test notification next, and nothing else.
#[test]
fn wpush_07_a_pairing_that_ends_takes_its_subscription_with_it() {
    if archive() {
        return;
    }
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let titles = ["Amber-heron-11", "Beryl-otter-22"];
    let [amber, beryl] = titles;
    let mut scene = Scene::staged(&titles, &["phone", "tablet", "laptop", "desk"]);
    let keys: Vec<String> = scene
        .devices
        .iter()
        .map(|device| device.browser.key_text())
        .collect();
    let [phone, _, laptop, desk] = [0, 1, 2, 3].map(|at| keys[at].clone());
    subscribed_are(&scene.hub, &keys);

    // Revoked by the command on the serving machine.
    let revoked = printed(&web(&scene.hub, &["revoke", "tablet"]));
    assert!(revoked.starts_with("Revoked \"tablet\""), "{revoked}");
    let left = [phone.clone(), laptop, desk.clone()];
    assert_eq!(subscribed(&scene.hub).as_deref(), Some(&left[..]));

    // Revoked from another browser's web view.
    let id = scene.device("laptop").browser.browser_id();
    scene
        .device("phone")
        .view
        .asks(|request| json!({ "type": "browser_revoke", "id": request, "browser": id }));
    subscribed_are(&scene.hub, &[phone.clone(), desk]);

    // The last forgets itself.
    let id = scene.device("desk").browser.browser_id();
    let view = &mut scene.device("desk").view;
    view.ids += 1;
    let forget = json!({ "type": "browser_revoke", "id": view.ids, "browser": id });
    view.page.view.say(&forget.to_string());
    assert_eq!(closed(&mut view.page), 4003);
    subscribed_are(&scene.hub, std::slice::from_ref(&phone));

    scene.raises(amber);
    scene.sent(&["phone"], (amber, ATTENTION));

    // Everything at once.
    let all = web(&scene.hub, &["revoke", "--all"]);
    assert_eq!(all.status.code(), Some(0), "{all:?}");
    for file in ["subscriptions.json", "notification.key", "browsers.json"] {
        assert!(!web_folder(&scene.hub).join(file).exists(), "{file}");
    }
    steer(&scene.hub, beryl, "blocked");
    scene.devices.clear();
    pairs_after(&mut scene, "late", (beryl, "needs_attention"));
    let late = scene.device("late").browser.key_text();
    subscribed_are(&scene.hub, &[late]);
    scene.ends();
}

/// WCMD-04 (C3, C5, C11, C12, N23), WPUSH-11 (N33, K16): `c2 web list`
/// says in which browsers notifications are on. `c2 web edit
/// --notifications off` turns one browser's off, with the web monitor
/// running, which has acted when the command returns, and stopped; so does
/// another browser's web view. Nothing but the browser itself turns them
/// on: the command has no such value. A web monitor that starts says how
/// many browsers have them on, which companies it will contact and each
/// listed host.
#[test]
fn wcmd_04_another_browsers_notifications_are_turned_off_and_never_on() {
    if archive() {
        return;
    }
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let amber = "Amber-heron-11";
    let mut scene = Scene::staged(&[amber], &["phone", "desk"]);
    let [phone, desk] = [0, 1].map(|at| scene.devices[at].browser.key_text());
    stands(&scene.hub, &[("phone", "on"), ("desk", "on")]);

    // By the command, with the web monitor running.
    let here = scene.device("desk").browser.origin();
    let id = scene.device("desk").browser.browser_id();
    let muted = printed(&web(
        &scene.hub,
        &["edit", "--notifications", "off", "desk"],
    ));
    let line = format!("Turned notifications off in \"desk\" at \"{here}\" (browser ID {id}).\n");
    assert_eq!(muted, line);
    assert_eq!(
        subscribed(&scene.hub).as_deref(),
        Some(std::slice::from_ref(&phone))
    );
    scene.told_that("desk", (false, false));
    stands(&scene.hub, &[("phone", "on"), ("desk", "off")]);
    scene.raises(amber);
    scene.sent(&["phone"], (amber, ATTENTION));
    let again = printed(&web(&scene.hub, &["e", "-N", "off", &id]));
    let line =
        format!("Notifications were off already in \"desk\" at \"{here}\" (browser ID {id}).\n");
    assert_eq!(again, line);

    // Nothing on the serving machine turns them on.
    for args in [
        &["edit", "--notifications", "on", "desk"][..],
        &["edit", "--notifications", "desk"],
        &["edit", "-N", "true", "desk"],
        &["edit", "desk"],
    ] {
        let refused = web(&scene.hub, args);
        assert_eq!(refused.status.code(), Some(2), "{args:?}: {refused:?}");
    }
    stands(&scene.hub, &[("phone", "on"), ("desk", "off")]);

    // The browser turns them on itself, and another browser's web view
    // turns them off.
    scene.turns_on("desk");
    scene.told_that("desk", (true, false));
    stands(&scene.hub, &[("phone", "on"), ("desk", "on")]);
    scene
        .device("phone")
        .view
        .asks(|request| json!({ "type": "browser_mute", "id": request, "browser": id }));
    scene.told_that("desk", (false, false));
    assert_eq!(
        subscribed(&scene.hub).as_deref(),
        Some(std::slice::from_ref(&phone))
    );
    scene.does(amber, "fail", "failed_exit");
    scene.sent(&["phone"], (amber, "Failed"));
    scene.turns_on("desk");

    // Stopped: the list and the command go by the home's own file.
    let Scene {
        web: monitor,
        hub,
        service,
        received,
        devices,
        ..
    } = scene;
    drop(devices);
    monitor.check_contacts();
    monitor.stopped();
    stands(&hub, &[("phone", "on"), ("desk", "on")]);

    // WPUSH-11: what a web monitor says when it starts.
    let (monitor, _clock) = started_again(&hub, &service, 0);
    let said = lines(&monitor.stopped().stdout);
    let start = "c2 web: notifications: browsers that have them on: 2. They go only to the push \
                 services of Apple, Google, Microsoft and Mozilla and to the hosts that \
                 web.notifications.extra_push_hosts lists: push.example.net.";
    assert!(said.iter().any(|line| line == start), "{said:?}");

    let muted = printed(&web(&hub, &["edit", "--notifications", "off", "phone"]));
    assert!(
        muted.starts_with("Turned notifications off in \"phone\" at "),
        "{muted}"
    );
    assert_eq!(subscribed(&hub).as_deref(), Some(&[desk][..]));
    stands(&hub, &[("phone", "off"), ("desk", "on")]);
    assert_eq!(paired(&hub).len(), 2, "nobody is revoked");
    ended(&hub);
    assert_eq!(service.received().len(), received);
}

/// WPUSH-07 (N22), with no web monitor running: a browser that is revoked
/// by the command has its subscription deleted at once. The pairings that
/// are left are not used for their 30 days while nothing runs: the web
/// monitor that starts then ends them, deletes their subscriptions, and
/// tells them nothing of an event. A browser that is paired afterwards is
/// sent its own test notification next, and nothing else.
#[test]
fn wpush_07_a_pairing_that_ends_while_nothing_runs_leaves_no_subscription() {
    if archive() {
        return;
    }
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let amber = "Amber-heron-11";
    let scene = Scene::staged(&[amber], &["phone", "tablet", "laptop"]);
    let keys: Vec<String> = scene
        .devices
        .iter()
        .map(|device| device.browser.key_text())
        .collect();
    let Scene {
        web: monitor,
        hub,
        service,
        received,
        devices,
        ..
    } = scene;
    drop(devices);
    monitor.check_contacts();
    monitor.stopped();

    let revoked = printed(&web(&hub, &["revoke", "tablet"]));
    assert!(revoked.starts_with("Revoked \"tablet\""), "{revoked}");
    let left = [keys[0].clone(), keys[2].clone()];
    assert_eq!(subscribed(&hub).as_deref(), Some(&left[..]));

    // 31 days later.
    let (monitor, _clock) = started_again(&hub, &service, 31 * DAY);
    subscribed_are(&hub, &[]);
    assert_eq!(paired(&hub), [] as [Value; 0]);
    steer(&hub, amber, "blocked");
    let late = pair(&hub, &monitor, "late");
    let mut view = View::open(&late, &hidden());
    view.sees(amber, "needs_attention");
    let at = Subscription::new("late");
    view.asks(|id| support::push::turn_on(id, &at));
    let all = service.awaited(received + 1);
    assert_eq!(all.len(), received + 1);
    let test = ("climon2".to_owned(), TEST.to_owned());
    assert_eq!(said(&all[received], &at), Some(test));
    monitor.check_contacts();
    monitor.stopped();
    ended(&hub);
    assert_eq!(service.received().len(), received + 1);
}

/// WPUSH-08 (N13), WPUSH-07 (N22) and WREV-04 (N22), on the test's clock:
/// a browser that has notifications on is warned once, three days before
/// its pairing ends unused, to the second, and not again. The warning,
/// and a fetch of the address it opens, are no use of the pairing: it ends
/// at its 30 days all the same, its subscription is deleted, and it is
/// told nothing more. A browser that was used meanwhile is warned for its
/// own, later end, and once more for the end after its next use.
#[test]
fn wpush_08_a_browser_is_warned_once_three_days_before_its_pairing_ends() {
    if archive() {
        return;
    }
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let titles = ["Amber-heron-11", "Beryl-otter-22"];
    let [amber, beryl] = titles;
    let mut scene = Scene::staged(&titles, &["phone", "desk"]);
    // Nobody is connected from here on.
    let mut devices = std::mem::take(&mut scene.devices).into_iter();
    let [phone, desk] = [(); 2].map(|()| {
        let Device { browser, at, .. } = devices.next().expect("a device");
        (browser, at)
    });
    let warning = warning("in 3 days");
    let mut received = scene.received;
    // The next request the stand-in was sent, as `at` opens it.
    let next = |scene: &Scene, received: &mut usize, at: &Subscription| {
        *received += 1;
        let all = scene.service.awaited(*received);
        assert_eq!(all.len(), *received, "one more, and no other");
        said(&all[*received - 1], at)
    };
    // The phone is used on the tenth day.
    scene.web.move_clock(&scene.clock, 10 * DAY);
    drop(View::open(&phone.0, &hidden()));

    scene.web.move_clock(&scene.clock, 27 * DAY - 1000);
    scene.web.move_clock(&scene.clock, 27 * DAY);
    assert_eq!(next(&scene, &mut received, &desk.1), Some(warning.clone()));
    // What the warning opens is fetched, by a browser that does not sign in.
    let address = scene.web.addresses()[0];
    let page = format!(
        "GET / HTTP/1.1\r\nHost: localhost:{}\r\n\r\n",
        address.port()
    );
    let answer = ask(address, page.as_bytes());
    assert!(answer.starts_with(b"HTTP/1.1 200"), "the page");
    scene.web.move_clock(&scene.clock, 28 * DAY);
    scene.web.move_clock(&scene.clock, 30 * DAY - 1000);
    assert_eq!(paired(&scene.hub).len(), 2, "a second before its end");
    assert_eq!(subscribed(&scene.hub).map(|all| all.len()), Some(2));

    scene.web.move_clock(&scene.clock, 30 * DAY);
    subscribed_are(&scene.hub, &[phone.0.key_text()]);
    assert_eq!(paired(&scene.hub).len(), 1, "the desk's pairing ended");
    steer(&scene.hub, amber, "blocked");
    let attention = (amber.to_owned(), ATTENTION.to_owned());
    assert_eq!(next(&scene, &mut received, &phone.1), Some(attention));

    // The phone's own end is 30 days after its last use.
    scene.web.move_clock(&scene.clock, 37 * DAY - 1000);
    scene.web.move_clock(&scene.clock, 37 * DAY);
    assert_eq!(next(&scene, &mut received, &phone.1), Some(warning.clone()));
    let kept = subscriptions(&scene.hub).expect("a file");
    assert_eq!(kept[0]["warned"], paired(&scene.hub)[0]["used"]);
    scene.web.move_clock(&scene.clock, 38 * DAY);
    // It opens climon2, which keeps the pairing, and is warned of the
    // end that follows from that.
    drop(View::open(&phone.0, &hidden()));
    steer(&scene.hub, beryl, "blocked");
    let attention = (beryl.to_owned(), ATTENTION.to_owned());
    assert_eq!(next(&scene, &mut received, &phone.1), Some(attention));
    scene.web.move_clock(&scene.clock, 65 * DAY - 1000);
    scene.web.move_clock(&scene.clock, 65 * DAY);
    assert_eq!(next(&scene, &mut received, &phone.1), Some(warning));
    assert_eq!(paired(&scene.hub).len(), 1, "the phone stays paired");

    scene.received = received;
    scene.ends();
}

/// WPUSH-08 (#2285), on the test's clock: a web monitor that did not run
/// three days before a pairing ends warns its browser when it starts, once,
/// and says what is left of that browser's own pairing then. The next one
/// warns nobody again.
#[test]
fn wpush_08_a_web_monitor_that_starts_late_says_the_days_that_are_left() {
    if archive() {
        return;
    }
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let mut scene = Scene::staged(&["Amber-heron-11"], &["phone", "desk"]);
    let mut devices = std::mem::take(&mut scene.devices).into_iter();
    let [phone, desk] = [(); 2].map(|()| {
        let Device { browser, at, .. } = devices.next().expect("a device");
        (browser, at)
    });
    // The phone is used a day later than the desk.
    scene.web.move_clock(&scene.clock, DAY);
    drop(View::open(&phone.0, &hidden()));
    let received = scene.received;
    let Scene {
        web: monitor,
        service,
        hub,
        ..
    } = scene;
    monitor.check_contacts();
    monitor.stopped();
    assert_eq!(service.received().len(), received, "nobody was warned yet");

    let (mut monitor, clock) = started_again(&hub, &service, 29 * DAY);
    let all = service.awaited(received + 2);
    let told = |at: &Subscription| -> Vec<_> {
        let new = all[received..].iter();
        new.filter_map(|request| said(request, at)).collect()
    };
    assert_eq!(told(&desk.1), [warning("in 1 day")]);
    assert_eq!(told(&phone.1), [warning("in 2 days")]);
    // Another day on, neither pairing has ended and nobody is warned again.
    monitor.move_clock(&clock, 30 * DAY - HOUR);
    let mut both = [&desk, &phone].map(|(browser, _)| browser.key_text());
    let mut kept = subscribed(&hub).expect("a file");
    both.sort_unstable();
    kept.sort_unstable();
    assert_eq!(kept, both);
    monitor.check_contacts();
    monitor.stopped();

    // Another start in the last hour of the phone's pairing: once its first
    // turn has ended, the desk's subscription is gone with its pairing.
    let last = 31 * DAY - HOUR;
    let (mut monitor, clock) = started_again(&hub, &service, last);
    monitor.move_clock(&clock, last);
    assert_eq!(subscribed(&hub), Some(vec![phone.0.key_text()]));
    // The session ends after it: a running web monitor tells of that.
    monitor.stopped();
    ended(&hub);
    assert_eq!(
        service.received().len(),
        received + 2,
        "each was warned once"
    );
}

/// WPUSH-08 (N12; THR-05): a browser that is paired is told to every
/// browser that has notifications on, in fixed words that name nobody,
/// and never to itself.
#[test]
fn wpush_08_a_completed_pairing_is_told_to_the_other_browsers() {
    if archive() {
        return;
    }
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let amber = "Amber-heron-11";
    // `pairs` holds that each pairing is told to every browser before it.
    let mut scene = Scene::staged(&[amber], &["phone", "tablet"]);
    // One that has notifications off is told nothing.
    let id = scene.device("tablet").browser.browser_id();
    printed(&web(&scene.hub, &["edit", "--notifications", "off", &id]));
    scene.told_that("tablet", (false, false));
    let quiet = scene.devices.remove(1);
    let late = pair(&scene.hub, &scene.web, "late");
    let told = scene.sent(&["phone"], ("climon2", PAIRED));
    // It opens the web view, and stands for no session.
    let address = scene.device("phone").browser.origin();
    let tag = told["tag"].as_str().expect("a tag");
    assert_eq!(told["navigate"], format!("{address}/#notification={tag}"));
    assert_ne!(tag, "0");
    // The new browser has none on, and is sent the test alone when it has.
    scene.devices.push(Device {
        name: "late".to_owned(),
        view: View::open(&late, &hidden()),
        at: Subscription::new("late"),
        browser: late,
    });
    scene.turns_on("late");
    drop(quiet);
    scene.ends();
}

/// Writes the subscriptions of the package's home, owner-only, as browsers
/// that turned notifications on have them written: each of `subscribed`
/// is a paired browser's record and its subscription.
fn subscribe(package: &Package, subscribed: &[(&Value, &Subscription)]) {
    let entries: Vec<Value> = subscribed
        .iter()
        .map(|(browser, subscription)| {
            json!({
                "browser": browser["key"],
                "address": browser["address"],
                "endpoint": subscription.endpoint(),
                "key": subscription.p256dh(),
                "secret": subscription.auth(),
                "hide_names": false,
            })
        })
        .collect();
    let file = json!({ "version": 1, "subscriptions": entries });
    let path = web_folder(package).join("subscriptions.json");
    private_file(&path, &file.to_string());
}

/// WPUSH-07 (N24): one browser is paired at a public address and at
/// `localhost`, with notifications on at both. A web monitor that is not
/// served at the public address tells the browser of an event at
/// `localhost` alone. The other subscription stays, as its pairing does,
/// and nothing is kept for it: once the public address is served again it
/// is told of what happens then, in another session, and of nothing
/// earlier.
#[test]
fn wpush_07_a_browser_whose_address_is_not_served_is_sent_nothing_now_or_later() {
    if archive() {
        return;
    }
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    for (file, title) in [("job", "Build-quokka-41"), ("next", "Deploy-walrus-33")] {
        blanket::web::session_text(title);
        steered(&package, file, title, &[]);
    }
    let transport = Transport::open("web.climon2.example", Headers::UNCHANGED);
    let public = transport.address();
    let listed = listing(std::slice::from_ref(&public));
    let (monitor, _clock) = stopped_clock(&package, &format!("{listed}\n{LISTED}"));
    let port = monitor.port();
    transport.forward_to(monitor.addresses()[0]);
    let there = Browser::open_public(transport.door(), &transport.host());
    pair_at(&package, &there, "phone", &public);
    let here = there.carried_to_local(monitor.addresses()[0]);
    pair_at(&package, &here, "phone at localhost", &here.origin());
    monitor.stopped();
    let browsers = paired(&package);
    let (public_one, local_one) = (Subscription::new("public"), Subscription::new("local"));
    subscribe(
        &package,
        &[(&browsers[0], &public_one), (&browsers[1], &local_one)],
    );
    let settings = package.isolation.climon2_home().join("config.toml");
    let service = PushService::start();

    // Served at `localhost` alone.
    fs::write(&settings, config(port, LISTED)).unwrap();
    let (monitor, _clock) = started_again(&package, &service, 0);
    steer(&package, "job", "blocked");
    let received = service.awaited(1);
    let attention = ("Build-quokka-41".to_owned(), ATTENTION.to_owned());
    assert_eq!(said(&received[0], &local_one), Some(attention));
    // The session ends, so that a later web monitor finds nothing of it
    // to tell anew.
    steer(&package, "job", "succeed");
    let received = service.awaited(2);
    let outcome = ("Build-quokka-41".to_owned(), "Succeeded".to_owned());
    assert_eq!(said(&received[1], &local_one), Some(outcome));
    assert_eq!(subscriptions(&package).map(|all| all.len()), Some(2));
    assert_eq!(paired(&package).len(), 2, "its pairing stays");
    monitor.check_contacts();
    monitor.stopped();
    assert_eq!(service.received().len(), 2);

    // Served at the public address again.
    fs::write(&settings, config(port, &format!("{listed}\n{LISTED}"))).unwrap();
    let (monitor, _clock) = started_again(&package, &service, 0);
    steer(&package, "next", "blocked");
    let received = service.awaited(4);
    assert_eq!(received.len(), 4, "nothing was kept for later");
    let next = ("Deploy-walrus-33".to_owned(), ATTENTION.to_owned());
    let to_public = received[2..]
        .iter()
        .filter_map(|one| said(one, &public_one));
    assert_eq!(to_public.collect::<Vec<_>>(), std::slice::from_ref(&next));
    let to_local = received[2..].iter().filter_map(|one| said(one, &local_one));
    assert_eq!(to_local.collect::<Vec<_>>(), [next]);
    monitor.check_contacts();
    monitor.stopped();
    assert_eq!(service.received().len(), 4);
    ended(&package);
}

/// WPUSH-06 (N21; owner, 2026-12-25), on the test's clock: the test
/// notification answers a user who turned notifications on, and nothing
/// else. A page that makes its subscription again by itself, for one that
/// its push service ended, hands it on as a renewal: the web monitor keeps
/// it, tells the browser of the next event at it, and sends no test
/// notification. A user who turns notifications on where the subscription
/// ended gets the test notification as ever.
#[test]
fn wpush_06_a_renewal_gets_no_test_notification_and_a_press_does() {
    if archive() {
        return;
    }
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let titles = ["Amber-heron-11", "Beryl-otter-22", "Coral-finch-33"];
    let [amber, beryl, coral] = titles;
    // The pairing turns them on as a press does: the test notification.
    let mut scene = Scene::staged(&titles, &["phone"]);

    // Gone, and made again by the page.
    scene.service.answer_with(410);
    scene.raises(amber);
    scene.sent(&["phone"], (amber, ATTENTION));
    scene.told_that("phone", (false, true));
    scene.service.answer_with(201);
    scene.device("phone").at = Subscription::new("phone-renewed");
    scene.renews("phone");
    scene.told_that("phone", (true, false));
    let renewed = scene.device("phone").at.path().to_owned();
    assert!(scene.kept().contains(&renewed));
    // The next thing that is sent is the next event, at the new address.
    scene.raises(beryl);
    scene.sent(&["phone"], (beryl, ATTENTION));

    // Gone again, and this time the user turns them on.
    scene.service.answer_with(410);
    scene.raises(coral);
    scene.sent(&["phone"], (coral, ATTENTION));
    scene.told_that("phone", (false, true));
    scene.service.answer_with(201);
    scene.device("phone").at = Subscription::new("phone-pressed");
    scene.turns_on("phone");
    scene.told_that("phone", (true, false));
    scene.ends();
}
