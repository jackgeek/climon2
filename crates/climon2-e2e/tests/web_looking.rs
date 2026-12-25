//! #1421 (spec #1300): a notification is sent only when nobody is looking,
//! at the Web layer: the packaged web monitor beside real sessions, browser
//! stand-ins, and the push service stand-in, which receives what the web
//! monitor sends and opens it with its own code. The scenario is WPUSH-04
//! of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from that row, from resolution #927 (items 16 to 20) and from the
//! web view protocol's pages of `report`, `toast_dismissed` and `selection`,
//! never taken from the code under test.
//!
//! The time a notification is held is the web monitor's clock, which the
//! test moves: nothing here waits for time to pass. That nothing was sent is
//! shown by what is sent next: the web monitor sends in one order, so what
//! had been sent before would have been received before.
//!
//! A release archive sends to real push services alone and has no clock that
//! a test moves, so these scenarios do not run against one.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    Terminal, blanket,
    browser_pairing::Browser,
    push_service::{PushService, Subscription},
    web::{WebClock, WebMonitor},
};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use std::fs;
use support::{
    Package, detach,
    library::archive,
    push::{LISTED, steer, steered, told_of, turn_on},
    view::{Page, settled},
    web::pair,
};

const SIZE: (u16, u16) = (80, 24);
/// More than this may not pass at once: a web view that says nothing for 15
/// seconds counts as lost.
const STEP: u64 = 5_000;

/// The report of a page that cannot be seen, beside what it always says.
fn hidden() -> Value {
    json!({ "visible": false, "focused": false })
}

/// A web view and the number of its last request.
struct View {
    page: Page,
    ids: u64,
}

impl View {
    /// A web view of `browser` that reports itself as usual but for `but`,
    /// once the web monitor's library knows it.
    fn open(browser: &Browser, but: &Value) -> Self {
        let mut page = Page::open(browser, SIZE.0, SIZE.1);
        page.presents(SIZE.0, SIZE.1, but);
        let mut view = Self { page, ids: 0 };
        view.settles();
        view
    }

    fn settles(&mut self) {
        settled(&mut self.page, &mut self.ids);
    }

    fn presents(&mut self, but: &Value) {
        self.page.presents(SIZE.0, SIZE.1, but);
        self.settles();
    }

    /// Makes the request that `request` gives for its number.
    fn asks(&mut self, request: impl FnOnce(u64) -> Value) {
        self.ids += 1;
        let request = request(self.ids);
        self.page.view.say(&request.to_string());
        assert_eq!(self.page.result(self.ids), Value::Null);
    }

    /// The session reference of the session that shows `title`, once its
    /// state is `state`. What the web monitor made of that change for
    /// notifications is made by then.
    fn sees(&mut self, title: &str, state: &str) -> String {
        let row = |page: &Page| {
            let mut rows = page.listed.iter();
            let found = rows.find(|(_, row)| row["title"] == title && row["state"] == state);
            found.map(|(session, _)| session.clone())
        };
        self.page.until(title, |page| row(page).is_some());
        row(&self.page).unwrap()
    }

    /// Dismisses the toast of `kind` that says `title`, once it shows.
    fn dismisses(&mut self, title: &str, kind: &str) {
        self.page.until("the toast", |page| {
            page.toast["text"] == title && page.toast["kind"] == kind
        });
        self.page.answers_toast("toast_dismissed");
        self.settles();
    }
}

/// A web monitor with three paired browsers. The `desk` and the `phone` have
/// notifications on. The phone has no web view. The tablet's cannot be seen,
/// and it turns its notifications on and off to show what was sent by then.
struct Scene {
    desk: View,
    tablet: View,
    desk_browser: Browser,
    at_desk: Subscription,
    at_phone: Subscription,
    at_tablet: Subscription,
    web: WebMonitor,
    clock: WebClock,
    /// What the clock reads.
    now: u64,
    service: PushService,
    /// How many requests the push service stand-in has received.
    received: usize,
    /// The last to go: it waits for what runs in it.
    hub: Package,
}

