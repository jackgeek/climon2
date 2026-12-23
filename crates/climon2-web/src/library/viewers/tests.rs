// WTERM-04 and WTERM-02 of the web monitor acceptance documents, in the
// crate: what a web view draws and what of its input reaches a session,
// against a monitor library that the test plays. Each expectation is
// written from ADR 0012, ADR 0019, the web view protocol's pages for
// `show`, `selection` and Terminal bytes, and the owner's decision on
// #1339 that keys typed over a change of size are kept.
use super::*;
use crate::{
    asked::{Code, Refusal},
    showing::{Line, Said, tests::VIEWED},
};
use serde_json::json;

const SESSION: &str = "0b7c";
const OTHER: &str = "0b7d";
/// The size of [`VIEWED`].
const SIZE: (u16, u16) = (80, 24);
const BUDGET: usize = 4096;

/// The monitor library, as a test plays it.
#[derive(Default)]
struct Played {
    joined: u32,
    /// Everything that was asked of it, in order.
    log: Vec<String>,
    stands: BTreeMap<u32, Standing>,
    restores: BTreeMap<u32, Result<Restored, Unrestored>>,
    heard: Vec<Heard>,
    /// What the next `select` is refused with.
    refuses: Option<Code>,
    /// How the web views presented their sessions each time the library
    /// was told that one of them drew its picture whole.
    seen: Vec<String>,
}

impl Played {
    fn asked(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
}

/// What `views` answer the library for `holder`, as it is when asked.
fn answered(views: &Viewers<u32>, holder: u32) -> String {
    let mut viewers = views.views.values();
    let viewer = viewers.find(|viewer| viewer.holder == holder).unwrap();
    format!(
        "{:?} {} {:?}",
        viewer.presence(),
        viewer.focused(),
        viewer.size()
    )
}

impl Sessions for Played {
    type Holder = u32;

    fn join(&mut self) -> u32 {
        self.joined += 1;
        self.log.push(format!("join {}", self.joined));
        self.joined
    }

    fn part(&mut self, holder: u32) {
        self.log.push(format!("part {holder}"));
    }

    fn select(&mut self, holder: u32, session: &str, _: &Viewers<u32>) -> Answer {
        self.log.push(format!("select {holder} {session}"));
        match self.refuses.take() {
            Some(code) => Err(Refusal { code, text: None }),
            None => Ok(()),
        }
    }

    fn take(&mut self, holder: u32, _: &Viewers<u32>) {
        self.log.push(format!("take {holder}"));
    }

    fn resize(&mut self, holder: u32, views: &Viewers<u32>) {
        self.log
            .push(format!("resize {holder}: {}", answered(views, holder)));
    }

    fn typed(&mut self, holder: u32, kind: Kind, bytes: Vec<u8>, views: &Viewers<u32>) {
        let bytes = String::from_utf8(bytes).unwrap();
        let answered = answered(views, holder);
        self.log
            .push(format!("{kind:?} {holder} {bytes}: {answered}"));
    }

    fn step(&mut self, _: &Viewers<u32>) {}

    fn seen(&mut self, views: &Viewers<u32>) {
        let seen: Vec<_> = views.views.values().map(Viewer::presence).collect();
        self.seen.push(format!("{seen:?}"));
    }

    fn heard(&mut self) -> Vec<Heard> {
        std::mem::take(&mut self.heard)
    }

    fn standing(&self, holder: u32) -> Standing {
        self.stands.get(&holder).cloned().unwrap_or_default()
    }

