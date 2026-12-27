//! The tests of `relays.rs` that run a transport plugin (#2406), the plugin
//! stand-in as a real program, which climon2 starts on Unix alone so far.
use super::super::tests::{Runtime, Still, Stopping, started_on};
use super::{
    Interface,
    tests::{record, remember},
};
use climon2_core::protocol::TerminalSize;
use climon2_monitor::{self as library, toast::Kind};
use climon2_plugin_stand_in::{Behaviour, PluginStandIn, Resolve, Run};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

const HOST: TerminalSize = TerminalSize { cols: 90, rows: 30 };

/// A monitor of two relays that are both reached through the plugin `foo`,
/// which runs.
struct Asked {
    stopping: Stopping,
    run: Run,
    stand_in: PluginStandIn,
    directory: tempfile::TempDir,
}

impl Asked {
    fn new() -> Self {
        Self::of(Behaviour::exact())
    }

    /// One whose plugin behaves as `behaviour` says.
    fn of(behaviour: Behaviour) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(directory.path()).unwrap();
        let stand_in = PluginStandIn::new();
        stand_in.always(behaviour);
        let plugins: PathBuf = home.join("plugins");
        fs::create_dir(&plugins).unwrap();
        fs::set_permissions(&plugins, fs::Permissions::from_mode(0o755)).unwrap();
        stand_in.install(&plugins, "foo", "link = [\"hub\"]\n");
        let through_foo = |byte, name| {
            let mut relay = record(byte, name, true);
            relay["disconnected"] = false.into();
            relay["transport"] = "foo".into();
            relay["address"] = "yak.tailnet.example".into();
            relay
        };
        remember(&home, &[through_foo(1, "first"), through_foo(2, "second")]);
        let runtime = Runtime::prepared(&home);
        let still = super::super::tests::STILL;
        let stopping = Stopping(started_on(&home, still, HOST), runtime);
        let run = stand_in.wait_for_run(1);
        run.wait_for_message("start");
        Self {
            stopping,
            run,
            stand_in,
            directory,
        }
    }

    fn interface(&mut self) -> &mut Interface {
        &mut self.stopping.0
    }

    /// Takes the monitor's steps, as its loop does, until `found` finds
    /// what it waits for.
    fn until<T>(&mut self, what: &str, found: impl Fn(&Interface) -> Option<T>) -> T {
        let interface = self.interface();
        crate::give_up::wait_for(what, || {
            let events = interface.monitor.step(&crate::System, &interface.device);
            interface.deliver(events);
            interface.follow_prompt();
            found(interface)
        })
    }

    /// The plugin sends the prompt `method` with `params`, as its request
    /// `id`, and the relays offer it.
    fn asks(&mut self, id: u64, method: &str, params: &Value) {
        let ask = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.run.send(&ask);
        self.offers(true);
    }

    /// Steps until both relays offer an answer, or neither does.
    fn offers(&mut self, answer: bool) {
        self.until("the relays' offers", |interface| {
            let relays = interface.monitor.relays();
            let mut offers = relays.iter().map(|relay| relay.offers.answer);
            offers.all(|offered| offered == answer).then_some(())
        });
    }

    /// What the plugin is answered to its request `id`.
    fn answered(&self, id: u64) -> Value {
        crate::give_up::wait_for("the prompt to be answered", || self.reply(id))
    }

    fn reply(&self, id: u64) -> Option<Value> {
        let heard = self.run.heard();
        let mut lines = heard
            .iter()
            .filter_map(|line| serde_json::from_str(line).ok());
        lines.find(|line: &Value| line["id"] == id && line.get("method").is_none())
    }

    fn input(&mut self, bytes: &[u8]) {
        self.interface().input(bytes).unwrap();
    }

    /// Draws a frame, which the host takes at once.
    fn show(&mut self) {
        let interface = self.interface();
        interface.output = crate::host::Output::default();
        interface.show().unwrap();
    }

    fn answering(&mut self) -> bool {
        self.interface().device.links.answering()
    }
}

