//! #1383 (spec #1300): at most 16 web views, and which one gives way, at
//! the Web layer: the packaged web monitor beside a real session and
//! browser stand-ins, with no browser. The scenario is WLIM-01 of the web
//! monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from that row, from resolution #1134 (items 8 to 11 and 38), from
//! ADR 0019 and from the web view protocol's Hello section and close codes,
//! never taken from the code under test.
//!
//! When a web view was last used is the web monitor's clock, which the test
//! moves. A release archive has no such clock, so this does not run against
//! one.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    browser_pairing::Browser,
    browser_signin::{CLOSE, Heard},
    give_up,
    web::{WebClock, WebMonitor},
};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use support::{
    Package,
    library::archive,
    remote::{VIEWED_ELSEWHERE, finish, sessions_until, watched},
    view::{Page, gets},
    web::{pair, stopped_clock},
};

/// The size of the pages, and what a [`watched`] session shows at it.
const SIZE: (u16, u16) = (120, 40);
const AT_SIZE: &str = "SIZE 40 120";

/// The page `number` of `browser`, which connects as `opened` says after it
/// showed `session`.
fn connects(browser: &Browser, opened: &str, number: usize, session: Option<&str>) -> Page {
    let hello = json!({
        "type": "hello", "opened": opened, "page": format!("{number:032x}"),
        "session": session, "notification": null,
        "report": {
            "visible": true, "focused": true, "presence": "viewed",
            "size": { "columns": SIZE.0, "rows": SIZE.1 }, "scrolled": false,
            "highlighted": null,
        },
    });
    Page::with(browser.view_saying(&hello.to_string()))
}

/// Reads whatever `page` was told before the web monitor closed it, and
/// gives the code it was closed with. The connection ends after that.
fn closed(page: &mut Page) -> u16 {
    loop {
        let Heard::Frame(frame) = page.view.hear() else {
            panic!("the connection ended with no close frame");
        };
        if frame.kind == CLOSE {
            let _ = page.view.send(CLOSE, &frame.payload);
            assert_eq!(page.view.hear(), Heard::Ended, "after the close");
            return frame.close_code().expect("a code and no reason");
        }
    }
}

/// `page` says that it cannot be seen.
fn hides(page: &mut Page) {
    page.presents(SIZE.0, SIZE.1, &json!({ "visible": false }));
    page.caught_up();
}

/// The web views of a web monitor whose clock the test moves, by number.
struct Views {
    web: WebMonitor,
    clock: WebClock,
    millis: u64,
    phone: Browser,
    laptop: Browser,
    desk: Browser,
    open: Vec<(usize, Page)>,
}

impl Views {
    /// A millisecond passes.
    fn later(&mut self) {
        self.millis += 1;
        self.web.move_clock(&self.clock, self.millis);
    }

    /// The user opens page `number`, a millisecond later. The first 16 are
    /// of the phone and the laptop in turn. The others are of a browser that
    /// has shown no session, so they go to none.
    fn opens(&mut self, number: usize) {
        self.later();
        let browser = match number {
            16.. => &self.desk,
            _ => [&self.phone, &self.laptop][number % 2],
        };
        let mut page = connects(browser, "user", number, None);
        page.caught_up();
        self.open.push((number, page));
    }

    fn page(&mut self, number: usize) -> &mut Page {
        let mut open = self.open.iter_mut();
        &mut open.find(|(open, _)| *open == number).expect("open").1
    }

    /// Page `number` was closed with 4005, and every other is still told
    /// what it asks for.
    fn displaced(&mut self, number: usize) {
        assert_eq!(closed(self.page(number)), 4005, "page {number}");
        self.open.retain(|(open, _)| *open != number);
        self.all_there();
    }

    fn all_there(&mut self) {
        assert_eq!(self.open.len(), 16);
        for (_, page) in &mut self.open {
            page.caught_up();
        }
    }
}

