//! `c2 web list [-j]` (resolution #1142, items 5, 11 and 13): lists the
//! paired browsers of the climon2 home, then its passkeys.
//!
//! - Who is paired is read from the home's files, so the command works
//!   whether a web monitor runs or not, and changes nothing.
//! - How many web views a browser has, and since when, is asked of a web
//!   monitor that runs ([`crate::question`]). With none running, nobody
//!   is connected. When one may run and gives no answer, or is of
//!   another version, the command lists what the files hold, says that
//!   who is connected is not known, and fails with the climon2 error
//!   code: it never says that nobody is connected without knowing so.
//! - How a browser's notifications stand, `on`, `off` or `not working`
//!   ([`crate::push::Stands`]), is what a web monitor that runs says of
//!   it. With none running, or none that answers, it is what the home's
//!   file of subscriptions holds, judged by the settings as they are now,
//!   which a web monitor that starts would read. A file of subscriptions
//!   that cannot be read then says `not known` and fails the command.
//! - A file that cannot be read fails the command, which still lists
//!   what the other file holds.
//! - A pairing whose days without use are over has ended, though no web
//!   monitor ran to remove it: it is not listed ([`crate::listing`]). The
//!   days are the setting `web.pairing_days`, and where notifications go
//!   is in the settings too, so a `config.toml` that cannot be used fails
//!   the command before it lists anything.
//! - A name is text that a browser supplied. In the table it is shown
//!   cleaned, cut and in quotes, as is an address; with `-j` both are
//!   plain data.
//! - Each row has an ID, which names it to `c2 web revoke`: a browser's
//!   is under `BROWSER`, a passkey's under `PASSKEY`.
use crate::{
    Error,
    browsers::{Life, Paired},
    clock::{self, Clock},
    listing::{self, Age, Live, Notified, Stored},
    passkeys::Passkey,
    push::{Filed, Hosts, Stands},
    question::{self, Reply},
    revoke::failure,
    start,
    supplied::Supplied,
};
use climon2_core::{calendar, layout::HomeLayout};
use climon2_platform::presentation;
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    path::Path,
};

const UNANSWERED: &str = "the web monitor did not answer, so who is connected is not known. \
                          Nothing was stopped";
const NO_BROWSERS: &str = "No browser is paired.\n";
const NO_PASSKEYS: &str = "No passkey was added.\n";
/// What stands where a row has nothing to say.
const NOTHING: &str = "-";
/// What stands where something could not be found out.
const NOT_KNOWN: &str = "not known";

/// How the list is written: as one line of JSON, or as a table with its
/// dates in local time, which `offset` gives for a date. `age` is what
/// the end of a pairing is judged by.
#[derive(Clone, Copy)]
struct Form {
    json: bool,
    offset: fn(u64) -> i64,
    age: Age,
}

/// Runs `c2 web list` in the canonical climon2 home `home`, as JSON when
/// `json` is set. Returns 0 once everything is listed; every other
/// ending is a failure with the climon2 error code and its reason.
pub(crate) fn list(home: &Path, json: bool) -> Result<u32, Error> {
    let home = HomeLayout::at(home).map_err(failure)?;
    let configuration = start::configuration(&home)?;
    let (days, notifications) = (
        configuration.web().pairing_days,
        &configuration.web().notifications,
    );
    let hosts = Hosts::with(&notifications.extra_push_hosts);
    let filed = Filed::read(&home.web(), notifications.enabled, hosts);
    let mut clock = clock::web_clock();
    let form = Form {
        json,
        offset: presentation::utc_offset,
        age: Age {
            life: Life::days(days),
            now: clock.now().wall,
        },
    };
    let given = (form, filed);
    carried(&home.web(), given, clock.as_mut(), &mut io::stdout())
}

/// Lists on `said`, in the form `form`, what the files of the `web`
/// folder `folder` hold, with what a web monitor that runs there says of
/// who is connected and of notifications, waiting for its answer by
/// `clock`. `filed` is how notifications stand by the home's own file, for
/// when no web monitor says.
fn carried(
    folder: &Path,
    (form, filed): (Form, io::Result<Filed>),
    clock: &mut dyn Clock,
    said: &mut dyn Write,
) -> Result<u32, Error> {
    let connected = connected(question::put(folder, question::LIST, clock));
    let stored = Stored::read(folder, form.age);
    let live = |paired: &Paired| known(&connected, paired);
    let answered = connected.as_ref().ok().and_then(Option::as_deref);
    let notified = |paired: &Paired| notified(answered, &filed, paired);
    let text = if form.json {
        line(&stored, live, &notified)
    } else {
        tables(&stored, live, &notified, form.offset)
    };
    said.write_all(text.as_bytes())?;
    let subscriptions = unfiled(answered.is_some(), filed);
    ended(stored, connected, subscriptions)
}

