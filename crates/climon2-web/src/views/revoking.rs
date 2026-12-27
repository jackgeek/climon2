//! Revoking a paired browser of a web monitor that runs (resolution #236,
//! item 16; #1015, items 28 and 29; #1132, item 19): the browser goes
//! from the file of paired browsers, and its every web view is closed
//! with 4003 at once.
//!
//! - A web view revokes a browser by its browser ID, another's or its
//!   own. The file is changed first ([`crate::browsers`]), so nothing that
//!   browser signs is accepted from then on. Its web views are closed
//!   before the web view that asked is told that it was done.
//! - `c2 web revoke` changes the file itself and then has the web monitor
//!   read it again ([`crate::control`]): every web view whose pairing is
//!   in the file no longer is closed before the command is answered.
//! - A web view that is closed so is told nothing more, a `result` it was
//!   owed among it, and what it sends is discarded. Its page shows what
//!   the close code says, and the web monitor names no reason beside it.
//! - A pairing that the browser started from a web view is cancelled with
//!   it: a browser that is paired no longer admits no other.
//!
//! Revoking is the only way to cut a browser off: nothing here closes a
//! web view and leaves its browser paired.
use super::{News, View, Views};
use crate::{
    access::Access,
    asked::{Answer, Code, Refusal},
    browsers::{self, Paired},
    pairing::{Browser, Starter},
    site::Site,
    socket::close,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// The paired browsers of a web monitor that runs, for what revokes one.
#[derive(Debug)]
pub(crate) struct Revoking {
    /// The home's `web` folder, which holds the file of paired browsers.
    pub(super) folder: PathBuf,
    /// Whether a web view renamed a browser, and the web views are still
    /// to take the names that the file has now.
    pub(super) renamed: bool,
    /// The pairings that a web view revoked and whose web views are still
    /// to be closed.
    gone: Vec<Paired>,
}

impl Revoking {
    /// For the web monitor whose files are in the `web` folder `folder`.
    pub(crate) fn of(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            renamed: bool::default(),
            gone: Vec::new(),
        }
    }

    /// A web view's request to revoke the browser with the browser ID
    /// `id`: removes it from the file, and leaves its web views to be
    /// closed. Refused with `gone` when no browser has that ID, and with
    /// `unavailable` and the reason when the file could not be changed:
    /// nobody is revoked then. A revocation is a change to who can get
    /// in, which `access` notes as made in a web view of `by`.
    pub(crate) fn revokes(&mut self, id: &str, by: &Browser, access: &mut Access) -> Answer {
        let refused = |code, text| Err(Refusal { code, text });
        match browsers::remove(&self.folder, id, &mut crate::lock::briefly()) {
            Ok(gone) if gone.is_empty() => refused(Code::Gone, None),
            Ok(gone) => {
                access.revoked(&gone, by);
                self.gone.extend(gone);
                Ok(())
            }
            Err(error) => refused(Code::Unavailable, Some(error.to_string())),
        }
    }

    /// The paired browsers as the file has them now. While the file
    /// cannot be read nobody is paired, as nobody is signed in then.
    pub(crate) fn paired(&self) -> Vec<Paired> {
        browsers::read(&self.folder).unwrap_or_default()
    }
}

impl Views {
    /// Closes with 4003, at `now`, every web view of a browser of which
    /// `goes` says that its pairing is gone, and cancels the pairing of
    /// `site` when that browser started it. A web view of such a browser
    /// whose connection was lost has no grace any more.
    fn part(&mut self, goes: impl Fn(&Paired) -> bool, now: Duration, site: &mut Site) {
        self.lingering.part(&goes);
        let gone = |view: &&mut View| goes(&view.browser.paired);
        for view in self.views.iter_mut().filter(gone) {
            view.parts(close::NOT_PAIRED, now);
            site.cancel(&view.browser.place);
        }
    }

