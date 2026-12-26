//! #2408 (spec #2370): the relay with a transport plugin, the plugin
//! stand-in, as the relay executable runs it: TLK-12 and PLG-02 at the
//! Relay layer. Expectations come from the spec's Link role, the interface
//! resolution (#938, items 1, 5, 33 and 43) and ADR 0022.
//!
//! The relay's clock stands still, so no delay and no give-up time of the
//! plugin's comes unless a scenario moves it.
#![cfg(unix)]

use climon2_plugin_stand_in::{Behaviour, PluginStandIn, Run, Stop};
use climon2_test_term::{Isolation, Terminal, blanket, hook_clock::StillClock, invitation};
use serde_json::json;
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
/// words and the host's sentences, while the relay goes on listening. A
/// plugin that asks is told `unsupported` until the dashboard can show the
/// prompt (#2409). One that crashes is started again after its delay.
#[test]
fn tlk_12_whatever_becomes_of_the_transport_the_relay_listens_on() {
    let scenario = Scenario::configured("[relay]\ntransport = \"foo\"\n");
    let mut relay = scenario.start(&["--listen", ANY_PORT]);
    let run = scenario.stand_in.wait_for_run(1);
    run.wait_for_message("start");
    run.notify("state", &json!({"state": "sign-in-needed"}));
    relay.listening(waiting("sign-in needed"));
    relay.shows(" transport foo: sign-in needed");
    run.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "ask",
        "params": {"text": "Paste your authtoken", "hidden": true}}));
    climon2_test_term::give_up::wait_for("the prompt to be answered", || {
        let heard = run.heard();
        heard.last()?.contains("\"unsupported\"").then_some(())
    });
    assert!(!relay.0.screen().contains("authtoken"));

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
