//! The end of the loop, once a signal stops the web monitor (#1414;
//! resolution #238, item 4; #1015, item 24). It says first that the web
//! monitor stops, so that the library's thread begins to leave the
//! sessions, and closes every web view with 4002. Then it stays only for
//! the web views to take the close, for [`ANSWER_WITHIN`] on the web
//! monitor's clock at most, so that no browser holds up the stop. Nobody
//! is admitted any more, no command is answered, and a further signal is
//! not looked at: the stop is under way.
//!
//! A web monitor that restarts in place for an upgrade (#1415; resolution
//! #238, item 9) ends its loop the same way: it says that it restarts, so
//! that the library's thread gives every session up first, and closes its
//! web views with 4001, but those at a public address that is not served
//! after it with 4004 (#1416).
use super::{Hall, TICK};
use crate::{
    clock::{Clock, Now},
    request::Addresses,
};
use climon2_core::config::web::Origin;
use climon2_platform::waiting;
use std::{io, iter, time::Duration};

/// How long the web views of a web monitor that stops have, all together,
/// to answer their close. It is no setting.
pub(crate) const ANSWER_WITHIN: Duration = Duration::from_secs(2);

/// Ends what the loop does in `hall`, by `clock`, and gives when it did.
/// The last use of each browser that is connected is saved, as when its
/// last web view leaves.
pub(super) fn stop(hall: &mut Hall<'_>, clock: &mut dyn Clock) -> io::Result<Now> {
    hall.board.lines().stops();
    let now = clock.now();
    hall.views.stop(now.monotonic);
    answered(hall, clock, now)
}

/// Ends what the loop does in `hall`, by `clock`, for a web monitor that
/// restarts in place: as [`stop`] does, with 4001 for its web views, and
/// with 4004 for those at a public address that is not one of `serves`,
/// which it will be served at then.
pub(super) fn restart(
    hall: &mut Hall<'_>,
    clock: &mut dyn Clock,
    serves: &[Origin],
) -> io::Result<Now> {
    let served = Addresses::new(super::port(hall.listeners)?, serves);
    hall.board.lines().restarts();
    let now = clock.now();
    hall.views.withdrawn(&served, now.monotonic);
    hall.views.restart(now.monotonic);
    answered(hall, clock, now)
}

/// Stays for the web views of `hall`, which were closed at `now`, to take
/// the close. The last use of each browser that is connected is saved.
/// Every web view ended by then (`views::ending`), whether its browser
/// took the close or not. Gives `now`.
fn answered(hall: &mut Hall<'_>, clock: &mut dyn Clock, now: Now) -> io::Result<Now> {
    hall.uses.turn(iter::empty(), now);
    let until = now.monotonic + ANSWER_WITHIN;
    while hall.views.len() > 0 && clock.now().monotonic < until {
        let ready = ready(hall)?;
        hall.views
            .stopped(&ready, now.monotonic, hall.notifications);
        clock.turn_ended()?;
    }
    hall.views.left(now.monotonic, hall.notifications);
    Ok(now)
}

/// Whether each web view has something to act on, after waiting a tick for
/// any. Each is read as long as its socket may hold something that was
/// read from the connection already.
fn ready(hall: &Hall<'_>) -> io::Result<Vec<bool>> {
    let mut watches: Vec<_> = hall.views.watches().collect();
    super::uninterrupted(waiting::wait(&mut watches, TICK))?;
    let held = hall.views.held();
    let ready = watches.iter().zip(held);
    Ok(ready.map(|(watch, held)| watch.ready() | held).collect())
}

#[cfg(test)]
mod tests {
    // WLIFE-02 of the web monitor acceptance documents, at Contract: how
    // long a stop stays for its web views, on a clock that the test
    // moves. Each expectation is written from that row, from resolutions
    // #238 (item 4), #1015 (item 24) and #1132 (item 16).
    use super::{super::tests::Place, *};
    use crate::{
        browsers::{self, Paired},
        signin::tests::{HERE, paired_at},
        socket::{
            Socket,
            tests::{closing, connected, framed, rest},
        },
        visitors::Signed,
    };
    use climon2_platform::loopback::Loopback;
    use std::{io::Write, net::TcpStream};
    use tungstenite::Message;

    /// When these tests' web monitor is stopped.
    const THEN: Duration = Duration::from_secs(1_797_498_720);

    fn at(after: Duration) -> Now {
        Now {
            monotonic: after,
            wall: THEN + after,
        }
    }

    /// A clock that gives each of `readings` once and then stays at the
    /// last, and counts the turns that ended. A stop that never ends
    /// fails its test at a turn that none needs.
    struct Readings {
        readings: Vec<Duration>,
        ended: usize,
    }