    fn restoration(&mut self, holder: u32, budget: usize) -> Result<Restored, Unrestored> {
        self.log.push(format!("restoration {holder} {budget}"));
        self.restores
            .get(&holder)
            .cloned()
            .unwrap_or(Err(Unrestored::Nothing))
    }
}

/// A web monitor with one web view, which said `hello` as [`VIEWED`].
struct Shown {
    played: Played,
    views: Viewers<u32>,
    exchange: Exchange,
    line: Line,
}

/// A session that this web monitor controls in `period`.
fn controlled(session: &str, period: Period) -> Standing {
    Standing {
        session: Some(session.to_owned()),
        view: "live",
        control: Some("controlling"),
        message: None,
        period: Some(period),
        restoring: false,
    }
}

fn restored(size: (u16, u16), bytes: &[u8]) -> Result<Restored, Unrestored> {
    Ok(Restored {
        size,
        bytes: bytes.to_vec(),
        older_omitted: false,
    })
}

fn keys(restoration: u32, bytes: &str) -> Ask {
    Ask::Typed {
        restoration,
        kind: Kind::Keys,
        bytes: bytes.as_bytes().to_vec(),
    }
}

fn pointer(restoration: u32, bytes: &str) -> Ask {
    Ask::Typed {
        restoration,
        kind: Kind::Pointer,
        bytes: bytes.as_bytes().to_vec(),
    }
}

impl Shown {
    fn new() -> Self {
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let mut shown = Self {
            played: Played::default(),
            views: Viewers::new(BUDGET),
            exchange,
            line,
        };
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            ["join 1", "resize 1: Covered true Some((80, 24))"]
        );
        shown
    }

    fn turn(&mut self) {
        self.views.turn(&mut self.played, &self.exchange);
    }

    /// The web view asks `asks`, and a turn does them. What was asked of
    /// the library by it.
    fn asks(&mut self, asks: impl IntoIterator<Item = Ask>) -> Vec<String> {
        asks.into_iter().for_each(|ask| self.line.ask(ask));
        self.turn();
        self.played.asked()
    }

    /// Everything that waits for the web view of its session: each `show`
    /// as its message, and the bytes after it as text.
    fn said(&self) -> Vec<String> {
        let said = std::iter::from_fn(|| self.line.next());
        said.map(|said| match said {
            Said::Show { message, .. } => message,
            Said::Bytes(bytes) => String::from_utf8(bytes).unwrap(),
        })
        .collect()
    }

    /// The session `session` is controlled in `period` and restores at
    /// `size` to `bytes`.
    fn stands(&mut self, session: &str, period: Period, size: (u16, u16), bytes: &str) {
        self.played.stands.insert(1, controlled(session, period));
        self.played
            .restores
            .insert(1, restored(size, bytes.as_bytes()));
    }

    /// The web view chose [`SESSION`], which is controlled and restored at
    /// its size, and it was sent the `show` with the number 1.
    fn selected() -> Self {
        let mut shown = Self::new();
        assert_eq!(
            shown.asks([Ask::Select(SESSION.to_owned())]),
            ["select 1 0b7c"]
        );
        assert_eq!(shown.line.answer(), Some(Ok(())));
        shown.stands(SESSION, (1, 1), SIZE, "restored");
        shown.turn();
        assert_eq!(shown.played.asked(), [format!("restoration 1 {BUDGET}")]);
        assert_eq!(
            shown.said(),
            [show(1, SESSION, SIZE), "restored".to_owned()]
        );
        shown
    }

    /// The same, and the web view drew the restoration whole.
    fn painted() -> Self {
        let mut shown = Self::selected();
        assert_eq!(shown.asks([Ask::Painted(1)]), [""; 0]);
        // The library heard at once that the session is seen.
        assert_eq!(std::mem::take(&mut shown.played.seen), ["[Viewed]"]);
        shown
    }

    /// The size the web view reports changes to `size`.
    fn resizes(&mut self, size: (u16, u16)) -> Vec<String> {
        let report = Report {
            size: Some(size),
            ..VIEWED
        };
        self.asks([Ask::Report(report)])
    }

    /// The library says that the last restoration of `session` is one no
    /// more, and a turn hears it.
    fn superseded(&mut self, session: &str) -> Vec<String> {
        self.played
            .heard
            .push(Heard::Superseded(session.to_owned()));
        self.turn();
        self.played.asked()
    }

    fn presence(&self) -> Presence {
        self.views.views.values().next().unwrap().presence()
    }
}

/// The `show` message of the protocol.
fn show(restoration: u32, session: &str, (columns, rows): (u16, u16)) -> String {
    let show = json!({
        "type": "show", "restoration": restoration, "session": session,
        "columns": columns, "rows": rows,
    });
    show.to_string()
}

fn selection(line: &Line) -> Value {
    serde_json::from_str(&line.selection()).unwrap()
}