/// PRM-02 and HST-05 (Monitor supplement): a prompt opens nothing, and what
/// is typed answers nothing, until its user opens the links dialog and
/// presses `S` there on a relay they see. The prompt is one for both relays
/// of the plugin and is answered once. The Enter that answers it is the
/// last key of its read to act.
#[test]
fn hst_05_a_prompt_opens_only_by_its_command_and_is_answered_once() {
    let mut asked = Asked::new();
    asked.input(b"\x0c");
    asked.show();
    asked.input(b"s");
    assert!(!asked.answering(), "nothing asks yet");
    asked.input(b"\x1b\x1b[I");

    asked.asks(
        1,
        "ask",
        &json!({"text": "Which account?", "hidden": false}),
    );
    asked.show();
    asked.input(b"sam\r");
    assert!(
        !asked.interface().device.links.is_open(),
        "it opened itself"
    );
    asked.input(b"\x0c");
    asked.show();
    asked.input(b"\x1b[B");
    asked.show();
    asked.input(b"s\r");
    assert!(asked.answering(), "the second relay's plugin asks it too");
    assert_eq!(asked.reply(1), None, "typed before the box was seen");
    asked.show();
    asked.input(b"sam\re");
    assert!(asked.interface().device.links.on_table(), "no form opened");
    assert_eq!(asked.answered(1)["result"], json!({"answer": "sam"}));
    asked.offers(false);

    // From the palette over the dialog too.
    asked.asks(2, "ask", &json!({"text": "Which region?", "hidden": true}));
    asked.show();
    asked.input(b"\x10answer transport\r");
    assert!(asked.answering());
    asked.show();
    asked.input(b"\x1b\x1b[I");
    assert_eq!(asked.answered(2)["error"]["data"]["code"], "cancelled");
    asked.offers(false);
}

/// PRM-02 (Monitor supplement): a question withdrawn as its user types says
/// so, and neither it nor the plugin's next question gets what they typed.
#[test]
fn prm_02_what_was_typed_goes_with_a_withdrawn_question() {
    let mut asked = Asked::new();
    asked.asks(1, "ask", &json!({"text": "First?", "hidden": false}));
    asked.input(b"\x0c");
    asked.show();
    asked.input(b"s");
    asked.show();
    asked.input(b"half");
    asked.run.notify("prompt-done", &json!({}));
    let next = json!({"text": "Second?", "hidden": false});
    let ask = json!({"jsonrpc": "2.0", "id": 2, "method": "ask", "params": next});
    asked.run.send(&ask);
    // The next question waits, whether or not the box knows it yet.
    let interface = asked.interface();
    crate::give_up::wait_for("the second question", || {
        let relay = interface.monitor.relays()[0].relay;
        let prompt = interface.monitor.prompt(&relay)?;
        (prompt.text() == "Second?").then_some(())
    });
    asked.input(b"-an-answer\r");
    assert!(asked.answering(), "it has not been seen to be gone");
    asked.show();
    asked.input(b"\r");
    assert!(asked.interface().device.links.on_table());
    asked.show();
    asked.input(b"s");
    asked.show();
    asked.input(b"\r");
    assert_eq!(asked.answered(2)["result"], json!({"answer": ""}));
}

/// PRM-06 (Monitor supplement; #938, item 20): `C` writes a message's
/// address to the host's clipboard as every copy is, and says so. A message
/// its plugin takes back closes, and the monitor's own turn sees that.
#[test]
fn prm_06_c_writes_the_address_to_the_hosts_clipboard() {
    let url = "https://login.example/a/1b2c";
    let mut asked = Asked::new();
    asked.asks(1, "show", &json!({"text": "Sign in.", "url": url}));
    asked.input(b"\x0c");
    asked.show();
    asked.input(b"s");
    asked.show();
    let interface = asked.interface();
    interface.output = crate::host::Output::default();
    interface.input(b"c").unwrap();
    assert_eq!(
        interface.output.pending(),
        crate::clipboard::write(url.as_bytes())
    );
    let now = climon2_monitor::Clock::now(&crate::System);
    let sent = interface.monitor.notice(now).map(str::to_owned);
    assert_eq!(sent.as_deref(), Some(crate::clipboard::SENT));
    assert!(asked.answering(), "the box stays");
    asked.run.notify("prompt-done", &json!({}));
    asked.offers(false);
    assert!(!asked.answering());
    assert!(asked.interface().device.links.on_table());
}

/// TLK-14 (Monitor supplement, #2405): the edit form finds the
/// home's plugins as the dialog opens, starting none, and what its user
/// chooses there by keys is what the relay's record names.
#[test]
fn tlk_14_the_edit_form_chooses_among_the_homes_plugins() {
    let mut asked = Asked::new();
    let plugins = asked.directory.path().join("plugins");
    asked
        .stand_in
        .install(&plugins, "bar", "link = [\"hub\"]\n");
    fs::remove_file(plugins.join("climon2-transport-bar.toml")).unwrap();
    asked.input(b"\x0c");
    asked.show();
    asked.input(b"e\t\t");
    crate::give_up::wait_for("the plugins to be found", || {
        asked.show();
        asked.interface().monitor.installed()
    });
    asked.show();
    asked.input(b"b");
    asked.show();
    asked.interface().hand_on().unwrap();
    let frame = String::from_utf8_lossy(asked.interface().output.pending()).into_owned();
    assert!(
        frame.contains("bar (its metadata file is missing)"),
        "{frame:?}"
    );
    asked.input(b"\r");
    assert!(!asked.interface().device.links.on_table(), "it is refused");
    asked.input(b"n\r");
    asked.until("the record to name no plugin", |interface| {
        let relays = interface.monitor.relays();
        relays[0].transport.is_none().then_some(())
    });
    assert!(asked.interface().monitor.relays()[1].transport.is_some());
    assert_eq!(asked.stand_in.runs().len(), 1, "only the relays' plugin");
}

