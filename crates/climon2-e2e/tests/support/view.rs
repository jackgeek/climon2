//! A browser stand-in's page, as far as it shows a session (web view
//! protocol, `session_select`, `session_take_control`, `session_acknowledge`,
//! `session_delete`, `paste`, `show`, `ack`, `report` and Terminal bytes),
//! and the [`watched`](super::remote::watched) session it shows. It draws
//! what it is sent into a terminal model of its own.
use super::Package;
use climon2_test_term::{
    blanket::web::session_text,
    browser_pairing::Browser,
    browser_signin::{BINARY, CLOSE, Heard, PONG_MESSAGE, Socket},
    give_up,
};
use climon2_vt::{
    Geometry, Limits, Model, Parser,
    view::{MouseReporting, Screen},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs};

/// The most frames a wait reads before it gives up: far more than any
/// step here brings.
const FRAMES: usize = 4096;

/// How many of the last bytes [`Page::receives`] looks at: more than a
/// restoration has after the text of its screen.
const LAST: usize = 4096;

/// A page's part of the web view protocol, as far as a session is shown.
pub struct Page {
    pub view: Socket,
    /// The latest `show`.
    pub show: Value,
    /// What it drew since that `show`.
    model: Option<(Model, Parser)>,
    /// How many bytes it was sent since that `show`.
    pub drawn: u64,
    /// Every byte it was ever sent as terminal bytes.
    pub bytes: Vec<u8>,
    /// The latest `selection`, and every `result`.
    pub selection: Value,
    results: Vec<Value>,
    /// The title of each session it was told of, by session reference.
    pub titles: BTreeMap<String, String>,
    /// The latest row of each session that is listed, by session
    /// reference.
    pub listed: BTreeMap<String, Value>,
    /// Every text message it was ever sent, as it came.
    pub texts: Vec<String>,
    /// How many `ping` messages it answered.
    pub pings: usize,
    pongs: usize,
    /// It was told the last of what follows its `hello`.
    greeted: bool,
    /// The toast it was told to show last: null for none.
    pub toast: Value,
    /// The toast of each `bell` it was sent, in the order they came.
    pub bells: Vec<Value>,
    /// The latest `relays`: null before the first.
    pub relays: Value,
    /// How often it was told that its session could not take input.
    pub discarded: usize,
    /// The number of each `part_ack` it was sent.
    pub acknowledged: Vec<u64>,
    /// Every `part` it was sent, in the order they came.
    pub parts: Vec<Value>,
}

impl Page {
    /// A web view of `browser` that reports `columns` by `rows`.
    pub fn open(browser: &Browser, columns: u16, rows: u16) -> Self {
        Self::on(browser.view(), columns, rows)
    }

    /// As [`Self::open`], for a page that the user opened or reloaded by
    /// hand: it goes to the session that `browser` showed last.
    pub fn by_hand(browser: &Browser, columns: u16, rows: u16) -> Self {
        Self::on(browser.view_by_hand(), columns, rows)
    }

    /// The page with the identifier `id`, which connects by itself and
    /// showed `session` last, if it showed one: it comes back to that one.
    /// Its `hello` says all of its report.
    pub fn again(
        browser: &Browser,
        id: &str,
        session: Option<&str>,
        (columns, rows): (u16, u16),
    ) -> Self {
        let hello = json!({
            "type": "hello", "opened": "itself", "page": id, "session": session,
            "notification": null,
            "report": {
                "visible": true, "focused": true, "presence": "viewed",
                "size": { "columns": columns, "rows": rows }, "scrolled": false,
                "highlighted": null,
            },
        });
        Self::with(browser.view_saying(&hello.to_string()))
    }

    /// The page with the web view `view`.
    fn on(view: Socket, columns: u16, rows: u16) -> Self {
        let mut page = Self::with(view);
        page.reports(columns, rows);
        page
    }

    /// The page with the web view `view`, which has reported itself.
    pub fn with(view: Socket) -> Self {
        Self {
            view,
            show: Value::Null,
            model: None,
            drawn: 0,
            bytes: Vec::new(),
            selection: Value::Null,
            results: Vec::new(),
            titles: BTreeMap::new(),
            listed: BTreeMap::new(),
            texts: Vec::new(),
            pings: 0,
            pongs: 0,
            greeted: false,
            toast: Value::Null,
            bells: Vec::new(),
            relays: Value::Null,
            discarded: 0,
            acknowledged: Vec::new(),
            parts: Vec::new(),
        }
    }

    /// Reports that the page is seen, focused and `columns` by `rows`.
    pub fn reports(&mut self, columns: u16, rows: u16) {
        self.presents(columns, rows, &json!({}));
    }

