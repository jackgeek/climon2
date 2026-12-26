//! The command palette's order (#852; docs/for-humans/behaviour/monitor/keys.md,
//! "Command palette"): with a query, the commands whose names it matches,
//! best score first, ties keeping the table order; with none, the commands
//! run this run, the most recent first, then the rest in table order. The
//! recent list is the consumer's, which never saves it. The key bindings
//! screen's search keeps that order within each group (#1501).
use super::Command;
use crate::search::matched;

/// One palette entry: its command and the letters of its name the query
/// matched, by character index.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Ranked {
    pub command: Command,
    pub letters: Vec<usize>,
}

/// The palette's entries among `offered`, in table order, for `query`, with
/// `recent` the commands run, the most recent first.
pub fn ranked(query: &str, offered: &[Command], recent: &[Command]) -> Vec<Ranked> {
    if query.is_empty() {
        return unqueried(offered, recent);
    }
    let mut found: Vec<(i64, Ranked)> = offered
        .iter()
        .filter_map(|command| {
            let found = matched(query, command.name())?;
            let letters = found.letters;
            let command = *command;
            Some((found.score, Ranked { command, letters }))
        })
        .collect();
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    found.into_iter().map(|(_, ranked)| ranked).collect()
}

/// The key bindings screen's list of `offered`, in table order, for `query`
/// (keys.md, "Key bindings screen"): the groups in their order, and within
/// each the palette's order, the best match first.
pub fn grouped(query: &str, offered: &[Command]) -> Vec<Ranked> {
    let mut found = ranked(query, offered, &[]);
    found.sort_by_key(|entry| entry.command.group());
    found
}

/// With no query: the offered commands in `recent` in its order, then the
/// rest in table order.
fn unqueried(offered: &[Command], recent: &[Command]) -> Vec<Ranked> {
    let first = recent.iter().filter(|command| offered.contains(command));
    let rest = offered.iter().filter(|command| !recent.contains(command));
    first
        .chain(rest)
        .map(|command| Ranked {
            command: *command,
            letters: Vec::new(),
        })
        .collect()
}
