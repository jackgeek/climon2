//! Short flags, clusters, per-command help and usage problems, driven from
//! the command table so a command or flag added there is covered here too.
use climon2_core::{
    cli::{self, CliArgs, CommandArgs, Problem, flags},
    config::view::{Form, Shown},
    failure::Failure,
    lifetime::Start,
    session::NestedStart,
};
use std::ffi::OsString;

fn parse(args: &[&str]) -> Result<CliArgs, cli::Usage> {
    CliArgs::parse(args.iter().map(OsString::from))
}

fn exec(start: Start, nested: NestedStart, command: &str, args: &[&str]) -> CliArgs {
    CliArgs::Exec {
        start,
        nested,
        command: CommandArgs {
            command: command.into(),
            args: args.iter().map(OsString::from).collect(),
        },
    }
}

/// What goes before and after `flag` for `command` to accept it: a verb
/// that takes it, then its value and the operand the command needs.
fn around(command: &str, flag: &flags::Flag) -> (&'static [&'static str], &'static [&'static str]) {
    match (command, flag.long) {
        (_, "--help") => (&[], &[]),
        ("home", _) => (&["release"], &[]),
        ("exec", _) => (&[], &["cmd"]),
        ("attach" | "kill", _) => (&[], &["01234567"]),
        ("monitor", "--json") => (&["list"], &[]),
        ("monitor", "--name") => (&["pair"], &["box", "relay"]),
        ("monitor", "--address") => (&["edit"], &["box:1", "relay"]),
        ("relay", "--listen") => (&[], &["127.0.0.1:7222"]),
        _ => (&[], &[]),
    }
}

/// Every flag of every command means the same under either form, and the
/// command accepts it.
#[test]
fn every_short_flag_is_its_long_flag() {
    for command in cli::subcommands() {
        let name = command.syntax.name;
        for flag in command.options() {
            let short = format!("-{}", flag.short);
            let (before, after) = around(name, &flag);
            let long_args = [&[name][..], before, &[flag.long], after].concat();
            let short_args = [&[name][..], before, &[short.as_str()], after].concat();
            let long = parse(&long_args);
            assert!(long.is_ok(), "{long_args:?}: {long:?}");
            assert_eq!(parse(&short_args), long, "{short_args:?}");
        }
    }
}

/// No two of one command's flags share a short letter or a long form, so a
/// short flag always means one thing in its command.
#[test]
fn a_commands_flags_are_each_written_one_way() {
    for command in cli::subcommands() {
        let options = command.options();
        for (index, flag) in options.iter().enumerate() {
            for other in &options[..index] {
                assert_ne!(flag.short, other.short, "{}", command.syntax.name);
                assert_ne!(flag.long, other.long, "{}", command.syntax.name);
            }
        }
    }
}

/// Short flags cluster: `-kd` is `-k -d`, and a flag that takes a value may
/// end a cluster, its value the next argument, but not stand inside one.
#[test]
fn short_flags_cluster() {
    let (deliberate, warned) = (NestedStart::Deliberate, NestedStart::Warned);
    assert_eq!(
        parse(&["e", "-kd", "cmd"]).unwrap(),
        exec(Start::Detached, warned, "cmd", &[])
    );
    assert_eq!(
        parse(&["e", "-kn", "cmd", "-d"]).unwrap(),
        exec(Start::Kept, deliberate, "cmd", &["-d"])
    );
    assert_eq!(
        parse(&["e", "-fk", "cmd"]),
        parse(&["e", "--force", "--keep", "cmd"])
    );
    assert_eq!(
        parse(&["r", "-fl", "1.2.3.4:5"]).unwrap(),
        parse(&["relay", "--force", "--listen", "1.2.3.4:5"]).unwrap()
    );
    assert_eq!(
        parse(&["r", "-lf", "1.2.3.4:5"]).unwrap_err().problem,
        Problem::MissingValue(flags::LISTEN)
    );
    assert_eq!(
        parse(&["r", "-l"]).unwrap_err().problem,
        Problem::MissingValue(flags::LISTEN)
    );
    assert_eq!(
        parse(&["l", "-jz"]).unwrap_err().problem,
        Problem::UnknownFlag("-z".to_owned())
    );
}

