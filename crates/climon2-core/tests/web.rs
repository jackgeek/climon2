//! #1325 (spec #1300, WCMD-01, Contract layer): what `c2 web` and `c2 w`
//! take, and the web monitor's place in a version folder. Every
//! expectation is written here from the command resolution (#1142, items
//! 1, 6 and 7), never taken from the code under test.
use climon2_core::{
    cli::{self, CliArgs, Problem},
    config::web::{Origin, Transport, WebConfig},
    web::{Replaced, WebArgs},
};
use std::ffi::OsString;

fn parse(args: &[&str]) -> Result<CliArgs, cli::Usage> {
    CliArgs::parse(args.iter().map(OsString::from))
}

/// The web monitor itself, with no flag.
fn bare() -> WebArgs {
    WebArgs::Run(Replaced::default())
}

fn origin(text: &str) -> Origin {
    Origin::parse(text).unwrap()
}

fn words(arguments: &[&str]) -> Vec<OsString> {
    arguments.iter().map(OsString::from).collect()
}

/// C1: `web` and its shortcut `w` run the web monitor, and need nothing
/// to do so; `--force` comes first.
#[test]
fn web_and_w_take_nothing_or_force() {
    for name in ["web", "w"] {
        assert_eq!(parse(&[name]).unwrap(), CliArgs::Web(bare()));
        for force in ["--force", "-f"] {
            let (command, forced) = parse(&[name, force]).unwrap().unforced();
            assert_eq!((command, forced), (CliArgs::Web(bare()), true));
        }
    }
    assert_eq!(WebArgs::parse([]).unwrap(), bare());
    assert_eq!(WebArgs::default(), bare());
    assert_eq!(bare().arguments(), Vec::<OsString>::new());
}

/// C6: `-p, --port <port>`, `-a, --address <https origin>`, which can be
/// repeated, and `-t, --transport <name>` or `none`, in any order, after
/// `--force` when it is given. They are handed to the web monitor's
/// executable in their long forms, which it reads back the same.
#[test]
fn the_three_flags_are_read_in_both_forms_and_handed_on_long() {
    let all = Replaced {
        port: Some(7399),
        addresses: vec![
            origin("https://web.example.com"),
            origin("https://tunnel.example.net:8443"),
        ],
        transport: Some(Transport::parse("tailscale").unwrap()),
    };
    let long = [
        "--port",
        "7399",
        "--address",
        "https://web.example.com",
        "--address",
        "https://tunnel.example.net:8443",
        "--transport",
        "tailscale",
    ];
    let short = [
        "-t",
        "tailscale",
        "-a",
        "https://web.example.com",
        "-p",
        "7399",
        "-a",
        "https://tunnel.example.net:8443",
    ];
    for name in ["web", "w"] {
        for flags in [&long[..], &short[..]] {
            let args = [&[name][..], flags].concat();
            let expected = CliArgs::Web(WebArgs::Run(all.clone()));
            assert_eq!(parse(&args).unwrap(), expected, "{args:?}");
            let forced = [&[name, "-f"][..], flags].concat();
            let (command, was) = parse(&forced).unwrap().unforced();
            assert_eq!((command, was), (expected, true), "{forced:?}");
        }
    }
    let handed = WebArgs::Run(all.clone()).arguments();
    assert_eq!(handed, words(&long));
    assert_eq!(WebArgs::parse(handed).unwrap(), WebArgs::Run(all));

    let one = |flags: &[&str]| match parse(&[&["web"][..], flags].concat()).unwrap() {
        CliArgs::Web(WebArgs::Run(replaced)) => replaced,
        other => panic!("{other:?}"),
    };
    let port = one(&["-p", "65535"]);
    assert_eq!(port.port, Some(65535));
    assert_eq!((port.addresses.len(), port.transport.clone()), (0, None));
    assert_eq!(WebArgs::Run(port).arguments(), words(&["--port", "65535"]));
    assert_eq!(one(&["-p", "1"]).port, Some(1));
    let none = one(&["--transport", "none"]);
    assert_eq!(none.transport, Some(Transport::None));
    assert_eq!(
        WebArgs::Run(none).arguments(),
        words(&["--transport", "none"])
    );
    // An address is kept as a browser writes it.
    let written = one(&["-a", "https://Web.Example.com:443"]);
    assert_eq!(written.addresses, [origin("https://web.example.com")]);
    let sixteen: Vec<String> = (1..=16).map(|n| format!("https://a{n}.example")).collect();
    let flags: Vec<&str> = sixteen.iter().flat_map(|a| ["-a", a.as_str()]).collect();
    assert_eq!(one(&flags).addresses.len(), 16);
}

