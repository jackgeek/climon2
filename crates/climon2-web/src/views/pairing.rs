//! The requests of a web view that pair another browser: what each asks
//! of the pairing, and its answer.
use super::{Member, News};
use crate::{
    asked::{Answer, Code, Refusal},
    site::{Approved, Unstarted},
    standing,
    telling::Told,
};

/// Starts a pairing for `address` in the name of `browser`, in the turn
/// of `news`. None when the web monitor is not served at `address`:
/// nothing is started then, nor when 32 browsers are paired already,
/// which is refused with `full`. A pairing that took another's place leaves
/// that to be said in `told`.
pub(super) fn starts(
    address: &str,
    browser: &Member,
    news: &mut News<'_>,
    told: &mut Told,
) -> Option<Answer> {
    let by = Some(browser.paired.browser.name.clone());
    let started = news
        .site
        .start(browser.place.clone(), by, address, news.now);
    let begun = match started {
        Ok(started) => started?.1,
        Err(unstarted) => return Some(unstarted_for(unstarted)),
    };
    if begun.replaced {
        told.notice(standing::TOOK_PLACE);
    }
    Some(Ok(()))
}

/// The refusal of a pairing that was not started, for `why`.
fn unstarted_for(why: Unstarted) -> Answer {
    match why {
        Unstarted::Full => full(),
        Unstarted::Failed(error) => unavailable(&error.to_string()),
    }
}

/// Approves, under `name`, the browser that waits for the approval of
/// `browser`, in the turn of `news`.
pub(super) fn approves(name: &str, browser: &Member, news: &mut News<'_>) -> Answer {
    match news.site.approve(&browser.place, name, news.now) {
        Some(Approved::Paired) => Ok(()),
        Some(Approved::Full) => full(),
        Some(Approved::NotSaved) => unavailable(standing::NOT_SAVED),
        None => unavailable(standing::NONE_WAITS),
    }
}

/// A pairing that is refused because as many browsers are paired as may
/// be: one must be revoked first.
fn full() -> Answer {
    Err(Refusal {
        code: Code::Full,
        text: None,
    })
}

/// A request that cannot be done now, for the reason `text` gives.
pub(super) fn unavailable(text: &str) -> Answer {
    Err(Refusal {
        code: Code::Unavailable,
        text: Some(text.to_owned()),
    })
}

#[cfg(test)]
mod tests {
    // WSIGN-04 and WSIGN-08 of the web monitor acceptance documents, at
    // Contract: a pairing that a paired browser starts, approves and cancels
    // in a web view, who is told of it, and what becomes of it when that
    // browser's web views go.
    // Each expectation is written from those rows, from resolution #1015,
    // items 31 to 34, and from the web view protocol's Pairing another
    // browser and the pages of its messages.
    use crate::views::tests::{AT, FIRST, Frame, Hall, MILLI, SECOND, WALL, quiet, said, told};
    use crate::{
        browsers::{self, Paired},
        clock::Now,
        hello::tests::HELLO,
        key::tests::{BASE_POINT, CHECK_OF_BASE, DOUBLED, text as key_text},
        pairing::{Starter, tests::browser as named},
        request::{Addresses, Post, Posting},
        signin::tests::{HERE, paired_at},
        site::{Site, tests::LIFE},
        socket::tests::{closing, framed, rest},
    };
    use climon2_test_term::give_up;
    use serde_json::{Value, json};
    use std::{io::Write, net::TcpStream, time::Duration};
    use tungstenite::WebSocket;

    /// The code these tests' web monitor draws from randomness that is all
    /// zero.
    const CODE: &str = "22222222";

    type Browser = WebSocket<TcpStream>;

    fn start(id: u64) -> Frame {
        start_for(id, HERE)
    }

    fn start_for(id: u64, address: &str) -> Frame {
        Frame::text(json!({ "type": "pairing_start", "id": id, "address": address }).to_string())
    }

    fn approve(id: u64, name: &str) -> Frame {
        Frame::text(json!({ "type": "pairing_approve", "id": id, "name": name }).to_string())
    }

