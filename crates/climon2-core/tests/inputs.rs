//! #29 recovered baseline / #17: exact argv and inherited session environment.
use climon2_core::{
    cli::{self, CliArgs, CommandArgs},
    enclosing::Enclosing,
    lifetime::Start,
    monitor::{Edit, Link, MonitorArgs, Verb},
    plugin::TransportChoice,
    selector::Selector,
    session::*,
    wire::Annotations,
};
use std::ffi::{OsStr, OsString};

fn environment(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).into(), (*value).into()))
        .collect()
}

fn value<'a>(env: &'a SessionEnvironment, name: &str) -> &'a OsStr {
    &env.values.iter().find(|(key, _)| key == name).unwrap().1
}

/// A session at `depth`, as the one a new session starts inside.
fn enclosing(depth: u32) -> Enclosing {
    Enclosing {
        id: "0d5c0000-0000-4000-8000-000000000001".parse().unwrap(),
        depth: depth.try_into().unwrap(),
    }
}

/// #29: exec keeps its OS arguments literally, list, attach and kill parse
/// exactly, and anything else they are given is a usage error (2).
#[test]
fn issue29_exec_list_attach_and_kill_parse_exact_arguments_and_reject_usage_errors() {
    let args = ["exec", "some command", "--flag", "", "a b", "日本語", "--"];
    let CliArgs::Exec {
        start: Start::Ordinary,
        nested: NestedStart::Warned,
        command,
        ..
    } = CliArgs::parse(args.map(OsString::from)).unwrap()
    else {
        panic!("exec")
    };
    assert_eq!(command.command, "some command");
    assert_eq!(
        command.args,
        args[2..].iter().map(OsString::from).collect::<Vec<_>>()
    );
    let CliArgs::Exec {
        start: Start::Ordinary,
        nested: NestedStart::Warned,
        command: literal,
        ..
    } = CliArgs::parse(["exec", "--", "-command", ""].map(OsString::from)).unwrap()
    else {
        panic!("exec")
    };
    assert_eq!(literal.command, "-command");
    assert_eq!(literal.args, [OsString::new()]);
    assert_eq!(
        CliArgs::parse(["list", "--json"].map(OsString::from)).unwrap(),
        CliArgs::List { json: true }
    );
    assert_eq!(
        CliArgs::parse(["list"].map(OsString::from)).unwrap(),
        CliArgs::List { json: false }
    );
    assert_eq!(
        CliArgs::parse(["attach", "01234567"].map(OsString::from)).unwrap(),
        CliArgs::Attach(Selector::parse(OsStr::new("01234567")).unwrap())
    );
    assert_eq!(
        CliArgs::parse(["kill", "01234567"].map(OsString::from)).unwrap(),
        CliArgs::Kill(Selector::parse(OsStr::new("01234567")).unwrap())
    );
    for bad in [
        vec![],
        vec!["exec"],
        vec!["exec", "--"],
        vec!["exec", ""],
        vec!["exec", "--", ""],
        vec!["unknown"],
        vec!["list", "extra"],
        vec!["list", "--json", "--json"],
        vec!["attach"],
        vec!["attach", "short"],
        vec!["attach", "01234567", "extra"],
        vec!["kill"],
        vec!["kill", "short"],
        vec!["kill", "01234567", "extra"],
    ] {
        assert_eq!(
            CliArgs::parse(bad.into_iter().map(OsString::from))
                .unwrap_err()
                .exit_code(),
            2
        );
    }
}

/// #423: `exec --keep [--] <command>` starts a kept session and attaches to
/// it; `exec --detached` starts one without attaching, and implies `--keep`,
/// so the two together, in either order, are `--detached` alone. `--` still
/// ends climon2's options, so `exec -- --keep` runs a command literally named
/// `--keep`, and nothing after the command is interpreted.
#[test]
fn exec_keep_and_detached_select_the_start_and_double_dash_keeps_them_literal() {
    let parse = |args: &[&str]| CliArgs::parse(args.iter().map(OsString::from));
    let exec = |start, command: &str, args: &[&str]| CliArgs::Exec {
        start,
        nested: NestedStart::Warned,
        annotations: Annotations::default(),
        command: CommandArgs {
            command: command.into(),
            args: args.iter().map(OsString::from).collect(),
        },
    };
    let (ordinary, kept, detached) = (Start::Ordinary, Start::Kept, Start::Detached);
    for (args, expected) in [
        (
            &["exec", "--keep", "cmd", "--keep", ""][..],
            exec(kept, "cmd", &["--keep", ""]),
        ),
        (
            &["exec", "--detached", "cmd", "--detached", ""],
            exec(detached, "cmd", &["--detached", ""]),
        ),
        (
            &["exec", "--keep", "--detached", "cmd"],
            exec(detached, "cmd", &[]),
        ),
        (
            &["exec", "--detached", "--keep", "cmd"],
            exec(detached, "cmd", &[]),
        ),
        (
            &["exec", "--keep", "--", "--detached"],
            exec(kept, "--detached", &[]),
        ),
        (
            &["exec", "--detached", "--", "cmd", "--"],
            exec(detached, "cmd", &["--"]),
        ),
        (
            &["exec", "--", "--keep", "cmd"],
            exec(ordinary, "--keep", &["cmd"]),
        ),
        (
            &["exec", "cmd", "--detached"],
            exec(ordinary, "cmd", &["--detached"]),
        ),
        // Only once each: a repeated option is the command.
        (
            &["exec", "--keep", "--keep", "cmd"],
            exec(kept, "--keep", &["cmd"]),
        ),
        (
            &["exec", "--detached", "--keep", "--detached"],
            exec(detached, "--detached", &[]),
        ),
    ] {
        assert_eq!(parse(args).unwrap(), expected, "{args:?}");
    }
    for bad in [
        &["exec", "--keep"][..],
        &["exec", "--detached", "--"],
        &["exec", "--keep", "--detached", ""],
        &["exec", "--detached", "--", ""],
    ] {
        assert_eq!(parse(bad).unwrap_err().exit_code(), 2, "{bad:?}");
    }
}

