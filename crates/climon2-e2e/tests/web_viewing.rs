//! #1371 (spec #1300): when a session counts as viewed in a web view, when
//! its program is told that it has the focus, what acknowledges its
//! attention, and what takes no session, at the Web layer: the packaged
//! web monitor beside real sessions, and browser stand-ins, with no
//! browser. The scenarios are WSEL-02 and WSEL-07 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`). Every
//! expectation is written here from those rows, from resolutions #239
//! (items 10 and 12), #240 and #1137, and from the web view protocol's
//! pages of `report`, `session_acknowledge` and `selection`, never taken
//! from the code under test. Nothing here needs time to pass.
//!
//! What a web view covers, scrolls and hides is one message, `report`.
//! Which report the page sends for each panel, tab and notice is the Page
//! layer's.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{Terminal, give_up};
use serde_json::{Value, json};
use support::{
    Package, detach,
    pair::forget,
    remote::{TAKE_CONTROL, VIEWED_ELSEWHERE, finish, linked, report_state, shows, watched},
    view::{Page, gets, got, says},
    web::{pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

const NOT_CONTROLLED: &str = "This session is not controlled here.";
/// The size of the web view that shows a session here.
const SIZE: (u16, u16) = (120, 40);
/// What a program that asked for it is told of the focus.
const FOCUSED: &str = "\x1b[I";
const UNFOCUSED: &str = "\x1b[O";

/// The session `Alpha`, whose program asked to be told of the focus, in
/// the web view `page` that shows it.
struct Viewed<'a> {
    package: &'a Package,
    page: Page,
    alpha: String,
    /// All that the program was sent.
    got: String,
    /// The number of the page's last request, and how often the program
    /// said something new.
    requests: u64,
    said: u32,
    /// How often the program asked for attention.
    raised: usize,
}

impl Viewed<'_> {
    fn next(&mut self) -> u64 {
        self.requests += 1;
        self.requests
    }

    /// The page reports itself as usual but for `but`.
    fn presents(&mut self, but: &Value) {
        self.page.presents(SIZE.0, SIZE.1, but);
    }

    /// The program was sent `more` since it was last looked at, and
    /// nothing else.
    fn gets(&mut self, more: &str) {
        self.got += more;
        gets(self.package, "Alpha", &self.got);
    }

    /// The session says something new, and the page is shown it: whatever
    /// the web monitor asked of the session before has been answered.
    fn comes_round(&mut self) {
        self.said += 1;
        let text = format!("said-{}", self.said);
        says(self.package, "Alpha", &text);
        self.page.until(&text, |page| page.shows(&text));
    }

    /// Alpha's status is `state` for the page, now and once its session
    /// has come round again.
    fn is(&mut self, state: &str) {
        self.page.lists(&self.alpha, "state", &json!(state));
        self.comes_round();
        assert_eq!(self.page.listed[&self.alpha]["state"], state);
    }

    /// Alpha asks for attention.
    fn raises(&mut self) {
        // Each report is another than the one before it, which the program
        // would not repeat.
        let kinds = ["idle", "done"];
        report_state(self.package, "Alpha", kinds[self.raised % kinds.len()]);
        self.raised += 1;
        self.is("needs_attention");
    }

    /// The web monitor controls Alpha for the page.
    fn is_controlled(&mut self) {
        self.page.caught_up();
        assert_eq!(self.page.selection["view"], "live");
        assert_eq!(self.page.selection["control"], "controlling");
    }
}

/// A web view of `browser` that chose Alpha, drew it and has the focus.
///
/// The attention it had asked for is acknowledged by that choice. So the
/// choice acknowledges nothing that Alpha asks for from then on.
fn viewed<'a>(package: &'a Package, mut page: Page, alpha: &str) -> Viewed<'a> {
    report_state(package, "Alpha", "idle");
    page.lists(alpha, "state", &json!("needs_attention"));
    assert_eq!(page.selects(1, alpha), Value::Null);
    page.shown(1, alpha, SIZE, "SIZE 40 120");
    page.acks();
    page.lists(alpha, "state", &json!("acknowledged"));
    page.controls();
    says(package, "Alpha", "\x1b[?1004hasked");
    page.until("asked", |page| page.shows("asked"));
    let mut viewed = Viewed {
        package,
        page,
        alpha: alpha.to_owned(),
        got: told_of_the_focus(package),
        requests: 1,
        said: 0,
        raised: 1,
    };
    viewed.is_controlled();
    viewed
}

/// What Alpha's program was sent once it was told that it has the focus.
/// Before that it may have been told that it has none: it asked while the
/// web monitor may not have heard yet that the page drew the session.
fn told_of_the_focus(package: &Package) -> String {
    give_up::wait_for("the program to be told of the focus", || {
        let got = got(package, "Alpha");
        let told = [FOCUSED.to_owned(), format!("{UNFOCUSED}{FOCUSED}")];
        told.contains(&got).then_some(got)
    })
}

