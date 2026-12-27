//! The requests of a web view about notifications: each acts for the
//! paired browser of the web view that sent it, and for no other, and
//! its answer is what [`crate::push::Subscribers`] came to. One request
//! names another browser: it turns that browser's notifications off
//! ([`mutes`]), and none turns them on (resolution #927, item 23).
use super::{Member, News};
use crate::{
    asked::{Answer, Code, Refusal},
    push::Refused,
};
use serde_json::Value;

/// `refused` as the refusal of a `result`. A push host that is not sent
/// to is named on the serving machine alone, so the web view is told no
/// reason.
fn refusal(refused: Refused) -> Refusal {
    match refused {
        Refused::Unavailable(text) => Refusal {
            code: Code::Unavailable,
            text: Some(text),
        },
        Refused::PushHost => Refusal {
            code: Code::PushHost,
            text: None,
        },
    }
}

/// The key a browser subscribes with, as the one field of a `result`.
pub(super) fn key(news: &mut News<'_>) -> Result<[Value; 1], Refusal> {
    let key = news.notifications.key().map_err(refusal)?;
    Ok([Value::String(key)])
}

/// Turns the notifications of `browser` on, in the turn of `news`, with
/// the subscription of the address `endpoint` and the keys `key` and
/// `secret`. A `renewal` is a subscription that the page made again by
/// itself: it gets no test notification. None when `key` and `secret` are
/// not the keys of a subscription.
pub(super) fn turns_on(
    (endpoint, key, secret): (&str, &str, &str),
    renewal: bool,
    browser: &Member,
    news: &mut News<'_>,
) -> Option<Answer> {
    let browser = &browser.paired.browser;
    let subscription = (endpoint, key, secret);
    let turned = news.notifications.turn_on(browser, subscription, renewal)?;
    Some(turned.map_err(refusal))
}

/// Turns the notifications of `browser` off, in the turn of `news`.
pub(super) fn turns_off(browser: &Member, news: &mut News<'_>) -> Answer {
    let turned = news.notifications.turn_off(&browser.paired.browser);
    turned.map_err(refusal)
}

/// Turns off the notifications of the paired browser with the browser ID
/// `id`, in the turn of `news`, at every address it was paired at. Refused
/// with `gone` when no paired browser has that ID. One whose notifications
/// were off is left as it is, which is no refusal.
pub(super) fn mutes(id: &str, news: &mut News<'_>) -> Answer {
    match news.notifications.mute(id) {
        Ok(true) => Ok(()),
        Ok(false) => Err(Refusal {
            code: Code::Gone,
            text: None,
        }),
        Err(refused) => Err(refusal(refused)),
    }
}

/// Chooses whether the notifications of `browser` `hide` session names,
/// in the turn of `news`.
pub(super) fn hides(hide: bool, browser: &Member, news: &mut News<'_>) -> Answer {
    let chosen = news.notifications.hide_names(&browser.paired.browser, hide);
    chosen.map_err(refusal)
}

#[cfg(test)]
mod tests {
    // WPUSH-01 of the web monitor acceptance documents, at Contract: a
    // browser turns its own notifications on and off over its signed-in
    // connection, and no other's. Each expectation is written from that
    // row, from resolution #927, items 14, 21, 23 and 29, and from the
    // pages of the four messages.
    use crate::views::tests::{AT, FIRST, Frame, Hall, quiet, said, told};
    use crate::{
        browsers::{self, Paired},
        hello::tests::HELLO,
        key::tests::DOUBLED,
        key_files,
        pairing::tests::browser as named,
        push::{
            Subscribers,
            tests::{KEY_FILE, SUBSCRIPTION, SUBSCRIPTIONS_FILE},
        },
        signin::tests::{HERE, paired_at},
        socket::tests::{browser, framed},
    };
    use climon2_test_term::give_up;
    use serde_json::{Value, json};
    use std::{io::Write, net::TcpStream, time::Duration};
    use tungstenite::WebSocket;

    type Browser = WebSocket<TcpStream>;

    fn done(id: u64) -> Value {
        json!({ "type": "result", "id": id, "error": null })
    }

    fn unavailable(id: u64, text: &str) -> Value {
        let error = json!({ "code": "unavailable", "text": text });
        json!({ "type": "result", "id": id, "error": error })
    }