    /// As [`Self::reports`], but for the fields that `but` has, which the
    /// report has as they are there.
    pub fn presents(&mut self, columns: u16, rows: u16, but: &Value) {
        let mut report = json!({
            "type": "report", "visible": true, "focused": true, "presence": "viewed",
            "size": { "columns": columns, "rows": rows }, "scrolled": false,
            "highlighted": null,
        });
        for (field, value) in but.as_object().unwrap() {
            report[field] = value.clone();
        }
        self.view.say(&report.to_string());
    }

    /// Says with the request number `id` that its user came back to
    /// `session` from browsing the sessions, and gives the error of its
    /// one `result`.
    pub fn acknowledges(&mut self, id: u64, session: &str) -> Value {
        let back = json!({ "type": "session_acknowledge", "id": id, "session": session });
        self.answered(id, &[back])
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
        self.texts.push(text.to_owned());
        match message["type"].as_str().unwrap() {
            "ping" => {
                self.view.say(PONG_MESSAGE);
                self.pings += 1;
            }
            "sessions" => {
                for row in message["rows"].as_array().unwrap() {
                    let title = row["title"].as_str().unwrap_or_default();
                    let session = row["session"].as_str().unwrap();
                    self.titles.insert(session.to_owned(), title.to_owned());
                    self.listed.insert(session.to_owned(), row.clone());
                }
                for gone in message["gone"].as_array().unwrap() {
                    self.listed.remove(gone.as_str().unwrap());
                }
            }
            "pong" => self.pongs += 1,
            "pairing" => self.greeted = true,
            "toast" => self.toast = message["toast"].clone(),
            "bell" => self.bells.push(message["toast"].clone()),
            "relays" => self.relays = message,
            "input_discarded" => self.discarded += 1,
            "part_ack" => self.acknowledged.push(message["number"].as_u64().unwrap()),
            "part" => self.parts.push(message),
            "result" => self.results.push(message),
            "selection" => self.selection = message,
            "show" => {
                let size = |field: &str| u16::try_from(message[field].as_u64().unwrap()).unwrap();
                let geometry = Geometry::for_host(size("columns"), size("rows")).unwrap();
                let limits = Limits {
                    bytes: 1 << 30,
                    history_rows: 100_000,
                    history_bytes: usize::MAX,
                };
                self.model = Some((Model::new(geometry, limits).unwrap(), Parser::new()));
                self.drawn = 0;
                self.show = message;
            }
            _ => {}
        }
    }

    /// Reads until `holds`, which `what` names.
    pub fn until(&mut self, what: &str, holds: impl Fn(&Self) -> bool) {
        for _ in 0..FRAMES {
            if holds(self) {
                return;
            }
            self.hears();
        }
        panic!("{what} never came: {} {}", self.show, self.selection);
    }

    /// Reads everything that the web monitor sent before it answers a
    /// `ping` of the page's own, and all that follows a `hello`: a `pong`
    /// goes before what is still to be told.
    pub fn caught_up(&mut self) {
        let pongs = self.pongs;
        self.view.say("{\"type\":\"ping\"}");
        self.until("the pong", |page| page.greeted && page.pongs > pongs);
    }

    /// The rows of the picture, as text.
    pub fn rows(&self) -> Vec<String> {
        let (model, _) = self.model.as_ref().expect("no show yet");
        let view = model.view();
        let rows = match view.screen() {
            Screen::Normal { rows, .. } | Screen::Alternate { rows } => rows,
        };
        rows.iter().map(|row| row.text()).collect()
    }

    /// The rows of its history and then those of the picture, as text.
    pub fn all_rows(&self) -> Vec<String> {
        let (model, _) = self.model.as_ref().expect("no show yet");
        [model.history(), model.screen()].concat()
    }

    /// Whether the picture has the mouse reported, and shows a cursor.
    pub fn terminal(&self) -> (bool, bool) {
        let (model, _) = self.model.as_ref().expect("no show yet");
        let view = model.view();
        let mouse = view.modes().mouse_reporting != MouseReporting::Off;
        (mouse, view.cursor().visible)
    }

    pub fn shows(&self, text: &str) -> bool {
        self.model.is_some() && self.rows().iter().any(|row| row.contains(text))
    }

    /// Asks for `session` with the request number `id`, and gives the
    /// error of its one `result`.
    pub fn selects(&mut self, id: u64, session: &str) -> Value {
        let select = json!({ "type": "session_select", "id": id, "session": session });
        self.answered(id, &[select])
    }

