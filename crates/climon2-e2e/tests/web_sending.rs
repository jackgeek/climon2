//! #1422 (spec #1300): how many notifications one browser is sent, and what
//! becomes of one that a push service does not take, at the Web layer: the
//! packaged web monitor beside real sessions, browser stand-ins, and the push
//! service stand-in, which receives what the web monitor sends and opens it
//! with its own code. The scenarios are WPUSH-05 and WPUSH-06 of the web
//! monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows, from resolution #927 (item 32), resolution #1134
//! (items 33 to 36), resolution #1132 (item 11) and the web view protocol's
//! pages, never taken from the code under test.
//!
//! Every period is on the web monitor's clock, which the test moves: nothing
//! here waits for time to pass. That a browser was sent nothing is shown by
//! what it is sent next: one browser's notifications are sent one after the
//! other, and the test notification is never held back.
//!
//! A release archive sends to real push services alone and has no clock that
//! a test moves, so these scenarios do not run against one.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    blanket,
    browser_pairing::Browser,
    give_up,
    push_service::{PushService, Subscription},
    web::{WebClock, WebMonitor},
};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use std::fs;
use support::{
    Package,
    library::archive,
    looks::{View, hidden},
    push::{LISTED, steer, steered, told_of, turn_on},
    remote::linked,
    web::pair,
};

/// More than this may not pass at once: a web view that says nothing for 15
/// seconds counts as lost.
const STEP: u64 = 5_000;
const ATTENTION: &str = "Needs attention";
const MORE: &str = "More events occurred. Open climon2";

/// A paired browser with notifications on, whose web view cannot be seen.
struct Device {
    name: String,
    browser: Browser,
    view: View,
    at: Subscription,
}

/// A web monitor with sessions, the paired browsers `devices`, and the push
/// service stand-in.
struct Scene {
    devices: Vec<Device>,
    web: WebMonitor,
    clock: WebClock,
    /// What the clock reads.
    now: u64,
    service: PushService,
    /// How many requests of the stand-in, and how many records of sends,
    /// were looked at.
    received: usize,
    recorded: usize,
    /// The last to go: it waits for what runs in it.
    hub: Package,
}

impl Scene {
    fn new(titles: &[&str], names: &[&str]) -> Self {
        Self::on(Package::new(), titles, names)
    }

    /// On `hub`'s machine, with a session for each of `titles`.
    fn on(hub: Package, titles: &[&str], names: &[&str]) -> Self {
        for title in titles {
            blanket::web::session_text(title);
            steered(&hub, title, title, &[]);
        }
        let service = PushService::start();
        let (web, clock) = told_of(&hub, &service, LISTED);
        let mut scene = Self {
            devices: Vec::new(),
            web,
            clock,
            now: 0,
            service,
            received: 0,
            recorded: 0,
            hub,
        };
        for name in names {
            scene.pairs(name);
        }
        for title in titles {
            scene.devices[0].view.sees(title, "running");
        }
        scene
    }

    /// Pairs a browser that turns its notifications on, which it is told of
    /// at once.
    fn pairs(&mut self, name: &str) {
        let browser = pair(&self.hub, &self.web, name);
        self.devices.push(Device {
            name: name.to_owned(),
            view: View::open(&browser, &hidden()),
            at: Subscription::new(name),
            browser,
        });
        self.turns_on(name);
    }

    fn device(&mut self, name: &str) -> &mut Device {
        let mut devices = self.devices.iter_mut();
        devices.find(|device| device.name == name).unwrap()
    }

    /// The browser `name` turns its notifications on, again if they are, and
    /// the test notification is the next thing that is sent: so everything
    /// that was sent to it by now is what was looked at.
    fn turns_on(&mut self, name: &str) {
        self.asks_for_on(name);
        self.sent(&[name], ("climon2", "Notifications are on"));
    }

    fn asks_for_on(&mut self, name: &str) {
        let device = self.device(name);
        device.view.settles();
        let at = &device.at;
        device.view.asks(|id| turn_on(id, at));
    }

    /// The next requests are a notification for each browser of `names`, in
    /// any order, that says `title` and `body`. The first of them, whole.
    fn sent(&mut self, names: &[&str], (title, body): (&str, &str)) -> Value {
        let from = self.received;
        self.received += names.len();
        let received = self.service.awaited(self.received);
        let mut to = Vec::new();
        let mut said = Value::Null;
        for request in &received[from..self.received] {
            let opened = self.devices.iter().find_map(|device| {
                let opened = device.at.open(&request.body).ok()?;
                Some((device.name.as_str(), opened))
            });
            let (name, opened) = opened.expect("one of the browsers opens it");
            let payload: Value = serde_json::from_slice(&opened.clear).unwrap();
            let shown = payload["notification"].clone();
            assert_eq!(
                (shown["title"].as_str(), shown["body"].as_str()),
                (Some(title), Some(body)),
                "to {name}"
            );
            assert_eq!(shown.as_object().unwrap().len(), 4);
            to.push(name);
            said = shown;
        }
        to.sort_unstable();
        assert_eq!(to, names);
        said
    }

