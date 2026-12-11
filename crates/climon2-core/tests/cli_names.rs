//! Commands and verbs by name: each is its full name or its explicit
//! shortcut, never a prefix of its name, so adding a command or verb can
//! never change what an existing word means.
use climon2_core::cli::{self, CliArgs, Problem, Syntax};
use std::ffi::OsString;

fn parse(args: &[&str]) -> Result<CliArgs, cli::Usage> {
    CliArgs::parse(args.iter().map(OsString::from))
}

/// Within `level`, no two shortcuts are the same, and no shortcut is
/// another's full name. A shortcut need not be its name's first letter.
fn assert_distinct(level: &str, syntaxes: &[&Syntax]) {
    let shortcuts: Vec<_> = syntaxes
        .iter()
        .map(|syntax| syntax.shortcut)
        .filter(|shortcut| !shortcut.is_empty())
        .collect();
    for (index, shortcut) in shortcuts.iter().enumerate() {
        assert!(
            !shortcuts[..index].contains(shortcut),
            "{level}: shortcut {shortcut} is used twice"
        );
        for syntax in syntaxes {
            assert_ne!(syntax.name, *shortcut, "{level}: {shortcut} is a name too");
        }
    }
}

/// Shortcuts are unique among the commands, and among each command's verbs,
/// and none is another name at its level.
#[test]
fn shortcuts_are_distinct_among_commands_and_among_each_commands_verbs() {
    let commands: Vec<_> = cli::subcommands()
        .iter()
        .map(|command| &command.syntax)
        .collect();
    assert_distinct("commands", &commands);
    for command in cli::subcommands() {
        assert_distinct(command.syntax.name, &command.verbs());
    }
}

/// exec's shortcut is `e`; `x` is no command any more.
#[test]
fn exec_is_e_and_x_is_no_command() {
    assert_eq!(parse(&["e", "true"]), parse(&["exec", "true"]));
    assert!(matches!(parse(&["e", "true"]), Ok(CliArgs::Exec { .. })));
    assert_eq!(
        parse(&["x", "true"]).unwrap_err().problem,
        Problem::UnknownCommand("x".to_owned())
    );
}

/// A prefix of a name that is not its shortcut names nothing, for commands
/// and for verbs alike.
#[test]
fn a_prefix_that_is_no_shortcut_names_nothing() {
    for word in ["mon", "ex", "rel", "monitors"] {
        assert_eq!(
            parse(&[word]).unwrap_err().problem,
            Problem::UnknownCommand(word.to_owned()),
            "{word}"
        );
    }
    for wrong in [&["m", "disc", "yak"][..], &["h", "rel"], &["h", "r"]] {
        assert_eq!(
            parse(wrong).unwrap_err().problem,
            Problem::Wrong,
            "{wrong:?}"
        );
    }
}
