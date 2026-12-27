//! A public address that the transport withdraws while the web monitor
//! runs (#1387; WLOSS-13). It is served no more from that turn on: a
//! request that names it is refused as any other address that is not
//! served, no pairing is started for it, and its web views are closed with
//! 4004, and that it was withdrawn is one record (resolution #1132, item
//! 2). An address that the settings list stays, whatever a transport says
//! of it: the user named that one.
//!
//! What a command is told of the addresses is as the web monitor started:
//! a transport's later reports there are the transport plugin
//! specification's (#895).
use super::Hall;

impl Hall<'_> {
    /// Takes what the transport withdrew since the last turn from the
    /// addresses that are served.
    pub(super) fn withdraws(&mut self) {
        for address in self.carrier.withdrawn() {
            if !self.listed.contains(&address) {
                crate::records::address_withdrawn(&address);
                self.visitors.withdraws(&address);
                self.site.withdraws(&address);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // WLOSS-13 of the web monitor acceptance documents, at Contract: what
    // a running web monitor does about an address that its transport
    // withdraws. Written from that row, resolution #1142 (item 18) and the
    // web view protocol's close codes.
    use super::{
        super::tests::{Place, challenged_at, sent_to, taken, turn_of},
        *,
    };
    use crate::{
        browsers,
        log::tests::{Held, logged},
        signin::tests::{answer, paired_at},
        socket::tests::{closing, framed},
        transport::tests::carrying,
    };
    use climon2_core::config::web::Origin;
    use climon2_platform::loopback::Loopback;
    use climon2_test_term::give_up;
    use std::{
        io::{Read, Write},
        net::TcpStream,
        time::Duration,
    };
    use tungstenite::Message;

    const REPORTED: &str = "https://reported.example";
    const LISTED: &str = "https://listed.example";

    /// The first line of what `hall` answers a request for a file that
    /// is not there, at `address`.
    fn asked(hall: &mut Hall<'_>, address: &str) -> String {
        let server = hall.listeners[0].local_addr().unwrap();
        let mut stream = TcpStream::connect(server).unwrap();
        let host = address.strip_prefix("https://").unwrap();
        write!(stream, "GET /nothing HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        stream.set_nonblocking(true).unwrap();
        let mut answer = Vec::new();
        give_up::wait_for("the answer", || {
            turn_of(hall);
            answer.extend(taken(&stream));
            let first = answer.split(|byte| *byte == b'\r').next()?;
            (first.len() < answer.len()).then(|| String::from_utf8(first.to_vec()).unwrap())
        })
    }

    /// From the turn in which the transport withdraws it, an address that
    /// only the transport reported is served no more: a request that names
    /// it is refused, and a web view that was signing in there is closed
    /// with 4004 before it is told anything. One that the settings list
    /// stays, though the transport withdraws it too.
    #[test]
    fn wloss_13_a_withdrawn_address_is_served_no_more_and_its_web_views_are_told() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let (listeners, mut place) = ([listener], Place::new());
        let (carrier, withdraws) = carrying("mytunnel");
        place.carrier = carrier;
        place.listed = vec![Origin::parse(LISTED).unwrap()];
        place.addresses = [REPORTED, LISTED]
            .map(|one| Origin::parse(one).unwrap())
            .into();
        for address in [REPORTED, LISTED] {
            let paired = paired_at(address, "Phone").browser;
            browsers::add(place.folder(), &paired, Duration::from_secs(5)).unwrap();
        }
        let mut hall = Hall::behind(place.doors(&listeners)).unwrap();
        let mut stay = challenged_at(&mut hall, LISTED);
        let mut goes = challenged_at(&mut hall, REPORTED);
        let missing = asked(&mut hall, REPORTED);
        assert!(missing.starts_with("HTTP/1.1 404"), "{missing}");

        let both = [REPORTED, LISTED].map(str::to_owned);
        withdraws.lock().unwrap().extend(both);
        for ((stream, nonce), address) in [(&mut stay, LISTED), (&mut goes, REPORTED)] {
            let signed = Message::text(answer(nonce, address));
            stream.write_all(&framed(vec![signed])).unwrap();
        }
        let closed = closing(4004);
        let held = Held::with_room(usize::MAX);
        let sent = logged(&held, |_| sent_to(&mut hall, &goes.0, closed.len()));
        assert_eq!(sent, closed);
        // WLOG-01 (D2): the address that goes is one record, and the one
        // that stays is none.
        let log = held.text();
        let withdrawn: Vec<&str> = log
            .lines()
            .filter(|one| one.contains("withdrawn"))
            .collect();
        assert_eq!(withdrawn.len(), 1, "{log}");
        assert!(
            withdrawn[0].ends_with(&format!("address withdrawn address={REPORTED}")),
            "{log}"
        );
        give_up::wait_for("the other to sign in", || {
            turn_of(&mut hall);
            (hall.views.len() == 2).then_some(())
        });
        assert_eq!(taken(&stay.0), b"", "the listed address is served");
        let refused = asked(&mut hall, REPORTED);
        assert!(refused.starts_with("HTTP/1.1 421"), "{refused}");
        assert_eq!(asked(&mut hall, LISTED), missing);
        assert_eq!(
            goes.0.read(&mut [0]).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
