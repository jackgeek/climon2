//! #2408 (spec #2370): the relay with a transport plugin, the plugin
//! stand-in, as the relay executable runs it: TLK-12 and PLG-02 at the
//! Relay layer. Expectations come from the spec's Link role, the interface
//! resolution (#938, items 1, 5, 33 and 43) and ADR 0022. PRM-03 is here
//! too (#2409; #938, items 15, 17, 19 and 20).
//!
//! The relay's clock stands still, so no delay and no give-up time of the
//! plugin's comes unless a scenario moves it.
#![cfg(unix)]

use climon2_plugin_stand_in::{Behaviour, PluginStandIn, Run, Stop};
use climon2_test_term::{Isolation, Terminal, blanket, hook_clock::StillClock, invitation};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::{Value, json};
use std::{
    fs,
    net::{SocketAddr, TcpListener},
    os::unix::fs::PermissionsExt,
    path::Path,
};

const RELAY: &str = env!("CARGO_BIN_EXE_climon2-relay");
const ANY_PORT: &str = "127.0.0.1:0";

/// A home with the stand-in installed as the plugin `foo`, and its relay.
struct Scenario {
    home: Isolation,
    clock: StillClock,
    stand_in: PluginStandIn,
}

impl Scenario {
    /// A home whose `config.toml` is `config`. The plugin's metadata file
    /// names the relay end alone, whatever its `hello` reply offers.
    fn configured(config: &str) -> Self {
        let home = Isolation::new();
        fs::write(home.climon2_home().join("config.toml"), config).unwrap();
        let plugins = home.climon2_home().join("plugins");
        fs::create_dir(&plugins).unwrap();
        fs::set_permissions(&plugins, fs::Permissions::from_mode(0o755)).unwrap();
        let stand_in = PluginStandIn::new();
        stand_in.install(&plugins, "foo", "link = [\"relay\"]\n");
        Self {
            clock: StillClock::stopped(home.home().join("relay-clock")),
            home,
            stand_in,
        }
    }

    fn start(&self, args: &[&str]) -> Relay {
        let mut relay = self.home.command(RELAY);
        relay.args(args);
        relay.env("CLIMON2_RELAY_CLOCK", self.clock.file());
        Relay(self.home.terminal(relay, 24, 120))
    }

    /// The checks after every scenario that ran a plugin: nothing of it is
    /// left, and none of `secrets` is in the home, the log or `texts`.
    fn finish(self, texts: &[String], secrets: &[&str]) {
        let home = self.home.climon2_home();
        self.stand_in.check(&[&home], texts, secrets);
        self.home.assert_clean();
    }

    fn log(&self) -> String {
        let folder = self.home.climon2_home().join("logs").join("general");
        let files = fs::read_dir(&folder).unwrap();
        let read = |file: std::io::Result<fs::DirEntry>| fs::read_to_string(file.unwrap().path());
        files.map(|file| read(file).unwrap()).collect()
    }
}

struct Relay(Terminal);

impl Relay {
    fn shows(&mut self, text: &str) {
        if self.0.wait_for_text(text).is_err() {
            panic!("{text:?} never shown:\n{}", self.0.screen());
        }
    }

    fn hides(&mut self, text: &str) {
        if self
            .0
            .wait_for_screen(|screen| !screen.contains(text))
            .is_err()
        {
            panic!("{text:?} never went:\n{}", self.0.screen());
        }
    }

    /// Waits until the status bar is ` Listening` and the detail row is
    /// what `detail` makes of the listen address, and gives the address.
    fn listening(&mut self, detail: impl Fn(SocketAddr) -> String) -> SocketAddr {
        let address = |screen: &str| -> Option<SocketAddr> {
            let mut rows = screen.lines().map(str::trim);
            let bar = rows.next()?;
            let shown = rows.next()?;
            let address = shown.split(" · ").next()?.parse().ok()?;
            (bar == "Listening" && shown == detail(address)).then_some(address)
        };
        let found = std::cell::Cell::new(None);
        let whole = |screen: &str| {
            found.set(address(screen));
            found.get().is_some()
        };
        if self.0.wait_for_screen(whole).is_err() {
            panic!("not the detail row wanted:\n{}", self.0.screen());
        }
        found.get().unwrap()
    }