    fn cancel(id: u64) -> Frame {
        Frame::text(json!({ "type": "pairing_cancel", "id": id }).to_string())
    }

    fn done(id: u64) -> Value {
        json!({ "type": "result", "id": id, "error": null })
    }

    fn unavailable(id: u64, text: &str) -> Value {
        let error = json!({ "code": "unavailable", "text": text });
        json!({ "type": "result", "id": id, "error": error })
    }

    fn none() -> Value {
        json!({ "type": "pairing", "pairing": null })
    }

    /// The `pairing` of a code that is good for `expires_ms` more.
    fn code(expires_ms: u64) -> Value {
        let pairing = json!({
            "state": "code", "address": HERE, "code": CODE, "expires_ms": expires_ms,
        });
        json!({ "type": "pairing", "pairing": pairing })
    }

    /// The `pairing` once the browser with the key [`BASE_POINT`] entered
    /// the code as `name`, at `address`.
    fn check(address: &str, name: &str) -> Value {
        let pairing = json!({
            "state": "check", "address": address, "check_number": CHECK_OF_BASE,
            "suggested_name": name,
        });
        json!({ "type": "pairing", "pairing": pairing })
    }

    fn notice(text: &str) -> Value {
        json!({ "type": "notice", "text": text })
    }

    /// A turn at `now` in which every web view is read.
    fn turn(hall: &mut Hall, now: Duration) {
        let ready = vec![true; hall.views.len()];
        hall.turn(&ready, now);
    }

    /// The web view at `index` sends `message`, and a turn at `now` reads
    /// it.
    fn asks(hall: &mut Hall, index: usize, browser: &Browser, message: Frame, now: Duration) {
        let mut stream = browser.get_ref();
        stream.write_all(&framed(vec![message])).unwrap();
        give_up::wait_for("the message to arrive", || {
            hall.arrived(index).then_some(())
        });
        turn(hall, now);
    }

    /// A web view of `paired` that said `hello` and has read what it was
    /// told first, but its `pairing`, which is returned.
    fn opens(hall: &mut Hall, paired: Paired, now: Duration) -> (Browser, Value) {
        let stream = hall.signs_in_as(paired, now);
        let index = hall.views.len() - 1;
        let mut browser = crate::socket::tests::browser(stream);
        asks(hall, index, &browser, Frame::text(HELLO), now);
        for kind in &FIRST[..FIRST.len() - 1] {
            assert_eq!(said(&mut browser), *kind);
        }
        let pairing = told(&mut browser);
        (browser, pairing)
    }

    /// Another paired browser than the one of [`Hall::opened`].
    fn laptop() -> Paired {
        Paired::at(named(DOUBLED, "Laptop"), 5)
    }

    /// The browser with the key [`BASE_POINT`] enters `typed` as the code,
    /// at `address` and at `now`, calling itself `name`: what it is answered.
    fn enters(hall: &mut Hall, typed: &str, name: &str, address: &str, now: Duration) -> Value {
        let body = json!({ "code": typed, "key": key_text(BASE_POINT), "name": name }).to_string();
        let posting = Posting {
            post: Post::Pair,
            address: address.to_owned(),
            length: body.len(),
        };
        let now = Now {
            monotonic: now,
            wall: WALL,
        };
        let answer = hall.site.post(&posting, body.as_bytes(), now);
        let sent = [&answer.head[..], answer.body].concat();
        let sent = String::from_utf8(sent).unwrap();
        let (_, object) = sent.split_once("\r\n\r\n").unwrap();
        serde_json::from_str(object).unwrap()
    }

    /// What the new browser is told when it asks after its pairing.
    fn status(hall: &mut Hall) -> Value {
        let body = json!({ "key": key_text(BASE_POINT) }).to_string();
        let posting = Posting {
            post: Post::Status,
            address: HERE.to_owned(),
            length: body.len(),
        };
        let now = Now {
            monotonic: AT,
            wall: WALL,
        };
        let answer = hall.site.post(&posting, body.as_bytes(), now);
        serde_json::from_slice(answer.body).unwrap()
    }

