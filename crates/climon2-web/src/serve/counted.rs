//! What a turn of the loop counts of its visitors, and when the summary
//! leaves (spec #1300, WLIM-04 and WLOG-03; resolution #1134, items 30 and
//! 39). Each expectation is written from those rows.
use super::{tests::Place, *};
use crate::{
    records::tests::printing, refused::Reason, terminal::tests::Printed, visitors::WITHIN,
};
use climon2_platform::loopback::Loopback;
use climon2_test_term::give_up;
use std::io::{Read, Write};

/// `millis` after a start at zero.
fn at(millis: u64) -> Now {
    Now {
        monotonic: Duration::from_millis(millis),
        wall: Duration::from_millis(millis),
    }
}

/// One turn of `hall` at `now`, with its own wait.
fn turn_at(hall: &mut Hall<'_>, now: Now, records: &mut Records) {
    let ready = ready(hall).unwrap();
    turn(hall, &ready, now, records).unwrap();
}

/// Whether the web monitor ended `stream`, which holds nothing unread.
fn ended(mut stream: &TcpStream) -> bool {
    stream.read(&mut [0]).is_ok_and(|read| read == 0)
}

/// A turn counts what its visitors are refused: a request that fails a
/// check, a visitor that made room for a newer one, and one that reached
/// its 10 seconds unfinished, which is closed then and not a millisecond
/// before. A visitor that was answered and left is counted once, for its
/// refusal. The numbers leave as one line when the minute is over, and
/// none are left.
#[test]
fn a_turn_counts_its_visitors_and_the_minute_tells_them_once() {
    let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
    let address = listener.local_addr().unwrap();
    let (listeners, mut place) = ([listener], Place::new());
    let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
    let printed = Printed::default();
    let mut records = printing(at(0), printed.lines(|_| 0));
    let connect = || {
        let stream = TcpStream::connect(address).unwrap();
        stream.set_nonblocking(true).unwrap();
        stream
    };

    // One request for what is not on the closed list, answered and gone.
    let mut asking = connect();
    asking
        .write_all(b"GET /nothing HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    give_up::wait_for("the refusal and its end", || {
        turn_at(&mut hall, at(0), &mut records);
        let mut answer = [0; 1024];
        matches!(asking.read(&mut answer), Ok(0)).then_some(())
    });
    drop(asking);
    give_up::wait_for("the visitor to be let go", || {
        turn_at(&mut hall, at(0), &mut records);
        (hall.visitors.len() == 0).then_some(())
    });
    assert_eq!(hall.site.refused().of(Reason::Path), 1);
    assert_eq!(hall.site.refused().total(), 1);

    // 64 that never finish, and one more: the oldest makes room.
    let silent: Vec<_> = (0..MOST).map(|_| connect()).collect();
    give_up::wait_for("all 64 to be admitted", || {
        turn_at(&mut hall, at(0), &mut records);
        (hall.visitors.len() == MOST).then_some(())
    });
    assert_eq!(hall.site.refused().total(), 1, "none made room yet");
    let newest = connect();
    give_up::wait_for("the oldest to make room", || {
        turn_at(&mut hall, at(1), &mut records);
        ended(&silent[0]).then_some(())
    });
    assert_eq!(hall.visitors.len(), MOST);
    assert_eq!(hall.site.refused().of(Reason::Displaced), 1);

    // A millisecond before their 10 seconds all are still held.
    let last = u64::try_from(WITHIN.as_millis()).unwrap() - 1;
    turn_at(&mut hall, at(last), &mut records);
    assert_eq!(hall.visitors.len(), MOST);
    assert_eq!(hall.site.refused().of(Reason::Deadline), 0);
    // At 10 seconds the 63 accepted at zero are closed, and the newest,
    // accepted a millisecond later, is not.
    turn_at(&mut hall, at(last + 1), &mut records);
    assert_eq!(hall.visitors.len(), 1);
    assert_eq!(hall.site.refused().of(Reason::Deadline), 63);
    assert!(silent[1..].iter().all(|stream| ended(stream)));
    assert!(!ended(&newest));
    turn_at(&mut hall, at(last + 2), &mut records);
    assert_eq!(hall.visitors.len(), 0);
    assert_eq!(hall.site.refused().of(Reason::Deadline), 64);
    assert!(ended(&newest));

    // Nothing is told before the minute is over, and all of it then.
    turn_at(&mut hall, at(59_999), &mut records);
    assert_eq!(hall.site.refused().total(), 66);
    turn_at(&mut hall, at(60_000), &mut records);
    assert_eq!(hall.site.refused().total(), 0);
    turn_at(&mut hall, at(120_000), &mut records);
    drop(records);
    assert_eq!(
        printed.text().replace('|', ""),
        "1970-01-01 00:01:00 c2 web: visitors refused: 66 (1 not found, \
         1 displaced by newer connections, 64 unfinished after 10 seconds)\n"
    );
}
