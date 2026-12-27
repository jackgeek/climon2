//! The list of paired browsers as the web views take part in it
//! (resolution #236, item 15; #1132, items 15 and 17; #1142, item 2):
//! who is connected, and a web view's request to rename a browser.
//!
//! - Every connection that signed in counts as a web view of its paired
//!   browser, from the moment it was accepted, whatever it said since.
//! - A web view renames a browser by its browser ID, another's or its
//!   own. The file is changed first ([`crate::browsers`]), at every
//!   address that browser was paired at, and every web view knows its
//!   browser by the name the file has before the web view that asked is
//!   told that it was done.
//! - `c2 web edit` changes the file itself and then has the web monitor
//!   read it again ([`crate::control`]): the web views take the names
//!   the file has before the command is answered.
//! - A name is text that a browser supplied: it is cleaned and cut as
//!   any other ([`crate::supplied`]), and one of which nothing is left
//!   is refused.
//!
//! Nothing here says which session a web view shows, keeps what was
//! connected before, or ends a connection: revoking is the only way to
//! cut a browser off ([`super::revoking`]).
use super::{News, Revoking, Stage, View, Views};
use crate::{
    asked::{Answer, Code, Refusal},
    browsers::{self, Paired},
    listing::Viewing,
    supplied::Supplied,
};

/// Why a name of which nothing is left is refused.
pub(crate) const NO_NAME: &str = "A name needs at least one character that can be shown.";

/// A web view that signed in: its paired browser, and how many web views
/// that browser has with it.
#[derive(Debug)]
pub(crate) struct Arrived {
    pub(crate) browser: Paired,
    pub(crate) views: usize,
}

impl Revoking {
    /// A web view's request to give the browser with the browser ID `id`
    /// the name `name`: changes the file, and leaves the web views to
    /// take the name. Refused with `invalid` and the reason when nothing
    /// of the name is left once it is cleaned, with `gone` when no
    /// browser has that ID, and with `unavailable` and the reason when
    /// the file could not be changed: nobody is renamed then.
    pub(crate) fn renames(&mut self, id: &str, name: &str) -> Answer {
        let refused = |code, text| Err(Refusal { code, text });
        let Some(name) = Supplied::name(name) else {
            return refused(Code::Invalid, Some(NO_NAME.to_owned()));
        };
        match browsers::rename(&self.folder, id, &name, &mut crate::lock::briefly()) {
            Ok(were) if were.is_empty() => refused(Code::Gone, None),
            Ok(_) => {
                self.renamed = true;
                Ok(())
            }
            Err(error) => refused(Code::Unavailable, Some(error.to_string())),
        }
    }
}

impl View {
    /// Its browser has another name: what it does with a session is
    /// recorded under that one from now on.
    fn named(&self) {
        if let Stage::Open(open) = &self.stage {
            open.shows.line().is_of(super::linking::who(&self.browser));
        }
    }
}

impl Views {
    /// The web view that was admitted last, as it arrived.
    pub(super) fn arrived(&self) -> Arrived {
        let browser = self.views.last().map(|view| &view.browser.paired);
        let browser = browser.expect("a web view was admitted").clone();
        let views = self.paired().filter(|paired| paired.is(&browser)).count();
        Arrived { browser, views }
    }

    /// Every web view that is connected, in the order they signed in.
    pub(crate) fn viewing(&self) -> Vec<Viewing<'_>> {
        let viewing = self.views.iter().map(|view| Viewing {
            browser: &view.browser.paired,
            since: view.since,
        });
        viewing.collect()
    }

    /// Each web view knows its browser as `paired`, the file of paired
    /// browsers, has it from now on: by the name it has there. A web view
    /// whose pairing is not among them stays as it is.
    pub(crate) fn named(&mut self, paired: &[Paired]) {
        for view in &mut self.views {
            let its = paired.iter().find(|kept| kept.is(&view.browser.paired));
            if let Some(kept) = its {
                view.browser.paired = kept.clone();
                view.named();
            }
        }
    }

    /// When a web view of the turn of `news` renamed a browser since this
    /// was last asked: each web view takes the name its browser has now.
    pub(super) fn renamed(&mut self, news: &mut News<'_>) {
        if std::mem::take(&mut news.revoking.renamed) {
            let paired = news.revoking.paired();
            self.named(&paired);
            news.access.named(&paired);
        }
    }
}