    fn on(id: u64, endpoint: &str) -> Value {
        let [_, key, secret] = SUBSCRIPTION;
        json!({ "type": "notifications_on", "id": id, "endpoint": endpoint, "key": key,
            "secret": secret, "renewal": false })
    }

    fn off(id: u64) -> Value {
        json!({ "type": "notifications_off", "id": id })
    }

    fn hide(id: u64, hide: bool) -> Value {
        json!({ "type": "notifications_hide_names", "id": id, "hide": hide })
    }

    /// The second paired browser of these tests.
    fn laptop() -> Paired {
        Paired::at(named(DOUBLED, "Laptop"), 1_797_498_720)
    }

    /// A hall with the web views of two paired browsers, the phone's
    /// first, that have said `hello` and read what follows it. Both
    /// browsers are in the file of paired browsers.
    fn two() -> (Hall, [Browser; 2]) {
        let mut hall = Hall::new();
        let mut views = Vec::new();
        for (index, paired) in [paired_at(HERE, "Phone"), laptop()].into_iter().enumerate() {
            browsers::add(hall.home.path(), &paired.browser, Duration::from_secs(5)).unwrap();
            let stream = hall.signs_in_as(paired, AT);
            let mut view = browser(stream);
            asks(
                &mut hall,
                index,
                &mut view,
                &serde_json::from_str(HELLO).unwrap(),
            );
            assert_eq!(FIRST.map(|_| said(&mut view)), FIRST);
            views.push(view);
        }
        (hall, views.try_into().expect("two"))
    }

    /// The web view at `index` sends `message`, and a turn reads it.
    fn asks(hall: &mut Hall, index: usize, view: &mut Browser, message: &Value) {
        let sent = framed(vec![Frame::text(message.to_string())]);
        view.get_mut().write_all(&sent).unwrap();
        give_up::wait_for("the message to arrive", || {
            hall.arrived(index).then_some(())
        });
        let ready: Vec<bool> = (0..hall.views.len()).map(|at| at == index).collect();
        hall.turn(&ready, AT);
    }

    /// The `result` of `request`, sent by the web view at `index`.
    fn answer(hall: &mut Hall, index: usize, view: &mut Browser, request: &Value) -> Value {
        asks(hall, index, view, request);
        told(view)
    }

    /// The subscriptions the home's file holds: the browser, where it is
    /// sent, and whether it hides names. None without a file.
    fn file(hall: &Hall) -> Option<Vec<(String, String, bool)>> {
        let text = std::fs::read(hall.home.path().join(SUBSCRIPTIONS_FILE)).ok()?;
        let file: Value = serde_json::from_slice(&text).unwrap();
        let entries = file["subscriptions"].as_array().unwrap().iter();
        let text = |entry: &Value, member: &str| entry[member].as_str().unwrap().to_owned();
        let entry = |entry: &Value| {
            assert_eq!(entry["address"], HERE);
            let hidden = entry["hide_names"].as_bool().unwrap();
            (text(entry, "browser"), text(entry, "endpoint"), hidden)
        };
        Some(entries.map(entry).collect())
    }