    /// Closes every web view of the browsers that a web view of the turn
    /// of `news` revoked since this was last asked, and cancels a pairing
    /// that one of them started, whether or not it has a web view now.
    pub(super) fn revoked(&mut self, news: &mut News<'_>) {
        let gone = std::mem::take(&mut news.revoking.gone);
        for gone in &gone {
            news.site.cancel(&Starter::browser(&gone.browser));
        }
        let goes = |browser: &Paired| gone.iter().any(|gone| gone.is(browser));
        self.part(goes, news.now.monotonic, news.site);
    }

    /// Closes, at `now`, every web view whose pairing is not among
    /// `paired`: the file of paired browsers was read again. A pairing of
    /// `site` that such a browser started is cancelled. When nobody is
    /// paired at all, the pairing of `site` is cancelled whoever started
    /// it, a command on the serving machine too: that is how
    /// `c2 web revoke --all` ends a pairing code that is out.
    pub(crate) fn keep(&mut self, paired: &[Paired], now: Duration, site: &mut Site) {
        let goes = |browser: &Paired| !paired.iter().any(|kept| kept.is(browser));
        self.part(goes, now, site);
        if paired.is_empty() {
            site.shut();
        }
    }
}

#[cfg(test)]
mod tests {
    // WREV-01 of the web monitor acceptance documents, at Contract: what
    // becomes of the web views of a browser that is revoked, from another
    // paired browser, from itself and from the serving machine.
    // Each expectation is written from that row, from resolution #236,
    // item 16, resolution #1015, items 28 to 30, and from the web view
    // protocol's close codes and the page of `browser_revoke`.
    use super::*;
    use crate::clock::Now;
    use crate::views::tests::{AT, FIRST, Frame, Hall, MILLI, SECOND, WALL, quiet, said, told};
    use crate::{
        board::tests::shown,
        hello::tests::HELLO,
        key::tests::{BASE_POINT, DOUBLED, ID_OF_BASE, ID_OF_DOUBLED},
        pairing::tests::browser as named,
        signin::tests::{HERE, paired_at},
        socket::tests::{browser as socket, closing, framed, rest},
    };
    use climon2_test_term::give_up;
    use serde_json::json;
    use std::{
        io::{Read, Write},
        net::TcpStream,
    };
    use tungstenite::WebSocket;

    type Browser = WebSocket<TcpStream>;

    /// When these tests' browsers were paired.
    const PAIRED: Duration = Duration::from_secs(1_797_498_720);

    /// The pairing of the key `hex` under `name`, at this address.
    fn pairing(hex: &str, name: &str) -> Paired {
        Paired::at(named(hex, name), PAIRED.as_secs())
    }

    /// A hall whose file holds the pairings of "Phone", "Laptop" and
    /// "Desk", the last under the key of the views' own tests.
    fn hall() -> (Hall, [Paired; 3]) {
        let hall = Hall::new();
        let paired = [
            pairing(BASE_POINT, "Phone"),
            pairing(DOUBLED, "Laptop"),
            paired_at(HERE, "Desk"),
        ];
        for paired in &paired {
            browsers::add(hall.home.path(), &paired.browser, PAIRED).unwrap();
        }
        (hall, paired)
    }

    fn names(hall: &Hall) -> Vec<String> {
        let paired = browsers::read(hall.home.path()).unwrap();
        let names = paired.iter().map(|paired| paired.browser.name.text());
        names.map(str::to_owned).collect()
    }

    /// The browser's end of the next web view, of `paired`, once what it
    /// sent first, `messages`, has arrived and a turn has read it.
    fn connects(hall: &mut Hall, paired: &Paired, messages: Vec<Frame>) -> TcpStream {
        let index = hall.views.len();
        let mut stream = hall.signs_in_as(paired.clone(), AT);
        stream.write_all(&framed(messages)).unwrap();
        give_up::wait_for("the first messages to arrive", || {
            hall.arrived(index).then_some(())
        });
        let ready: Vec<bool> = (0..=index).map(|at| at == index).collect();
        hall.turn(&ready, AT);
        stream
    }

