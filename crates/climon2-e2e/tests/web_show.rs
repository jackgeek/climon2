//! #1339 (spec #1300): a web view shows one session over its socket, at
//! the Web layer: the packaged web monitor beside real sessions, and a
//! browser stand-in, with no browser. The scenarios are WTERM-04, for a
//! switch and a change of size, and WTERM-02 of the web monitor acceptance
//! documents (`docs/for-humans/behaviour/web-monitor/`). Every expectation
//! is written here from those rows, from ADR 0012 and from the web view
//! protocol's pages of `session_select`, `show`, `ack`, `report` and
//! Terminal bytes, never taken from the code under test. Nothing here
//! needs time to pass.
//!
//! The stand-in draws what it is sent into a terminal model of its own,
//! and holds every byte it is sent to its own list of what may pass.
//! Reconnecting and falling behind, the other cases of WTERM-04, come with
//! their own tickets, as does what the page does with what it is sent.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    blanket::web::session_text,
    browser_pairing::Browser,
    browser_signin::{BINARY, Heard, PONG_MESSAGE, Socket, VIOLATION},
    give_up,
};
use climon2_vt::{Geometry, Limits, Model, Parser, view::Screen};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use std::fs;
use support::{
    Package,
    remote::{finish, kept, watched},
    web::{pair, unhurried},
};

/// The most frames a wait reads before it gives up: far more than any
/// step here brings.
const FRAMES: usize = 4096;

/// A page's part of the web view protocol, as far as a session is shown.
struct Page {
    view: Socket,
    /// The latest `show`.
    show: Value,
    /// What it drew since that `show`.
    model: Option<(Model, Parser)>,
    /// How many bytes it was sent since that `show`.
    drawn: u64,
    /// Every byte it was ever sent as terminal bytes.
    bytes: Vec<u8>,
    /// The latest `selection`, and every `result`.
    selection: Value,
    results: Vec<Value>,
    pongs: usize,
}

impl Page {
    /// A web view of `browser` that reports `columns` by `rows`.
    fn open(browser: &Browser, columns: u16, rows: u16) -> Self {
        let mut page = Self {
            view: browser.view(),
            show: Value::Null,
            model: None,
            drawn: 0,
            bytes: Vec::new(),
            selection: Value::Null,
            results: Vec::new(),
            pongs: 0,
        };
        page.reports(columns, rows);
        page
    }

    /// Reports that the page is seen, focused and `columns` by `rows`.
    fn reports(&mut self, columns: u16, rows: u16) {
        let report = json!({
            "type": "report", "visible": true, "focused": true, "presence": "viewed",
            "size": { "columns": columns, "rows": rows }, "scrolled": false,
            "highlighted": null,
        });
        self.view.say(&report.to_string());
    }

    /// Takes the next frame: a `show` begins a blank picture of its size,
    /// and terminal bytes are drawn into the picture.
    fn hears(&mut self) {
        let Heard::Frame(frame) = self.view.hear() else {
            panic!("the socket ended");
        };
        if frame.kind == BINARY {
            let (model, parser) = self.model.as_mut().expect("bytes before any show");
            model.feed(parser, &frame.payload).unwrap();
            self.drawn += frame.payload.len() as u64;
            self.bytes.extend(&frame.payload);
            return;
        }
        let text = frame.text().unwrap_or_else(|| panic!("{frame:?}"));
        let message: Value = serde_json::from_str(text).unwrap();
        match message["type"].as_str().unwrap() {
            "ping" => self.view.say(PONG_MESSAGE),
            "pong" => self.pongs += 1,
            "result" => self.results.push(message),
            "selection" => self.selection = message,
            "show" => {
                let size = |field: &str| u16::try_from(message[field].as_u64().unwrap()).unwrap();
                let geometry = Geometry::for_host(size("columns"), size("rows")).unwrap();
                let limits = Limits {
                    bytes: 1 << 30,
                    history_rows: 100_000,
                };
                self.model = Some((Model::new(geometry, limits).unwrap(), Parser::new()));
                self.drawn = 0;
                self.show = message;
            }
            _ => {}
        }
    }

    /// Reads until `holds`, which `what` names.
    fn until(&mut self, what: &str, holds: impl Fn(&Self) -> bool) {
        for _ in 0..FRAMES {
            if holds(self) {
                return;
            }
            self.hears();
        }
        panic!("{what} never came: {} {}", self.show, self.selection);
    }

