//! #2404: what a monitor says of the transport plugin a relay's record
//! names, through the library's own interface: the transport line every
//! surface shows, and the status file `c2 monitor list` reads.
use super::*;
use climon2_core::layout::HomeLayout;
use climon2_monitor::listing::{self, Monitored};

impl Hub {
    /// The transport line of the monitor's one relay.
    fn line(&self) -> String {
        let relays = self.monitor.relays();
        let transport = relays[0].transport.as_ref();
        transport.map(ToString::to_string).unwrap_or_default()
    }

    /// Steps the monitor until its one relay's transport line is `line`.
    fn says(&mut self, line: &str) {
        give_up::wait_for(line, || {
            self.monitor.step(&Clock, &Fake);
            (self.line() == line).then_some(())
        });
    }

    /// The plugin `foo` sends a `state` notice of `params`.
    pub(super) fn states(&self, params: &Value) {
        let notice = json!({"jsonrpc": "2.0", "method": "state", "params": params});
        self.plugins.say("foo", &format!("{notice}\n"));
    }

    /// Steps the monitor until `c2 monitor list` gives its view of its one
    /// relay as `wanted` picks it out.
    fn lists(&mut self, what: &str, wanted: impl Fn(&Monitored) -> bool) {
        let home = HomeLayout::at(&self.root).unwrap();
        self.stepped(what, |_| {
            let listed = listing::list(&home).unwrap();
            assert_eq!(listed[0].transport.as_deref(), Some("foo"));
            listed[0].monitors.iter().any(&wanted).then_some(())
        });
    }
}

/// TLK-07 (D24, Host): linked through the second of three candidates the
/// line ends with that candidate's address, and loses it when the link
/// ends. With nothing contributed at the next pass, it ends with the
/// stored address. `c2 monitor list` reads the same of that monitor.
#[test]
fn tlk_07_the_line_gains_and_loses_what_the_link_goes_through() {
    let relay = TestRelay::new();
    let (refusing, third) = (climon2_test_net::Refusing::bind(), relay.moved());
    let at_stored = relay.moved();
    let stored_at = at_stored.address.to_string();
    let (stored, own) = through(&relay, "buildbox", &stored_at, "foo");
    let plugins = Plugins::default();
    let order = [refusing.address(), relay.address, third.address];
    plugins.script("foo", &[Says::dial(&order), Says::Candidates(Vec::new())]);
    let mut hub = Hub::prepared(&[stored], &["foo"], plugins, |_| {});
    let served = relay.serve(own);
    hub.until(&relay, LinkState::Linked);
    let through = relay.address.to_string();
    hub.says(&format!(
        "Transport foo · Starting · linked through {through}"
    ));
    hub.states(&json!({"state": "up"}));
    hub.says(&format!("Transport foo · Up · linked through {through}"));
    hub.clock.advance(SECOND);
    hub.lists("the candidate", |view| {
        view.linked_through.as_deref() == Some(&*through)
            && view.transport_state.as_deref() == Some("Up")
    });

    served.drop_link();
    hub.lost(&relay, SECOND);
    assert_eq!(hub.line(), "Transport foo · Up");
    hub.lists("no candidate", |view| view.linked_through.is_none());

    hub.clock.advance(SECOND);
    let served = at_stored.serve(own);
    hub.says("Transport foo · Up · linked through the stored address");
    hub.lists("the stored address", |view| {
        view.linked_through.as_deref() == Some("the stored address")
    });
    served.drop_link_if_up();
    hub.leave();
}

/// #2404: a link outlives an edit of its relay's transport, and what it was
/// made through is not said of the plugin the record names now, which
/// nothing has needed yet and which so has no state.
#[test]
fn a_link_made_through_one_plugin_is_not_said_to_go_through_another() {
    let relay = TestRelay::new();
    let (stored, own) = through(&relay, "buildbox", &relay.address.to_string(), "foo");
    let mut hub = Hub::prepared(
        std::slice::from_ref(&stored),
        &["foo"],
        Plugins::default(),
        |_| {},
    );
    let served = relay.serve(own);
    hub.says("Transport foo · Starting · linked through the stored address");
    let moved = Relay {
        transport: PluginName::parse("bar"),
        ..stored
    };
    remember(&hub.root, &[moved]);
    hub.says("Transport bar");
    let state = hub.monitor.link_state(&relay.identity.public());
    assert_eq!(state, Some(LinkState::Linked));
    served.drop_link_if_up();
    hub.leave();
}

/// WIRE-09 (Host, as a monitor shows it): the line gives the host's own
/// sentence for the code, then the plugin's message without its control
/// characters, cut to 500 characters and in quotes; an unknown code reads
/// as `internal`. `c2 monitor list` gives the same reason.
#[test]
fn wire_09_the_reason_is_the_hosts_sentence_then_the_plugins_words_in_quotes() {
    let relay = TestRelay::new();
    let (stored, _own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let mut hub = Hub::prepared(&[stored], &["foo"], Plugins::default(), |_| {});
    hub.says("Transport foo · Starting");
    let message = format!("\u{1b}[31m{}\u{7}", "x".repeat(501));
    let words = format!("[31m{}", "x".repeat(496));
    for (code, sentence) in [
        ("provider-error", "its provider reported a fault"),
        ("solar-flare", "the plugin failed"),
    ] {
        hub.states(&json!({"state": "failed", "code": code, "message": message}));
        let why = format!("{sentence}; the plugin says \"{words}\"");
        hub.says(&format!("Transport foo · Failed: {why}"));
        hub.clock.advance(SECOND);
        hub.lists("the reason", |view| {
            view.transport_why.as_deref() == Some(&*why)
                && view.transport_state.as_deref() == Some("Failed")
        });
    }
    hub.leave();
}

/// #2404 (D3): once its relay is disconnected nothing needs the plugin,
/// which is stopped and shows no state.
#[test]
fn a_plugin_nothing_needs_any_more_shows_no_state() {
    let relay = TestRelay::new();
    let (stored, _own) = through(&relay, "buildbox", TRANSPORT_ADDRESS, "foo");
    let mut hub = Hub::prepared(&[stored], &["foo"], Plugins::default(), |_| {});
    hub.says("Transport foo · Starting");
    hub.act(&relay, Change::Disconnect);
    hub.says("Transport foo");
    hub.leave();
}