/// Before the command, any flag that is not one of exec's options is a
/// usage error (2); `-h` is help, and only alone. A lone `-` is a command,
/// and after `--` or once the command is read, no argument is a flag.
#[test]
fn exec_rejects_any_other_flag_before_the_command() {
    let parse = |args: &[&str]| CliArgs::parse(args.iter().map(OsString::from));
    for exec_name in ["exec", "e"] {
        for tail in [
            &["--unknown", "make"][..],
            &["--unknown"],
            &["-h", "make"],
            &["--persist", "make"],
            &["--keep", "-h", "make"],
            &["-n", "--force", "--unknown", "make"],
            &["-kz", "make"],
        ] {
            let args = [&[exec_name][..], tail].concat();
            assert_eq!(parse(&args).unwrap_err().exit_code(), 2, "{args:?}");
        }
        for (tail, command, rest) in [
            (&["-", "make"][..], "-", &["make"][..]),
            (&["--", "--unknown", "make"], "--unknown", &["make"]),
            (&["--keep", "--", "-h"], "-h", &[]),
            (&["make", "--unknown", "-h"], "make", &["--unknown", "-h"]),
        ] {
            let args = [&[exec_name][..], tail].concat();
            let Ok(CliArgs::Exec {
                command: parsed, ..
            }) = parse(&args)
            else {
                panic!("{args:?}")
            };
            assert_eq!(parsed.command, command, "{args:?}");
            assert_eq!(parsed.args, rest, "{args:?}");
        }
    }
}

#[test]
fn attach_and_kill_accept_short_selectors_but_not_empty_or_extra_arguments() {
    for operation in ["attach", "kill"] {
        for (text, expected) in [
            ("A", "a"),
            ("-AB-", "ab"),
            ("ABC", "abc"),
            ("ABCD", "abcd"),
            ("ABCDE", "abcde"),
            ("ABCDEF", "abcdef"),
            ("ABCDE-F0", "abcdef0"),
        ] {
            let parsed = CliArgs::parse([operation, text].map(OsString::from)).unwrap();
            let selector = match (operation, parsed) {
                ("attach", CliArgs::Attach(selector)) | ("kill", CliArgs::Kill(selector)) => {
                    selector
                }
                (_, other) => panic!("unexpected command: {other:?}"),
            };
            assert_eq!(selector.as_str(), expected);
        }
        for arguments in [
            vec![operation, ""],
            vec![operation, "---"],
            vec![operation, "g"],
            vec![operation, "a", "extra"],
        ] {
            assert_eq!(
                CliArgs::parse(arguments.into_iter().map(OsString::from))
                    .unwrap_err()
                    .exit_code(),
                2
            );
        }
    }
}

/// #74 (INP-01 derived refusal): bare `monitor`, or its shortcut `m`, starts
/// the monitor. #501 (CM6): it gains the verb `pair`, or `p`, and every other
/// argument after it is a usage error (2). #287: the old alias `mon` is gone
/// and is a usage error too.
///
/// CMD-01 (Contract): bare `c2 monitor` starts the monitor.
#[test]
fn issue74_monitor_and_m_start_the_monitor_and_mon_is_gone() {
    for monitor in ["monitor", "m"] {
        assert_eq!(
            CliArgs::parse([monitor].map(OsString::from)).unwrap(),
            CliArgs::Monitor(MonitorArgs::Start)
        );
    }
    for bad in [
        &["monitor", "extra"][..],
        &["m", ""],
        &["m", "--help", "list"],
        &["mon"],
    ] {
        assert_eq!(
            CliArgs::parse(bad.iter().map(OsString::from))
                .unwrap_err()
                .exit_code(),
            2,
            "{bad:?}"
        );
    }
}

/// #501 (CM6, CM10, PAIR-10): `c2 monitor pair <host:port>`, or `c2 m p`,
/// takes the address as typed and nothing else: no flag carries a PIN.
///
/// PAIR-10 (Contract): no flag carries a PIN.
#[test]
fn issue501_monitor_pair_takes_one_address_and_no_pin() {
    for (monitor, pair) in [
        ("monitor", "pair"),
        ("m", "p"),
        ("monitor", "p"),
        ("m", "pair"),
    ] {
        let parsed = CliArgs::parse([monitor, pair, "buildbox:7222"].map(OsString::from));
        assert_eq!(
            parsed.unwrap(),
            CliArgs::Monitor(MonitorArgs::Link(Link::Pair {
                relay: "buildbox:7222".to_owned(),
                name: None,
                transport: None,
            }))
        );
    }
    for bad in [
        &["monitor", "pair"][..],
        &["m", "p", "a:1", "b:2"],
        &["m", "p", "a:1", "--pin", "12345678"],
        &["m", "p", "--pin", "12345678", "a:1"],
        &["m", "p", "--pin=12345678"],
        &["m", "p", ""],
        &["m", "pear", "a:1"],
        &["m", "P", "a:1"],
    ] {
        assert_eq!(
            CliArgs::parse(bad.iter().map(OsString::from))
                .unwrap_err()
                .exit_code(),
            2,
            "{bad:?}"
        );
    }
}

