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
//! shown by what is sent next: what one browser is sent comes one after the
//! other, so what had been sent to it before would have been received before.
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
    Terminal, blanket,
    browser_pairing::Browser,
    push_service::{PushService, Subscription},
    web::{WebClock, WebMonitor},
};
use serde_json::{Value, json};
use support::{
    Package, detach,
    library::archive,
    looks::{View, hidden},
    push::{LISTED, ended, steer, steered, told_of, turn_on},
    web::{c2, pair},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();

/// More than this may not pass at once: a web view that says nothing for 15
/// seconds counts as lost.
const STEP: u64 = 5_000;

/// A web monitor with two paired browsers, the `desk` and the `phone`, which
/// have notifications on. The web view of the phone cannot be seen. Each turns
/// its notifications on again to show what was sent to it by then.
struct Scene {
    desk: View,
    phone: View,
    desk_browser: Browser,
    at_desk: Subscription,
    at_phone: Subscription,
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
        let [desk_browser, phone] = ["desk", "phone"].map(|name| pair(&hub, &web, name));
        let mut desk = View::open(&desk_browser, &hidden());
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
            at_desk: Subscription::new("desk"),
            at_phone: Subscription::new("phone"),
            phone: View::open(&phone, &hidden()),
            received: 0,
        };
        scene.nothing_more_is_sent();
        scene
    }

    /// The next requests are a notification for each browser of `names`, in
    /// any order, that says `title` and `body`.
    fn is_sent(&mut self, names: &[&str], (title, body): (&str, &str)) {
        let from = self.received;
        self.received += names.len();
        let received = self.service.awaited(self.received);
        let to = [("desk", &self.at_desk), ("phone", &self.at_phone)];
        let opened = received[from..self.received].iter().map(|request| {
            let mut opened = to
                .iter()
                .filter_map(|(name, to)| Some((*name, to.open(&request.body).ok()?.clear)));
            let (name, clear) = opened.next().expect("one of the two opens it");
            assert!(opened.next().is_none());
            let said: Value = serde_json::from_slice(&clear).unwrap();
            let said = &said["notification"];
            let sent = (said["title"].as_str(), said["body"].as_str());
            assert_eq!(sent, (Some(title), Some(body)), "to {name}");
            name
        });
        let mut opened: Vec<_> = opened.collect();
        opened.sort_unstable();
        assert_eq!(opened, names);
    }

    /// Everything that was sent by now is what was looked at: what each
    /// browser has sent to it now is received next.
    fn nothing_more_is_sent(&mut self) {
        for (view, at) in [
            (&mut self.desk, &self.at_desk),
            (&mut self.phone, &self.at_phone),
        ] {
            view.settles();
            view.asks(|id| turn_on(id, at));
        }
        self.is_sent(&["desk", "phone"], ("climon2", "Notifications are on"));
    }

    /// `millis` pass on the web monitor's clock, and its library has done
    /// all that is due by then.
    fn passes(&mut self, millis: u64) {
        let until = self.now + millis;
        while self.now < until {
            self.now = until.min(self.now + STEP);
            self.web.move_clock(&self.clock, self.now);
            self.desk.settles();
            self.phone.settles();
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
        self.web.stopped();
        // Only now: a session that ends while the web monitor leaves it
        // does not confirm that.
        ended(&self.hub);
        assert_eq!(self.service.received().len(), self.received);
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
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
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
    scene.is_sent(&["desk", "phone"], (amber, attention));

    // The desk's can be seen, and another window has the focus.
    scene.desk.presents(&json!({ "focused": false }));
    scene.desk.dismisses(amber, "attention");
    scene.raises(beryl);
    scene.is_sent(&["phone"], (beryl, attention));
    scene.nothing_more_is_sent();
    scene.desk.dismisses(beryl, "attention");

    // The desk's is in front, and its user does nothing.
    scene.desk.presents(&json!({}));
    scene.raises(coral);
    scene.nothing_more_is_sent();
    scene.passes(14_999);
    scene.nothing_more_is_sent();
    scene.passes(1);
    scene.is_sent(&["phone"], (coral, attention));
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
    let command = c2(&scene.hub, &["attach", &needs]);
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
    scene.is_sent(&["desk", "phone"], (dune, attention));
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
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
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
        scene.is_sent(&["phone"], (title, "Needs attention"));
        scene.nothing_more_is_sent();
        scene.ends();
    }
}
