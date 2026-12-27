//! WIRE-10 (Host): the address shapes the host accepts. A value outside
//! them is dropped and shown as a plugin error; it is never a protocol
//! violation, and the plugin's good addresses stay.
use crate::support::{harness::Harness, name, stand_in::StandIn};
use climon2_plugin_host::{
    Address, Facts, HostPort, LONGEST_PROVIDER, Reach, Reads, Report, Role, TransportAddress,
    UNUSABLE_ADDRESS, WebAddress,
};
use serde_json::{Value, json};

/// A name of `length` characters in labels of at most 63.
fn long_name(length: usize) -> String {
    let mut name = "a".repeat(length);
    for dot in (63..length - 1).step_by(64) {
        name.replace_range(dot..=dot, ".");
    }
    name
}

/// What the host keeps of an `up` notice with `addresses` sent for `role`,
/// and the sentence it shows beside the state.
fn kept(role: Role, addresses: &Value) -> (Vec<Address>, Option<String>) {
    let mut harness = Harness::loaded_for(StandIn::exact(), role);
    harness.states(&json!({"state": "up", "addresses": addresses}));
    assert!(!harness.killed(), "{addresses}");
    let why = harness.report().why(&name("foo"));
    match harness.report() {
        Report::Up(up) => {
            assert_eq!(up.unusable, why.is_some());
            (up.addresses.clone(), why)
        }
        other => panic!("{other:?}"),
    }
}

/// Checks that each of `bad` is dropped from a notice for `role` and shown
/// as a plugin error, while the good address beside it stays.
fn dropped(role: Role, good: &Value, bad: &[Value]) {
    let (alone, why) = kept(role, &json!([good]));
    assert_eq!(alone.len(), 1, "{good}");
    assert_eq!(why, None, "{good}");
    for bad in bad {
        for addresses in [json!([bad, good]), json!([good, bad])] {
            let (addresses, why) = kept(role, &addresses);
            assert_eq!(addresses, alone, "{bad}");
            assert_eq!(why.as_deref(), Some(UNUSABLE_ADDRESS), "{bad}");
        }
        let (addresses, why) = kept(role, &json!([bad]));
        assert!(addresses.is_empty(), "{bad}");
        assert_eq!(why.unwrap(), "it reported an address climon2 cannot use");
    }
}

/// WIRE-10: a host and port with port 0, port 65536 or a 254-character
/// host is dropped, and so is every other value outside the shape.
#[test]
fn wire_10_a_host_and_port_outside_its_shape_is_dropped() {
    let good = json!({"host": "relay.example", "port": 7420});
    let bad = [
        json!({"host": "relay.example", "port": 0}),
        json!({"host": "relay.example", "port": 65_536}),
        json!({"host": "relay.example", "port": -1}),
        json!({"host": "relay.example", "port": 7420.5}),
        json!({"host": "relay.example", "port": "7420"}),
        json!({"host": "relay.example", "port": 4_294_974_716_u64}),
        json!({"host": "relay.example"}),
        json!({"port": 7420}),
        json!({"host": 7, "port": 7420}),
        json!({"host": long_name(254), "port": 7420}),
        json!({"host": format!("{}.example", "a".repeat(64)), "port": 7420}),
        json!({"host": "", "port": 7420}),
        json!({"host": ".", "port": 7420}),
        json!({"host": "relay..example", "port": 7420}),
        json!({"host": ".relay.example", "port": 7420}),
        json!({"host": "relay.example.", "port": 7420}),
        json!({"host": "relay example", "port": 7420}),
        json!({"host": "relay_1.example", "port": 7420}),
        json!({"host": "relay.example/x", "port": 7420}),
        json!({"host": "user@relay.example", "port": 7420}),
        json!({"host": "relay.example:7420", "port": 7420}),
        json!({"host": "[::1]", "port": 7420}),
        json!({"host": "fe80::1%eth0", "port": 7420}),
        json!({"host": "rélay.example", "port": 7420}),
        json!({"host": "relay\u{1b}[2J.example", "port": 7420}),
        json!({"host": "relay.example\n", "port": 7420}),
        json!("relay.example:7420"),
        json!(["relay.example", 7420]),
        json!(7420),
        Value::Null,
    ];
    dropped(Role::Relay, &good, &bad);
    for bad in &bad {
        assert_eq!(HostPort::read(bad), None, "{bad}");
    }
}