/// PRM-02 and TLK-14 (Monitor supplement, #2405): a pairing through the
/// plugin waits on what it asks, which opens over the form by `S` once a
/// frame has said so and by nothing else. Its answer goes to the one process
/// the monitor runs. Asked again, Escape gives the pairing up, and the form
/// takes keys again.
#[test]
fn prm_02_a_pairing_forms_question_opens_by_its_key_and_escape_gives_up() {
    let not_ready = Resolve::Error("not-ready".to_owned(), String::new());
    let mut asked = Asked::of(Behaviour::exact().resolving(not_ready));
    let pairing = |asked: &mut Asked| asked.interface().device.links.pairing();
    let question = |text: &str| json!({"text": text, "hidden": false});
    asked.input(b"\x0c");
    asked.show();
    // The plugin is known by the time the form offers it.
    crate::give_up::wait_for("the plugins to be found", || {
        asked.interface().monitor.installed()
    });
    asked.show();
    asked.input(b"pyak.tailnet.example\tf\t12345678\r");
    assert!(pairing(&mut asked));
    asked.input(b"s\x1b\x1b[I");
    assert!(pairing(&mut asked), "it waits on no question");

    asked.asks(1, "ask", &question("Which account?"));
    asked.show();
    asked.input(b"sam\r");
    assert!(asked.answering(), "the key opens it");
    asked.input(b"no\r");
    assert_eq!(asked.reply(1), None, "the box has not been seen");
    asked.show();
    asked.input(b"sam\r");
    assert_eq!(asked.answered(1)["result"], json!({"answer": "sam"}));
    assert!(pairing(&mut asked) && !asked.answering());
    asked.offers(false);

    asked.asks(2, "ask", &question("Which region?"));
    asked.show();
    asked.input(b"\x1b\x1b[I");
    assert!(!pairing(&mut asked), "given up");
    assert!(!asked.interface().device.links.on_table(), "the form stays");
    asked.input(b"\x1b\x1b[I");
    assert!(asked.interface().device.links.on_table());
    assert_eq!(asked.stand_in.runs().len(), 1, "one process for all");
}

/// PRM-02 and TLK-15 (Monitor supplement, #2407): a prompt raises a notice
/// as it starts waiting, for both relays of its plugin together and in
/// climon2's own words, and no more while it waits. One that starts again
/// within five minutes on the interface's clock is told once they are over.
#[test]
fn prm_02_a_prompt_raises_one_notice_as_it_starts_waiting() {
    let mut asked = Asked::new();
    let clock = std::sync::Arc::new(Still::at(climon2_platform::clock::epoch()));
    asked.interface().clock = clock.clone();
    let raised = |asked: &mut Asked| {
        let interface = asked.interface();
        interface.link_toasts();
        let toasts = interface.monitor.toasts();
        let waiting: Vec<_> = toasts
            .shown()
            .into_iter()
            .chain(toasts.waiting())
            .cloned()
            .collect();
        let of_plugins = waiting
            .into_iter()
            .filter(|toast| toast.kind == Kind::Transport);
        of_plugins.map(|toast| toast.label).collect::<Vec<_>>()
    };
    assert_eq!(raised(&mut asked), [""; 0]);
    let words = json!({"text": "spcaf", "hidden": true});
    asked.asks(1, "ask", &words);
    let said = ["transport foo: sign-in needed"];
    assert_eq!(raised(&mut asked), said);
    assert_eq!(raised(&mut asked), said);

    // It shows, after the first-run toast, and goes.
    for _ in 0..2 {
        asked.show();
        let dismiss = library::Look::Toast(library::Toasting::Dismiss);
        asked.interface().ask(library::Action::Look(dismiss));
    }
    asked.show();
    assert_eq!(raised(&mut asked), [""; 0], "it still waits");
    asked.run.notify("prompt-done", &json!({}));
    asked.offers(false);
    assert_eq!(raised(&mut asked), [""; 0]);
    asked.asks(2, "ask", &words);
    assert_eq!(raised(&mut asked), [""; 0], "too soon");
    clock.moved(std::time::Duration::from_secs(5 * 60));
    assert_eq!(raised(&mut asked), said);
}
