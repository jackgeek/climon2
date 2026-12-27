//! TLK-08 and TLK-13 (#2403, Host): a relay only its transport plugin can
//! reach, while that plugin is not loaded. Nothing is dialled, the relay's
//! state says what it needs, and the plugin's files are looked at again
//! each minute on the test's clock and at a Reconnect.
use super::*;
use climon2_monitor::{SessionAt, SessionState};

/// The reason such a relay gives, for `why` its plugin is not loaded.
fn needs(why: &str) -> String {
    format!("needs transport foo: {why}; checking again every minute")
}

impl Hub {
    /// Asserts that every surface of the library says the one relay needs
    /// its transport, for `why`.
    fn shows_need(&self, why: &str) {
        let relays = self.monitor.relays();
        assert_eq!(relays[0].state, "No transport");
        assert_eq!(relays[0].value, Some(SessionState::NoTransport));
        assert_eq!(relays[0].down, Some(needs(why)));
        let row = SessionAt::remote(relays[0].relay, id(1));
        let strip = self.monitor.strip(Some(&row));
        assert_eq!(strip, Some(format!("○ buildbox: {}", needs(why))));
        let line = relays[0].transport.as_ref().unwrap().to_string();
        assert_eq!(line, format!("Transport foo · Not loaded: {why}"));
    }
}

/// A hub whose one relay, `relay`, only the plugin `foo` can reach. The
/// plugin leads to that relay, once it is loaded.
fn needing(relay: &TestRelay, installed: &[&str], plugins: Plugins) -> (Hub, PublicKey) {
    let (stored, own) = through(relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    plugins.script("foo", &[Says::dial(&[relay.address])]);
    (Hub::prepared(&[stored], installed, plugins, |_| {}), own)
}

/// TLK-08 (R18): a plugin installed while the monitor runs is found at the
/// next look, a minute after the last and no sooner, and the link comes up
/// in the same monitor.
#[test]
fn tlk_08_a_plugin_installed_since_is_found_within_a_minute() {
    let relay = TestRelay::new();
    let (mut hub, own) = needing(&relay, &[], Plugins::default());
    hub.needs_transport(&relay, MINUTE);
    hub.shows_need("not installed");
    hub.clock.advance(MINUTE);
    hub.needs_transport(&relay, MINUTE);
    Plugins::install(&hub.root, "foo");
    hub.clock.advance(MINUTE - MILLISECOND);
    hub.clock.waits("redial wait");
    assert_eq!(hub.plugins.starts("foo"), 0, "looked at before its time");
    let served = relay.serve(own);
    hub.clock.advance(MILLISECOND);
    hub.until(&relay, LinkState::Linked);
    assert_eq!(hub.plugins.starts("foo"), 1);
    assert_eq!(hub.logged("relay dial failed"), [""; 0]);
    served.drop_link_if_up();
    hub.leave();
}

/// TLK-08 (R19): a plugin whose file check failed is looked at again when
/// its user presses Reconnect, with no wait: refused still while nothing
/// was mended, and started once the permission was.
#[test]
fn tlk_08_a_mended_permission_is_seen_at_a_reconnect() {
    let relay = TestRelay::new();
    let plugins = Plugins::default();
    plugins.exposed("foo", true);
    let (mut hub, own) = needing(&relay, &["foo"], plugins);
    hub.needs_transport(&relay, MINUTE);
    hub.shows_need("writable by group or others");
    hub.clock.advance(SECOND);
    hub.act(&relay, Change::Reconnect);
    hub.needs_transport(&relay, MINUTE);
    assert_eq!(hub.plugins.starts("foo"), 0, "started though refused");

    hub.plugins.exposed("foo", false);
    let served = relay.serve(own);
    hub.act(&relay, Change::Reconnect);
    hub.until(&relay, LinkState::Linked);
    assert_eq!(hub.plugins.starts("foo"), 1);
    served.drop_link_if_up();
    hub.leave();
}

/// #2403 (#901, item 22): a Reconnect looks at the plugin again for a
/// relay that can be dialled without it too, which otherwise goes on at
/// its stored address on the ordinary backoff.
#[test]
fn a_reconnect_looks_again_at_the_plugin_of_a_relay_that_can_be_dialled() {
    let relay = TestRelay::new();
    let refusing = climon2_test_net::Refusing::bind();
    let (stored, own) = through(&relay, "buildbox", &refusing.address().to_string(), "foo");
    let plugins = Plugins::default();
    plugins.script("foo", &[Says::dial(&[relay.address])]);
    let mut hub = Hub::prepared(&[stored], &[], plugins, |_| {});
    hub.lost(&relay, SECOND);
    Plugins::install(&hub.root, "foo");
    hub.clock.advance(SECOND);
    hub.lost(&relay, 2 * SECOND);
    assert_eq!(hub.plugins.starts("foo"), 0, "looked at by itself");
    let served = relay.serve(own);
    hub.act(&relay, Change::Reconnect);
    hub.until(&relay, LinkState::Linked);
    assert_eq!(hub.plugins.starts("foo"), 1);
    served.drop_link_if_up();
    hub.leave();
}