    /// Stops the relay from its menu and gives the last screen it drew.
    fn stop(mut self) -> String {
        let screen = self.0.screen();
        self.0.send("s").unwrap();
        assert_eq!(self.0.wait_exit().unwrap(), 0);
        screen
    }
}

/// The detail row of a relay whose transport has no address yet.
fn waiting(state: &str) -> impl Fn(SocketAddr) -> String {
    let state = state.to_owned();
    move |address| format!("{address} · 0 hub monitors remembered · transport foo: {state}")
}

/// A port of this machine that nothing listens on now.
fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

/// Reports `run` up at the address a relay of `foo` is reached at.
fn up(run: &Run) {
    let addresses = json!([{"host": "relay.example", "port": 7222}]);
    run.notify("state", &json!({"state": "up", "addresses": addresses}));
}

/// TLK-12 (Relay): the plugin is told the port the relay's listener got,
/// chosen or any, and nothing but it and its own options. Its state is in the detail row and
/// its address takes its place there once it is up, with an events line for
/// each; the pair box gives the address as a hint, and the plugin's name
/// only for one with a hub end. It goes when the relay stops, and has never
/// heard the PIN.
#[test]
fn tlk_12_the_relays_transport_gets_its_port_and_shows_where_it_is_reached() {
    for (hub_end, chosen) in [(true, false), (false, true)] {
        let scenario = Scenario::configured("[relay]\ntransport = \"foo\"\n");
        let link: &[&str] = if hub_end {
            &["hub", "relay"]
        } else {
            &["relay"]
        };
        let plugin = Behaviour::exact().supporting(false, link);
        scenario.stand_in.next(plugin);
        let listen = match chosen {
            true => format!("127.0.0.1:{}", free_port()),
            false => ANY_PORT.to_owned(),
        };
        let mut relay = scenario.start(&["--listen", &listen]);
        let address = relay.listening(waiting("starting"));
        if chosen {
            assert_eq!(address.to_string(), listen);
        }
        relay.shows(" transport foo: starting");
        let run = scenario.stand_in.wait_for_run(1);
        let start = run.wait_for_message("start");
        assert_eq!(
            start["params"],
            json!({"port": address.port(), "options": {}})
        );

        up(&run);
        relay.listening(|address| {
            format!("{address} · foo relay.example:7222 · 0 hub monitors remembered")
        });
        relay.shows(" transport foo: up at relay.example:7222");
        let pin = invitation::mint(&mut relay.0).unwrap();
        blanket::pin(&pin);
        relay.shows("│ Address relay.example:7222 (a hint)");
        relay.shows("│ Expires in ");
        let screen = relay.0.screen();
        assert!(screen.contains(&format!("│ Address {address} (a hint)")));
        assert_eq!(screen.contains("│ Transport foo "), hub_end, "{screen}");
        relay.0.send("\x1b\x1b[I").unwrap();
        relay.listening(|address| {
            format!("{address} · foo relay.example:7222 · 0 hub monitors remembered")
        });

        relay.stop();
        assert!(run.gone(), "the plugin goes before the relay does");
        let heard = run.heard();
        let digits = pin.replace('-', "");
        scenario.finish(&heard, &[&pin, &digits]);
    }
}