#[cfg(test)]
mod tests {
    // WREV-05 of the web monitor acceptance documents, at Contract: a web
    // view renames a paired browser, and who is connected. Each
    // expectation is written from that row, from resolution #236 (item
    // 15), #1132 (items 14 and 15) and #1142 (item 2), and from the web
    // view protocol's page of `browser_rename`.
    use super::*;
    use crate::clock::Now;
    use crate::views::tests::{AT, FIRST, Frame, Hall, SECOND, WALL, quiet, said, told};
    use crate::{
        hello::tests::HELLO,
        key::tests::{BASE_POINT, DOUBLED, ID_OF_BASE, ID_OF_DOUBLED},
        pairing::tests::browser as named,
        signin::tests::HERE,
        socket::tests::{browser as socket, framed},
    };
    use climon2_test_term::give_up;
    use serde_json::{Value, json};
    use std::{fs, io::Write, net::TcpStream, time::Duration};
    use tungstenite::WebSocket;

    type Browser = WebSocket<TcpStream>;

    const THERE: &str = "https://buildbox.example.net";

    /// The pairing of the key `hex` under `name` at `address`.
    fn pairing(hex: &str, name: &str, address: &str) -> Paired {
        let mut browser = named(hex, name);
        browser.address = address.to_owned();
        Paired::at(browser, WALL.as_secs())
    }

    /// A hall whose file holds the pairings of "Phone" here, of "Laptop"
    /// here, and of the phone's key at a public address as "Phone, away".
    fn hall() -> (Hall, [Paired; 3]) {
        let hall = Hall::new();
        let paired = [
            pairing(BASE_POINT, "Phone", HERE),
            pairing(DOUBLED, "Laptop", HERE),
            pairing(BASE_POINT, "Phone, away", THERE),
        ];
        for paired in &paired {
            browsers::add(hall.home.path(), &paired.browser, WALL).unwrap();
        }
        (hall, paired)
    }

    fn names(hall: &Hall) -> Vec<String> {
        let paired = browsers::read(hall.home.path()).unwrap();
        let names = paired.iter().map(|paired| paired.browser.name.text());
        names.map(str::to_owned).collect()
    }

    /// The name each web view knows its browser by, in the order they
    /// signed in.
    fn known(hall: &Hall) -> Vec<String> {
        let viewing = hall.views.viewing();
        let names = viewing.iter().map(|view| view.browser.browser.name.text());
        names.map(str::to_owned).collect()
    }

    /// A web view of `paired` that signed in at `now`, said `hello` and
    /// has read everything it was told at once.
    fn opens(hall: &mut Hall, paired: &Paired, now: Duration) -> Browser {
        let index = hall.views.len();
        let mut stream = hall.signs_in_as(paired.clone(), now);
        stream.write_all(&framed(vec![Frame::text(HELLO)])).unwrap();
        give_up::wait_for("the hello to arrive", || hall.arrived(index).then_some(()));
        let ready: Vec<bool> = (0..=index).map(|at| at == index).collect();
        hall.turn(&ready, now);
        let mut browser = socket(stream);
        assert_eq!(FIRST.map(|_| said(&mut browser)), FIRST);
        browser
    }

    /// The web view at `index`, whose browser's end is `browser`, asks as
    /// request `id` for the browser with the browser ID `renamed` to be
    /// called `name`, and a turn attends to every web view: its `result`.
    fn renames(
        hall: &mut Hall,
        (index, id): (usize, u64),
        browser: &mut Browser,
        [renamed, name]: [&str; 2],
    ) -> Value {
        let request =
            json!({ "type": "browser_rename", "id": id, "browser": renamed, "name": name });
        let mut stream = browser.get_ref();
        let request = framed(vec![Frame::text(request.to_string())]);
        stream.write_all(&request).unwrap();
        give_up::wait_for("the request to arrive", || {
            hall.arrived(index).then_some(())
        });
        hall.turn(&vec![true; hall.views.len()], AT);
        told(browser)
    }