/// A host and port within the shape is kept as the plugin gave it: a DNS
/// name of up to 253 characters, an IP literal, loopback among them, and
/// a port from 1 to 65535.
#[test]
fn a_host_and_port_within_its_shape_is_kept() {
    let label = "a".repeat(63);
    for (host, port, shown) in [
        ("relay.example", 7420, "relay.example:7420".to_owned()),
        ("Relay-2.Example", 1, "Relay-2.Example:1".to_owned()),
        ("localhost", 65_535, "localhost:65535".to_owned()),
        ("127.0.0.1", 7420, "127.0.0.1:7420".to_owned()),
        ("100.64.0.7", 7420, "100.64.0.7:7420".to_owned()),
        ("::1", 7420, "[::1]:7420".to_owned()),
        (
            "fd7a:115c:a1e0::7",
            7420,
            "[fd7a:115c:a1e0::7]:7420".to_owned(),
        ),
        ("-", 7420, "-:7420".to_owned()),
        (&label, 7420, format!("{label}:7420")),
        (&long_name(253), 7420, format!("{}:7420", long_name(253))),
    ] {
        let given = json!({"host": host, "port": port, "later": true});
        let read = HostPort::read(&given).unwrap();
        assert_eq!((read.host(), read.port()), (host, port));
        assert_eq!(read.to_string(), shown);
        let (addresses, why) = kept(Role::Relay, &json!([given]));
        assert_eq!(addresses, [Address::Dial(read)]);
        assert_eq!(why, None);
    }
    assert_eq!(long_name(253).len(), 253);
    assert!(long_name(253).split('.').all(|label| label.len() <= 63));
}

/// WIRE-10: a transport address with a space, with 256 characters or with
/// a non-ASCII character is dropped, and so is every other value outside
/// the shape.
#[test]
fn wire_10_a_transport_address_outside_its_shape_is_dropped() {
    let good = json!({"transport": "tunnel-7f3a.euw"});
    let bad = [
        json!({"transport": "tunnel 7f3a"}),
        json!({"transport": "x".repeat(256)}),
        json!({"transport": "tünnel"}),
        json!({"transport": ""}),
        json!({"transport": " "}),
        json!({"transport": "tunnel\t7f3a"}),
        json!({"transport": "tunnel\u{7f}"}),
        json!({"transport": "tunnel\u{1b}[2J"}),
        json!({"transport": "tunnel\n"}),
        json!({"transport": 7}),
        json!({"transport": null}),
        json!({"transport": ["tunnel"]}),
        json!({"transport": null, "host": "relay.example", "port": 7420}),
        json!({"transport": "a b", "host": "relay.example", "port": 7420}),
        json!({"origin": "https://foo.example"}),
        json!("tunnel-7f3a.euw"),
    ];
    dropped(Role::Relay, &good, &bad);
    for bad in ["a b", "", "é", "\u{7f}", " ", "a\n"] {
        assert_eq!(TransportAddress::read(bad), None, "{bad}");
    }
    assert_eq!(TransportAddress::read(&"x".repeat(256)), None);
}

/// A transport address within the shape is kept: 1 to 255 printable ASCII
/// characters. Where a relay's address has one, its host and port are not
/// looked at.
#[test]
fn a_transport_address_within_its_shape_is_kept() {
    for good in ["x", "!~", "ssh://user@host:22/path?x#y", &"x".repeat(255)] {
        let read = TransportAddress::read(good).unwrap();
        assert_eq!(read.as_str(), good);
        let given = json!({"transport": good, "host": "relay example", "port": 0});
        let (addresses, why) = kept(Role::Relay, &json!([given]));
        assert_eq!(addresses, [Address::Transport(read)]);
        assert_eq!(why, None);
    }
}