/// TLK-12 (D43): each change of the plugin's state is told, in the seven
/// words and the host's sentences, while the relay goes on listening. One
/// that crashes is started again after its delay.
#[test]
fn tlk_12_whatever_becomes_of_the_transport_the_relay_listens_on() {
    let scenario = Scenario::configured("[relay]\ntransport = \"foo\"\n");
    let mut relay = scenario.start(&["--listen", ANY_PORT]);
    let run = scenario.stand_in.wait_for_run(1);
    run.wait_for_message("start");
    run.notify("state", &json!({"state": "sign-in-needed"}));
    relay.listening(waiting("sign-in needed"));
    relay.shows(" transport foo: sign-in needed");
    run.notify(
        "state",
        &json!({"state": "retrying", "code": "provider-error", "message": "service returned 503"}),
    );
    relay.listening(waiting("retrying"));
    relay.shows(" transport foo: retrying: ");
    relay.shows("\"service returned 503\"");
    run.crash();
    relay.listening(waiting("restarting"));
    relay.shows(" transport foo: restarting: ");
    scenario.clock.set(60_000);
    let again = scenario.stand_in.wait_for_run(2);
    let start = again.wait_for_message("start");
    let address = relay.listening(waiting("starting"));
    assert_eq!(start["params"]["port"], address.port());

    let written = again.complain(b"cannot reach the provider\n", 1);
    climon2_test_term::give_up::wait_for("the line to be written", || {
        again.done(written).then_some(())
    });
    let screen = relay.stop();
    assert!(again.gone());
    assert!(!screen.contains("cannot reach the provider"), "{screen}");
    let log = scenario.log();
    let logged =
        |line: &str| line.contains("cannot reach the provider") && line.contains("transport=foo");
    assert!(log.lines().any(logged), "{log}");
    scenario.finish(&[screen], &[]);
}

/// TLK-12: a plugin that ignores its host, and what it started, hold the
/// relay up for the contract's five seconds on the relay's clock and no
/// longer: then they are killed.
#[test]
fn tlk_12_a_transport_that_will_not_stop_is_killed_as_the_relay_ends() {
    let scenario = Scenario::configured("[relay]\ntransport = \"foo\"\n");
    let defiant = Behaviour::exact().stop(Stop::Ignores).with_child();
    scenario.stand_in.next(defiant);
    let mut relay = scenario.start(&["--listen", ANY_PORT]);
    let run = scenario.stand_in.wait_for_run(1);
    run.wait_for_message("start");
    let child = run.wait_for_child();
    relay.0.send("s").unwrap();
    run.wait_for_message("stop");
    assert!(!run.gone() && !child.gone(), "its time is not up");
    scenario.clock.set(60_000);
    assert_eq!(relay.0.wait_exit().unwrap(), 0);
    assert!(run.gone() && child.gone());
    scenario.finish(&[], &[]);
}

/// PLG-02 (Relay): a plugin is off until the setting names it. `--transport`
/// wins for one run, in both directions, and is never written.
#[test]
fn plg_02_the_flag_wins_over_the_setting_for_one_run() {
    let bare = |address: SocketAddr| format!("{address} · 0 hub monitors remembered");
    let on = "[relay]\ntransport = \"foo\"\n";
    for (config, flag, runs) in [
        ("", None, false),
        ("", Some("foo"), true),
        (on, Some("none"), false),
        (on, None, true),
    ] {
        let scenario = Scenario::configured(config);
        let mut args = vec!["--listen", ANY_PORT];
        args.extend(flag.iter().flat_map(|&name| ["--transport", name]));
        let mut relay = scenario.start(&args);
        if runs {
            relay.listening(waiting("starting"));
        } else {
            relay.listening(bare);
        }
        let screen = relay.stop();
        assert_eq!(scenario.stand_in.runs().len(), usize::from(runs));
        assert_eq!(screen.contains("transport"), runs, "{screen}");
        let file = scenario.home.climon2_home().join("config.toml");
        assert_eq!(fs::read_to_string(file).unwrap(), config);
        scenario.finish(&[], &[]);
    }
}