    /// The web views at `browsers`, which are all there are, each answer a
    /// ping, and a turn at `now` reads that: none of them was silent for too
    /// long then. Each has read the ping it was sent.
    fn stay(hall: &mut Hall, browsers: &mut [&mut Browser], now: Duration) {
        for (index, browser) in browsers.iter().enumerate() {
            let pong = framed(vec![Frame::text(json!({ "type": "pong" }).to_string())]);
            browser.get_ref().write_all(&pong).unwrap();
            give_up::wait_for("the pong to arrive", || hall.arrived(index).then_some(()));
        }
        turn(hall, now);
        assert_eq!(hall.views.len(), browsers.len());
        for browser in browsers {
            assert_eq!(said(browser), "ping");
        }
    }

    /// A web view that started a pairing at [`AT`] and has read its `result`
    /// and its `pairing`.
    fn started(hall: &mut Hall) -> Browser {
        let mut view = hall.opened();
        asks(hall, 0, &view, start(1), AT);
        assert_eq!(told(&mut view), done(1));
        assert_eq!(told(&mut view), code(120_000));
        view
    }

    /// As [`started`], with a browser that entered the code at [`AT`] as
    /// `Safari, iPhone`, of which the web view has read.
    fn entered(hall: &mut Hall) -> Browser {
        let mut view = started(hall);
        enters(hall, CODE, "Safari, iPhone", HERE, AT);
        turn(hall, AT);
        assert_eq!(told(&mut view), check(HERE, "Safari, iPhone"));
        view
    }

    /// Turns at `now` until no web view is left.
    fn all_let_go(hall: &mut Hall, now: Duration) {
        give_up::wait_for("the web views to be let go", || {
            turn(hall, now);
            (hall.views.len() == 0).then_some(())
        });
    }

    /// WSIGN-04 (P4-8, W7): a paired browser starts a pairing in a web view
    /// and is shown the code and its two minutes. The new browser enters the
    /// code and is told whose approval it waits for. The web view is then
    /// shown the check number, the name the new browser gave itself and the
    /// address it used, and only its approval admits the browser, under the
    /// name it approves or, with none, under the suggested one.
    #[test]
    fn wsign_04_a_web_view_starts_a_pairing_and_only_its_approval_admits_the_browser() {
        let forwarded = "http://localhost:9000";
        for (approved, name) in [("My phone", "My phone"), ("  ", "Safari, iPhone")] {
            let mut hall = Hall::new();
            let mut view = started(&mut hall);
            assert!(quiet(view.get_ref()));
            assert_eq!(status(&mut hall), json!({ "result": "ended" }));

            let waiting = enters(&mut hall, "2222-2222", "Safari, iPhone", forwarded, AT);
            assert_eq!(
                waiting,
                json!({ "result": "waiting", "started_by": "Phone" })
            );
            turn(&mut hall, AT);
            assert_eq!(told(&mut view), check(forwarded, "Safari, iPhone"));
            assert!(quiet(view.get_ref()));
            assert_eq!(status(&mut hall), json!({ "result": "waiting" }));
            assert_eq!(browsers::read(hall.home.path()).unwrap(), []);

            asks(&mut hall, 0, &view, approve(2, approved), AT);
            assert_eq!(told(&mut view), done(2));
            assert_eq!(told(&mut view), none());
            assert!(quiet(view.get_ref()), "a pairing that paired has no notice");
            assert_eq!(status(&mut hall), json!({ "result": "paired" }));
            let paired = browsers::read(hall.home.path()).unwrap();
            assert_eq!(paired.len(), 1);
            assert_eq!(paired[0].browser.key.text(), key_text(BASE_POINT));
            assert_eq!(paired[0].browser.name.text(), name);
            assert_eq!(paired[0].browser.address, forwarded);
            assert_eq!(paired[0].paired, WALL.as_secs());
            assert_eq!(hall.views.len(), 1);
        }
    }