/// exec's options come first, each once: a repeated one, in either form or
/// inside a cluster, is the command, as `--` would make it.
#[test]
fn a_repeated_exec_option_is_the_command_in_any_form() {
    let (deliberate, warned) = (NestedStart::Deliberate, NestedStart::Warned);
    for (args, expected) in [
        (
            &["e", "-n", "-n", "cmd"][..],
            exec(Start::Ordinary, deliberate, "-n", &["cmd"]),
        ),
        (
            &["e", "-k", "-kd", "cmd"],
            exec(Start::Kept, warned, "-kd", &["cmd"]),
        ),
        (
            &["e", "-nn", "cmd"],
            exec(Start::Ordinary, warned, "-nn", &["cmd"]),
        ),
        (&["e", "--keep", "-k"], exec(Start::Kept, warned, "-k", &[])),
    ] {
        assert_eq!(parse(args).unwrap(), expected, "{args:?}");
    }
}

/// `-h` or `--help` alone after a command is that command's help, under its
/// name or its shortcut; with anything else it is an unknown option.
#[test]
fn help_after_a_command_alone_is_its_help() {
    for command in cli::subcommands() {
        let syntax = command.syntax;
        for name in [syntax.name, syntax.shortcut] {
            for flag in ["-h", "--help"] {
                assert_eq!(
                    parse(&[name, flag]).unwrap(),
                    CliArgs::Help(Some(syntax.name)),
                    "{name} {flag}"
                );
                let with_more = parse(&[name, flag, "more"]).unwrap_err();
                assert_eq!(with_more.command(), Some(syntax.name), "{name} {flag}");
                assert_eq!(
                    with_more.problem,
                    Problem::UnknownFlag(flag.to_owned()),
                    "{name} {flag}"
                );
            }
        }
    }
}

/// `c2 -h <command>` or `c2 --help <command>`, by its name or shortcut, is
/// that command's help, as `c2 <command> -h` is.
#[test]
fn help_before_a_command_is_its_help() {
    for command in cli::subcommands() {
        let syntax = command.syntax;
        for name in [syntax.name, syntax.shortcut] {
            for flag in ["-h", "--help"] {
                assert_eq!(parse(&[flag, name]), parse(&[name, flag]), "{flag} {name}");
            }
        }
    }
    assert!(cli::help(None).ends_with("Run 'c2 -h <command>' for a command's options."));
}

/// The overview names every command with its summary and synopsis; each
/// command's help shows its usage, its verbs and every flag it takes, with
/// both forms and what it does.
#[test]
fn help_shows_every_command_verb_and_flag() {
    let overview = cli::help(None);
    for command in cli::subcommands() {
        let syntax = command.syntax;
        for text in [syntax.names(), syntax.summary.to_owned(), syntax.synopsis()] {
            assert!(overview.contains(&text), "{text}\n{overview}");
        }
        let help = cli::help(Some(syntax.name));
        let usage = format!("usage: c2 {} {}\n", syntax.name, syntax.synopsis());
        assert!(help.starts_with(&usage), "{help}");
        for verb in command.verbs() {
            for text in [verb.names(), verb.summary.to_owned(), verb.synopsis()] {
                assert!(help.contains(&text), "{text}\n{help}");
            }
        }
        for flag in command.options() {
            assert!(help.contains(&flag.both()), "{}\n{help}", flag.long);
            assert!(help.contains(flag.help), "{}\n{help}", flag.long);
        }
    }
    for flag in [flags::HELP, flags::VERSION] {
        assert!(overview.contains(&flag.both()), "{overview}");
    }
}