    /// A web view of `paired` that said `hello` and has read everything
    /// it was told at once.
    fn opens(hall: &mut Hall, paired: &Paired) -> Browser {
        let stream = connects(hall, paired, vec![Frame::text(HELLO)]);
        let mut browser = socket(stream);
        assert_eq!(FIRST.map(|_| said(&mut browser)), FIRST);
        browser
    }

    /// The web view at `index`, whose browser's end is `browser`, asks as
    /// request `id` for the browser with the browser ID `revoked` to be
    /// revoked, and a turn at `now` attends to every web view.
    fn revokes(hall: &mut Hall, index: usize, browser: &Browser, id: u64, revoked: &str) {
        let request = json!({ "type": "browser_revoke", "id": id, "browser": revoked });
        let mut stream = browser.get_ref();
        let request = framed(vec![Frame::text(request.to_string())]);
        stream.write_all(&request).unwrap();
        give_up::wait_for("the request to arrive", || {
            hall.arrived(index).then_some(())
        });
        hall.turn(&vec![true; hall.views.len()], AT + SECOND);
    }

    /// The changes to who can get in that the web views of `hall` made
    /// since this was last asked, each as it is said.
    fn changes(hall: &mut Hall) -> Vec<String> {
        let changes = hall.access.changes();
        changes.iter().map(crate::access::Change::said).collect()
    }

    /// The close code that is the next thing `browser` reads, with no
    /// reason beside it.
    fn close_code(browser: &mut Browser) -> u16 {
        let closed = browser.read().unwrap();
        let Frame::Close(Some(frame)) = closed else {
            panic!("{closed:?}");
        };
        assert_eq!(frame.reason.as_str(), "");
        u16::from(frame.code)
    }

    /// WREV-01 (P16, L29): revoked from another paired browser, a
    /// browser's every web view is closed with 4003 in that turn: one
    /// that said `hello` and one that had not yet. None is told what was
    /// new, and the browser is gone from the file. The web view that
    /// asked is told that it was done, and no other browser's web view is
    /// touched.
    #[test]
    fn wrev_01_another_browser_revokes_and_every_web_view_closes_with_4003() {
        let (mut hall, [phone, laptop, desk]) = hall();
        let mut asking = opens(&mut hall, &phone);
        let mut first = opens(&mut hall, &laptop);
        let mut second = opens(&mut hall, &laptop);
        let greeting = hall.signs_in_as(laptop.clone(), AT);
        let mut other = opens(&mut hall, &desk);
        // Something new, which a web view is told of in its turn.
        hall.shown = shown(1, &[]);
        revokes(&mut hall, 0, &asking, 4, ID_OF_DOUBLED);

        assert_eq!(names(&hall), ["Phone", "Desk"]);
        // WTOAST-03 (D18): it is one change to who can get in, which
        // names the browser that revoked it.
        let revoked =
            format!("revoked \"Laptop\" ({ID_OF_DOUBLED}) at {HERE}, in \"Phone\" ({ID_OF_BASE})");
        assert_eq!(changes(&mut hall), [revoked]);
        for closed in [&mut first, &mut second] {
            assert_eq!(close_code(closed), 4003);
        }
        let mut frame = closing(4003);
        (&greeting).read_exact(&mut frame).unwrap();
        assert_eq!(frame, closing(4003));
        assert!(quiet(&greeting), "nothing after the close");
        let result = json!({ "type": "result", "id": 4, "error": null });
        assert_eq!(told(&mut asking), result);
        assert_eq!(said(&mut asking), "monitor");
        assert_eq!(said(&mut other), "monitor");
        assert!(quiet(other.get_ref()), "it stays, and is told no more");
        assert_eq!(hall.views.len(), 5, "each may still answer its close");
    }