/// WSEL-07 (H10, H12, B, BH): a session that its web view covers with a
/// panel, only glances at, hides with its tab, leaves for another window
/// or scrolls back in stays controlled and is not viewed: its program
/// hears that the focus went, once, and that it came back. Attention that
/// it asks for meanwhile is not acknowledged by any of that ending. It is
/// acknowledged once the web view says that its user came back from
/// browsing the sessions, and one that says so while the session is only
/// glanced at has it acknowledged once the session is viewed.
#[test]
fn wsel_07_a_session_is_viewed_only_uncovered_and_acknowledged_only_by_an_act() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut alpha = viewed(&package, Page::open(&browser, SIZE.0, SIZE.1), &alpha);
    let session = alpha.alpha.clone();
    // Attention that comes while the session is viewed stays too.
    alpha.raises();
    alpha.is_controlled();

    for not_viewed in [
        json!({ "presence": "covered" }),
        json!({ "presence": "glanced" }),
        json!({ "visible": false, "focused": false }),
        json!({ "focused": false }),
        json!({ "scrolled": true }),
    ] {
        alpha.presents(&not_viewed);
        alpha.gets(UNFOCUSED);
        alpha.raises();
        alpha.is_controlled();
        alpha.presents(&json!({}));
        alpha.gets(FOCUSED);
        alpha.is("needs_attention");

        let id = alpha.next();
        assert_eq!(alpha.page.acknowledges(id, &session), Value::Null);
        alpha.is("acknowledged");
    }

    // Asked while it is glanced at.
    alpha.presents(&json!({ "presence": "glanced" }));
    alpha.gets(UNFOCUSED);
    alpha.raises();
    let id = alpha.next();
    assert_eq!(alpha.page.acknowledges(id, &session), Value::Null);
    alpha.is("needs_attention");
    alpha.presents(&json!({}));
    alpha.gets(FOCUSED);
    alpha.is("acknowledged");

    // For another session than the one the web view shows it is nothing.
    alpha.raises();
    let unavailable = json!({ "code": "unavailable", "text": null });
    let id = alpha.next();
    assert_eq!(alpha.page.acknowledges(id, "0000"), unavailable);
    alpha.is("needs_attention");

    // What the user types clears it, as ever.
    alpha.page.types(1, "a");
    alpha.gets("a");
    alpha.page.lists(&session, "state", &json!("running"));

    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// WSEL-07 (H12, B, BH): a choice of a session and Take control on its
/// take control screen each acknowledge the attention it asked for, once
/// its web view has drawn it whole and shows it uncovered, and not
/// before. A choice made in a panel is one too: the panel goes with it. A
/// panel that opens before the session is viewed ends that, and so does
/// losing the session. From the take control screen nothing is
/// acknowledged, and a page that is loaded again acknowledges nothing
/// either.
#[test]
fn wsel_07_a_choice_and_take_control_acknowledge_once_the_session_is_viewed() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let page = Page::by_hand(&browser, SIZE.0, SIZE.1);
    let mut viewed = viewed(&package, page, &alpha);

    // Chosen again, it is acknowledged when it is drawn.
    viewed.raises();
    let id = viewed.next();
    assert_eq!(viewed.page.selects(id, &alpha), Value::Null);
    viewed.page.shown(2, &alpha, SIZE, "SIZE 40 120");
    viewed.is("needs_attention");
    viewed.page.acks();
    viewed.is("acknowledged");

    // Chosen in a panel, which closes.
    viewed.raises();
    viewed.presents(&json!({ "presence": "covered" }));
    let id = viewed.next();
    assert_eq!(viewed.page.selects(id, &alpha), Value::Null);
    viewed.page.shown(3, &alpha, SIZE, "SIZE 40 120");
    viewed.page.acks();
    viewed.is("needs_attention");
    viewed.presents(&json!({}));
    viewed.is("acknowledged");

    // A panel opens before it is drawn, and closes.
    viewed.raises();
    let id = viewed.next();
    assert_eq!(viewed.page.selects(id, &alpha), Value::Null);
    viewed.page.shown(4, &alpha, SIZE, "SIZE 40 120");
    viewed.presents(&json!({ "presence": "covered" }));
    viewed.is("needs_attention");
    viewed.presents(&json!({}));
    viewed.page.acks();
    viewed.is("needs_attention");

    // A terminal takes it. Nothing on the take control screen
    // acknowledges what it asks for from then on.
    let mut command = package.command("c2");
    command.args(["attach", &alpha]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    shows(&mut terminal, "SIZE 24 80");
    assert_eq!(viewed.page.loses(&alpha), VIEWED_ELSEWHERE);
    viewed.page.lists(&alpha, "state", &json!("acknowledged"));
    report_state(&package, "Alpha", "blocked:kind=question");
    let needs = json!("needs_attention");
    viewed.page.lists(&alpha, "state", &needs);
    let id = viewed.next();
    assert_eq!(viewed.page.acknowledges(id, &alpha), Value::Null);
    for but in [json!({ "focused": false }), json!({})] {
        viewed.presents(&but);
    }
    viewed.page.types(4, "LOST");
    says(&package, "Alpha", "elsewhere");
    shows(&mut terminal, "elsewhere");
    viewed.page.caught_up();
    assert_eq!(viewed.page.listed[&alpha]["state"], needs);

    // Take control does, once the session is drawn.
    let id = viewed.next();
    assert_eq!(viewed.page.takes(id, &alpha), Value::Null);
    viewed.page.shown(5, &alpha, SIZE, "SIZE 40 120");
    shows(&mut terminal, VIEWED_ELSEWHERE);
    viewed.is("needs_attention");
    viewed.page.acks();
    viewed.is("acknowledged");

    // The page is loaded again, and shows the session again.
    report_state(&package, "Alpha", "idle");
    viewed.page.lists(&alpha, "state", &needs);
    drop(viewed.page);
    viewed.page = Page::by_hand(&browser, SIZE.0, SIZE.1);
    viewed.page.shown(1, &alpha, SIZE, "SIZE 40 120");
    viewed.page.acks();
    viewed.page.controls();
    viewed.is("needs_attention");
    viewed.is("needs_attention");
    assert_eq!(got(&package, "Beta"), "", "nobody chose {beta}");
    assert!(!got(&package, "Alpha").contains("LOST"));

    web.stopped();
    terminal.send(TAKE_CONTROL).unwrap();
    shows(&mut terminal, "SIZE 24 80");
    detach(&mut terminal, &alpha);
    finish(&package);
    package.assert_clean();
}