/// #507 (CM6, CM8, CM17): `c2 monitor forget <relay>`, or `c2 m f`, takes
/// one relay, by name or fingerprint prefix, and nothing else; `pair`
/// takes a remembered relay the same way, to pair again (CM13).
#[test]
fn issue507_monitor_forget_takes_one_relay() {
    for (monitor, forget) in [
        ("monitor", "forget"),
        ("m", "f"),
        ("monitor", "f"),
        ("m", "forget"),
    ] {
        let parsed = CliArgs::parse([monitor, forget, "buildbox"].map(OsString::from));
        assert_eq!(
            parsed.unwrap(),
            CliArgs::Monitor(MonitorArgs::Link(Link::Named {
                relay: "buildbox".to_owned(),
                verb: Verb::Forget
            }))
        );
    }
    let again = CliArgs::parse(["m", "p", "buildbox"].map(OsString::from));
    assert_eq!(
        again.unwrap(),
        CliArgs::Monitor(MonitorArgs::Link(Link::Pair {
            relay: "buildbox".to_owned(),
            name: None,
            transport: None,
        }))
    );
    for bad in [
        &["monitor", "forget"][..],
        &["m", "f", "a", "b"],
        &["m", "f", ""],
        &["m", "f", "--yes"],
        &["m", "F", "a"],
        &["m", "forgetful", "a"],
    ] {
        assert_eq!(
            CliArgs::parse(bad.iter().map(OsString::from))
                .unwrap_err()
                .exit_code(),
            2,
            "{bad:?}"
        );
    }
}

/// #501: the CLI hands the monitor exactly the arguments the monitor's own
/// parser reads back.
#[test]
fn issue501_monitor_arguments_read_back_as_they_were_given() {
    let pair = MonitorArgs::Link(Link::Pair {
        relay: "[::1]:7222".to_owned(),
        name: None,
        transport: None,
    });
    assert_eq!(pair.arguments(), ["pair", "[::1]:7222"].map(OsString::from));
    assert_eq!(MonitorArgs::parse(pair.arguments()).unwrap(), pair);
    let forget = MonitorArgs::Link(Link::Named {
        relay: "buildbox".to_owned(),
        verb: Verb::Forget,
    });
    assert_eq!(
        forget.arguments(),
        ["forget", "buildbox"].map(OsString::from)
    );
    assert_eq!(MonitorArgs::parse(forget.arguments()).unwrap(), forget);
    assert!(MonitorArgs::Start.arguments().is_empty());
    assert_eq!(MonitorArgs::parse(Vec::new()).unwrap(), MonitorArgs::Start);
}

fn monitor(arguments: &[&str]) -> Result<MonitorArgs, u32> {
    let mut words = vec!["monitor"];
    words.extend_from_slice(arguments);
    match CliArgs::parse(words.iter().map(OsString::from)) {
        Ok(CliArgs::Monitor(parsed)) => Ok(parsed),
        Ok(other) => panic!("{other:?}"),
        Err(usage) => Err(usage.exit_code()),
    }
}

fn relay(relay: &str) -> String {
    relay.to_owned()
}

/// #513 (CM6, CMD-01): every verb of `c2 monitor` works under its full
/// name and its one-letter shortcut, and `m` is `monitor`.
///
/// CMD-01 (Contract): each verb by name and shortcut; an unknown verb is status 2.
#[test]
fn issue513_every_monitor_verb_has_a_one_letter_shortcut() {
    let named = |relay: &str| self::relay(relay);
    let cases = [
        (
            ["pair", "p"],
            &["buildbox"][..],
            MonitorArgs::Link(Link::Pair {
                relay: named("buildbox"),
                name: None,
                transport: None,
            }),
        ),
        (
            ["list", "l"],
            &[],
            MonitorArgs::Link(Link::List { json: false }),
        ),
        (
            ["edit", "e"],
            &["buildbox", "--name", "yak"],
            MonitorArgs::Link(Link::Edit {
                relay: named("buildbox"),
                edit: Edit::Name(named("yak")),
            }),
        ),
        (
            ["disconnect", "d"],
            &["buildbox"],
            MonitorArgs::Link(Link::Named {
                relay: named("buildbox"),
                verb: Verb::Disconnect,
            }),
        ),
        (
            ["reconnect", "r"],
            &["buildbox"],
            MonitorArgs::Link(Link::Named {
                relay: named("buildbox"),
                verb: Verb::Reconnect,
            }),
        ),
        (
            ["forget", "f"],
            &["buildbox"],
            MonitorArgs::Link(Link::Named {
                relay: named("buildbox"),
                verb: Verb::Forget,
            }),
        ),
    ];
    for (verbs, rest, expected) in cases {
        for verb in verbs {
            let mut arguments = vec![verb];
            arguments.extend_from_slice(rest);
            assert_eq!(monitor(&arguments), Ok(expected.clone()), "{arguments:?}");
            let mut short = vec!["m", verb];
            short.extend_from_slice(rest);
            let parsed = CliArgs::parse(short.iter().map(OsString::from));
            assert_eq!(parsed.unwrap(), CliArgs::Monitor(expected.clone()));
        }
    }
    assert_eq!(monitor(&[]), Ok(MonitorArgs::Start));
    for unknown in ["bogus", "x", "P", "List", "--json", "-l"] {
        assert_eq!(monitor(&[unknown]), Err(2), "{unknown}");
    }
}