    /// WREV-01 (L29): a web view that was closed is told nothing more and
    /// what it sends is discarded. It is let go once its browser answers
    /// the close, and at 10 seconds when that does not.
    #[test]
    fn wrev_01_a_closed_web_view_is_told_nothing_and_takes_nothing() {
        let (mut hall, [phone, laptop, _]) = hall();
        let asking = opens(&mut hall, &phone);
        let mut answers = opens(&mut hall, &laptop);
        let silent = opens(&mut hall, &laptop);
        revokes(&mut hall, 0, &asking, 1, ID_OF_DOUBLED);
        assert_eq!(close_code(&mut answers), 4003);
        // A request that it sent before it read the close does nothing.
        let late = json!({ "type": "browser_revoke", "id": 1, "browser": ID_OF_BASE });
        let mut stream = silent.get_ref();
        let typed = Frame::binary(b"late".to_vec());
        let late = framed(vec![Frame::text(late.to_string()), typed]);
        stream.write_all(&late).unwrap();
        give_up::wait_for("it to arrive", || hall.arrived(2).then_some(()));
        hall.shown = shown(1, &[]);
        let _ = answers.flush();
        give_up::wait_for("the answer to the close", || {
            hall.turn(&[true; 3], AT + 2 * SECOND);
            (hall.views.len() == 2).then_some(())
        });
        assert_eq!(names(&hall), ["Phone", "Desk"], "nobody else was revoked");
        hall.turn(&[true; 2], AT + 11 * SECOND - MILLI);
        assert_eq!(hall.views.len(), 2, "a millisecond before");
        hall.turn(&[true; 2], AT + 11 * SECOND);
        assert_eq!(hall.views.len(), 1);
        assert_eq!(
            rest(silent.get_ref()),
            closing(4003),
            "the close and no more"
        );
    }

    /// WREV-01 (P16): a browser that revokes itself, which is "Forget this
    /// browser", has its every web view closed with 4003, the one that
    /// asked too: that one gets no `result`, because a browser that is
    /// revoked is told nothing more. Another browser's web view stays.
    #[test]
    fn wrev_01_a_browser_that_revokes_itself_is_closed_as_any_other() {
        let (mut hall, [phone, laptop, _]) = hall();
        let mut asking = opens(&mut hall, &phone);
        let mut beside = opens(&mut hall, &phone);
        let other = opens(&mut hall, &laptop);
        revokes(&mut hall, 0, &asking, 9, ID_OF_BASE);
        assert_eq!(names(&hall), ["Laptop", "Desk"]);
        let forgotten =
            format!("revoked \"Phone\" ({ID_OF_BASE}) at {HERE}, in \"Phone\" ({ID_OF_BASE})");
        assert_eq!(changes(&mut hall), [forgotten]);
        for closed in [&mut asking, &mut beside] {
            assert_eq!(close_code(closed), 4003);
        }
        assert!(quiet(other.get_ref()));
        for closed in [&mut asking, &mut beside] {
            let _ = closed.flush();
        }
        give_up::wait_for("the answers to the close", || {
            hall.turn(&[true; 3], AT + SECOND);
            (hall.views.len() == 1).then_some(())
        });
        assert!(quiet(other.get_ref()), "no result came after the close");
    }

