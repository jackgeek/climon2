//! #1381 (spec #1300): a session larger than the web view's limit says so,
//! at the Web layer: the packaged web monitor beside a real session, and a
//! browser stand-in, with no browser. The scenario is WLIM-06 of the web
//! monitor acceptance documents (`docs/for-humans/behaviour/web-monitor/`),
//! at the smallest and the largest value of `web.limits.show_bytes`. Every
//! expectation is written here from that row and from the web view
//! protocol's pages of `show` and `selection`.
//!
//! The sizes are exact by construction. The program draws the same picture
//! each time, but for one cell that the test makes longer by a known number
//! of bytes: a restoration writes a cell's characters as they are. So the
//! first `show`, whose size is counted, says how long that cell must be for
//! one of exactly the limit. Nothing here needs time to pass.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::blanket::web::session_text;
use serde_json::{Value, json};
use std::fs;
use support::{
    Package,
    remote::{enter, finish, kept, local_monitor, shows},
    view::{Page, got},
    web::{pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

const SMALLEST: usize = 1_048_576;
const LARGEST: usize = 67_108_864;

/// The size of the web view, which a session has before it is shown too.
const SIZE: (u16, u16) = (80, 24);

/// What the web view says in place of the session.
const TOO_LARGE: &str = "This session's screen is too large to show here";

/// The session `Large`: it writes what the test puts in `$HOME/Large.write`,
/// byte for byte and once, and keeps what it is sent in `$HOME/Large.got`.
#[cfg(windows)]
const PROGRAM: &str = "writing Large";
#[cfg(unix)]
const PROGRAM: &str = "printf '\\033]7501;state=working\\033\\\\\\033]2;Large\\007'; \
     stty raw -echo; cat </dev/tty >\"$HOME/Large.got\" & \
     until [ -e \"$HOME/finish\" ]; do \
     if [ -e \"$HOME/Large.write\" ]; then mv \"$HOME/Large.write\" \"$HOME/Large.writing\"; \
     cat \"$HOME/Large.writing\"; fi; \
     sleep 0.05; done; kill $!";

/// A character of four bytes that takes no cell: it is drawn with the one
/// before it.
const MARK: &str = "\u{e0100}";
/// Characters of one cell, each a byte longer than the one before.
const LETTERS: [&str; 4] = ["x", "\u{e9}", "\u{e01}", "\u{10300}"];

/// One cell that takes `more` bytes more than the letter `x`.
fn cell(more: usize) -> String {
    LETTERS[more % MARK.len()].to_owned() + &MARK.repeat(more / MARK.len())
}

/// The rows of history the session has, the oldest first.
const HISTORY: [&str; 3] = ["older-1", "older-2", "older-3"];
/// The rows that most of the picture's bytes are in, and how many cells of
/// each hold them.
const FILLED: usize = 10;
const CELLS: usize = 70;
/// The most bytes of cells that the session writes at once: half of what
/// may wait for a web view, which with their places stays well below that.
const AT_ONCE: usize = 1 << 19;

/// The session, as the test has it draw. Its normal screen, which a
/// restoration holds too, takes the bytes. Over it is the alternate screen
/// with one short text, so that what is drawn stays small.
struct Large<'a> {
    package: &'a Package,
    session: String,
    /// How often it drew, which its text and its title say.
    step: u32,
}

impl Large<'_> {
    /// Has it write `output` on the normal screen, and then its next step's
    /// text on the alternate one.
    fn writes(&mut self, output: &str) {
        self.step += 1;
        let text = self.text();
        session_text(&text);
        let home = self.package.isolation.home();
        let staged = home.join("Large.write.new");
        let written =
            format!("\x1b[?1049l{output}\x1b[24;1H\x1b[?1049h\x1b[H{text}\x1b]2;{text}\x07");
        fs::write(&staged, written).unwrap();
        fs::rename(staged, home.join("Large.write")).unwrap();
    }

    /// Always as long, so that it changes no size.
    fn text(&self) -> String {
        format!("LARGE STEP {:02}", self.step)
    }

    /// Has it put [`HISTORY`] in its history, and then fill cells with
    /// `each` marks while `page` shows it. It writes no more at once than may
    /// wait for a web view that is slow to draw, 1 MiB: past that the page
    /// would have a `show` that it did not ask for (#2548).
    fn fills(&mut self, page: &mut Page, each: usize) {
        // The rows that the line feeds scroll off are the first ones.
        let history = HISTORY.join("\r\n") + "\x1b[24;1H" + &"\n".repeat(HISTORY.len());
        self.writes(&format!("\x1b[H{history}\x1b[H{}", cell(0)));
        self.followed(page);
        let filled = cell(each * MARK.len());
        let cells: Vec<_> = (0..FILLED * CELLS)
            .map(|at| format!("\x1b[{};{}H{filled}", 2 + at / CELLS, 1 + at % CELLS))
            .collect();
        for part in cells.chunks((AT_ONCE / filled.len()).max(1)) {
            self.writes(&part.concat());
            self.followed(page);
        }
    }

    /// Has the first cell take `more` bytes more than a letter.
    fn stretches(&mut self, more: usize) {
        self.writes(&format!("\x1b[H{}", cell(more)));
    }

    /// Selects it again in `page` with the request number `id`, and gives
    /// the restoration of the `show` with the number `restoration`, which
    /// is drawn whole.
    fn shown(&self, page: &mut Page, id: u64, restoration: u64) -> Vec<u8> {
        assert_eq!(page.selects(id, &self.session), Value::Null);
        self.drawn(page, restoration)
    }

    /// The restoration of the `show` with the number `restoration`, once
    /// `page` has drawn all of it.
    fn drawn(&self, page: &mut Page, restoration: u64) -> Vec<u8> {
        page.until("the show", |page| page.show["restoration"] == restoration);
        page.receives(&self.text());
        page.acks();
        assert!(page.shows(&self.text()), "{:?}", page.rows());
        let from = page.bytes.len() - usize::try_from(page.drawn).unwrap();
        let bytes = page.bytes[from..].to_vec();
        page.bytes.clear();
        bytes
    }

    /// Waits until `page` drew the step as something that its session
    /// wrote, not as a `show`. So each `show` is one that the test asked
    /// for, and what it types names the one that the page is at.
    fn followed(&self, page: &mut Page) {
        let show = page.show.clone();
        page.receives(&self.text());
        assert_eq!(page.show, show, "a show that nobody asked for");
        page.bytes.clear();
    }
}

