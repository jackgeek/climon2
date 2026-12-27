//! #2406 (spec #2370, Prompts; resolution #938) at the Monitor and Fault
//! layers: a transport plugin's prompt in the packaged monitor (PRM-02,
//! PRM-06, HST-05), and the way it is there for: signing in to Tailscale
//! from a running monitor, whose relay is dialled then. The plugin is the
//! plugin stand-in, and for Tailscale climon2's own as it is installed,
//! which drives the provider stand-in.
use super::*;
use climon2_provider_stand_in::{Program, ProviderStandIn, Script};
use climon2_test_term::dialog::{LINKS, boxed};
use support::{
    links_dialog::{self, ESCAPE, open, shows},
    pair::{framed_monitor_in, times},
    remote::{enter, finish, received_by, watched},
    toasts::toasted,
};

const HEADING: &str = "From the transport plugin foo, not from climon2:";

/// The title of the box of a prompt of the plugin `foo`.
const FOO: &str = " transport foo ";

/// Waits until the box titled `title` has gone.
fn gone(monitor: &mut Terminal, title: &str) {
    let gone = |screen: &str| !screen.contains(&format!("─{title}─"));
    if monitor.wait_for_screen(gone).is_err() {
        panic!("{title:?} stayed:\n{}", monitor.screen());
    }
}

/// The answer to the plugin's own request `id`, once it has read one.
fn answered(run: &Run, id: u64) -> Value {
    give_up::wait_for(&format!("an answer to the prompt {id}"), || reply(run, id))
}

fn reply(run: &Run, id: u64) -> Option<Value> {
    let lines = run.heard();
    let mut messages = lines
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok());
    messages.find(|line: &Value| line["id"] == id && line.get("method").is_none())
}

fn prompt(run: &Run, id: u64, method: &str, params: &Value) {
    run.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
}

impl Paired {
    /// The hub's monitor, framed, its plugin `foo` signed out. Its relay is
    /// not dialled: `foo` says nowhere to.
    fn signed_out(&self) -> (Terminal, Run) {
        self.through_foo_at(TRANSPORT_ADDRESS);
        let silent = Behaviour::exact().resolving(Resolve::Silent);
        self.stand_in.next(silent);
        let monitor = framed_monitor_in(&self.hub, json!({}), &self.still.monitor());
        let run = self.stand_in.wait_for_run(1);
        asked(&run, 1);
        run.notify("state", &json!({"state": "sign-in-needed"}));
        (monitor, run)
    }
}

/// PRM-02 and HST-05 (Monitor): a prompt arrives while its user types into
/// a session. Every key reaches the session, none reaches the prompt, and
/// the prompt opens nothing: a toast says that the plugin needs its user
/// (#2407), and the links dialog has no more than a line and a button for
/// it, until `S` there. Escape answers `cancelled`.
#[test]
fn prm_02_a_prompt_takes_no_key_from_the_session_its_user_types_into() {
    let paired = Paired::new();
    watched(&paired.hub, "Alpha");
    let (mut monitor, run) = paired.signed_out();
    enter(&mut monitor, "Alpha");
    let controlled = |screen: &str| {
        let top = screen.lines().next().unwrap_or_default();
        top.contains("Alpha") && top.contains("Controlling")
    };
    monitor.wait_for_screen(controlled).unwrap();
    monitor.send("before ").unwrap();
    received_by(&paired.hub, "Alpha", b"before ");
    prompt(
        &run,
        7,
        "ask",
        &json!({"text": "Which account?", "hidden": true}),
    );
    toasted(&monitor, "transport foo: sign-in needed");
    // Keys go on once the monitor has it.
    monitor.send("s\x0c").unwrap();
    let line = "Transport foo · Sign-in needed · S answers its question";
    shows(&mut monitor, LINKS, &[line]);
    links_dialog::close(&mut monitor);
    monitor.send("sam\r").unwrap();
    received_by(&paired.hub, "Alpha", b"before ssam\r");
    assert_eq!(boxed(&monitor.screen(), FOO), None);
    assert_eq!(reply(&run, 7), None);

    monitor.send("\x0c").unwrap();
    shows(&mut monitor, LINKS, &[line]);
    monitor.send("s").unwrap();
    let rows = shows(&mut monitor, FOO, &[HEADING, "Which account?", "Answer  ▏"]);
    assert_eq!(rows[0].trim_end(), HEADING);
    monitor.send(ESCAPE).unwrap();
    assert_eq!(answered(&run, 7)["error"]["data"]["code"], "cancelled");
    gone(&mut monitor, FOO);
    links_dialog::close(&mut monitor);
    received_by(&paired.hub, "Alpha", b"before ssam\r");
    // The monitor leaves its session before that ends. One that ends as the
    // monitor quits can close the connection with the Leave unanswered, and
    // the monitor's exit then fails, as EXT-04 has it (#2609).
    leave(monitor);
    finish(&paired.hub);
    paired.ended();
}

