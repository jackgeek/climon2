//! Library layer and Fault (#2191): an instance's stream ends while its
//! Kill's outcome is still to come, through the installed client library
//! against the host's fake daemon peer, whose two connections the test
//! releases one after the other. The library's own log says when only the
//! Kill is left, so neither load nor real time decides the order. The other
//! order, the outcome first, is in `termination_faults.rs`. Expected values
//! come from the native header and the native contract.

#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use support::{
    Package,
    control::{drained, labelled},
    library::archive,
    passive::*,
};

/// How an instance's stream ends while its Kill is pending, and what its
/// consumer is told.
struct Order {
    name: &'static str,
    /// What the role's daemon does once the Kill is under way.
    then: Vec<Value>,
    /// The step that ends the stream besides, if any.
    ending: Option<Value>,
    /// The tag of the record that shows the stream's end, if one does.
    shown: Option<u64>,
    /// What happens while only the Kill is left.
    meanwhile: Vec<Value>,
    /// What the Kill's daemon then does.
    answer: Value,
    outcome: Outcome,
    terminal: (u64, u64, u64),
    error: Option<(u64, &'static str)>,
    /// What the role's connection carried.
    kinds: &'static [&'static str],
}

/// What the Kill's Response says.
enum Outcome {
    /// Termination confirmed, of a command that exited zero.
    Confirmed,
    /// Indeterminate, with this error.
    Uncertain((u64, &'static str)),
}

/// The log of the instance `name`.
fn log(root: &Path, name: &str) -> PathBuf {
    root.join(format!("{name}-log"))
}

const CLOSED_EARLY: (u64, &str) = (ORIGIN_TRANSPORT, "io_error");

/// The steps of one instance: a passive role, then a Kill (2) and one more
/// (3), whose immediate rejection says that the first is under way; then the
/// stream's end, and once only the Kill is left `meanwhile`, the Kill's
/// answer and the rest.
fn steps(root: &Path, order: &Order, limits: &Value) -> Vec<Value> {
    let name = order.name;
    let file = |what: &str| root.join(format!("{name}-{what}"));
    let (go, answer, log) = (file("go"), file("answer"), log(root, name));
    let mut role = vec![
        opened(&SELECTED),
        initial(json!("t")),
        json!({ "wait": go.to_str().unwrap() }),
    ];
    role.extend(order.then.iter().cloned());
    let peer = json!({
        "open": role,
        "leave": [leave_answer("ok", false, Value::Null)],
        "auxiliary": { "kill": [{ "wait": answer.to_str().unwrap() }, order.answer] },
    });
    let startup = json!({ "diagnostics": logged_to(&log), "limits": limits });
    let mut steps = vec![
        json!({ "do": "create", "peer": peer, "startup": startup }),
        json!({ "do": "submit", "request": open(1, &REQUIRED, &["title-v1"]) }),
        json!({ "do": "submit", "request": kill(2, &[]) }),
        json!({ "do": "submit", "request": kill(3, &[]) }),
        json!({ "do": "run" }),
        json!({ "do": "drain", "until": { "response": 3 }, "as": format!("{name}-begun") }),
        json!({ "do": "touch", "path": go.to_str().unwrap() }),
    ];
    steps.extend(order.ending.clone());
    steps.push(awaits_kill(&log));
    steps.extend(order.shown.map(
        |tag| json!({ "do": "drain", "until": { "tag": tag }, "as": format!("{name}-ended") }),
    ));
    steps.extend(order.meanwhile.iter().cloned());
    steps.extend([
        json!({ "do": "touch", "path": answer.to_str().unwrap() }),
        json!({ "do": "finish", "as": format!("{name}-finished") }),
    ]);
    for step in &mut steps {
        step["instance"] = json!(name);
    }
    steps
}

/// The stream's end is told first, then the Kill's one outcome, then
/// terminal evidence; the Kill was sent once.
fn assert_order(report: &Value, steps: &[Value], order: &Order) {
    let name = order.name;
    let begun = drained(report, steps, &format!("{name}-begun"));
    assert_eq!(begun.len(), 3, "{name}: {begun:#?}");
    assert_response(&begun[0], 1, 1, OK);
    assert_header(&begun[1], INITIAL_METADATA, 1);
    assert_rejected(&begun[2], 1, 3, ORIGIN_LIBRARY, "invalid_state");
    if let Some(tag) = order.shown {
        let ended = drained(report, steps, &format!("{name}-ended"));
        assert_eq!(ended.len(), 1, "{name}: {ended:#?}");
        assert_header(&ended[0], tag, 1);
    }
    let (rest, terminal) = finished(labelled(report, steps, &format!("{name}-finished")));
    assert_eq!(rest.len(), 1, "{name}: {rest:#?}");
    match order.outcome {
        Outcome::Confirmed => {
            let response = assert_response(&rest[0], 1, 2, OK);
            let exited = native_command(EXIT, 0, None);
            assert_eq!(response["result_tag"], TERMINATION, "{name}: {rest:#?}");
            assert_eq!(
                response["result"],
                termination(Some(&exited), CLEANUP_COMPLETE),
                "{name}: {rest:#?}"
            );
            assert_eq!(response["error"], no_error(), "{name}: {rest:#?}");
        }
        Outcome::Uncertain((origin, code)) => {
            let response = assert_response(&rest[0], 1, 2, INDETERMINATE);
            assert_eq!(response["result_tag"], RESULT_NONE, "{name}: {rest:#?}");
            assert_error(&response["error"], origin, code);
        }
    }
    assert_terminal(terminal, 1, order.terminal, order.error);
    let peer = &report["peers"][name];
    assert_eq!(kinds(peer), order.kinds, "{name}: {peer:#}");
    let auxiliary = &peer["auxiliary"];
    assert_eq!(kinds(auxiliary), ["hello", "kill"], "{name}: {peer:#}");
}

/// Every order in one script, each on its own instance under `limits`: the
/// script's report and steps.
fn assert_orders(
    package: &Package,
    root: &Path,
    orders: &[Order],
    limits: &Value,
) -> (Value, Vec<Value>) {
    let steps: Vec<Value> = orders
        .iter()
        .flat_map(|order| steps(root, order, limits))
        .collect();
    let all = json!(steps);
    let report = script(package, root, all.clone());
    assert_logged(&report, &all);
    assert_clock_moved(&report, &all);
    for order in orders {
        assert_order(&report, &steps, order);
    }
    assert_all_released(&report["ledger"]);
    package.assert_clean();
    (report, steps)
}

/// COM-03 Kill and DEL-02 Fault (a Kill's outcome is told whenever it
/// comes), COM-06 and REC-01 Fault (a known final result stops retry, in
/// whichever order it and the failure come): with a Kill
/// pending on an opened role, the stream ends first. After a Command final
/// and the daemon's close, and after shutdown's confirmed Leave, the Kill's
/// confirmed termination is still answered and the instance stops cleanly.
/// After a close with no final evidence, a failure, the confirmed
/// termination still makes the result known: failed, retry none, never the
/// passive retry the failure alone calls for. Shutdown requested after that
/// failure, with the Kill's answer lost, makes no result known: the failure
/// came first, and its passive retry stands.
#[test]
fn installed_library_answers_a_kill_whose_outcome_comes_after_the_streams_end() {
    let exited = json!({ "kind": "exit", "code": 0 });
    let confirmed = response(
        "$kill",
        "ok",
        json!({ "kind": "termination", "command_result": exited, "cleanup": "complete" }),
        Value::Null,
    );
    let orders = [
        Order {
            name: "clean",
            then: vec![command_final(exited), json!("close")],
            ending: None,
            shown: Some(FINAL),
            meanwhile: vec![],
            answer: confirmed.clone(),
            outcome: Outcome::Confirmed,
            terminal: (CLIENT_STOPPED, RETRY_NONE, LEAVE_NOT_REQUIRED),
            error: None,
            kinds: &["hello", "open"],
        },
        Order {
            name: "left",
            then: vec![],
            ending: Some(json!({ "do": "shutdown" })),
            shown: None,
            meanwhile: vec![],
            answer: confirmed.clone(),
            outcome: Outcome::Confirmed,
            terminal: (CLIENT_STOPPED, RETRY_NONE, LEAVE_CONFIRMED),
            error: None,
            kinds: &["hello", "open", "leave"],
        },
        Order {
            name: "failed",
            then: vec![json!("close")],
            ending: None,
            shown: Some(DIAGNOSTIC),
            meanwhile: vec![],
            answer: confirmed,
            outcome: Outcome::Confirmed,
            terminal: (CLIENT_FAILED, RETRY_NONE, LEAVE_NOT_REQUIRED),
            error: Some(CLOSED_EARLY),
            kinds: &["hello", "open"],
        },
        Order {
            name: "shut-down",
            then: vec![json!("close")],
            ending: None,
            shown: Some(DIAGNOSTIC),
            meanwhile: vec![json!({ "do": "shutdown" })],
            answer: json!("close"),
            outcome: Outcome::Uncertain(CLOSED_EARLY),
            terminal: (CLIENT_FAILED, RETRY_PASSIVE, LEAVE_NOT_REQUIRED),
            error: Some(CLOSED_EARLY),
            kinds: &["hello", "open"],
        },
    ];
    let package = Package::new();
    let root = root(&package);
    assert_orders(&package, &root, &orders, &json!({}));
}

/// COM-03 Kill and REC-01 Fault (a Kill's wait ends at `kill_ms`, also once
/// its stream is over): the role's daemon closes with no final evidence and
/// the Kill's never answers. One millisecond before `kill_ms` the consumer
/// has been told nothing of the Kill and the instance has not ended; at
/// `kill_ms` the Kill is indeterminate, `timeout`, and the failure still
/// calls for passive retry. Skipped against an exact release archive, whose
/// library has no clock to stand still.
#[test]
fn installed_library_ends_a_kills_wait_at_kill_ms_after_the_streams_end() {
    if archive() {
        return;
    }
    let package = Package::new();
    let root = root(&package);
    let order = Order {
        name: "late",
        then: vec![json!("close")],
        ending: None,
        shown: Some(DIAGNOSTIC),
        meanwhile: vec![
            kept_at(299, &log(&root, "late")),
            json!({ "do": "drain", "as": "late-waiting" }),
            clock_at(300),
        ],
        answer: json!("hold"),
        outcome: Outcome::Uncertain((ORIGIN_LIBRARY, "timeout")),
        terminal: (CLIENT_FAILED, RETRY_PASSIVE, LEAVE_NOT_REQUIRED),
        error: Some(CLOSED_EARLY),
        kinds: &["hello", "open"],
    };
    let limits = json!({ "kill_ms": 300 });
    let (report, steps) = assert_orders(&package, &root, &[order], &limits);
    let waiting = labelled(&report, &steps, "late-waiting");
    assert_eq!(waiting["records"], json!([]), "{waiting:#}");
    assert_eq!(waiting["terminal"], false, "{waiting:#}");
}