impl Scene {
    /// With the sessions `titles`, `rest` in `config.toml`, and the desk's
    /// web view hidden.
    fn new(titles: &[&str], rest: &str) -> Self {
        let hub = Package::new();
        for title in titles {
            blanket::web::session_text(title);
            steered(&hub, title, title, &[]);
        }
        let service = PushService::start();
        let (web, clock) = told_of(&hub, &service, &format!("{LISTED}\n{rest}"));
        let [desk_browser, phone, tablet] =
            ["desk", "phone", "tablet"].map(|name| pair(&hub, &web, name));
        let mut desk = View::open(&desk_browser, &hidden());
        let (at_desk, at_phone) = (Subscription::new("desk"), Subscription::new("phone"));
        desk.asks(|id| turn_on(id, &at_desk));
        let mut of_the_phone = View::open(&phone, &hidden());
        of_the_phone.asks(|id| turn_on(id, &at_phone));
        drop(of_the_phone);
        for title in titles {
            desk.sees(title, "running");
        }
        let mut scene = Self {
            hub,
            service,
            web,
            clock,
            now: 0,
            desk_browser,
            desk,
            at_desk,
            at_phone,
            tablet: View::open(&tablet, &hidden()),
            at_tablet: Subscription::new("tablet"),
            received: 0,
        };
        let on = ("climon2", "Notifications are on");
        scene.is_sent("desk", on);
        scene.is_sent("phone", on);
        scene
    }

    /// The next request is a notification for `browser` that says `title`
    /// and `body`.
    fn is_sent(&mut self, browser: &str, (title, body): (&str, &str)) {
        self.received += 1;
        let received = self.service.awaited(self.received);
        let request = &received[self.received - 1];
        let to = [&self.at_desk, &self.at_phone, &self.at_tablet];
        let names = ["desk", "phone", "tablet"];
        let opened: Vec<_> = names
            .into_iter()
            .zip(to)
            .filter_map(|(name, to)| to.open(&request.body).ok().map(|opened| (name, opened)))
            .collect();
        assert_eq!(opened.len(), 1);
        let said: Value = serde_json::from_slice(&opened[0].1.clear).unwrap();
        let said = &said["notification"];
        let sent = (opened[0].0, said["title"].as_str(), said["body"].as_str());
        assert_eq!(sent, (browser, Some(title), Some(body)));
    }

    /// Everything that was sent by now is what was looked at: what the
    /// tablet has sent to it now is received next.
    fn nothing_more_is_sent(&mut self) {
        self.desk.settles();
        self.proves_nothing_more();
    }

    /// As [`Self::nothing_more_is_sent`], without the desk's web view.
    fn proves_nothing_more(&mut self) {
        self.tablet.settles();
        let to = &self.at_tablet;
        self.tablet.asks(|id| turn_on(id, to));
        self.is_sent("tablet", ("climon2", "Notifications are on"));
        self.tablet
            .asks(|id| json!({ "type": "notifications_off", "id": id }));
    }

    /// `millis` pass on the web monitor's clock, and its library has done
    /// all that is due by then.
    fn passes(&mut self, millis: u64) {
        let until = self.now + millis;
        while self.now < until {
            self.now = until.min(self.now + STEP);
            self.web.move_clock(&self.clock, self.now);
            self.desk.settles();
            self.tablet.settles();
        }
    }

    /// The session `title` does `what`, and the desk sees that it is
    /// `state`. Its session reference.
    fn does(&mut self, title: &str, what: &str, state: &str) -> String {
        steer(&self.hub, title, what);
        self.desk.sees(title, state)
    }

    /// The session `title` comes to need attention.
    fn raises(&mut self, title: &str) -> String {
        self.does(title, "blocked", "needs_attention")
    }

    fn ends(self) {
        self.web.check_contacts();
        let stopped = self.web.stop(Signal::SIGTERM);
        assert_eq!(stopped.status.code(), Some(143), "{stopped:?}");
        // Only now: a session that ends while the web monitor leaves it
        // does not confirm that.
        fs::write(self.hub.isolation.home().join("finish"), "").unwrap();
    }
}