/// #513 (CM7, CMD-02): `edit` changes the name, the address or both, its
/// flags in either order and after or before the relay, and needs at least
/// one; each flag comes once, with a value.
#[test]
fn issue513_edit_needs_a_name_an_address_or_both() {
    let edit = |edit: Edit| {
        MonitorArgs::Link(Link::Edit {
            relay: relay("buildbox"),
            edit,
        })
    };
    assert_eq!(
        monitor(&["e", "buildbox", "--address", "buildbox.lan:7222"]),
        Ok(edit(Edit::Address(relay("buildbox.lan:7222"))))
    );
    let both = edit(Edit::Both {
        name: relay("yak"),
        address: relay("[::1]:7222"),
    });
    for arguments in [
        &["e", "buildbox", "--name", "yak", "--address", "[::1]:7222"][..],
        &["e", "buildbox", "--address", "[::1]:7222", "--name", "yak"],
        &["e", "--name", "yak", "buildbox", "--address", "[::1]:7222"],
    ] {
        assert_eq!(monitor(arguments), Ok(both.clone()), "{arguments:?}");
    }
    for bad in [
        &["edit", "buildbox"][..],
        &["edit"],
        &["edit", "--name", "yak"],
        &["edit", "buildbox", "--name"],
        &["edit", "buildbox", "--name", ""],
        &["edit", "buildbox", "--name", "--address", "a:1"],
        &["edit", "buildbox", "--name", "a", "--name", "b"],
        &["edit", "buildbox", "--address", "a:1", "--address", "b:1"],
        &["edit", "buildbox", "other", "--name", "a"],
        &["edit", "buildbox", "--json"],
        &["edit", "buildbox", "--name=yak"],
        &["edit", "buildbox", "--pin", "12345678"],
    ] {
        assert_eq!(monitor(bad), Err(2), "{bad:?}");
    }
}

/// #513 (CM6, CM11-12, CM21): `pair` takes an optional `--name`, `list` an
/// optional `--json`, and `disconnect` and `reconnect` one relay and
/// nothing else.
#[test]
fn issue513_pair_takes_a_name_and_list_takes_json() {
    assert_eq!(
        monitor(&["p", "buildbox:7222", "--name", "yak"]),
        Ok(MonitorArgs::Link(Link::Pair {
            relay: relay("buildbox:7222"),
            name: Some(relay("yak")),
            transport: None,
        }))
    );
    assert_eq!(
        monitor(&["p", "--name", "yak", "buildbox:7222"]),
        monitor(&["p", "buildbox:7222", "--name", "yak"])
    );
    assert_eq!(
        monitor(&["l", "--json"]),
        Ok(MonitorArgs::Link(Link::List { json: true }))
    );
    for bad in [
        &["p", "a:1", "--address", "b:1"][..],
        &["p", "a:1", "--json"],
        &["p", "--name", "yak"],
        &["l", "buildbox"],
        &["l", "--json", "--json"],
        &["l", "--name", "yak"],
        &["d"],
        &["d", "a", "b"],
        &["d", "a", "--name", "yak"],
        &["r", "a", "--json"],
        &["r", "-a"],
    ] {
        assert_eq!(monitor(bad), Err(2), "{bad:?}");
    }
}

/// #2402: `pair` alone takes a `--transport`, which names a plugin, or none.
/// A word that can name no plugin is kept for the monitor to warn of.
#[test]
fn issue2402_pair_takes_a_transport() {
    let pair = |transport: &str| {
        MonitorArgs::Link(Link::Pair {
            relay: relay("buildbox:7222"),
            name: None,
            transport: Some(TransportChoice::parse(transport)),
        })
    };
    for word in ["foo", "none", "My Tunnel"] {
        for flag in ["--transport", "-t"] {
            let parsed = monitor(&["p", "buildbox:7222", flag, word]);
            assert_eq!(parsed, Ok(pair(word)), "{flag}");
        }
        assert_eq!(MonitorArgs::parse(pair(word).arguments()), Ok(pair(word)));
    }
    for bad in [
        &["p", "a:1", "--transport"][..],
        &["p", "a:1", "-t", "foo", "-t", "foo"],
        &["p", "a:1", "-t", ""],
        &["e", "a", "-n", "b", "--transport", "foo"],
        &["l", "--transport", "foo"],
        &["d", "a", "--transport", "foo"],
    ] {
        assert_eq!(monitor(bad), Err(2), "{bad:?}");
    }
}

/// #513: the CLI hands the monitor exactly the arguments the monitor's own
/// parser reads back, for every verb.
#[test]
fn issue513_monitor_arguments_read_back_for_every_verb() {
    let all = [
        (
            MonitorArgs::Link(Link::Pair {
                relay: relay("a:1"),
                name: Some(relay("yak")),
                transport: None,
            }),
            &["pair", "a:1", "--name", "yak"][..],
        ),
        (MonitorArgs::Link(Link::List { json: false }), &["list"]),
        (
            MonitorArgs::Link(Link::List { json: true }),
            &["list", "--json"],
        ),
        (
            MonitorArgs::Link(Link::Edit {
                relay: relay("b"),
                edit: Edit::Name(relay("yak")),
            }),
            &["edit", "b", "--name", "yak"],
        ),
        (
            MonitorArgs::Link(Link::Edit {
                relay: relay("b"),
                edit: Edit::Address(relay("c:2")),
            }),
            &["edit", "b", "--address", "c:2"],
        ),
        (
            MonitorArgs::Link(Link::Edit {
                relay: relay("b"),
                edit: Edit::Both {
                    name: relay("yak"),
                    address: relay("c:2"),
                },
            }),
            &["edit", "b", "--name", "yak", "--address", "c:2"],
        ),
        (
            MonitorArgs::Link(Link::Named {
                relay: relay("b"),
                verb: Verb::Disconnect,
            }),
            &["disconnect", "b"],
        ),
        (
            MonitorArgs::Link(Link::Named {
                relay: relay("b"),
                verb: Verb::Reconnect,
            }),
            &["reconnect", "b"],
        ),
    ];
    for (arguments, expected) in all {
        let words: Vec<_> = expected.iter().map(OsString::from).collect();
        assert_eq!(arguments.arguments(), words);
        assert_eq!(
            MonitorArgs::parse(arguments.arguments()).unwrap(),
            arguments
        );
    }
}