/// A session that is chosen is shown once this web monitor controls it,
/// at exactly the size its web view reported: a restoration at another
/// size is not shown, and the one that supersedes it is. The restoration
/// is asked for with the budget of a `show`.
#[test]
fn wterm_04_a_show_is_at_exactly_the_reported_size() {
    let mut shown = Shown::new();
    assert_eq!(
        shown.asks([Ask::Select(SESSION.to_owned())]),
        ["select 1 0b7c"]
    );
    // Chosen, and not controlled yet: nothing is restored.
    let mut acquiring = controlled(SESSION, (1, 1));
    (acquiring.control, acquiring.period) = (Some("acquiring"), None);
    shown.played.stands.insert(1, acquiring);
    shown.turn();
    assert_eq!(shown.played.asked(), [""; 0]);
    assert_eq!(selection(&shown.line)["control"], "acquiring");
    // Controlled at the size it had before.
    shown.stands(SESSION, (1, 1), (132, 43), "wide");
    shown.turn();
    assert_eq!(shown.played.asked(), [format!("restoration 1 {BUDGET}")]);
    assert_eq!(shown.said(), [""; 0], "another size than was reported");
    shown.turn();
    assert_eq!(shown.played.asked(), [""; 0], "it is asked for once");
    for near in [(80, 25), (81, 24)] {
        shown.played.restores.insert(1, restored(near, b"near"));
        assert_eq!(shown.superseded(SESSION).len(), 1);
        assert_eq!(shown.said(), [""; 0], "{near:?}");
    }
    shown.played.restores.insert(1, restored(SIZE, b"fits"));
    assert_eq!(shown.superseded(SESSION).len(), 1);
    assert_eq!(shown.said(), [show(1, SESSION, SIZE), "fits".to_owned()]);
    assert_eq!(selection(&shown.line)["control"], "controlling");
    shown.turn();
    assert_eq!(shown.played.asked(), [""; 0], "one show");
    assert_eq!(shown.said(), [""; 0]);
}

/// A web view that reported no size is shown nothing.
#[test]
fn wterm_04_a_web_view_without_a_size_is_shown_nothing() {
    let mut shown = Shown::selected();
    let hidden = Report {
        size: None,
        ..VIEWED
    };
    assert_eq!(
        shown.asks([Ask::Report(hidden)]).len(),
        1,
        "the library hears of it"
    );
    assert_eq!(shown.superseded(SESSION), [""; 0]);
    assert_eq!(shown.said(), [""; 0]);
    // Once it has one again, it is shown its session.
    assert_eq!(shown.resizes(SIZE).len(), 2);
    assert_eq!(
        shown.said(),
        [show(2, SESSION, SIZE), "restored".to_owned()]
    );
}

/// Until a web view has drawn its restoration whole, its session is
/// covered for the library, and nothing it sends reaches the session.
/// After that its report is what the library is answered, and input for
/// the `show` it drew is handed on. Input for any other number is dropped.
#[test]
fn wterm_04_input_is_dropped_until_the_restoration_is_drawn_whole() {
    let mut shown = Shown::selected();
    assert_eq!(shown.presence(), Presence::Covered);
    assert_eq!(shown.asks([keys(1, "early"), pointer(1, "early")]), [""; 0]);
    // A `show` it was never sent is none it drew.
    assert_eq!(
        shown.asks([Ask::Painted(2), keys(1, "a"), keys(2, "a")]),
        [""; 0]
    );
    assert_eq!(shown.presence(), Presence::Covered);
    assert_eq!(shown.played.seen, [""; 0], "nothing became whole");
    let asked = shown.asks([Ask::Painted(1), keys(1, "ls"), pointer(1, "M")]);
    let answered = "Viewed true Some((80, 24))";
    assert_eq!(
        asked,
        [
            format!("Keys 1 ls: {answered}"),
            format!("Pointer 1 M: {answered}")
        ]
    );
    assert_eq!(
        shown.asks([keys(0, "a"), pointer(0, "a"), pointer(2, "a")]),
        [""; 0]
    );
    assert_eq!(shown.asks([keys(2, "a")]), [""; 0]);

    // What it reports is what the library is answered from then on.
    let glanced = Report {
        presence: Presence::Glanced,
        focused: false,
        ..VIEWED
    };
    shown.asks([Ask::Report(glanced)]);
    let asked = shown.asks([keys(1, "x")]);
    assert_eq!(asked, ["Keys 1 x: Glanced false Some((80, 24))"]);
}