    /// The next records of sends, `count` of them: what each says from its
    /// kind on.
    fn records(&mut self, count: usize) -> Vec<String> {
        let from = self.recorded;
        self.recorded += count;
        let web = &self.web;
        let records = give_up::wait_for("the records of the sends", || {
            let log = web.log();
            let sends = log
                .lines()
                .filter(|line| line.contains("notification sent") || line.contains("not sent"));
            let kinds = sends.map(|line| line[line.find("kind=").unwrap()..].to_owned());
            let records: Vec<String> = kinds.collect();
            (records.len() >= from + count).then_some(records)
        });
        records[from..from + count].to_vec()
    }

    /// The next record is of a send of `kind` about `session` and says
    /// `result`.
    fn records_one(&mut self, kind: &str, session: &str, result: &str) {
        let expected = format!("kind=\"{kind}\" session=\"{session}\" result=\"{result}");
        assert_eq!(self.records(1), [expected]);
    }

    /// `millis` pass on the web monitor's clock, and its library has done all
    /// that is due by then.
    fn passes(&mut self, millis: u64) {
        let until = self.now + millis;
        while self.now < until {
            self.now = until.min(self.now + STEP);
            self.web.move_clock(&self.clock, self.now);
            self.devices
                .iter_mut()
                .for_each(|device| device.view.settles());
        }
    }

    /// The session `title` does `what`, and the first browser sees that it is
    /// `state`. Its session reference.
    fn does(&mut self, title: &str, what: &str, state: &str) -> String {
        steer(&self.hub, title, what);
        self.devices[0].view.sees(title, state)
    }

    fn raises(&mut self, title: &str) -> String {
        self.does(title, "blocked", "needs_attention")
    }

    /// The user of the browser `name` looks at `session`, and then no more.
    fn views(&mut self, name: &str, session: &str) {
        let view = &mut self.device(name).view;
        view.presents(&json!({}));
        view.ids += 1;
        assert_eq!(view.page.selects(view.ids, session), Value::Null);
        view.page
            .until("its picture", |page| page.show["session"] == session);
        view.page.acks();
        view.page.until("that it was seen", |page| {
            page.listed[session]["state"] == "acknowledged"
        });
        view.settles();
        view.presents(&hidden());
    }

    /// The browser `name` is told that its notifications are on or not, and
    /// whether the push service ended them.
    fn told_that(&mut self, name: &str, (on, ended): (bool, bool)) {
        let device = self.device(name);
        let id = device.browser.browser_id();
        device.view.page.until("how they stand", |page| {
            page.texts.iter().rev().find_map(|text| {
                let message: Value = serde_json::from_str(text).ok()?;
                let rows = message["browsers"].as_array()?;
                let own = rows.iter().find(|row| row["id"] == id.as_str())?;
                Some(own["notifications"] == on && own["notifications_ended"] == ended)
            }) == Some(true)
        });
    }

    /// The file of subscriptions, as text.
    fn kept(&self) -> String {
        let web = self.hub.isolation.climon2_home().join("web");
        fs::read_to_string(web.join("subscriptions.json")).unwrap()
    }

    /// Nothing was sent that was not looked at.
    fn ends(self) {
        self.web.check_contacts();
        // The sessions end once nobody can be told of it.
        assert_eq!(self.web.stop(Signal::SIGTERM).status.code(), Some(143));
        fs::write(self.hub.isolation.home().join("finish"), "").unwrap();
        assert_eq!(self.service.received().len(), self.received);
    }
}

