//! WIRE-14 (Host): the protocol transcripts of contract version 1, which
//! are files of the contract reference (#2397). The host replays every one.
//! They cover every message, state and error code the reference names, and
//! the reference takes every example from them.
//!
//! Once a release ships contract version 1 the transcripts are never
//! refreshed: a changed byte is a failure. A later contract version adds
//! transcripts of its own.
mod file;
mod replay;

use file::{Transcript, all, reference};
use serde_json::Value;
use std::{collections::BTreeSet, fs};

/// WIRE-14: the host writes every transcript's recorded lines exactly, and
/// takes every recorded line of the plugin's as the contract means it.
#[test]
fn wire_14_the_host_writes_every_transcripts_recorded_bytes() {
    let transcripts = all();
    assert!(!transcripts.is_empty());
    transcripts.iter().for_each(replay::replay);
}

/// WIRE-14: a host line that differs in one byte, one too many and one too
/// few each fail a replay.
#[test]
fn wire_14_a_changed_line_fails_its_replay() {
    let hub = all().into_iter().find(|one| one.name == "hub").unwrap();
    let written = |step: &file::Step| matches!(step, file::Step::HostSends(_));
    let hosts = (0..hub.steps.len()).filter(|at| written(&hub.steps[*at]));
    for at in hosts {
        let changed = |change: &dyn Fn(&mut Vec<file::Step>)| {
            let mut other = hub.clone();
            change(&mut other.steps);
            std::panic::catch_unwind(|| replay::replay(&other)).is_err()
        };
        assert!(changed(&|steps| drop(steps.remove(at))), "removed {at}");
        assert!(changed(&|steps| steps.insert(at, steps[at].clone())));
        assert!(changed(&|steps| {
            if let file::Step::HostSends(line) = &mut steps[at] {
                *line = line.replacen(':', ": ", 1);
            }
        }));
    }
}

/// What the contract reference says there is, in the words [`shown`] uses.
fn promised() -> BTreeSet<String> {
    let mut promised = BTreeSet::new();
    let contents = page("README.md");
    for row in rows(&contents, "## Contents") {
        let sender = row[2].split(" -> ").next().unwrap().to_lowercase();
        let method = row[0].trim_start_matches('[').split(']').next().unwrap();
        let kind = row[1].to_lowercase();
        promised.insert(format!("{sender} {kind} {}", bare(method)));
    }
    assert_eq!(promised.len(), 10, "{promised:?}");
    let codes = rows(&contents, "The host has one sentence of its own");
    let codes = codes.iter().map(|row| row[0].split(',').next().unwrap());
    let codes: Vec<String> = codes.map(|code| format!("error {}", bare(code))).collect();
    assert_eq!(codes.len(), 9, "{codes:?}");
    promised.extend(codes);
    let states = rows(&page("state.md"), "## The states");
    assert_eq!(states.len(), 5);
    promised.extend(states.iter().map(|row| format!("state {}", bare(&row[0]))));
    let exchanges = [
        "hello web",
        "hello link hub",
        "hello link relay",
        "hello: result",
        "hello: unsupported-version",
        "start: result",
        "start: bad-options",
        "resolve: result",
        "resolve: not-ready",
        "show: result",
        "show: cancelled, the user backed out",
        "show: cancelled, the plugin withdrew the prompt",
        "ask: result",
        "ask: cancelled, the user backed out",
        "ask: cancelled, the plugin withdrew the prompt",
    ];
    promised.extend(exchanges.map(str::to_owned));
    promised
}

/// What `transcripts` show of the contract.
fn shown(transcripts: &[Transcript]) -> BTreeSet<String> {
    transcripts.iter().flat_map(exchanged).collect()
}

fn exchanged(transcript: &Transcript) -> Vec<String> {
    let messages: Vec<(bool, Value)> = transcript
        .steps
        .iter()
        .filter_map(file::Step::message)
        .collect();
    let mut shown = Vec::new();
    for (host, message) in &messages {
        let sender = if *host { "host" } else { "plugin" };
        let params = &message["params"];
        let Some(method) = message["method"].as_str() else {
            let asked = messages.iter().find(|(asker, asked)| {
                asker != host && asked["method"].is_string() && asked["id"] == message["id"]
            });
            let asked = asked.expect("an answer to a request").1["method"].clone();
            shown.extend(answered(asked.as_str().unwrap(), message));
            continue;
        };
        let kind = if message["id"].is_i64() {
            "request"
        } else {
            "notification"
        };
        shown.push(format!("{sender} {kind} {method}"));
        shown.extend(match method {
            "hello" => {
                let words = [&params["role"], &params["end"]];
                let words = words.into_iter().filter_map(Value::as_str);
                Some(format!("hello {}", words.collect::<Vec<_>>().join(" ")))
            }
            "state" => Some(format!("state {}", params["state"].as_str().unwrap())),
            _ => None,
        });
    }
    shown
}

