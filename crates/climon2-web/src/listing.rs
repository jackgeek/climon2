//! The list of a climon2 home's paired browsers and passkeys (resolution
//! #236, item 15; #1132, items 15 and 16; #1142, items 11 and 13): what
//! `c2 web list`, the `list` answer of the command socket and the
//! `browsers` message of a web view all hold, made here and nowhere else.
//!
//! - A row is a paired browser, which is one key at one address, or a
//!   passkey. It holds nothing that proves a pairing, and nothing of a
//!   session: the list says who can get in and who is connected, never
//!   what a web view shows.
//! - A browser has a browser ID and a passkey a passkey ID. Either
//!   names its row to `c2 web revoke`.
//! - A name is text that a browser supplied. It is plain data here, as
//!   it was cleaned and cut when it was kept ([`crate::supplied`]).
//! - How many web views a browser has, and since when, is known to a
//!   web monitor that runs and to nothing else. Whoever cannot ask one
//!   says that it is not known, and never that nobody is connected.
//! - A browser's last use is the one its file holds ([`crate::uses`]),
//!   which is up to an hour old while the browser is connected.
//! - Each browser's row says how its notifications stand
//!   ([`crate::push::Stands`]; resolution #927, item 23; #1142, items 11
//!   and 12): whether they are on, whether they work, whether its push
//!   service ended them, and whether they hide session names, so that a
//!   browser shows its own switches as the web monitor has them
//!   (resolution #1139, item 7). It never says where they are sent. Where
//!   that is not known, each of the four is null.
//! - A pairing that was not used for its days has ended, though its file
//!   may hold it until a web monitor removes it ([`crate::uses`]). It is
//!   not listed, unless it has a web view or what it has is not known: a
//!   browser that is connected is in use whatever the file says.
use crate::{
    browsers::{self, Life, Paired},
    passkeys::{Passkey, Passkeys},
    push::Stands,
};
use climon2_platform::randomness;
use serde_json::{Value, json};
use std::{io, path::Path, time::Duration};

/// What a pairing's end is judged by: how long one lasts without use, and
/// the date now.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Age {
    pub(crate) life: Life,
    /// Since the Unix epoch.
    pub(crate) now: Duration,
}

/// A web view that is connected: its paired browser, and when its
/// connection was accepted, in seconds since the Unix epoch.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Viewing<'a> {
    pub(crate) browser: &'a Paired,
    pub(crate) since: u64,
}

/// What is known of a paired browser's web views.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Live {
    /// No web monitor said: one may run, and did not answer.
    Unknown,
    /// It has none.
    Away,
    /// It has `views` of them, the earliest since `since`, in seconds
    /// since the Unix epoch.
    Here { views: u64, since: u64 },
}