    /// WSIGN-08 (L31, L33): the `pairing` reaches every web view of the
    /// paired browser that started it, one that connects later too, and any
    /// of them approves. A web view of another paired browser, and one of
    /// the same key at another address, is told nothing of it and can
    /// neither approve nor cancel it.
    #[test]
    fn wsign_08_the_pairing_reaches_every_web_view_of_its_browser_and_no_other() {
        let mut hall = Hall::new();
        let mut first = hall.opened();
        let (mut second, pairing) = opens(&mut hall, paired_at(HERE, "Phone"), AT);
        assert_eq!(pairing, none());
        let (mut other, pairing) = opens(&mut hall, laptop(), AT);
        assert_eq!(pairing, none());
        let elsewhere = paired_at("https://buildbox.example.net", "Phone");
        let (mut moved, pairing) = opens(&mut hall, elsewhere, AT);
        assert_eq!(pairing, none());

        asks(&mut hall, 0, &first, start(1), AT);
        assert_eq!(told(&mut first), done(1));
        assert_eq!(told(&mut first), code(120_000));
        assert_eq!(told(&mut second), code(120_000));
        turn(&mut hall, AT);
        for stranger in [&other, &moved] {
            assert!(quiet(stranger.get_ref()));
        }

        // One that connects 14 seconds later is told what is left, and the
        // others are not told again for that.
        let later = AT + 14 * SECOND;
        stay(
            &mut hall,
            &mut [&mut first, &mut second, &mut other, &mut moved],
            later,
        );
        for browser in [&first, &second, &other, &moved] {
            assert!(quiet(browser.get_ref()));
        }
        let (mut third, pairing) = opens(&mut hall, paired_at(HERE, "Renamed"), later);
        assert_eq!(pairing, code(106_000));
        let (mut late, pairing) = opens(&mut hall, laptop(), later);
        assert_eq!(pairing, none());

        enters(&mut hall, CODE, "Safari, iPhone", HERE, later);
        turn(&mut hall, later);
        for browser in [&mut first, &mut second, &mut third] {
            assert_eq!(told(browser), check(HERE, "Safari, iPhone"));
        }

        // Another paired browser's web views.
        let none_waits = "No browser is waiting for approval here.";
        for (index, stranger) in [(2, &mut other), (3, &mut moved), (5, &mut late)] {
            asks(&mut hall, index, stranger, approve(7, "Mine"), later);
            assert_eq!(told(stranger), unavailable(7, none_waits));
            asks(&mut hall, index, stranger, cancel(8), later);
            assert_eq!(told(stranger), done(8));
            assert!(quiet(stranger.get_ref()));
        }
        assert_eq!(status(&mut hall), json!({ "result": "waiting" }));
        assert_eq!(browsers::read(hall.home.path()).unwrap(), []);

        // Any web view of the one that started it.
        asks(&mut hall, 4, &third, approve(1, ""), later);
        assert_eq!(told(&mut third), done(1));
        turn(&mut hall, later);
        for browser in [&mut first, &mut second, &mut third] {
            assert_eq!(told(browser), none());
            assert!(quiet(browser.get_ref()));
        }
        for stranger in [&other, &moved, &late] {
            assert!(quiet(stranger.get_ref()));
        }
        assert_eq!(status(&mut hall), json!({ "result": "paired" }));
    }

    /// WSIGN-08 (L32-33): a pairing survives the loss of the web view that
    /// started it. The code keeps its two minutes, a browser may enter it
    /// meanwhile, and a web view of the same paired browser that connects is
    /// shown the pairing as it is, and approves it.
    #[test]
    fn wsign_08_a_pairing_survives_its_web_view_and_returns_in_another() {
        let mut hall = Hall::new();
        drop(started(&mut hall));
        all_let_go(&mut hall, AT);
        let last = AT + 120 * SECOND - MILLI;
        turn(&mut hall, last);
        let waiting = enters(&mut hall, CODE, "Tablet", HERE, last);
        assert_eq!(
            waiting["result"], "waiting",
            "the code kept its two minutes"
        );

        let back = AT + 200 * SECOND;
        let (mut view, pairing) = opens(&mut hall, paired_at(HERE, "Phone"), back);
        assert_eq!(pairing, check(HERE, "Tablet"));
        asks(&mut hall, 0, &view, approve(1, ""), back);
        assert_eq!(told(&mut view), done(1));
        assert_eq!(told(&mut view), none());
        assert_eq!(browsers::read(hall.home.path()).unwrap().len(), 1);
    }