    /// Pastes `text` into `session` as the `show` with the number
    /// `restoration` drew it, with the request number `id`, and gives the
    /// error of its one `result`.
    pub fn pastes(&mut self, id: u64, session: &str, restoration: u32, text: &str) -> Value {
        self.begins_paste(id, session, restoration);
        self.answered(id, &[part(id, 0, text, true)])
    }

    /// Sends the `paste` that begins a run of parts.
    pub fn begins_paste(&mut self, id: u64, session: &str, restoration: u32) {
        let paste = json!({
            "type": "paste", "id": id, "session": session, "restoration": restoration,
        });
        self.view.say(&paste.to_string());
    }

    /// Sends a part that is not the last, and reads until it is
    /// acknowledged.
    pub fn sends_part(&mut self, id: u64, number: u64, text: &str) {
        self.view.say(&part(id, number, text, false).to_string());
        self.until("the acknowledgement", |page| {
            page.acknowledged.last() == Some(&number)
        });
    }

    /// Sends the last part of the paste `id`, and gives the error of its
    /// one `result`.
    pub fn ends_paste(&mut self, id: u64, number: u64, text: &str) -> Value {
        self.answered(id, &[part(id, number, text, true)])
    }

    /// Sends the request `id`, which is `messages`, and gives the error of
    /// its one `result`.
    fn answered(&mut self, id: u64, messages: &[Value]) -> Value {
        for message in messages {
            self.view.say(&message.to_string());
        }
        let before = self.results.len();
        self.until("the result", |page| page.results.len() > before);
        assert_eq!(self.results[before]["id"], id);
        self.results[before]["error"].clone()
    }

    /// Saves `value` as `field` of the annotations of `session` with the
    /// request number `id`, and gives the error of its one `result`.
    pub fn saves(&mut self, id: u64, session: &str, field: &str, value: Value) -> Value {
        let mut set = json!({ "type": "annotations_set", "id": id, "session": session });
        set[field] = value;
        self.answered(id, &[set])
    }

    /// Asks to delete `session` as `offer`, with the request number `id`,
    /// and gives the error of its one `result`.
    pub fn deletes(&mut self, id: u64, session: &str, offer: &str) -> Value {
        let delete = json!({
            "type": "session_delete", "id": id, "session": session, "offer": offer,
        });
        self.answered(id, &[delete])
    }

    /// Reads until it is told to show the toast that says `text`.
    pub fn is_shown_toast(&mut self, text: &str) {
        self.until(text, |page| page.toast["text"] == text);
    }

    /// Reads until it is told to show no toast.
    pub fn is_shown_no_toast(&mut self) {
        self.until("the toast to go", |page| page.toast.is_null());
    }

    /// Says of the toast it was told to show last what `how`, the type of
    /// a message, says: `toast_shown`, `toast_blocked` or
    /// `toast_dismissed`.
    pub fn answers_toast(&mut self, how: &str) {
        let mut answer = json!({ "type": how, "toast": self.toast["id"] });
        if how == "toast_blocked" {
            answer["held"] = json!(false);
        }
        self.view.say(&answer.to_string());
    }

    /// Says that it holds back the toast it was told to show last, as a
    /// page does whose Snapshot mode is on.
    pub fn holds_toast(&mut self) {
        let answer = json!({ "type": "toast_blocked", "toast": self.toast["id"], "held": true });
        self.view.say(&answer.to_string());
    }

    /// Reads until `session` is not listed any more.
    pub fn unlists(&mut self, session: &str) {
        self.until("the row to go", |page| !page.listed.contains_key(session));
    }

    /// Reads until the row of `session` has `value` as `field`.
    pub fn lists(&mut self, session: &str, field: &str, value: &Value) {
        self.until("the row", |page| {
            page.listed
                .get(session)
                .is_some_and(|row| row[field] == *value)
        });
    }

    /// Presses Take control for `session` with the request number `id`,
    /// without reading its result.
    pub fn presses(&mut self, id: u64, session: &str) {
        let take = json!({ "type": "session_take_control", "id": id, "session": session });
        self.view.say(&take.to_string());
    }

    /// Whether the `result` of the request `id` came.
    pub fn is_answered(&self, id: u64) -> bool {
        self.results.iter().any(|result| result["id"] == id)
    }

    /// Reads until the one `result` of the request `id`, and gives it.
    pub fn whole_result(&mut self, id: u64) -> Value {
        self.until("the result", |page| page.is_answered(id));
        let results: Vec<_> = self
            .results
            .iter()
            .filter(|result| result["id"] == id)
            .collect();
        assert_eq!(results.len(), 1, "{results:?}");
        results[0].clone()
    }