impl Live {
    /// What `viewing`, every web view that is connected, says of the
    /// paired browser `of`.
    pub(crate) fn of(of: &Paired, viewing: &[Viewing<'_>]) -> Self {
        let its = viewing.iter().filter(|view| view.browser.is(of));
        let since = its.map(|view| view.since);
        match (since.clone().count(), since.min()) {
            (views, Some(since)) => Self::Here {
                views: views as u64,
                since,
            },
            _ => Self::Away,
        }
    }

    /// What the row `row` of a `list` answer says of its browser's web
    /// views: none, or how many with the time since when. Not known, when
    /// it says neither.
    fn said(row: &Value) -> Self {
        match (row["views"].as_u64(), row["since"].as_u64()) {
            (Some(0), None) => Self::Away,
            (Some(views), Some(since)) if views > 0 => Self::Here { views, since },
            _ => Self::Unknown,
        }
    }

    /// The `views` and `since` of a row: both null when they are not
    /// known.
    fn fields(self) -> (Option<u64>, Option<u64>) {
        match self {
            Self::Unknown => (None, None),
            Self::Away => (Some(0), None),
            Self::Here { views, since } => (Some(views), Some(since)),
        }
    }
}

/// What `rows`, the rows of browsers in a web monitor's `list` answer, say
/// of the web views of `paired`: what the row of that browser at that
/// address says, and that it has none when there is no such row.
pub(crate) fn answered(rows: &[Value], paired: &Paired) -> Live {
    its(rows, paired).map_or(Live::Away, Live::said)
}

/// How the notifications of a paired browser stand. None when that is not
/// known.
pub(crate) type Notified<'a> = &'a dyn Fn(&Paired) -> Option<Stands>;

/// The row of the paired browser `paired`, whose web views are `live` and
/// whose notifications stand as `stands` says: whether they are on, whether
/// they work, whether the push service ended them, and whether they hide
/// session names. Only a browser whose notifications are on hides names.
fn browser(paired: &Paired, live: Live, stands: Option<Stands>) -> Value {
    let (views, since) = live.fields();
    json!({
        "id": paired.id(),
        "name": paired.browser.name.text(),
        "address": paired.browser.address,
        "paired": paired.paired,
        "last_used": paired.last_used(),
        "views": views,
        "since": since,
        "notifications": stands.map(Stands::is_on),
        "notifications_working": stands.map(Stands::works),
        "notifications_ended": stands.map(|stands| stands == Stands::Ended),
        "hide_names": stands.map(Stands::hides_names),
    })
}

/// What the row `row` of a list says of its browser's notifications: off,
/// when it says nothing of them.
fn stood(row: &Value) -> Stands {
    let says = |name: &str| row[name].as_bool() == Some(true);
    let hide_names = says("hide_names");
    match (says("notifications"), says("notifications_working")) {
        (true, true) => Stands::On { hide_names },
        (true, false) => Stands::NotWorking { hide_names },
        (false, _) if says("notifications_ended") => Stands::Ended,
        (false, _) => Stands::Off,
    }
}

/// What `rows`, the rows of browsers in a web monitor's `list` answer, say
/// of the notifications of `paired`: what the row of that browser at that
/// address says, and that they are off when there is no such row.
pub(crate) fn notified(rows: &[Value], paired: &Paired) -> Stands {
    its(rows, paired).map_or(Stands::Off, stood)
}

/// The row of `rows` that is of `paired`: of that browser at that address.
fn its<'a>(rows: &'a [Value], paired: &Paired) -> Option<&'a Value> {
    let (id, address) = (paired.id(), &paired.browser.address);
    let its = |row: &&Value| row["id"] == id.as_str() && row["address"] == address.as_str();
    rows.iter().find(its)
}

/// The row of `passkey`. When one was last used is not kept, so none has
/// a last use.
fn passkey(passkey: &Passkey) -> Value {
    json!({
        "id": passkey.id(),
        "name": passkey.name.text(),
        "added": passkey.added,
        "last_used": null,
    })
}

/// The paired browsers and the passkeys of one climon2 home, each as its
/// file was read: a file that could not be read is its failure, and takes
/// nothing from the other.
#[derive(Debug)]
pub(crate) struct Stored {
    pub(crate) browsers: io::Result<Vec<Paired>>,
    pub(crate) passkeys: io::Result<Vec<Passkey>>,
    /// What the end of a pairing is judged by.
    pub(crate) age: Age,
}

impl Stored {
    /// What the files of the `web` folder `folder` hold now, judged by
    /// `age`. Nothing is made or changed for the asking.
    pub(crate) fn read(folder: &Path, age: Age) -> Self {
        Self {
            browsers: browsers::read(folder),
            passkeys: Passkeys::of(folder, randomness::fill).all(),
            age,
        }
    }

    /// The browsers that are listed, in the order they were paired, each
    /// with what `live` says of its web views. A pairing that has ended
    /// and has no web view is left out. None for a file that could not be
    /// read.
    pub(crate) fn listed(&self, live: impl Fn(&Paired) -> Live) -> Option<Vec<(&Paired, Live)>> {
        let paired = self.browsers.as_ref().ok()?;
        let each = paired.iter().map(|one| (one, live(one)));
        Some(each.filter(|(one, live)| self.lists(one, *live)).collect())
    }

    /// Whether `paired`, whose web views are `live`, is listed: not when
    /// it has ended and has no web view.
    fn lists(&self, paired: &Paired, live: Live) -> bool {
        match live {
            Live::Away => !paired.ended(self.age.life, self.age.now),
            Live::Unknown | Live::Here { .. } => true,
        }
    }