    /// WSIGN-08 (L34): a pairing whose paired browser has had no web view
    /// connected for five minutes on end is cancelled, and not a millisecond
    /// before. Another paired browser's web view does not keep it. The web
    /// view that comes back is shown no pairing.
    #[test]
    fn wsign_08_a_pairing_is_cancelled_when_its_browser_was_away_five_minutes() {
        let place = Starter::browser(&paired_at(HERE, "Phone").browser);
        let at = |monotonic| Now {
            monotonic,
            wall: WALL,
        };
        let mut hall = Hall::new();
        let mut view = started(&mut hall);
        // It is there for a minute more, and then gone.
        let last = AT + 60 * SECOND;
        for seconds in [15, 30, 45, 60] {
            stay(&mut hall, &mut [&mut view], AT + seconds * SECOND);
        }
        drop(view);
        all_let_go(&mut hall, last);
        // A browser enters the code after that: its own five minutes end
        // later than the paired browser's.
        enters(&mut hall, CODE, "Tablet", HERE, last + SECOND);
        let (other, _) = opens(&mut hall, laptop(), last + 299 * SECOND);
        let before = last + 300 * SECOND - MILLI;
        turn(&mut hall, before);
        assert!(hall.site.standing(&place, at(before)).under.is_some());
        turn(&mut hall, before + MILLI);
        assert!(
            hall.site
                .standing(&place, at(before + MILLI))
                .under
                .is_none()
        );
        assert_eq!(status(&mut hall), json!({ "result": "ended" }));
        drop(other);

        let (view, pairing) = opens(&mut hall, paired_at(HERE, "Phone"), before + MILLI);
        assert_eq!(pairing, none());
        assert!(quiet(view.get_ref()));
        assert_eq!(browsers::read(hall.home.path()).unwrap(), []);
    }

    /// WSIGN-08 (L34): a paired browser that comes back within the five
    /// minutes keeps its pairing, and its connection counts from the moment
    /// it signed in.
    #[test]
    fn wsign_08_a_browser_that_comes_back_in_time_keeps_its_pairing() {
        let place = Starter::browser(&paired_at(HERE, "Phone").browser);
        let mut hall = Hall::new();
        drop(entered(&mut hall));
        all_let_go(&mut hall, AT);
        let back = AT + 300 * SECOND - MILLI;
        let _signed_in = hall.signs_in_as(paired_at(HERE, "Phone"), back);
        turn(&mut hall, back);
        turn(&mut hall, back + MILLI);
        let now = Now {
            monotonic: back + MILLI,
            wall: WALL,
        };
        // The new browser's own five minutes ended it, and not the absence.
        assert!(hall.site.standing(&place, now).under.is_none());
        assert_eq!(status(&mut hall), json!({ "result": "unanswered" }));
    }

