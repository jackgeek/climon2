//! #1337 (spec #1300): a web view's connection opens and stays alive, at
//! the Web layer: the packaged web monitor beside real sessions, and a
//! browser stand-in, with no browser. The scenarios are WMSG-01, WMSG-06
//! and WLOSS-01 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows and the web view protocol.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    Terminal,
    browser_signin::{Answering, HELLO, Heard, PONG_MESSAGE, Socket, VIOLATION, opening},
    give_up, rerun_outside,
};
use serde_json::{Value, json};
use std::{cmp::Reverse, collections::BTreeMap, fs};
use support::{
    Package, detach,
    library::archive,
    remote::{VIEWED_ELSEWHERE, finish, report_state, watched},
    web::{next, pair, quiet, stopped_clock, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// The state messages a web view gets for its `hello`, in order, before
/// its `pairing`.
const STATE: [&str; 5] = ["setup", "monitor", "sessions", "selection", "preferences"];

/// The next six messages, which are the state messages once each: the
/// first five of them. The sixth says that the web view's paired browser
/// has no pairing under way; a toast may come before it.
fn state(view: &mut Socket) -> [Value; 5] {
    let state = STATE.map(|_| next(view));
    assert_eq!(state.each_ref().map(|message| &message["type"]), STATE);
    let none = json!({ "type": "pairing", "pairing": null });
    assert_eq!(beside_toasts(view), none);
    state
}

/// The next message of `view` but a toast: what those say of a session's
/// news, and when, is tested in web_toasts.rs.
fn beside_toasts(view: &mut Socket) -> Value {
    loop {
        let message = next(view);
        if message["type"] != "toast" {
            return message;
        }
    }
}

/// Reads what `view` is told, all of its state messages first, until the
/// monitor has started, counts `attention` sessions that need attention,
/// and lists each of `rows`, a session with its state.
fn told(view: &mut Socket, attention: u64, rows: &[(&str, &str)]) {
    let mut first = state(view).into_iter();
    let monitor = json!([null, attention]);
    let (mut told, mut states) = (Value::Null, BTreeMap::new());
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    while told != monitor
        || rows
            .iter()
            .any(|(id, state)| states.get(*id).is_none_or(|told| told != state))
    {
        let message = first.next().unwrap_or_else(|| next(view));
        if message["type"] == "monitor" {
            told = json!([message["starting"], message["attention"]]);
        }
        for row in message["rows"].as_array().into_iter().flatten() {
            states.insert(text(&row["session"]), text(&row["state"]));
        }
        // Says how far it came when the rest never comes.
        eprintln!("told {told}, {states:?}; waiting for {monitor}, {rows:?}");
    }
}

/// WMSG-01 (B, W10) with three real sessions, one of them in use in a
/// terminal: nothing but the challenge comes before `hello`, then every
/// state message once, with the monitor's rows in its order and the number
/// of sessions that need attention, and then only what changes, to every
/// web view. The web monitor takes control from nobody, and no text of a
/// session is in its log. A release archive runs all of it on the system's
/// clock.
#[test]
fn wmsg_01_a_web_view_is_told_the_state_once_and_then_its_changes() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let gamma = watched(&package, "Gamma");
    let mut attach = package.command("c2");
    attach.args(["attach", &beta]);
    let mut terminal = Terminal::spawn(attach, 24, 80).unwrap();
    terminal.wait_for_text("SIZE 24 80").unwrap();
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");

    // The first web view follows the start until all is as it stays.
    let mut first = browser.view();
    report_state(&package, "Alpha", "idle");
    let settled = [
        (alpha.as_str(), "needs_attention"),
        (&beta, "running"),
        (&gamma, "running"),
    ];
    told(&mut first, 1, &settled);

    let mut second = browser.sign_in();
    assert!(second.is_open_and_quiet(), "nothing before hello");
    second.say(HELLO);
    let [setup, monitor, sessions, selection, _] = state(&mut second);
    assert_eq!(setup["browser"], browser.browser_id());
    assert_eq!(setup["address"], second.address());
    assert_eq!(setup["wide_from_px"], 700);
    assert_eq!(
        monitor,
        json!({ "type": "monitor", "starting": null, "discovery_error": null, "attention": 1 })
    );
    assert_eq!(
        (&sessions["gone"], &sessions["complete"]),
        (&json!([]), &json!(true))
    );
    let rows = sessions["rows"].as_array().unwrap();
    let told: Vec<_> = rows
        .iter()
        .map(|row| {
            [
                &row["session"],
                &row["title"],
                &row["state"],
                &row["status"],
            ]
        })
        .collect();
    // Those that run come with the newest change first, and then by ID. In
    // a test build the daemons' clock stands still, so they changed at once.
    let changed = |id: &str| {
        let row = rows.iter().find(|row| row["session"] == id);
        row.unwrap()["changed"].as_u64().unwrap()
    };
    assert!(archive() || changed(&beta) == changed(&gamma));
    let mut running = [(&beta, "Beta"), (&gamma, "Gamma")];
    running.sort_by_key(|(id, _)| (Reverse(changed(id)), *id));
    let row =
        |id: &str, title, state, status| [json!(id), json!(title), json!(state), json!(status)];
    let expected = [
        row(&alpha, "Alpha", "needs_attention", "Needs attention"),
        row(running[0].0, running[0].1, "running", "Running"),
        row(running[1].0, running[1].1, "running", "Running"),
    ];
    assert_eq!(told, expected.each_ref().map(|row| row.each_ref()));
    let (command, _) = support::program("");
    assert!(
        rows[0]["command"]
            .as_str()
            .unwrap()
            .starts_with(&command[..2].join(" "))
    );
    assert_eq!(rows[0]["annotate"], Value::Null);
    assert_eq!(selection["session"], Value::Null);
    assert_eq!(selection["view"], "none");
    assert!(quiet(&mut second), "each once, and no show");

    // Only what changes comes, and it comes to both.
    report_state(&package, "Gamma", "idle");
    for view in [&mut first, &mut second] {
        let monitor = beside_toasts(view);
        assert_eq!(
            (&monitor["type"], &monitor["attention"]),
            (&json!("monitor"), &json!(2))
        );
        let sessions = beside_toasts(view);
        let rows = sessions["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "{sessions}");
        assert_eq!(
            [&rows[0]["session"], &rows[0]["state"]],
            [&json!(gamma), &json!("needs_attention")]
        );
        assert_eq!(
            (&sessions["gone"], &sessions["complete"]),
            (&json!([]), &json!(true))
        );
    }

    // The terminal kept control of Beta: what is typed there arrives.
    terminal.send("k").unwrap();
    let got = package.isolation.home().join("Beta.got");
    give_up::wait_for("Beta to get the key", || {
        fs::read_to_string(&got)
            .ok()
            .filter(|got| got.contains('k'))
    });
    assert!(!terminal.screen().contains(VIEWED_ELSEWHERE));

    let log = web.log();
    for text in ["Alpha", "Beta", "Gamma", "7501;state"] {
        assert!(!log.contains(text), "{text}: {log}");
    }
    web.stopped();
    detach(&mut terminal, &beta);
    finish(&package);
    package.assert_clean();
}

/// #1337: the web monitor takes control of no session by starting, and a
/// web view that connects takes none. The one session here is what a
/// monitor in a terminal would take at its start; the terminal that is in
/// control of it still is while the web monitor runs. (It would take the
/// session back once the web monitor left.) A release archive runs all of it
/// on the system's clock.
#[test]
fn starting_the_web_monitor_takes_control_from_no_terminal() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let id = watched(&package, "Alpha");
    let mut attach = package.command("c2");
    attach.args(["attach", &id]);
    let mut terminal = Terminal::spawn(attach, 24, 80).unwrap();
    terminal.wait_for_text("SIZE 24 80").unwrap();
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut view = browser.view();
    told(&mut view, 0, &[(&id, "running")]);
    // A change that the session's daemon tells the web monitor of now comes
    // after anything the web monitor asked of it at its start.
    report_state(&package, "Alpha", "idle");
    while !matches!(next(&mut view)["rows"][0]["state"].as_str(), Some(state) if state != "running")
    {
    }

    terminal.send("k").unwrap();
    let got = package.isolation.home().join("Alpha.got");
    give_up::wait_for("Alpha to get the key", || {
        let got = fs::read_to_string(&got).ok();
        let taken = terminal.screen().contains(VIEWED_ELSEWHERE);
        assert!(!taken, "the web monitor took control");
        got.filter(|got| got.contains('k'))
    });
    web.stopped();
    detach(&mut terminal, &id);
    finish(&package);
    package.assert_clean();
}

/// WMSG-01 (M25): a web view has 10 seconds from its sign-in to say
/// `hello`, and not a millisecond less, on the test's clock. Each message
/// out of turn closes the socket with 4007. A release archive has no clock
/// to move, so this does not run against one.
#[test]
fn wmsg_01_a_silence_before_hello_ends_at_10_seconds_and_a_message_out_of_turn_closes() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");

    let (mut never, mut late) = (browser.sign_in(), browser.sign_in());
    assert!(never.is_open_and_quiet() && late.is_open_and_quiet());
    web.move_clock(&clock, 9_999);
    assert!(never.is_open_and_quiet(), "a millisecond before 10 seconds");
    late.say(HELLO);
    state(&mut late);
    web.move_clock(&clock, 10_000);
    assert_eq!(never.hear(), Heard::Ended, "at 10 seconds");
    assert!(late.is_open_and_quiet());

    for early in [PONG_MESSAGE, "{\"type\":\"sign_in\"}", "hello"] {
        let mut socket = browser.sign_in();
        socket.say(early);
        assert_eq!(socket.closed().close_code(), Some(VIOLATION), "{early}");
    }
    late.say(HELLO);
    assert_eq!(
        late.closed().close_code(),
        Some(VIOLATION),
        "a second hello"
    );
    web.stopped();
    package.assert_clean();
}

