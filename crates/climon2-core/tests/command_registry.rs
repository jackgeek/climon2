//! The command ID registry (#975) held to its own past: an ID a release
//! gave a command is in users' saved key bindings files, so it stays in the
//! registry, live or retired, for good.
//!
//! That the monitor's commands and the keyboard documentation have exactly
//! the live IDs is proven in the monitor library's `keys.rs`.
use climon2_core::commands::{Retired, ids, retired};
use std::collections::BTreeSet;

/// The ID of every command ever added
/// (docs/adr/0022-config-toml-compatibility.md).
///
/// Adding a command adds a line. A line is never changed or removed: a
/// command's ID never changes and is never given to another command, so one
/// that climon2 no longer has is retired in the registry and keeps its line.
/// Names and default keys are not listed: they may change.
const EVER_ADDED: [&str; 35] = [
    "palette",
    "mode.direct",
    "mode.prefixed",
    "sessions.focus",
    "sessions.large",
    "sessions.collapse",
    "sessions.next",
    "sessions.previous",
    "attention.jump",
    "clipboard.copy",
    "selection.copy",
    "session.snapshot",
    "session.take_control",
    "session.delete",
    "session.annotations",
    "session.rename",
    "session.colour",
    "session.note",
    "session.revert_field",
    "session.send_prefix",
    "session.send_key",
    "drawers.toggle",
    "focus.next",
    "focus.previous",
    "chrome.toggle",
    "bell.toggle",
    "keys.list",
    "links.open",
    "links.pair",
    "links.edit",
    "links.disconnect",
    "links.reconnect",
    "links.answer",
    "links.forget",
    "exit",
];

/// How the registry's `live` and `gone` commands break the past's rules.
fn faults(live: &[&str], gone: &[Retired]) -> Vec<String> {
    let now = live.iter().copied().chain(gone.iter().map(|gone| gone.id));
    let now: Vec<&str> = now.collect();
    let dropped = EVER_ADDED.iter().filter(|id| !now.contains(id));
    let mut faults: Vec<String> = dropped.map(|id| format!("{id} was dropped")).collect();
    let mut seen = BTreeSet::new();
    for id in now {
        if !EVER_ADDED.contains(&id) {
            faults.push(format!("{id} is not in EVER_ADDED; add it"));
        }
        if !seen.insert(id) {
            faults.push(format!("{id} is listed twice"));
        }
    }
    for Retired {
        id, replaced_by, ..
    } in gone
    {
        if let Some(by) = replaced_by.filter(|by| !live.contains(by)) {
            faults.push(format!("{id} is replaced by {by}, which is not a command"));
        }
    }
    faults
}

#[test]
fn every_command_id_ever_added_is_kept() {
    assert_eq!(faults(ids(), retired()), Vec::<String>::new());
}

/// A command may be retired; its ID may not be dropped, renamed or used
/// again.
#[test]
fn an_id_dropped_renamed_or_reused_is_a_fault() {
    let (rest, exit) = ids().split_at(ids().len() - 1);
    assert_eq!(exit, ["exit"]);
    let gone = Retired {
        id: "exit",
        retired_in: "0.1.0",
        replaced_by: Some("palette"),
    };
    assert_eq!(faults(rest, &[]), ["exit was dropped"]);
    assert_eq!(faults(rest, &[gone]), Vec::<String>::new());
    assert_eq!(faults(ids(), &[gone]), ["exit is listed twice"]);
    let renamed = [rest, &["quit"]].concat();
    assert_eq!(
        faults(&renamed, &[]),
        ["exit was dropped", "quit is not in EVER_ADDED; add it"]
    );
    let by = Retired {
        replaced_by: Some("quit"),
        ..gone
    };
    assert_eq!(
        faults(rest, &[by]),
        ["exit is replaced by quit, which is not a command"]
    );
}
