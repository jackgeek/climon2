//! A web monitor beside real sessions, paired browsers that have
//! notifications on, and the push service stand-in, for the scenarios of
//! notifications at the Web layer (spec #1300). Every period is on the web
//! monitor's clock, which the test moves. That a browser was sent nothing
//! is shown by what it is sent next: one browser's notifications are sent
//! one after the other, and the test notification is never held back.
use super::{
    Package,
    looks::{View, hidden},
    push::{LISTED, renew, steer, steered, told_of, turn_on},
    web::pair,
};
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

/// What a notification says of a pairing.
pub const PAIRED: &str = "A browser was paired";

/// More than this may not pass at once: a web view that says nothing for 15
/// seconds counts as lost.
const STEP: u64 = 5_000;

/// A paired browser with notifications on, whose web view cannot be seen.
pub struct Device {
    pub name: String,
    pub browser: Browser,
    pub view: View,
    pub at: Subscription,
}

/// A web monitor with sessions, the paired browsers `devices`, and the push
/// service stand-in.
pub struct Scene {
    pub devices: Vec<Device>,
    pub web: WebMonitor,
    pub clock: WebClock,
    /// What the clock reads.
    pub now: u64,
    pub service: PushService,
    /// How many requests of the stand-in, and how many records of sends,
    /// were looked at.
    pub received: usize,
    pub recorded: usize,
    /// The last to go: it waits for what runs in it.
    pub hub: Package,
}

impl Scene {
    pub fn staged(titles: &[&str], names: &[&str]) -> Self {
        Self::staged_on(Package::new(), titles, names)
    }

    /// On `hub`'s machine, with a session for each of `titles`.
    pub fn staged_on(hub: Package, titles: &[&str], names: &[&str]) -> Self {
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
    /// at once. Every browser that was paired before is told of the pairing
    /// first: each of them has notifications on.
    pub fn pairs(&mut self, name: &str) {
        let browser = pair(&self.hub, &self.web, name);
        // A pairing is told to every browser that has notifications on.
        let others: Vec<String> = self.devices.iter().map(|one| one.name.clone()).collect();
        let mut others: Vec<&str> = others.iter().map(String::as_str).collect();
        others.sort_unstable();
        if !others.is_empty() {
            self.sent(&others, ("climon2", PAIRED));
        }
        self.devices.push(Device {
            name: name.to_owned(),
            view: View::open(&browser, &hidden()),
            at: Subscription::new(name),
            browser,
        });
        self.turns_on(name);
    }

    pub fn device(&mut self, name: &str) -> &mut Device {
        let mut devices = self.devices.iter_mut();
        devices.find(|device| device.name == name).unwrap()
    }

    /// The browser `name` turns its notifications on, again if they are, and
    /// the test notification is the next thing that is sent: so everything
    /// that was sent to it by now is what was looked at.
    pub fn turns_on(&mut self, name: &str) {
        self.asks_for_on(name);
        self.sent(&[name], ("climon2", "Notifications are on"));
    }

    pub fn asks_for_on(&mut self, name: &str) {
        let device = self.device(name);
        device.view.settles();
        let at = &device.at;
        device.view.asks(|id| turn_on(id, at));
    }

    /// The browser `name` hands on a subscription that its page made again
    /// by itself. Nothing is sent for it.
    pub fn renews(&mut self, name: &str) {
        let device = self.device(name);
        device.view.settles();
        let at = &device.at;
        device.view.asks(|id| renew(id, at));
    }

    /// The next requests are a notification for each browser of `names`, in
    /// any order, that says `title` and `body`. The first of them, whole.
    pub fn sent(&mut self, names: &[&str], (title, body): (&str, &str)) -> Value {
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
    pub fn records(&mut self, count: usize) -> Vec<String> {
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
    pub fn records_one(&mut self, kind: &str, session: &str, result: &str) {
        let expected = format!("kind=\"{kind}\" session=\"{session}\" result=\"{result}");
        assert_eq!(self.records(1), [expected]);
    }

    /// `millis` pass on the web monitor's clock, and its library has done all
    /// that is due by then.
    pub fn passes(&mut self, millis: u64) {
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
    pub fn does(&mut self, title: &str, what: &str, state: &str) -> String {
        steer(&self.hub, title, what);
        self.devices[0].view.sees(title, state)
    }

    pub fn raises(&mut self, title: &str) -> String {
        self.does(title, "blocked", "needs_attention")
    }

    /// The user of the browser `name` looks at `session`, and then no more.
    pub fn views(&mut self, name: &str, session: &str) {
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
    pub fn told_that(&mut self, name: &str, (on, ended): (bool, bool)) {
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
    pub fn kept(&self) -> String {
        let web = self.hub.isolation.climon2_home().join("web");
        fs::read_to_string(web.join("subscriptions.json")).unwrap()
    }

    /// Nothing was sent that was not looked at.
    pub fn ends(self) {
        self.web.check_contacts();
        // The sessions end once nobody can be told of it.
        assert_eq!(self.web.stop(Signal::SIGTERM).status.code(), Some(143));
        fs::write(self.hub.isolation.home().join("finish"), "").unwrap();
        assert_eq!(self.service.received().len(), self.received);
    }
}
