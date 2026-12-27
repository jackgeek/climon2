//! The Plugin layer of WPLG-07 and WPLG-08 for climon2's own packaged
//! plugins (#2443): which file each takes for its provider's program, and
//! how that program is ended, with what it started. Tailscale's refusal to a
//! second Windows user is in `first_party.rs`.
use crate::{
    host_gone::{HUB, Host},
    packaged::Packaged,
    support::{PORT, playing},
};
use climon2_plugin_host::Serving;
use climon2_provider_stand_in::{Call, End, Program, ProviderStandIn, Script, Signal};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// A packaged plugin, and what its hub end asks its provider first and next.
struct Provider {
    name: &'static str,
    program: Program,
    version: &'static [&'static str],
    asks: &'static [&'static str],
}

const TAILSCALE: Provider = Provider {
    name: "tailscale",
    program: Program::Tailscale,
    version: &["version"],
    asks: &["status", "--json"],
};

const DEVTUNNEL: Provider = Provider {
    name: "devtunnel",
    program: Program::Devtunnel,
    version: &["--version"],
    asks: &["user", "show", "--json"],
};

impl Provider {
    /// The plugin packaged, with no options file: it looks for the program
    /// itself.
    fn unnamed(&self) -> Packaged {
        let packaged = Packaged::new(self.name, self.program, "", &[]);
        let options = format!("transport-{}.toml", self.name);
        fs::remove_file(packaged.scenario.home().join(options)).unwrap();
        packaged
    }

    /// Has `provider` say its version and then hang, so that whoever is
    /// asked more than its version is the one that was taken.
    fn hangs(&self, packaged: &Packaged, provider: &ProviderStandIn) {
        provider.answer(self.version, packaged.script("version"));
        provider.answer(self.asks, script(self.name, "", "\"stays\""));
    }

    /// Starts the plugin's hub end in a host of its own, with `path` as its
    /// `PATH`, until it asks `taken`.
    fn takes(&self, packaged: &Packaged, taken: &ProviderStandIn, path: &[&Path]) {
        let mut command = Host::command(&packaged.scenario, &[self.name]);
        command
            .env("PATH", env::join_paths(path).unwrap())
            .env(HUB, "1");
        let host = Host::start(command);
        taken.wait_for_call(self.asks, 1);
        drop(host);
    }
}

/// What a script goes on with that is asked to end and does not.
const IGNORES: &str = r#""stays", "signals": {"CTRL_BREAK": {"then": "goes-on"}}"#;

fn script(program: &str, run: &str, then: &str) -> Script {
    let source = r#"{"by-hand": "a test of the host"}"#;
    let script = format!(
        r#"{{"program": "{program}", "source": {source}, "run": [{run}], "then": {then}}}"#
    );
    Script::parse(&script).unwrap()
}