    /// Reads until the one `result` of the request `id`, and gives its
    /// error.
    pub fn result(&mut self, id: u64) -> Value {
        self.whole_result(id)["error"].clone()
    }

    /// Asks with the request number `id` for a snapshot of `session`,
    /// without reading what comes of it.
    pub fn asks_snapshot(&mut self, id: u64, session: &str) {
        let take = json!({ "type": "snapshot_take", "id": id, "session": session });
        self.view.say(&take.to_string());
    }

    /// Asks with the request number `id` for the clipboard copy of
    /// `session`, without reading what comes of it.
    pub fn asks_copy(&mut self, id: u64, session: &str) {
        let pull = json!({ "type": "clipboard_pull", "id": id, "session": session });
        self.view.say(&pull.to_string());
    }

    /// Acknowledges the part `number` of the request `id`, and every one
    /// before it.
    pub fn acknowledges_part(&mut self, id: u64, number: u64) {
        let ack = json!({ "type": "part_ack", "id": id, "number": number });
        self.view.say(&ack.to_string());
    }

    /// Presses Take control for `session` with the request number `id`,
    /// and gives the error of its one `result`.
    pub fn takes(&mut self, id: u64, session: &str) -> Value {
        self.presses(id, session);
        self.result(id)
    }

    /// Reads until the page is told the take control screen of `session`,
    /// and gives what it is told to say there. Nothing but those words
    /// comes with it.
    pub fn loses(&mut self, session: &str) -> String {
        self.until("the take control screen", |page| {
            page.selection["view"] == "placeholder"
        });
        let says = self.selection["message"]
            .as_str()
            .expect("its words")
            .to_owned();
        let selection = json!({
            "type": "selection", "session": session, "view": "placeholder",
            "control": "not_controlling", "message": says, "older_omitted": false,
        });
        assert_eq!(self.selection, selection);
        says
    }

    /// Reads until the session is the page's to type in: the selection is
    /// live and controlling.
    pub fn controls(&mut self) {
        self.until("control", |page| {
            page.selection["view"] == "live" && page.selection["control"] == "controlling"
        });
    }

    /// Reads until the `show` with the number `restoration`, which is of
    /// `session` at exactly `columns` by `rows`, and then until its
    /// picture shows `text`.
    pub fn shown(
        &mut self,
        restoration: u64,
        session: &str,
        (columns, rows): (u16, u16),
        text: &str,
    ) {
        self.until("the show", |page| page.show["restoration"] == restoration);
        let show = json!({
            "type": "show", "restoration": restoration, "session": session,
            "columns": columns, "rows": rows,
        });
        assert_eq!(self.show, show);
        self.until(text, |page| page.shows(text));
    }

    /// Draws until its picture shows `text`, and says after each message
    /// how much it drew, as a page does: a restoration larger than the
    /// acknowledged window comes no other way.
    pub fn draws(&mut self, text: &str) {
        for _ in 0..FRAMES {
            if self.shows(text) {
                return;
            }
            let drawn = self.drawn;
            self.hears();
            if self.drawn != drawn {
                self.says_drawn();
            }
        }
        panic!("{text} never came");
    }

    /// As [`Self::draws`], but for `text` that is among the last bytes it
    /// was sent. The picture is not read, which would take long for each
    /// message of a screen of many megabytes.
    pub fn receives(&mut self, text: &str) {
        for _ in 0..FRAMES {
            let last = &self.bytes[self.bytes.len().saturating_sub(LAST)..];
            if last.windows(text.len()).any(|at| at == text.as_bytes()) {
                return;
            }
            let drawn = self.drawn;
            self.hears();
            if self.drawn != drawn {
                self.says_drawn();
            }
        }
        panic!("{text} never came");
    }

    /// Says how much it drew of the latest `show`.
    fn says_drawn(&mut self) {
        let ack = json!({
            "type": "ack", "restoration": self.show["restoration"], "bytes": self.drawn,
        });
        self.view.say(&ack.to_string());
    }

    /// Says that it drew everything it was sent of the latest `show`,
    /// once it read all that the web monitor had sent of it.
    pub fn acks(&mut self) {
        self.caught_up();
        self.says_drawn();
    }

    /// Sends `input` as made on the `show` with the number `restoration`:
    /// keys, or a mouse report.
    pub fn sends(&mut self, restoration: u32, kind: u8, input: &str) {
        let message = [&restoration.to_be_bytes()[..], &[kind], input.as_bytes()].concat();
        assert!(self.view.send(BINARY, &message));
    }

    pub fn types(&mut self, restoration: u32, keys: &str) {
        self.sends(restoration, 0, keys);
    }