    /// The rows of the browsers that are listed ([`Self::listed`]), each
    /// with how its notifications stand by `notified`. None for a file
    /// that could not be read.
    pub(crate) fn browsers(
        &self,
        live: impl Fn(&Paired) -> Live,
        notified: Notified<'_>,
    ) -> Option<Vec<Value>> {
        let listed = self.listed(live)?;
        let row = |(one, live): &(&Paired, Live)| browser(one, *live, notified(one));
        Some(listed.iter().map(row).collect())
    }

    /// The rows of the passkeys, in the order they were added. None for a
    /// file that could not be read.
    pub(crate) fn passkeys(&self) -> Option<Vec<Value>> {
        let kept = self.passkeys.as_ref().ok()?;
        Some(kept.iter().map(passkey).collect())
    }

    /// The message of the type `kind` that a web monitor makes of the
    /// list, where `viewing` is every web view that is connected and
    /// `notified` says how the notifications of each browser stand: the
    /// `browsers` message that its web views are told, and the `list`
    /// answer of its command socket. While a file cannot be read it lists
    /// nothing, as nobody is signed in by it then.
    pub(crate) fn message(
        &self,
        kind: &str,
        viewing: &[Viewing<'_>],
        notified: Notified<'_>,
    ) -> String {
        let browsers = self.browsers(|paired| Live::of(paired, viewing), notified);
        let message = json!({
            "type": kind,
            "browsers": browsers.unwrap_or_default(),
            "passkeys": self.passkeys().unwrap_or_default(),
        });
        message.to_string()
    }
}

/// The list of a web monitor that runs: what its web views are told of
/// it.
#[derive(Debug)]
pub(crate) struct Listing {
    /// The home's `web` folder, which holds the two files.
    folder: std::path::PathBuf,
    /// How long a pairing lasts without use.
    life: Life,
    /// The newest `browsers` message.
    message: String,
}

impl Listing {
    /// Of the web monitor whose files are in the `web` folder `folder`,
    /// and whose pairings last `life` without use.
    pub(crate) fn of(folder: &Path, life: Life) -> Self {
        Self {
            folder: folder.to_owned(),
            life,
            message: String::new(),
        }
    }