/// PLG-02 (Relay): a name that nothing is installed by, and a word that can
/// name nothing, are each a warning on the dashboard and in the log. The
/// relay starts, and listens.
#[test]
fn plg_02_a_transport_that_cannot_be_used_is_a_warning() {
    for (word, shown, why) in [
        ("bar", "bar", "not installed"),
        ("My Tunnel", "\"My Tunnel\"", "not a plugin name"),
    ] {
        let scenario = Scenario::configured("");
        let mut relay = scenario.start(&["--listen", ANY_PORT, "--transport", word]);
        let address = relay.listening(|address| {
            format!("{address} · 0 hub monitors remembered · transport {shown}: not loaded")
        });
        let warning = format!("warning: transport {shown} not loaded: {why}");
        relay.shows(&format!(" {warning}"));
        assert!(std::net::TcpStream::connect(address).is_ok());
        relay.stop();
        let log = scenario.log();
        let warned = |line: &&str| line.contains("WARN") && line.contains(&warning);
        assert_eq!(log.lines().filter(warned).count(), 1, "{log}");
        assert!(scenario.stand_in.runs().is_empty());
        scenario.finish(&[], &[]);
    }
}

/// PLG-08 and TLK-12: the plugin's options file goes to it whole and stays
/// out of the relay's log and its screen.
#[test]
fn tlk_12_the_plugins_options_go_to_it_and_nowhere_else() {
    let scenario = Scenario::configured("[relay]\ntransport = \"foo\"\n");
    let home = scenario.home.climon2_home();
    let options = home.join("transport-foo.toml");
    let secret = "option-value-of-this-test";
    fs::write(&options, format!("token = \"{secret}\"\n")).unwrap();
    fs::set_permissions(&options, fs::Permissions::from_mode(0o600)).unwrap();
    let mut relay = scenario.start(&["--listen", ANY_PORT]);
    let run = scenario.stand_in.wait_for_run(1);
    let start = run.wait_for_message("start");
    assert_eq!(start["params"]["options"], json!({"token": secret}));
    relay.listening(waiting("starting"));
    let screen = relay.stop();
    let logs = home.join("logs");
    let places: [&Path; 1] = [&logs];
    scenario.stand_in.check(&places, &[screen], &[secret]);
    scenario.home.assert_clean();
}

/// Sends the prompt `method` with `params` from `run`, as the request `id`.
fn prompt(run: &Run, id: u64, method: &str, params: &Value) {
    run.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
}

/// What the host answered the request `id` of `run`, waited for.
fn answered(run: &Run, id: u64) -> Value {
    climon2_test_term::give_up::wait_for("the prompt to be answered", || {
        let heard = run.heard();
        let mut lines = heard
            .iter()
            .filter_map(|line| serde_json::from_str(line).ok());
        lines.find(|line: &Value| line["id"] == id && line.get("method").is_none())
    })
}

/// The relay's transport `foo`, started and signed out.
fn signed_out(scenario: &Scenario) -> (Relay, Run) {
    let mut relay = scenario.start(&["--listen", ANY_PORT]);
    let run = scenario.stand_in.wait_for_run(1);
    run.wait_for_message("start");
    run.notify("state", &json!({"state": "sign-in-needed"}));
    relay.listening(waiting("sign-in needed"));
    (relay, run)
}

const WAITS: &str = " transport foo: it asks for you: press i to sign in";
const BAR: &str = " p Pair  f Forget  s Stop";
const BAR_WAITING: &str = " p Pair  f Forget  i Sign in  s Stop";
const HEADING: &str = "│ From the transport plugin foo, not from climon2:";