/// WSEL-02 (BH, L21): with a session in another web view, a web view that
/// shows its take control screen is hidden and seen again, loses and gets
/// the focus, opens and closes a panel, has a row highlighted, and is
/// typed at. It takes the session by none of it, and nothing typed there
/// reaches a session. A web view whose session is no longer listed goes to
/// the one beside it, and takes that neither: what it types and says there
/// reaches no session, and the attention that session asked for stays.
///
/// The session that goes is a relay's that the user forgets: a row that a
/// user deletes goes by the same rule, which WSEL-11 holds
/// (`web_delete.rs`).
#[test]
fn wsel_02_nothing_but_a_deliberate_act_takes_a_session() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let (package, relay) = linked(&["laptop"]);
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut first = Page::open(&browser, 90, 20);
    let mut second = Page::open(&browser, SIZE.0, SIZE.1);
    // Each one's choice acknowledges what Alpha asked for by then, and
    // nothing that it asks for afterwards.
    let needs = json!("needs_attention");
    report_state(&package, "Alpha", "idle");
    first.lists(&alpha, "state", &needs);
    assert_eq!(first.selects(1, &alpha), Value::Null);
    first.shown(1, &alpha, (90, 20), "SIZE 20 90");
    first.acks();
    first.controls();
    first.lists(&alpha, "state", &json!("acknowledged"));
    second.lists(&alpha, "state", &json!("acknowledged"));
    report_state(&package, "Alpha", "done");
    second.lists(&alpha, "state", &needs);
    assert_eq!(second.selects(1, &alpha), Value::Null);
    second.shown(1, &alpha, SIZE, "SIZE 40 120");
    second.acks();
    second.controls();
    assert_eq!(first.loses(&alpha), VIEWED_ELSEWHERE);
    second.lists(&alpha, "state", &json!("acknowledged"));
    report_state(&package, "Alpha", "idle");

    let nothing_taken = |first: &mut Page, second: &mut Page, says_now: &str| {
        for but in [
            json!({ "visible": false, "focused": false }),
            json!({ "focused": false }),
            json!({ "presence": "covered" }),
            json!({ "presence": "glanced", "highlighted": alpha }),
            json!({ "scrolled": true }),
            json!({}),
        ] {
            first.presents(90, 20, &but);
            first.types(1, "LOST");
            first.sends(1, 1, "\x1b[<0;1;1M");
        }
        first.caught_up();
        says(&package, "Alpha", says_now);
        second.until(says_now, |page| page.shows(says_now));
        second.caught_up();
        assert_eq!(second.selection["control"], "controlling");
        assert_eq!(second.show["restoration"], 1, "it kept its size");
        first.caught_up();
        assert_eq!(first.selection["view"], "placeholder");
        assert_eq!(second.listed[&alpha]["state"], needs);
        assert_eq!(got(&package, "Alpha"), "");
    };
    second.lists(&alpha, "state", &needs);
    nothing_taken(&mut first, &mut second, "said-first");

    let of_a_relay = |page: &Page| page.listed.keys().find(|id| id.contains('/')).cloned();
    first.until("the relay's session", |page| of_a_relay(page).is_some());
    let relayed = of_a_relay(&first).unwrap();
    assert_eq!(first.selects(2, &relayed), Value::Null);
    first.until("the relay's session", |page| {
        page.show["session"] == relayed.as_str()
    });
    first.acks();
    first.controls();
    first.presents(90, 20, &json!({ "presence": "covered" }));
    let forgot = forget(&package, "laptop");
    assert_eq!(forgot.status.code(), Some(0), "{forgot:?}");
    assert_eq!(first.loses(&beta), NOT_CONTROLLED);
    nothing_taken(&mut first, &mut second, "said-second");
    assert_eq!(got(&package, "Beta"), "");
    second.types(1, "mine");
    gets(&package, "Alpha", "mine");

    web.stopped();
    drop(relay);
    finish(&package);
    package.assert_clean();
}
