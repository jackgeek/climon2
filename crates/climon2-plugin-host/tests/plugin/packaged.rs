//! One of climon2's own plugins as a release installs it, with a provider
//! stand-in in its provider's place: what the Plugin-layer scenarios of
//! `devtunnel.rs` and `ngrok.rs` share, whichever plugin a later file is
//! about.
use crate::support::{Kept, Scenario, mode};
use climon2_core::plugin::PluginName;
use climon2_plugin_host::{Event, PromptKind, PromptNumber, Report, Serving, Snapshot, Standing};
use climon2_provider_stand_in::{Program, ProviderStandIn, Script};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const SIGN_IN_NEEDED: Standing = Standing::Running(Report::SignInNeeded);

/// A packaged plugin, its provider stand-in, and `options` in its options
/// file after the `program` that names the stand-in.
pub struct Packaged {
    // Dropped before the scenario, which then finds nothing of it running.
    pub provider: ProviderStandIn,
    pub scenario: Scenario,
    pub executable: PathBuf,
    name: &'static str,
}

/// A `show` that waits for its user.
#[derive(Debug, Eq, PartialEq)]
pub struct Shown {
    pub text: String,
    pub url: Option<String>,
    pub code: Option<String>,
}

impl Packaged {
    /// The plugin `name`, which drives `program`. No log and no file of
    /// the home may hold one of `secrets` when the scenario ends.
    pub fn new(
        name: &'static str,
        program: Program,
        options: &str,
        secrets: &[&'static str],
    ) -> Self {
        let mut scenario = Scenario::new();
        for secret in secrets {
            scenario.secret(secret);
        }
        let executable = scenario.package(name);
        let provider = scenario.provider(program);
        let place = provider.path().to_str().unwrap();
        let options = format!("program = \"{place}\"\n{options}");
        fs::write(
            scenario.home().join(format!("transport-{name}.toml")),
            options,
        )
        .unwrap();
        Self {
            provider,
            scenario,
            executable,
            name,
        }
    }

    /// Has the plugin run with `variables` set for it, whatever this test's
    /// own process has: a script takes the executable's place and becomes
    /// it.
    pub fn surrounded(&self, variables: &[(&str, &Path)]) {
        let moved = self.scenario.elsewhere().join("plugin");
        fs::rename(&self.executable, &moved).unwrap();
        let mut script = "#!/bin/sh\n".to_owned();
        for (name, value) in variables {
            script.push_str(&format!("export {name}='{}'\n", value.display()));
        }
        script.push_str(&format!("exec '{}' \"$@\"\n", moved.display()));
        // Made by a program of its own: no process this test forks may hold
        // it open for writing as it is run.
        let mut written = Command::new("tee")
            .arg(&self.executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut input = written.stdin.take().unwrap();
        input.write_all(script.as_bytes()).unwrap();
        drop(input);
        assert!(written.wait().unwrap().success());
        mode(&self.executable, 0o755);
    }

    /// The script `script` of the plugin's own tests.
    pub fn script(&self, script: &str) -> Script {
        let packages = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let scripts = packages.join(format!("climon2-transport-{}/tests/scripts", self.name));
        Script::read(&scripts.join(format!("{script}.json")))
    }

    /// The provider plays `script` for every later call whose arguments
    /// begin with `words`.
    pub fn plays(&self, words: &[&str], script: &str) {
        self.provider.answer(words, self.script(script));
    }

    pub fn start(&self, serving: Serving) -> Kept {
        let snapshot = Snapshot::take(&self.scenario.layout());
        self.scenario.start_named(self.name, &snapshot, serving)
    }

    /// Takes turns until the plugin has said that it gave up or tries
    /// again, and gives the sentence its user reads.
    pub fn reported(&self, plugin: &mut Kept) -> String {
        let name = PluginName::parse(self.name).unwrap();
        let mut why = None;
        self.scenario
            .until(plugin, "the plugin to report", |plugin, _| {
                let standing = plugin.standing();
                if let Standing::Running(report) = &standing {
                    why = report.why(&name);
                }
                assert!(matches!(standing, Standing::Running(_)), "{standing:?}");
                why.is_some()
            });
        why.unwrap()
    }

    /// Takes turns until the plugin says that candidates are ready. It is
    /// `Up` then.
    pub fn ready(&self, plugin: &mut Kept) {
        self.scenario
            .until(plugin, "the plugin to be ready", |_, events| {
                events.contains(&Event::Ready)
            });
        let standing = plugin.standing();
        assert!(matches!(standing, Standing::Running(Report::Up(_))));
    }

    /// Takes turns until a `show` of the plugin's waits, and gives it with
    /// its number. The state beside it is `Sign-in needed`.
    pub fn prompted(&self, plugin: &mut Kept) -> (PromptNumber, Shown) {
        let (number, text, kind) = self.waiting(plugin);
        let PromptKind::Show { url, code } = kind else {
            panic!("the prompt is {kind:?}");
        };
        (number, Shown { text, url, code })
    }

    /// The same for an `ask` for a secret, of which there is only the text.
    pub fn asked(&self, plugin: &mut Kept) -> (PromptNumber, String) {
        let (number, text, kind) = self.waiting(plugin);
        assert_eq!(kind, PromptKind::Ask { hidden: true });
        (number, text)
    }

    /// Takes turns until a prompt of the plugin's waits.
    fn waiting(&self, plugin: &mut Kept) -> (PromptNumber, String, PromptKind) {
        self.scenario
            .until(plugin, "the plugin to prompt", |_, events| {
                let prompted = |event: &Event| matches!(event, Event::Prompted(_));
                events.iter().any(prompted)
            });
        assert_eq!(plugin.standing(), SIGN_IN_NEEDED);
        let host = plugin.host().unwrap();
        let prompt = host.prompt().expect("a prompt that waits");
        let heading = format!("From the transport plugin {}, not from climon2:", self.name);
        assert_eq!(prompt.heading(), heading);
        let text = prompt.text().to_owned();
        (prompt.number(), text, prompt.kind().clone())
    }

    /// Takes turns until the plugin has withdrawn its prompt and, after
    /// that, `done` says so.
    pub fn withdrawn(&self, plugin: &mut Kept, mut done: impl FnMut(&mut Kept, &[Event]) -> bool) {
        self.scenario
            .until(plugin, "the prompt to be withdrawn", |plugin, events| {
                let unprompted = |event: &Event| matches!(event, Event::Unprompted(_));
                events.iter().any(unprompted) && done(plugin, events)
            });
        assert!(plugin.host().unwrap().prompt().is_none());
    }

    /// Why the hub end gives no candidates for `address`, as the host
    /// holds it.
    pub fn refused(&self, plugin: &mut Kept, address: &str) -> String {
        const RELAY: u64 = 7;
        let mut asked = plugin.host().unwrap();
        assert!(asked.resolve(self.scenario.now, RELAY, address, "my box"));
        let mut resolved = None;
        self.scenario
            .until(plugin, "the relay to be resolved", |_, events| {
                resolved = events.iter().find_map(|event| match event {
                    Event::Resolved { answer, .. } => Some(answer.clone()),
                    _ => None,
                });
                resolved.is_some()
            });
        plugin.host().unwrap().release(RELAY);
        let refusal = resolved.unwrap().expect_err("no relay is reached");
        format!("{refusal:?}")
    }

    /// How often the provider was run with exactly `arguments`.
    pub fn ran(&self, arguments: &[&str]) -> usize {
        let calls = self.provider.calls();
        let ran = calls.iter().filter(|call| call.arguments() == arguments);
        ran.count()
    }
}