/// #513 (CM7): an edit says which of the name and the address it changes.
#[test]
fn issue513_an_edit_names_what_it_changes() {
    let both = Edit::Both {
        name: relay("yak"),
        address: relay("c:2"),
    };
    assert_eq!((both.name(), both.address()), (Some("yak"), Some("c:2")));
    let name = Edit::Name(relay("yak"));
    assert_eq!((name.name(), name.address()), (Some("yak"), None));
    let address = Edit::Address(relay("c:2"));
    assert_eq!((address.name(), address.address()), (None, Some("c:2")));
}

/// #133 / ADR 0014: `home` and its shortcut `h` take nothing, or `release`
/// and then optionally `--force`; anything else is a usage error (2).
#[test]
fn issue133_home_takes_nothing_or_release() {
    for home in ["home", "h"] {
        let parse = |tail: &[&str]| {
            CliArgs::parse([&[home][..], tail].concat().into_iter().map(OsString::from))
        };
        assert_eq!(parse(&[]).unwrap(), CliArgs::Home);
        assert_eq!(
            parse(&["release"]).unwrap(),
            CliArgs::HomeRelease { force: false }
        );
        assert_eq!(
            parse(&["release", "--force"]).unwrap(),
            CliArgs::HomeRelease { force: true }
        );
        for bad in [
            &["release", "extra"][..],
            &["release", "--force", "extra"],
            &["--force"],
            &["--force", "release"],
            &["release", "-fj"],
            &["Release"],
            &[""],
            &["--help", "release"],
            &["show"],
        ] {
            assert_eq!(parse(bad).unwrap_err().exit_code(), 2, "{home} {bad:?}");
        }
    }
}

/// #133 / ADR 0014: `--force` makes exec, attach, kill, list, monitor (with
/// any of its verbs) and relay use a home another host owns; the rest parses as without it. It is one of exec's
/// options, in any order with `--keep`, `--detached` and `--nested` (#139), and the
/// first argument of the others. A second `--force` is exec's command, as a
/// repeated option is, and a usage error elsewhere; `home` takes it only after
/// `release`.
#[test]
fn issue133_force_is_an_option_of_every_command_the_owner_check_can_refuse() {
    let parse = |args: &[&str]| CliArgs::parse(args.iter().map(OsString::from));
    for tail in [
        &["exec", "make", "test"][..],
        &["exec", "--detached", "make"],
        &["e", "--keep", "--", "--force"],
        &["attach", "01234567"],
        &["a", "ABCDE-F0"],
        &["kill", "01234567"],
        &["list"],
        &["list", "--json"],
        &["l", "--json"],
        &["monitor"],
        &["m"],
        &["monitor", "pair", "buildbox:7222"],
        &["m", "l", "--json"],
        &["relay"],
        &["r", "--listen", "127.0.0.1:7222"],
    ] {
        let forced = [&[tail[0], "--force"][..], &tail[1..]].concat();
        let (command, force) = parse(&forced).unwrap().unforced();
        assert_eq!(command, parse(tail).unwrap(), "{forced:?}");
        assert!(force, "{forced:?}");
        assert!(!parse(tail).unwrap().unforced().1, "{tail:?}");
    }
    let (command, force) = parse(&["exec", "--force", "--force", "cmd"])
        .unwrap()
        .unforced();
    assert!(force);
    assert_eq!(
        command,
        CliArgs::Exec {
            start: Start::Ordinary,
            nested: NestedStart::Warned,
            annotations: Annotations::default(),
            command: CommandArgs {
                command: "--force".into(),
                args: vec!["cmd".into()],
            },
        }
    );
    // Among exec's options `--force` goes in any order, once, and combines
    // with `--keep`, `--detached` and `--nested`.
    let deliberate = |start| CliArgs::Exec {
        start,
        nested: NestedStart::Deliberate,
        annotations: Annotations::default(),
        command: CommandArgs {
            command: "cmd".into(),
            args: vec![],
        },
    };
    for (args, start) in [
        (&["exec", "--force", "--nested", "cmd"][..], Start::Ordinary),
        (&["e", "-n", "--force", "cmd"], Start::Ordinary),
        (&["exec", "--keep", "--force", "-n", "cmd"], Start::Kept),
        (
            &["e", "--nested", "--detached", "--force", "--", "cmd"],
            Start::Detached,
        ),
        (
            &["e", "--force", "--detached", "-n", "--keep", "cmd"],
            Start::Detached,
        ),
    ] {
        let (command, force) = parse(args).unwrap().unforced();
        assert!(force, "{args:?}");
        assert_eq!(command, deliberate(start), "{args:?}");
    }
    let (command, force) = parse(&["exec", "--nested", "--force", "--force"])
        .unwrap()
        .unforced();
    assert!(force);
    assert!(matches!(
        command,
        CliArgs::Exec {
            nested: NestedStart::Deliberate,
            ..
        }
    ));
    for bad in [
        &["list", "--force", "--force"][..],
        &["list", "--json", "--force"],
        &["monitor", "--force", "extra"],
        &["attach", "--force"],
        &["kill", "01234567", "--force"],
        &["home", "--force"],
        &["h", "--force", "release"],
        &["--force", "list"],
        &["--force"],
    ] {
        assert_eq!(parse(bad).unwrap_err().exit_code(), 2, "{bad:?}");
    }
}