    impl Readings {
        fn of(readings: &[Duration]) -> Self {
            let readings = readings.iter().rev().copied().collect();
            Self { readings, ended: 0 }
        }
    }

    impl Clock for Readings {
        fn now(&mut self) -> Now {
            let last = self.readings[0];
            let next = self.readings.pop().unwrap_or(last);
            if self.readings.is_empty() {
                self.readings.push(next);
            }
            at(next)
        }

        fn turn_ended(&mut self) -> io::Result<()> {
            self.ended += 1;
            assert!(self.ended < 1000, "the stop does not end");
            Ok(())
        }
    }

    /// A web view of `paired` that signed in: the browser's end.
    fn signed_in(hall: &mut Hall<'_>, paired: Paired) -> TcpStream {
        let (end, stream) = connected();
        let signed = Signed {
            stream,
            socket: Socket::after(Vec::new()),
            browser: paired,
            since: Duration::ZERO,
            challenge: 0,
        };
        hall.views
            .admit(vec![signed], at(Duration::ZERO), hall.notifications);
        end
    }

    /// Runs `test` in a hall of its own, in whose folder `paired` is
    /// paired.
    fn in_hall(paired: &Paired, test: impl FnOnce(&mut Hall<'_>, &std::path::Path)) {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let (listeners, mut place) = ([listener], Place::new());
        let folder = place.folder().to_owned();
        browsers::add(&folder, &paired.browser, THEN).unwrap();
        test(&mut Hall::behind(place.doors(&listeners)).unwrap(), &folder);
    }

    /// WLIFE-02 (PS4, L24): a browser that never answers its close is
    /// waited for until 2 seconds after the stop and not a millisecond
    /// longer. It has the close all the same.
    #[test]
    fn wlife_02_a_browser_that_never_answers_holds_the_stop_for_2_seconds() {
        const MILLI: Duration = Duration::from_millis(1);
        let began = Duration::from_secs(5);
        let until = began + Duration::from_secs(2);
        let phone = paired_at(HERE, "Phone");
        in_hall(&phone, |hall, _| {
            let silent = signed_in(hall, phone.clone());
            let mut clock = Readings::of(&[began, began, until - MILLI, until]);
            assert!(!hall.board.lines().stopping());
            stop(hall, &mut clock).unwrap();
            assert!(hall.board.lines().stopping());
            assert!(!hall.board.lines().restarting(), "a stop is no restart");
            assert_eq!(clock.ended, 2, "a turn at each time before the bound");
            assert_eq!(hall.views.len(), 1);
            hall.views = Default::default();
            assert_eq!(rest(&silent), closing(4002));
        });
    }

    /// WLIFE-03 (PS9, L24): a web monitor that restarts in place says so,
    /// closes its web views with 4001 and stays for them as a stop does:
    /// until 2 seconds after, and not a millisecond longer. The last use
    /// of its browser is saved.
    #[test]
    fn wlife_03_a_restart_closes_with_4001_and_stays_2_seconds_at_most() {
        const MILLI: Duration = Duration::from_millis(1);
        let began = Duration::from_secs(60);
        let until = began + Duration::from_secs(2);
        let phone = paired_at(HERE, "Phone");
        in_hall(&phone, |hall, folder| {
            let silent = signed_in(hall, phone.clone());
            hall.uses.turn(hall.views.paired(), at(Duration::ZERO));
            hall.uses.turn(hall.views.paired(), at(began));
            let mut clock = Readings::of(&[began, began, until - MILLI, until]);
            assert!(!hall.board.lines().restarting());
            restart(hall, &mut clock, &[]).unwrap();
            assert!(hall.board.lines().restarting());
            assert!(hall.board.lines().stopping());
            assert_eq!(clock.ended, 2, "a turn at each time before the bound");
            hall.views = Default::default();
            assert_eq!(rest(&silent), closing(4001));
            let used = browsers::read(folder).unwrap()[0].last_used();
            assert_eq!(used, THEN.as_secs() + 60);
        });
    }

    /// WLIFE-04 (C26, L24): a web view at a public address that is not
    /// served after the restart is closed with 4004. One at an address that
    /// is, and one at `localhost`, are closed with 4001.
    #[test]
    fn wlife_04_a_restart_closes_the_web_views_at_an_address_that_goes_with_4004() {
        const GOES: &str = "https://goes.example";
        const STAYS: &str = "https://stays.example";
        in_hall(&paired_at(HERE, "Phone"), |hall, _| {
            let ends = [GOES, STAYS, HERE].map(|at| signed_in(hall, paired_at(at, "Phone")));
            for mut end in &ends {
                end.write_all(&framed(vec![Message::Close(None)])).unwrap();
            }
            let serves = [Origin::parse(STAYS).unwrap()];
            restart(hall, &mut Readings::of(&[Duration::ZERO]), &serves).unwrap();
            let codes = [4004, 4001, 4001].map(closing);
            assert_eq!(ends.each_ref().map(rest), codes);
        });
    }

    /// WLIFE-02 (L24): once every browser has answered its close the stop
    /// is over, on a clock that stands still. The last use of a browser
    /// is saved as when its last web view leaves: the time of the turn
    /// that last found it connected (D16).
    #[test]
    fn wlife_02_a_stop_is_over_once_every_browser_answered() {
        let phone = paired_at(HERE, "Phone");
        in_hall(&phone, |hall, folder| {
            let ends = [(); 2].map(|()| signed_in(hall, phone.clone()));
            hall.uses.turn(hall.views.paired(), at(Duration::ZERO));
            hall.uses
                .turn(hall.views.paired(), at(Duration::from_secs(60)));
            for mut end in &ends {
                end.write_all(&framed(vec![Message::Close(None)])).unwrap();
            }
            stop(hall, &mut Readings::of(&[Duration::from_secs(90)])).unwrap();
            assert_eq!(hall.views.len(), 0);
            for end in &ends {
                assert_eq!(rest(end), closing(4002));
            }
            let used = browsers::read(folder).unwrap()[0].last_used();
            assert_eq!(used, THEN.as_secs() + 60);
        });
    }

    /// WLOG-01, WLOG-05 (D2, D14): a web monitor that ends records each
    /// of its web views as it ended, one that answered its close and one
    /// that did not, at the time of the stop, and says once that their
    /// browser left. A restart does the same with its own reason.
    #[test]
    fn wlog_01_each_web_view_of_a_web_monitor_that_ends_is_recorded() {
        use super::super::{Due, Ended, Left, closed};
        use crate::{log::tests::Held, records::Records, terminal::tests::Printed};
        use climon2_platform::upgrade::Restart;
        let phone = paired_at(HERE, "Phone");
        let restart = || Restart {
            into: "1.2.3".parse().unwrap(),
            launcher: "c2".into(),
        };
        let due = Left::Due(Due {
            restart: restart(),
            serves: Vec::new(),
        });
        let lefts = [
            (Left::Stopped(15), "\"stopped\" code=4002"),
            (due, "\"restarting\" code=4001"),
        ];
        for (left, reason) in lefts {
            let expected = match &left {
                Left::Stopped(signal) => Ended::Stopped(*signal),
                Left::Due(_) => Ended::Restarting(restart()),
            };
            let (held, printed) = (Held::with_room(usize::MAX), Printed::default());
            in_hall(&phone, |hall, _| {
                let mut answers = signed_in(hall, phone.clone());
                let _silent = signed_in(hall, phone.clone());
                let closing = framed(vec![Message::Close(None)]);
                answers.write_all(&closing).unwrap();
                let began = Duration::from_secs(90);
                let mut clock = Readings::of(&[began, began, began + ANSWER_WITHIN]);
                let ended = crate::log::tests::logged(&held, |log| {
                    let lines = printed.lines(|_| 0);
                    let mut records = Records::since(at(Duration::ZERO), log, lines);
                    closed(hall, &mut clock, &mut records, left).unwrap()
                });
                assert_eq!(ended, expected);
            });
            let log = held.text();
            let records: Vec<&str> = log.lines().collect();
            assert_eq!(records.len(), 2, "{log}");
            for (record, views) in records.iter().zip([1, 0]) {
                let ended = format!(
                    "web view ended browser=\"Phone\" id={} reason={reason} views={views} \
                     connected_ms=90000 ",
                    phone.id()
                );
                assert!(record.contains(&ended), "{ended}\n{record}");
            }
            let line = format!(
                "2026-12-17 09:13:30 c2 web: \"Phone\" ({}) left\n",
                phone.id()
            );
            assert_eq!(printed.text().replace('|', ""), line);
        }
    }

    /// A wait that a signal interrupted is no failure, and any other error
    /// is.
    #[test]
    fn only_an_interrupted_wait_is_no_failure() {
        let waited = |kind: io::ErrorKind| super::super::uninterrupted(Err(kind.into()));
        assert!(waited(io::ErrorKind::Interrupted).is_ok());
        let failed = waited(io::ErrorKind::OutOfMemory).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::OutOfMemory);
        assert!(super::super::uninterrupted(Ok(1)).is_ok());
    }
}