/// C6: a flag's value that its setting would refuse, a flag without its
/// value, a flag that is not repeatable given twice, an address given
/// twice and a 17th address are usage errors (2), and so is a flag beside
/// a verb.
#[test]
fn a_flag_value_its_setting_would_refuse_is_a_usage_error() {
    let seventeen: Vec<String> = (1..=17).map(|n| format!("https://a{n}.example")).collect();
    let too_many: Vec<&str> = seventeen.iter().flat_map(|a| ["-a", a.as_str()]).collect();
    for tail in [
        &["-p", "0"][..],
        &["-p", "65536"],
        &["-p", "+7280"],
        &["-p", "07280"],
        &["-p", ""],
        &["-p", "http"],
        &["-p", "7280", "-p", "7280"],
        &["-p", "7280", "--port", "7281"],
        &["-a", "http://web.example.com"],
        &["-a", "web.example.com"],
        &["-a", "https://web.example.com/"],
        &["-a", "https://web.example.com/path"],
        &["-a", "https://user@web.example.com"],
        &["-a", "https://127.0.0.1"],
        &["-a", "https://web.example.com:0"],
        &[
            "-a",
            "https://web.example.com",
            "-a",
            "https://web.example.com",
        ],
        &[
            "-a",
            "https://web.example.com",
            "-a",
            "https://WEB.example.com:443",
        ],
        &too_many,
        &["-t", ""],
        &["-t", "None"],
        &["-t", "Tailscale"],
        &["-t", "9lives"],
        &["-t", "a-name-that-is-longer-than-32-bytes"],
        &["-t", "none", "-t", "none"],
        &["-t", "none", "--transport", "tailscale"],
        &["-p", "7280", "pair"],
        &["pair", "-p", "7280"],
        &["-t", "none", "extra"],
        &["-p", "7280", "--force"],
    ] {
        let args = [&["web"][..], tail].concat();
        let usage = parse(&args).unwrap_err();
        assert_eq!(usage.exit_code(), 2, "{args:?}");
        assert_eq!(usage.command(), Some("web"), "{args:?}");
    }
    for (tail, flag) in [
        (&["-p"][..], "--port"),
        (&["--address"], "--address"),
        (&["-p", "7280", "-t"], "--transport"),
    ] {
        let problem = parse(&[&["web"][..], tail].concat()).unwrap_err().problem;
        match problem {
            Problem::MissingValue(missing) => assert_eq!(missing.long, flag),
            other => panic!("{tail:?}: {other:?}"),
        }
    }
    for tail in [
        &["--port"][..],
        &["--port", "0"],
        &["-p", "7280"],
        &[
            "--address",
            "https://a.example",
            "--address",
            "https://a.example",
        ],
        &["--transport", "none", "pair"],
        &["--listen", "7280"],
    ] {
        let direct = WebArgs::parse(tail.iter().map(OsString::from));
        assert_eq!(direct.unwrap_err().exit_code(), 2, "{tail:?}");
    }
}

/// C6: each flag replaces its own setting for the run, `--address` the
/// whole list, and every other setting is as the file has it.
#[test]
fn each_flag_replaces_its_own_setting_and_no_other() {
    let file = "[web]\nport = 7301\naddresses = [\"https://file.example\"]\n\
                transport = \"filed\"\npairing_days = 7\n";
    let read = || WebConfig::parse(file.as_bytes()).unwrap();
    let unchanged = Replaced::default().applied(read());
    assert_eq!(unchanged, read());

    let flagged = |flags: &[&str]| match WebArgs::parse(words(flags)).unwrap() {
        WebArgs::Run(replaced) => replaced.applied(read()),
        WebArgs::Pair(_) => panic!("{flags:?}"),
    };
    let filed = Transport::parse("filed").unwrap();
    let file_address = [origin("https://file.example")];

    let port = flagged(&["--port", "7302"]);
    assert_eq!(port.web().port, 7302);
    assert_eq!(port.web().addresses, file_address);
    assert_eq!(port.web().transport, filed);

    let addresses = flagged(&[
        "--address",
        "https://one.example",
        "--address",
        "https://two.example",
    ]);
    assert_eq!(
        addresses.web().addresses,
        [origin("https://one.example"), origin("https://two.example")]
    );
    assert_eq!(addresses.web().port, 7301);
    assert_eq!(addresses.web().transport, filed);

    let transport = flagged(&["--transport", "none"]);
    assert_eq!(transport.web().transport, Transport::None);
    assert_eq!(transport.web().port, 7301);
    assert_eq!(transport.web().addresses, file_address);

    for config in [port, addresses, transport] {
        assert_eq!(config.web().pairing_days, 7);
        assert_eq!(config.monitor(), read().monitor());
    }
}