    /// The newest `browsers` message, as the last turn that had somebody
    /// to tell made it.
    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    /// The end of a turn at the date `now`, in which `viewing` is every
    /// web view that is connected: reads the files and makes the
    /// `browsers` message of what they hold now, and the `list` answer
    /// when a command `asked` for it. The files are read only while there
    /// is somebody to tell: a web view, or such a command. `notified`
    /// says how the notifications of each stand.
    pub(crate) fn turn(
        &mut self,
        viewing: &[Viewing<'_>],
        asked: bool,
        now: Duration,
        notified: &dyn Fn(&Paired) -> Stands,
    ) -> Option<String> {
        if viewing.is_empty() && !asked {
            return None;
        }
        let age = Age {
            life: self.life,
            now,
        };
        let stored = Stored::read(&self.folder, age);
        let notified = |paired: &Paired| Some(notified(paired));
        self.message = stored.message("browsers", viewing, &notified);
        asked.then(|| stored.message("list", viewing, &notified))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // Each expectation is written from WREV-05 of the web monitor
    // acceptance documents, from resolutions #236 (item 15), #1132 (items
    // 15 and 16) and #1142 (items 11 and 13), and from the protocol's
    // pages of the `browsers` message and of `list`.
    use super::*;
    use crate::{
        control::LINE_MOST,
        key::tests::{BASE_POINT, DOUBLED, ID_OF_BASE, ID_OF_DOUBLED, PASSKEY_OF_DOUBLED},
        pairing::tests::browser as named,
        passkeys::tests::{counted, passkey},
        revoke::tests::{Folder, THEN},
        socket::MESSAGE_MOST,
        supplied::Supplied,
    };
    use std::{fs, time::Duration};

    pub(crate) const HERE: &str = "http://localhost:7280";
    pub(crate) const THERE: &str = "https://buildbox.example.net";
    const DAY: Duration = Duration::from_secs(86_400);

    /// The pairing of the key `hex` under `name` at `address`, made at
    /// `paired`.
    fn pairing(hex: &str, name: &str, address: &str, paired: Duration) -> Paired {
        let mut browser = named(hex, name);
        browser.address = address.to_owned();
        Paired::at(browser, paired.as_secs())
    }

    /// The pairings of [`home`], in the order they were made.
    pub(crate) fn pairings() -> [Paired; 3] {
        [
            pairing(BASE_POINT, "Phone", HERE, THEN),
            pairing(DOUBLED, "Laptop", HERE, THEN + DAY),
            pairing(BASE_POINT, "Phone, away", THERE, THEN + 2 * DAY),
        ]
    }

    /// A `web` folder with the paired browsers "Phone" and "Laptop" at
    /// `localhost`, the phone's key paired at a public address as "Phone,
    /// away" too, each a day after the one before, and the passkey "Key".
    pub(crate) fn home() -> Folder {
        let folder = Folder::new();
        for paired in pairings() {
            let at = Duration::from_secs(paired.paired);
            browsers::add(folder.path(), &paired.browser, at).unwrap();
        }
        let passkeys = Passkeys::of(folder.path(), counted);
        passkeys.begin().unwrap();
        passkeys.add(passkey(&[1], "Key")).unwrap();
        folder
    }

    /// Four days after the first pairing of [`home`], where a pairing
    /// lasts 30 days without use: none has ended.
    pub(crate) fn age() -> Age {
        Age {
            life: Life::days(30),
            now: THEN + 4 * DAY,
        }
    }

    /// P13: a pairing that was not used for its days is not listed,
    /// though the file holds it, from the second its days are over and
    /// not before. One that has a web view is in use and is listed, and
    /// so is one whose web views are not known.
    #[test]
    fn a_pairing_that_ended_is_not_listed_unless_it_may_be_connected() {
        let folder = home();
        let [phone, laptop, away] = pairings();
        browsers::used(folder.path(), &[(&away, THEN + 3 * DAY)]).unwrap();
        // Phone was last used at its pairing, Laptop a day later.
        let at = |now: Duration, live: fn(&Paired) -> Live| {
            let age = Age {
                life: Life::days(2),
                now,
            };
            let stored = Stored::read(folder.path(), age);
            let listed = stored.listed(live).unwrap();
            assert_eq!(stored.browsers(live, &UNKNOWN).unwrap().len(), listed.len());
            let names = listed
                .iter()
                .map(|(one, _)| one.browser.name.text().to_owned());
            names.collect::<Vec<_>>()
        };
        let second = Duration::from_secs(1);
        let away_all = |_: &Paired| Live::Away;
        assert_eq!(
            at(THEN + 2 * DAY - second, away_all),
            ["Phone", "Laptop", "Phone, away"]
        );
        assert_eq!(at(THEN + 2 * DAY, away_all), ["Laptop", "Phone, away"]);
        assert_eq!(at(THEN + 3 * DAY, away_all), ["Phone, away"]);
        assert_eq!(at(THEN + 5 * DAY - second, away_all), ["Phone, away"]);
        assert_eq!(at(THEN + 5 * DAY, away_all), [""; 0]);
        let here = |_: &Paired| Live::Here { views: 1, since: 0 };
        assert_eq!(at(THEN + 9 * DAY, here), ["Phone", "Laptop", "Phone, away"]);
        let unknown = |_: &Paired| Live::Unknown;
        assert_eq!(
            at(THEN + 9 * DAY, unknown),
            ["Phone", "Laptop", "Phone, away"]
        );
        assert_eq!(names_of(&phone, &laptop), ["Phone", "Laptop"]);

        // A web monitor's own list, of a turn at that date.
        let mut listing = Listing::of(folder.path(), Life::days(2));
        let connected = [viewing(&laptop, 9)];
        let list = listing
            .turn(&connected, true, THEN + 9 * DAY, &OFF)
            .unwrap();
        let list: Value = serde_json::from_str(&list).unwrap();
        let rows = list["browsers"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "{list}");
        assert_eq!(rows[0]["name"], "Laptop");
    }

    fn names_of<'a>(phone: &'a Paired, laptop: &'a Paired) -> [&'a str; 2] {
        [phone.browser.name.text(), laptop.browser.name.text()]
    }

    /// No browser has notifications on.
    const OFF: fn(&Paired) -> Stands = |_| Stands::Off;
    /// Notifications are off in every browser.
    const NONE_ON: fn(&Paired) -> Option<Stands> = |_| Some(Stands::Off);
    /// How notifications stand is not known.
    const UNKNOWN: fn(&Paired) -> Option<Stands> = |_| None;

    fn viewing(browser: &Paired, since: u64) -> Viewing<'_> {
        Viewing { browser, since }
    }