/// A change of size restores the session again within its control period.
/// Keys typed on the picture before it, or on the new one before it is
/// drawn, are handed to the library, for which the session is seen and
/// not viewed until the new picture is whole. A mouse report made on
/// either is dropped until then. The same holds over a second change.
#[test]
fn wterm_04_keys_typed_over_a_change_of_size_are_kept_and_mouse_reports_are_not() {
    let mut shown = Shown::painted();
    let asked = shown.resizes((100, 30));
    assert_eq!(asked[0], "resize 1: Viewed true Some((100, 30))");
    assert_eq!(asked.len(), 2, "and the restoration, still at the old size");
    assert_eq!(shown.said(), [""; 0]);
    // The picture is whole and its size is old: keys are still for it.
    // A mouse report is for no cell of the size the web view has now.
    let asked = shown.asks([keys(1, "a"), pointer(1, "M")]);
    assert_eq!(asked, ["Keys 1 a: Viewed true Some((100, 30))"]);

    shown.stands(SESSION, (1, 1), (100, 30), "resized");
    assert_eq!(shown.superseded(SESSION).len(), 1);
    assert_eq!(
        shown.said(),
        [show(2, SESSION, (100, 30)), "resized".to_owned()]
    );
    assert_eq!(shown.presence(), Presence::Glanced);
    let asked = shown.asks([keys(1, "b"), keys(2, "c"), pointer(1, "M"), pointer(2, "M")]);
    let answered = "Glanced true Some((100, 30))";
    assert_eq!(
        asked,
        [
            format!("Keys 1 b: {answered}"),
            format!("Keys 1 c: {answered}")
        ]
    );
    assert_eq!(shown.asks([keys(0, "z"), keys(3, "z")]), [""; 0]);

    // A second change before the first was drawn.
    shown.resizes((90, 20));
    shown.stands(SESSION, (1, 1), (90, 20), "again");
    shown.superseded(SESSION);
    assert_eq!(
        shown.said(),
        [show(3, SESSION, (90, 20)), "again".to_owned()]
    );
    assert_eq!(shown.presence(), Presence::Glanced);
    let asked = shown.asks([keys(1, "d"), keys(2, "e"), keys(3, "f"), pointer(3, "M")]);
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert_eq!(shown.played.seen, [""; 0]);
    // The one before is drawn too late to count.
    assert_eq!(
        shown.asks([Ask::Painted(2), pointer(2, "M"), pointer(3, "M")]),
        [""; 0]
    );
    assert_eq!(shown.presence(), Presence::Glanced);

    // Drawn whole: viewed again, and what was typed before it is old.
    let asked = shown.asks([Ask::Painted(3), pointer(3, "M"), keys(3, "g"), keys(2, "h")]);
    let answered = "Viewed true Some((90, 20))";
    assert_eq!(
        asked,
        [
            format!("Pointer 1 M: {answered}"),
            format!("Keys 1 g: {answered}")
        ]
    );
}

/// A web view that covers its session reports so over a change of size
/// too: what it is seen as is never more than it reported.
#[test]
fn wterm_04_a_change_of_size_never_shows_more_than_was_reported() {
    let mut shown = Shown::painted();
    let covered = Report {
        presence: Presence::Covered,
        size: Some((100, 30)),
        ..VIEWED
    };
    shown.asks([Ask::Report(covered)]);
    shown.stands(SESSION, (1, 1), (100, 30), "resized");
    shown.superseded(SESSION);
    assert_eq!(shown.said().len(), 2);
    assert_eq!(shown.presence(), Presence::Covered);
}

/// Keys count from a picture that was drawn whole. Over a change of size
/// that began before the first picture was drawn, nothing is kept.
#[test]
fn wterm_04_nothing_is_kept_over_a_change_of_size_of_a_picture_that_was_never_whole() {
    let mut shown = Shown::selected();
    shown.resizes((100, 30));
    shown.stands(SESSION, (1, 1), (100, 30), "resized");
    shown.superseded(SESSION);
    assert_eq!(shown.said()[0], show(2, SESSION, (100, 30)));
    assert_eq!(shown.presence(), Presence::Covered);
    assert_eq!(
        shown.asks([keys(1, "a"), keys(2, "b"), pointer(2, "M")]),
        [""; 0]
    );
    assert_eq!(shown.asks([Ask::Painted(2), keys(1, "a")]), [""; 0]);
    assert_eq!(shown.asks([keys(2, "b")]).len(), 1);
}