/// How the notifications of `paired` stand: as `answered`, the rows of a
/// web monitor's answer, say it, and with no answer as `filed`, the home's
/// own file, has it. None when neither says.
fn notified(
    answered: Option<&[Value]>,
    filed: &io::Result<Filed>,
    paired: &Paired,
) -> Option<Stands> {
    match answered {
        Some(rows) => Some(listing::notified(rows, paired)),
        None => filed
            .as_ref()
            .ok()
            .map(|filed| filed.stands(&paired.browser)),
    }
}

/// The failure of the home's own file of subscriptions, `filed`, when it
/// was what the list went by: no web monitor `answered`.
fn unfiled(answered: bool, filed: io::Result<Filed>) -> io::Result<()> {
    if answered {
        return Ok(());
    }
    filed.map(|_| ())
}

/// What is known of the web views of `paired`, when the question who is
/// connected ended as `connected`.
fn known(connected: &Result<Option<Vec<Value>>, Error>, paired: &Paired) -> Live {
    match connected {
        Ok(None) => Live::Away,
        Ok(Some(rows)) => listing::answered(rows, paired),
        Err(_) => Live::Unknown,
    }
}

/// How the command ends once it has listed `stored`: with the failure of
/// a file that could not be read, the browsers' first, then the passkeys'
/// and then `subscriptions`, that of the subscriptions, and otherwise as
/// the question who is connected ended.
fn ended(
    stored: Stored,
    connected: Result<Option<Vec<Value>>, Error>,
    subscriptions: io::Result<()>,
) -> Result<u32, Error> {
    stored.browsers?;
    stored.passkeys?;
    subscriptions?;
    connected.map(|_| 0)
}

/// What `reply`, a web monitor's to the question who is connected, says:
/// the rows of its answer, none when no web monitor runs, and why it is
/// not known otherwise.
fn connected(reply: Reply) -> Result<Option<Vec<Value>>, Error> {
    match reply {
        Reply::NoneRuns => Ok(None),
        Reply::Said(answer) => rows(&answer).map(Some),
        Reply::Silent(why) => Err(failure(why.as_deref().unwrap_or(UNANSWERED))),
        Reply::Other(version) => Err(other(&version, "who is connected")),
    }
}

/// The rows of browsers that the `list` answer `answer` holds. One that
/// holds none is no answer.
fn rows(answer: &Value) -> Result<Vec<Value>, Error> {
    let rows = answer["browsers"].as_array();
    rows.cloned().ok_or_else(|| failure(UNANSWERED))
}

/// The refusal of a web monitor of another build, which says it is
/// `version`: that text is shown cleaned, cut and in quotes. `unknown` is
/// what the command wanted to know.
pub(crate) fn other(version: &str, unknown: &str) -> Error {
    let theirs = Supplied::new(version);
    failure(format!(
        "the web monitor that runs is version {theirs} of climon2, and this command is version \
         \"{}\", so {unknown} is not known. Stop that web monitor and start it again",
        env!("CARGO_PKG_VERSION")
    ))
}

/// The list as one line of JSON: the rows of the browsers and of the
/// passkeys, each null when its file could not be read.
fn line(stored: &Stored, live: impl Fn(&Paired) -> Live, notified: Notified<'_>) -> String {
    let browsers = stored.browsers(live, notified);
    let list = json!({ "browsers": browsers, "passkeys": stored.passkeys() });
    format!("{list}\n")
}

/// The list as text: the table of the browsers, an empty line, and the
/// table of the passkeys. A file that could not be read has no table.
fn tables(
    stored: &Stored,
    live: impl Fn(&Paired) -> Live,
    notified: Notified<'_>,
    offset: fn(u64) -> i64,
) -> String {
    let listed = stored.listed(live);
    let browsers = listed.map(|listed| browsers(&listed, notified, offset));
    let kept = stored.passkeys.as_ref().ok();
    let passkeys = kept.map(|kept| passkeys(kept, offset));
    let tables: Vec<String> = browsers.into_iter().chain(passkeys).collect();
    tables.join("\n")
}

/// The table of the browsers `listed`, each with what is known of its
/// web views and how its notifications stand by `notified`, or that there
/// are none.
fn browsers(listed: &[(&Paired, Live)], notified: Notified<'_>, offset: fn(u64) -> i64) -> String {
    let header = [
        "BROWSER",
        "ID",
        "STATE",
        "LAST USED",
        "PAIRED",
        "NOTIFICATIONS",
        "ADDRESS",
    ];
    let row = |(one, live): &(&Paired, Live)| {
        let (one, live) = (*one, *live);
        vec![
            one.browser.name.to_string(),
            one.id(),
            state(live, offset),
            last_used(one, live, offset),
            day(one.paired, offset),
            notified(one).map_or(NOT_KNOWN, Stands::word).to_owned(),
            Supplied::new(&one.browser.address).to_string(),
        ]
    };
    table(&header, listed.iter().map(row).collect(), NO_BROWSERS)
}