/// #29: help and version flags parse only when given alone; `-h` is
/// `--help` and `-v` is `--version`.
#[test]
fn issue29_help_and_version_flags_take_no_arguments() {
    for (flag, expected) in [
        ("--help", CliArgs::Help(None)),
        ("-h", CliArgs::Help(None)),
        ("--version", CliArgs::Version),
        ("-v", CliArgs::Version),
    ] {
        assert_eq!(CliArgs::parse([OsString::from(flag)]).unwrap(), expected);
        assert!(CliArgs::parse([flag, "extra"].map(OsString::from)).is_err());
    }
    assert!(CliArgs::parse([OsString::from("-V")]).is_err());
}

#[test]
fn issue29_top_level_ignores_stray_depth_and_sets_session_vars_and_terminal_identity() {
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    let inherited = environment(&[
        ("CLIMON2_SESSION_DEPTH", "88"),
        ("TOKEN", "literal\n日本語"),
        ("CLIMON2_HOME", "unchanged"),
    ]);
    let env = SessionEnvironment::for_session(&id, &inherited, None).unwrap();
    assert_eq!(env.depth.get(), 1);
    assert_eq!(env.nested_warning, None);
    assert_eq!(value(&env, "CLIMON2_SESSION_ID"), id.as_str());
    assert_eq!(value(&env, "CLIMON2_SESSION_DEPTH"), "1");
    assert_eq!(value(&env, "CLIMON2_SESSION_INHERITED_DEPTH"), "1");
    assert_eq!(value(&env, "TERM"), "xterm-256color");
    assert_eq!(value(&env, "COLORTERM"), "truecolor");
    assert_eq!(value(&env, "TOKEN"), "literal\n日本語");
    assert_eq!(value(&env, "CLIMON2_HOME"), "unchanged");
    assert_eq!(inherited[0].1, "88");
}

/// Plan 1.17: the command's terminal identity replaces any inherited value and
/// neither the client startup envelope nor inherited starting annotations reach
/// the daemon or the command.
#[test]
fn projected_environment_replaces_term_and_colorterm_and_drops_startup_envelope() {
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    for (term, colorterm) in [("", ""), ("dumb", "24bit"), ("xterm-256color", "truecolor")] {
        let inherited = environment(&[
            ("TERM", term),
            ("A", "1"),
            ("COLORTERM", colorterm),
            (
                "CLIMON2_CLIENT_STARTUP",
                r#"{"schema":1,"operation":"kill"}"#,
            ),
            ("TERM", "second"),
            ("COLORTERM", "second"),
            ("CLIMON2_CLIENT_STARTUP", "second"),
            ("CLIMON2_SESSION_TERMINAL", "1:2:3"),
            // #600: another session's starting annotations.
            (
                "CLIMON2_SESSION_ANNOTATIONS",
                r#"{"name":"outer","color":null,"note":null}"#,
            ),
            ("TERM_PROGRAM", "kept"),
            ("Z", "2"),
        ]);
        let env = SessionEnvironment::for_session(&id, &inherited, None).unwrap();
        let keys: Vec<_> = env
            .values
            .iter()
            .map(|(key, _)| key.to_str().unwrap())
            .collect();
        assert_eq!(
            keys,
            [
                "A",
                "TERM_PROGRAM",
                "Z",
                "CLIMON2_SESSION_ID",
                "CLIMON2_SESSION_DEPTH",
                "CLIMON2_SESSION_INHERITED_DEPTH",
                "TERM",
                "COLORTERM"
            ],
            "{term:?}"
        );
        assert_eq!(value(&env, "TERM"), "xterm-256color");
        assert_eq!(value(&env, "COLORTERM"), "truecolor");
        assert_eq!(value(&env, "TERM_PROGRAM"), "kept");
    }
}

#[test]
fn issue29_a_nested_session_is_one_deeper_and_replaces_empty_term() {
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    let inherited = environment(&[
        ("CLIMON2_SESSION_ID", "outer"),
        ("CLIMON2_SESSION_DEPTH", "1"),
        ("TERM", ""),
    ]);
    let env = SessionEnvironment::for_session(&id, &inherited, Some(&enclosing(1))).unwrap();
    assert_eq!(env.depth.get(), 2);
    assert_eq!(value(&env, "CLIMON2_SESSION_DEPTH"), "2");
    assert_eq!(value(&env, "CLIMON2_SESSION_INHERITED_DEPTH"), "2");
    assert_eq!(value(&env, "TERM"), "xterm-256color");
    assert_eq!(
        env.nested_warning.as_deref(),
        Some("Starting climon2 session nested for the 1st time")
    );
}

/// #681: a session started outside every session is at depth 1 with no
/// warning, whatever its environment came through; only the inherited depth,
/// which the relay refuses by, still counts that.
#[test]
fn only_the_inherited_depth_counts_a_session_the_process_is_outside() {
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    for (depth, inherited_depth) in [("1", "2"), ("2", "3"), ("4294967295", "4294967295")] {
        let inherited = environment(&[
            ("CLIMON2_SESSION_ID", "outer"),
            ("CLIMON2_SESSION_DEPTH", depth),
        ]);
        let env = SessionEnvironment::for_session(&id, &inherited, None).unwrap();
        assert_eq!(env.depth.get(), 1);
        assert_eq!(env.nested_warning, None);
        assert_eq!(value(&env, "CLIMON2_SESSION_DEPTH"), "1");
        assert_eq!(
            value(&env, "CLIMON2_SESSION_INHERITED_DEPTH"),
            inherited_depth
        );
    }
}

