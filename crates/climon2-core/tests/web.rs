//! #1325 (spec #1300, WCMD-01, Contract layer): what `c2 web` and `c2 w`
//! take, and the web monitor's place in a version folder. Every
//! expectation is written here from the command resolution (#1142, items
//! 1, 6 and 7), never taken from the code under test.
use climon2_core::{
    cli::{self, CliArgs, Problem},
    config::web::{Origin, Transport, WebConfig},
    web::{Browsers, Replaced, Revoked, WebArgs},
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
        no_console: false,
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

/// WCMD-01 (resolution #2271, item 1): `-C, --no-console` takes no value,
/// goes anywhere among the web monitor's flags, once, and replaces no
/// setting. It is handed on in its long form, last.
#[test]
fn no_console_is_a_flag_of_the_run_alone() {
    let run = |flags: &[&str]| match parse(&[&["web"][..], flags].concat()).unwrap() {
        CliArgs::Web(WebArgs::Run(replaced)) => replaced,
        other => panic!("{other:?}"),
    };
    assert!(!run(&[]).no_console);
    assert!(!run(&["-p", "7399"]).no_console);
    let plain = Replaced {
        no_console: true,
        ..Replaced::default()
    };
    assert_eq!(run(&["--no-console"]), plain);
    assert_eq!(run(&["-C"]), plain);
    let with_port = Replaced {
        port: Some(7399),
        ..plain.clone()
    };
    for flags in [
        &["--no-console", "--port", "7399"][..],
        &["--port", "7399", "--no-console"],
        &["-Cp", "7399"],
    ] {
        assert_eq!(run(flags), with_port, "{flags:?}");
    }
    let handed = WebArgs::Run(with_port.clone()).arguments();
    assert_eq!(handed, words(&["--port", "7399", "--no-console"]));
    assert_eq!(WebArgs::parse(handed).unwrap(), WebArgs::Run(with_port));

    let config = WebConfig::parse(b"[web]\nport = 7301\n").unwrap();
    assert_eq!(plain.applied(config.clone()), config);

    let twice = ["--no-console", "--no-console"];
    for wrong in [
        &twice[..],
        &["--no-console", "7399"],
        &["--port", "--no-console"],
    ] {
        assert!(WebArgs::parse(words(wrong)).is_err(), "{wrong:?}");
    }
    for verb in [
        &["pair"][..],
        &["status"],
        &["list"],
        &["edit", "-N", "off", "Phone"],
        &["revoke", "Phone"],
        &["revoke", "--all"],
    ] {
        let (first, rest) = verb.split_first().unwrap();
        for args in [
            [&["web", "--no-console"][..], verb].concat(),
            [&["web"][..], verb, &["--no-console"]].concat(),
            [&["web", first, "-C"][..], rest].concat(),
        ] {
            let usage = parse(&args).unwrap_err();
            assert_eq!(usage.exit_code(), 2, "{args:?}");
            assert_eq!(usage.command(), Some("web"), "{args:?}");
        }
    }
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
        other => panic!("{flags:?}: {other:?}"),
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

/// C1, C2, C4: `revoke` and its shortcut `r` take one browser, by its name
/// or its browser ID, as the user typed it, and nothing else: no
/// confirmation is asked, so there is no flag to skip one. What starts with
/// a hyphen is no browser.
#[test]
fn revoke_and_r_take_one_browser() {
    for name in ["web", "w"] {
        for verb in ["revoke", "r"] {
            for browser in ["5f2c91ab", "My phone", "pair", "r", "a-b"] {
                let revoke = WebArgs::Browsers(Browsers::Revoke(Revoked::One(browser.to_owned())));
                assert_eq!(
                    parse(&[name, verb, browser]).unwrap(),
                    CliArgs::Web(revoke.clone())
                );
                let (command, forced) = parse(&[name, "-f", verb, browser]).unwrap().unforced();
                assert_eq!((command, forced), (CliArgs::Web(revoke.clone()), true));
                let direct = WebArgs::parse([verb, browser].map(OsString::from));
                assert_eq!(direct.unwrap(), revoke);
            }
        }
    }
    assert_eq!(
        WebArgs::Browsers(Browsers::Revoke(Revoked::One("My phone".to_owned()))).arguments(),
        ["revoke", "My phone"].map(OsString::from)
    );
}

/// C1, C13: `list` and its shortcut `l` list the paired browsers and the
/// passkeys, as a table, or as JSON with `-j, --json`. The verb is handed
/// to the web monitor's executable by its name, and the flag in its long
/// form.
#[test]
fn list_and_l_list_the_paired_browsers() {
    for (json, flags) in [(false, &[][..]), (true, &["-j"]), (true, &["--json"])] {
        let list = WebArgs::Browsers(Browsers::List { json });
        for name in ["web", "w"] {
            for verb in ["list", "l"] {
                let args = [&[name, verb][..], flags].concat();
                assert_eq!(
                    parse(&args).unwrap(),
                    CliArgs::Web(list.clone()),
                    "{args:?}"
                );
                let forced = [&[name, "-f", verb][..], flags].concat();
                let (command, forced) = parse(&forced).unwrap().unforced();
                assert_eq!((command, forced), (CliArgs::Web(list.clone()), true));
            }
        }
        assert_eq!(WebArgs::parse(list.arguments()).unwrap(), list);
    }
    assert_eq!(
        WebArgs::Browsers(Browsers::List { json: false }).arguments(),
        words(&["list"])
    );
    assert_eq!(
        WebArgs::Browsers(Browsers::List { json: true }).arguments(),
        words(&["list", "--json"])
    );
}

/// C1, C13: `status` and its shortcut `s` ask whether the web monitor runs,
/// with `-j, --json` for JSON. The verb is handed to the web monitor's
/// executable by its name, and the flag in its long form.
#[test]
fn status_and_s_ask_whether_the_web_monitor_runs() {
    for (json, flags) in [(false, &[][..]), (true, &["-j"]), (true, &["--json"])] {
        let status = WebArgs::Status { json };
        for name in ["web", "w"] {
            for verb in ["status", "s"] {
                let args = [&[name, verb][..], flags].concat();
                let expected = CliArgs::Web(status.clone());
                assert_eq!(parse(&args).unwrap(), expected, "{args:?}");
                let forced = [&[name, "-f", verb][..], flags].concat();
                let forced = parse(&forced).unwrap().unforced();
                assert_eq!(forced, (expected, true), "{args:?}");
            }
        }
        assert_eq!(WebArgs::parse(status.arguments()).unwrap(), status);
    }
    let handed = |json| WebArgs::Status { json }.arguments();
    assert_eq!(handed(false), words(&["status"]));
    assert_eq!(handed(true), words(&["status", "--json"]));
    for tail in [
        &["status", "extra"][..],
        &["status", "-j", "extra"],
        &["s", "-j", "-j"],
        &["status", "-a"],
        &["status", "-p", "7280"],
        &["status", "status"],
        &["-j", "status"],
        &["statu"],
        &["Status"],
    ] {
        let args = [&["web"][..], tail].concat();
        let usage = parse(&args).unwrap_err();
        assert_eq!(usage.exit_code(), 2, "{args:?}");
        assert_eq!(usage.command(), Some("web"), "{args:?}");
    }
}

/// C1 to C3: `edit` and its shortcut `e` rename one paired browser, which
/// is named by its name or its browser ID, as the user typed it:
/// `-n, --name <name>` gives the new name, before the browser or after
/// it. It is handed to the web monitor's executable in its long form.
#[test]
fn edit_and_e_rename_one_browser() {
    let rename = WebArgs::Browsers(Browsers::Edit {
        browser: "My phone".to_owned(),
        name: Some("Jack's phone".to_owned()),
        notifications_off: false,
    });
    for name in ["web", "w"] {
        for verb in ["edit", "e"] {
            for tail in [
                &["-n", "Jack's phone", "My phone"][..],
                &["--name", "Jack's phone", "My phone"],
                &["My phone", "-n", "Jack's phone"],
                &["My phone", "--name", "Jack's phone"],
            ] {
                let args = [&[name, verb][..], tail].concat();
                assert_eq!(
                    parse(&args).unwrap(),
                    CliArgs::Web(rename.clone()),
                    "{args:?}"
                );
                let forced = [&[name, "-f", verb][..], tail].concat();
                let (command, forced) = parse(&forced).unwrap().unforced();
                assert_eq!((command, forced), (CliArgs::Web(rename.clone()), true));
            }
        }
    }
    let handed = rename.arguments();
    assert_eq!(
        handed,
        words(&["edit", "--name", "Jack's phone", "My phone"])
    );
    assert_eq!(WebArgs::parse(handed).unwrap(), rename);
    // A name is any text, a verb's word and one that starts with a hyphen
    // among them: only the browser is held to what can name one.
    for new in ["list", "-x", "--name", "5f2c91ab"] {
        let named = WebArgs::Browsers(Browsers::Edit {
            browser: "5f2c91ab".to_owned(),
            name: Some(new.to_owned()),
            notifications_off: false,
        });
        assert_eq!(WebArgs::parse(named.arguments()).unwrap(), named, "{new}");
        assert_eq!(
            parse(&["web", "edit", "-n", new, "5f2c91ab"]).unwrap(),
            CliArgs::Web(named),
            "{new}"
        );
    }
}

/// C1, C3, N23: `edit --notifications off`, or `e -N off`, turns one
/// paired browser's notifications off, alone or with a new name, before the
/// browser or after it. It is handed to the web monitor's executable in its
/// long form. No form of it turns them on: `off` is its one value.
#[test]
fn edit_turns_notifications_off_and_never_on() {
    let edit = |name: Option<&str>| {
        WebArgs::Browsers(Browsers::Edit {
            browser: "My phone".to_owned(),
            name: name.map(str::to_owned),
            notifications_off: true,
        })
    };
    let (off, both) = (edit(None), edit(Some("Pocket")));
    for name in ["web", "w"] {
        for verb in ["edit", "e"] {
            for (tail, meant) in [
                (&["--notifications", "off", "My phone"][..], &off),
                (&["-N", "off", "My phone"], &off),
                (&["My phone", "--notifications", "off"], &off),
                (&["My phone", "-N", "off"], &off),
                (&["-n", "Pocket", "-N", "off", "My phone"], &both),
                (&["-N", "off", "-n", "Pocket", "My phone"], &both),
                (
                    &["--notifications", "off", "My phone", "--name", "Pocket"],
                    &both,
                ),
                (
                    &["My phone", "-n", "Pocket", "--notifications", "off"],
                    &both,
                ),
            ] {
                let args = [&[name, verb][..], tail].concat();
                assert_eq!(
                    parse(&args).unwrap(),
                    CliArgs::Web(meant.clone()),
                    "{args:?}"
                );
                let forced = [&[name, "-f", verb][..], tail].concat();
                let (command, forced) = parse(&forced).unwrap().unforced();
                assert_eq!((command, forced), (CliArgs::Web(meant.clone()), true));
            }
        }
    }
    let handed = off.arguments();
    assert_eq!(
        handed,
        words(&["edit", "--notifications", "off", "My phone"])
    );
    assert_eq!(WebArgs::parse(handed).unwrap(), off);
    let handed = both.arguments();
    assert_eq!(
        handed,
        words(&[
            "edit",
            "--name",
            "Pocket",
            "--notifications",
            "off",
            "My phone"
        ])
    );
    assert_eq!(WebArgs::parse(handed).unwrap(), both);
    // A name may be the option's own word or its value.
    for new in ["off", "--notifications"] {
        let named = WebArgs::Browsers(Browsers::Edit {
            browser: "5f2c91ab".to_owned(),
            name: Some(new.to_owned()),
            notifications_off: true,
        });
        assert_eq!(WebArgs::parse(named.arguments()).unwrap(), named, "{new}");
    }
}

/// C1, C14: `revoke --all`, or `r -a`, revokes everything, and takes
/// nothing else: no browser beside it, and the flag once. After `revoke`
/// the letter `a` is `--all`; everywhere else it stays `--address`.
#[test]
fn revoke_all_takes_nothing_else() {
    let all = WebArgs::Browsers(Browsers::Revoke(Revoked::All));
    for name in ["web", "w"] {
        for tail in [&["revoke", "--all"][..], &["r", "-a"], &["revoke", "-a"]] {
            let args = [&[name][..], tail].concat();
            assert_eq!(parse(&args).unwrap(), CliArgs::Web(all.clone()));
            let forced = [&[name, "-f"][..], tail].concat();
            let (command, forced) = parse(&forced).unwrap().unforced();
            assert_eq!((command, forced), (CliArgs::Web(all.clone()), true));
        }
    }
    let handed = all.arguments();
    assert_eq!(handed, words(&["revoke", "--all"]));
    assert_eq!(WebArgs::parse(handed).unwrap(), all);
    for tail in [
        &["revoke", "--all", "Phone"][..],
        &["revoke", "Phone", "--all"],
        &["revoke", "-a", "Phone"],
        &["revoke", "--all", "--all"],
        &["revoke", "-aa"],
        &["revoke", "--all", "-j"],
        &["--all"],
        &["--all", "revoke"],
        &["pair", "--all"],
        &["list", "--all"],
        &["edit", "--all", "-n", "New", "Phone"],
    ] {
        let args = [&["web"][..], tail].concat();
        let usage = parse(&args).unwrap_err();
        assert_eq!(usage.exit_code(), 2, "{args:?}");
        assert_eq!(usage.command(), Some("web"), "{args:?}");
    }
    // Where no verb or another verb is named, the letter is `--address`,
    // which needs its value.
    for tail in [&["-a"][..], &["pair", "-a"], &["-f", "pair", "-a"]] {
        let args = [&["web"][..], tail].concat();
        match parse(&args).unwrap_err().problem {
            Problem::MissingValue(missing) => assert_eq!(missing.long, "--address"),
            other => panic!("{args:?}: {other:?}"),
        }
    }
    let run = parse(&["web", "-a", "https://a.example"]).unwrap();
    assert!(matches!(run, CliArgs::Web(WebArgs::Run(_))), "{run:?}");
    for tail in [
        &["revoke", "--all", "Phone"][..],
        &["revoke", "--all", "--all"],
        &["revoke", "-a"],
        &["--all"],
        &["pair", "--all"],
    ] {
        let direct = WebArgs::parse(tail.iter().map(OsString::from));
        assert_eq!(direct.unwrap_err().exit_code(), 2, "{tail:?}");
    }
}

/// C3: `edit` needs its option, and takes one browser. `list` takes
/// nothing but `--json`. Anything else is a usage error (2).
#[test]
fn list_and_edit_take_nothing_else() {
    for tail in [
        &["list", "extra"][..],
        &["list", "-j", "extra"],
        &["list", "-j", "-j"],
        &["list", "-n", "New"],
        &["list", "list"],
        &["-j", "list"],
        &["-j"],
        &["l", "-a", "https://a.example"],
        &["edit"],
        &["e"],
        &["edit", "Phone"],
        &["edit", "-n", "New"],
        &["edit", "-n"],
        &["edit", "-n", "New", "Phone", "Laptop"],
        &["edit", "-n", "New", "-n", "Newer", "Phone"],
        &["edit", "-j", "-n", "New", "Phone"],
        &["edit", "-n", "New", ""],
        &["edit", "-n", "New", "--", "Phone"],
        &["edit", "--notifications", "on", "Phone"],
        &["edit", "--notifications", "Off", "Phone"],
        &["edit", "--notifications", "Phone"],
        &["edit", "Phone", "--notifications"],
        &["edit", "--notifications", "off"],
        &[
            "edit",
            "--notifications",
            "off",
            "--notifications",
            "off",
            "Phone",
        ],
        &["edit", "-N", "off", "-N", "off", "Phone"],
        &["edit", "-n", "New", "--notifications", "on", "Phone"],
        &["edit", "--notifications", "off", "Phone", "Laptop"],
        &["edit", "--notifications", "off", "--", "Phone"],
        &["edit", "--notifications=off", "Phone"],
        &["edit", "-n", "New", "-p", "7280", "Phone"],
        &["-n", "New", "Phone"],
        &["pair", "-n", "New"],
        &["revoke", "-n", "New", "Phone"],
    ] {
        for name in ["web", "w"] {
            let args = [&[name][..], tail].concat();
            let usage = parse(&args).unwrap_err();
            assert_eq!(usage.exit_code(), 2, "{args:?}");
            assert_eq!(usage.command(), Some("web"), "{args:?}");
        }
    }
    for tail in [
        &["list", "extra"][..],
        &["list", "--json", "--json"],
        &["list", "-j"],
        &["l", "--name", "New"],
        &["edit"],
        &["edit", "Phone"],
        &["edit", "--name", "New"],
        &["edit", "--name", "New", "-Phone"],
        &["edit", "--name", "New", "Phone", "Laptop"],
        &["edit", "Phone", "--name"],
        &["edit", "Phone", "Laptop", "--name"],
        &["edit", "--json", "New", "Phone"],
        &["edit", "Phone", "--json", "New"],
        &["e", "-n", "New", "Phone"],
    ] {
        let direct = WebArgs::parse(tail.iter().map(OsString::from));
        assert_eq!(direct.unwrap_err().exit_code(), 2, "{tail:?}");
    }
}

/// C7: anything else is a usage error (2) that names the command, whether
/// `c2` reads it or the web monitor's executable is handed it.
#[test]
fn anything_else_is_a_usage_error_for_web() {
    for tail in [
        &["extra"][..],
        &[""],
        &["--force", "--force"],
        &["--force", "extra"],
        &["--help", "extra"],
        &["-z"],
        &["--listen", "127.0.0.1:7280"],
        &["pair", "extra"],
        &["pair", "pair"],
        &["pair", "--address", "http://localhost:7280"],
        &["Pair"],
        &["pa"],
        &["pairs"],
        &["unpair"],
        &["lists"],
        &["revoke"],
        &["r"],
        &["revoke", "one", "two"],
        &["revoke", "-"],
        &["revoke", ""],
        &["revoke", "--", "5f2c91ab"],
        &["revoke", "-5f2c91ab"],
        &["revoked", "5f2c91ab"],
        &["pair", "revoke", "5f2c91ab"],
    ] {
        for name in ["web", "w"] {
            let args = [&[name][..], tail].concat();
            let usage = parse(&args).unwrap_err();
            assert_eq!(usage.exit_code(), 2, "{args:?}");
            assert_eq!(usage.command(), Some("web"), "{args:?}");
        }
    }
    for tail in [
        &["extra"][..],
        &[""],
        &["--force"],
        &["pair", "extra"],
        &["p", "p"],
        &["pai"],
        &["revoke"],
        &["revoke", "one", "two"],
        &["r", "-x"],
    ] {
        let direct = WebArgs::parse(tail.iter().map(OsString::from));
        assert_eq!(direct.unwrap_err().exit_code(), 2, "{tail:?}");
    }
    assert_eq!(
        parse(&["web", "-z"]).unwrap_err().problem,
        Problem::UnknownFlag("-z".to_owned())
    );
    assert_eq!(
        cli::Usage::wrong("web").to_string(),
        "wrong arguments for 'web'"
    );
}

/// `c2 web --help`, `c2 w -h` and `c2 --help web` show the command's help,
/// which names its shortcut, its verbs and its one option.
#[test]
fn web_has_help() {
    for args in [&["web", "--help"][..], &["w", "-h"], &["--help", "web"]] {
        assert_eq!(parse(args).unwrap(), CliArgs::Help(Some("web")), "{args:?}");
    }
    let help = cli::help(Some("web"));
    assert!(
        help.starts_with(
            "usage: c2 web [-f] [-p <port>] [-a <https origin>]... [-t <name>|none] [-C] [<verb>]\n"
        ),
        "{help}"
    );
    for option in [
        "  -p, --port <port>  ",
        "  -a, --address <https origin>  ",
        "  -t, --transport <name>|none  ",
        "  -C, --no-console  ",
        "  -j, --json  ",
        "  -n, --name <name>  ",
        "  -N, --notifications off  ",
        "  Turn the paired browser's notifications off; only the browser itself turns them on\n",
        "  -a, --all  ",
        "  Revoke every paired browser and passkey, and disconnect every web view\n",
        "  Print one line of JSON instead of text\n",
        "  The paired browser's new name\n",
    ] {
        assert!(help.contains(option), "{option:?}: {help}");
    }
    assert!(help.contains("Shortcut: c2 w\n"), "{help}");
    assert!(
        help.contains(
            "\nVerbs:\n  pair, p    Pair a browser with the running web monitor\n             \
             [-a <https origin>]\n  \
             status, s  Say whether the web monitor runs, where, and how full it is\n             [-j]\n  \
             list, l    List the paired browsers, then the passkeys\n             [-j]\n  \
             edit, e    Rename a paired browser, named by its name or browser ID, or turn its \
             notifications off\n             [-n <name>] [-N off] <browser>\n  \
             revoke, r  Revoke a paired browser, by its name or browser ID, or a passkey, by its \
             passkey ID, or everything with --all\n             [-a] [<browser-or-passkey>]\n"
        ),
        "{help}"
    );
    let overview = cli::help(None);
    assert!(
        overview.contains(
            "\n  web, w      Run the web monitor on this machine's loopback addresses, ask whether it runs, \
             or pair, list, rename or revoke a browser\n"
        ),
        "{overview}"
    );
}

/// Where the web monitor is and where it keeps its files, in the paths of
/// macOS and Linux.
#[cfg(unix)]
mod places {
    use climon2_core::layout::{ExecutableLayout, HomeLayout, VersionBinary};
    use std::path::Path;

    /// Programs and crates: the web monitor's executable is `climon2-web`, in
    /// the version folder beside the CLI that starts it.
    #[test]
    fn the_web_monitor_is_climon2_web_in_the_version_folder() {
        let layout =
            ExecutableLayout::from_cli_path(Path::new("/opt/climon2/1.2.3/climon2-cli")).unwrap();
        assert_eq!(
            layout.binary(layout.version(), VersionBinary::Web),
            Path::new("/opt/climon2/1.2.3/climon2-web")
        );
        let around = ExecutableLayout::from_binary_path(
            Path::new("/opt/climon2/1.2.3/climon2-web"),
            VersionBinary::Web,
        )
        .unwrap();
        assert_eq!(around, layout);
        let other = Path::new("/opt/climon2/1.2.3/climon2-relay");
        assert!(ExecutableLayout::from_binary_path(other, VersionBinary::Web).is_err());
    }

    /// Serving: the web monitor's files are in a folder of their own in the
    /// climon2 home.
    #[test]
    fn the_web_monitors_files_are_in_the_homes_web_folder() {
        let home = HomeLayout::at(Path::new("/home/u/.climon2")).unwrap();
        assert_eq!(home.web(), Path::new("/home/u/.climon2/web"));
    }
}