/// The table of the passkeys `kept`, or that there are none. Nothing
/// keeps when a passkey was last used, so none has a last use.
fn passkeys(kept: &[Passkey], offset: fn(u64) -> i64) -> String {
    let header = ["PASSKEY", "ID", "ADDED", "LAST USED"];
    let row = |one: &Passkey| {
        vec![
            one.name.to_string(),
            one.id(),
            day(one.added, offset),
            NOTHING.to_owned(),
        ]
    };
    table(&header, kept.iter().map(row).collect(), NO_PASSKEYS)
}

/// What the table says of a browser's web views.
fn state(live: Live, offset: fn(u64) -> i64) -> String {
    match live {
        Live::Unknown => NOT_KNOWN.to_owned(),
        Live::Away => NOTHING.to_owned(),
        Live::Here { views: 1, since } => {
            format!("connected, 1 web view since {}", minute(since, offset))
        }
        Live::Here { views, since } => {
            format!(
                "connected, {views} web views since {}",
                minute(since, offset)
            )
        }
    }
}

/// When `paired` was last used: now, while it has a web view, and
/// otherwise the day the file says.
fn last_used(paired: &Paired, live: Live, offset: fn(u64) -> i64) -> String {
    match live {
        Live::Here { .. } => "now".to_owned(),
        _ => day(paired.last_used(), offset),
    }
}

/// `wall`, in seconds since the Unix epoch, in local time.
fn local(wall: u64, offset: fn(u64) -> i64) -> u64 {
    wall.saturating_add_signed(offset(wall))
}

/// The local day of `wall`, as `2026-12-22`.
fn day(wall: u64, offset: fn(u64) -> i64) -> String {
    calendar::date(local(wall, offset))
}

/// The local day and minute of `wall`, as `2026-12-22 14:03`.
pub(crate) fn minute(wall: u64, offset: fn(u64) -> i64) -> String {
    let seconds = local(wall, offset) % 86_400;
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    format!("{} {hours:02}:{minutes:02}", day(wall, offset))
}

/// The table with the column names `header` and `rows`, each column as
/// wide as its widest text and two spaces from the next, or `none` when
/// there is no row.
fn table(header: &[&str], rows: Vec<Vec<String>>, none: &str) -> String {
    if rows.is_empty() {
        return none.to_owned();
    }
    let columns = 0..header.len();
    let header: Vec<String> = header.iter().map(|name| (*name).to_owned()).collect();
    let rows: Vec<_> = std::iter::once(header).chain(rows).collect();
    let width = |column: usize| rows.iter().map(|row| row[column].chars().count()).max();
    let widths: Vec<usize> = columns.map_while(width).collect();
    let padded = |row: &Vec<String>| {
        let cells = row.iter().zip(&widths);
        let cells: Vec<_> = cells
            .map(|(cell, width)| format!("{cell:width$}"))
            .collect();
        format!("{}\n", cells.join("  ").trim_end())
    };
    rows.iter().map(padded).collect()
}

#[cfg(test)]
mod tests {
    // Each expectation is written from WCMD-04 and WREV-05 of the web
    // monitor acceptance documents, from resolution #1142 (items 5, 11
    // and 13) and from the web-control protocol's page of `list`.
    use super::*;
    use crate::{
        browsers,
        key::tests::{BASE_POINT, ID_OF_BASE, ID_OF_DOUBLED, PASSKEY_OF_DOUBLED},
        listing::tests::{HERE, THERE, age, home, pairings},
        page,
        push::tests::{entry, hosts},
        revoke::tests::{Folder, HELLO, Monitor, SECOND, Stepping, THEN, monitor},
    };
    use std::{fs, time::Duration};

    /// An hour ahead of UTC.
    fn ahead(_: u64) -> i64 {
        3600
    }

    /// What `c2 web list` did in `folder`, as JSON when `json` is set:
    /// how it ended, and what it said.
    fn run(folder: &Folder, json: bool, clock: &mut Stepping) -> (Result<u32, String>, String) {
        run_by(folder, json, clock, (true, true))
    }

