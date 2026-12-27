//! #499 (spec #488, RLY-03, Contract layer): `c2 relay`'s arguments, the
//! address it last listened on and which of them names the address it binds.
//! Every expectation is written here from the command-surface resolution
//! (#478, items 1 to 5), never taken from the code under test.
use climon2_core::{
    cli::{self, CliArgs},
    config::{ConfigError, ConfigSource, RelayConfig},
    layout::{ExecutableLayout, HomeLayout, VersionBinary},
    plugin::{PluginName, TransportChoice},
    relay::{self, RelayArgs},
};
use std::{
    ffi::OsString,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
};

fn parse(args: &[&str]) -> Result<CliArgs, cli::Usage> {
    CliArgs::parse(args.iter().map(OsString::from))
}

fn v4(octets: [u8; 4], port: u16) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::from(octets), port))
}

/// CM3: with nothing said, a relay listens on loopback, port 7222.
#[test]
fn the_default_listen_address_is_loopback_port_7222() {
    assert_eq!(relay::DEFAULT_LISTEN, v4([127, 0, 0, 1], 7222));
    assert_eq!(relay::DEFAULT_LISTEN.to_string(), "127.0.0.1:7222");
}

/// CM4: a listen value is an IP literal and a port. Port 0 is allowed.
#[test]
fn a_listen_value_is_an_ip_literal_and_a_port() {
    for (text, address) in [
        ("127.0.0.1:7222", v4([127, 0, 0, 1], 7222)),
        ("0.0.0.0:0", v4([0, 0, 0, 0], 0)),
        ("192.168.1.20:65535", v4([192, 168, 1, 20], 65535)),
        ("[::1]:7222", SocketAddr::from((Ipv6Addr::LOCALHOST, 7222))),
        ("[::]:0", SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0))),
    ] {
        assert_eq!(relay::listen_address(text), Some(address), "{text}");
    }
}

/// CM4: host names and a missing port are refused, and so is anything else
/// that is not exactly an IP literal and a port.
#[test]
fn a_host_name_or_a_missing_port_is_no_listen_value() {
    for text in [
        "localhost:7222",
        "buildbox:7222",
        "example.com:7222",
        "127.0.0.1",
        "127.0.0.1:",
        "::1",
        "[::1]",
        "[::1]:",
        "::1:7222x",
        ":7222",
        "7222",
        "",
        " 127.0.0.1:7222",
        "127.0.0.1:7222 ",
        "127.0.0.1:65536",
        "127.0.0.1:-1",
        "256.0.0.1:7222",
        "tcp://127.0.0.1:7222",
    ] {
        assert_eq!(relay::listen_address(text), None, "{text:?}");
    }
}

/// The arguments of a relay told only to listen on `listen`.
fn listening(listen: Vec<SocketAddr>) -> RelayArgs {
    RelayArgs {
        listen,
        ..RelayArgs::default()
    }
}

/// PLG-02 (Contract): `--transport` chooses this run's transport in place
/// of the setting, `none` among them, in either form and any order. It is
/// handed on to the relay executable, and so to an upgrade restart.
#[test]
fn plg_02_the_transport_flag_wins_over_the_setting_for_one_run() {
    let setting = |text: &str| RelayConfig::parse(text.as_bytes()).unwrap().transport;
    let configured = setting("relay.transport = \"foo\"");
    let name = |text| TransportChoice::Plugin(PluginName::parse(text).unwrap());
    assert_eq!(configured, name("foo"));
    assert_eq!(setting(""), TransportChoice::None, "off until named");
    assert_eq!(setting("relay.transport = \"none\""), TransportChoice::None);
    let args = |tail: &[&str]| match parse(&[&["relay"], tail].concat()).unwrap() {
        CliArgs::Relay(args) => args,
        other => panic!("{other:?}"),
    };
    assert_eq!(args(&[]).transport(&configured), name("foo"));
    assert_eq!(args(&["-t", "bar"]).transport(&configured), name("bar"));
    let none = args(&["--transport", "none"]);
    assert_eq!(none.transport(&configured), TransportChoice::None);
    let both = args(&["-t", "bar", "-l", "127.0.0.1:7222"]);
    assert_eq!(both.listen, [v4([127, 0, 0, 1], 7222)]);
    let handed = ["--listen", "127.0.0.1:7222", "--transport", "bar"].map(OsString::from);
    assert_eq!(both.arguments(), handed);
    for args in [none, both] {
        assert_eq!(RelayArgs::parse(args.arguments()).unwrap(), args);
    }
}

