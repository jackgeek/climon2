//! How a test build reaches the push service stand-in (spec #1300,
//! Testing Decisions): compiled only with `test-hooks`, which release
//! builds never enable (ADR 0004).
//!
//! A test build never looks a push host's name up and trusts none of the
//! certificate authorities a shipped build trusts, so it cannot reach a
//! real push service whatever a subscription names. It speaks HTTPS as a
//! shipped build does, and differs in three things:
//!
//! - **Where a request goes.** [`ADDRESS`] names the stand-in's address,
//!   which must be a loopback address. Every request goes there, whatever
//!   host its subscription names. Without the variable a request goes
//!   nowhere, and fails.
//! - **Whose certificate is taken.** [`CERTIFICATE`] names a file that
//!   holds the stand-in's own certificate. That one is taken, for the
//!   names it is for, and no other. Without the variable none is.
//! - **No limit of time.** A send to the stand-in is not given up: a test
//!   never fails for being slow.
use super::{
    https::{Https, Route},
    outbox::Carriers,
    post::Carrier,
};
use std::{env, ffi::OsString, fs, net::SocketAddr, sync::Arc};
use ureq::tls::{Certificate, RootCerts};

/// The variable that names the stand-in's address, as `127.0.0.1:4567`.
pub(super) const ADDRESS: &str = "CLIMON2_WEB_PUSH_STAND_IN";
/// The variable that names the file of the stand-in's certificate, in
/// DER.
pub(super) const CERTIFICATE: &str = "CLIMON2_WEB_PUSH_STAND_IN_CERTIFICATE";

/// What the log calls the way to a stand-in that is named.
const NAMED: &str = "the push service stand-in";
/// What the log calls the way of a test build that is told of none.
const NOWHERE: &str = "nothing: no push service stand-in is named";

/// The stand-in's address that `text` holds. None when it holds no
/// address with a port, or one that is not a loopback address.
fn at(text: &str) -> Option<SocketAddr> {
    let address: SocketAddr = text.parse().ok()?;
    address.ip().is_loopback().then_some(address)
}

/// The certificate that is taken when `file` is what [`CERTIFICATE`]
/// names: the one the file holds, or none.
fn taken(file: Option<OsString>) -> Option<Certificate<'static>> {
    let der = file.and_then(|file| fs::read(file).ok());
    der.map(|der| Certificate::from_der(&der).to_owned())
}

/// What gives a carrier for each request to the stand-in at the address
/// `address` names, which takes the certificate in `certificate`, and what
/// the log calls it.
fn carriers_to(address: Option<&str>, certificate: Option<OsString>) -> (Carriers, &'static str) {
    let address = address.and_then(at);
    let through = if address.is_some() { NAMED } else { NOWHERE };
    let taken = taken(certificate);
    let https = move || {
        let roots = RootCerts::new_with_certs(taken.as_slice());
        Arc::new(Https::through(roots, Route::Fixed(address), None)) as Arc<dyn Carrier>
    };
    (Box::new(https), through)
}

/// What gives the carriers of a test build, as the variables say, and what
/// the log calls it.
pub(super) fn carriers() -> (Carriers, &'static str) {
    let address = env::var(ADDRESS).ok();
    carriers_to(address.as_deref(), env::var_os(CERTIFICATE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::push::post::tests::post;
    use climon2_test_term::push_service::{self, PushService};

    /// Only a loopback address is a stand-in's: a test build sends to no
    /// other place.
    #[test]
    fn only_a_loopback_address_is_a_stand_ins() {
        let at = |text: &str| at(text).map(|address| address.to_string());
        assert_eq!(at("127.0.0.1:4567").as_deref(), Some("127.0.0.1:4567"));
        assert_eq!(at("127.8.9.1:1").as_deref(), Some("127.8.9.1:1"));
        assert_eq!(at("[::1]:4567").as_deref(), Some("[::1]:4567"));
        for refused in [
            "192.168.1.5:4567",
            "10.0.0.1:443",
            "0.0.0.0:4567",
            "[2001:db8::1]:443",
            "localhost:4567",
            "push.example.net:443",
            "127.0.0.1",
            "",
        ] {
            assert_eq!(at(refused), None, "{refused}");
        }
    }

    /// The variables are the ones the stand-in gives.
    #[test]
    fn the_variables_are_the_stand_ins() {
        assert_eq!(ADDRESS, push_service::VARIABLE);
        assert_eq!(CERTIFICATE, push_service::CERTIFICATE);
    }

    /// Told of the stand-in's address and certificate, a test build
    /// sends there whatever host a subscription names. Told of no
    /// address, of one that is not loopback, of no certificate or of a
    /// file that holds none, it sends nothing: it has no other way to a
    /// push service.
    #[test]
    fn a_test_build_reaches_the_stand_in_it_is_told_of_and_nothing_else() {
        let service = PushService::start();
        let address = service.address().to_string();
        let file = || Some(service.certificate_file().as_os_str().to_owned());
        let (told, through) = carriers_to(Some(&address), file());
        assert_eq!(through, "the push service stand-in");
        assert_eq!(told().carry(&post()).unwrap(), 201);
        assert_eq!(service.received().len(), 1);

        let nowhere = "nothing: no push service stand-in is named";
        for address in [None, Some("192.0.2.7:443"), Some("push.example.net:443")] {
            let (untold, through) = carriers_to(address, file());
            assert_eq!(through, nowhere, "{address:?}");
            let error = untold().carry(&post()).unwrap_err();
            assert_eq!(error.to_string(), "host not found", "{address:?}");
        }
        let folder = crate::key_files::private_tempdir();
        let missing = folder.path().join("missing").into_os_string();
        let other = PushService::start();
        let others = other.certificate_file().as_os_str().to_owned();
        for certificate in [None, Some(missing), Some(others)] {
            let (distrusting, through) = carriers_to(Some(&address), certificate);
            assert_eq!(through, "the push service stand-in");
            assert!(distrusting().carry(&post()).is_err());
        }
        assert_eq!(service.received().len(), 1, "nothing more came");
    }

    /// The carriers of this build are a test build's: with no variable they
    /// go nowhere.
    #[test]
    fn the_carriers_of_a_test_build_are_as_the_variables_say() {
        let (_, through) = carriers();
        if env::var_os(ADDRESS).is_none() {
            assert_eq!(through, "nothing: no push service stand-in is named");
        }
    }
}
