//! The web views at a public address that is not served any more (#1387;
//! WLOSS-13): each is closed with 4004, so its page can say which address
//! went, and not only that the connection did. Its session goes back at
//! once, as that of every web view the web monitor closes itself.
//!
//! It is judged by the addresses served now, not by the withdrawal: a web
//! view that was still signing in when its address was withdrawn is closed
//! before it is told anything, and asking twice closes nothing twice.
use super::Views;
use crate::{request::Addresses, socket::close};
use std::time::Duration;

impl Views {
    /// Closes, at `now`, every web view whose browser is paired at a
    /// public address that is not among `addresses`.
    pub(crate) fn withdrawn(&mut self, addresses: &Addresses, now: Duration) {
        let views = self.views.iter_mut();
        views
            .filter(|view| addresses.withdrew(&view.browser.paired.browser.address))
            .for_each(|view| view.parts(close::WITHDRAWN, now));
    }
}

#[cfg(test)]
mod tests {
    // WLOSS-13 and WMSG-07 of the web monitor acceptance documents, at
    // Contract: what becomes of the web views at an address that is
    // withdrawn. Written from those rows and the web view protocol's close
    // codes.
    use super::*;
    use crate::{
        signin::tests::{HERE, paired_at},
        socket::tests::closing,
        views::tests::{AT, Hall, quiet},
    };
    use climon2_core::config::web::Origin;
    use std::io::Read;

    /// Only the web views at the withdrawn address are closed, with 4004
    /// and once. One that has said nothing yet is closed as well, and
    /// nothing of any is kept for a grace.
    #[test]
    fn wloss_13_the_web_views_at_a_withdrawn_address_are_closed_with_4004() {
        let origins =
            ["https://a.example", "https://b.example"].map(|one| Origin::parse(one).unwrap());
        let mut hall = Hall::new();
        let mut browsers = ["https://a.example", "https://b.example", HERE]
            .map(|address| hall.signs_in_as(paired_at(address, "Phone"), AT));
        let mut addresses = Addresses::new(7280, &origins);
        hall.views.withdrawn(&addresses, AT);
        assert!(browsers.iter().all(quiet), "every address is served");
        addresses.withdraws(&origins[0]);
        hall.views.withdrawn(&addresses, AT);
        hall.views.withdrawn(&addresses, AT);
        let mut closed = closing(close::WITHDRAWN);
        assert_eq!(closed, closing(4004));
        browsers[0].read_exact(&mut closed).unwrap();
        assert_eq!(closed, closing(4004));
        assert!(browsers.iter().all(quiet), "closed once, and no other");
    }
}