/// WIRE-10: a web address that is `http`, has a path, has user information
/// or holds a control character is dropped, and so is every other value
/// that is more or less than an `https` origin with a host name.
#[test]
fn wire_10_a_web_address_outside_its_shape_is_dropped() {
    let good = json!({"origin": "https://foo.example"});
    let bad: Vec<Value> = [
        "http://foo.example",
        "https://foo.example/",
        "https://foo.example/pair",
        "https://user@foo.example",
        "https://user:word@foo.example",
        "https://foo.example\u{1b}[2J",
        "https://foo\n.example",
        "https://foo.example\r\n",
        "https://foo.example?x=1",
        "https://foo.example#x",
        "https://foo example",
        " https://foo.example",
        "https://foo.example ",
        "HTTPS://foo.example",
        "https:/foo.example",
        "https:foo.example",
        "//foo.example",
        "foo.example",
        "wss://foo.example",
        "https://",
        "https://:8443",
        "https://.",
        "https://foo..example",
        "https://foo.example.",
        "https://foo_1.example",
        "https://föö.example",
        "https://[::1]",
        "https://[::1]:8443",
        "https://foo.example:",
        "https://foo.example:0",
        "https://foo.example:65536",
        "https://foo.example:+443",
        "https://foo.example:-1",
        "https://foo.example:44 3",
        "https://foo.example:443:443",
        "https://foo.example:https",
        "https://foo.example:443/",
        "",
    ]
    .into_iter()
    .map(|origin| json!({"origin": origin}))
    .chain([
        json!({"origin": format!("https://{}", long_name(254))}),
        json!({"origin": format!("https://{}.example", "a".repeat(64))}),
        json!({"origin": 7}),
        json!({"origin": null}),
        json!({"url": "https://foo.example"}),
        json!({"host": "foo.example", "port": 443}),
        json!({"transport": "abc"}),
        json!("https://foo.example"),
        Value::Null,
    ])
    .collect();
    dropped(Role::Web, &good, &bad);
    for bad in &bad {
        let origin = bad.get("origin").and_then(Value::as_str);
        assert_eq!(origin.and_then(WebAddress::read), None, "{bad}");
    }
}

/// A web address within the shape is kept as an origin: its host name in
/// lower case, and its port where that is not 443.
#[test]
fn a_web_address_within_its_shape_is_kept() {
    let longest = long_name(253);
    for (given, host, port, shown) in [
        (
            "https://foo.example",
            "foo.example",
            443,
            "https://foo.example",
        ),
        (
            "https://Foo.Example",
            "foo.example",
            443,
            "https://foo.example",
        ),
        (
            "https://foo.example:443",
            "foo.example",
            443,
            "https://foo.example",
        ),
        (
            "https://foo.example:8443",
            "foo.example",
            8443,
            "https://foo.example:8443",
        ),
        (
            "https://foo.example:1",
            "foo.example",
            1,
            "https://foo.example:1",
        ),
        (
            "https://foo.example:65535",
            "foo.example",
            65_535,
            "https://foo.example:65535",
        ),
        (
            "https://my-pc.tail1234.ts.net",
            "my-pc.tail1234.ts.net",
            443,
            "https://my-pc.tail1234.ts.net",
        ),
        (
            "https://localhost:8080",
            "localhost",
            8080,
            "https://localhost:8080",
        ),
        (
            &format!("https://{longest}"),
            &longest,
            443,
            &format!("https://{longest}"),
        ),
    ] {
        let read = WebAddress::read(given).unwrap();
        assert_eq!((read.host(), read.port()), (host, port), "{given}");
        assert_eq!(read.to_string(), shown);
        let (addresses, why) = kept(Role::Web, &json!([{"origin": given, "later": 1}]));
        assert_eq!(addresses, [Address::Web(read, Facts::default())]);
        assert_eq!(why, None);
    }
}

/// The facts the host keeps of a web address with `beside` it.
fn facts(beside: &Value) -> Facts {
    let mut address = beside.clone();
    address["origin"] = json!("https://foo.example");
    let (addresses, why) = kept(Role::Web, &json!([address]));
    assert_eq!(why, None, "{beside}");
    match &addresses[..] {
        [Address::Web(web, facts)] => {
            assert_eq!(web.to_string(), "https://foo.example");
            facts.clone()
        }
        other => panic!("{beside}: {other:?}"),
    }
}

/// Each value of the two reading facts is read by itself.
#[test]
fn the_two_facts_of_a_web_address_are_read() {
    let microsoft = Reads::Provider(Some("Microsoft".to_owned()));
    let named = json!({"reads": "provider", "provider": "Microsoft"});
    for (beside, reads) in [
        (json!({"reads": "devices"}), Reads::Devices),
        (named, microsoft),
    ] {
        let mut expected = Facts {
            reads: Some(reads),
            reach: None,
        };
        assert_eq!(facts(&beside), expected);
        for (word, reach) in [("gated", Reach::Gated), ("open", Reach::Open)] {
            let mut beside = beside.clone();
            beside["reach"] = json!(word);
            expected.reach = Some(reach);
            assert_eq!(facts(&beside), expected);
        }
    }
}