#[test]
fn issue29_nested_ordinals_include_teens_centuries_and_explicit_depth_overflow() {
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    for (depth, ordinal) in [
        (1, "1st"),
        (2, "2nd"),
        (3, "3rd"),
        (4, "4th"),
        (11, "11th"),
        (12, "12th"),
        (13, "13th"),
        (21, "21st"),
        (22, "22nd"),
        (23, "23rd"),
        (111, "111th"),
        (112, "112th"),
        (113, "113th"),
        (4_294_967_294, "4294967294th"),
    ] {
        let env = SessionEnvironment::for_session(&id, &[], Some(&enclosing(depth))).unwrap();
        assert_eq!(env.depth.get(), depth + 1);
        assert_eq!(
            env.nested_warning.unwrap(),
            format!("Starting climon2 session nested for the {ordinal} time")
        );
    }
    assert_eq!(
        SessionEnvironment::for_session(&id, &[], Some(&enclosing(u32::MAX))).unwrap_err(),
        DepthOverflow
    );
    assert_eq!(ordinal(0), "0th");
    assert_eq!(ordinal(u32::MAX), "4294967295th");
}

/// #287: each command and its single-letter shortcut, as the spec lists them.
const SHORTCUTS: [(&str, &str); 9] = [
    ("exec", "e"),
    ("attach", "a"),
    ("kill", "k"),
    ("list", "l"),
    ("monitor", "m"),
    ("relay", "r"),
    ("home", "h"),
    ("config", "c"),
    ("plugin", "p"),
];

/// #287: every command's single-letter shortcut is a pure synonym: given any
/// arguments, valid or not, it parses exactly as the full name does.
#[test]
fn shortcuts_parse_exactly_as_their_full_commands() {
    let parse = |args: &[&str]| CliArgs::parse(args.iter().map(OsString::from));
    let tails: [&[&str]; 30] = [
        &[],
        &["--listen", "127.0.0.1:7222"],
        &["--listen", "localhost:7222"],
        &["cmd", "--flag", ""],
        &["--", "-cmd"],
        &["--detached"],
        &["--detached", "make", "test"],
        &["--detached", "--", "--detached"],
        &["--keep"],
        &["--keep", "make", "--keep"],
        &["--keep", "--detached", "--", ""],
        &["--unknown", "make"],
        &["-h", "make"],
        &["--json"],
        &["--json", "--json"],
        &["01234567"],
        &["ABCDE-F0"],
        &["01234567", "extra"],
        &["short"],
        &[""],
        &["--help"],
        &["extra"],
        &["release"],
        &["release", "extra"],
        &["release", "--force"],
        &["list"],
        &["--force"],
        &["--force", "--json"],
        &["--force", "01234567"],
        &["--force", "--detached", "make"],
    ];
    for (full, shortcut) in SHORTCUTS {
        let mut accepted = 0;
        for tail in tails {
            let long = [&[full][..], tail].concat();
            let short = [&[shortcut][..], tail].concat();
            assert_eq!(parse(&short), parse(&long), "{short:?}");
            accepted += usize::from(parse(&short).is_ok());
        }
        assert!(accepted > 0, "{shortcut} accepted nothing");
    }
}

/// #287: every command has exactly one single-letter shortcut, no two
/// commands share one, and no shortcut is another command's name. #499: `r`,
/// once reserved, is `relay`'s.
#[test]
fn every_command_has_its_own_single_letter_shortcut() {
    let commands: Vec<_> = cli::commands().collect();
    assert_eq!(commands, SHORTCUTS);
    let mut names: Vec<_> = commands
        .iter()
        .flat_map(|(full, shortcut)| [*full, *shortcut])
        .collect();
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(
        names.len(),
        count,
        "a shortcut or name is shared: {commands:?}"
    );
    for (full, shortcut) in &commands {
        assert_eq!(shortcut.chars().count(), 1, "{full}");
    }
    // Help names exactly these commands, each beside its shortcut, in order.
    let help = cli::help(None);
    let named: Vec<_> = help
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .filter_map(|line| line.split_once(", "))
        .filter(|(full, _)| !full.starts_with('-'))
        .map(|(full, rest)| (full, rest.split(' ').next().unwrap()))
        .collect();
    assert_eq!(named, SHORTCUTS, "{help}");
}