/// A word that names no plugin is taken, by the setting and the flag alike:
/// the relay warns of it and starts. A value that is no word is refused.
#[test]
fn a_transport_that_names_no_plugin_is_kept_for_the_relay_to_warn_of() {
    let misnamed = TransportChoice::Misnamed("My Tunnel".to_owned());
    let config = RelayConfig::parse(b"relay.transport = \"My Tunnel\"").unwrap();
    assert_eq!(config.transport, misnamed);
    let flag = RelayArgs::parse(["--transport", "My Tunnel"].map(OsString::from)).unwrap();
    assert_eq!(flag.transport, Some(misnamed));
    assert_eq!(RelayArgs::parse(flag.arguments()).unwrap(), flag);
    let refused = RelayConfig::parse(b"relay.transport = 7").unwrap_err();
    assert!(refused.to_string().contains("relay.transport"), "{refused}");
}

/// CM1: `relay` and its shortcut `r` take nothing, or `--listen` and its
/// value.
#[test]
fn relay_and_r_take_no_arguments_or_listen_flags() {
    let v6 = SocketAddr::from((Ipv6Addr::LOCALHOST, 9000));
    for name in ["relay", "r"] {
        assert_eq!(
            parse(&[name]).unwrap(),
            CliArgs::Relay(RelayArgs::default())
        );
        assert_eq!(
            parse(&[name, "--listen", "0.0.0.0:0"]).unwrap(),
            CliArgs::Relay(listening(vec![v4([0, 0, 0, 0], 0)]))
        );
        assert_eq!(
            parse(&[name, "--listen", "[::1]:9000"]).unwrap(),
            CliArgs::Relay(listening(vec![v6]))
        );
        // Repeated, in either form, each address in the order given.
        assert_eq!(
            parse(&[name, "-l", "127.0.0.1:7222", "--listen", "[::1]:9000"]).unwrap(),
            CliArgs::Relay(listening(vec![v4([127, 0, 0, 1], 7222), v6]))
        );
    }
}

/// CM5: an unknown flag or a malformed `--listen` is a usage error (2).
#[test]
fn an_unknown_flag_or_a_malformed_listen_is_a_usage_error() {
    for tail in [
        &["--port", "7222"][..],
        &["extra"],
        &[""],
        &["--help", "extra"],
        &["--listen"],
        &["--listen", "localhost:7222"],
        &["--listen", "127.0.0.1"],
        &["--listen", ""],
        &["--listen=127.0.0.1:7222"],
        &["--listen", "127.0.0.1:7222", "extra"],
        &["127.0.0.1:7222"],
        // One address given twice.
        &["--listen", "127.0.0.1:7222", "--listen", "127.0.0.1:7222"],
        &["-l", "[::1]:1", "-l", "127.0.0.1:7223", "-l", "[::1]:1"],
        &["-l", "127.0.0.1:7222", "-l"],
        &["--transport"],
        &["--transport=foo"],
        // One transport given twice.
        &["--transport", "foo", "--transport", "foo"],
    ] {
        for name in ["relay", "r"] {
            let args = [&[name][..], tail].concat();
            assert_eq!(parse(&args).unwrap_err().exit_code(), 2, "{args:?}");
        }
        let direct = RelayArgs::parse(tail.iter().map(OsString::from));
        assert_eq!(direct.unwrap_err().exit_code(), 2, "{tail:?}");
    }
}

/// A `--listen` value that is not Unicode is no address: a usage error.
#[cfg(unix)]
#[test]
fn a_listen_value_that_is_not_unicode_is_a_usage_error() {
    use std::os::unix::ffi::OsStringExt;
    let value = OsString::from_vec(b"127.0.0.1:72\xff".to_vec());
    let parsed = RelayArgs::parse([OsString::from("--listen"), value]);
    assert_eq!(parsed.unwrap_err().exit_code(), 2);
}