    /// WPUSH-01 (N4, N14, N21, N29): two browsers are paired and signed
    /// in, and until one asks, the home has no key, no subscription and
    /// nothing was sent. The key is made by the first request for it and
    /// is given in its `result`. Turning notifications on keeps one
    /// subscription, for the browser whose connection asked, and sends
    /// that browser one test notification signed with that key. The
    /// other web view is told nothing of any of it.
    #[test]
    fn wpush_01_a_browser_turns_its_own_notifications_on_and_gets_one_test() {
        let (mut hall, [mut phone, mut laptop]) = two();
        let home = hall.home.path().to_owned();
        assert!(!home.join(KEY_FILE).exists());
        assert_eq!(file(&hall), None);
        assert!(hall.carried.posts().is_empty());

        let key = json!({ "type": "notifications_key", "id": 1 });
        let result = answer(&mut hall, 1, &mut laptop, &key);
        let given = result["key"].as_str().expect("the key").to_owned();
        let expected = json!({ "type": "result", "id": 1, "error": null, "key": given });
        assert_eq!(result, expected);
        key_files::assert_owner_only_file(&home.join(KEY_FILE));
        assert_eq!(file(&hall), None, "a key is no subscription");
        assert!(hall.carried.posts().is_empty());
        // The home has one key: the other browser is given the same.
        let key = json!({ "type": "notifications_key", "id": 1 });
        assert_eq!(answer(&mut hall, 0, &mut phone, &key)["key"], given);

        let [endpoint, _, _] = SUBSCRIPTION;
        assert_eq!(answer(&mut hall, 1, &mut laptop, &on(2, endpoint)), done(2));
        key_files::assert_owner_only_file(&home.join(SUBSCRIPTIONS_FILE));
        let theirs = self::laptop().browser.key.text();
        let kept = vec![(theirs.clone(), endpoint.to_owned(), false)];
        assert_eq!(file(&hall), Some(kept.clone()));
        let posts = hall.carried.awaited(1);
        assert_eq!(posts.len(), 1, "one test notification");
        assert_eq!(posts[0].endpoint.text(), endpoint);
        assert!(posts[0].authorization.ends_with(&format!(", k={given}")));

        // The phone's web view can change nothing of the laptop's.
        assert_eq!(answer(&mut hall, 0, &mut phone, &off(2)), done(2));
        let not_on = "Notifications are not on in this browser.";
        let refused = answer(&mut hall, 0, &mut phone, &hide(3, true));
        assert_eq!(refused, unavailable(3, not_on));
        assert_eq!(file(&hall), Some(kept));
        assert!(quiet(phone.get_ref()) && quiet(laptop.get_ref()));

        // The laptop hides its names, and turns its notifications off.
        assert_eq!(answer(&mut hall, 1, &mut laptop, &hide(3, true)), done(3));
        let hidden = vec![(theirs, endpoint.to_owned(), true)];
        assert_eq!(file(&hall), Some(hidden));
        assert_eq!(answer(&mut hall, 1, &mut laptop, &off(4)), done(4));
        assert_eq!(file(&hall), Some(Vec::new()));
        assert_eq!(hall.carried.posts().len(), 1, "no second test");
    }

    /// WPUSH-06 at Contract: a `notifications_on` that says it is a
    /// renewal keeps the subscription as any other does. The one test
    /// notification that follows is for the browser whose user turned
    /// them on.
    #[test]
    fn wpush_06_a_renewal_keeps_the_subscription_and_a_press_is_tested() {
        let (mut hall, [mut phone, mut laptop]) = two();
        let [endpoint, _, _] = SUBSCRIPTION;
        let mut renewal = on(1, endpoint);
        renewal["renewal"] = json!(true);
        assert_eq!(answer(&mut hall, 1, &mut laptop, &renewal), done(1));
        let theirs = self::laptop().browser.key.text();
        let kept = vec![(theirs, endpoint.to_owned(), false)];
        assert_eq!(file(&hall), Some(kept));
        let other = "https://push.example.net/push/phone";
        assert_eq!(answer(&mut hall, 0, &mut phone, &on(1, other)), done(1));
        let posts = hall.carried.awaited(1);
        assert_eq!(posts[0].endpoint.text(), other, "the press alone");
    }

    /// WPUSH-01 (N33, C19): `setup` says whether notifications are
    /// offered. Where they are not, each of the four requests is refused
    /// with the reason, the home gets no key and no subscription, and the
    /// web view stays.
    #[test]
    fn wpush_01_where_they_are_not_offered_setup_says_so_and_every_request_is_refused() {
        let mut hall = Hall::new();
        let stream = hall.signs_in();
        hall.sent(&stream, vec![Frame::text(HELLO)], AT);
        let mut view = browser(stream);
        assert_eq!(told(&mut view)["notifications"], true);

        let mut hall = Hall::new();
        let why = "Notifications are turned off on the serving machine.";
        hall.notifications = Subscribers::none(why);
        let stream = hall.signs_in();
        hall.sent(&stream, vec![Frame::text(HELLO)], AT);
        let mut view = browser(stream);
        assert_eq!(told(&mut view)["notifications"], false);
        let rest: Vec<String> = FIRST[1..].iter().map(|_| said(&mut view)).collect();
        assert_eq!(rest, FIRST[1..]);
        let [endpoint, _, _] = SUBSCRIPTION;
        let requests = [
            json!({ "type": "notifications_key", "id": 1 }),
            on(2, endpoint),
            off(3),
            hide(4, true),
        ];
        for (id, request) in (1..).zip(requests) {
            assert_eq!(
                answer(&mut hall, 0, &mut view, &request),
                unavailable(id, why)
            );
        }
        assert!(!hall.home.path().join(KEY_FILE).exists());
        assert_eq!(file(&hall), None);
        assert_eq!(hall.views.len(), 1);
        assert!(hall.carried.posts().is_empty());
    }