/// WLIM-01 (M8-11, M38), on the test's clock. Sixteen web views of two
/// paired browsers are open. Each that the user opens beyond that displaces
/// one: those that are not visible first, and of either kind the one used
/// longest ago. It is closed with 4005. The session of one that held it goes
/// at once to the web view that held it before, or is given up at once, with
/// no time passing. A page that connects by itself displaces nobody and is
/// closed with 4005, but one whose own connection still stands is let in. The terminal has one line for each
/// that was displaced, which names its browser.
#[test]
fn wlim_01_a_17th_web_view_displaces_the_one_used_longest_ago() {
    if archive() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let (web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let desk = pair(&package, &web, "Desk");
    let ids = [phone.browser_id(), laptop.browser_id()];
    let mut views = Views {
        web,
        clock,
        millis: 0,
        phone,
        laptop,
        desk,
        open: Vec::new(),
    };
    for number in 0..16 {
        views.opens(number);
    }
    views.all_there();

    // 6 holds the session, which 7 held before it.
    for number in [7, 6] {
        views.later();
        let page = views.page(number);
        assert_eq!(page.selects(1, &alpha), Value::Null);
        page.shown(1, &alpha, SIZE, AT_SIZE);
        page.acks();
        page.controls();
    }
    assert_eq!(views.page(7).loses(&alpha), VIEWED_ELSEWHERE);
    // 3 is used after 12 was, though it is the older one, and before 6 is.
    // All three are hidden only then: that is no use.
    views.later();
    views.page(3).selects(1, "0000");
    views.later();
    views.page(6).types(1, "a");
    gets(&package, "Alpha", "a");
    for number in [12, 6, 3] {
        hides(views.page(number));
    }

    views.opens(16);
    views.displaced(12);
    views.opens(17);
    views.displaced(3);

    // A page that connects by itself.
    let mut itself = connects(&views.laptop, "itself", 99, Some(&alpha));
    assert_eq!(closed(&mut itself), 4005);
    views.all_there();

    // The last hidden one holds the session: it is back at 7 at once.
    views.opens(18);
    views.displaced(6);
    let back = views.page(7);
    back.shown(2, &alpha, SIZE, AT_SIZE);
    back.acks();
    back.controls();
    back.types(2, "b");
    gets(&package, "Alpha", "ab");

    // The visible ones, by when they were used: 0, 1, 2, 4, 5, 8 to 11, 13
    // to 15, and then 7.
    for (number, expected) in [(19, 0), (20, 1), (21, 2)] {
        views.opens(number);
        views.displaced(expected);
    }

    // 4 connects again by itself while its own connection stands, which
    // ends then. It takes nobody's place, and is as long unused as it was.
    let session = |page: &Page| page.selection["session"].clone();
    let mut page = connects(&views.phone, "itself", 4, None);
    page.caught_up();
    assert_eq!(session(&page), Value::Null);
    while views.page(4).view.hear() != Heard::Ended {}
    *views.page(4) = page;
    views.all_there();
    views.later();
    views.opens(22);
    views.displaced(4);

    // 7 types last of all, and is hidden: the session is given up at once.
    views.later();
    views.page(7).types(2, "c");
    gets(&package, "Alpha", "abc");
    hides(views.page(7));
    views.opens(23);
    views.displaced(7);
    give_up::wait_for("the session to be given up", || {
        let sessions = package.list();
        (sessions[0]["state"]["controlled"] == false).then_some(())
    });

    let stopped = views.web.stop(Signal::SIGTERM);
    assert_eq!(stopped.status.code(), Some(143));
    let printed = String::from_utf8(stopped.stdout).unwrap();
    let lines: Vec<&str> = printed
        .lines()
        .filter(|line| line.contains("closed"))
        .collect();
    let displaced = [12, 3, 6, 0, 1, 2, 4, 7].map(|number| {
        let name = ["Phone", "Laptop"][number % 2];
        let id = &ids[number % 2];
        format!("web view of \"{name}\" ({id}) closed: more than 16 were open")
    });
    assert_eq!(lines.len(), displaced.len(), "{printed}");
    for (line, displaced) in lines.iter().zip(&displaced) {
        assert!(line.ends_with(displaced), "{line}\n{displaced}");
    }
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}