/// PRM-03 (Relay): a prompt that comes while its user reads the screen is
/// an event line and a key in the bar, and opens nothing. `i` opens the box,
/// under climon2's own line, with the plugin's words as plain text. While it
/// is open the relay goes on listening and showing its state. Enter
/// dismisses it, and nothing of it is in the log or in a file.
#[test]
fn prm_03_a_prompt_waits_behind_its_key_and_opens_as_inert_text() {
    let scenario = Scenario::configured("[relay]\ntransport = \"foo\"\n");
    let (mut relay, run) = signed_out(&scenario);
    assert_eq!(relay.0.row(23).trim_end(), BAR);
    // With no prompt `i` does nothing: the next key opens its own box.
    relay.0.send("if").unwrap();
    relay.shows("┌ Forget a hub monitor ");
    relay.0.send("\x1b").unwrap();
    relay.hides("┌ Forget a hub monitor ");
    let url = "https://login.example/a/1b2c3d4e5f";
    let text = "Sign in\nto \u{1b}[31mthe \u{202e}provider.";
    prompt(
        &run,
        7,
        "show",
        &json!({"text": text, "url": url, "code": "ABCD-1234"}),
    );
    relay.shows(WAITS);
    relay.shows(BAR_WAITING);
    let screen = relay.0.screen();
    for unseen in ["transport foo ─", "From the", "provider", url, "ABCD"] {
        assert!(
            !screen.contains(unseen),
            "{unseen:?} opened by itself:\n{screen}"
        );
    }

    relay.0.send("i").unwrap();
    relay.shows("┌ transport foo ─");
    relay.shows(HEADING);
    relay.shows("│ Sign in to [31mthe provider.");
    relay.shows(&format!("│ Open  {url}"));
    relay.shows("│ Code  ABCD-1234");
    relay.shows("│ Enter Done  Esc Cancel");
    // No room for climon2's line: nothing of the prompt either.
    relay.0.resize(8, 120).unwrap();
    relay.shows("│ Enlarge the terminal");
    assert!(!relay.0.screen().contains("ABCD"));
    relay.0.resize(24, 120).unwrap();
    relay.shows(HEADING);
    up(&run);
    let address = relay.listening(|address| {
        format!("{address} · foo relay.example:7222 · 0 hub monitors remembered")
    });
    assert!(std::net::TcpStream::connect(address).is_ok());

    relay.0.send("\r").unwrap();
    assert_eq!(answered(&run, 7)["result"], json!({}));
    relay.hides("transport foo ─");
    relay.hides("i Sign in");
    relay.stop();
    scenario.finish(&run.heard(), &[url, "ABCD-1234", "provider."]);
}

/// PRM-03 (Relay), PRM-06's promise on the dashboard: a hidden answer,
/// typed and pasted, shows as one dot for each character and is nowhere in
/// what the relay ever drew, its log or its home. It reaches the plugin
/// whole. The letters in it do nothing else.
#[test]
fn prm_03_a_hidden_answer_goes_to_its_plugin_and_is_seen_nowhere() {
    let scenario = Scenario::configured("[relay]\ntransport = \"foo\"\n");
    let (mut relay, run) = signed_out(&scenario);
    let ask = json!({"text": "Paste your authtoken", "hidden": true});
    prompt(&run, 8, "ask", &ask);
    relay.shows(BAR_WAITING);
    relay.0.send("i").unwrap();
    relay.shows("│ Paste your authtoken");
    relay.shows("│ Answer  ▏");
    // `Ж` stands in no text of the relay's, so one drawn cell gives it away.
    let typed = "spcaf-Жi";
    relay.0.send(format!("{typed}x\x7f")).unwrap();
    relay.shows(&format!("│ Answer  {}▏", "•".repeat(8)));
    let long = "Жauthtok-of-sam-".repeat(40);
    relay.0.paste(format!("{long}\r\n")).unwrap();
    let dots = "•".repeat(60);
    relay.shows(&dots);
    let open = relay.0.screen();
    relay.0.send("\r").unwrap();
    let answer = format!("{typed}{long}");
    assert_eq!(answered(&run, 8)["result"], json!({"answer": answer}));
    relay.hides("transport foo ─");
    relay.hides("•");
    let drawn = String::from_utf8_lossy(&relay.0.received()).into_owned();
    assert!(!drawn.contains('Ж'), "a character of the answer was drawn");
    assert!(scenario.stand_in.runs().len() == 1 && !run.gone());
    let screen = relay.stop();
    scenario.finish(&[open, drawn, screen], &[typed, "authtok-of-sam-", &answer]);
}

