//! #852 (spec #845; the library's seam "Matching and the drawer search
//! string"): the scored ordered-subsequence matcher and the command
//! palette's order, through the library's own interface
//! (docs/for-humans/behaviour/monitor/keys.md, "Command palette").

use climon2_monitor::{
    command::{Command, Ranked, ranked},
    search::matched,
};

fn command(id: &str) -> Command {
    Command::by_id(id).unwrap_or_else(|| panic!("{id}"))
}

fn ids(ranked: &[Ranked]) -> Vec<&'static str> {
    ranked.iter().map(|each| each.command.id()).collect()
}

/// KEY-07 (Library): a query matches when its letters occur in the text in
/// order, ignoring case, and the match gives the letters it used; spaces
/// count; an empty query matches everything with no letters.
#[test]
fn key_07_the_matcher_finds_the_query_in_order_ignoring_case() {
    let found = matched("dkm", "Direct keys mode").expect("in order");
    assert_eq!(found.letters, [0, 7, 12]);
    assert_eq!(
        matched("DKM", "direct keys mode").unwrap().letters,
        [0, 7, 12]
    );
    assert!(matched("mkd", "Direct keys mode").is_none(), "out of order");
    assert!(matched("x", "Direct keys mode").is_none());
    assert!(matched("t k", "Direct keys mode").is_some(), "spaces count");
    assert!(matched("tk", "Directkeys").is_some());
    assert!(matched("t  k", "Direct keys mode").is_none());
    let empty = matched("", "Anything").expect("everything");
    assert!(empty.letters.is_empty());
}

/// KEY-07 (Library): a closer match scores higher: consecutive letters and
/// a word's start beat scattered ones.
#[test]
fn key_07_a_closer_match_scores_higher() {
    let close = matched("exit", "Exit the monitor").unwrap();
    let scattered = matched("exit", "Next session item").unwrap();
    assert!(close.score > scattered.score, "{close:?} {scattered:?}");
}

/// KEY-07 (Library): with a query, the palette lists only the matching
/// commands, best score first, ties keeping the table order, each with its
/// matched letters.
#[test]
fn key_07_matches_sort_by_score_with_ties_in_table_order() {
    let all: Vec<Command> = Command::all().collect();
    let found = ranked("session", &all, &[]);
    let names: Vec<&str> = found.iter().map(|each| each.command.name()).collect();
    assert!(names.iter().all(|name| matched("session", name).is_some()));
    assert_eq!(
        found.len(),
        all.iter()
            .filter(|each| matched("session", each.name()).is_some())
            .count()
    );
    let scores: Vec<i64> = found
        .iter()
        .map(|each| matched("session", each.command.name()).unwrap().score)
        .collect();
    assert!(
        scores.windows(2).all(|pair| pair[0] >= pair[1]),
        "{scores:?}"
    );
    for pair in found.windows(2) {
        let [first, second] = pair else {
            unreachable!()
        };
        let tied = scores[found.iter().position(|each| each == first).unwrap()]
            == scores[found.iter().position(|each| each == second).unwrap()];
        let order = |each: &Ranked| all.iter().position(|command| *command == each.command);
        assert!(
            !tied || order(first) < order(second),
            "{}",
            first.command.id()
        );
    }
    let exit = ranked("exit", &all, &[]);
    assert_eq!(exit[0].command.id(), "exit");
    assert_eq!(exit[0].letters, [0, 1, 2, 3]);
    assert!(ranked("zzzz", &all, &[]).is_empty());
    let modes = ranked("keys mode", &all, &[]);
    assert_eq!(ids(&modes), ["mode.direct", "mode.prefixed"]);
}

/// KEY-07 (Library): with an empty query, the commands run come first, the
/// most recent first, then the rest in table order, each once; a recent
/// command not offered is not listed.
#[test]
fn key_07_an_empty_query_lists_recent_commands_first() {
    let all: Vec<Command> = Command::all().collect();
    assert_eq!(
        ids(&ranked("", &all, &[])),
        all.iter().map(|c| c.id()).collect::<Vec<_>>()
    );
    let offered: Vec<Command> = all
        .iter()
        .copied()
        .filter(|each| each.id() != "bell.toggle")
        .collect();
    let recent = [
        command("exit"),
        command("mode.direct"),
        command("bell.toggle"),
    ];
    let listed = ranked("", &offered, &recent);
    assert_eq!(listed.len(), offered.len());
    assert_eq!(ids(&listed[..2]), ["exit", "mode.direct"]);
    assert_eq!(listed[2].command, offered[0]);
    assert!(listed.iter().all(|each| each.letters.is_empty()));
    let rest: Vec<Command> = listed[2..].iter().map(|each| each.command).collect();
    let expected: Vec<Command> = offered
        .iter()
        .copied()
        .filter(|each| !recent.contains(each))
        .collect();
    assert_eq!(rest, expected);
}