/// A fact that is missing, unknown or of the wrong type is not known. It
/// costs neither the address nor the other fact, and is never guessed.
#[test]
fn a_fact_the_host_does_not_know_is_none_and_the_other_stays() {
    for unknown in [
        Value::Null,
        json!("Devices"),
        json!("nobody"),
        json!(""),
        json!(true),
        json!(["gated"]),
    ] {
        let given = facts(&json!({"reads": unknown, "reach": "gated"}));
        assert_eq!(
            (given.reads, given.reach),
            (None, Some(Reach::Gated)),
            "{unknown}"
        );
        let given = facts(&json!({"reads": "devices", "reach": unknown}));
        assert_eq!(
            (given.reads, given.reach),
            (Some(Reads::Devices), None),
            "{unknown}"
        );
    }
    // A name alone says nothing of who reads.
    assert_eq!(facts(&json!({"provider": "Microsoft"})), Facts::default());
}

/// A provider's name is a plugin's word: it is kept as plain text of at most
/// 40 characters. One that leaves nothing to show leaves the provider
/// unnamed, and still the one that reads.
#[test]
fn a_providers_name_is_plain_and_cut_and_may_be_none() {
    let long = "é".repeat(LONGEST_PROVIDER + 20);
    let cut = "é".repeat(40);
    for (name, kept) in [
        (
            json!("Dev\u{1b}[2J \u{202e}Tunnels\n"),
            Some("Dev[2J Tunnels"),
        ),
        (json!(long), Some(cut.as_str())),
        (json!(" \u{200b}\n"), None),
        (json!(""), None),
        (json!(7), None),
        (Value::Null, None),
    ] {
        let reads = facts(&json!({"reads": "provider", "provider": name})).reads;
        let kept = kept.map(str::to_owned);
        assert_eq!(reads, Some(Reads::Provider(kept)), "{name}");
    }
}

/// Addresses that are no list are read as none: nothing is kept and
/// nothing is shown as unusable.
#[test]
fn addresses_that_are_no_list_are_none() {
    for none in [
        json!("https://foo.example"),
        json!({"origin": "https://foo.example"}),
        json!(4),
        Value::Null,
    ] {
        for role in [Role::Web, Role::Relay] {
            assert_eq!(kept(role, &none), (Vec::new(), None), "{none}");
        }
    }
}

/// WIRE-10: a later notice without the bad value shows no error: the
/// sentence belongs to the notice that held it.
#[test]
fn wire_10_a_dropped_value_is_shown_until_the_next_notice() {
    let mut harness = Harness::loaded(StandIn::exact());
    let good = json!({"origin": "https://foo.example"});
    harness.states(&json!({"state": "up", "addresses": [good, {"origin": "http://foo.example"}]}));
    assert_eq!(
        harness.report().why(&name("foo")).unwrap(),
        UNUSABLE_ADDRESS
    );
    harness.states(&json!({"state": "up", "addresses": [good]}));
    assert_eq!(harness.report().why(&name("foo")), None);
    assert!(!harness.killed());
}

/// #2399 (#901, items 2 and 3): a stored address is one a hub may dial as
/// it is only when it writes a host and a port in the shape a candidate
/// has. Anything else, a transport address among them, is not.
#[test]
fn a_typed_address_is_dialable_only_as_a_host_and_a_port() {
    for (typed, host, port) in [
        ("relay.example:7420", "relay.example", 7420),
        ("buildbox:1", "buildbox", 1),
        ("10.0.0.7:65535", "10.0.0.7", 65_535),
        ("[::1]:7222", "::1", 7222),
        ("[fe80::1]:7", "fe80::1", 7),
    ] {
        let dialable = HostPort::typed(typed).unwrap_or_else(|| panic!("{typed}"));
        assert_eq!((dialable.host(), dialable.port()), (host, port));
        assert_eq!(dialable.to_string(), typed);
    }
    let long = format!("{}:7420", long_name(254));
    for typed in [
        "",
        "relay.example",
        "tunnel-7f3a.euw",
        "me@buildbox:7222",
        "relay.example:0",
        "relay.example:65536",
        "relay.example:+7",
        "relay.example:",
        ":7420",
        "::1:7222",
        "[::1]",
        "[relay.example]:7420",
        "[10.0.0.7]:7420",
        "relay example:7420",
        "relay.example:7420 ",
        "https://relay.example:7420",
        long.as_str(),
    ] {
        assert_eq!(HostPort::typed(typed), None, "{typed}");
    }
    assert!(HostPort::typed(&format!("{}:7420", long_name(253))).is_some());
}