    /// The same, where the settings allow notifications when `allowed`,
    /// and list the push host of these tests' subscriptions when `listed`.
    fn run_by(
        folder: &Folder,
        json: bool,
        clock: &mut Stepping,
        (allowed, listed): (bool, bool),
    ) -> (Result<u32, String>, String) {
        let form = Form {
            json,
            offset: ahead,
            age: age(),
        };
        let hosts = if listed { hosts() } else { Hosts::with(&[]) };
        let filed = Filed::read(folder.path(), allowed, hosts);
        let mut said = Vec::new();
        let ended = carried(folder.path(), (form, filed), clock, &mut said);
        let ended = ended.map_err(|error| {
            assert_eq!(error.code, 125);
            error.to_string()
        });
        (ended, String::from_utf8(said).unwrap())
    }

    /// A stand-in for a web monitor of this command's build that runs in
    /// `folder` and answers one command with `answer`.
    fn answering(folder: &Folder, answer: &Value) -> Monitor {
        let hello = json!({ "type": "hello", "build": page::BUILD, "version": "0.4.0" });
        let lines = [hello.to_string(), answer.to_string()];
        let lines = lines.map(|line| &*Box::leak(line.into_boxed_str()));
        monitor(folder, Box::leak(Box::new(lines)))
    }

    const STOPPED: &str = "\
BROWSER        ID        STATE  LAST USED   PAIRED      NOTIFICATIONS  ADDRESS
\"Phone\"        9ce2277e  -      2026-12-17  2026-12-17  off            \"http://localhost:7280\"
\"Laptop\"       93f48a3c  -      2026-12-18  2026-12-18  off            \"http://localhost:7280\"
\"Phone, away\"  9ce2277e  -      2026-12-20  2026-12-19  off            \"https://buildbox.example.net\"

PASSKEY  ID        ADDED       LAST USED
\"Key\"    1fe5bd18  2026-12-17  -
";

    /// The home of these tests, whose "Phone, away" was last used a day
    /// after it was paired.
    fn used() -> Folder {
        let folder = home();
        let [_, _, away] = pairings();
        let day = Duration::from_secs(86_400);
        browsers::used(folder.path(), &[(&away, THEN + 3 * day)]).unwrap();
        folder
    }

    /// The rows that `-j` gives of [`used`], with `lives` as the `views`
    /// and `since` of each browser, and notifications off in each.
    fn rows(lives: [(Value, Value); 3]) -> Value {
        let mut rows = rows_without(lives);
        for row in rows["browsers"].as_array_mut().unwrap() {
            notifies(row, [false; 4]);
        }
        rows
    }

    /// Has `row` say of its browser's notifications whether they are on,
    /// work, ended and hide names, as `said` has it in that order.
    fn notifies(row: &mut Value, said: [bool; 4]) {
        let fields = [
            "notifications",
            "notifications_working",
            "notifications_ended",
            "hide_names",
        ];
        for (field, said) in fields.into_iter().zip(said) {
            row[field] = said.into();
        }
    }

    /// The rows of [`rows`], which say nothing of notifications.
    fn rows_without(lives: [(Value, Value); 3]) -> Value {
        let then = THEN.as_secs();
        let [phone, laptop, away] = lives;
        json!({
            "browsers": [
                {
                    "id": ID_OF_BASE, "name": "Phone", "address": HERE, "paired": then,
                    "last_used": then, "views": phone.0, "since": phone.1,
                },
                {
                    "id": ID_OF_DOUBLED, "name": "Laptop", "address": HERE,
                    "paired": then + 86_400, "last_used": then + 86_400, "views": laptop.0,
                    "since": laptop.1,
                },
                {
                    "id": ID_OF_BASE, "name": "Phone, away", "address": THERE,
                    "paired": then + 172_800, "last_used": then + 259_200, "views": away.0,
                    "since": away.1,
                },
            ],
            "passkeys": [
                { "id": PASSKEY_OF_DOUBLED, "name": "Key", "added": then, "last_used": null },
            ],
        })
    }

    fn away() -> (Value, Value) {
        (json!(0), json!(null))
    }

    fn unknown() -> (Value, Value) {
        (json!(null), json!(null))
    }

    /// The one line of JSON that `said` is.
    fn read(said: &str) -> Value {
        assert_eq!(said.lines().count(), 1, "{said}");
        assert!(said.ends_with('\n'));
        serde_json::from_str(said).unwrap()
    }