    fn done(id: u64) -> Value {
        json!({ "type": "result", "id": id, "error": null })
    }

    fn refused(id: u64, code: &str, text: Option<&str>) -> Value {
        json!({ "type": "result", "id": id, "error": { "code": code, "text": text } })
    }

    /// WREV-05 (P15, C2): a web view renames another paired browser by
    /// its browser ID, at every address it was paired at. The file has
    /// the name, and every web view knows its browser by it, when the web
    /// view that asked is told that it was done. Nobody is disconnected
    /// and nobody else is renamed.
    #[test]
    fn wrev_05_a_web_view_renames_a_browser_wherever_it_was_paired() {
        let (mut hall, [phone, laptop, away]) = hall();
        let all = vec![phone.clone(), laptop.clone(), away.clone()];
        hall.access = crate::access::Access::knowing(Ok(all), Ok(Vec::new()));
        let mut asking = opens(&mut hall, &laptop, AT);
        let mut here = opens(&mut hall, &phone, AT);
        let there = opens(&mut hall, &away, AT);
        assert_eq!(known(&hall), ["Laptop", "Phone", "Phone, away"]);

        let mine = [ID_OF_BASE, " Mine\n "];
        assert_eq!(renames(&mut hall, (0, 4), &mut asking, mine), done(4));
        assert_eq!(names(&hall), ["Mine", "Laptop", "Mine"]);
        // What they do with a session is recorded under the new name.
        let recorded = |hall: &Hall| {
            let views = hall.lines.asked().into_iter().map(|asked| asked.view);
            let named = views.map(|view| hall.lines.by(view).expect("its browser"));
            named
                .map(|by| format!("{} {}", by.name, by.id))
                .collect::<Vec<_>>()
        };
        let mine = format!("\"Mine\" {ID_OF_BASE}");
        assert_eq!(recorded(&hall)[1..], [mine.clone(), mine]);
        assert!(recorded(&hall)[0].starts_with("\"Laptop\" "));
        assert_eq!(known(&hall), ["Laptop", "Mine", "Mine"]);
        assert_eq!(hall.views.len(), 3);
        for told in [&asking, &here, &there] {
            assert!(quiet(told.get_ref()), "nothing but the one result");
        }

        // Its own.
        let pocket = [ID_OF_BASE, "Pocket"];
        assert_eq!(renames(&mut hall, (1, 2), &mut here, pocket), done(2));
        assert_eq!(known(&hall), ["Laptop", "Pocket", "Pocket"]);
        assert!(quiet(there.get_ref()));
        // Whoever is revoked on the serving machine later is said by the
        // name it has now. A rename itself is no change to who can get in.
        assert_eq!(hall.access.changes(), []);
        hall.access.read_again(Ok(vec![laptop]), Ok(Vec::new()));
        let said: Vec<String> = hall.access.changes().iter().map(|one| one.said()).collect();
        assert_eq!(
            said,
            [
                format!("revoked \"Pocket\" ({ID_OF_BASE}) at {HERE}, on this machine"),
                format!("revoked \"Pocket\" ({ID_OF_BASE}) at {THERE}, on this machine"),
            ]
        );
    }