/// The CLI hands the relay executable the arguments it was given: what
/// `arguments` writes, `parse` reads back unchanged.
#[test]
fn relay_arguments_round_trip_through_the_relay_executable() {
    assert_eq!(RelayArgs::default().arguments(), [] as [OsString; 0]);
    let listening = listening(vec![
        SocketAddr::from((Ipv6Addr::LOCALHOST, 0)),
        v4([127, 0, 0, 1], 7222),
    ]);
    assert_eq!(
        listening.arguments(),
        ["--listen", "[::1]:0", "--listen", "127.0.0.1:7222"].map(OsString::from)
    );
    for args in [RelayArgs::default(), listening] {
        assert_eq!(RelayArgs::parse(args.arguments()).unwrap(), args);
    }
}

/// CM2, CM3: the flags override the addresses the relay last listened on,
/// and the default applies alone only when neither is there.
#[test]
fn the_flags_override_the_remembered_addresses_which_override_the_default() {
    let flags = vec![v4([10, 0, 0, 1], 1), v4([10, 0, 0, 3], 3)];
    let remembered = vec![
        v4([10, 0, 0, 2], 2),
        SocketAddr::from((Ipv6Addr::LOCALHOST, 2)),
    ];
    let given = |listen: &Vec<SocketAddr>| listening(listen.clone());
    let none = Vec::new();
    assert_eq!(given(&none).listen(None), [v4([127, 0, 0, 1], 7222)]);
    assert_eq!(given(&none).listen(Some(remembered.clone())), remembered);
    assert_eq!(given(&flags).listen(None), flags);
    assert_eq!(given(&flags).listen(Some(remembered)), flags);
}

/// CM3: the remembered addresses are listen values, one to a line, none
/// twice. A file that holds anything else remembers nothing, so the
/// default applies.
#[test]
fn remembered_addresses_are_read_back_and_anything_else_is_none() {
    let v6 = SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0));
    assert_eq!(
        relay::remembered_listen(b"192.168.1.20:7300\n"),
        Some(vec![v4([192, 168, 1, 20], 7300)])
    );
    assert_eq!(
        relay::remembered_listen(b"127.0.0.1:7222\n[::]:0\n"),
        Some(vec![v4([127, 0, 0, 1], 7222), v6])
    );
    for bad in [
        &b""[..],
        b"\n",
        b"localhost:7222",
        b"127.0.0.1",
        b"\xff\xfe",
        b"127.0.0.1:7222 127.0.0.1:7223",
        b"127.0.0.1:7222\nlocalhost:1\n",
        b"127.0.0.1:7222\n127.0.0.1:7222\n",
        b"127.0.0.1:7222\n\n[::]:0\n",
    ] {
        assert_eq!(relay::remembered_listen(bad), None, "{bad:?}");
    }
    let addresses = [v4([0, 0, 0, 0], 7222), v6];
    assert_eq!(
        relay::remembered_listen(relay::remembered_text(&addresses).as_bytes()),
        Some(addresses.to_vec())
    );
}

