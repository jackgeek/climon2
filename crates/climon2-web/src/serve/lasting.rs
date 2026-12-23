//! What a turn of the loop does for the life of a pairing (spec #1300,
//! WREV-03 and WREV-04; resolutions #236, item 13, and #1132, item 16).
//! Each expectation is written from those rows.
use super::{tests::Place, *};
use crate::{
    browsers::{self, Life, Paired},
    records::tests::{printing, unread},
    signin::tests::{HERE, paired_at},
    socket::{Socket, tests::connected},
    terminal::tests::Printed,
    visitors::Signed,
};
use climon2_platform::loopback::Loopback;

/// When these tests' browsers were paired, and their web monitor started.
const THEN: Duration = Duration::from_secs(1_797_498_720);
const SECOND: Duration = Duration::from_secs(1);

/// `after` the start, on both clocks.
fn at(after: Duration) -> Now {
    Now {
        monotonic: after,
        wall: THEN + after,
    }
}

/// One turn of `hall` at `now`, in which no connection has sent anything.
fn turn_at(hall: &mut Hall<'_>, now: Now) {
    recorded_turn_at(hall, now, &mut unread(at(Duration::ZERO)));
}

/// As [`turn_at`], with what the turn records going to `records`.
fn recorded_turn_at(hall: &mut Hall<'_>, now: Now, records: &mut Records) {
    let nothing = vec![false; hall.listeners.len() + hall.views.len()];
    turn(hall, &nothing, now, records).unwrap();
}

/// A web view of `paired` that signed in at `now`: the browser's end.
fn signed_in(hall: &mut Hall<'_>, paired: &Paired, now: Now) -> TcpStream {
    let (end, stream) = connected();
    let signed = Signed {
        stream,
        socket: Socket::after(Vec::new()),
        browser: paired.clone(),
        since: now.monotonic,
    };
    hall.views.admit(vec![signed], now.monotonic);
    end
}

/// How long after the start the file of `folder` says that each of its
/// pairings was last used.
fn last(folder: &Path) -> Vec<Duration> {
    let paired = browsers::read(folder).unwrap();
    let since = |paired: &Paired| paired.last_used() - THEN.as_secs();
    paired.iter().map(since).map(Duration::from_secs).collect()
}

/// WREV-04 (D16): a turn saves the last use of a browser whose web view
/// it finds connected, and of one whose last web view it finds gone: the
/// time of the turn before, which still found it. A web view that never
/// said `hello` is a use as any other.
#[test]
fn wrev_04_a_turn_saves_the_last_use_of_a_browser_that_connects_and_that_leaves() {
    let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
    let (listeners, mut place) = ([listener], Place::new());
    let folder = place.folder().to_owned();
    let (phone, laptop) = (
        paired_at(HERE, "Phone"),
        paired_at("http://there", "Laptop"),
    );
    for paired in [&phone, &laptop] {
        browsers::add(&folder, &paired.browser, THEN).unwrap();
    }
    let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
    turn_at(&mut hall, at(SECOND));
    assert_eq!(last(&folder), [Duration::ZERO; 2]);
    let _end = signed_in(&mut hall, &phone, at(SECOND * 2));
    turn_at(&mut hall, at(SECOND * 2));
    assert_eq!(last(&folder), [SECOND * 2, Duration::ZERO]);
    turn_at(&mut hall, at(SECOND * 7));
    assert_eq!(last(&folder), [SECOND * 2, Duration::ZERO]);
    // It did not say hello within its 10 seconds: the turn lets it go.
    turn_at(&mut hall, at(SECOND * 12));
    assert_eq!(hall.views.len(), 0);
    assert_eq!(last(&folder), [SECOND * 7, Duration::ZERO]);
}

/// WREV-03 (P13, D14), evidence for THR-02: a turn ends the pairing that
/// was not used for the days the settings give, at the bound and not a
/// second before, and says so with one line. The pairing of a browser
/// that has a web view stays.
#[test]
fn wrev_03_a_turn_ends_the_pairing_that_was_not_used_for_its_days() {
    let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
    let (listeners, mut place) = ([listener], Place::new());
    place.life = Life::days(2);
    let folder = place.folder().to_owned();
    let (phone, laptop) = (
        paired_at(HERE, "Phone"),
        paired_at("http://there", "Laptop"),
    );
    for paired in [&phone, &laptop] {
        browsers::add(&folder, &paired.browser, THEN).unwrap();
    }
    let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
    let printed = Printed::default();
    let mut records = printing(at(Duration::ZERO), printed.lines(|_| 0));
    let bound = SECOND * 2 * 86_400;
    recorded_turn_at(&mut hall, at(bound - SECOND * 5), &mut records);
    let _end = signed_in(&mut hall, &laptop, at(bound - SECOND));
    recorded_turn_at(&mut hall, at(bound - SECOND), &mut records);
    assert_eq!(browsers::read(&folder).unwrap().len(), 2);
    recorded_turn_at(&mut hall, at(bound), &mut records);
    let kept = browsers::read(&folder).unwrap();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].is(&laptop));
    recorded_turn_at(&mut hall, at(bound + SECOND), &mut records);
    assert_eq!(browsers::read(&folder).unwrap().len(), 1);
    // The laptop's web view never said hello, and is let go by the next
    // turn, days later: its last use is the turn before, so it ends too.
    recorded_turn_at(&mut hall, at(bound * 3), &mut records);
    assert_eq!(browsers::read(&folder).unwrap(), []);
    // Each is said once, at the time of the turn that ended it. The
    // lines are whole once the records are let go.
    drop(records);
    let id = phone.id();
    let said = format!(
        "2026-12-19 09:12:00 c2 web: pairing expired: \"Phone\" ({id}) at {HERE} was not used\n\
         2026-12-23 09:12:00 c2 web: pairing expired: \"Laptop\" ({id}) at http://there was not \
         used\n"
    );
    assert_eq!(printed.text().replace('|', ""), said);
}