/// C1, C8, C9: `pair` and its shortcut `p` pair a browser with the web
/// monitor that runs. `-a, --address <https origin>` names the public
/// address to pair at, once, after the verb. The verb is
/// handed to the web monitor's executable by its name, and the address in
/// its long form, kept as a browser writes it.
#[test]
fn pair_and_p_are_the_verb_that_pairs_a_browser() {
    let asked = WebArgs::Pair(None);
    for name in ["web", "w"] {
        for verb in ["pair", "p"] {
            assert_eq!(parse(&[name, verb]).unwrap(), CliArgs::Web(asked.clone()));
            let (command, forced) = parse(&[name, "-f", verb]).unwrap().unforced();
            assert_eq!((command, forced), (CliArgs::Web(asked.clone()), true));
            let direct = WebArgs::parse([OsString::from(verb)]);
            assert_eq!(direct.unwrap(), asked);
        }
    }
    assert_eq!(asked.arguments(), [OsString::from("pair")]);

    let named = WebArgs::Pair(Some(origin("https://web.example.com")));
    for tail in [
        &["pair", "-a", "https://web.example.com"][..],
        &["p", "--address", "https://Web.Example.com:443"],
    ] {
        let args = [&["web"][..], tail].concat();
        assert_eq!(
            parse(&args).unwrap(),
            CliArgs::Web(named.clone()),
            "{args:?}"
        );
    }
    let (command, forced) = parse(&["w", "-f", "p", "-a", "https://web.example.com"])
        .unwrap()
        .unforced();
    assert_eq!((command, forced), (CliArgs::Web(named.clone()), true));
    let handed = named.arguments();
    assert_eq!(
        handed,
        words(&["pair", "--address", "https://web.example.com"])
    );
    assert_eq!(WebArgs::parse(handed).unwrap(), named);
}

/// C9: `pair` takes one address, an `https` origin as `web.addresses`
/// holds one, and nothing else: anything more is a usage error (2).
#[test]
fn pair_takes_one_public_address_and_nothing_else() {
    for tail in [
        &["pair", "-a", "http://localhost:7280"][..],
        &["pair", "-a", "localhost"],
        &["pair", "-a", "https://web.example.com/"],
        &["pair", "-a", "https://a.example", "-a", "https://b.example"],
        &["pair", "-a", "https://a.example", "-a", "https://a.example"],
        &["-a", "https://a.example", "pair", "-a", "https://b.example"],
        &["-a", "https://a.example", "pair"],
        &["pair", "-a", "https://a.example", "now"],
        &["pair", "now"],
        &["pair", "pair"],
        &["pair", "-t", "none"],
        &["pair", "-a", "https://a.example", "-p", "7280"],
    ] {
        let args = [&["web"][..], tail].concat();
        let usage = parse(&args).unwrap_err();
        assert_eq!(usage.exit_code(), 2, "{args:?}");
        assert_eq!(usage.command(), Some("web"), "{args:?}");
    }
    let missing = parse(&["web", "pair", "-a"]).unwrap_err().problem;
    match missing {
        Problem::MissingValue(missing) => assert_eq!(missing.long, "--address"),
        other => panic!("{other:?}"),
    }
    for tail in [
        &["pair", "--address"][..],
        &["pair", "-a", "https://a.example"],
        &["pair", "--address", "a.example"],
        &["pair", "--port", "7280"],
        &[
            "pair",
            "--address",
            "https://a.example",
            "--address",
            "https://b.example",
        ],
        &["--address", "https://a.example", "pair", "extra"],
    ] {
        let direct = WebArgs::parse(tail.iter().map(OsString::from));
        assert_eq!(direct.unwrap_err().exit_code(), 2, "{tail:?}");
    }
}