    /// WCMD-04 (C5, C11, C13): with no web monitor running the command
    /// lists every paired browser, then every passkey, each with its ID,
    /// and nobody is connected. Its dates are local. With `-j` the same
    /// facts are one line of JSON, with times in seconds since the Unix
    /// epoch. A state file that a killed web monitor left is no web
    /// monitor either. Nothing is changed.
    #[test]
    fn wcmd_04_it_lists_browsers_and_passkeys_with_no_web_monitor_running() {
        let folder = used();
        let before = fs::read(folder.path().join("browsers.json")).unwrap();
        let mut clock = Stepping::by(SECOND);
        assert_eq!(run(&folder, false, &mut clock), (Ok(0), STOPPED.to_owned()));
        let (ended, said) = run(&folder, true, &mut clock);
        assert_eq!(ended, Ok(0));
        assert_eq!(read(&said), rows([away(), away(), away()]));
        assert_eq!(clock.read, 0, "nothing is waited for");
        assert_eq!(
            fs::read(folder.path().join("browsers.json")).unwrap(),
            before
        );

        // A socket that a web monitor left, on which nobody listens.
        let socket = folder.path().join("web.sock");
        let listener: climon2_platform::runtime::SocketListener =
            climon2_platform::runtime::bind(&socket).unwrap();
        drop(listener);
        let running = crate::state::Running {
            pid: std::process::id(),
            port: 7280,
            since: THEN.as_secs(),
            started: 5,
            socket: folder.path().join("web.sock").to_str().unwrap().to_owned(),
        };
        let _state = crate::state::StateFile::write(folder.path(), &running, &[]).unwrap();
        assert_eq!(run(&folder, false, &mut clock), (Ok(0), STOPPED.to_owned()));
        assert_eq!(clock.read, 0, "nothing is waited for");
    }