    /// A request that revokes nobody closes nobody: one that names no
    /// paired browser is answered `gone`, and one made while the file
    /// cannot be changed `unavailable`, with why.
    #[test]
    fn a_request_that_revokes_nobody_closes_nobody() {
        let (mut hall, [phone, laptop, _]) = hall();
        let mut asking = opens(&mut hall, &phone);
        let other = opens(&mut hall, &laptop);
        let error = |asking: &mut Browser, id: u64| {
            let result = told(asking);
            assert_eq!(
                (&result["type"], &result["id"]),
                (&json!("result"), &json!(id))
            );
            result["error"].clone()
        };
        for (id, nobody) in (1..).zip(["00000000", "Laptop", "", &ID_OF_DOUBLED[..7]]) {
            revokes(&mut hall, 0, &asking, id, nobody);
            let gone = json!({ "code": "gone", "text": null });
            assert_eq!(error(&mut asking, id), gone, "{nobody}");
        }
        assert_eq!(names(&hall), ["Phone", "Laptop", "Desk"]);
        crate::key_files::owner_only_file_anew(hall.home.path().join("browsers.json"), "{");
        revokes(&mut hall, 0, &asking, 7, ID_OF_DOUBLED);
        let damaged = "browsers.json is damaged: no browser was added or removed";
        let unavailable = json!({ "code": "unavailable", "text": damaged });
        assert_eq!(error(&mut asking, 7), unavailable);
        assert_eq!(changes(&mut hall), [""; 0], "nobody was revoked");
        assert_eq!(hall.views.len(), 2);
        assert!(quiet(other.get_ref()));
        assert!(quiet(asking.get_ref()));
    }

    /// WREV-01 (P16, C5): once the file was read again, every web view
    /// whose pairing it no longer holds is closed with 4003, and no
    /// other: a pairing is a key at an address, whatever its name and its
    /// date are now. A web view that was being closed already is left to
    /// that.
    #[test]
    fn wrev_01_reading_the_file_again_closes_the_web_views_of_pairings_that_are_gone() {
        let (mut hall, [phone, laptop, desk]) = hall();
        let mut gone = opens(&mut hall, &laptop);
        let mut kept = opens(&mut hall, &phone);
        let mut elsewhere = laptop.clone();
        elsewhere.browser.address = "http://localhost:9000".to_owned();
        let mut renamed = phone.clone();
        renamed.browser.name = named(BASE_POINT, "My phone").name;
        renamed.paired += 60;
        let mut violating = opens(&mut hall, &desk);
        let wrong = framed(vec![Frame::text("{\"type\":\"sign_in\"}")]);
        violating.get_ref().write_all(&wrong).unwrap();
        give_up::wait_for("it to arrive", || hall.arrived(2).then_some(()));
        hall.turn(&[true; 3], AT + SECOND);

        hall.views
            .keep(&[renamed, elsewhere], AT + 2 * SECOND, &mut hall.site);
        assert_eq!(close_code(&mut gone), 4003);
        assert_eq!(close_code(&mut violating), 4007);
        hall.shown = shown(1, &[]);
        hall.turn(&[false; 3], AT + 2 * SECOND);
        assert_eq!(said(&mut kept), "monitor");
        hall.turn(&[false; 3], AT + 11 * SECOND - MILLI);
        assert_eq!(hall.views.len(), 3);
        // Its ten seconds are those of its own close, a second earlier.
        hall.turn(&[false; 3], AT + 11 * SECOND);
        assert_eq!(hall.views.len(), 2);
        assert_eq!(rest(violating.get_ref()), b"", "one close, and no second");
        hall.turn(&[false; 2], AT + 12 * SECOND - MILLI);
        assert_eq!(hall.views.len(), 2);
        hall.turn(&[false; 2], AT + 12 * SECOND);
        assert_eq!(hall.views.len(), 1, "the web view that was kept");

        // With nobody paired, nobody stays.
        let (mut hall, [phone, ..]) = self::hall();
        let mut only = opens(&mut hall, &phone);
        hall.views.keep(&[], AT, &mut hall.site);
        assert_eq!(close_code(&mut only), 4003);
    }

    /// `paired` starts a pairing, as one of its web views would.
    fn starts_a_pairing(hall: &mut Hall, paired: &Paired) -> Starter {
        let now = Now {
            monotonic: AT,
            wall: WALL,
        };
        let place = Starter::browser(&paired.browser);
        let started = hall.site.start(place.clone(), None, HERE, now).unwrap();
        assert!(started.is_some(), "a pairing is under way");
        place
    }

