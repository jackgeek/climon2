//! #2402 (spec #2370): `c2 monitor pair --transport <name>` at the Pair
//! layer: TLK-11, and PRM-04 and PLG-05 for this command. A packaged hub
//! pairs with a packaged relay through the plugin stand-in, a real program
//! in the hub's home. Expectations come from the display resolution (#938,
//! items 4, 5, 18 to 20 and 32) and the ownership resolution (#900, item 9).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_plugin_stand_in::{Behaviour, EVERYTHING, Hello, PluginStandIn, Resolve, Run, Start};
use climon2_test_term::{Terminal, give_up};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Output,
};
use support::{
    Package,
    pair::{RelayHome, links_file, piped},
};

/// An address only the plugin can use.
const TRANSPORT_ADDRESS: &str = "yak.tailnet.example";
/// What a user types at a hidden prompt.
const SECRET: &str = "s3cret-tok3n";
const HEADING: &str = "From the transport plugin foo, not from climon2:";

/// A hub whose home holds the plugin stand-in as `foo`, and a relay it was
/// never paired with.
struct Scene {
    hub: Package,
    relay: RelayHome,
    stand_in: PluginStandIn,
}

impl Scene {
    fn new() -> Self {
        let scene = Self {
            hub: Package::new(),
            relay: RelayHome::start(),
            stand_in: PluginStandIn::new(),
        };
        scene.installs();
        scene
    }

    fn home(&self) -> PathBuf {
        self.hub.isolation.climon2_home()
    }

    fn plugins(&self) -> PathBuf {
        self.home().join("plugins")
    }

    /// Installs `foo` afresh, whatever became of it.
    fn installs(&self) {
        let plugins = self.plugins();
        let _ = fs::remove_dir_all(&plugins);
        fs::create_dir_all(&plugins).unwrap();
        mode(&plugins, 0o755);
        self.stand_in.install(&plugins, "foo", EVERYTHING);
    }

    /// The relay as the plugin's one candidate.
    fn candidate(&self) -> Value {
        let listen = self.relay.listen();
        json!([{"host": listen.ip().to_string(), "port": listen.port()}])
    }

    /// `c2 m p <address> -t foo` in a terminal, with the PIN of a new
    /// invitation typed at its prompt, and the plugin's run once it has been
    /// asked, which it does not answer by itself.
    fn asks(&mut self, address: &str, nth: usize) -> (Terminal, Run) {
        let silent = Behaviour::exact().resolving(Resolve::Silent);
        self.stand_in.next(silent);
        let pin = self.relay.mint();
        let mut command = self.hub.command("c2");
        command.args(["m", "p", address, "-t", "foo"]);
        let mut terminal = Terminal::spawn(command, 24, 120).unwrap();
        terminal.wait_for_text("PIN: ").unwrap();
        assert_eq!(self.stand_in.runs().len(), nth - 1, "started for its dial");
        terminal.send(format!("{pin}\r")).unwrap();
        let run = self.stand_in.wait_for_run(nth);
        let resolve = run.wait_for_message("resolve");
        assert_eq!(resolve["params"]["address"], address);
        (terminal, run)
    }

    /// `c2 monitor pair <address> --transport <name>` with the PIN piped.
    fn piped(&self, address: &str, name: &str, pin: &str) -> Output {
        through(&self.hub, address, name, pin)
    }

    /// The relays the hub remembers.
    fn remembered(&self) -> Vec<Value> {
        let file = links_file(&self.hub, "relays.json");
        file.map_or_else(Vec::new, |file| file["relays"].as_array().unwrap().clone())
    }

    /// Nothing of the scenario is left running, and none of its secrets is
    /// in the hub's home, its logs or `screens`.
    fn finish(self, screens: &[String]) {
        self.stand_in.check(&[&self.home()], screens, &[SECRET]);
        self.relay.stop();
        self.hub.assert_clean();
    }
}