/// A usage error says what was wrong and for which command; its hint is
/// that command's usage, or c2's, and where to read more.
#[test]
fn a_usage_error_names_its_problem_and_command() {
    for (args, problem, command) in [
        (&[][..], Problem::NoCommand, None),
        (&["frob"], Problem::UnknownCommand("frob".to_owned()), None),
        (&["-V"], Problem::UnknownFlag("-V".to_owned()), None),
        (
            &["--help", "frob"],
            Problem::UnknownCommand("frob".to_owned()),
            None,
        ),
        (&["-h", "e", "cmd"], Problem::Wrong, Some("exec")),
        (&["-v", "e"], Problem::UnknownFlag("-v".to_owned()), None),
        (
            &["e", "-h", "true"],
            Problem::UnknownFlag("-h".to_owned()),
            Some("exec"),
        ),
        (
            &["e", "-kh", "true"],
            Problem::UnknownFlag("-h".to_owned()),
            Some("exec"),
        ),
        (
            &["relay", "-h", "-l", "1.2.3.4:5"],
            Problem::UnknownFlag("-h".to_owned()),
            Some("relay"),
        ),
        (
            &["r", "-l", "1.2.3.4:5", "--help"],
            Problem::UnknownFlag("--help".to_owned()),
            Some("relay"),
        ),
        (
            &["m", "-z"],
            Problem::UnknownFlag("-z".to_owned()),
            Some("monitor"),
        ),
        (
            &["m", "--zap"],
            Problem::UnknownFlag("--zap".to_owned()),
            Some("monitor"),
        ),
        (&["k"], Problem::Wrong, Some("kill")),
    ] {
        let usage = parse(args).unwrap_err();
        assert_eq!(usage.problem, problem, "{args:?}");
        assert_eq!(usage.command(), command, "{args:?}");
        assert_eq!(usage.exit_code(), 2, "{args:?}");
    }
    let hint = Failure::from(parse(&["r", "-z"]).unwrap_err()).to_string();
    assert!(
        hint.contains("usage: c2 relay [-f] [-l <ip>:<port>]"),
        "{hint}"
    );
    assert!(hint.contains("Run 'c2 relay --help' for more."), "{hint}");
}

/// A selector may start with `-`: what is not wholly attach's or kill's
/// flags is the selector.
#[test]
fn a_selector_starting_with_a_dash_is_no_flag() {
    for name in ["a", "k"] {
        assert!(parse(&[name, "-AB-"]).is_ok(), "{name}");
        assert_eq!(
            parse(&[name, "-f", "-AB-"]),
            parse(&[name, "--force", "-AB-"])
        );
    }
}

/// `config` (#1055) takes `--defaults` or `--changed`, never both, `--json`
/// (#1056), and at most one path, in any order.
#[test]
fn config_takes_one_view_and_at_most_one_path() {
    let written = |form| {
        move |shown, path: Option<&str>| CliArgs::Config {
            shown,
            path: path.map(str::to_owned),
            form,
        }
    };
    let (config, json) = (written(Form::Text), written(Form::Json));
    assert_eq!(parse(&["config", "--json"]), Ok(json(Shown::Every, None)));
    assert_eq!(
        parse(&["c", "-c", "tui", "-j"]),
        Ok(json(Shown::Changed, Some("tui")))
    );
    assert_eq!(parse(&["config"]), Ok(config(Shown::Every, None)));
    assert_eq!(
        parse(&["c", "tui.theme"]),
        Ok(config(Shown::Every, Some("tui.theme")))
    );
    assert_eq!(
        parse(&["config", "-d", "tui"]),
        Ok(config(Shown::Defaults, Some("tui")))
    );
    assert_eq!(
        parse(&["config", "tui", "--changed"]),
        Ok(config(Shown::Changed, Some("tui")))
    );
    for args in [
        &["config", "-d", "-c"][..],
        &["config", "--changed", "--defaults", "tui"],
        &["config", "tui", "client"],
    ] {
        assert_eq!(parse(args).unwrap_err().problem, Problem::Wrong, "{args:?}");
    }
}

/// `config set` takes a path and a value and `config unset` a path
/// (#1058): exactly those words, and no flag.
#[test]
fn config_set_and_unset_take_exactly_their_words() {
    use climon2_core::config::edit::Change;
    let change = |path: &str, change| CliArgs::ConfigChange {
        path: path.to_owned(),
        change,
    };
    assert_eq!(
        parse(&["config", "set", "scrollback.max_rows", "5"]),
        Ok(change("scrollback.max_rows", Change::Set("5".to_owned())))
    );
    assert_eq!(
        parse(&["c", "unset", "tui.color"]),
        Ok(change("tui.color", Change::Unset))
    );
    // Only the first word is a verb.
    assert_eq!(
        parse(&["config", "unset", "set"]),
        Ok(change("set", Change::Unset))
    );
    for args in [
        &["config", "set"][..],
        &["config", "set", "tui.color"],
        &["config", "set", "tui.color", "auto", "never"],
        &["config", "unset"],
        &["config", "unset", "tui.color", "auto"],
        &["config", "set", "-d", "tui.color"],
        &["config", "set", "tui.color", "--changed"],
        &["config", "unset", "--defaults"],
        &["config", "tui.color", "set"],
        &["config", "--defaults", "unset", "tui.color"],
    ] {
        assert_eq!(parse(args).unwrap_err().problem, Problem::Wrong, "{args:?}");
    }
}