/// WMSG-06 (W11): a browser that offers compression gets a socket with no
/// extension, on which the web view's messages come uncompressed. The
/// stand-in refuses an answer that names an extension and a frame that is
/// marked as compressed. A release archive runs it on the system's clock.
#[test]
fn wmsg_06_no_compression_is_negotiated() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let request = opening(browser.local(), browser.build())
        .header("Sec-WebSocket-Extensions: permessage-deflate; client_max_window_bits");
    let mut socket = Socket::open(browser.address(), browser.local(), &request)
        .unwrap_or_else(|answer| panic!("no socket: {}", answer.escape_ascii()));
    let nonce = socket.challenge();
    socket.say(&browser.answer(&socket, &nonce, Answering::Rightly));
    socket.say(HELLO);
    state(&mut socket);
    web.stopped();
    package.assert_clean();
}

/// WLOSS-01 (L11-13), on the test's clock: the web monitor sends a `ping`
/// message every 5 seconds and never the WebSocket's own ping. A web view
/// that answers stays with no other traffic. One that gave nothing for
/// 14.999 seconds is there, and one that gave nothing for 15 is not. A
/// release archive has no clock to move, so this does not run against one.
#[test]
fn wloss_01_a_silent_web_view_is_given_up_at_15_seconds_and_not_before() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");
    let ping = json!({ "type": "ping" });
    let [mut answers, mut silent, mut later] = [(); 3].map(|()| {
        let mut view = browser.view();
        // Its hello was read at 0, and it was told everything then.
        state(&mut view);
        view
    });
    web.move_clock(&clock, 1);
    // The answer to this proves that it was heard at 1 ms.
    assert!(later.is_open_and_quiet());
    for at in [5_000, 10_000] {
        web.move_clock(&clock, at - 1);
        assert!(answers.is_open_and_quiet(), "no ping at {} ms", at - 1);
        web.move_clock(&clock, at);
        assert_eq!(next(&mut answers), ping);
        answers.say(PONG_MESSAGE);
        assert!(answers.is_open_and_quiet(), "one ping at {at} ms");
    }
    web.move_clock(&clock, 15_000);
    assert_eq!(
        [(); 2].map(|()| next(&mut silent)),
        [ping.clone(), ping.clone()]
    );
    assert_eq!(silent.hear(), Heard::Ended, "15 seconds of silence");
    assert_eq!(
        [(); 3].map(|()| next(&mut later)),
        [(); 3].map(|()| ping.clone())
    );
    assert!(later.is_open_and_quiet(), "14.999 seconds of silence");
    assert_eq!(next(&mut answers), ping);
    assert!(answers.is_open_and_quiet());
    web.stopped();
    package.assert_clean();
}