    /// Reads everything that the web monitor sent before it answers a
    /// `ping` of the page's own.
    fn caught_up(&mut self) {
        let pongs = self.pongs;
        self.view.say("{\"type\":\"ping\"}");
        self.until("the pong", |page| page.pongs > pongs);
    }

    /// The rows of the picture, as text.
    fn rows(&self) -> Vec<String> {
        let (model, _) = self.model.as_ref().expect("no show yet");
        let view = model.view();
        let rows = match view.screen() {
            Screen::Normal { rows, .. } | Screen::Alternate { rows } => rows,
        };
        rows.iter().map(|row| row.text()).collect()
    }

    fn shows(&self, text: &str) -> bool {
        self.model.is_some() && self.rows().iter().any(|row| row.contains(text))
    }

    /// Asks for `session` with the request number `id`, and gives the
    /// error of its one `result`.
    fn selects(&mut self, id: u64, session: &str) -> Value {
        let select = json!({ "type": "session_select", "id": id, "session": session });
        self.view.say(&select.to_string());
        let before = self.results.len();
        self.until("the result", |page| page.results.len() > before);
        assert_eq!(self.results[before]["id"], id);
        self.results[before]["error"].clone()
    }

    /// Reads until the `show` with the number `restoration`, which is of
    /// `session` at exactly `columns` by `rows`, and then until its
    /// picture shows `text`.
    fn shown(&mut self, restoration: u64, session: &str, (columns, rows): (u16, u16), text: &str) {
        self.until("the show", |page| page.show["restoration"] == restoration);
        let show = json!({
            "type": "show", "restoration": restoration, "session": session,
            "columns": columns, "rows": rows,
        });
        assert_eq!(self.show, show);
        self.until(text, |page| page.shows(text));
    }

    /// Says that it drew everything it was sent of the latest `show`,
    /// once it read all that the web monitor had sent of it.
    fn acks(&mut self) {
        self.caught_up();
        let ack = json!({
            "type": "ack", "restoration": self.show["restoration"], "bytes": self.drawn,
        });
        self.view.say(&ack.to_string());
    }

    /// Sends `input` as made on the `show` with the number `restoration`:
    /// keys, or a mouse report.
    fn sends(&mut self, restoration: u32, kind: u8, input: &str) {
        let message = [&restoration.to_be_bytes()[..], &[kind], input.as_bytes()].concat();
        assert!(self.view.send(BINARY, &message));
    }

    fn types(&mut self, restoration: u32, keys: &str) {
        self.sends(restoration, 0, keys);
    }
}

/// What the [`watched`] session `title` was sent so far.
fn got(package: &Package, title: &str) -> String {
    let got = package.isolation.home().join(format!("{title}.got"));
    fs::read_to_string(got).unwrap_or_default()
}

/// Waits until the [`watched`] session `title` was sent exactly `all`,
/// and never anything that `all` does not begin with.
fn gets(package: &Package, title: &str, all: &str) {
    give_up::wait_for("the session to get what was typed", || {
        let got = got(package, title);
        assert!(all.starts_with(&got), "{title} got {got:?}, not {all:?}");
        (got == all).then_some(())
    });
}

/// Has the [`watched`] session `title` show `text` on its third row.
fn says(package: &Package, title: &str, text: &str) {
    session_text(text);
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.say.new"));
    fs::write(&staged, text).unwrap();
    fs::rename(staged, home.join(format!("{title}.say"))).unwrap();
}