    /// A browser that is revoked admits no other: the pairing it started
    /// from a web view is cancelled with it, whether a web view revoked it
    /// or the file was read again, and whether or not it has a web view
    /// connected then. The pairing of another browser stays.
    #[test]
    fn a_pairing_that_a_revoked_browser_started_is_cancelled() {
        // Revoked by a web view, with no web view of its own connected.
        let (mut hall, [phone, laptop, _]) = hall();
        let asking = opens(&mut hall, &phone);
        let place = starts_a_pairing(&mut hall, &laptop);
        revokes(&mut hall, 0, &asking, 1, ID_OF_DOUBLED);
        assert!(!hall.site.cancel(&place), "it was cancelled already");

        // Another browser's pairing is not touched.
        let (mut hall, [phone, laptop, desk]) = self::hall();
        let asking = opens(&mut hall, &phone);
        let place = starts_a_pairing(&mut hall, &desk);
        let _connected = opens(&mut hall, &desk);
        revokes(&mut hall, 0, &asking, 1, ID_OF_DOUBLED);
        assert!(hall.site.cancel(&place), "it was still under way");

        // The file was read again: the web view's browser is gone from it.
        let place = starts_a_pairing(&mut hall, &desk);
        hall.views
            .keep(std::slice::from_ref(&phone), AT, &mut hall.site);
        assert!(!hall.site.cancel(&place), "it was cancelled already");
        let place = starts_a_pairing(&mut hall, &phone);
        hall.views.keep(&[phone, laptop], AT, &mut hall.site);
        assert!(hall.site.cancel(&place), "its browser is still paired");
    }

    /// WREV-02 (P16, C14): when the file read again holds nobody, the
    /// pairing under way is cancelled whoever started it: a command on
    /// the serving machine, or a paired browser with no web view. While
    /// anybody is paired, a pairing that no revoked browser started
    /// stays.
    #[test]
    fn wrev_02_with_nobody_paired_the_pairing_under_way_is_cancelled() {
        let now = Now {
            monotonic: AT,
            wall: WALL,
        };
        let command = Starter::Command(7);
        let (mut hall, [phone, laptop, _]) = hall();
        let started = hall.site.start(command.clone(), None, HERE, now).unwrap();
        assert!(started.is_some(), "a pairing is under way");
        hall.views
            .keep(std::slice::from_ref(&phone), AT, &mut hall.site);
        assert!(hall.site.cancel(&command), "it was still under way");

        hall.site.start(command.clone(), None, HERE, now).unwrap();
        hall.site.events();
        hall.views.keep(&[], AT, &mut hall.site);
        let told: Vec<_> = hall.site.events();
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].starter, command);
        let cancelled = crate::pairing::Ending::Unpaired(crate::pairing::Why::CANCELLED);
        assert_eq!(told[0].happened, crate::pairing::Happened::Ended(cancelled));
        assert!(!hall.site.cancel(&command), "it was cancelled already");

        let place = starts_a_pairing(&mut hall, &laptop);
        hall.views.keep(&[], AT, &mut hall.site);
        assert!(!hall.site.cancel(&place), "it was cancelled already");
        // With none under way nothing happens.
        hall.site.events();
        hall.views.keep(&[], AT, &mut hall.site);
        assert_eq!(hall.site.events(), []);
    }

    /// The paired browsers are read from the file as it is now, and while
    /// it cannot be read nobody is paired.
    #[test]
    fn the_paired_browsers_are_those_of_the_file_as_it_is_now() {
        let (hall, paired) = hall();
        let revoking = Revoking::of(hall.home.path());
        assert_eq!(revoking.paired(), paired);
        browsers::remove(hall.home.path(), ID_OF_BASE, &mut || false).unwrap();
        assert_eq!(revoking.paired(), paired[1..]);
        crate::key_files::owner_only_file_anew(hall.home.path().join("browsers.json"), "{");
        assert_eq!(revoking.paired(), []);
    }
}
