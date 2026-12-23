//! What a turn of the loop does for the life of a pairing (spec #1300,
//! WREV-03 and WREV-04; resolutions #236, item 13, and #1132, item 16).
//! Each expectation is written from those rows.
use super::{tests::Place, *};
use crate::{
    browsers::{self, Paired},
    records::tests::unread,
    signin::tests::{HERE, paired_at},
    socket::{Socket, tests::connected},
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
    let nothing = vec![false; hall.listeners.len() + hall.views.len()];
    turn(hall, &nothing, now, &mut unread(at(Duration::ZERO))).unwrap();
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