fn through(hub: &Package, address: &str, name: &str, pin: &str) -> Output {
    let args = ["monitor", "pair", address, "--transport", name];
    piped(hub, &args, &format!("{pin}\n"), &[])
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// What `run`'s host answered to its request `id`, waited for.
fn answer(run: &Run, id: i64) -> Value {
    give_up::wait_for("the answer to a prompt", || {
        let heard = run.heard();
        let mut messages = heard
            .iter()
            .filter_map(|line| serde_json::from_str(line).ok());
        messages.find(|message: &Value| message["id"] == id && message["method"].is_null())
    })
}

fn ask(id: i64, text: &str, hidden: bool) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "ask",
        "params": {"text": text, "hidden": hidden}})
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// TLK-11 and PRM-04 at the Pair layer (O9, D18, D20): after the PIN, the
/// plugin's prompts print in the command's own terminal at once, one after
/// the other. A message has its address on a line of its own and Enter
/// dismisses it; a hidden answer shows as dots, and goes to the plugin and
/// nowhere else. Then the plugin's candidate is dialled, and the plugin is
/// gone when the command is. The record names it and holds the address as
/// typed.
#[test]
fn tlk_11_pairing_through_a_plugin_prompts_in_its_own_terminal() {
    let mut scene = Scene::new();
    let (mut terminal, run) = scene.asks(TRANSPORT_ADDRESS, 1);
    run.send(
        &json!({"jsonrpc": "2.0", "id": 51, "method": "show", "params":
        {"text": "Sign in to Foo.", "url": "https://foo.example/a/1b2c", "code": "ABCD-1234"}}),
    );
    terminal.wait_for_text("Enter Done  Esc Cancel").unwrap();
    let screen = terminal.screen();
    let lines: Vec<&str> = screen.lines().map(str::trim_end).collect();
    let heading = lines.iter().position(|line| *line == HEADING);
    let from = heading.expect("climon2's own line first");
    let shown = [
        HEADING,
        "  Sign in to Foo.",
        "  Open  https://foo.example/a/1b2c",
        "  Code  ABCD-1234",
        "Enter Done  Esc Cancel",
    ];
    assert_eq!(lines[from..from + shown.len()], shown, "{screen}");
    terminal.send("\r").unwrap();
    assert_eq!(answer(&run, 51)["result"], json!({}));

    run.send(&ask(52, "Your token?", true));
    terminal.wait_for_text("Answer (hidden): ").unwrap();
    terminal.send(SECRET).unwrap();
    let dots = format!("Answer (hidden): {}", "•".repeat(SECRET.len()));
    terminal.wait_for_text(&dots).unwrap();
    terminal.send("\r").unwrap();
    assert_eq!(answer(&run, 52)["result"], json!({"answer": SECRET}));

    run.offer(&scene.candidate());
    assert_eq!(terminal.wait_exit().unwrap(), 0, "{}", terminal.screen());
    let screen = terminal.screen();
    assert!(screen.contains("paired with "), "{screen}");
    assert!(run.gone(), "the plugin outlived the command");
    let [record] = <[Value; 1]>::try_from(scene.remembered()).unwrap();
    assert_eq!(record["transport"], "foo");
    assert_eq!(record["address"], TRANSPORT_ADDRESS);
    scene.finish(&[screen]);
}

/// PRM-04 at the Pair layer: Escape answers `cancelled`, and Ctrl+C stops
/// the command with 130 and the plugin with it. Neither pairs, and the
/// invitation still stands.
#[test]
fn prm_04_escape_cancels_a_prompt_and_an_interrupt_stops_the_command() {
    let mut scene = Scene::new();
    let (mut terminal, run) = scene.asks(TRANSPORT_ADDRESS, 1);
    run.send(&ask(51, "Trust this host?", false));
    terminal.wait_for_text("Answer: ").unwrap();
    terminal.send("ye").unwrap();
    terminal.wait_for_text("Answer: ye").unwrap();
    terminal.send("\x1b").unwrap();
    assert_eq!(answer(&run, 51)["error"]["data"]["code"], "cancelled");
    run.offer(&json!([]));
    assert_eq!(terminal.wait_exit().unwrap(), 125, "{}", terminal.screen());
    let cancelled = terminal.screen();
    for line in [
        "climon2: warning: transport foo: it offers no address",
        "climon2: error: cannot reach the relay at yak.tailnet.example: \
         only its transport can use this address",
    ] {
        assert!(cancelled.contains(line), "{cancelled}");
    }

    let (mut terminal, run) = scene.asks(TRANSPORT_ADDRESS, 2);
    run.send(&ask(51, "Trust this host?", false));
    terminal.wait_for_text("Answer: ").unwrap();
    terminal.send("\x03").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 130, "{}", terminal.screen());
    assert!(run.gone(), "the plugin outlived the command");
    assert_eq!(scene.remembered(), Vec::<Value>::new());
    scene.finish(&[cancelled, terminal.screen()]);
}

/// PRM-04 at the Pair layer: with no terminal a prompt is answered
/// `unsupported`, and a plugin that waits for a sign-in is not waited for:
/// the warning says where to sign in, and a dialable address is dialled.
#[test]
fn prm_04_with_no_terminal_a_prompt_is_unsupported() {
    let mut scene = Scene::new();
    let silent = Behaviour::exact().resolving(Resolve::Silent);
    scene.stand_in.next(silent);
    let (pin, address) = (scene.relay.mint(), scene.relay.listen().to_string());
    let hub = &scene.hub;
    let output = std::thread::scope(|scope| {
        let command = scope.spawn(|| through(hub, &address, "foo", &pin));
        let run = scene.stand_in.wait_for_run(1);
        run.wait_for_message("resolve");
        run.notify("state", &json!({"state": "sign-in-needed"}));
        run.send(&ask(51, "Your token?", true));
        assert_eq!(answer(&run, 51)["error"]["data"]["code"], "unsupported");
        run.offer(&json!([]));
        command.join().unwrap()
    });
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let warning = "climon2: warning: transport foo: sign-in needed: \
                   run c2 monitor pair in a terminal once\n";
    assert_eq!(text(&output.stderr), warning);
    scene.finish(&[]);
}

