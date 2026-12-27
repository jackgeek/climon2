//! LIM-15 (#2139; ADR 0019) at the Web layer: a web view whose session is
//! on another machine, and the relay leaves that session's stream because
//! the web monitor fell behind. The packaged web monitor links to a
//! packaged relay with a real session daemon behind it, and a browser
//! stand-in is the page. The scenario is part of WSEL-05 of the web
//! monitor acceptance documents (`docs/for-humans/behaviour/web-monitor/`).
//!
//! Nothing here waits on real time to prove anything. In a test build the
//! relay's clock stands still and the scenario moves it to the millisecond
//! the stream falls behind at; a release archive's relay reads no hook and
//! keeps real time.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{blanket::web::session_text, rerun_outside, web::WebMonitor};
use serde_json::{Value, json};
use support::{
    Package,
    falling::{
        Reader, STALL_MS, YIELDED, controlled, flood, flooding, free, left_behind, relay_limits,
        state_is,
    },
    kill_session,
    pair::{RelayHome, StillLinks, pair, times},
    remote::{VIEWED_ELSEWHERE, enter, finish, local_monitor, shows, watched},
    view::Page,
    web::{self, config, unhurried_command},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// The words for a session that nobody took from the page: it was yielded
/// before another client took control of it.
const NOT_CONTROLLED: &str = "This session is not controlled here.";
/// The size of the page.
const SIZE: (u16, u16) = (120, 40);

/// The web monitor of `hub`, its links on the still clock of `links`.
fn linked(hub: &Package, links: &StillLinks) -> WebMonitor {
    let mut command = unhurried_command(hub, &["web"]);
    for (name, value) in links.monitor() {
        command.env(name, value);
    }
    WebMonitor::start_on_free_port(&hub.isolation, &command, |port| config(port, ""))
        .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"))
}

/// Reads until `page` drew `text`, saying what it drew as a page does,
/// for the scrollback of a flood is more than it is sent unasked. It is in
/// the `show` with the number `restoration`, which is of `session`.
fn shown_again(page: &mut Page, restoration: u64, session: &str, text: &str) {
    page.draws(text);
    let show = json!({
        "type": "show", "restoration": restoration, "session": session,
        "columns": SIZE.0, "rows": SIZE.1,
    });
    assert_eq!(page.show, show);
    page.acks();
}

/// WSEL-05, LIM-15 (H6, PS12, Y7). A page shows and controls a session on
/// another machine. The web monitor is stopped, the session writes 4 MB,
/// and its stream falls behind: the relay yields the session and leaves
/// it. Going on, the web monitor shows the session again by itself and the
/// page controls it, for nobody took it meanwhile.
///
/// The stream falls behind a second time, and a monitor on that machine
/// takes the session before the web monitor goes on. The page then shows
/// the take control screen, and that monitor keeps control until the
/// page's user presses Take control.
#[test]
fn wsel_05_a_session_whose_stream_fell_behind_comes_back_unless_somebody_took_it() {
    if rerun_outside() {
        return;
    }
    let hub = Package::new();
    let links = StillLinks::new(&hub);
    let limits = relay_limits(json!({"deadlines": {"delivery_stall_ms": STALL_MS}}));
    let mut relay = RelayHome::start_configured_with(&limits, &links.relay_hook());
    session_text("FLOODED");
    let flooded = flooding(&relay);
    watched(&relay.package, "Other");
    let mut local = local_monitor(&relay.package);
    enter(&mut local, "Other");
    shows(&mut local, "SIZE 27 110");
    state_is(&relay.package, &flooded, &free());
    pair(&hub, &mut relay);
    let web = linked(&hub, &links);
    let falls = |nth: usize| {
        web.freeze();
        flood(&relay, nth);
        let stream = (flooded.as_str(), nth + 1);
        left_behind(&relay.package, links.relay_clock(), stream, Reader::Stalls);
        state_is(&relay.package, &flooded, &free());
        assert_eq!(times(&relay.package, "relay-", YIELDED), nth + 1);
    };

    let browser = web::pair(&hub, &web, "Phone");
    let mut page = Page::open(&browser, SIZE.0, SIZE.1);
    let of_flood = |page: &Page| {
        let mut listed = page.listed.keys();
        listed.find(|id| id.ends_with(&flooded)).cloned()
    };
    page.until("the relay's session", |page| of_flood(page).is_some());
    let session = of_flood(&page).unwrap();
    assert_eq!(page.selects(1, &session), Value::Null);
    page.until("the session's show", |page| page.show["restoration"] == 1);
    page.acks();
    page.controls();
    state_is(&relay.package, &flooded, &controlled());

    falls(0);
    web.thaw();
    shown_again(&mut page, 2, &session, "FLOODED 0");
    page.controls();
    state_is(&relay.package, &flooded, &controlled());

    falls(1);
    enter(&mut local, "Flood");
    state_is(&relay.package, &flooded, &controlled());
    web.thaw();
    assert_eq!(page.loses(&session), NOT_CONTROLLED);
    page.caught_up();
    assert_eq!(page.show["restoration"], 2, "nothing more of it is shown");
    shows(&mut local, "FLOODED 1");
    assert!(!local.screen().contains(VIEWED_ELSEWHERE));

    assert_eq!(page.takes(2, &session), Value::Null);
    shown_again(&mut page, 3, &session, "FLOODED 1");
    page.controls();
    shows(&mut local, VIEWED_ELSEWHERE);

    web.stopped();
    local.send("\x1dx").unwrap();
    assert_eq!(local.wait_exit().unwrap(), 0, "{}", local.screen());
    kill_session(&relay.package, &flooded);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}
