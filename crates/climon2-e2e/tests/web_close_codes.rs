//! #1387 (spec #1300): the close codes, and a public address that is
//! withdrawn, at the Web layer: the packaged web monitor beside a real
//! session, and browser stand-ins, with no browser. The scenarios are
//! WMSG-07 and WLOSS-13 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows, from the resolutions they name and from the web
//! view protocol's table of close codes, never taken from the code under
//! test.
//!
//! What a page does after each code is the page's, and is tested with one
//! (`browser/tests/close-codes.spec.ts`).
//!
//! No transport plugin can be installed yet. A test build has one that a
//! file sets, which a release archive has not, so what withdraws an
//! address does not run against one.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    browser_pairing::Browser,
    browser_signin::{Answering, Socket, opening},
    give_up,
    web::{STOP, WebClock, WebMonitor},
};
use portable_pty::CommandBuilder;
use serde_json::{Value, json};
use std::{fs, net::TcpStream, path::PathBuf};
use support::{
    Package,
    library::archive,
    remote::{finish, sessions_until, watched},
    view::{Page, closed, connects},
    web::{c2, config, listing, pair, pair_at, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

const SIZE: (u16, u16) = (120, 40);

/// The address that the transport reports, and one that the settings list
/// and the transport reports too.
const REPORTED: &str = "https://reported.example";
const LISTED: &str = "https://listed.example";

/// The transport of a test build: the addresses that its file lists.
struct Transport {
    file: PathBuf,
}

impl Transport {
    fn reporting(package: &Package, addresses: &[&str]) -> Self {
        let file = package.isolation.home().join("transport");
        let transport = Self { file };
        transport.reports(addresses);
        transport
    }

    /// Reports `addresses` from now on, and withdraws any other. The file
    /// holds them all at once.
    fn reports(&self, addresses: &[&str]) {
        let written = self.file.with_extension("new");
        fs::write(&written, addresses.join("\n")).unwrap();
        fs::rename(&written, &self.file).unwrap();
    }

    /// `c2 web` with this transport, on a clock that stands still.
    fn carries_to(&self, package: &Package) -> CommandBuilder {
        let clock = WebClock::stopped(package.isolation.home().join("web-clock"));
        let mut command = c2(package, &["web", "--transport", "mytunnel"]);
        command.env("CLIMON2_WEB_CLOCK", clock.file());
        command.env("CLIMON2_WEB_TRANSPORT", &self.file);
        command
    }
}

/// The first line of the answer that refused `browser` a socket.
fn refused(browser: &Browser) -> String {
    let answer = browser.opened().expect_err("no socket");
    let answer = String::from_utf8(answer).unwrap();
    answer.lines().next().unwrap().to_owned()
}

/// Whether the daemon of `package`'s one session says that somebody
/// controls it.
fn controlled(package: &Package) -> bool {
    package.list()[0]["state"]["controlled"] == true
}

/// WLOSS-13 and WMSG-07 (L3, L27, L35). A web monitor whose transport
/// withdraws a public address closes the web views there with 4004, and
/// gives the session one of them controlled back at once, with no time
/// passing. A request at that address is refused. The address that the
/// settings list, and `localhost`, are served as before, though the
/// transport withdraws the first too. Once stopped, it closes the others
/// with 4002 and nobody is let in. Started again, it lets each browser in
/// at its address, with its pairing.
#[test]
fn wloss_13_a_page_is_told_that_its_address_is_withdrawn_and_is_let_in_again_after_a_restart() {
    if archive() {
        return;
    }
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let session = watched(&package, "Alpha");
    let transport = Transport::reporting(&package, &[REPORTED, LISTED]);
    let command = transport.carries_to(&package);
    let settings = listing(&[LISTED.to_owned()]);
    let web = WebMonitor::start_on_free_port(&package.isolation, &command, |port| {
        config(port, &settings)
    })
    .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    let door = web.addresses()[0];
    let public = [REPORTED, LISTED].map(|address| {
        let browser = Browser::open_public(door, address.strip_prefix("https://").unwrap());
        pair_at(&package, &browser, address, address);
        browser
    });
    let [phone, laptop] = public;
    let desk = pair(&package, &web, "Desk");
    let mut there = Page::open(&phone, SIZE.0, SIZE.1);
    there.lists(&session, "state", &json!("running"));
    assert_eq!(there.selects(1, &session), Value::Null);
    there.shown(1, &session, SIZE, "SIZE 40 120");
    there.acks();
    there.controls();
    let mut stay = [&laptop, &desk].map(|browser| Page::open(browser, SIZE.0, SIZE.1));

    assert!(controlled(&package));
    transport.reports(&[]);
    assert_eq!(closed(&mut there), 4004);
    give_up::wait_for("the session to be given up", || {
        (!controlled(&package)).then_some(())
    });
    assert_eq!(refused(&phone), "HTTP/1.1 421 Misdirected Request");
    for page in &mut stay {
        page.caught_up();
    }
    // What the transport reports later is not served in this run.
    transport.reports(&[REPORTED, LISTED]);
    stay[0].caught_up();
    assert_eq!(refused(&phone), "HTTP/1.1 421 Misdirected Request");

    web.signal(STOP.0);
    for page in &mut stay {
        assert_eq!(closed(page), 4002);
    }
    assert_eq!(web.ended().status.code(), Some(STOP.1));
    assert!(TcpStream::connect(door).is_err(), "nobody is let in");

    let web = WebMonitor::start(&package.isolation, &transport.carries_to(&package))
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    for browser in [&phone, &laptop, &desk] {
        let mut page = Page::open(browser, SIZE.0, SIZE.1);
        page.lists(&session, "state", &json!("running"));
    }
    web.stopped();
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WMSG-07 (L3, L18, M12, W2): each reason to close a web view has its own
/// code, and no close names a reason beside it. 4006, for no memory, is
/// reached by WLIM-02 (`web_memory.rs`), and 4004 by the scenario above.
/// 4001 comes with the upgrade of a running web monitor (#1415).
#[test]
fn wmsg_07_each_reason_to_close_a_web_view_has_its_own_code() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let ended = |mut socket: Socket| socket.closed().close_code();

    let behind = opening(phone.local(), "0123456789abcdef");
    let behind = Socket::open(phone.address(), phone.local(), &behind).expect("a socket");
    assert_eq!(ended(behind), Some(4000), "a page of another build");

    let mut other = phone.socket();
    let nonce = other.challenge();
    other.say(&phone.answer(&other, &nonce, Answering::Damaged));
    assert_eq!(
        ended(other),
        Some(4003),
        "a browser that did not prove itself"
    );

    let opens = |number, opened| connects(&phone, opened, number, None, SIZE);
    let mut open: Vec<Page> = (0..16).map(|number| opens(number, "user")).collect();
    open.iter_mut().for_each(Page::caught_up);
    assert_eq!(closed(&mut opens(16, "itself")), 4005, "a 17th by itself");
    let mut asked = opens(16, "user");
    asked.caught_up();
    assert_eq!(closed(&mut open.remove(0)), 4005, "the 17th was asked for");

    asked.view.say("{\"type\":\"other\"}");
    assert_eq!(closed(&mut asked), 4007, "what the protocol does not allow");

    web.signal(STOP.0);
    for page in &mut open {
        assert_eq!(closed(page), 4002, "the web monitor stopped");
    }
    assert_eq!(web.ended().status.code(), Some(STOP.1));
    package.assert_clean();
}
