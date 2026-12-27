//! The Plugin layer of WPLG-07 and WPLG-08 for climon2's own packaged
//! plugins (#2443): which file each takes for its provider's program, and
//! what becomes of what that program started. Tailscale's refusal to a
//! second Windows user is in `first_party.rs`.
use crate::{
    host_gone::{HUB, Host},
    packaged::Packaged,
    support::playing,
};
use climon2_plugin_host::Serving;
use climon2_provider_stand_in::{End, Program, ProviderStandIn, Script};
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
    /// `PATH` and `programs` as Windows's folder for programs, and gives it
    /// once it asks `taken`.
    fn takes(&self, packaged: &Packaged, taken: &ProviderStandIn, path: &[&Path], programs: &Path) {
        let mut command = Host::command(&packaged.scenario, &[self.name]);
        command
            .env("PATH", env::join_paths(path).unwrap())
            .env("ProgramFiles", programs)
            .env(HUB, "1");
        let host = Host::start(command);
        taken.wait_for_call(self.asks, 1);
        drop(host);
    }
}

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
        provider.takes(&packaged, &packaged.provider, &path, &home);
        assert!(!marker.exists());
        assert!(decoy.calls().is_empty());
    }
}

/// WPLG-08: `tailscale.exe` is taken where Tailscale's installer puts it when
/// none is on `PATH`, and the one on `PATH` is when there is one.
#[test]
fn wplg_08_tailscale_is_found_on_path_and_then_where_it_is_installed() {
    let packaged = TAILSCALE.unnamed();
    let programs = folder(&packaged, "Program Files");
    let installed = programs.join("Tailscale");
    fs::create_dir(&installed).unwrap();
    let installed = ProviderStandIn::install(Program::Tailscale, &installed);
    for provider in [&packaged.provider, &installed] {
        TAILSCALE.hangs(&packaged, provider);
    }
    let elsewhere = packaged.scenario.elsewhere();
    TAILSCALE.takes(&packaged, &packaged.provider, &[&elsewhere], &programs);
    assert!(installed.calls().is_empty());

    let nowhere = folder(&packaged, "empty");
    let before = packaged.provider.calls().len();
    TAILSCALE.takes(&packaged, &installed, &[&nowhere], &programs);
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
    provider.answer(&["login"], script("tailscale", run, "\"stays\""));
    provider.answer(&["helper"], script("tailscale", "", "\"stays\""));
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