/// CM2 is gone: `relay.listen` is no setting, so a file that still has one
/// changes nothing, as any key the relay does not know.
#[test]
fn relay_listen_is_no_longer_a_setting() {
    for text in [
        "",
        "[relay]",
        "relay.listen = \"192.168.1.20:7300\"",
        "relay.listen = \"localhost\"",
    ] {
        assert_eq!(
            RelayConfig::parse(text.as_bytes()).unwrap(),
            RelayConfig::default(),
            "{text}"
        );
    }
    for text in ["relay = []", r#"relay = "127.0.0.1:7222""#] {
        assert!(
            matches!(
                RelayConfig::parse(text.as_bytes()),
                Err(ConfigError::Invalid(_))
            ),
            "{text}"
        );
    }
    assert!(matches!(
        RelayConfig::parse(br#"relay.listen = "127.0.0.1:1"#),
        Err(ConfigError::Malformed(_))
    ));
}

/// The relay reads only its own section: a `monitor` or `client` section it
/// would refuse elsewhere does not stop it.
#[test]
fn the_relay_validates_only_its_own_section() {
    let text = br#"monitor = []
client.escape_prefix = 7
[relay]
"#;
    assert_eq!(RelayConfig::parse(text).unwrap(), RelayConfig::default());
}

/// The relay's section comes from the home's `config.toml`, and a missing
/// file sets nothing.
#[test]
fn the_relay_section_is_read_from_the_home_configuration_file() {
    let home = std::env::temp_dir().join(format!("climon2-relay-config-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let layout = HomeLayout::at(&home).unwrap();
    let missing = ConfigSource::read(&layout).unwrap().relay().unwrap();
    assert_eq!(missing, RelayConfig::default());
    std::fs::write(layout.config(), b"relay = []").unwrap();
    let read = ConfigSource::read(&layout).unwrap().relay();
    std::fs::remove_dir_all(&home).unwrap();
    assert!(matches!(read, Err(ConfigError::Invalid(_))), "{read:?}");
}

/// The address a relay last listened on is kept beside its lock, in the
/// home's owner-only links folder.
#[test]
fn the_remembered_address_lives_in_the_links_folder() {
    let home = std::env::current_dir().unwrap().join("home");
    assert_eq!(
        HomeLayout::at(&home).unwrap().relay_listen(),
        home.join("links").join("relay.listen")
    );
}

/// X1-2: the relay is `climon2-relay` in each version folder, found with the
/// layout code every sibling uses.
#[test]
fn the_relay_executable_lives_in_the_version_folder() {
    let root = std::env::current_dir().unwrap().join("install");
    let relay = root.join("2.0.0/climon2-relay");
    let layout = ExecutableLayout::from_binary_path(&relay, VersionBinary::Relay).unwrap();
    assert_eq!(layout.root(), root);
    assert_eq!(layout.version().as_str(), "2.0.0");
    let cli = ExecutableLayout::from_cli_path(&root.join("2.0.0/climon2-cli")).unwrap();
    assert_eq!(cli.binary(cli.version(), VersionBinary::Relay), relay);
    for bad in [
        "2.0.0/climon2-monitor",
        "2.0.0/climon2-relay-x",
        "climon2-relay",
    ] {
        assert!(
            ExecutableLayout::from_binary_path(&root.join(bad), VersionBinary::Relay).is_err(),
            "{bad}"
        );
    }
}

/// A home's monitor link files live in its `links` folder.
#[test]
fn the_links_folder_is_in_the_climon2_home() {
    let home = std::env::current_dir().unwrap().join("home");
    assert_eq!(HomeLayout::at(&home).unwrap().links(), home.join("links"));
}

/// CM1, CM6: help shows the monitor's verbs and the relay command with its
/// flags, each after the `--force` every command the home owner check can
/// refuse takes (ADR 0014).
#[test]
fn help_shows_relay_and_its_flags() {
    let relay = cli::help(Some("relay"));
    assert!(
        relay.starts_with("usage: c2 relay [-f] [-l <ip>:<port>]... [-t <name>|none]\n"),
        "{relay}"
    );
    assert!(relay.contains("  -l, --listen <ip>:<port>  "), "{relay}");
    assert!(relay.contains("  -t, --transport <name>|none  "), "{relay}");
    assert!(relay.contains("(can be repeated)"), "{relay}");
    // Only a flag that can be repeated says so.
    let list = cli::help(Some("list"));
    assert!(
        !list.contains("repeated") && !list.contains("]..."),
        "{list}"
    );
    let monitor = cli::help(Some("m"));
    assert!(
        monitor.starts_with("usage: c2 monitor [-f] [<verb>]\n"),
        "{monitor}"
    );
    for line in [
        "  pair, p        Pair with a relay",
        "[-n <name>] [-t <name>|none] <host:port>|<relay>",
        "[-n <name>] [-a <host:port>] <relay>",
    ] {
        assert!(monitor.contains(line), "{line}\n{monitor}");
    }
}