/// WPUSH-05 (M33-35), on the test's clock. Of the events of one minute a
/// browser is sent five, then one notification that says more occurred and
/// stands for no session, and then none, until the first of them is a minute
/// old, to the millisecond. A browser that is paired meanwhile has a count of
/// its own, and the test notification is sent whatever was sent before it.
/// Within its count a browser is sent every outcome. A web view of the
/// browser that comes in front starts its count again.
#[test]
fn wpush_05_five_notifications_a_minute_then_one_that_says_more_occurred() {
    if archive() {
        return;
    }
    let titles = [
        "Amber-heron-11",
        "Beryl-otter-22",
        "Coral-finch-33",
        "Dune-badger-44",
        "Ember-lynx-55",
        "Fjord-raven-66",
        "Garnet-hare-77",
        "Hazel-stoat-88",
    ];
    let [amber, beryl, coral, dune, ember, fjord, garnet, hazel] = titles;
    let mut scene = Scene::new(&titles, &["phone"]);
    for title in [amber, beryl, coral, dune, ember] {
        scene.raises(title);
        scene.sent(&["phone"], (title, ATTENTION));
    }
    scene.raises(fjord);
    let more = scene.sent(&["phone"], ("climon2", MORE));
    // 0 stands for no session, so a tap goes to the sessions list, and the
    // next such notification replaces this one.
    assert_eq!(more["tag"], "0");
    let address = scene.device("phone").browser.origin();
    assert_eq!(more["navigate"], format!("{address}/#notification=0"));
    scene.raises(garnet);
    scene.does(amber, "fail", "failed_exit");
    scene.turns_on("phone");

    // Another browser meanwhile.
    scene.pairs("tablet");
    scene.raises(hazel);
    scene.sent(&["tablet"], (hazel, ATTENTION));
    scene.passes(59_999);
    scene.does(beryl, "succeed", "succeeded");
    scene.sent(&["tablet"], (beryl, "Succeeded"));
    scene.turns_on("phone");
    scene.passes(1);
    scene.does(coral, "succeed", "succeeded");
    scene.sent(&["phone", "tablet"], (coral, "Succeeded"));

    // The phone was told that these need attention, and their outcomes are
    // sent though nobody viewed them since.
    scene.does(dune, "fail", "failed_exit");
    scene.sent(&["phone", "tablet"], (dune, "Failed"));
    scene.does(ember, "succeed", "succeeded");
    scene.sent(&["phone", "tablet"], (ember, "Succeeded"));

    // The phone has been sent three of its five, and its web view comes in
    // front: it can be sent five more.
    for device in ["phone", "tablet"] {
        let view = &mut scene.device(device).view;
        view.presents(&json!({}));
        view.presents(&hidden());
    }
    for title in [fjord, garnet, hazel] {
        scene.does(title, "fail", "failed_exit");
        scene.sent(&["phone", "tablet"], (title, "Failed"));
    }
    scene.turns_on("phone");
    scene.ends();
}

/// WPUSH-05 (M34): a session of another machine needs attention, and its link
/// is lost and comes back. That it still needs attention is not told again,
/// until its user has viewed it, in the web view of any browser: then the next
/// time is told to every browser. Its outcome is told though nobody viewed it
/// since.
#[test]
fn wpush_05_attention_is_not_repeated_until_the_session_was_viewed() {
    if archive() {
        return;
    }
    let title = "Deploy-walrus-33";
    blanket::web::session_text(title);
    let (hub, mut relay) = linked(&["laptop"]);
    steered(&relay.package, "remote", title, &[]);
    let mut scene = Scene::on(hub, &[], &["phone", "tablet"]);
    let both = ["phone", "tablet"];
    let label = format!("laptop: {title}");
    scene.devices[0].view.sees(title, "running");
    steer(&relay.package, "remote", "blocked");
    scene.sent(&both, (&label, ATTENTION));
    let session = scene.devices[0].view.sees(title, "needs_attention");
    relay.kill();
    scene.devices[0].view.sees(title, "link_lost");
    relay.start_again();
    scene.devices[0].view.sees(title, "needs_attention");
    scene.turns_on("phone");
    scene.turns_on("tablet");

    scene.views("tablet", &session);
    steer(&relay.package, "remote", "error");
    scene.sent(&both, (&label, ATTENTION));
    steer(&relay.package, "remote", "fail");
    scene.sent(&both, (&label, "Failed"));
    scene.turns_on("phone");
    scene.turns_on("tablet");
    scene.ends();
    fs::write(relay.package.isolation.home().join("finish"), "").unwrap();
}