/// #139: `--nested`, or `-n`, starts a nested session deliberately. exec's
/// options come first, in any order, each at most once: a repeated one is
/// the command, and `--` still ends them.
#[test]
fn exec_nested_option_is_a_leading_option_beside_keep_and_detached() {
    let parse = |args: &[&str]| CliArgs::parse(args.iter().map(OsString::from));
    let exec = |start, nested, command: &str, args: &[&str]| CliArgs::Exec {
        start,
        nested,
        annotations: Annotations::default(),
        command: CommandArgs {
            command: command.into(),
            args: args.iter().map(OsString::from).collect(),
        },
    };
    let (ordinary, kept, detached) = (Start::Ordinary, Start::Kept, Start::Detached);
    let (deliberate, warned) = (NestedStart::Deliberate, NestedStart::Warned);
    for exec_name in ["exec", "e"] {
        for (tail, expected) in [
            (
                &["--nested", "cmd"][..],
                exec(ordinary, deliberate, "cmd", &[]),
            ),
            (
                &["-n", "cmd", "-n"],
                exec(ordinary, deliberate, "cmd", &["-n"]),
            ),
            (&["-n", "--keep", "cmd"], exec(kept, deliberate, "cmd", &[])),
            (
                &["--detached", "--nested", "--", "-n"],
                exec(detached, deliberate, "-n", &[]),
            ),
            (
                &["-n", "-n", "cmd"],
                exec(ordinary, deliberate, "-n", &["cmd"]),
            ),
            (
                &["--keep", "-n", "--keep", "cmd"],
                exec(kept, deliberate, "--keep", &["cmd"]),
            ),
            (&["--", "-n", "cmd"], exec(ordinary, warned, "-n", &["cmd"])),
            (
                &["cmd", "--nested"],
                exec(ordinary, warned, "cmd", &["--nested"]),
            ),
        ] {
            let args = [&[exec_name][..], tail].concat();
            assert_eq!(parse(&args).unwrap(), expected, "{args:?}");
        }
        for tail in [
            &["-n"][..],
            &["--nested", "--"],
            &["-n", "--detached"],
            &["-n", ""],
        ] {
            let args = [&[exec_name][..], tail].concat();
            assert_eq!(parse(&args).unwrap_err().exit_code(), 2, "{args:?}");
        }
    }
    assert!(
        cli::help(Some("e"))
            .contains("[-f] [-k] [-d] [-n] [-N <name>] [-c <color>] [-m <text>] [--] <command>")
    );
}

/// #139: only a warned nested start shows anything: the warning, and for a
/// session `exec` attaches to, whose client clears the screen, the prompt as
/// well (#423: a kept one too, unless it starts detached).
#[test]
fn only_a_warned_nested_start_warns_and_only_one_that_attaches_asks() {
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    let top = SessionEnvironment::for_session(&id, &[], None).unwrap();
    let nested = SessionEnvironment::for_session(&id, &[], Some(&enclosing(2))).unwrap();
    let warning = "Starting climon2 session nested for the 2nd time";
    for start in [Start::Ordinary, Start::Kept, Start::Detached] {
        for nesting in [NestedStart::Warned, NestedStart::Deliberate] {
            assert_eq!(top.notice(start, nesting), Notice::Quiet);
        }
        assert_eq!(nested.notice(start, NestedStart::Deliberate), Notice::Quiet);
    }
    for start in [Start::Ordinary, Start::Kept] {
        assert_eq!(
            nested.notice(start, NestedStart::Warned),
            Notice::Ask(warning),
            "{start:?}"
        );
    }
    assert_eq!(
        nested.notice(Start::Detached, NestedStart::Warned),
        Notice::Warn(warning)
    );
    assert_eq!(PROMPT, "Press Enter to start it, or Ctrl+C to cancel.");
}

/// The input a prompt is given, one item per read, and how many it took
/// before it answered.
fn answer(inputs: Vec<std::io::Result<Input>>) -> (std::io::Result<Answer>, usize) {
    let mut inputs = inputs.into_iter();
    let mut taken = 0;
    let answer = Answer::read(|| {
        taken += 1;
        inputs.next().expect("read past the end")
    });
    (answer, taken)
}

/// #139: the prompt's answer is the first Enter (CR or LF) or Ctrl+C typed,
/// whatever keys come before it, and nothing after it is taken; a terminal
/// gone and an ending answer it too. An interrupted read is tried again;
/// any other failure is the prompt's. Enter starts the session; Ctrl+C exits
/// 130, as for Ctrl+C in a client, a terminal gone 129, and an ending with
/// its own status.
#[test]
fn the_prompt_answers_on_the_first_enter_or_ctrl_c_and_maps_to_exit_statuses() {
    let keys = |bytes: &[u8]| -> Vec<std::io::Result<Input>> {
        bytes.iter().map(|byte| Ok(Input::Key(*byte))).collect()
    };
    for (bytes, expected, taken) in [
        (&b"\r"[..], Answer::Start, 1),
        (b"\n", Answer::Start, 1),
        (b"\x03", Answer::Cancel, 1),
        (b"a\x1b[Aq\x04\r\x03after", Answer::Start, 7),
        (b"xy\x03\rafter", Answer::Cancel, 3),
    ] {
        let (answer, used) = answer(keys(bytes));
        assert_eq!((answer.unwrap(), used), (expected, taken), "{bytes:?}");
    }
    let interrupted = || Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
    for (inputs, expected, taken) in [
        (vec![Ok(Input::Gone)], Answer::Gone, 1),
        (vec![Ok(Input::Key(b'x')), Ok(Input::Gone)], Answer::Gone, 2),
        (vec![Ok(Input::Ended(143))], Answer::Ended(143), 1),
        (
            vec![interrupted(), interrupted(), Ok(Input::Key(b'\r'))],
            Answer::Start,
            3,
        ),
    ] {
        let (answer, used) = answer(inputs);
        assert_eq!((answer.unwrap(), used), (expected, taken));
    }
    let (failed, used) = answer(vec![Err(std::io::Error::other("broken"))]);
    assert_eq!(
        (failed.unwrap_err().to_string(), used),
        ("broken".into(), 1)
    );
    assert_eq!(Answer::Start.status(), None);
    assert_eq!(Answer::Cancel.status(), Some(130));
    assert_eq!(Answer::Gone.status(), Some(129));
    assert_eq!(Answer::Ended(131).status(), Some(131));
    // An ending recorded by the time the prompt is done wins, even over Enter.
    for answer in [
        Answer::Start,
        Answer::Cancel,
        Answer::Gone,
        Answer::Ended(1),
    ] {
        assert_eq!(answer.or_ended(Some(143)), Answer::Ended(143));
        assert_eq!(answer.or_ended(None), answer);
    }
}