    /// WSIGN-04 (W7): every web view of the paired browser that started a
    /// pairing is told, in a `notice`, how it ended with nobody paired: when
    /// one of them cancels it, when the code reaches its two minutes, and
    /// when another pairing takes its place.
    #[test]
    fn wsign_04_a_pairing_that_ended_with_nobody_paired_is_told_in_a_notice() {
        // Cancelled, with the code out and with a browser waiting.
        for waits in [false, true] {
            let mut hall = Hall::new();
            let mut first = match waits {
                false => started(&mut hall),
                true => entered(&mut hall),
            };
            let (mut second, _) = opens(&mut hall, paired_at(HERE, "Phone"), AT);
            asks(&mut hall, 1, &second, cancel(4), AT);
            assert_eq!(told(&mut second), done(4));
            turn(&mut hall, AT);
            for browser in [&mut first, &mut second] {
                assert_eq!(told(browser), none());
                let cancelled = notice("No browser was paired: it was cancelled.");
                assert_eq!(told(browser), cancelled);
                assert!(quiet(browser.get_ref()));
            }
            assert_eq!(
                enters(&mut hall, CODE, "Phone", HERE, AT)["result"],
                "refused"
            );
            // With none under way a cancel is done all the same.
            asks(&mut hall, 0, &first, cancel(9), AT);
            assert_eq!(told(&mut first), done(9));
            assert!(quiet(first.get_ref()));
        }

        // Two minutes, and not a millisecond before.
        let mut hall = Hall::new();
        let mut view = started(&mut hall);
        for seconds in (15..120).step_by(15) {
            stay(&mut hall, &mut [&mut view], AT + seconds * SECOND);
        }
        stay(&mut hall, &mut [&mut view], AT + 120 * SECOND - MILLI);
        assert!(quiet(view.get_ref()));
        turn(&mut hall, AT + 120 * SECOND);
        assert_eq!(told(&mut view), none());
        let expired = notice("No browser was paired: the code expired.");
        assert_eq!(told(&mut view), expired);

        // Another paired browser starts one: both places are told.
        let mut hall = Hall::new();
        let mut view = entered(&mut hall);
        let (mut other, _) = opens(&mut hall, laptop(), AT);
        asks(&mut hall, 1, &other, start(1), AT);
        assert_eq!(told(&mut other), done(1));
        assert_eq!(told(&mut other), code(120_000));
        let took_place = "This pairing took the place of one that was under way, whose code no \
                          longer works.";
        assert_eq!(told(&mut other), notice(took_place));
        turn(&mut hall, AT);
        assert_eq!(told(&mut view), none());
        let replaced = notice("No browser was paired: a newer pairing took its place.");
        assert_eq!(told(&mut view), replaced);
        assert_eq!(status(&mut hall), json!({ "result": "ended" }));
        assert!(quiet(view.get_ref()) && quiet(other.get_ref()));
    }

    /// WSIGN-04 (P4-8): a pairing that nobody answers ends five minutes
    /// after the code was entered, and not a millisecond before, though its
    /// web view was there all the time. Nobody is paired, both sides are
    /// told that the time ran out, and an approval then finds nothing.
    #[test]
    fn wsign_04_an_unanswered_pairing_ends_at_five_minutes_and_both_sides_are_told() {
        let mut hall = Hall::new();
        let mut view = entered(&mut hall);
        for seconds in (15..300).step_by(15) {
            stay(&mut hall, &mut [&mut view], AT + seconds * SECOND);
        }
        stay(&mut hall, &mut [&mut view], AT + 300 * SECOND - MILLI);
        assert!(quiet(view.get_ref()));
        assert_eq!(status(&mut hall), json!({ "result": "waiting" }));
        turn(&mut hall, AT + 300 * SECOND);
        assert_eq!(told(&mut view), none());
        let unanswered =
            notice("No browser was paired: nobody approved the browser within five minutes.");
        assert_eq!(told(&mut view), unanswered);
        assert_eq!(status(&mut hall), json!({ "result": "unanswered" }));

        asks(&mut hall, 0, &view, approve(2, ""), AT + 300 * SECOND);
        let none_waits = "No browser is waiting for approval here.";
        assert_eq!(told(&mut view), unavailable(2, none_waits));
        assert_eq!(browsers::read(hall.home.path()).unwrap(), []);
        let refused = enters(&mut hall, CODE, "Phone", HERE, AT + 300 * SECOND);
        assert_eq!(refused, json!({ "result": "refused" }));
    }