/// What begins anew: a `show` of another session, of the same session in
/// another control period, at the same size again, or after the web view
/// fell behind. Its number is higher, and input for any `show` before it
/// is dropped, before and after the new one is drawn.
#[test]
fn wterm_04_input_for_an_older_restoration_reaches_no_session() {
    type Change = fn(&mut Shown);
    let changes: [(&str, &str, Change); 4] = [
        ("a switch", OTHER, |shown| {
            let mut acquiring = controlled(OTHER, (1, 1));
            (acquiring.control, acquiring.period) = (Some("acquiring"), None);
            shown.played.stands.insert(1, acquiring);
            assert_eq!(
                shown.asks([Ask::Select(OTHER.to_owned())]),
                ["select 1 0b7d"]
            );
            assert_eq!(shown.presence(), Presence::Covered, "from the choice on");
            assert_eq!(shown.asks([keys(1, "old")]), [""; 0]);
            shown.stands(OTHER, (1, 1), (100, 30), "other");
            shown.resizes((100, 30));
        }),
        ("another control period", SESSION, |shown| {
            shown.resizes((100, 30));
            shown.stands(SESSION, (1, 2), (100, 30), "taken again");
            shown.turn();
        }),
        ("another generation", SESSION, |shown| {
            shown.resizes((100, 30));
            shown.stands(SESSION, (2, 1), (100, 30), "taken again");
            shown.turn();
        }),
        ("falling behind", SESSION, |shown| {
            shown.resizes((100, 30));
            shown.stands(SESSION, (1, 1), (100, 30), "fresh");
            shown.asks([Ask::CaughtUp]);
        }),
    ];
    for (why, session, change) in changes {
        let mut shown = Shown::painted();
        change(&mut shown);
        shown.played.asked();
        let said = shown.said();
        assert_eq!(said[0], show(2, session, (100, 30)), "{why}");
        assert_eq!(shown.presence(), Presence::Covered, "{why}");
        assert_eq!(
            shown.asks([keys(1, "old"), pointer(1, "M"), keys(2, "early")]),
            [""; 0]
        );
        let asked = shown.asks([Ask::Painted(2), keys(1, "old"), pointer(1, "M")]);
        assert_eq!(asked, [""; 0], "{why}");
        assert_eq!(shown.asks([keys(2, "new")]).len(), 1, "{why}");
    }

    // The same size again is no change of size.
    let mut shown = Shown::painted();
    assert_eq!(shown.superseded(SESSION).len(), 1);
    assert_eq!(shown.said()[0], show(2, SESSION, SIZE));
    assert_eq!(shown.presence(), Presence::Covered);
    assert_eq!(shown.asks([keys(1, "old"), keys(2, "early")]), [""; 0]);
}

/// A session that this web monitor controls no longer is drawn no longer:
/// its input is dropped at once, and when it is controlled again it is
/// shown anew.
#[test]
fn wterm_04_a_session_that_is_not_controlled_takes_nothing() {
    let mut shown = Shown::painted();
    let mut taken = controlled(SESSION, (1, 1));
    (taken.view, taken.control, taken.period) = ("placeholder", Some("not_controlling"), None);
    shown.played.stands.insert(1, taken);
    assert_eq!(shown.asks([]), [""; 0]);
    assert_eq!(shown.presence(), Presence::Covered);
    assert_eq!(shown.asks([keys(1, "a"), pointer(1, "M")]), [""; 0]);
    assert_eq!(selection(&shown.line)["view"], "placeholder");
    shown.stands(SESSION, (1, 1), SIZE, "back");
    shown.turn();
    assert_eq!(shown.said(), [show(2, SESSION, SIZE), "back".to_owned()]);

    // While the session it controls is restored again, the picture stays.
    let mut shown = Shown::painted();
    let mut restoring = controlled(SESSION, (1, 1));
    (restoring.control, restoring.period, restoring.restoring) = (Some("restoring"), None, true);
    shown.played.stands.insert(1, restoring.clone());
    assert_eq!(shown.asks([keys(1, "a")]).len(), 1);
    assert_eq!(shown.said(), [""; 0]);
    // Another session's restoring keeps nothing of this one.
    restoring.session = Some(OTHER.to_owned());
    shown.played.stands.insert(1, restoring);
    shown.turn();
    assert_eq!(shown.asks([keys(1, "a")]), [""; 0]);
}