    /// C11: a home with nobody paired and no passkey says so, and as JSON
    /// has two empty lists.
    #[test]
    fn an_empty_home_says_that_nobody_is_paired() {
        let folder = Folder::new();
        let mut clock = Stepping::by(SECOND);
        let nobody = "No browser is paired.\n\nNo passkey was added.\n";
        assert_eq!(run(&folder, false, &mut clock), (Ok(0), nobody.to_owned()));
        let empty = "{\"browsers\":[],\"passkeys\":[]}\n";
        assert_eq!(run(&folder, true, &mut clock), (Ok(0), empty.to_owned()));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    /// WCMD-04, WREV-05 (C11, D15): a web monitor that runs is asked who
    /// is connected, with the opening, and each browser has what its row
    /// of the answer says: how many web views, and since when in local
    /// time. A browser that is connected was last used now. Who is paired
    /// is what the files hold, whatever the answer lists.
    #[test]
    fn wcmd_04_a_running_web_monitor_says_who_is_connected() {
        let folder = used();
        let since = THEN.as_secs() + 86_400 + 120;
        let answer = json!({
            "type": "list",
            "browsers": [
                {
                    "id": ID_OF_BASE, "address": THERE, "views": 1, "since": since + 43_200,
                    "notifications": true, "notifications_working": false,
                    "notifications_ended": false, "hide_names": true,
                },
                {
                    "id": ID_OF_DOUBLED, "address": HERE, "views": 2, "since": since,
                    "notifications": true, "notifications_working": true,
                    "notifications_ended": false, "hide_names": false,
                },
                { "id": "00000000", "address": HERE, "views": 4, "since": since },
            ],
            "passkeys": [],
        });
        let asked = format!(
            "{{\"build\":\"{}\",\"type\":\"hello\"}}\n{{\"type\":\"list\"}}\n",
            page::BUILD
        );
        // The home's own file says something else: the web monitor that
        // runs is the one that says how notifications stand.
        subscribes(&folder, &[HERE]);
        // The clock stands still: only the answer ends the wait.
        let mut clock = Stepping::by(Duration::ZERO);
        let web = answering(&folder, &answer);
        let (ended, said) = run(&folder, false, &mut clock);
        assert_eq!(ended, Ok(0));
        assert_eq!(web.asked(), asked);
        let running = "\
BROWSER        ID        STATE                                          LAST USED   PAIRED      NOTIFICATIONS  ADDRESS
\"Phone\"        9ce2277e  -                                              2026-12-17  2026-12-17  off            \"http://localhost:7280\"
\"Laptop\"       93f48a3c  connected, 2 web views since 2026-12-18 10:14  now         2026-12-18  on             \"http://localhost:7280\"
\"Phone, away\"  9ce2277e  connected, 1 web view since 2026-12-18 22:14   now         2026-12-19  not working    \"https://buildbox.example.net\"

PASSKEY  ID        ADDED       LAST USED
\"Key\"    1fe5bd18  2026-12-17  -
";
        assert_eq!(said, running);

        let web = answering(&folder, &answer);
        let (ended, said) = run(&folder, true, &mut clock);
        assert_eq!(ended, Ok(0));
        let lives = [
            away(),
            (json!(2), json!(since)),
            (json!(1), json!(since + 43_200)),
        ];
        let mut listed = rows(lives);
        notifies(&mut listed["browsers"][1], [true, true, false, false]);
        notifies(&mut listed["browsers"][2], [true, false, false, true]);
        assert_eq!(read(&said), listed);
        assert_eq!(web.asked(), asked);
    }

    /// Has the file of subscriptions of `folder` hold one for the phone of
    /// these tests at each of `addresses`.
    fn subscribes(folder: &Folder, addresses: &[&str]) {
        let [phone, _, _] = pairings();
        let entries = addresses.iter().map(|address| {
            let mut entry = entry(address);
            entry["browser"] = phone.browser.key.text().into();
            entry
        });
        let entries: Vec<Value> = entries.collect();
        let file = json!({ "version": 1, "subscriptions": entries });
        let store = climon2_platform::key_storage::KeyStore::open(folder.path()).unwrap();
        store
            .store("subscriptions.json", file.to_string().as_bytes())
            .unwrap();
    }

    /// WCMD-04 (C5, C11, C12, N23): with no web monitor running the list
    /// says how the notifications of each browser stand by the home's own
    /// file and the settings: on where a subscription is kept, not working
    /// where its push host is not listed now, and off everywhere where the
    /// settings do not allow them. Nothing is changed.
    #[test]
    fn wcmd_04_a_stopped_home_lists_how_notifications_stand() {
        let folder = used();
        subscribes(&folder, &[HERE, THERE]);
        let before = fs::read(folder.path().join("subscriptions.json")).unwrap();
        let mut clock = Stepping::by(SECOND);
        let table = |word: &str| {
            let mut lines: Vec<String> = STOPPED.lines().map(str::to_owned).collect();
            for line in [1, 3] {
                let column = format!("  {word:<13}  \"");
                lines[line] = lines[line].replace("  off            \"", &column);
            }
            lines.join("\n") + "\n"
        };
        let listed = |said: [bool; 4]| {
            let mut listed = rows([away(), away(), away()]);
            notifies(&mut listed["browsers"][0], said);
            notifies(&mut listed["browsers"][2], said);
            listed
        };
        let cases = [
            (true, true, "on", [true, true, false, false]),
            (true, false, "not working", [true, false, false, false]),
            (false, true, "off", [false; 4]),
            (false, false, "off", [false; 4]),
        ];
        for (allowed, hosts, word, said) in cases {
            let (ended, text) = run_by(&folder, false, &mut clock, (allowed, hosts));
            assert_eq!((ended, text), (Ok(0), table(word)), "{allowed} {hosts}");
            let (ended, text) = run_by(&folder, true, &mut clock, (allowed, hosts));
            assert_eq!(ended, Ok(0));
            assert_eq!(read(&text), listed(said), "{allowed} {hosts}");
        }
        assert_eq!(clock.read, 0, "nothing is waited for");
        let after = fs::read(folder.path().join("subscriptions.json")).unwrap();
        assert_eq!(after, before);
    }

    /// C5: a file of subscriptions that cannot be read leaves how
    /// notifications stand not known, and fails the command once it has
    /// listed everything else, unless a web monitor that runs says how they
    /// stand, or the settings do not allow them at all.
    #[test]
    fn wcmd_04_a_damaged_file_of_subscriptions_is_not_read_as_off() {
        let folder = used();
        let store = climon2_platform::key_storage::KeyStore::open(folder.path()).unwrap();
        store.store("subscriptions.json", b"{").unwrap();
        let mut clock = Stepping::by(SECOND);
        let damaged = "subscriptions.json is damaged: no notification is sent";
        let not_known = STOPPED.replace("  off            \"", "  not known      \"");
        let (ended, said) = run(&folder, false, &mut clock);
        assert_eq!((ended, said), (Err(damaged.to_owned()), not_known));
        let (ended, said) = run(&folder, true, &mut clock);
        assert_eq!(ended, Err(damaged.to_owned()));
        let mut listed = rows_without([away(), away(), away()]);
        for row in listed["browsers"].as_array_mut().unwrap() {
            for field in ["notifications", "notifications_working"] {
                row[field] = Value::Null;
            }
            for field in ["notifications_ended", "hide_names"] {
                row[field] = Value::Null;
            }
        }
        assert_eq!(read(&said), listed);

        let off = run_by(&folder, false, &mut clock, (false, true));
        assert_eq!(off, (Ok(0), STOPPED.to_owned()));

        let answer = json!({ "type": "list", "browsers": [], "passkeys": [] });
        let web = answering(&folder, &answer);
        let (ended, said) = run(&folder, false, &mut Stepping::by(Duration::ZERO));
        assert_eq!((ended, said), (Ok(0), STOPPED.to_owned()));
        web.asked();
    }

    /// C5, D15: a web monitor that may run and does not say who is
    /// connected, within 5 seconds and not a reading before, leaves that
    /// not known: the command lists what the files hold, never says that
    /// nobody is connected, and fails with the climon2 error code.
    #[test]
    fn who_is_connected_is_not_known_when_the_web_monitor_does_not_say() {
        let unanswered = "the web monitor did not answer, so who is connected is not known. \
                          Nothing was stopped";
        let not_known = STOPPED
            .replace("STATE  ", "STATE      ")
            .replace("  -      2026", "  not known  2026");
        let silent: [&[&str]; 3] = [
            &[],
            &["{\"type\":\"list\"}"],
            &["{\"type\":\"list\",\"browsers\":7}"],
        ];
        for answers in silent {
            let folder = used();
            let mut clock = Stepping::by(SECOND);
            let own = json!({ "type": "hello", "build": page::BUILD, "version": "0.4.0" });
            let own: &str = Box::leak(own.to_string().into_boxed_str());
            let lines: Vec<&'static str> =
                [own].into_iter().chain(answers.iter().copied()).collect();
            let web = monitor(&folder, Box::leak(lines.into_boxed_slice()));
            let (ended, said) = run(&folder, false, &mut clock);
            assert_eq!(ended, Err(unanswered.to_owned()), "{answers:?}");
            assert_eq!(said, not_known, "{answers:?}");
            if answers.is_empty() {
                // The start, and one reading for each second up to the fifth.
                assert_eq!((clock.read, clock.ended), (6, 4));
            }
            web.asked();
        }

        let folder = used();
        let web = monitor(&folder, &[HELLO]);
        let (ended, said) = run(&folder, true, &mut Stepping::by(SECOND));
        let other = format!(
            "the web monitor that runs is version \"0.4.0\" of climon2, and this command is \
             version \"{}\", so who is connected is not known. Stop that web monitor and start \
             it again",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(ended, Err(other));
        assert_eq!(read(&said), rows([unknown(), unknown(), unknown()]));
        web.asked();

        let state = folder.path().join("state.json");
        crate::key_files::owner_only_file_anew(&state, "{");
        let (ended, said) = run(&folder, false, &mut Stepping::by(SECOND));
        let damaged = format!(
            "cannot tell whether a web monitor runs: {}: the state file is damaged",
            state.display()
        );
        assert_eq!(ended, Err(damaged));
        assert_eq!(said, not_known);
    }

    /// The version that a web monitor of another build states is shown
    /// as any text that climon2 did not write: cleaned, cut and in
    /// quotes.
    #[test]
    fn the_version_of_another_web_monitor_is_shown_cleaned_and_in_quotes() {
        let said = other(
            &format!("0.\"4\u{1b}[2J\n{}", "9".repeat(80)),
            "who is connected",
        )
        .to_string();
        let shown = format!("version \"0.\\\"4[2J{}\" of climon2", "9".repeat(57));
        assert!(said.contains(&shown), "{said}");
    }

    /// C5: a file that cannot be read fails the command with its damage,
    /// the browsers' before the passkeys', and what the other file holds
    /// is listed all the same. As JSON the list that could not be read is
    /// null.
    #[test]
    fn a_damaged_file_fails_the_command_which_lists_the_other() {
        let (browsers, passkeys) = STOPPED.split_once("\n\n").unwrap();
        let folder = used();
        let mut clock = Stepping::by(SECOND);
        let store = climon2_platform::key_storage::KeyStore::open(folder.path()).unwrap();
        store.store("passkeys.json", b"{").unwrap();
        let damaged = "passkeys.json is damaged: no passkey was added or removed";
        let (ended, said) = run(&folder, false, &mut clock);
        assert_eq!(ended, Err(damaged.to_owned()));
        assert_eq!(said, format!("{browsers}\n"));
        let (ended, said) = run(&folder, true, &mut clock);
        assert_eq!(ended, Err(damaged.to_owned()));
        let mut listed = rows([away(), away(), away()]);
        listed["passkeys"] = json!(null);
        assert_eq!(read(&said), listed);

        crate::key_files::owner_only_file_anew(folder.path().join("browsers.json"), "{");
        let both = "browsers.json is damaged: no browser was added or removed";
        assert_eq!(
            run(&folder, false, &mut clock),
            (Err(both.to_owned()), String::new())
        );
        let nothing = "{\"browsers\":null,\"passkeys\":null}\n";
        assert_eq!(
            run(&folder, true, &mut clock),
            (Err(both.to_owned()), nothing.to_owned())
        );

        let folder = used();
        crate::key_files::owner_only_file_anew(folder.path().join("browsers.json"), "{");
        let (ended, said) = run(&folder, false, &mut clock);
        assert_eq!(ended, Err(both.to_owned()));
        assert_eq!(said, passkeys);
        // A web monitor that does not answer either: the damage is said.
        let web = monitor(&folder, &[HELLO]);
        let (ended, _) = run(&folder, false, &mut clock);
        assert_eq!(ended, Err(both.to_owned()));
        web.asked();
    }

    /// D9: a name and an address are shown cleaned, cut and in quotes in
    /// the table, so that neither ends its column or its line, and are
    /// plain data as JSON.
    #[test]
    fn a_name_is_shown_in_quotes_in_the_table_and_is_plain_data_as_json() {
        let folder = Folder::new();
        let name = "a\"b\\ \u{202e}é";
        let mut hostile = crate::pairing::tests::browser(BASE_POINT, name);
        hostile.address = format!("http://localhost:7280/{}", "a".repeat(60));
        browsers::add(folder.path(), &hostile, THEN).unwrap();
        let mut clock = Stepping::by(SECOND);
        let (ended, said) = run(&folder, false, &mut clock);
        assert_eq!(ended, Ok(0));
        let cut = format!("\"http://localhost:7280/{}\"", "a".repeat(42));
        let row = format!(
            "\"a\\\"b\\\\ \\u{{202e}}é\"  9ce2277e  -      2026-12-17  2026-12-17  off            {cut}\n"
        );
        assert_eq!(said.lines().count(), 4, "{said}");
        assert!(said.contains(&row), "{said}");
        let header =
            "BROWSER             ID        STATE  LAST USED   PAIRED      NOTIFICATIONS  ADDRESS\n";
        assert!(said.starts_with(header), "{said}");
        let (_, said) = run(&folder, true, &mut clock);
        let row = &read(&said)["browsers"][0];
        assert_eq!(
            (&row["name"], &row["address"]),
            (&json!(name), &json!(hostile.address))
        );
    }

    /// P13: a pairing whose days without use are over is not listed, with
    /// no web monitor running to remove it, and the file keeps it.
    #[test]
    fn a_pairing_that_ended_is_not_listed() {
        let folder = used();
        let before = fs::read(folder.path().join("browsers.json")).unwrap();
        let day = Duration::from_secs(86_400);
        let list = |now: Duration, json: bool| {
            let age = Age {
                life: Life::days(2),
                now,
            };
            let form = Form {
                json,
                offset: ahead,
                age,
            };
            let mut said = Vec::new();
            let given = (form, Filed::read(folder.path(), true, hosts()));
            let ended = carried(folder.path(), given, &mut Stepping::by(SECOND), &mut said);
            assert_eq!(ended.unwrap(), 0);
            String::from_utf8(said).unwrap()
        };
        let names = |now: Duration| -> Vec<Value> {
            let listed = read(&list(now, true));
            let rows = listed["browsers"].as_array().unwrap();
            rows.iter().map(|row| row["name"].clone()).collect()
        };
        assert_eq!(
            names(THEN + 2 * day - SECOND),
            ["Phone", "Laptop", "Phone, away"]
        );
        assert_eq!(names(THEN + 2 * day), ["Laptop", "Phone, away"]);
        let table = list(THEN + 3 * day, false);
        let (browsers, _) = table.split_once("\n\n").unwrap();
        assert_eq!(browsers.lines().count(), 2, "{table}");
        assert!(browsers.contains("\"Phone, away\""), "{table}");
        let none = list(THEN + 5 * day, false);
        assert!(
            none.starts_with("No browser is paired.\n\nPASSKEY"),
            "{none}"
        );
        assert_eq!(
            fs::read(folder.path().join("browsers.json")).unwrap(),
            before
        );
    }

    /// C11: a day and a minute are local, across midnight too, and a time
    /// zone behind UTC counts back.
    #[test]
    fn dates_are_local() {
        // 2026-12-22 23:05:09 UTC.
        let wall = 1_797_980_709;
        assert_eq!(day(wall, |_| 0), "2026-12-22");
        assert_eq!(minute(wall, |_| 0), "2026-12-22 23:05");
        assert_eq!(day(wall, ahead), "2026-12-23");
        assert_eq!(minute(wall, ahead), "2026-12-23 00:05");
        assert_eq!(minute(wall, |_| -23 * 3600 - 6 * 60), "2026-12-21 23:59");
        assert_eq!(minute(wall + 51, |_| 0), "2026-12-22 23:06");
        assert_eq!(
            minute(0, |_| -60),
            "1970-01-01 00:00",
            "never before the epoch"
        );
        // The offset is the one of the date itself.
        assert_eq!(
            day(wall, |at| if at == 1_797_980_709 { 3600 } else { 0 }),
            "2026-12-23"
        );
    }
}