/// WPUSH-06 (N32, M36; D11), on the test's clock. A send that cannot reach
/// the push service, or that it asks to wait with, is tried again 5 seconds
/// after it failed and 30 seconds after the second failed, to the
/// millisecond, and no more; it is not tried again once its session was
/// viewed. One that gets no answer is given up after 10 seconds, and one that
/// is refused is over: neither is tried again. A subscription that the push
/// service says is gone is deleted, and nothing more is sent to it. Its
/// browser is told, and is told of events again once it subscribes again.
#[test]
fn wpush_06_a_send_is_tried_again_only_when_the_push_service_is_out_of_reach_or_asks_to_wait() {
    if archive() {
        return;
    }
    let titles = [
        "Amber-heron-11",
        "Beryl-otter-22",
        "Coral-finch-33",
        "Dune-badger-44",
        "Ember-lynx-55",
        "Fjord-raven-66",
    ];
    let [amber, beryl, coral, dune, ember, fjord] = titles;
    let mut scene = Scene::new(&titles, &["phone"]);
    let tested = "kind=\"test\" result=\"accepted\"";
    assert_eq!(scene.records(1), [tested]);

    // Out of reach. Between the tries it takes a test notification, before
    // which the next try would have come.
    scene.service.hang_up(true);
    let session = scene.raises(amber);
    scene.records_one("attention", &session, "unreachable\" again_ms=5000");
    scene.service.hang_up(false);
    scene.passes(4_999);
    scene.turns_on("phone");
    assert_eq!(scene.records(1), [tested]);
    scene.service.answer_with(429);
    scene.passes(1);
    scene.sent(&["phone"], (amber, ATTENTION));
    scene.records_one("attention", &session, "asked to wait\" again_ms=30000");
    scene.service.answer_with(201);
    scene.passes(29_999);
    scene.turns_on("phone");
    assert_eq!(scene.records(1), [tested]);
    scene.service.answer_with(503);
    scene.passes(1);
    scene.sent(&["phone"], (amber, ATTENTION));
    scene.records_one("attention", &session, "asked to wait\"");
    scene.service.answer_with(201);
    scene.passes(60_000);
    scene.turns_on("phone");
    assert_eq!(scene.records(1), [tested]);

    // Viewed before the next try.
    scene.service.answer_with(429);
    let session = scene.raises(beryl);
    scene.sent(&["phone"], (beryl, ATTENTION));
    scene.records_one("attention", &session, "asked to wait\" again_ms=5000");
    scene.service.answer_with(201);
    scene.views("phone", &session);
    scene.passes(35_000);
    scene.turns_on("phone");
    assert_eq!(scene.records(1), [tested]);

    // No answer, and one that refuses.
    scene.service.hold(None);
    let session = scene.raises(coral);
    scene.sent(&["phone"], (coral, ATTENTION));
    scene.passes(9_999);
    assert!(!scene.web.log().contains("too slow"));
    scene.passes(1);
    scene.records_one("attention", &session, "too slow\"");
    scene.service.hold_none();
    scene.service.answer_with(403);
    let session = scene.raises(dune);
    scene.sent(&["phone"], (dune, ATTENTION));
    scene.records_one("attention", &session, "refused\"");
    scene.service.answer_with(201);
    scene.passes(35_000);
    scene.turns_on("phone");
    assert_eq!(scene.records(1), [tested]);

    // Gone.
    scene.told_that("phone", (true, false));
    let path = scene.device("phone").at.path().to_owned();
    assert!(scene.kept().contains(&path));
    scene.service.answer_with(410);
    let session = scene.raises(ember);
    scene.sent(&["phone"], (ember, ATTENTION));
    scene.records_one("attention", &session, "gone\"");
    scene.told_that("phone", (false, true));
    let device = scene.device("phone");
    let (key, secret) = (device.at.p256dh(), device.at.auth());
    for secret in [path, key, secret] {
        assert!(!scene.kept().contains(&secret));
    }
    scene.service.answer_with(201);
    scene.does(ember, "fail", "failed_exit");
    scene.device("phone").at = Subscription::new("phone-again");
    scene.turns_on("phone");
    scene.told_that("phone", (true, false));
    scene.raises(fjord);
    scene.sent(&["phone"], (fjord, ATTENTION));
    scene.ends();
}

/// WPUSH-06 (M36): with ten sends waiting at most four are under way at once,
/// and each that ends lets the next one go. A push service that does not
/// answer one browser keeps no other from being told, and what that browser
/// is told next waits for it alone.
#[test]
fn wpush_06_at_most_four_sends_run_at_once_and_one_that_hangs_holds_up_no_other_browser() {
    if archive() {
        return;
    }
    let (amber, beryl, coral) = ("Amber-heron-11", "Beryl-otter-22", "Coral-finch-33");
    let names = [
        "device-0", "device-1", "device-2", "device-3", "device-4", "device-5", "device-6",
        "device-7", "device-8", "device-9",
    ];
    let mut scene = Scene::new(&[amber, beryl, coral], &names);
    assert_eq!(scene.records(10).len(), 10);
    assert_eq!(scene.service.most_at_once(), 1);

    scene.service.hold(None);
    scene.raises(amber);
    for answered in 4..10 {
        let received = scene.service.awaited(scene.received + answered);
        assert_eq!(received.len(), scene.received + answered);
        scene.service.let_go();
    }
    scene.sent(&names, (amber, ATTENTION));
    scene.service.hold_none();
    assert_eq!(scene.records(10).len(), 10);
    assert_eq!(scene.service.most_at_once(), 4);

    let slow = scene.device("device-0").at.path().to_owned();
    scene.service.hold(Some(&slow));
    scene.raises(beryl);
    scene.sent(&names, (beryl, ATTENTION));
    scene.raises(coral);
    scene.sent(&names[1..], (coral, ATTENTION));
    scene.service.hold_none();
    scene.sent(&names[..1], (coral, ATTENTION));
    scene.ends();
}
