//! What one web view has been told of the monitor, and so what it is told
//! next (web view protocol, State). After `hello` a web view gets each
//! state message once, and then what changes.
//!
//! Nothing is queued for a web view. When its connection takes a message,
//! that message is made from the newest state and what the web view was
//! told before, so a browser that takes little skips what was replaced
//! meanwhile. What is kept for it is a pointer for each row it was told
//! of, shared with every other web view unless that row changed since,
//! and one `notice` at most: a newer one takes the place of one that was
//! not said yet.
//!
//! The `browsers` message, the list of paired browsers and passkeys
//! ([`crate::listing`]), is every web view's alike, and is told again
//! whenever it is another than the last.
//!
//! The `toast` message is a web view's own. A web view that is told none
//! shows none, so the first it is told is of a toast.
//!
//! The `pairing` message is the one state that is not every web view's:
//! a web view is told of the pairing that its own paired browser started
//! and of no other ([`crate::standing`]).
use crate::{
    board::{Row, Shown},
    pairing::Mark,
    socket::MESSAGE_MOST,
    standing::{self, Standing},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// The parts of a `sessions` message around its rows, its session
/// references and its last field.
const ROWS: &str = "{\"type\":\"sessions\",\"rows\":[";
const GONE: &str = "],\"gone\":[";
const COMPLETE: &str = "],\"complete\":";

/// More than [`ROWS`], [`GONE`], [`COMPLETE`] and its value take.
const AROUND: usize = 80;

/// What one web view has been told.
#[derive(Debug, Default)]
pub(crate) struct Told {
    setup: bool,
    /// The last `monitor` message.
    monitor: String,
    /// Each row the web view has, by its session reference.
    rows: BTreeMap<String, Arc<Row>>,
    /// The state whose list the web view has whole.
    listed: Option<Arc<Shown>>,
    /// The last `relays` message: empty before the first.
    relays: String,
    /// The last `selection` message.
    selection: String,
    /// The last `bindings` message.
    bindings: String,
    /// The last `availability` message.
    availability: String,
    /// The last `preferences` message.
    preferences: String,
    /// The last `browsers` message.
    browsers: String,
    /// The last `toast` message: empty before the first.
    toast: String,
    /// What the last `pairing` message showed: the mark of a pairing, or
    /// that there was none. None before the first.
    pairing: Option<Option<Mark>>,
    /// The text of a `notice` that is still to be said.
    notice: Option<String>,
}

/// The room left in a message.
struct Room(usize);

impl Room {
    /// Takes `bytes` and a comma from the room, when they fit. What does
    /// not fit ends the message: it and all after it wait for the next.
    fn takes(&mut self, bytes: usize) -> bool {
        let left = self.0.checked_sub(bytes + 1);
        self.0 = left.unwrap_or_default();
        left.is_some()
    }
}

impl Told {
    /// The last `monitor` message.
    #[cfg(test)]
    pub(crate) fn monitor(&self) -> &str {
        &self.monitor
    }

    /// The next message for the web view, given the newest state `shown`,
    /// its newest `selection`, the newest `bindings`, its newest
    /// `availability`, the newest `preferences` and `browsers`
    /// messages and its newest `toast`, how the pairing
    /// of its paired browser stands and what makes the web view's `setup`.
    /// None when it has been told everything.
    pub(crate) fn next(
        &mut self,
        shown: &Arc<Shown>,
        [
            selection,
            bindings,
            availability,
            preferences,
            browsers,
            toast,
        ]: [&str; 6],
        pairing: &Standing,
        setup: impl FnOnce() -> String,
    ) -> Option<String> {
        if !self.setup {
            self.setup = true;
            return Some(setup());
        }
        newer(&mut self.monitor, &shown.monitor)
            .or_else(|| self.sessions(shown))
            .or_else(|| newer(&mut self.relays, &shown.relays))
            .or_else(|| newer(&mut self.selection, selection))
            .or_else(|| newer(&mut self.bindings, bindings))
            .or_else(|| newer(&mut self.availability, availability))
            .or_else(|| newer(&mut self.preferences, preferences))
            .or_else(|| newer(&mut self.browsers, browsers))
            .or_else(|| self.pairing(pairing))
            // Not among what follows a `hello`, which has one order.
            .or_else(|| newer(&mut self.toast, toast))
            .or_else(|| self.notice.take().map(|text| standing::noticed(&text)))
    }

    /// The web view is to be told `text` in a `notice`, in place of one
    /// that it was not told yet.
    pub(crate) fn notice(&mut self, text: &str) {
        self.notice = Some(text.to_owned());
    }

    /// The `pairing`, once and then whenever what it shows is another. A
    /// web view that was shown a pairing and is now shown none is told
    /// in a `notice` how that pairing ended, when nobody was paired.
    fn pairing(&mut self, standing: &Standing) -> Option<String> {
        let (mark, message) = standing.under.clone().unzip();
        if self.pairing == Some(mark) {
            return None;
        }
        let shown = self.pairing.replace(mark).flatten().is_some();
        if shown && mark.is_none() && standing.ended.is_some() {
            self.notice.clone_from(&standing.ended);
        }
        Some(message.unwrap_or_else(|| standing::message(None)))
    }

    /// The next part of what changed in the list since the web view was
    /// told of it, if anything did. The first list is told even when it
    /// is empty.
    fn sessions(&mut self, shown: &Arc<Shown>) -> Option<String> {
        let had = self.listed.as_ref();
        if had.is_some_and(|had| Arc::ptr_eq(had, shown)) {
            return None;
        }
        let first = had.is_none();
        let (rows, gone, all) = self.changes(shown);
        if all {
            self.listed = Some(Arc::clone(shown));
        }
        let changed = !(rows.is_empty() && gone.is_empty());
        // Complete from the message that ends the first list on.
        (first || changed).then(|| message(&rows, &gone, self.listed.is_some()))
    }

    /// The rows that are new or changed in `shown` and the references that
    /// are no longer listed, as many as one message holds, and whether
    /// they are all. The web view has been told of them from now on.
    fn changes(&mut self, shown: &Shown) -> (Vec<Arc<Row>>, Vec<String>, bool) {
        let mut room = Room(MESSAGE_MOST - AROUND);
        let listed: BTreeSet<&str> = shown.rows.iter().map(|row| row.session.as_str()).collect();
        let gone = self.rows.keys();
        let gone = gone.filter(|session| !listed.contains(session.as_str()));
        let mut gone = gone.peekable();
        let mut told_gone = Vec::new();
        while let Some(session) = gone.next_if(|session| room.takes(quoted(session).len())) {
            told_gone.push(session.clone());
        }
        let changed = shown.rows.iter();
        let changed = changed.filter(|row| self.rows.get(&row.session) != Some(row));
        let mut changed = changed.peekable();
        let mut told = Vec::new();
        while let Some(row) = changed.next_if(|row| room.takes(row.json.len())) {
            told.push(Arc::clone(row));
        }
        let all = gone.peek().is_none() && changed.peek().is_none();
        self.tell(&told, &told_gone);
        (told, told_gone, all)
    }

    /// The web view was told `rows`, and that `gone` are gone.
    fn tell(&mut self, rows: &[Arc<Row>], gone: &[String]) {
        for session in gone {
            self.rows.remove(session);
        }
        let told = rows.iter();
        let told = told.map(|row| (row.session.clone(), Arc::clone(row)));
        self.rows.extend(told);
    }
}

/// The message `newest`, when it is another than `told`, the last of its
/// kind that the web view was told. It has been told it from now on.
fn newer(told: &mut String, newest: &str) -> Option<String> {
    (told != newest).then(|| {
        newest.clone_into(told);
        newest.to_owned()
    })
}

/// `session` as JSON.
fn quoted(session: &str) -> String {
    Value::from(session).to_string()
}

/// The `sessions` message with `rows` and `gone`.
fn message(rows: &[Arc<Row>], gone: &[String], complete: bool) -> String {
    let rows: Vec<_> = rows.iter().map(|row| row.json.as_str()).collect();
    let gone: Vec<_> = gone.iter().map(|session| quoted(session)).collect();
    let (rows, gone) = (rows.join(","), gone.join(","));
    format!("{ROWS}{rows}{GONE}{gone}{COMPLETE}{complete}}}")
}

#[cfg(test)]
mod tests {
    // Each expectation is written from the web view protocol's State
    // section and its pages for each message.
    use super::*;
    use crate::{
        board::tests::{row, shown},
        showing::NO_SELECTION,
    };
    use serde_json::json;

    const SETUP: &str = "{\"type\":\"setup\"}";

    const PREFERENCES: &str = "{\"type\":\"preferences\"}";

    const LISTED: &str = "{\"type\":\"browsers\"}";

    /// Everything `told` is told next, given `shown`.
    fn all(told: &mut Told, shown: &Arc<Shown>) -> Vec<Value> {
        every(told, shown, PREFERENCES)
    }

    /// No pairing of the web view's paired browser, now or before.
    const NO_PAIRING: Standing = Standing {
        under: None,
        ended: None,
    };

    /// More messages than a web view of these tests is told before it has
    /// been told everything. Told that many, it would be told without end:
    /// the test fails, having kept no more than these.
    const TOLD_MOST: usize = 64;

    /// Everything `told` is told next, given `shown` and `preferences`.
    fn every(told: &mut Told, shown: &Arc<Shown>, preferences: &str) -> Vec<Value> {
        with(told, shown, preferences, &NO_PAIRING)
    }

    /// Everything `told` is told next, given `shown`, `preferences` and
    /// how its pairing stands.
    fn with(
        told: &mut Told,
        shown: &Arc<Shown>,
        preferences: &str,
        pairing: &Standing,
    ) -> Vec<Value> {
        let lists = [NO_SELECTION, "", "", preferences, LISTED, ""];
        let mut next = || told.next(shown, lists, pairing, || SETUP.to_owned());
        let messages: Vec<_> = (0..=TOLD_MOST).map_while(|_| next()).collect();
        assert!(messages.len() <= TOLD_MOST, "it is told without end");
        let parsed = |message: &String| {
            assert!(message.len() <= MESSAGE_MOST, "{}", message.len());
            serde_json::from_str(message).unwrap()
        };
        messages.iter().map(parsed).collect()
    }

    fn sessions(rows: &[&Arc<Row>], gone: &[&str], complete: bool) -> Value {
        let rows = rows.iter().map(|row| serde_json::from_str(&row.json));
        let rows: Vec<Value> = rows.collect::<Result<_, _>>().unwrap();
        json!({ "type": "sessions", "rows": rows, "gone": gone, "complete": complete })
    }

    /// WMSG-01 (B): a web view is told `setup`, `monitor`, `sessions`,
    /// `selection`, `preferences` and `pairing`, once each and in that
    /// order, and nothing more until something changes. With no session
    /// its list is empty and complete, and with no pairing of its paired
    /// browser its `pairing` is null.
    #[test]
    fn wmsg_01_every_state_message_comes_once() {
        let mut told = Told::default();
        let empty = shown(0, &[]);
        let monitor = json!({
            "type": "monitor", "starting": null, "discovery_error": null, "attention": 0,
        });
        let selection = json!({
            "type": "selection", "session": null, "view": "none", "control": null,
            "message": null, "older_omitted": false,
        });
        assert_eq!(
            all(&mut told, &empty),
            [
                json!({ "type": "setup" }),
                monitor,
                sessions(&[], &[], true),
                selection,
                json!({ "type": "preferences" }),
                json!({ "type": "browsers" }),
                json!({ "type": "pairing", "pairing": null }),
            ]
        );
        assert_eq!(all(&mut told, &empty), [Value::Null; 0]);
    }

    /// WTOAST-01: a web view that is to show no toast is told of none after
    /// its `hello`. From its first on it is told each newest one once, and
    /// that there is none any more.
    #[test]
    fn wtoast_01_a_toast_is_told_once_and_so_is_its_end() {
        let mut told = Told::default();
        let shown = shown(0, &[]);
        let mut tells = |toast: &str| {
            let lists = [NO_SELECTION, "", "", PREFERENCES, LISTED, toast];
            let mut next = || told.next(&shown, lists, &NO_PAIRING, || SETUP.to_owned());
            let messages: Vec<_> = (0..=TOLD_MOST).map_while(|_| next()).collect();
            messages
        };
        assert!(!tells("").iter().any(|message| message.contains("toast")));
        let one = "{\"type\":\"toast\",\"toast\":{\"id\":1}}";
        for toast in [one, crate::showing::NO_TOAST] {
            assert_eq!(tells(toast), [toast]);
            assert!(tells(toast).is_empty(), "it is told once");
        }
    }

    /// WMSG-01 (B): a toast that is there already when a web view says
    /// `hello` comes after everything that is told once and in order.
    #[test]
    fn wmsg_01_a_toast_that_is_there_already_comes_after_the_first_state() {
        let mut told = Told::default();
        let one = "{\"type\":\"toast\",\"toast\":{\"id\":1}}";
        let lists = [NO_SELECTION, "", "", PREFERENCES, LISTED, one];
        let shown = shown(0, &[]);
        let mut next = || told.next(&shown, lists, &NO_PAIRING, || SETUP.to_owned());
        let messages: Vec<_> = (0..=TOLD_MOST).map_while(|_| next()).collect();
        let [.., before, last] = &messages[..] else {
            panic!("{messages:?}");
        };
        assert!(before.contains("\"pairing\""), "{messages:?}");
        assert_eq!(last, one);
    }

    /// WKEY-02 and WKEY-06: the keys and what can run are told after the
    /// selection and before the preferences, by which a page knows that it
    /// has the whole state. Each is told once, and again when it is another.
    #[test]
    fn wkey_02_the_keys_and_what_can_run_are_told_before_the_preferences() {
        let mut told = Told::default();
        let shown = shown(0, &[]);
        let mut tells = |bindings: &str, availability: &str| {
            let lists = [
                NO_SELECTION,
                bindings,
                availability,
                PREFERENCES,
                LISTED,
                "",
            ];
            let mut next = || told.next(&shown, lists, &NO_PAIRING, || SETUP.to_owned());
            let messages: Vec<_> = (0..=TOLD_MOST).map_while(|_| next()).collect();
            messages
        };
        let first = tells("keys", "none");
        assert_eq!(first[3..7], [NO_SELECTION, "keys", "none", PREFERENCES]);
        assert_eq!(tells("keys", "none"), [""; 0]);
        assert_eq!(tells("keys", "all"), ["all"]);
        assert_eq!(tells("others", "all"), ["others"]);
    }

    /// WLINK-01: the relays are told after the sessions and before the
    /// selection, once, and again whenever they are others. Where nothing
    /// is said of relays, no message is.
    #[test]
    fn wlink_01_the_relays_are_told_whenever_they_are_others() {
        let mut told = Told::default();
        let linked = |relays: &str| {
            let rows = Vec::new();
            Arc::new(Shown::new(None, None, 0, rows).linked(relays.to_owned()))
        };
        let (one, other) = (
            json!({ "type": "relays", "rows": [], "notice": false }),
            json!({ "type": "relays", "rows": [], "notice": true }),
        );
        let first = all(&mut told, &linked(&one.to_string()));
        let types: Vec<_> = first
            .iter()
            .map(|message| message["type"].clone())
            .collect();
        assert_eq!(
            types[..5],
            ["setup", "monitor", "sessions", "relays", "selection"]
        );
        assert_eq!(first[3], one);
        assert_eq!(all(&mut told, &linked(&one.to_string())), [Value::Null; 0]);
        assert_eq!(all(&mut told, &linked(&other.to_string())), [other]);
        let mut silent = Told::default();
        let said = all(&mut silent, &shown(0, &[]));
        assert!(said.iter().all(|message| message["type"] != "relays"));
    }

    /// WREV-05 (P15, D15): the list of paired browsers is told once, and
    /// again whenever it is another than the one the web view was told
    /// last, after what the monitor shows and before a `notice`.
    #[test]
    fn wrev_05_the_list_of_browsers_is_told_whenever_it_is_another() {
        let mut told = Told::default();
        let shown = shown(0, &[]);
        let pairing = &NO_PAIRING;
        let with = |told: &mut Told, shown: &Arc<Shown>, browsers: &str| {
            let lists = [NO_SELECTION, "", "", PREFERENCES, browsers, ""];
            let mut next = || told.next(shown, lists, pairing, || SETUP.to_owned());
            let messages: Vec<String> = (0..=TOLD_MOST).map_while(|_| next()).collect();
            assert!(messages.len() <= TOLD_MOST, "it is told without end");
            messages
        };
        let (one, two) = (
            "{\"type\":\"browsers\",\"browsers\":[1]}",
            "{\"browsers\":[2]}",
        );
        let first = with(&mut told, &shown, one);
        assert_eq!(first.len(), 7);
        assert_eq!(first[5], one);
        assert_eq!(with(&mut told, &shown, one), [""; 0]);
        assert_eq!(with(&mut told, &shown, two), [two]);
        assert_eq!(with(&mut told, &shown, two), [""; 0]);
        assert_eq!(with(&mut told, &shown, one), [one]);
        // With a count that changed and a notice that waits.
        told.notice("last");
        let changed = crate::board::tests::shown(3, &[]);
        let said = with(&mut told, &changed, two);
        assert_eq!(said.len(), 3);
        assert!(said[0].contains("\"attention\":3"), "{}", said[0]);
        assert_eq!(said[1], two);
        assert!(said[2].contains("\"notice\""), "{}", said[2]);
    }

    /// After that only what changed is told: a new count alone, a row that
    /// changed, one that is new and one that is gone, in one message, in
    /// the monitor's order. A state that differs in nothing the web view
    /// is told of says nothing.
    #[test]
    fn wmsg_01_then_only_what_changes_is_told() {
        let mut told = Told::default();
        let [a, b, c] = ["a", "b", "c"].map(|session| row(session, "first"));
        let first = all(&mut told, &shown(1, &[b.clone(), a.clone(), c.clone()]));
        assert_eq!(first[2], sessions(&[&b, &a, &c], &[], true));

        let count = all(&mut told, &shown(2, &[b.clone(), a.clone(), c.clone()]));
        assert_eq!(count.len(), 1);
        assert_eq!(
            (&count[0]["type"], &count[0]["attention"]),
            (&json!("monitor"), &json!(2))
        );

        let (d, again) = (row("d", "new"), row("a", "second"));
        let next = shown(2, &[d.clone(), row("b", "first"), again.clone()]);
        assert_eq!(
            all(&mut told, &next),
            [sessions(&[&d, &again], &["c"], true)]
        );
        assert_eq!(all(&mut told, &next), [Value::Null; 0]);
        // A session that comes back is a new row.
        let back = shown(2, &[d, row("b", "first"), again, c.clone()]);
        assert_eq!(all(&mut told, &back), [sessions(&[&c], &[], true)]);
    }

    /// WPREF-01: changed preferences are told alone, the newest of them, and
    /// after what changed in the list.
    #[test]
    fn wpref_01_changed_preferences_are_told_once() {
        let mut told = Told::default();
        let empty = shown(0, &[]);
        all(&mut told, &empty);
        let bell = "{\"type\":\"preferences\",\"bell\":true}";
        let changed = json!({ "type": "preferences", "bell": true });
        assert_eq!(every(&mut told, &empty, bell), [changed]);
        assert_eq!(every(&mut told, &empty, bell), [Value::Null; 0]);
        let types: Vec<_> = every(&mut told, &shown(1, &[row("a", "A")]), PREFERENCES)
            .iter()
            .map(|message| message["type"].clone())
            .collect();
        assert_eq!(types, ["monitor", "sessions", "preferences"]);
    }

    /// What a web view was not told in time is skipped: it is told of the
    /// newest state alone, and never of a session that came and went.
    #[test]
    fn a_web_view_that_is_behind_is_told_the_newest_alone() {
        let mut told = Told::default();
        all(&mut told, &shown(0, &[row("a", "1")]));
        let _replaced = shown(5, &[row("a", "2"), row("b", "2")]);
        let newest = row("a", "3");
        let next = all(&mut told, &shown(1, std::slice::from_ref(&newest)));
        assert_eq!(next.len(), 2);
        assert_eq!(next[0]["attention"], 1);
        assert_eq!(next[1], sessions(&[&newest], &[], true));
    }

    /// A list that one message does not hold is told in several, each as
    /// full as it may be, and only the one that ends it is complete. From
    /// then on every message is, also one that is not all of a change.
    #[test]
    fn a_long_list_is_told_in_several_messages() {
        let long = "x".repeat(30_000);
        let rows: Vec<_> = (0..5).map(|at| row(&format!("s{at}"), &long)).collect();
        let mut told = Told::default();
        let first = all(&mut told, &shown(0, &rows));
        let parts: Vec<_> = first
            .iter()
            .filter(|part| part["type"] == "sessions")
            .collect();
        let expected = [
            sessions(&[&rows[0], &rows[1]], &[], false),
            sessions(&[&rows[2], &rows[3]], &[], false),
            sessions(&[&rows[4]], &[], true),
        ];
        assert_eq!(parts, expected.iter().collect::<Vec<_>>());

        let other = "y".repeat(30_000);
        let rows: Vec<_> = (0..3).map(|at| row(&format!("s{at}"), &other)).collect();
        assert_eq!(
            all(&mut told, &shown(0, &rows)),
            [
                sessions(&[&rows[0], &rows[1]], &["s3", "s4"], true),
                sessions(&[&rows[2]], &[], true),
            ]
        );
    }

    /// References that are gone fill a message as rows do, and rows wait
    /// for the message that has room for them.
    #[test]
    fn many_sessions_gone_at_once_are_told_in_several_messages() {
        let name = |at: usize| format!("{at:0>1000}");
        let rows: Vec<_> = (0..100).map(|at| row(&name(at), "")).collect();
        let mut told = Told::default();
        all(&mut told, &shown(0, &rows));
        let new = row("new", "row");
        let next = all(&mut told, &shown(0, std::slice::from_ref(&new)));
        // 1,003 bytes each, in 65,456.
        let names: Vec<_> = (0..100).map(name).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let expected = [
            sessions(&[], &names[..65], true),
            sessions(&[&new], &names[65..], true),
        ];
        assert_eq!(next, expected);
    }

    /// A message filled to the last byte is within the limit, and one
    /// byte more goes into the next.
    #[test]
    fn a_message_holds_rows_to_its_last_byte() {
        let rest = r#"{"name":"","session":"s"}"#.len() + 1;
        let most = MESSAGE_MOST - AROUND - rest;
        for (bytes, messages) in [(most, 1), (most + 1, 0)] {
            let one = row("s", &"x".repeat(bytes));
            let mut told = Told::default();
            let (rows, _, all) = told.changes(&shown(0, &[one]));
            assert_eq!((rows.len(), all), (messages, messages == 1), "{bytes}");
        }
        let around = message(&[], &[], false).len();
        assert!(around <= AROUND, "{around}");
    }

    /// How a pairing with `number` stands, as `message` says, with a
    /// browser that `entered` its code or none yet.
    fn under(number: u64, entered: bool, message: &str) -> Standing {
        Standing {
            under: Some((Mark { number, entered }, message.to_owned())),
            ended: None,
        }
    }

    /// No pairing is under way, and the last one ended as `ended` says.
    fn over(ended: Option<&str>) -> Standing {
        Standing {
            under: None,
            ended: ended.map(str::to_owned),
        }
    }

    /// Everything `told` is told next of a pairing that stands as
    /// `pairing` says.
    fn pairing(told: &mut Told, pairing: &Standing) -> Vec<Value> {
        with(told, &shown(0, &[]), PREFERENCES, pairing)
    }

    /// WSIGN-08 (L33): a web view that connects while its paired browser
    /// has a pairing under way is told of it in its first messages, in
    /// the place of the null. Each state of the pairing is told once,
    /// and the next pairing is another though it says the same.
    #[test]
    fn wsign_08_a_pairing_is_told_once_for_each_state_it_shows() {
        let code = json!({ "type": "pairing", "pairing": { "state": "code" } });
        let check = json!({ "type": "pairing", "pairing": { "state": "check" } });
        let first = under(1, false, &code.to_string());
        let mut told = Told::default();
        let all = pairing(&mut told, &first);
        assert_eq!(all.len(), 7);
        assert_eq!(all[6], code);
        assert_eq!(pairing(&mut told, &first), [Value::Null; 0]);
        // What the message says is not what makes it another.
        let same = under(1, false, "{}");
        assert_eq!(pairing(&mut told, &same), [Value::Null; 0]);

        let entered = under(1, true, &check.to_string());
        assert_eq!(pairing(&mut told, &entered), [check]);
        assert_eq!(pairing(&mut told, &entered), [Value::Null; 0]);
        let next = under(2, true, &code.to_string());
        assert_eq!(pairing(&mut told, &next), [code]);
    }

    /// WSIGN-04 (W7): a web view that was shown a pairing is told that
    /// there is none any more, and then how it ended when nobody was
    /// paired, once. One that was shown none is told nothing of an
    /// ending, and neither is one whose pairing paired a browser.
    #[test]
    fn wsign_04_a_web_view_that_was_shown_a_pairing_is_told_how_it_ended() {
        let none = json!({ "type": "pairing", "pairing": null });
        let expired = json!({ "type": "notice", "text": "it ran out" });
        let mut told = Told::default();
        pairing(&mut told, &under(1, false, "{}"));
        let ended = over(Some("it ran out"));
        assert_eq!(pairing(&mut told, &ended), [none.clone(), expired]);
        assert_eq!(pairing(&mut told, &ended), [Value::Null; 0]);

        // It was not shown that pairing: it connected after the end.
        let mut later = Told::default();
        assert_eq!(pairing(&mut later, &ended)[6], none);
        assert_eq!(pairing(&mut later, &ended), [Value::Null; 0]);
        // And a pairing that follows is not said to have ended so.
        assert_eq!(pairing(&mut later, &under(2, false, "{}")).len(), 1);
        assert_eq!(pairing(&mut later, &under(3, false, "{}")).len(), 1);

        // A browser was paired: the announcement says so.
        let mut paired = Told::default();
        pairing(&mut paired, &under(1, true, "{}"));
        assert_eq!(pairing(&mut paired, &over(None)), [none]);
    }

    /// A `notice` is said after everything else, once, and the newest
    /// takes the place of one that was not said yet. One that waits is
    /// not lost to a pairing that ended with nothing to say.
    #[test]
    fn a_notice_is_said_once_and_the_newest_alone() {
        let mut told = Told::default();
        told.notice("first");
        told.notice("second");
        let all = pairing(&mut told, &under(1, false, "{}"));
        assert_eq!(all.len(), 8);
        assert_eq!(all[7], json!({ "type": "notice", "text": "second" }));
        assert_eq!(pairing(&mut told, &under(1, false, "{}")), [Value::Null; 0]);

        told.notice("kept");
        let said = pairing(&mut told, &over(None));
        assert_eq!(said.len(), 2);
        assert_eq!(said[1], json!({ "type": "notice", "text": "kept" }));
    }
}