fn folder(packaged: &Packaged, name: &str) -> PathBuf {
    let folder = packaged.scenario.elsewhere().join(name);
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// WPLG-07: scripts of the program's name that a shell would run stand
/// before the `.exe` on `PATH` and beside it, and a stand-in is in the
/// climon2 home, which is the plugin's working directory and on `PATH` as
/// `.`. Only the `.exe` is run.
#[test]
fn wplg_07_the_exe_on_path_is_taken_and_no_script_and_nothing_of_the_home() {
    for provider in [TAILSCALE, DEVTUNNEL] {
        let packaged = provider.unnamed();
        let scripts = folder(&packaged, "scripts");
        let marker = scripts.join("made");
        for extension in ["cmd", "bat", "com", "ps1", "cmd.exe"] {
            let line = format!("echo made> \"{}\"\r\n", marker.display());
            for folder in [&scripts, &packaged.scenario.elsewhere()] {
                let file = folder.join(format!("{}.{extension}", provider.name));
                fs::write(file, &line).unwrap();
            }
        }
        let home = packaged.scenario.home();
        let decoy = ProviderStandIn::install(provider.program, &home);
        provider.hangs(&packaged, &packaged.provider);
        let elsewhere = packaged.scenario.elsewhere();
        let path = [Path::new("."), &scripts, &elsewhere];
        provider.takes(&packaged, &packaged.provider, &path);
        assert!(!marker.exists());
        assert!(decoy.calls().is_empty());
    }
}

/// The folder Tailscale's installer makes, made by a test and removed after
/// it.
struct Installed(PathBuf);

impl Installed {
    /// `None` but on a runner GitHub hosts, which is thrown away after its
    /// job. Windows gives every process its own `ProgramFiles`, whatever its
    /// parent sets, so only the machine's real folder will do.
    fn new() -> Option<Self> {
        if env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted") {
            eprintln!("skipped: it writes to the machine's folder for programs");
            return None;
        }
        let programs = PathBuf::from(env::var_os("ProgramFiles").unwrap());
        let folder = programs.join("Tailscale");
        // An error if a real one is there.
        fs::create_dir(&folder).unwrap();
        Some(Self(folder))
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// WPLG-08: `tailscale.exe` is taken where Tailscale's installer puts it when
/// none is on `PATH`, and the one on `PATH` is when there is one.
#[test]
fn wplg_08_tailscale_is_found_on_path_and_then_where_it_is_installed() {
    let Some(place) = Installed::new() else {
        return;
    };
    let packaged = TAILSCALE.unnamed();
    let installed = ProviderStandIn::install(Program::Tailscale, &place.0);
    for provider in [&packaged.provider, &installed] {
        TAILSCALE.hangs(&packaged, provider);
    }
    let elsewhere = packaged.scenario.elsewhere();
    TAILSCALE.takes(&packaged, &packaged.provider, &[&elsewhere]);
    assert!(installed.calls().is_empty());

    let nowhere = folder(&packaged, "empty");
    let before = packaged.provider.calls().len();
    TAILSCALE.takes(&packaged, &installed, &[&nowhere]);
    assert_eq!(packaged.provider.calls().len(), before);
}

/// WPLG-07: a provider's program has a job of its own in the plugin's. What
/// it started ends with it while the plugin goes on.
#[test]
fn wplg_07_what_a_providers_program_started_ends_with_it() {
    let packaged = Packaged::new("tailscale", Program::Tailscale, "", &[]);
    packaged.plays(TAILSCALE.version, "version");
    packaged.plays(TAILSCALE.asks, "status-needs-login");
    let run = r#"{"starts": "helper"}, {"wait": "signed-in"}"#;
    let provider = &packaged.provider;
    provider.answer(&["login"], script("tailscale", run, IGNORES));
    provider.answer(&["helper"], script("tailscale", "", IGNORES));
    let mut plugin = packaged.start(Serving::Hub);
    packaged.scenario.until(&mut plugin, "the sign-in", |_, _| {
        let calls = provider.calls();
        calls.iter().any(|call| call.arguments() == ["helper"])
    });
    packaged.plays(TAILSCALE.asks, "status-running");
    packaged.scenario.ready(&mut plugin);
    playing(provider, &["login"], 0);
    playing(provider, &["helper"], 0);
    for helper in provider.calls() {
        if helper.arguments() == ["helper"] {
            assert_eq!(helper.wait_for_end(), End::Killed);
        }
    }
    packaged.scenario.runs_once(&packaged.executable);
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);
}

/// WPLG-07: `tailscale serve` is ended at once, with no Ctrl+Break before.
#[test]
fn wplg_07_tailscale_serve_is_ended_at_once() {
    let packaged = Packaged::new("tailscale", Program::Tailscale, "", &[]);
    packaged.plays(TAILSCALE.version, "version");
    packaged.plays(TAILSCALE.asks, "status-certified");
    packaged.plays(&["serve"], "serve-https");
    let mut plugin = packaged.start(Serving::Web { port: PORT });
    packaged.scenario.until(&mut plugin, "the serving", |_, _| {
        let calls = packaged.provider.calls();
        let serves = |call: &Call| call.arguments().first().is_some_and(|word| word == "serve");
        calls.iter().any(serves)
    });
    let serve = packaged.provider.wait_for_call(&["serve"], 1);
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);
    assert_eq!(serve.wait_for_end(), End::Killed);
    assert_eq!(serve.signals(), []);
}

/// WPLG-07, for the one long run the dev tunnel plugin has so far, its
/// sign-in: Ctrl+Break asks it to end. One that obeys ends by itself; one
/// that ignores it is ended with what it started. The plugin shares their
/// console and goes on, so it was not reached.
#[test]
fn wplg_07_a_dev_tunnel_sign_in_gets_ctrl_break_and_the_plugin_does_not() {
    for obeys in [true, false] {
        let packaged = Packaged::new("devtunnel", Program::Devtunnel, "", &[]);
        packaged.plays(DEVTUNNEL.version, "version");
        packaged.plays(DEVTUNNEL.asks, "user-not-logged-in");
        let provider = &packaged.provider;
        let then = if obeys {
            r#"{"exit": 0}"#
        } else {
            "\"goes-on\""
        };
        let signals = format!(r#""stays", "signals": {{"CTRL_BREAK": {{"then": {then}}}}}"#);
        let run = r#"{"starts": "helper"}, {"wait": "signed-in"}"#;
        provider.answer(&["user", "login"], script("devtunnel", run, &signals));
        provider.answer(&["helper"], script("devtunnel", "", IGNORES));
        let mut plugin = packaged.start(Serving::Hub);
        packaged.scenario.until(&mut plugin, "the sign-in", |_, _| {
            let calls = provider.calls();
            calls.iter().any(|call| call.arguments() == ["helper"])
        });
        let login = provider.wait_for_call(&["user", "login"], 1);
        packaged.plays(DEVTUNNEL.asks, "user-logged-in");
        packaged.scenario.ready(&mut plugin);
        let end = if obeys { End::Exited(0) } else { End::Killed };
        assert_eq!(login.wait_for_end(), end);
        assert_eq!(login.signals(), [Signal::CtrlBreak]);
        let helper = provider.wait_for_call(&["helper"], 1);
        assert_eq!(helper.wait_for_end(), End::Killed);
        packaged.scenario.runs_once(&packaged.executable);
        plugin.stop(packaged.scenario.now);
        packaged.scenario.finish(&mut plugin);
    }
}