    /// Presses Ctrl+Break on the `show` with the number `restoration`.
    pub fn breaks(&mut self, restoration: u32) {
        let pressed = json!({ "type": "break", "restoration": restoration });
        self.view.say(&pressed.to_string());
    }

    /// Types `keys` on its latest `show`, which has the number
    /// `restoration`, and waits as [`gets`] does until the session `title`
    /// was sent exactly `all`. It reads on meanwhile, as a page does, so
    /// that a failure says which `show` it is at by then, and what it was
    /// told.
    pub fn reaches(
        &mut self,
        package: &Package,
        title: &str,
        (restoration, keys): (u32, &str),
        all: &str,
    ) {
        assert_eq!(self.show["restoration"], restoration, "the page's show");
        self.types(restoration, keys);
        give_up::until(|gave_up| {
            let got = got(package, title);
            if got == all {
                return Some(());
            }
            let page = format!(
                "{} {}, told {} times that input was discarded",
                self.show, self.selection, self.discarded
            );
            assert!(
                all.starts_with(&got) && !gave_up,
                "{title} got {got:?}, not {all:?}; {keys:?} was typed on show {restoration}, \
                 and the page is at {page}"
            );
            self.caught_up();
            None
        });
    }
}

/// One part of the paste `id`.
fn part(id: u64, number: u64, text: &str, last: bool) -> Value {
    json!({ "type": "part", "id": id, "number": number, "text": text, "last": last })
}

/// What the [`watched`](super::remote::watched) session `title` was sent so far.
pub fn got(package: &Package, title: &str) -> String {
    let got = package.isolation.home().join(format!("{title}.got"));
    fs::read_to_string(got).unwrap_or_default()
}

/// Waits until the [`watched`](super::remote::watched) session `title` was sent exactly `all`,
/// and never anything that `all` does not begin with.
pub fn gets(package: &Package, title: &str, all: &str) {
    give_up::until(|gave_up| {
        let got = got(package, title);
        let comes = all.starts_with(&got) && !gave_up;
        assert!(got == all || comes, "{title} got {got:?}, not {all:?}");
        (got == all).then_some(())
    });
}

/// What the [`watched`](super::remote::watched) session `title` says of the
/// Ctrl+Breaks it got: `break ` for each. Only a console of Windows has one,
/// so elsewhere this is always empty.
pub fn broken(package: &Package, title: &str) -> String {
    let breaks = package.isolation.home().join(format!("{title}.breaks"));
    fs::read_to_string(breaks).unwrap_or_default()
}

/// Has the [`watched`](super::remote::watched) session `title` show `text` on its third row.
pub fn says(package: &Package, title: &str, text: &str) {
    session_text(text);
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.say.new"));
    fs::write(&staged, text).unwrap();
    fs::rename(staged, home.join(format!("{title}.say"))).unwrap();
}

/// The page `number` of `browser`, which connects as `opened` says after it
/// showed `session`. Its `hello` says that it is seen, at the size it has.
pub fn connects(
    browser: &Browser,
    opened: &str,
    number: usize,
    session: Option<&str>,
    (columns, rows): (u16, u16),
) -> Page {
    let hello = json!({
        "type": "hello", "opened": opened, "page": format!("{number:032x}"),
        "session": session, "notification": null,
        "report": {
            "visible": true, "focused": true, "presence": "viewed",
            "size": { "columns": columns, "rows": rows }, "scrolled": false,
            "highlighted": null,
        },
    });
    Page::with(browser.view_saying(&hello.to_string()))
}

/// Reads whatever `page` was told before the web monitor closed it, and
/// gives the code it was closed with, which came with no reason. The
/// connection ends after that.
pub fn closed(page: &mut Page) -> u16 {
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

/// The web monitor's library has attended to every web view twice more, and
/// `page` has read all that it was told until then: asking for a session
/// that is not listed is answered by the library, after all that it did
/// before. `ids` is the number of the page's last request.
///
/// # Panics
///
/// When the request is answered otherwise.
pub fn settled(page: &mut Page, ids: &mut u64) {
    let gone = json!({ "code": "gone", "text": null });
    for _ in 0..2 {
        *ids += 1;
        assert_eq!(page.selects(*ids, "0000"), gone);
    }
    page.caught_up();
}

/// The session titled `title` asks for attention, and `page` hears of it.
pub fn raises(package: &Package, page: &mut Page, title: &str, session: &str) {
    page.lists(session, "title", &json!(title));
    super::remote::report_state(package, title, "idle");
    page.lists(session, "state", &json!("needs_attention"));
}