    /// WREV-05: a rename is refused with `invalid` and its reason when
    /// nothing of the name is left, with `gone` when no browser has that
    /// browser ID, and with `unavailable` and the reason when the file
    /// cannot be changed. Nobody is renamed then, and no web view takes
    /// another name.
    #[test]
    fn wrev_05_a_rename_that_cannot_be_done_renames_nobody() {
        let (mut hall, [phone, _, _]) = hall();
        let mut asking = opens(&mut hall, &phone, AT);
        let before = fs::read(hall.home.path().join("browsers.json")).unwrap();
        let no_name = "A name needs at least one character that can be shown.";
        for (id, nothing) in (1..).zip(["", "  ", "\u{1b}\n"]) {
            let result = renames(&mut hall, (0, id), &mut asking, [ID_OF_DOUBLED, nothing]);
            assert_eq!(result, refused(id, "invalid", Some(no_name)), "{nothing:?}");
        }
        for (id, nobody) in (4..).zip(["00000000", "Laptop", ""]) {
            let result = renames(&mut hall, (0, id), &mut asking, [nobody, "Desk"]);
            assert_eq!(result, refused(id, "gone", None), "{nobody:?}");
        }
        assert_eq!(
            fs::read(hall.home.path().join("browsers.json")).unwrap(),
            before
        );
        assert!(!hall.revoking.renamed, "nothing to take");

        crate::key_files::owner_only_file_anew(hall.home.path().join("browsers.json"), "{");
        let result = renames(&mut hall, (0, 7), &mut asking, [ID_OF_DOUBLED, "Desk"]);
        let damaged = "browsers.json is damaged: no browser was added or removed";
        assert_eq!(result, refused(7, "unavailable", Some(damaged)));
        assert_eq!(known(&hall), ["Phone"]);
        assert_eq!(hall.views.len(), 1);
    }

    /// D14, D15: a web view counts for its browser from the moment it
    /// signed in, since the date it signed in at, and a browser's web
    /// view that arrives is told from one that joins others of the same
    /// pairing. The same key at another address is another browser here.
    #[test]
    fn a_web_view_counts_for_its_pairing_since_it_signed_in() {
        let (mut hall, [phone, laptop, away]) = hall();
        let mut arrived = |paired: &Paired, signed: Duration, admitted: Duration| {
            let (_end, stream) = crate::socket::tests::connected();
            let signed = crate::visitors::Signed {
                stream,
                socket: crate::socket::Socket::after(Vec::new()),
                browser: paired.clone(),
                since: signed,
                challenge: 0,
            };
            let now = Now {
                monotonic: admitted,
                wall: WALL + admitted,
            };
            let arrived = hall.views.admit(vec![signed], now, &hall.notifications);
            assert_eq!(arrived.len(), 1);
            assert!(arrived[0].browser.is(paired));
            assert_eq!(arrived[0].browser.browser.name, paired.browser.name);
            arrived[0].views
        };
        assert_eq!(arrived(&phone, AT, AT), 1);
        assert_eq!(arrived(&laptop, AT, AT + SECOND), 1);
        assert_eq!(arrived(&away, AT + SECOND, AT + SECOND), 1);
        // It signed in two seconds before the turn that admitted it.
        assert_eq!(arrived(&phone, AT + SECOND, AT + 3 * SECOND), 2);
        assert_eq!(arrived(&phone, AT + 3 * SECOND, AT + 3 * SECOND), 3);
        let wall = (WALL + AT).as_secs();
        let viewing = hall.views.viewing();
        let since: Vec<_> = viewing.iter().map(|view| view.since - wall).collect();
        assert_eq!(since, [0, 0, 1, 1, 3]);
        let whose: Vec<_> = viewing
            .iter()
            .map(|view| view.browser.browser.name.text())
            .collect();
        assert_eq!(whose, ["Phone", "Laptop", "Phone, away", "Phone", "Phone"]);
    }

    /// The web views take the names of the file that was read again: each
    /// by its own pairing, and one whose pairing the file no longer holds
    /// keeps the name it had.
    #[test]
    fn the_web_views_take_the_names_of_the_file_that_was_read_again() {
        let (mut hall, [phone, laptop, away]) = hall();
        for paired in [&phone, &laptop, &away] {
            hall.signs_in_as(paired.clone(), AT);
        }
        let file = [
            pairing(DOUBLED, "Desk", HERE),
            pairing(BASE_POINT, "Travel", THERE),
            pairing(DOUBLED, "Other", THERE),
        ];
        hall.views.named(&file);
        assert_eq!(known(&hall), ["Phone", "Desk", "Travel"]);
    }
}
