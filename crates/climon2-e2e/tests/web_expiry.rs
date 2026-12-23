//! #1358 (spec #1300): the life of a pairing, at the Web layer: the
//! packaged web monitor and browser stand-ins, with no browser. The
//! scenarios are WREV-03 and WREV-04 of the web monitor acceptance
//! documents (`docs/for-humans/behaviour/web-monitor/`), which are
//! evidence for the threat model's THR-02. Every expectation is written
//! here from those rows and from resolutions #236 (items 13 and 14) and
//! #1132 (items 2, 14 and 16).
//!
//! Every scenario here moves the web monitor's clock by days, so none
//! runs against a release archive, which has no clock to move. That an
//! expiry is told to the web views, and that a notification is no use,
//! are for the tickets that build those (#1400, #1423).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    browser_pairing::Browser,
    browser_signin::{Answering, CLOSE, Heard, PONG_MESSAGE, Socket},
    give_up,
    web::{WebClock, WebMonitor, lines},
};
use nix::sys::signal::Signal;
use serde_json::Value;
use std::{fs, path::PathBuf};
use support::{
    Package,
    library::archive,
    web::{next, pair, paired, stopped_clock, unhurried_command},
};

/// The one frame a browser that is not paired gets: a close with code
/// 4003 and nothing more.
const NOT_PAIRED: [u8; 4] = [0x88, 0x02, 0x0f, 0xa3];

const SECOND: u64 = 1000;
const HOUR: u64 = 60 * 60 * SECOND;
const DAY: u64 = 24 * HOUR;

/// The most messages that are read while one is waited for.
const MESSAGES: usize = 32;

/// Reads what `view` is told until a message of the type `kind` comes,
/// and holds that one does.
fn read_to(view: &mut Socket, kind: &str) {
    let found = (0..MESSAGES).any(|_| next(view)["type"] == kind);
    assert!(found, "no {kind} message came");
}

/// A web view of `browser` that has read everything it is told at first,
/// of which `pairing` is the last.
fn opened(browser: &Browser) -> Socket {
    let mut view = browser.view();
    read_to(&mut view, "pairing");
    view
}

/// Holds that `browser` signs in no more: its good signature of a new
/// challenge gets the close of a browser that is not paired, and nothing
/// before it.
fn assert_signs_in_no_more(browser: &Browser, what: &str) {
    let mut socket = browser.socket();
    let nonce = socket.challenge();
    socket.say(&browser.answer(&socket, &nonce, Answering::Rightly));
    let Heard::Frame(frame) = socket.hear() else {
        panic!("{what}: the connection ended with no close");
    };
    assert_eq!(frame.bytes, NOT_PAIRED, "{what}: {frame:?}");
    let _ = socket.send(CLOSE, &frame.payload);
    assert_eq!(socket.hear(), Heard::Ended, "{what}: after the close");
}

/// The entry of `browser` in the home's file of paired browsers, if it
/// has one.
fn entry(package: &Package, browser: &Browser) -> Option<Value> {
    let key = browser.key_text();
    paired(package)
        .into_iter()
        .find(|entry| entry["key"] == key)
}

/// How many seconds after its pairing the file says that `browser` was
/// last used.
fn last_used(package: &Package, browser: &Browser) -> u64 {
    let entry = entry(package, browser).expect("the browser is paired");
    let seconds = |name: &str| entry[name].as_u64().expect("seconds");
    seconds("used") - seconds("paired")
}

/// Moves the clock of `web` to `millis` past its start while each of
/// `views` stays connected: the web monitor stands still while the clock
/// moves, and finds what each web view sent meanwhile when it goes on, as
/// one that stood still for that long does. Returns once it has ended a
/// turn at that time and each web view has been answered at it.
fn leap(web: &WebMonitor, clock: &WebClock, millis: u64, views: &mut [&mut Socket]) {
    web.signal(Signal::SIGSTOP);
    for view in views.iter_mut() {
        view.say(PONG_MESSAGE);
    }
    let written = clock.file().with_extension("new");
    fs::write(&written, millis.to_string()).expect("write the web clock");
    fs::rename(&written, clock.file()).expect("replace the web clock");
    web.signal(Signal::SIGCONT);
    let acknowledged = PathBuf::from(format!("{}.ack", clock.file().display()));
    let what = format!("the web monitor to end a turn at {millis} ms");
    give_up::wait_for(&what, || {
        let read = fs::read_to_string(&acknowledged).ok();
        (read == Some(millis.to_string())).then_some(())
    });
    for view in views.iter_mut() {
        assert!(stays(view), "a web view at {millis} ms");
    }
}

/// Holds that the web monitor has `view`'s socket still: it answers a
/// `ping` of the web view's own, after whatever else it had to tell.
fn stays(view: &mut Socket) -> bool {
    view.say("{\"type\":\"ping\"}");
    read_to(view, "pong");
    true
}

/// The records of `web`'s log that say that a pairing expired.
fn expiries(web: &WebMonitor) -> Vec<String> {
    let log = web.log();
    let expired = log.lines().filter(|line| line.contains("pairing expired"));
    expired.map(str::to_owned).collect()
}