    /// D15: a browser has the web views of its own pairing, which is its
    /// key at its address, whatever it is called, and has them since the
    /// earliest of them was connected. One with none is away.
    #[test]
    fn a_browser_has_the_web_views_of_its_pairing_since_the_earliest() {
        let [phone, laptop, away] = pairings();
        let renamed = pairing(BASE_POINT, "Renamed", HERE, Duration::ZERO);
        let connected = [
            viewing(&phone, 70),
            viewing(&away, 20),
            viewing(&renamed, 50),
            viewing(&phone, 60),
        ];
        let here = |views, since| Live::Here { views, since };
        assert_eq!(Live::of(&phone, &connected), here(3, 50));
        assert_eq!(Live::of(&away, &connected), here(1, 20));
        assert_eq!(Live::of(&laptop, &connected), Live::Away);
        assert_eq!(Live::of(&phone, &[]), Live::Away);
        assert_eq!(Live::of(&phone, &connected[..1]), here(1, 70));
    }

    /// What a `list` answer says of a browser is what its row for that
    /// browser at that address says. A browser without a row has no web
    /// view. A row that says neither none nor how many since when says
    /// nothing that is known.
    #[test]
    fn a_list_answer_says_who_is_connected_or_that_it_is_not_known() {
        let [phone, laptop, away] = pairings();
        let row = |id: &str, address: &str, views: Value, since: Value| json!({ "id": id, "address": address, "views": views, "since": since });
        let rows = [
            row(ID_OF_BASE, THERE, json!(2), json!(90)),
            row(ID_OF_BASE, HERE, json!(0), json!(null)),
        ];
        let here = Live::Here {
            views: 2,
            since: 90,
        };
        assert_eq!(answered(&rows, &away), here);
        assert_eq!(answered(&rows, &phone), Live::Away);
        assert_eq!(answered(&rows, &laptop), Live::Away, "no row");
        assert_eq!(answered(&[], &phone), Live::Away);
        for (views, since) in [
            (json!(0), json!(90)),
            (json!(2), json!(null)),
            (json!("2"), json!(90)),
            (json!(2), json!("90")),
            (json!(-1), json!(90)),
            (json!(null), json!(null)),
            (json!(1.5), json!(90)),
        ] {
            let rows = [row(ID_OF_DOUBLED, HERE, views.clone(), since.clone())];
            assert_eq!(
                answered(&rows, &laptop),
                Live::Unknown,
                "{views} since {since}"
            );
        }
        let one = [row(ID_OF_DOUBLED, HERE, json!(1), json!(0))];
        let since_the_epoch = Live::Here { views: 1, since: 0 };
        assert_eq!(answered(&one, &laptop), since_the_epoch);
        let named = [json!({ "id": 5, "address": HERE, "views": 1, "since": 1 })];
        assert_eq!(answered(&named, &laptop), Live::Away, "its ID is text");
    }