/// WTERM-04 (B, BH) for a choice, a change of size and a switch, with
/// the painting of each restoration delayed and keys typed throughout.
/// Each is one `show` with a higher number at exactly the reported size,
/// and nothing of the picture before remains in the one after. What is
/// typed before a restoration is acknowledged whole reaches no session,
/// nor does anything typed for the `show` of another session. Keys typed
/// over a change of size reach the session in order and once when the new
/// restoration is ready, and a mouse report made then does not (owner's
/// decision on #1339). A session that another web view shows is refused,
/// and one that is not listed is gone.
#[test]
fn wterm_04_each_change_is_one_show_and_only_current_input_reaches_a_session() {
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);

    assert_eq!(
        page.selects(1, "0000"),
        json!({ "code": "gone", "text": null })
    );
    assert_eq!(page.selects(2, &alpha), Value::Null);
    page.shown(1, &alpha, (120, 40), "SIZE 40 120");
    assert_eq!(page.rows().len(), 40);
    // Typed before the restoration is acknowledged: it reaches nothing.
    page.types(1, "early");
    page.sends(1, 1, "MOUSE-EARLY");
    page.acks();
    page.until("the selection", |page| {
        page.selection["control"] == "controlling"
    });
    let selection = json!({
        "type": "selection", "session": alpha, "view": "live", "control": "controlling",
        "message": null, "older_omitted": false,
    });
    assert_eq!(page.selection, selection);
    page.types(1, "a");
    gets(&package, "Alpha", "a");
    says(&package, "Alpha", "alpha-only");
    page.until("what Alpha says", |page| page.shows("alpha-only"));

    // A change of size: keys are kept over it, a mouse report is not.
    page.reports(90, 20);
    page.types(1, "kept");
    page.sends(1, 1, "MOUSE-OLD");
    page.shown(2, &alpha, (90, 20), "SIZE 20 90");
    assert_eq!(page.rows().len(), 20);
    page.types(2, "more");
    page.sends(2, 1, "MOUSE-NEW");
    page.acks();
    page.types(2, "z");
    gets(&package, "Alpha", "akeptmorez");

    // The sizes a session can have are shown exactly, at both ends.
    page.reports(500, 200);
    page.shown(3, &alpha, (500, 200), "SIZE 200 500");
    page.reports(2, 1);
    page.until("the show", |page| page.show["restoration"] == 4);
    let smallest = json!({
        "type": "show", "restoration": 4, "session": alpha, "columns": 2, "rows": 1,
    });
    assert_eq!(page.show, smallest);
    page.reports(90, 20);
    page.shown(5, &alpha, (90, 20), "SIZE 20 90");
    page.acks();
    says(&package, "Alpha", "alpha-again");
    page.until("what Alpha says", |page| page.shows("alpha-again"));

    // A switch: what was typed for the session before reaches nothing.
    says(&package, "Beta", "beta-only");
    assert_eq!(page.selects(3, &beta), Value::Null);
    page.types(5, "stale");
    page.shown(6, &beta, (90, 20), "beta-only");
    assert!(!page.shows("alpha-again"), "{:?}", page.rows());
    page.types(5, "stale");
    page.types(6, "early");
    page.acks();
    page.types(5, "stale");
    page.types(6, "b");
    gets(&package, "Beta", "b");
    assert_eq!(got(&package, "Alpha"), "akeptmorez");

    // Another web view is refused the session that this one shows.
    let mut other = Page::open(&browser, 90, 20);
    assert_eq!(
        other.selects(1, &beta),
        json!({ "code": "unavailable", "text": null })
    );
    other.caught_up();
    assert_eq!(other.show, Value::Null);
    assert_eq!(other.selection["session"], Value::Null);
    // What it never drew, it cannot have typed on.
    other.types(1, "never");
    let Heard::Frame(closed) = other.view.hear() else {
        panic!("no close");
    };
    assert_eq!(closed.close_code(), Some(VIOLATION));
    page.types(6, "c");
    gets(&package, "Beta", "bc");

    let log = web.log();
    for text in [
        "alpha-only",
        "alpha-again",
        "beta-only",
        "akeptmorez",
        "SIZE 20 90",
    ] {
        assert!(!log.contains(text), "{text}: {log}");
    }
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    finish(&package);
    package.assert_clean();
}