/// WREV-03 (P13, D16, D2, D14), evidence for THR-02: a pairing that is
/// left unused is still there at 30 days less a second and ends at 30
/// days, on the test's clock: it is gone from the file, what its browser
/// signs is refused as a browser's that was never paired, and one record
/// and one terminal line say so. A second browser keeps a web view
/// connected throughout: its pairing does not end then, nor at 400 days,
/// for a browser in use has no longest life.
#[test]
fn wrev_03_an_unused_pairing_ends_at_30_days_and_a_connected_browsers_never() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let mut view = opened(&laptop);

    leap(&web, &clock, 30 * DAY - SECOND, &mut [&mut view]);
    assert!(entry(&package, &phone).is_some(), "a second before");
    assert_eq!(expiries(&web), Vec::<String>::new());

    leap(&web, &clock, 30 * DAY, &mut [&mut view]);
    assert!(entry(&package, &phone).is_none(), "at the bound");
    assert!(entry(&package, &laptop).is_some(), "it is in use");
    assert_signs_in_no_more(&phone, "ended without use");
    let expired = expiries(&web);
    assert_eq!(expired.len(), 1, "{expired:?}");
    let id = format!(" id={} ", phone.browser_id());
    assert!(expired[0].contains(" INFO "), "{expired:?}");
    assert!(expired[0].contains("browser=\"Phone\""), "{expired:?}");
    assert!(expired[0].contains(&id), "{expired:?}");

    leap(&web, &clock, 400 * DAY, &mut [&mut view]);
    assert!(entry(&package, &laptop).is_some(), "no longest life");
    assert!(stays(&mut view), "its web view stays");
    assert_eq!(expiries(&web).len(), 1);

    let printed = lines(&web.stop(Signal::SIGTERM).stdout);
    let line = format!(
        "c2 web: pairing expired: \"Phone\" ({}) at {} was not used",
        phone.browser_id(),
        phone.origin()
    );
    let said = printed.iter().filter(|printed| printed.contains("expired"));
    assert_eq!(said.collect::<Vec<_>>(), [&line]);
    package.isolation.assert_clean();
}

/// WREV-03 (P13, D16): another number of days in `web.pairing_days` is
/// another bound, and the days count from the last use. With one day, a
/// pairing that was never used is there at a day less a second and ends
/// at a day; one whose browser left after 12 hours is there until a day
/// after that, and not a second less.
#[test]
fn wrev_03_the_days_are_those_of_the_setting_and_count_from_the_last_use() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "web.pairing_days = 1");
    let phone = pair(&package, &web, "Phone");
    let tablet = pair(&package, &web, "Tablet");
    web.move_clock(&clock, 12 * HOUR);
    drop(opened(&tablet));
    give_up::wait_for("the tablet's last use to be saved", || {
        (last_used(&package, &tablet) == 12 * 3600).then_some(())
    });
    web.move_clock(&clock, DAY - SECOND);
    assert!(entry(&package, &phone).is_some(), "a second before");
    web.move_clock(&clock, DAY);
    assert!(entry(&package, &phone).is_none(), "at the bound");
    assert_signs_in_no_more(&phone, "ended without use");
    assert_eq!(expiries(&web).len(), 1);
    web.move_clock(&clock, DAY + 12 * HOUR - SECOND);
    assert!(
        entry(&package, &tablet).is_some(),
        "a second before its own"
    );
    web.move_clock(&clock, DAY + 12 * HOUR);
    assert_eq!(paired(&package), Vec::<Value>::new());
    assert_signs_in_no_more(&tablet, "ended a day after it left");
    assert_eq!(expiries(&web).len(), 2);
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// WREV-04 (P14, D16): last used is the last moment any web view of a
/// paired browser was connected. It is saved when the browser connects,
/// once an hour while it stays and not a second before, and when its last
/// web view leaves; a web view that leaves while another stays saves
/// nothing. It survives a restart with the pairing, and the browser
/// signs in to the web monitor that started again.
#[test]
fn wrev_04_last_used_is_saved_on_connecting_each_hour_and_on_leaving_and_is_kept() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let minute = 60 * SECOND;
    web.move_clock(&clock, 10 * minute);
    assert_eq!(last_used(&package, &phone), 0, "not connected yet");

    // Connecting, and each hour from then.
    let mut view = opened(&phone);
    let mut second = opened(&phone);
    assert_eq!(last_used(&package, &phone), 600);
    leap(
        &web,
        &clock,
        HOUR + 10 * minute - SECOND,
        &mut [&mut view, &mut second],
    );
    assert_eq!(last_used(&package, &phone), 600, "a second before the hour");
    leap(
        &web,
        &clock,
        HOUR + 10 * minute,
        &mut [&mut view, &mut second],
    );
    assert_eq!(last_used(&package, &phone), 3600 + 600);
    leap(&web, &clock, 5 * HOUR, &mut [&mut view, &mut second]);
    assert_eq!(last_used(&package, &phone), 5 * 3600);

    // One web view leaves and the other stays: nothing is saved. Then the
    // last one leaves.
    leap(
        &web,
        &clock,
        5 * HOUR + 20 * minute,
        &mut [&mut view, &mut second],
    );
    drop(second);
    assert!(stays(&mut view), "the other stays");
    assert_eq!(last_used(&package, &phone), 5 * 3600);
    drop(view);
    give_up::wait_for("the last use to be saved on leaving", || {
        (last_used(&package, &phone) == 5 * 3600 + 20 * 60).then_some(())
    });

    // It survives a restart with the pairing.
    web.stop(Signal::SIGTERM);
    assert_eq!(last_used(&package, &phone), 5 * 3600 + 20 * 60);
    let again = unhurried_command(&package, &["web"]);
    let web = WebMonitor::start(&package.isolation, &again)
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    assert_eq!(last_used(&package, &phone), 5 * 3600 + 20 * 60);
    assert!(phone.sign_in().is_open_and_quiet(), "it is paired still");
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}