/// A restoration and the bytes after it pass the browser filter, which
/// reads them as one stream from the restoration on. A web view gets the
/// bytes of the session it drew a `show` of, until that restoration is
/// superseded, and none of another session.
#[test]
fn wterm_02_everything_a_web_view_draws_passed_the_filter() {
    let mut shown = Shown::new();
    shown.asks([Ask::Select(SESSION.to_owned())]);
    // Bytes that come before any `show` are not for the web view.
    shown
        .played
        .heard
        .push(Heard::Bytes(SESSION.to_owned(), b"before".to_vec()));
    shown.stands(SESSION, (1, 1), SIZE, "a\u{1b}]0;title\u{7}b\u{1b}]52;c;");
    shown.turn();
    assert_eq!(shown.said(), [show(1, SESSION, SIZE), "ab".to_owned()]);
    shown.played.asked();
    // The string that the restoration left open goes on.
    let live = |session: &str, bytes: &str| Heard::Bytes(session.to_owned(), bytes.into());
    shown
        .played
        .heard
        .push(live(SESSION, "secret\u{7}c\u{9b}d"));
    shown.played.heard.push(live(OTHER, "other"));
    shown.played.heard.push(live(SESSION, "\u{1b}"));
    shown
        .played
        .heard
        .push(live(SESSION, "]0;t\u{1b}\\e\u{1b}[m"));
    shown.turn();
    assert_eq!(shown.said().concat(), "cde\u{1b}[m");

    // After the restoration was superseded nothing follows it, and the
    // next `show` begins the stream anew.
    shown.played.heard.push(live(SESSION, "\u{1b}]0;open"));
    shown.played.heard.push(Heard::Superseded(OTHER.to_owned()));
    shown.played.heard.push(live(SESSION, "\u{7}f"));
    shown.turn();
    assert_eq!(shown.said(), ["f"]);
    assert_eq!(
        shown.played.asked(),
        [""; 0],
        "another session's is not its own"
    );
    shown
        .played
        .heard
        .push(Heard::Superseded(SESSION.to_owned()));
    shown.played.heard.push(live(SESSION, "late"));
    shown.turn();
    assert_eq!(shown.said(), [show(2, SESSION, SIZE), "ab".to_owned()]);
    shown.played.heard.push(live(SESSION, "g"));
    shown.turn();
    assert_eq!(shown.said(), [""; 0], "the restoration left a string open");
}

/// A web view is told its `selection` as the protocol has it whenever it
/// is another than the last, and what it is shown follows how the session
/// stands.
#[test]
fn wterm_04_a_selection_is_told_as_the_session_stands() {
    let mut shown = Shown::new();
    assert_eq!(shown.line.selection(), NO_SELECTION);
    shown.asks([Ask::Select(SESSION.to_owned())]);
    let stands = |view, control: Option<&'static str>, message: Option<&str>| Standing {
        session: Some(SESSION.to_owned()),
        view,
        control,
        message: message.map(str::to_owned),
        period: None,
        restoring: false,
    };
    for (standing, view, control, message) in [
        (
            stands("live", Some("acquiring"), None),
            "live",
            json!("acquiring"),
            json!(null),
        ),
        (
            stands("empty", None, Some("Cannot connect")),
            "empty",
            json!(null),
            json!("Cannot connect"),
        ),
        (
            stands("history", Some("history"), None),
            "history",
            json!("history"),
            json!(null),
        ),
    ] {
        shown.played.stands.insert(1, standing);
        shown.turn();
        let told = json!({
            "type": "selection", "session": SESSION, "view": view, "control": control,
            "message": message, "older_omitted": false,
        });
        assert_eq!(selection(&shown.line), told);
        assert_eq!(shown.played.asked(), [""; 0], "nothing to restore");
    }
    // It is put on the line when it changes, and not again.
    let view = *shown.views.views.keys().next().unwrap();
    shown.exchange.select(view, "kept".to_owned());
    shown.turn();
    assert_eq!(shown.line.selection(), "kept");

    // A restoration that left older history out says so.
    shown.played.stands.insert(1, controlled(SESSION, (1, 1)));
    let mut omitted = restored(SIZE, b"new").unwrap();
    omitted.older_omitted = true;
    shown.played.restores.insert(1, Ok(omitted));
    shown.turn();
    assert_eq!(selection(&shown.line)["older_omitted"], true);
    assert_eq!(selection(&shown.line)["view"], "live");

    // No session selected any more.
    shown.played.stands.remove(&1);
    shown.turn();
    assert_eq!(shown.line.selection(), NO_SELECTION);
    shown.played.asked();
    assert_eq!(shown.asks([keys(1, "a")]), [""; 0]);
}