    /// A paired browser that starts a pairing while it has one under way
    /// replaces its own: the web view that asked is told so, and each of its
    /// web views is shown the newer one.
    #[test]
    fn a_paired_browser_that_starts_again_replaces_its_own_pairing() {
        let mut hall = Hall::new();
        let mut first = entered(&mut hall);
        let (mut second, pairing) = opens(&mut hall, paired_at(HERE, "Phone"), AT);
        assert_eq!(pairing, check(HERE, "Safari, iPhone"));
        asks(&mut hall, 1, &second, start(3), AT);
        assert_eq!(told(&mut second), done(3));
        assert_eq!(told(&mut second), code(120_000));
        let took_place = "This pairing took the place of one that was under way, whose code no \
                          longer works.";
        assert_eq!(told(&mut second), notice(took_place));
        turn(&mut hall, AT);
        assert_eq!(told(&mut first), code(120_000));
        assert!(quiet(first.get_ref()) && quiet(second.get_ref()));
        assert_eq!(status(&mut hall), json!({ "result": "ended" }));
    }

    /// A browser that was approved and could not be saved is not paired: the
    /// request is answered `unavailable`, without the reason, which is the
    /// log's, and every web view of the paired browser is told.
    #[test]
    fn a_browser_that_cannot_be_saved_is_not_paired_and_the_web_view_is_told() {
        let not_saved = "The browser could not be saved, so it was not paired. The web monitor's \
                         log says why.";
        let mut hall = Hall::new();
        let mut view = entered(&mut hall);
        crate::key_files::owner_only_file_anew(hall.home.path().join("browsers.json"), "damaged");
        asks(&mut hall, 0, &view, approve(2, ""), AT);
        assert_eq!(told(&mut view), unavailable(2, not_saved));
        assert_eq!(told(&mut view), none());
        assert_eq!(told(&mut view), notice(not_saved));
        assert!(quiet(view.get_ref()));
        assert_eq!(status(&mut hall), json!({ "result": "ended" }));
    }

    /// Nothing is approved before a browser entered the code or with no
    /// pairing at all, and a pairing that cannot draw its code is not
    /// started: each is answered `unavailable`, and why.
    #[test]
    fn a_request_that_cannot_be_done_now_is_answered_unavailable() {
        let none_waits = "No browser is waiting for approval here.";
        let mut hall = Hall::new();
        let mut view = hall.opened();
        asks(&mut hall, 0, &view, approve(1, "Mine"), AT);
        assert_eq!(told(&mut view), unavailable(1, none_waits));
        asks(&mut hall, 0, &view, start(2), AT);
        assert_eq!(told(&mut view), done(2));
        assert_eq!(told(&mut view), code(120_000));
        asks(&mut hall, 0, &view, approve(3, "Mine"), AT);
        assert_eq!(told(&mut view), unavailable(3, none_waits));
        assert!(quiet(view.get_ref()), "the pairing is as it was");

        let mut hall = Hall::new();
        let dry = |_: &mut [u8]| Err(std::io::Error::other("dry"));
        hall.site = Site::new(hall.home.path(), Addresses::new(7280, &[]), dry, LIFE);
        let mut view = hall.opened();
        asks(&mut hall, 0, &view, start(1), AT);
        assert_eq!(told(&mut view), unavailable(1, "dry"));
        assert!(quiet(view.get_ref()));
    }

    /// WCON-01, WSIGN-04: `localhost` on any port is one address, so a web
    /// view that reached the web monitor through a forward from another
    /// local port starts a pairing for the address it is at, and is shown
    /// that address.
    #[test]
    fn wcon_01_a_web_view_at_a_forwarded_localhost_starts_a_pairing_for_its_own_address() {
        let forwarded = "http://localhost:9000";
        let mut hall = Hall::new();
        let (mut view, pairing) = opens(&mut hall, paired_at(forwarded, "Phone"), AT);
        assert_eq!(pairing, none());
        asks(&mut hall, 0, &view, start_for(1, forwarded), AT);
        assert_eq!(told(&mut view), done(1));
        let pairing = json!({
            "state": "code", "address": forwarded, "code": CODE, "expires_ms": 120_000,
        });
        assert_eq!(
            told(&mut view),
            json!({ "type": "pairing", "pairing": pairing })
        );
        let waiting = json!({ "result": "waiting", "started_by": "Phone" });
        assert_eq!(enters(&mut hall, CODE, "New", forwarded, AT), waiting);
    }

