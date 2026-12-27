//! #1382 (spec #1300): a slow browser costs frames and nothing else, at the
//! Web layer: the packaged web monitor beside real sessions, and a browser
//! stand-in, with no browser. The scenario is WLIM-07 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`), and
//! WTERM-04 where a web view falls behind. Every expectation is written
//! here from those rows and from the web view protocol's "The acknowledged
//! window" and "Terminal bytes", with the limits as they state them.
//!
//! The session writes far more than the limits hold, in bursts that the
//! test asks for: how fast the machine is decides nothing.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{blanket::web::session_text, rerun_outside};
use serde_json::Value;
use std::fs;
use support::{
    Package,
    library::archive,
    remote::{finish, kept, report_state, watched},
    view::{Page, gets, got, says},
    web::{pair, stopped_clock},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// The most bytes that a web view was sent and has not acknowledged.
const UNACKNOWLEDGED_MOST: u64 = 524_288;
/// The most bytes of one message.
const MESSAGE_MOST: u64 = 65_536;
/// How often a web view is pinged, in milliseconds.
const PING_EVERY: u64 = 5000;

/// The session that writes without end, as far as a web view can tell: for
/// each number the test puts in `$HOME/burst` it writes 4 MiB and more,
/// then `BURST <number> END` on the first row of a cleared screen, and has
/// that as its title. What it is sent goes to `$HOME/Flood.got`.
#[cfg(windows)]
const FLOOD: &str = "flood";
#[cfg(unix)]
const FLOOD: &str = "printf '\\033]2;Flood\\007'; stty raw -echo; \
     cat </dev/tty >\"$HOME/Flood.got\" & printf 'READY'; \
     until [ -e \"$HOME/finish\" ]; do \
     if [ -e \"$HOME/burst\" ]; then n=$(cat \"$HOME/burst\"); rm \"$HOME/burst\"; \
     yes 'FILLING-THE-WINDOW-AND-THE-QUEUE-BEHIND-IT-AND-MORE-THAN-THAT' | head -n 70000; \
     printf '\\033[2J\\033[HBURST %s END\\033]2;Burst %s\\007' \"$n\" \"$n\"; fi; \
     sleep 0.05; done; kill $!";

/// Has the session write burst `number`, and returns once `page`, which the
/// title reaches as state however far behind it is, was told of its end
/// and has read all that was sent before.
fn bursts(package: &Package, page: &mut Page, session: &str, number: u32) {
    let title = format!("Burst {number}");
    session_text(&title);
    let home = package.isolation.home();
    fs::write(home.join("burst.new"), number.to_string()).unwrap();
    fs::rename(home.join("burst.new"), home.join("burst")).unwrap();
    page.until("the end of the burst", |page| {
        page.titles.get(session) == Some(&title)
    });
    page.caught_up();
}

/// WLIM-07 (B, M17-18, M20) and WTERM-04: a web view stops acknowledging
/// while its session writes far more than may wait for it. It is sent
/// 512 KiB that it did not acknowledge and no more, is still told the
/// newest state, and stays for as long as it answers pings. The bell of a
/// toast that it shows is dropped (M24). Its session
/// writes on, and another web view types into another session and sees what
/// that shows, as ever. When it acknowledges again it has one new `show`,
/// of the session as it is then. Keys typed while it is behind, on the
/// picture before it or on the new one before that is drawn, reach its
/// session, in order and once. Once the new one is drawn, keys for the one
/// before reach none.
#[test]
fn wlim_07_a_web_view_that_stops_acknowledging_loses_frames_and_nothing_else() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    for text in ["Flood", "FILLING-THE-WINDOW", "BURST 1 END", "BURST 2 END"] {
        session_text(text);
    }
    let flood = kept(&package, FLOOD);
    let beta = watched(&package, "Beta");
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");

    let mut slow = Page::open(&browser, 80, 24);
    assert_eq!(slow.selects(1, &flood), Value::Null);
    slow.shown(1, &flood, (80, 24), "READY");
    slow.acks();
    slow.types(1, "a");
    gets(&package, "Flood", "a");
    let mut quick = Page::open(&browser, 90, 20);
    assert_eq!(quick.selects(1, &beta), Value::Null);
    quick.shown(1, &beta, (90, 20), "SIZE 20 90");
    quick.acks();

    // It acknowledged everything up to here, and nothing from here on.
    let acknowledged = slow.drawn;
    bursts(&package, &mut slow, &flood, 1);
    let unacknowledged = slow.drawn - acknowledged;
    assert!(
        (UNACKNOWLEDGED_MOST - MESSAGE_MOST + 1..=UNACKNOWLEDGED_MOST).contains(&unacknowledged),
        "{unacknowledged} bytes are unacknowledged"
    );
    slow.types(1, "b");
    gets(&package, "Flood", "ab");

    // The other web view and its session go on as before, and so does the
    // session of the slow one.
    quick.types(1, "b");
    gets(&package, "Beta", "b");
    says(&package, "Beta", "beta-goes-on");
    quick.until("what Beta says", |page| page.shows("beta-goes-on"));
    bursts(&package, &mut slow, &flood, 2);
    // Its bell is dropped, and its toast is not.
    report_state(&package, "Beta", "idle");
    slow.is_shown_toast("Beta");
    slow.answers_toast("toast_shown");
    // Its answers are heard in their order, and what it is told of its toast
    // is settled together with its bell: once the toast is gone, the bell was
    // dropped, and not because it came later than the acknowledgements.
    slow.answers_toast("toast_dismissed");
    slow.is_shown_no_toast();
    slow.caught_up();

    // It answers pings for longer than a silence lasts, and stays. A
    // release archive has no clock that a test moves.
    if !archive() {
        for number in 1..=4u64 {
            web.move_clock(&clock, number * PING_EVERY);
            for page in [&mut slow, &mut quick] {
                let pings = page.pings;
                page.until("a ping", |page| page.pings > pings);
                page.caught_up();
            }
        }
    }
    assert_eq!(slow.drawn - acknowledged, unacknowledged, "nothing more");
    assert_eq!(slow.show["restoration"], 1);

    // Acknowledgements resume: one `show`, of the session as it is now.
    slow.acks();
    slow.until("the show", |page| page.show["restoration"] == 2);
    slow.types(1, "c");
    slow.types(2, "d");
    gets(&package, "Flood", "abcd");
    // Its history alone is more than the window holds.
    slow.draws("BURST 2 END");
    assert!(slow.drawn > UNACKNOWLEDGED_MOST, "{} bytes", slow.drawn);
    assert!(!slow.shows("BURST 1 END"), "{:?}", slow.rows());
    slow.acks();
    slow.types(1, "DROPPED-KEYS");
    slow.types(2, "e");
    gets(&package, "Flood", "abcde");
    slow.caught_up();
    assert_eq!(slow.show["restoration"], 2, "one show");
    assert_eq!(slow.bells, [Value::Null; 0], "no bell is made up");
    quick.types(1, "d");
    gets(&package, "Beta", "bd");
    assert_eq!(quick.show["restoration"], 1);
    assert_eq!(got(&package, "Flood"), "abcde");

    let log = web.log();
    for text in [
        "FILLING-THE-WINDOW",
        "BURST",
        "Burst",
        "DROPPED-KEYS",
        "beta-goes",
    ] {
        assert!(!log.contains(text), "{text}: {log}");
    }
    web.stopped();
    finish(&package);
    package.assert_clean();
}