/// A session whose screen alone is larger than a `show` may be is not
/// shown, and its web view is told so. It is asked for again when the web
/// view chooses it again or its restoration is superseded.
#[test]
fn wterm_04_a_session_too_large_for_a_show_is_said_to_be() {
    let mut shown = Shown::painted();
    shown.played.restores.insert(1, Err(Unrestored::TooLarge));
    assert_eq!(shown.superseded(SESSION).len(), 1);
    assert_eq!(shown.said(), [""; 0]);
    assert_eq!(selection(&shown.line)["view"], "too_large");
    assert_eq!(selection(&shown.line)["control"], "controlling");
    assert_eq!(
        shown.asks([keys(1, "a")]),
        [""; 0],
        "what it drew is no picture any more"
    );
    shown.turn();
    assert_eq!(
        shown.played.asked(),
        [""; 0],
        "it is not asked for at every turn"
    );
    shown.played.restores.insert(1, restored(SIZE, b"small"));
    assert_eq!(shown.asks([Ask::Select(SESSION.to_owned())]).len(), 2);
    assert_eq!(shown.said(), [show(2, SESSION, SIZE), "small".to_owned()]);
    assert_eq!(selection(&shown.line)["view"], "live");

    // A session with nothing to restore is shown nothing, and is live.
    shown.played.restores.insert(1, Err(Unrestored::Nothing));
    shown.superseded(SESSION);
    assert_eq!(shown.said(), [""; 0]);
    assert_eq!(selection(&shown.line)["view"], "live");
    // Only a screen that was too large is said to be.
    let mut shown = Shown::painted();
    shown.played.restores.insert(1, Err(Unrestored::TooLarge));
    shown.superseded(SESSION);
    let mut ended = controlled(SESSION, (1, 1));
    (ended.view, ended.period) = ("history", None);
    shown.played.stands.insert(1, ended);
    shown.turn();
    assert_eq!(selection(&shown.line)["view"], "history");
}

/// A `session_select` that the library refuses is answered so, and
/// changes nothing of what the web view draws.
#[test]
fn wmsg_03_a_refused_choice_changes_nothing() {
    let mut shown = Shown::painted();
    shown.played.refuses = Some(Code::Gone);
    assert_eq!(
        shown.asks([Ask::Select(OTHER.to_owned())]),
        ["select 1 0b7d"]
    );
    let refusal = Refusal {
        code: Code::Gone,
        text: None,
    };
    assert_eq!(shown.line.answer(), Some(Err(refusal)));
    assert_eq!(shown.presence(), Presence::Viewed);
    assert_eq!(shown.asks([keys(1, "a")]).len(), 1);
    assert_eq!(shown.said(), [""; 0]);
}

