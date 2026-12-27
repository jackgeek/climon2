//! #1339 (spec #1300): a web view shows one session over its socket, at
//! the Web layer: the packaged web monitor beside real sessions, and a
//! browser stand-in, with no browser. The scenarios are WTERM-04, for a
//! switch and a change of size, WTERM-05 for a paste, WMSG-03 for
//! Ctrl+Break, and WTERM-02 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows, from ADR 0012 and from the web view
//! protocol's pages of `session_select`, `paste`, `show`, `ack`, `report` and
//! Terminal bytes, never taken from the code under test. Nothing here
//! needs time to pass.
//!
//! The stand-in draws what it is sent into a terminal model of its own
//! (`support/view.rs`), and holds every byte it is sent to its own list of
//! what may pass. Falling behind is `web_slow.rs`'s. Reconnecting, the
//! other case of WTERM-04, comes with its own ticket, as does what the page
//! does with what it is sent.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    blanket::web::session_text,
    browser_signin::{Heard, VIOLATION},
    give_up, rerun_outside,
};
use serde_json::{Value, json};
use std::fs;
use support::{
    Package,
    remote::{finish, kept, watched},
    view::{Page, broken, gets, got, says},
    web::{pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// What a program says of one Ctrl+Break: nothing where a session's
/// terminal has none (`broken`).
const ONE_BREAK: &str = if cfg!(windows) { "break " } else { "" };

/// WTERM-04 (B, BH) for a choice, a change of size and a switch, with
/// the painting of each restoration delayed and keys typed throughout.
/// Each is one `show` with a higher number at exactly the reported size,
/// and nothing of the picture before remains in the one after. What is
/// typed before a restoration is acknowledged whole reaches no session,
/// nor does anything typed for the `show` of another session. Keys typed
/// over a change of size reach the session in order and once when the new
/// restoration is ready, and a mouse report made then does not (owner's
/// decision on #1339). A session that is not listed is gone, and a web
/// view that drew nothing cannot have typed. What two web views do with
/// one session is `web_share.rs`'s.
#[test]
fn wterm_04_each_change_is_one_show_and_only_current_input_reaches_a_session() {
    if rerun_outside() {
        return;
    }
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

    // What another web view never drew, it cannot have typed on.
    let mut other = Page::open(&browser, 90, 20);
    other.caught_up();
    assert_eq!(other.show, Value::Null);
    assert_eq!(other.selection["session"], Value::Null);
    other.types(1, "never");
    // What the web monitor tells a web view at its start may still be on
    // its way: the close comes after it, and nothing comes after the close.
    let closed = (0..64).find_map(|_| match other.view.hear() {
        Heard::Frame(frame) => frame.close_code(),
        Heard::Ended => panic!("no close"),
    });
    assert_eq!(closed, Some(VIOLATION));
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
    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// WMSG-03 and WTERM-04 for Ctrl+Break (#2373). Pressed on the picture that
/// a web view shows, it reaches that session's program once on Windows,
/// between the keys before and after it, and as no byte. Made before the
/// picture is whole, or for the `show` of a session shown before, it reaches
/// no program, then or later. A session on macOS or Linux has no Ctrl+Break:
/// nothing happens there, and the session goes on.
#[test]
fn wmsg_03_ctrl_break_reaches_the_program_of_the_session_shown_once() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.shown(1, &alpha, (120, 40), "SIZE 40 120");
    page.breaks(1);
    page.acks();
    page.controls();
    page.types(1, "a");
    gets(&package, "Alpha", "a");
    assert_eq!(broken(&package, "Alpha"), "", "made before it was drawn");
    page.breaks(1);
    give_up::wait_for("the program's Ctrl+Break", || {
        (broken(&package, "Alpha") == ONE_BREAK).then_some(())
    });
    page.types(1, "b");
    gets(&package, "Alpha", "ab");

    assert_eq!(page.selects(2, &beta), Value::Null);
    page.breaks(1);
    page.shown(2, &beta, (120, 40), "SIZE 40 120");
    page.breaks(1);
    page.acks();
    page.controls();
    page.breaks(1);
    page.types(2, "c");
    gets(&package, "Beta", "c");
    assert_eq!(broken(&package, "Beta"), "");
    assert_eq!(broken(&package, "Alpha"), ONE_BREAK);
    assert_eq!(got(&package, "Alpha"), "ab");
    assert_eq!(page.discarded, 0, "what is dropped is not said");

    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// WTERM-05 for a paste, with no browser: it reaches the session as
/// one text with a carriage return for each line end and no other control,
/// bracketed by the monitor library only once the program asked for that,
/// and before what is typed after it. One made on a picture that is not the
/// session's as it is now is refused and reaches nothing.
#[test]
fn wterm_05_a_paste_is_bracketed_as_the_program_asked() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.shown(1, &alpha, (120, 40), "SIZE 40 120");
    let unavailable = json!({ "code": "unavailable", "text": null });
    assert_eq!(page.pastes(2, &alpha, 1, "early"), unavailable);
    page.acks();
    assert_eq!(page.pastes(3, &alpha, 1, "one\r\ntwo\n"), Value::Null);
    page.types(1, "k");
    gets(&package, "Alpha", "one\rtwo\rk");

    says(&package, "Alpha", "\u{1b}[?2004hbracketed");
    page.until("the mode", |page| page.shows("bracketed"));
    assert_eq!(page.pastes(4, "0000", 1, "stray"), unavailable);
    assert_eq!(page.pastes(5, &alpha, 1, "a\u{1b}[201~b"), Value::Null);
    page.types(1, "z");
    let bracketed = "\u{1b}[200~a[201~b\u{1b}[201~";
    gets(&package, "Alpha", &format!("one\rtwo\rk{bracketed}z"));

    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// What the hostile session writes, once for `mark`: every kind of
/// sequence that asks for something outside its grid, between two texts
/// that are shown. Each is written as `printf` takes it.
fn hostile(mark: &str) -> Vec<String> {
    let sequences = [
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
    ];
    let mut written = vec![format!("BEGIN-{mark}")];
    written.extend(sequences.map(str::to_owned));
    written.push(format!("END-{mark}"));
    written
}

/// A kept session that writes what [`hostile`] gives, once as it starts and
/// once more when `$HOME/again` is there.
#[cfg(unix)]
fn writing_hostile(package: &Package) -> String {
    let [first, live] = ["FIRST", "LIVE"].map(|mark| {
        let written = hostile(mark).into_iter();
        let written = written.map(|sequence| format!("printf '{sequence}'; "));
        written.collect::<String>()
    });
    let script = format!(
        "stty raw -echo; {first}until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/again\" ]; then rm \"$HOME/again\"; {live}fi; \
         sleep 0.05; done"
    );
    kept(package, &script)
}

/// A kept session that writes what [`hostile`] gives, once as it starts and
/// once more when `$HOME/again` is there.
#[cfg(windows)]
fn writing_hostile(package: &Package) -> String {
    for (name, mark) in [("hostile-1", "FIRST"), ("hostile-2", "LIVE")] {
        let written: Vec<u8> = hostile(mark).iter().flat_map(|one| printed(one)).collect();
        fs::write(package.isolation.home().join(name), written).unwrap();
    }
    kept(package, "hostile")
}

/// The bytes that `printf` writes of `format`: of its escapes there are only
/// `\\` and three octal digits here.
#[cfg(windows)]
fn printed(format: &str) -> Vec<u8> {
    let (mut bytes, mut rest) = (Vec::new(), format.as_bytes());
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        if byte != b'\\' {
            bytes.push(byte);
        } else if let Some(after) = rest.strip_prefix(b"\\") {
            bytes.push(b'\\');
            rest = after;
        } else {
            let (digits, after) = rest.split_at(3);
            let digits = std::str::from_utf8(digits).unwrap();
            bytes.push(u8::from_str_radix(digits, 8).unwrap());
            rest = after;
        }
    }
    bytes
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
    if rerun_outside() {
        return;
    }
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
    let session = writing_hostile(&package);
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

    web.stopped();
    finish(&package);
    package.assert_clean();
}