    /// WREV-05 (P15, D4, D15, D16, N23): a browser's row holds its browser
    /// ID, its name, its address, when it was paired and last used, how many
    /// web views it has and since when, how its notifications stand, with
    /// nulls where that is not known, and nothing else. A passkey's
    /// holds its passkey ID, its name and when it was added, and no last
    /// use yet. The rows are in the order of the files, and a name is
    /// plain data.
    #[test]
    fn wrev_05_a_row_holds_what_the_list_shows_and_nothing_else() {
        let folder = home();
        let [phone, _, away] = pairings();
        let used = THEN + 3 * DAY;
        browsers::used(folder.path(), &[(&away, used)]).unwrap();
        let stored = Stored::read(folder.path(), age());
        let live = |paired: &Paired| match paired.browser.name.text() {
            "Phone" => Live::Here {
                views: 2,
                since: 1_797_500_000,
            },
            "Laptop" => Live::Away,
            _ => Live::Unknown,
        };
        let then = THEN.as_secs();
        let browsers = json!([
            {
                "id": ID_OF_BASE, "name": "Phone", "address": HERE, "paired": then,
                "last_used": then, "views": 2, "since": 1_797_500_000_u64,
                "notifications": true, "notifications_working": true,
                "notifications_ended": false, "hide_names": true,
            },
            {
                "id": ID_OF_DOUBLED, "name": "Laptop", "address": HERE,
                "paired": then + 86_400, "last_used": then + 86_400, "views": 0, "since": null,
                "notifications": true, "notifications_working": false,
                "notifications_ended": false, "hide_names": false,
            },
            {
                "id": ID_OF_BASE, "name": "Phone, away", "address": THERE,
                "paired": then + 172_800, "last_used": then + 259_200, "views": null,
                "since": null, "notifications": null, "notifications_working": null,
                "notifications_ended": null, "hide_names": null,
            },
        ]);
        let notified = |paired: &Paired| match paired.browser.name.text() {
            "Phone" => Some(Stands::On { hide_names: true }),
            "Laptop" => Some(Stands::NotWorking { hide_names: false }),
            _ => None,
        };
        assert_eq!(json!(stored.browsers(live, &notified)), browsers);
        let passkeys = json!([
            { "id": PASSKEY_OF_DOUBLED, "name": "Key", "added": then, "last_used": null },
        ]);
        assert_eq!(json!(stored.passkeys()), passkeys);

        let connected = [viewing(&phone, 7), viewing(&phone, 5)];
        let message: Value =
            serde_json::from_str(&stored.message("browsers", &connected, &NONE_ON)).unwrap();
        assert_eq!(message["type"], "browsers");
        assert_eq!(message["passkeys"], passkeys);
        let lives: Vec<_> = message["browsers"].as_array().unwrap().iter().collect();
        let lives: Vec<_> = lives
            .iter()
            .map(|row| (&row["views"], &row["since"]))
            .collect();
        let none = (&json!(0), &json!(null));
        assert_eq!(lives, [(&json!(2), &json!(5)), none, none]);
        assert_eq!(message.as_object().unwrap().len(), 3);
        let list: Value =
            serde_json::from_str(&stored.message("list", &connected, &NONE_ON)).unwrap();
        assert_eq!(list["type"], "list");
        assert_eq!(list["browsers"], message["browsers"]);
        assert_eq!(list["passkeys"], message["passkeys"]);
    }

    /// A name that needs escaping is escaped as JSON is, and is the same
    /// text again once it is read: nothing in it ends its field.
    #[test]
    fn a_name_is_plain_data_in_a_row() {
        let name = "a\"b\\c</script>\u{202e}é";
        let stored = Stored {
            browsers: Ok(vec![pairing(BASE_POINT, name, HERE, THEN)]),
            passkeys: Ok(vec![passkey(&[1], name)]),
            age: age(),
        };
        let text = stored.message("browsers", &[], &NONE_ON);
        assert_eq!(text.lines().count(), 1);
        let message: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(message["browsers"][0]["name"], name);
        assert_eq!(message["passkeys"][0]["name"], name);
    }

    /// C5, P1: reading makes and changes nothing. A home without a `web`
    /// folder, and one without the files, has nobody paired and no
    /// passkey. A file that cannot be read is its own failure and takes
    /// nothing from the other; a web monitor's message lists nothing of
    /// it.
    #[test]
    fn a_file_that_cannot_be_read_takes_nothing_from_the_other() {
        let parent = crate::key_files::private_tempdir();
        let missing = parent.path().join("web");
        let stored = Stored::read(&missing, age());
        assert_eq!(stored.browsers(|_| Live::Away, &UNKNOWN), Some(Vec::new()));
        assert_eq!(stored.passkeys(), Some(Vec::new()));
        assert!(!missing.exists(), "no folder is made for the asking");
        let empty = Folder::new();
        let nobody = "{\"browsers\":[],\"passkeys\":[],\"type\":\"list\"}";
        assert_eq!(
            Stored::read(empty.path(), age()).message("list", &[], &NONE_ON),
            nobody
        );
        assert_eq!(fs::read_dir(empty.path()).unwrap().count(), 0);

        let folder = home();
        crate::key_files::owner_only_file_anew(folder.path().join("browsers.json"), "{");
        let stored = Stored::read(folder.path(), age());
        assert_eq!(stored.browsers(|_| Live::Away, &UNKNOWN), None);
        assert_eq!(stored.passkeys().unwrap().len(), 1);
        let message: Value =
            serde_json::from_str(&stored.message("browsers", &[], &NONE_ON)).unwrap();
        assert_eq!(message["browsers"], json!([]));
        assert_eq!(message["passkeys"].as_array().unwrap().len(), 1);

        let folder = home();
        let store = climon2_platform::key_storage::KeyStore::open(folder.path()).unwrap();
        store.store("passkeys.json", b"{").unwrap();
        let stored = Stored::read(folder.path(), age());
        assert_eq!(stored.browsers(|_| Live::Away, &UNKNOWN).unwrap().len(), 3);
        assert_eq!(stored.passkeys(), None);
        let message: Value =
            serde_json::from_str(&stored.message("browsers", &[], &NONE_ON)).unwrap();
        assert_eq!(message["browsers"].as_array().unwrap().len(), 3);
        assert_eq!(message["passkeys"], json!([]));
    }