/// Each web view is one holder of the library's from its `hello` until
/// its connection is over, and draws its own session.
#[test]
fn wterm_04_each_web_view_is_a_holder_of_its_own() {
    let mut shown = Shown::painted();
    let second = shown.exchange.line(VIEWED);
    shown.turn();
    assert_eq!(
        shown.played.asked(),
        ["join 2", "resize 2: Covered true Some((80, 24))"]
    );
    second.ask(Ask::Select(OTHER.to_owned()));
    shown.played.stands.insert(2, controlled(OTHER, (5, 1)));
    shown.played.restores.insert(2, restored(SIZE, b"second"));
    shown.turn();
    assert_eq!(
        shown.played.asked(),
        ["select 2 0b7d", &format!("restoration 2 {BUDGET}")]
    );
    // Its numbers are its own.
    assert_eq!(
        second.next().unwrap(),
        Said::Show {
            message: show(1, OTHER, SIZE),
            number: 1,
            restoration: 6,
        }
    );
    let live = |session: &str, bytes: &str| Heard::Bytes(session.to_owned(), bytes.into());
    shown
        .played
        .heard
        .extend([live(OTHER, "two"), live(SESSION, "one")]);
    shown.turn();
    assert_eq!(shown.said(), ["one"]);
    second.next().unwrap();
    assert_eq!(second.next(), Some(Said::Bytes(b"two".to_vec())));
    assert_eq!(shown.asks([keys(1, "mine")]).len(), 1);
    second.ask(keys(1, "early"));
    // What it asked last is done before it parts.
    second.ask(Ask::Painted(1));
    second.ask(keys(1, "last"));
    drop(second);
    shown.turn();
    let asked = shown.played.asked();
    assert_eq!(asked, ["Keys 2 last: Viewed true Some((80, 24))", "part 2"]);
    assert_eq!(shown.views.views.len(), 1);
    assert_eq!(
        shown.played.seen,
        ["[Viewed, Viewed]"],
        "before its last keys"
    );
    shown.turn();
    assert_eq!(shown.played.asked(), [""; 0]);
}

/// A session that could not be taken when its user chose it, because it
/// was not connected yet, is taken once it shows the placeholder, and
/// that is asked once. A session that is already being taken, a choice
/// that was refused, and a session that this web monitor lost later are
/// not taken by it.
#[test]
fn wterm_04_a_chosen_session_that_was_not_connected_is_taken_once_it_is() {
    let stands = |view: &'static str, control: Option<&'static str>| Standing {
        view,
        control,
        ..controlled(SESSION, (1, 1))
    };
    let unheld = |view, control| Standing {
        period: None,
        ..stands(view, control)
    };
    let placeholder = unheld("placeholder", Some("not_controlling"));
    // Not connected, then connected: taken, once.
    let mut shown = Shown::new();
    shown.played.stands.insert(1, unheld("empty", None));
    assert_eq!(
        shown.asks([Ask::Select(SESSION.to_owned())]),
        ["select 1 0b7c"]
    );
    shown.turn();
    assert_eq!(shown.played.asked(), [""; 0], "it is waited for");
    shown.played.stands.insert(1, placeholder.clone());
    shown.turn();
    assert_eq!(shown.played.asked(), ["take 1"]);
    shown.turn();
    assert_eq!(shown.played.asked(), [""; 0], "once");

    // The placeholder at the choice itself: taken in that turn.
    let mut shown = Shown::new();
    shown.played.stands.insert(1, placeholder.clone());
    let asked = shown.asks([Ask::Select(SESSION.to_owned())]);
    assert_eq!(asked, ["select 1 0b7c", "take 1"]);

    // What needs nothing more ends the choice: a later placeholder is
    // another's control, which only the user takes back.
    for settled in [
        unheld("live", Some("acquiring")),
        unheld("live", Some("restoring")),
        stands("live", Some("controlling")),
        unheld("history", Some("history")),
        Standing::default(),
    ] {
        let mut shown = Shown::new();
        shown.played.stands.insert(1, settled.clone());
        shown.asks([Ask::Select(SESSION.to_owned())]);
        shown.played.stands.insert(1, placeholder.clone());
        shown.turn();
        let asked = shown.played.asked();
        assert!(
            !asked.contains(&"take 1".to_owned()),
            "{settled:?}: {asked:?}"
        );
    }

    // A refused choice takes nothing, and neither does a web view that
    // chose nothing.
    let mut shown = Shown::new();
    shown.played.stands.insert(1, placeholder);
    shown.turn();
    shown.played.refuses = Some(Code::Unavailable);
    assert_eq!(
        shown.asks([Ask::Select(SESSION.to_owned())]),
        ["select 1 0b7c"]
    );
}