    /// A pairing is started only for an address the web monitor is served
    /// at, and only by a web view that said `hello`: anything else closes
    /// the socket with 4007 and starts nothing.
    #[test]
    fn a_pairing_for_another_address_or_before_hello_closes_and_starts_nothing() {
        for address in [
            "https://localhost:7280",
            "http://127.0.0.1:7280",
            "https://buildbox.example.net",
            "",
        ] {
            let mut hall = Hall::new();
            let view = hall.opened();
            asks(&mut hall, 0, &view, start_for(1, address), AT);
            turn(&mut hall, AT + 10 * SECOND);
            assert_eq!(rest(view.get_ref()), closing(4007), "{address}");
            assert_eq!(hall.site.events(), [], "{address}");
        }
        for request in [start(1), approve(1, ""), cancel(1)] {
            let mut hall = Hall::new();
            let stream = hall.signs_in();
            hall.sent(&stream, vec![request, Frame::text(HELLO)], AT);
            hall.turn(&[true], AT + 10 * SECOND);
            assert_eq!(rest(&stream), closing(4007));
            assert_eq!(hall.site.events(), []);
        }
    }

    fn full(id: u64) -> Value {
        json!({ "type": "result", "id": id, "error": { "code": "full", "text": null } })
    }

    /// WLIM-03 (P13, M13): with 32 browsers paired, a web view's
    /// `pairing_start` is refused with `full`, which says to revoke one
    /// first. Nothing is started, nothing is shown, and the file holds
    /// the same 32. With one fewer, a pairing starts.
    #[test]
    fn wlim_03_a_33rd_pairing_is_refused_with_full_when_a_web_view_starts_it() {
        let mut hall = Hall::new();
        let mut view = hall.opened();
        browsers::tests::fill(hall.home.path(), 32, WALL);
        let held = browsers::read(hall.home.path()).unwrap();
        asks(&mut hall, 0, &view, start(1), AT);
        assert_eq!(told(&mut view), full(1));
        assert!(quiet(view.get_ref()), "no pairing is shown");
        assert_eq!(hall.site.events(), []);
        assert_eq!(browsers::read(hall.home.path()).unwrap(), held);

        let last = browsers::tests::numbered(32).key.browser_id();
        assert_eq!(
            browsers::remove(hall.home.path(), &last, &mut || false)
                .unwrap()
                .len(),
            32
        );
        browsers::tests::fill(hall.home.path(), 31, WALL);
        asks(&mut hall, 0, &view, start(2), AT);
        assert_eq!(told(&mut view), done(2));
        assert_eq!(told(&mut view), code(120_000));
    }

    /// WLIM-03 (M13): the limit is judged again when a browser is
    /// approved. One that was approved after a 32nd browser was paired
    /// meanwhile is refused with `full`: it is not paired, its pairing
    /// has ended, its web view is told why, and nobody was removed.
    #[test]
    fn wlim_03_an_approval_is_refused_with_full_when_32_were_paired_meanwhile() {
        let mut hall = Hall::new();
        browsers::tests::fill(hall.home.path(), 31, WALL);
        let mut view = entered(&mut hall);
        browsers::add(hall.home.path(), &browsers::tests::numbered(32), WALL).unwrap();
        let held = browsers::read(hall.home.path()).unwrap();

        asks(&mut hall, 0, &view, approve(2, "My phone"), AT);
        assert_eq!(told(&mut view), full(2));
        assert_eq!(told(&mut view), none());
        let why = "No browser was paired: 32 browsers are paired already; revoke one first.";
        assert_eq!(told(&mut view), notice(why));
        assert_eq!(status(&mut hall), json!({ "result": "ended" }));
        assert_eq!(browsers::read(hall.home.path()).unwrap(), held);
    }
}