/// Makes the plugin `foo` of a scene unusable.
type Spoil = fn(&Scene);

fn executable(scene: &Scene) -> PathBuf {
    scene.plugins().join("climon2-transport-foo")
}

fn metadata(scene: &Scene) -> PathBuf {
    scene.plugins().join("climon2-transport-foo.toml")
}

/// Each `Not loaded` reason a real program and its files can have at the
/// hub end without waiting out a deadline, by its sentence. The two
/// deadlines are the Host layer's (WIRE-03, WIRE-11), on its own clock, and
/// another owner of a file needs a second user (PLG-01 at that layer).
const REASONS: [(&str, Spoil); 13] = [
    ("not installed", |scene| {
        fs::remove_file(executable(scene)).unwrap();
    }),
    ("not a regular executable file", |scene| {
        mode(&executable(scene), 0o644);
    }),
    ("writable by group or others", |scene| {
        mode(&executable(scene), 0o775);
    }),
    ("in a directory writable by group or others", |scene| {
        mode(&scene.plugins(), 0o775);
    }),
    ("its metadata file is missing", |scene| {
        fs::remove_file(metadata(scene)).unwrap();
    }),
    ("its metadata file cannot be read", |scene| {
        fs::write(metadata(scene), "link = [").unwrap();
    }),
    ("it has no link role for a hub", |scene| {
        fs::write(metadata(scene), "link = [\"relay\"]").unwrap();
    }),
    (
        "its options in transport-foo.toml were not accepted",
        |scene| {
            fs::write(scene.home().join("transport-foo.toml"), "a = [").unwrap();
        },
    ),
    (
        "it speaks no contract version this climon2 speaks",
        |scene| {
            let error = Hello::Error("unsupported-version".to_owned(), String::new());
            scene.stand_in.next(Behaviour::exact().hello(error));
        },
    ),
    ("it answered under another name", |scene| {
        let named = Hello::With("name".to_owned(), json!("bar"));
        scene.stand_in.next(Behaviour::exact().hello(named));
    }),
    ("it exited unexpectedly", |scene| {
        scene.stand_in.next(Behaviour::exact().hello(Hello::Exits));
    }),
    ("it broke the contract", |scene| {
        let raw = Hello::Raw(b"not a message\n".to_vec());
        scene.stand_in.next(Behaviour::exact().hello(raw));
    }),
    (
        "its provider reported a fault; the plugin says \"no \u{27}luck\u{27}\"",
        |scene| {
            let error = Start::Error("provider-error".to_owned(), "no \"luck\"\u{1b}".to_owned());
            scene.stand_in.next(Behaviour::exact().start(error));
        },
    ),
];

/// PLG-05 and TLK-11 at the Pair layer (D4-5, D32, I9): whatever keeps the
/// plugin from loading, the command writes the one warning line and exits as
/// it does with no transport named: the relay at a dialable address is
/// paired with, and at an address only the plugin can use nothing is. The
/// plugin is started once at most, and another that is installed never.
#[test]
fn plg_05_a_plugin_that_cannot_load_is_a_warning_for_each_reason() {
    let mut scene = Scene::new();
    let address = scene.relay.listen().to_string();
    let pin = scene.relay.mint();
    let plain = piped(&scene.hub, &["m", "p", &address], &format!("{pin}\n"), &[]);
    assert_eq!(plain.status.code(), Some(0), "{plain:?}");
    let options = scene.home().join("transport-foo.toml");
    for (why, spoil) in REASONS {
        let warning = format!("climon2: warning: transport foo not loaded: {why}\n");
        for dialable in [true, false] {
            scene.installs();
            scene.stand_in.install(&scene.plugins(), "bar", EVERYTHING);
            let _ = fs::remove_file(&options);
            spoil(&scene);
            let before = scene.stand_in.runs().len();
            let output = if dialable {
                let pin = scene.relay.mint();
                scene.piped(&address, "foo", &pin)
            } else {
                scene.piped(TRANSPORT_ADDRESS, "foo", "12345678")
            };
            if dialable {
                assert_eq!(output.status, plain.status, "{why}: {output:?}");
                assert_eq!(text(&output.stdout), text(&plain.stdout), "{why}");
                assert_eq!(text(&output.stderr), warning);
            } else {
                let error = "climon2: error: cannot reach the relay at yak.tailnet.example: \
                             only its transport can use this address\n";
                assert_eq!(output.status.code(), Some(125), "{why}: {output:?}");
                assert_eq!(text(&output.stdout), "", "{why}");
                assert_eq!(text(&output.stderr), format!("{warning}{error}"));
            }
            let runs = scene.stand_in.runs().split_off(before);
            assert!(runs.len() <= 1, "{why}: it was started again");
            assert!(
                runs.iter()
                    .all(|run| !run.started().program.ends_with("-bar")),
                "{why}: another plugin was started"
            );
            let [record] = <[Value; 1]>::try_from(scene.remembered()).unwrap();
            assert_eq!(record["address"], address.as_str());
            assert_eq!(record["transport"], "foo");
        }
    }
    scene.finish(&[]);
}