/// Which rows of [`HISTORY`] `restoration` holds. They come before the
/// screen, and so within its first bytes.
fn history(restoration: &[u8]) -> Vec<&'static str> {
    let first = String::from_utf8_lossy(&restoration[..1024]);
    let held = HISTORY.into_iter().filter(|row| first.contains(row));
    held.collect()
}

/// How many bytes of `restoration`, which holds all of [`HISTORY`], are for
/// it: from its oldest row to the screen's first one.
fn history_bytes(restoration: &[u8]) -> usize {
    let first = String::from_utf8_lossy(&restoration[..1024]);
    let at = |text: &str| first.find(text).expect("the restoration's beginning");
    at("\x1b[1;1H\x1b[0mx") - at("\x1b[0molder-1")
}

/// The `selection` of a session that is shown.
fn live(session: &str, older_omitted: bool) -> Value {
    json!({
        "type": "selection", "session": session, "view": "live", "control": "controlling",
        "message": null, "older_omitted": older_omitted,
    })
}

/// WLIM-06 with `web.limits.show_bytes` at `limit`, and `rest` as the rest
/// of the configuration; `also` is done while the session is too large.
fn at(limit: usize, rest: &str, also: impl FnOnce(&Package, &str)) {
    let package = Package::new();
    HISTORY.into_iter().for_each(session_text);
    let session = kept(&package, PROGRAM);
    let web = unhurried(
        &package,
        &format!("web.limits.show_bytes = {limit}\n{rest}"),
    );
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, SIZE.0, SIZE.1);
    assert_eq!(page.selects(1, &session), Value::Null);
    page.until("the show", |page| page.show["restoration"] == 1);
    page.acks();
    let mut large = Large {
        package: &package,
        session: session.clone(),
        step: 0,
    };

    // Everything but the first cell, a little under the limit.
    let each = (limit - 65_536) / (FILLED * CELLS * MARK.len());
    large.fills(&mut page, each);
    let base = large.shown(&mut page, 2, 2);
    assert_eq!(history(&base), HISTORY);
    let room = limit - base.len();
    let older = history_bytes(&base);

    // Exactly at the limit, history and all: nothing is left out.
    large.stretches(room);
    large.followed(&mut page);
    let whole = large.shown(&mut page, 3, 3);
    assert_eq!((whole.len(), history(&whole)), (limit, HISTORY.to_vec()));
    assert_eq!(page.selection, live(&session, false));

    // One byte over: the oldest row is left out whole, and that is said.
    large.stretches(room + 1);
    large.followed(&mut page);
    let cut = large.shown(&mut page, 4, 4);
    assert_eq!(history(&cut), HISTORY[1..]);
    assert_eq!(page.selection, live(&session, true));
    let row = limit + 1 - cut.len();
    assert!((8..64).contains(&row), "a row of {row} bytes");

    // The screen alone, exactly at the limit: none of the history came.
    large.stretches(room + older);
    large.followed(&mut page);
    let alone = large.shown(&mut page, 5, 5);
    assert_eq!((alone.len(), history(&alone)), (limit, vec![]));
    assert_eq!(page.selection, live(&session, true));
    page.reaches(&package, "Large", (5, "a"), "a");

    // One byte over: nothing of it is sent, the web view is told why, and
    // what is typed and pasted there reaches no session.
    large.stretches(room + older + 1);
    large.followed(&mut page);
    assert_eq!(page.selects(6, &session), Value::Null);
    page.until("the words", |page| page.selection["view"] == "too_large");
    let told = json!({
        "type": "selection", "session": session, "view": "too_large",
        "control": "controlling", "message": TOO_LARGE, "older_omitted": false,
    });
    assert_eq!(page.selection, told);
    page.types(5, "UNSEEN-KEYS");
    let unavailable = json!({ "code": "unavailable", "text": null });
    assert_eq!(page.pastes(7, &session, 5, "UNSEEN-PASTE"), unavailable);
    page.caught_up();
    assert_eq!(page.show["restoration"], 5);
    assert!(page.bytes.is_empty(), "something of the session was sent");

    // It fits again: it is shown, with nothing asked for.
    large.stretches(room + older);
    let again = large.drawn(&mut page, 6);
    assert_eq!(again.len(), limit);
    assert_eq!(page.selection, live(&session, true));
    page.reaches(&package, "Large", (6, "b"), "ab");

    // It is too large once more.
    large.stretches(room + older + 1);
    large.followed(&mut page);
    assert_eq!(page.selects(8, &session), Value::Null);
    page.until("the words", |page| page.selection["view"] == "too_large");
    also(&package, &large.text());
    assert_eq!(got(&package, "Large"), "ab");

    let log = web.log();
    for text in ["LARGE STEP", "older-", "UNSEEN", MARK] {
        assert!(!log.contains(text), "{text} is in the log");
    }
    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// WLIM-06 (LK31, M16) at the setting's smallest value: 1 MiB. While the
/// session is too large for the web view, a monitor in a terminal shows it.
#[test]
fn wlim_06_a_session_over_the_smallest_limit_is_cut_or_said_to_be_too_large() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    at(SMALLEST, "", |package, text| {
        let mut monitor = local_monitor(package);
        enter(&mut monitor, text);
        shows(&mut monitor, text);
        assert!(!monitor.screen().contains(TOO_LARGE));
    });
}

/// What the monitor library may take for a screen of 64 MiB: it counts more
/// for each mark than the mark's bytes. The limits in time are for a
/// machine that is slow with so much.
const ROOM: &str = "\
monitor.limits.memory.total_bytes = 4294967296
monitor.limits.memory.client_bytes = 2147483648
monitor.limits.deadlines.load_ms = 600000
monitor.limits.deadlines.start_ms = 600000
monitor.limits.deadlines.operation_ms = 600000
monitor.limits.deadlines.restoration_stall_ms = 600000
monitor.limits.deadlines.delivery_stall_ms = 600000
";

/// WLIM-06 (LK31, M16) at the setting's largest value: 64 MiB.
#[test]
fn wlim_06_a_session_over_the_largest_limit_is_cut_or_said_to_be_too_large() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    at(LARGEST, ROOM, |_, _| {});
}