/// PRM-06 (Monitor): the box names its plugin, above the plugin's words. A
/// hidden answer, typed and pasted, reaches the plugin whole, and is in
/// nothing the monitor ever drew, no log and no file of the hub's home. A
/// second question withdrawn as it is answered says so.
#[test]
fn prm_06_a_hidden_answer_reaches_its_plugin_and_is_seen_nowhere() {
    let paired = Paired::new();
    let (mut monitor, run) = paired.signed_out();
    let ask = |id, text| prompt(&run, id, "ask", &json!({"text": text, "hidden": true}));
    ask(8, "Paste your authtoken");
    // Not `open`: with a question offered, the dialog's buttons are named
    // without their keys.
    monitor.send(format!("{ESCAPE}\x0c")).unwrap();
    shows(&mut monitor, LINKS, &["Transport foo · Sign-in needed · S"]);
    monitor.send("s").unwrap();
    shows(&mut monitor, FOO, &[HEADING, "Paste your authtoken"]);
    // `Ж` stands in no text of climon2's, so one drawn cell gives it away.
    let typed = "spcaf-Жi";
    monitor.send(format!("{typed}x\x7f")).unwrap();
    shows(&mut monitor, FOO, &[&format!("Answer  {}▏", "•".repeat(8))]);
    let long = "Жauthtok-of-sam-".repeat(40);
    monitor.paste(format!("{long}\r\n")).unwrap();
    shows(&mut monitor, FOO, &[&format!("Answer  {}", "•".repeat(9))]);
    monitor.send("\r").unwrap();
    let answer = format!("{typed}{long}");
    assert_eq!(answered(&run, 8)["result"], json!({"answer": answer}));
    gone(&mut monitor, FOO);

    // The first question's offer has to go, or `s` could press on that.
    let ended = |screen: &str| !screen.contains("answers its question");
    monitor.wait_for_screen(ended).unwrap();
    ask(9, "And again?");
    shows(&mut monitor, LINKS, &["Transport foo · Sign-in needed · S"]);
    monitor.send("s").unwrap();
    shows(&mut monitor, FOO, &["And again?", "Answer  ▏"]);
    monitor.send("spcaf").unwrap();
    shows(&mut monitor, FOO, &["Answer  •••••▏"]);
    run.notify("prompt-done", &json!({}));
    let withdrawn = "The plugin no longer asks this. What you typed is gone.";
    shows(&mut monitor, FOO, &[withdrawn, "Esc Close"]);
    monitor.send(ESCAPE).unwrap();
    gone(&mut monitor, FOO);
    links_dialog::close(&mut monitor);

    let drawn = String::from_utf8_lossy(&monitor.received()).into_owned();
    assert!(!drawn.contains('Ж'), "a character of the answer was drawn");
    let home = paired.hub.isolation.home().to_owned();
    leave(monitor);
    let secrets = ["authtok-of-sam", "spcaf"];
    paired
        .stand_in
        .check(&[&home], std::slice::from_ref(&drawn), &secrets);
    paired.relay.stop();
    paired.hub.assert_clean();
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// A script of climon2's own Tailscale plugin's tests.
fn script(name: &str) -> String {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let scripts = packages.join("climon2-transport-tailscale/tests/scripts");
    fs::read_to_string(scripts.join(format!("{name}.json"))).unwrap()
}

/// The way #2370 is there for, whole: the packaged monitor and climon2's
/// own Tailscale plugin as they are installed, on a machine signed out of
/// Tailscale. A toast and the relay's line say so, `S` shows Tailscale's address, and
/// once its user has signed in there the box closes by itself and the
/// plugin's `ready` has the relay dialled at once where the tailnet has it,
/// and it links (#2400). The links' clock stands still from first to last,
/// so no wait between two dials can run out. A release archive has no such
/// clock: there the log alone says that the wait was skipped.
#[test]
fn a_user_signs_in_to_tailscale_from_a_running_monitor_and_the_relay_links() {
    const LOGIN: &[&str] = &["login"];
    const BOX: &str = " transport tailscale ";
    let paired = Paired::new();
    let folder = tempfile::tempdir().unwrap();
    let provider = ProviderStandIn::install(Program::Tailscale, folder.path());
    let play = |words: &[&str], text: &str| provider.answer(words, Script::parse(text).unwrap());
    play(&["version"], &script("version"));
    play(&["status", "--json"], &script("status-needs-login"));
    play(LOGIN, &script("login"));
    let options = format!("program = {:?}\n", provider.path().to_str().unwrap());
    let home = paired.hub.isolation.climon2_home();
    fs::write(home.join("transport-tailscale.toml"), options).unwrap();
    let port = paired.relay.listen().port();
    paired.edited(0, |record| {
        record["transport"] = Value::from("tailscale");
        record["address"] = Value::from(format!("my-pc:{port}"));
    });

    let mut monitor = framed_monitor_in(&paired.hub, json!({}), &paired.still.monitor());
    provider.wait_for_call(LOGIN, 1);
    let early = "relay dialled early: its transport plugin is ready";
    if paired.still.monitor_clock().is_some() {
        let waits = "test hook: redial wait kept at 0 ms on a clock standing still";
        says(&paired.hub, "monitor", waits, 1);
    }
    assert_eq!(times(&paired.hub, "monitor", early), 0);
    toasted(&monitor, "transport tailscale: sign-in needed");
    // Not `open`: the question is offered already, and then the dialog's
    // buttons are named without their keys.
    monitor.send(format!("{ESCAPE}\x0c")).unwrap();
    let line = "Transport tailscale · Sign-in needed · S answers its question";
    shows(&mut monitor, LINKS, &[line]);
    monitor.send("s").unwrap();
    let heading = "From the transport plugin tailscale, not from climon2:";
    let address = "Open  https://login.tailscale.com/a/1a2b3c4d5e6f";
    let keys = "Enter Done  C Copy address  Esc Cancel";
    shows(&mut monitor, BOX, &[heading, address, keys]);

    // Its user signs in on the web: the tailnet has the relay's machine at
    // this machine's own address.
    let running = script("status-running").replace("100.64.0.7", "127.0.0.1");
    play(&["status", "--json"], &running);
    // Not the first run: the plugin is on the real clock, and may have
    // begun its sign-in again.
    let login = give_up::wait_for("a sign-in that still plays", || {
        let mut calls = provider.calls().into_iter();
        calls.find(|call| call.arguments().starts_with(&words(LOGIN)) && call.end().is_none())
    });
    login.release("signed-in");
    gone(&mut monitor, BOX);
    shows(&mut monitor, LINKS, &["Transport tailscale · Up"]);
    links_dialog::close(&mut monitor);
    paired.linked(&mut monitor);
    says(&paired.hub, "monitor", early, 1);
    open(&mut monitor);
    let through = format!("Transport tailscale · Up · linked through 127.0.0.1:{port}");
    shows(&mut monitor, LINKS, &[&through]);
    links_dialog::close(&mut monitor);
    login.wait_for_end();
    paired.finish(monitor);
}
