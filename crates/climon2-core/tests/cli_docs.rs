//! The commands guide documents every command, verb and flag the parser
//! takes, in rows generated from the command table: a command or flag added
//! to the table fails here until the guide shows it.
use climon2_core::cli::{self, Syntax, flags};

const GUIDE: &str = include_str!("../../../docs/for-humans/guide/commands.md");

/// The guide's row for a command or verb: its name, shortcut and synopsis,
/// a `|` in it escaped for the table.
fn command_row(path: &str, syntax: &Syntax) -> String {
    let shortcut = match syntax.shortcut {
        "" => "none".to_owned(),
        shortcut => format!("`{shortcut}`"),
    };
    let synopsis = syntax.synopsis().replace('|', "\\|");
    format!("| `{path}` | {shortcut} | `{synopsis}` |")
}

/// The guide's row for one flag of a command or verb, a `|` in its value
/// escaped for the table.
fn flag_row(path: &str, flag: &flags::Flag) -> String {
    let both = flag.both().replace('|', "\\|");
    format!("| `{path}` | `{both}` | {} |", flag.description())
}

fn expected_rows() -> Vec<String> {
    let mut rows = Vec::new();
    for command in cli::subcommands() {
        let name = command.syntax.name;
        rows.push(command_row(name, &command.syntax));
        for verb in command.verbs() {
            rows.push(command_row(&format!("{name} {}", verb.name), verb));
        }
    }
    for command in cli::subcommands() {
        let name = command.syntax.name;
        for flag in command.syntax.flags {
            rows.push(flag_row(name, flag));
        }
        for verb in command.verbs() {
            for flag in verb.flags {
                rows.push(flag_row(&format!("{name} {}", verb.name), flag));
            }
        }
    }
    rows
}

#[test]
fn the_commands_guide_shows_every_command_verb_and_flag() {
    let missing: Vec<_> = expected_rows()
        .into_iter()
        .filter(|row| !GUIDE.lines().any(|line| line == row))
        .collect();
    assert!(
        missing.is_empty(),
        "docs/for-humans/guide/commands.md lacks these rows:\n{}",
        missing.join("\n")
    );
}