/// What an answer to `method` shows.
fn answered(method: &str, answer: &Value) -> Vec<String> {
    let error = &answer["error"];
    let Some(code) = error["data"]["code"].as_str() else {
        return vec![format!("{method}: result")];
    };
    let says = error["message"].as_str().unwrap();
    vec![
        format!("error {code}"),
        format!("{method}: {code}"),
        format!("{method}: {code}, {says}"),
    ]
}

/// What the contract reference promises and `transcripts` do not show.
fn missing(transcripts: &[Transcript]) -> Vec<String> {
    promised()
        .difference(&shown(transcripts))
        .cloned()
        .collect()
}

/// WIRE-14: every message of the contract, every state, every error code
/// and every ending of a request the acceptance document lists has a
/// transcript. The one method the contract lacks is `later`, which shows
/// what the host does with a message it does not know.
#[test]
fn wire_14_every_message_of_the_contract_has_a_transcript() {
    let transcripts = all();
    assert_eq!(missing(&transcripts), [""; 0]);
    let sent = |what: &&String| what.starts_with("host ") || what.starts_with("plugin ");
    let shown = shown(&transcripts);
    let promised = promised();
    let unknown: Vec<&String> = shown.difference(&promised).filter(sent).collect();
    assert_eq!(
        unknown,
        ["plugin notification later", "plugin request later"]
    );
}

/// WIRE-14: the test above fails for whatever loses its transcripts.
#[test]
fn wire_14_a_message_without_a_transcript_is_missed() {
    for what in promised() {
        let mut transcripts = all();
        transcripts.retain(|one| !exchanged(one).contains(&what));
        assert!(missing(&transcripts).contains(&what), "{what}");
    }
}

/// WIRE-14: every example of the contract reference is a line of a
/// transcript, to the byte, and every message's page has an example of it.
#[test]
fn wire_14_every_example_of_the_reference_is_in_a_transcript() {
    let transcripts = all();
    let recorded: BTreeSet<&str> = transcripts.iter().flat_map(Transcript::lines).collect();
    for entry in fs::read_dir(reference()).unwrap() {
        let file = entry.unwrap().file_name().into_string().unwrap();
        let Some(message) = file.strip_suffix(".md") else {
            continue;
        };
        let examples = examples(&page(&file));
        for example in &examples {
            assert!(recorded.contains(example.as_str()), "{file}: {example}");
        }
        let own = format!("\"method\":\"{message}\"");
        let shows = examples.iter().any(|example| example.contains(&own));
        assert!(shows || message == "README", "{file} has no example");
    }
}

fn page(file: &str) -> String {
    fs::read_to_string(reference().join(file)).unwrap()
}

/// Every line of the JSON blocks of `page`, indented or not.
fn examples(page: &str) -> Vec<String> {
    let mut examples = Vec::new();
    let mut within = false;
    for line in page.lines().map(str::trim) {
        match line {
            "```json" => within = true,
            _ if line.starts_with("```") => within = false,
            _ if within => examples.push(line.to_owned()),
            _ => {}
        }
    }
    examples
}

/// The cells of each row of the first table after `mark` in `page`.
fn rows(page: &str, mark: &str) -> Vec<Vec<String>> {
    let after = page.split_once(mark).expect(mark).1;
    let table = after.lines().skip_while(|line| !line.starts_with('|'));
    let rows = table.take_while(|line| line.starts_with('|')).skip(2);
    let cells = |row: &str| {
        let cells = row.trim_matches('|').split('|');
        cells.map(|cell| cell.trim().to_owned()).collect()
    };
    rows.map(cells).collect()
}

/// A word written as code, without its marks.
fn bare(code: &str) -> &str {
    code.trim().trim_matches('`')
}