/// WPUSH-04 (N16-20), on the test's clock, with the hold as it is without a
/// setting. With no web view in front every browser is told at once. A
/// browser with a web view that can be seen is told nothing, and with that
/// one not focused the others are told at once. While it is focused the
/// others are told once 15 seconds have passed, to the millisecond, with
/// nothing else going on. An event whose toast is dismissed meanwhile, whose
/// session is viewed there, or whose session is viewed in a terminal, is
/// told to nobody. Once the connection of the web view in front is lost,
/// what was held is told at once, to that browser too, which had not shown
/// its toast.
#[test]
fn wpush_04_a_notification_is_sent_only_when_nobody_is_looking() {
    if archive() {
        return;
    }
    let [amber, beryl, coral, dune, ember] = [
        "Amber-heron-11",
        "Beryl-otter-22",
        "Coral-finch-33",
        "Dune-badger-44",
        "Ember-lynx-55",
    ];
    let mut scene = Scene::new(&[amber, beryl, coral, dune, ember], "");
    let attention = "Needs attention";

    // None in front.
    scene.raises(amber);
    scene.is_sent("desk", (amber, attention));
    scene.is_sent("phone", (amber, attention));

    // The desk's can be seen, and another window has the focus.
    scene.desk.presents(&json!({ "focused": false }));
    scene.desk.dismisses(amber, "attention");
    scene.raises(beryl);
    scene.is_sent("phone", (beryl, attention));
    scene.nothing_more_is_sent();
    scene.desk.dismisses(beryl, "attention");

    // The desk's is in front, and its user does nothing.
    scene.desk.presents(&json!({}));
    scene.raises(coral);
    scene.nothing_more_is_sent();
    scene.passes(14_999);
    scene.nothing_more_is_sent();
    scene.passes(1);
    scene.is_sent("phone", (coral, attention));
    scene.nothing_more_is_sent();
    scene.desk.dismisses(coral, "attention");

    // Its user dismisses the toast.
    scene.does(coral, "succeed", "succeeded");
    scene.desk.dismisses(coral, "succeeded");
    scene.passes(15_000);
    scene.nothing_more_is_sent();

    // Its user goes to the session and reads how it ended.
    let ended = scene.does(beryl, "fail", "failed_exit");
    scene.nothing_more_is_sent();
    let desk = &mut scene.desk;
    desk.ids += 1;
    assert_eq!(desk.page.selects(desk.ids, &ended), Value::Null);
    desk.page.until("how it ended", |page| {
        page.selection["session"] == ended && page.selection["message"] == "Failed (exit 3)"
    });
    desk.settles();
    scene.passes(15_000);
    scene.nothing_more_is_sent();

    // Its user views the session in a terminal.
    let needs = scene.raises(ember);
    let mut command = scene.hub.command("c2");
    command.args(["attach", &needs]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    scene.desk.sees(ember, "acknowledged");
    scene.passes(15_000);
    scene.nothing_more_is_sent();
    detach(&mut terminal, &needs);

    // The connection of the one in front is lost.
    scene.raises(dune);
    scene.nothing_more_is_sent();
    let again = View::open(&scene.desk_browser, &hidden());
    drop(std::mem::replace(&mut scene.desk, again));
    scene.is_sent("desk", (dune, attention));
    scene.is_sent("phone", (dune, attention));
    scene.nothing_more_is_sent();
    scene.passes(15_000);
    scene.nothing_more_is_sent();
    scene.ends();
}

/// WPUSH-04 (N18), on the test's clock: the hold is what
/// `web.notifications.hold_seconds` says, to the millisecond. With 0 nothing
/// is held, and still a browser whose web view can be seen is told nothing.
#[test]
fn wpush_04_a_notification_is_held_for_as_long_as_the_setting_says() {
    if archive() {
        return;
    }
    let title = "Fjord-raven-66";
    for seconds in [0, 40] {
        let rest = format!("web.notifications.hold_seconds = {seconds}");
        let mut scene = Scene::new(&[title], &rest);
        scene.desk.presents(&json!({}));
        scene.raises(title);
        if seconds > 0 {
            scene.passes(seconds * 1_000 - 1);
            scene.nothing_more_is_sent();
            scene.passes(1);
        }
        scene.is_sent("phone", (title, "Needs attention"));
        scene.nothing_more_is_sent();
        scene.ends();
    }
}