    /// M14: the list of a home that is full, 32 browsers and 32 passkeys
    /// with the longest names and addresses there are, is one message of
    /// a web view and one line of the command socket.
    #[test]
    fn the_list_of_a_full_home_is_one_message() {
        let name = "\"".repeat(crate::supplied::MOST);
        assert_eq!(Supplied::name(&name).unwrap().text(), name);
        let host = format!("{}.example", "a".repeat(245));
        let address = format!("https://{host}:65535");
        assert_eq!(host.len(), 253);
        // Paired, and so last used, at the latest date there is: the
        // longest numbers.
        let longest = pairing(BASE_POINT, &name, &address, Duration::from_secs(u64::MAX));
        assert_eq!(longest.last_used(), u64::MAX);
        let stored = Stored {
            browsers: Ok(vec![longest.clone(); 32]),
            passkeys: Ok(vec![passkey(&[1], &name); crate::passkeys::MOST]),
            age: age(),
        };
        let connected = vec![viewing(&longest, u64::MAX); 64];
        let message = stored.message("browsers", &connected, &NONE_ON);
        let rows: Value = serde_json::from_str(&message).unwrap();
        assert_eq!(rows["browsers"].as_array().unwrap().len(), 32);
        assert_eq!(rows["browsers"][31]["views"], 64);
        assert!(message.len() <= MESSAGE_MOST, "{}", message.len());
        assert!(message.len() < LINE_MOST, "{}", message.len());
    }

    /// WREV-05: a web monitor makes the list at the end of a turn, of
    /// what the files hold then, while it has a web view to tell or a
    /// command that asked; with neither it reads nothing, and its message
    /// stays the last one. A command that asked is given the same rows.
    #[test]
    fn a_web_monitor_makes_the_list_while_there_is_somebody_to_tell() {
        let folder = home();
        let [phone, laptop, _] = pairings();
        let mut listing = Listing::of(folder.path(), age().life);
        assert_eq!(listing.message(), "");
        assert_eq!(listing.turn(&[], false, age().now, &OFF), None);
        assert_eq!(listing.message(), "", "nobody to tell");

        let connected = [viewing(&laptop, 9)];
        assert_eq!(
            listing.turn(&connected, false, age().now, &OFF),
            None,
            "no command asked"
        );
        let stored = Stored::read(folder.path(), age());
        let first = stored.message("browsers", &connected, &NONE_ON);
        assert_eq!(listing.message(), first);
        assert!(first.contains("\"views\":1"), "{first}");

        let new = Supplied::name("Desk").unwrap();
        browsers::rename(folder.path(), ID_OF_DOUBLED, &new, &mut || false).unwrap();
        assert_eq!(listing.turn(&[], false, age().now, &OFF), None);
        assert_eq!(listing.message(), first, "nobody to tell: nothing is read");

        let asked = listing.turn(&[], true, age().now, &OFF).unwrap();
        let stored = Stored::read(folder.path(), age());
        assert_eq!(asked, stored.message("list", &[], &NONE_ON));
        assert_eq!(listing.message(), stored.message("browsers", &[], &NONE_ON));
        assert!(asked.contains("\"name\":\"Desk\""), "{asked}");
        assert!(!asked.contains("\"views\":1"), "{asked}");

        let both = [viewing(&phone, 3), viewing(&laptop, 9)];
        let asked = listing.turn(&both, true, age().now, &OFF).unwrap();
        assert_eq!(asked, stored.message("list", &both, &NONE_ON));
        assert_eq!(
            listing.message(),
            stored.message("browsers", &both, &NONE_ON)
        );

        // What is said of notifications is as the turn has it, for the web
        // views and for a command alike.
        let hidden = |paired: &Paired| {
            if paired.is(&phone) {
                Stands::On { hide_names: true }
            } else {
                Stands::Off
            }
        };
        let said = |paired: &Paired| Some(hidden(paired));
        let asked = listing.turn(&both, true, age().now, &hidden).unwrap();
        assert_eq!(asked, stored.message("list", &both, &said));
        assert_eq!(listing.message(), stored.message("browsers", &both, &said));
        assert_ne!(
            listing.message(),
            stored.message("browsers", &both, &NONE_ON)
        );
    }