/// PRM-03 (Relay): a plain answer is seen as it is typed. Escape answers
/// `cancelled`. A question its plugin withdraws under its user's fingers
/// goes with what was typed, and the rest they type does nothing: neither
/// on the dashboard nor in the plugin's next question.
#[test]
fn prm_03_escape_cancels_and_a_withdrawn_question_takes_no_answer() {
    let scenario = Scenario::configured("[relay]\ntransport = \"foo\"\n");
    let (mut relay, run) = signed_out(&scenario);
    prompt(
        &run,
        1,
        "ask",
        &json!({"text": "Which account?", "hidden": false}),
    );
    relay.shows(BAR_WAITING);
    relay.0.send("i").unwrap();
    relay.shows("│ Which account?");
    relay.0.send("sam").unwrap();
    relay.shows("│ Answer  sam▏");
    relay.0.send("\x1b").unwrap();
    assert_eq!(answered(&run, 1)["error"]["data"]["code"], "cancelled");
    relay.hides("transport foo ─");

    prompt(
        &run,
        2,
        "ask",
        &json!({"text": "Second question", "hidden": false}),
    );
    relay.shows(BAR_WAITING);
    // Typed ahead of the box, Enter answers nothing.
    relay.0.send("i\r").unwrap();
    relay.shows("│ Second question");
    relay.0.send("half-an-account").unwrap();
    relay.shows("│ Answer  half-an-account▏");
    run.notify("prompt-done", &json!({}));
    prompt(
        &run,
        3,
        "ask",
        &json!({"text": "Third question", "hidden": false}),
    );
    relay.shows("│ The plugin no longer asks this.");
    relay.hides("half-an-account");
    assert!(!relay.0.screen().contains("Third question"));
    relay.0.send("s").unwrap();
    relay.0.send("\r").unwrap();
    relay.hides("no longer asks");
    relay.0.send("i").unwrap();
    relay.shows("│ Third question");
    relay.shows("│ Answer  ▏");
    // What comes with the Enter that sends it is no key of the dashboard's.
    relay.0.send("yes\rf").unwrap();
    assert_eq!(answered(&run, 3)["result"], json!({"answer": "yes"}));
    relay.hides("transport foo ─");
    assert!(!relay.0.screen().contains("Forget a hub monitor"));
    relay.stop();
    scenario.finish(&[], &["half-an-account"]);
}

/// PRM-03 (Relay): an open box holds nothing up. A plugin that crashes
/// takes its question with it, and a signal stops the relay, with a box
/// open as without one; its plugin gets no answer.
#[test]
fn prm_03_an_open_box_holds_up_neither_a_restart_nor_a_stop() {
    let scenario = Scenario::configured("[relay]\ntransport = \"foo\"\n");
    let (mut relay, run) = signed_out(&scenario);
    prompt(&run, 1, "show", &json!({"text": "Open the page"}));
    relay.shows(BAR_WAITING);
    relay.0.send("i").unwrap();
    relay.shows("│ Open the page");
    run.crash();
    relay.listening(waiting("restarting"));
    relay.hides("transport foo ─");
    relay.hides("i Sign in");
    scenario.clock.set(60_000);
    let again = scenario.stand_in.wait_for_run(2);
    again.wait_for_message("start");
    prompt(
        &again,
        1,
        "ask",
        &json!({"text": "Your token", "hidden": true}),
    );
    relay.shows(BAR_WAITING);
    relay.0.send("i").unwrap();
    relay.shows("│ Your token");
    let relay_process = Pid::from_raw(relay.0.pid());
    kill(relay_process, Signal::SIGTERM).unwrap();
    assert_eq!(relay.0.wait_exit().unwrap(), 143);
    assert!(again.gone());
    let answers = again
        .heard()
        .iter()
        .filter(|line| line.contains("\"id\":1,"))
        .count();
    assert_eq!(answers, 1, "its `hello` alone: {:?}", again.heard());
    scenario.finish(&[], &[]);
}
