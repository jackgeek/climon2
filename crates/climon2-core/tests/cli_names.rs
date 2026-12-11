//! Commands and verbs by name: any unique prefix of a name is that name, so
//! its first letter always is.
use climon2_core::{
    cli::{self, CliArgs, Problem, names},
    monitor::{Link, MonitorArgs, Verb},
};
use std::ffi::OsString;

fn parse(args: &[&str]) -> Result<CliArgs, cli::Usage> {
    CliArgs::parse(args.iter().map(OsString::from))
}

/// Every prefix of `name`, from its first letter to the whole of it.
fn prefixes(name: &str) -> impl Iterator<Item = &str> {
    (1..=name.len()).map(move |end| &name[..end])
}

/// The first letter is unique among commands, and among each command's
/// verbs, so the one-letter form always names exactly one.
#[test]
fn first_letters_are_unique_among_commands_and_among_each_commands_verbs() {
    let first = |name: &str| name.chars().next().unwrap();
    let mut letters: Vec<_> = cli::subcommands()
        .iter()
        .map(|command| first(command.syntax.name))
        .collect();
    let count = letters.len();
    letters.sort_unstable();
    letters.dedup();
    assert_eq!(letters.len(), count, "two commands share a first letter");
    for command in cli::subcommands() {
        let mut letters: Vec<_> = command
            .verbs()
            .iter()
            .map(|verb| first(verb.name))
            .collect();
        let count = letters.len();
        letters.sort_unstable();
        letters.dedup();
        assert_eq!(
            letters.len(),
            count,
            "two verbs of {} share a first letter",
            command.syntax.name
        );
    }
}

/// Every prefix of a command's name parses as the name does: `c2 m`, `c2 mon`
/// and `c2 monitor` all start the monitor, and `c2 e` is exec.
#[test]
fn every_prefix_of_a_command_parses_as_its_name() {
    let tails: [&[&str]; 4] = [&[], &["--json"], &["true"], &["550e8400"]];
    for command in cli::subcommands() {
        let name = command.syntax.name;
        for tail in tails {
            let full = parse(&[&[name][..], tail].concat());
            for prefix in prefixes(name) {
                let short = parse(&[&[prefix][..], tail].concat());
                assert_eq!(short, full, "{prefix} {tail:?}");
            }
        }
    }
    assert_eq!(parse(&["m"]), parse(&["monitor"]));
    assert_eq!(parse(&["mon"]), parse(&["monitor"]));
    assert!(matches!(parse(&["e", "true"]), Ok(CliArgs::Exec { .. })));
}

/// Help for a command takes any prefix of its name too.
#[test]
fn help_takes_a_prefix_of_a_command() {
    assert_eq!(parse(&["-h", "rel"]).unwrap(), CliArgs::Help(Some("relay")));
    assert_eq!(
        parse(&["--help", "e"]).unwrap(),
        CliArgs::Help(Some("exec"))
    );
}

/// `x` is not exec any more, and a prefix of no name, a longer word or an
/// empty argument is an unknown command.
#[test]
fn a_word_no_command_starts_with_is_an_unknown_command() {
    for word in ["x", "monitors", "mx", "", "EXEC"] {
        let problem = parse(&[word]).unwrap_err().problem;
        assert_eq!(
            problem,
            Problem::UnknownCommand(word.to_owned()),
            "{word:?}"
        );
    }
}

/// Monitor's verbs and home's `release` take any prefix too.
#[test]
fn every_prefix_of_a_verb_parses_as_its_name() {
    let disconnect = Ok(CliArgs::Monitor(MonitorArgs::Link(Link::Named {
        relay: "yak".to_owned(),
        verb: Verb::Disconnect,
    })));
    for prefix in prefixes("disconnect") {
        assert_eq!(parse(&["m", prefix, "yak"]), disconnect, "{prefix}");
    }
    assert_eq!(parse(&["mon", "disc", "yak"]), disconnect);
    for prefix in prefixes("release") {
        assert_eq!(
            parse(&["h", prefix, "-f"]).unwrap(),
            CliArgs::HomeRelease { force: true },
            "{prefix}"
        );
    }
    for wrong in [
        &["m", "x", "yak"][..],
        &["m", "", "yak"],
        &["h", "releases"],
    ] {
        assert_eq!(
            parse(wrong).unwrap_err().problem,
            Problem::Wrong,
            "{wrong:?}"
        );
    }
}

/// The matching itself: an exact name wins, a unique prefix is its name, a
/// prefix of two is ambiguous, and nothing is a prefix of nothing.
#[test]
fn matching_a_word_to_names() {
    let names = ["start", "stop", "status", "st"];
    let find = |word| names::matching(word, names.iter().copied());
    assert_eq!(
        find("sta"),
        Err(names::Miss::Ambiguous(vec!["start", "status"]))
    );
    assert_eq!(find("st"), Ok("st"));
    assert_eq!(find("sto"), Ok("stop"));
    assert_eq!(find("statu"), Ok("status"));
    assert_eq!(find("x"), Err(names::Miss::None));
    assert_eq!(find(""), Err(names::Miss::None));
    assert_eq!(find("stops"), Err(names::Miss::None));
}

/// An ambiguous command names what it could be.
#[test]
fn an_ambiguous_command_says_what_it_could_be() {
    let usage = cli::Usage::ambiguous("s", vec!["start", "stop"]);
    assert_eq!(
        usage.to_string(),
        "ambiguous command 's': could be start, stop"
    );
    assert_eq!(usage.exit_code(), 2);
}

/// Help shows each command beside its one-letter form, derived from its
/// name: `exec, e`, and `release, r` among home's verbs.
#[test]
fn help_shows_the_one_letter_form_beside_each_name() {
    let overview = cli::help(None);
    for command in cli::subcommands() {
        let name = command.syntax.name;
        let letter = &name[..1];
        assert!(
            overview.contains(&format!("  {name}, {letter} ")),
            "{overview}"
        );
    }
    assert!(overview.contains("  exec, e "), "{overview}");
    assert!(cli::help(Some("home")).contains("  release, r "));
}