    /// N23, LK7, C12: a web view and a command are told of each paired
    /// browser whether its notifications are on, whether they work, whether
    /// its push service ended them, and whether they hide session names,
    /// which only a browser whose notifications are on can. A browser is its
    /// key at its address: the same key at another address is another. What
    /// a row says is read back as it was said.
    #[test]
    fn wcmd_04_the_list_says_how_the_notifications_of_each_browser_stand() {
        let folder = home();
        let [phone, laptop, away] = pairings();
        let stored = Stored::read(folder.path(), age());
        let connected = [viewing(&phone, 5)];
        let told = |notified: Notified<'_>| -> Vec<[bool; 4]> {
            let message = stored.message("browsers", &connected, notified);
            let message: Value = serde_json::from_str(&message).unwrap();
            assert_eq!(message["type"], "browsers");
            assert_eq!(message.as_object().unwrap().len(), 3);
            let list = stored.message("list", &connected, notified);
            let list: Value = serde_json::from_str(&list).unwrap();
            assert_eq!(message["passkeys"], list["passkeys"]);
            assert_eq!(message["browsers"], list["browsers"]);
            let rows = message["browsers"].as_array().unwrap();
            for (row, paired) in rows.iter().zip([&phone, &laptop, &away]) {
                assert_eq!(row.as_object().unwrap().len(), 11, "{row}");
                assert_eq!(Some(super::notified(rows, paired)), notified(paired));
            }
            let fields = |row: &Value| {
                [
                    "notifications",
                    "notifications_working",
                    "notifications_ended",
                    "hide_names",
                ]
                .map(|field| row[field].as_bool().unwrap())
            };
            rows.iter().map(fields).collect()
        };
        let off = [false, false, false, false];
        let (on, hidden) = ([true, true, false, false], [true, true, false, true]);
        let ended = [false, false, true, false];
        assert_eq!(told(&NONE_ON), [off, off, off]);
        let stands = |paired: &Paired| {
            Some(if paired.is(&laptop) {
                Stands::On { hide_names: false }
            } else if paired.is(&away) {
                Stands::On { hide_names: true }
            } else {
                Stands::Ended
            })
        };
        assert_eq!(told(&stands), [ended, on, hidden]);
        let not_working = |paired: &Paired| {
            Some(Stands::NotWorking {
                hide_names: paired.is(&away),
            })
        };
        let (silent, hiding) = ([true, false, false, false], [true, false, false, true]);
        assert_eq!(told(&not_working), [silent, silent, hiding]);
        // A browser that the rows do not hold has them off.
        let rows = stored.browsers(|_| Live::Away, &stands).unwrap();
        assert_eq!(super::notified(&rows[1..], &phone), Stands::Off);
        assert_eq!(super::notified(&rows, &phone), Stands::Ended);
        // While the file of paired browsers cannot be read nothing is listed.
        let unread = Stored {
            browsers: Err(io::Error::other("unreadable")),
            passkeys: Ok(Vec::new()),
            age: age(),
        };
        let nothing = r#"{"browsers":[],"passkeys":[],"type":"browsers"}"#;
        assert_eq!(unread.message("browsers", &connected, &NONE_ON), nothing);
    }
}