    /// Keys that are no subscription's are a protocol violation: the
    /// socket closes and nothing is kept. An address that is not sent to
    /// is refused as the push host, with no reason given to the web view,
    /// and nothing is kept either.
    #[test]
    fn wpush_01_what_is_no_subscription_is_refused_and_nothing_is_kept() {
        let mut hall = Hall::new();
        let mut view = hall.opened();
        let refused = answer(&mut hall, 0, &mut view, &on(1, "http://push.example.net/a"));
        let error = json!({ "code": "push_host", "text": null });
        assert_eq!(
            refused,
            json!({ "type": "result", "id": 1, "error": error })
        );
        assert_eq!(file(&hall), None);

        let mut wrong = on(2, SUBSCRIPTION[0]);
        wrong["secret"] = json!("not a secret");
        asks(&mut hall, 0, &mut view, &wrong);
        let closed = view.read().unwrap();
        assert!(closed.is_close(), "{closed:?}");
        assert_eq!(file(&hall), None);
        assert!(!hall.home.path().join(KEY_FILE).exists());
        assert!(hall.carried.posts().is_empty());
    }

    /// WPUSH-03 at Contract (N30; K7, K10-12): `notifications_on` is done
    /// only for an address at a known push host or at a listed one, over
    /// HTTPS. For any other, such as a name that only resembles a known
    /// one, plain HTTP, a loopback or a private address, the `result` is
    /// the same refusal with no reason, whatever was wrong, so that the
    /// web view learns only that it did not work. Nothing is kept, made
    /// or sent for it.
    #[test]
    fn wpush_03_only_a_known_or_listed_push_host_is_taken_and_the_web_view_learns_no_reason() {
        let mut hall = Hall::new();
        let phone = paired_at(HERE, "Phone").browser;
        browsers::add(hall.home.path(), &phone, Duration::from_secs(5)).unwrap();
        let mut view = hall.opened();
        let refused = [
            "https://webpush.apple.com/a",
            "https://push.apple.com/a",
            "https://fcm.googleapis.com.example.org/a",
            "https://www.googleapis.com/a",
            "https://push.example.org/a",
            "http://web.push.apple.com/a",
            "http://push.example.net/a",
            "https://localhost/a",
            "https://127.0.0.1/a",
            "https://[::1]/a",
            "https://192.168.1.5/a",
            "https://10.0.0.1:8443/a",
            "https://fcm.googleapis.com:8443/a",
            "https://push.example.net:443/a",
            "https://web.push.apple.com./a",
            "https://Web.push.apple.com/a",
        ];
        let mut id = 0;
        for endpoint in refused {
            id += 1;
            let result = answer(&mut hall, 0, &mut view, &on(id, endpoint));
            let error = json!({ "code": "push_host", "text": null });
            let expected = json!({ "type": "result", "id": id, "error": error });
            assert_eq!(result, expected, "{endpoint}");
            assert_eq!(file(&hall), None, "{endpoint}");
            assert!(!hall.home.path().join(KEY_FILE).exists(), "{endpoint}");
        }
        assert!(hall.carried.posts().is_empty());
        let taken = [
            "https://web.push.apple.com/a",
            "https://fcm.googleapis.com/fcm/send/a",
            "https://jmt17.google.com/fcm/send/a",
            "https://wns2-by3p.notify.windows.com/w/?token=a",
            "https://updates.push.services.mozilla.com/wpush/v2/a",
            // The one host that the setting lists in these tests.
            "https://push.example.net/a",
        ];
        for (sent, endpoint) in (1..).zip(taken) {
            id += 1;
            let result = answer(&mut hall, 0, &mut view, &on(id, endpoint));
            assert_eq!(result, done(id), "{endpoint}");
            let kept = file(&hall).expect("a subscription");
            assert_eq!(kept.len(), 1);
            assert_eq!(kept[0].1, endpoint);
            let posts = hall.carried.awaited(sent);
            assert_eq!(posts.len(), sent);
            assert_eq!(posts[sent - 1].endpoint.text(), endpoint);
        }
    }
}