/// What the hostile session writes, once for `mark`: every kind of
/// sequence that asks for something outside its grid, between two texts
/// that are shown.
fn hostile(mark: &str) -> String {
    [
        // A title, a link, a clipboard write and a question, as
        // operating-system commands ended either way.
        r"\033]0;TITLE-OUT\007",
        r"\033]2;TITLE-OUT\033\\",
        r"\033]8;;http://link.invalid/OUT\033\\LINKED\033]8;;\033\\",
        r"\033]52;c;Q0xJUC1PVVQ=\007",
        r"\033]10;?\007\033]11;?\033\\",
        // Images, as an operating-system command, a device control
        // string and an application program command.
        r"\033]1337;File=inline=1:SU1BR0UtT1VU\007",
        r"\033Pq#0;2;0;0;0#0~~IMAGE-OUT\033\\",
        r"\033_Gf=100;SU1BR0UtT1VU\033\\",
        r"\033^PRIVATE-OUT\033\\\033XSTRING-OUT\033\\",
        // The same with a control between the Escape and what it begins,
        // and after an Escape that began nothing.
        r"\033\001]0;TITLE-OUT\007",
        r"\033\177]52;c;Q0xJUC1PVVQ=\007",
        r"\033\012\010PqIMAGE-OUT\033\\",
        r"\033\033_Gf=100;SU1BR0UtT1VU\033\\",
        // Window operations and questions to the terminal.
        r"\033[8;10;10t\033[14t\033[18t\033[c\033[>c\033[6n\033[5n",
        // The same in their one-byte forms, raw and as characters. A
        // session's screen may show what such a byte is followed by as
        // plain text, since the byte alone begins nothing there: the
        // byte itself is what must not pass.
        r"\2358;;http://c1.invalid/\234",
        r"\2350;TITLE-C1\007",
        r"\220qIMAGE-C1\234",
        r"\233c\2336n",
        r"\302\2350;TITLE-C1\302\234",
        r"\302\233c",
        r"\205\204\210\215",
    ]
    .iter()
    .fold(format!("printf 'BEGIN-{mark}'; "), |script, sequence| {
        format!("{script}printf '{sequence}'; ")
    }) + &format!("printf 'END-{mark}'; ")
}

/// The page's own list of what may pass, held to every byte it was sent:
/// well-formed text with no one-byte control, in either form, and no
/// string that a terminal would take as a command or a payload, so none
/// of the text that the hostile sequences carry.
fn permitted(bytes: &[u8]) {
    let text = std::str::from_utf8(bytes).expect("only well-formed text passes");
    let control = text
        .chars()
        .find(|character| ('\u{80}'..='\u{9f}').contains(character));
    assert_eq!(control, None, "a one-byte control passed");
    // A terminal waits after an Escape for the byte that finishes the
    // escape: a cancel or a substitute ends the wait, another Escape
    // begins it again, and any other control leaves it waiting.
    let mut waiting = false;
    for (at, character) in text.char_indices() {
        let opens = waiting && "]PX^_".contains(character);
        assert!(!opens, "a string passed: {:?}", &text[..at + 1]);
        waiting = match character {
            '\u{1b}' => true,
            '\u{18}' | '\u{1a}' => false,
            control if control < ' ' || control == '\u{7f}' => waiting,
            _ => false,
        };
    }
    for payload in ["OUT", "link.invalid", "Q0xJUC1PVVQ", "SU1BR0UtT1VU"] {
        assert!(!text.contains(payload), "{payload} passed");
    }
}

/// WTERM-02 (B) at the Web layer: a session writes every kind of
/// sequence that asks for something outside its grid, before it is shown
/// and while it is. The stand-in holds every byte it is sent, in the
/// restoration and after it, to its own list of what may pass: no
/// one-byte control, no operating-system command and no other string
/// reaches it, and the text around them does. The session daemon answers
/// a question to the terminal itself, so what the page does with one is
/// the Page layer's.
#[test]
fn wterm_02_nothing_but_permitted_text_and_cell_control_reaches_a_browser() {
    let package = Package::new();
    for text in [
        "BEGIN-FIRST",
        "END-FIRST",
        "BEGIN-LIVE",
        "END-LIVE",
        "LINKED",
    ] {
        session_text(text);
    }
    let script = format!(
        "stty raw -echo; {}until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/again\" ]; then rm \"$HOME/again\"; {}fi; \
         sleep 0.05; done",
        hostile("FIRST"),
        hostile("LIVE"),
    );
    let session = kept(&package, &script);
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 100, 30);
    assert_eq!(page.selects(1, &session), Value::Null);
    page.shown(1, &session, (100, 30), "END-FIRST");
    assert!(
        page.shows("BEGIN-FIRST") && page.shows("LINKED"),
        "{:?}",
        page.rows()
    );
    page.acks();
    permitted(&page.bytes);
    let restored = page.bytes.len();

    fs::write(package.isolation.home().join("again"), b"").unwrap();
    page.until("the live text", |page| page.shows("END-LIVE"));
    assert!(page.shows("BEGIN-LIVE"), "{:?}", page.rows());
    page.caught_up();
    assert_eq!(
        page.show["restoration"], 1,
        "it came as bytes after the restoration"
    );
    assert!(page.bytes.len() > restored);
    permitted(&page.bytes);

    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    finish(&package);
    package.assert_clean();
}
