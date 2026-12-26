//! climon2's own plugins, packaged: the Plugin layer of FP-01, FP-02,
//! OUT-01 and PLG-01's version folder. The host's real start code runs the
//! executable a release ships from a version folder, and only the
//! provider's program is a stand-in.
use crate::{
    host_gone::Host,
    support::{Kept, PORT, Scenario, sentence},
};
use climon2_core::plugin::PluginName;
use climon2_plugin_host::{Report, Serving, Snapshot, Standing};
use climon2_plugin_stand_in::{EVERYTHING, wait_for};
use climon2_provider_stand_in::{Program, ProviderStandIn};
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::PathBuf,
    process::{Command, Stdio},
};

const ROLES: [Serving; 3] = [
    Serving::Web { port: PORT },
    Serving::Relay { port: PORT },
    Serving::Hub,
];

/// What `tailscale` says of itself until it drives Tailscale (#2417 to
/// #2420).
const CANNOT_YET: &str = "it does not support this; \
                          the plugin says \"this climon2 cannot set up a Tailscale path yet\"";

/// `tailscale` packaged, with a provider stand-in, and `options` in its
/// options file after the `program` that names the stand-in.
struct Tailscale {
    // Dropped before the scenario, which then finds nothing of it running.
    provider: ProviderStandIn,
    scenario: Scenario,
    executable: PathBuf,
}

impl Tailscale {
    fn new(options: &str) -> Self {
        let scenario = Scenario::new();
        let executable = scenario.package("tailscale");
        let provider = scenario.provider(Program::Tailscale);
        let program = provider.path().to_str().unwrap();
        let options = format!("program = \"{program}\"\n{options}");
        fs::write(scenario.home().join("transport-tailscale.toml"), options).unwrap();
        Self {
            provider,
            scenario,
            executable,
        }
    }

    fn start(&self, serving: Serving) -> Kept {
        let snapshot = Snapshot::take(&self.scenario.layout());
        self.scenario.start_named("tailscale", &snapshot, serving)
    }

    /// Takes turns until the plugin has said that it gave up, and gives the
    /// sentence its user reads.
    fn reported(&self, plugin: &mut Kept) -> String {
        let name = PluginName::parse("tailscale").unwrap();
        let mut why = None;
        self.scenario
            .until(plugin, "the plugin to report", |plugin, _| {
                let standing = plugin.standing();
                if let Standing::Running(report @ Report::Failed(_)) = &standing {
                    why = report.why(&name);
                }
                assert!(matches!(standing, Standing::Running(_)), "{standing:?}");
                why.is_some()
            });
        why.unwrap()
    }
}

/// The plugin serves every role and end its metadata file states: the host
/// accepts its `hello`, its acknowledgement and all it says, and it ends
/// when it is told to with no time passing.
#[test]
fn fp_01_the_packaged_plugin_is_loaded_in_every_role_and_end() {
    for serving in ROLES {
        let packaged = Tailscale::new("");
        let mut plugin = packaged.start(serving);
        assert_eq!(packaged.reported(&mut plugin), CANNOT_YET);
        let program = format!("{} serve", packaged.executable.display());
        assert_eq!(packaged.scenario.processes(), [program]);
        plugin.stop(packaged.scenario.now);
        packaged.scenario.finish(&mut plugin);
        assert!(packaged.provider.calls().is_empty());
    }
}

#[test]
fn fp_02_the_users_options_are_accepted_and_an_unknown_one_is_named() {
    let packaged = Tailscale::new("https_port = 8443\nfunnel = true\n");
    let mut plugin = packaged.start(ROLES[0]);
    assert_eq!(packaged.reported(&mut plugin), CANNOT_YET);
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);

    for (options, says) in [
        ("funel = true\n", "unknown option funel"),
        ("funnel = \"yes\"\n", "funnel must be true or false"),
        (
            "https_port = 0\n",
            "https_port must be a port number from 1 to 65535",
        ),
    ] {
        let packaged = Tailscale::new(options);
        let mut plugin = packaged.start(ROLES[0]);
        packaged.scenario.finish(&mut plugin);
        let expected = format!(
            "its options in transport-tailscale.toml were not accepted; \
             the plugin says \"{says}\""
        );
        assert_eq!(sentence(&plugin), expected);
    }
}

/// OUT-01: the installed files run as nobody but their user, and the
/// program run by hand starts no provider, on `PATH` or anywhere.
#[test]
fn out_01_the_installed_plugin_does_nothing_by_hand_and_is_not_privileged() {
    let packaged = Tailscale::new("");
    let ours = fs::metadata(packaged.scenario.home()).unwrap().uid();
    for entry in fs::read_dir(packaged.scenario.version()).unwrap() {
        let metadata = entry.unwrap().metadata().unwrap();
        assert_eq!(metadata.permissions().mode() & 0o7022, 0);
        assert_eq!(metadata.uid(), ours);
    }
    let about = "climon2-transport-tailscale is a climon2 transport plugin: climon2 starts it.\n";
    for (arguments, said) in [(&[][..], about), (&["login"], about), (&["serve"], "")] {
        let output = Command::new(&packaged.executable)
            .args(arguments)
            .env("PATH", packaged.scenario.elsewhere())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), said);
        assert!(output.stderr.is_empty());
    }
    assert!(packaged.provider.calls().is_empty());
}

/// PLG-01: a file with the reserved name in the home's `plugins` folder is
/// never run, with the plugin in the version folder and without it.
#[test]
fn plg_01_a_reserved_name_is_run_from_the_version_folder_alone() {
    let packaged = Tailscale::new("");
    let scenario = &packaged.scenario;
    let plugins = scenario.plugins();
    scenario.stand_in.install(&plugins, "tailscale", EVERYTHING);
    let mut plugin = packaged.start(ROLES[0]);
    assert_eq!(packaged.reported(&mut plugin), CANNOT_YET);
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);

    fs::remove_file(&packaged.executable).unwrap();
    let plugin = packaged.start(ROLES[0]);
    assert_eq!(sentence(&plugin), "not installed");
    assert!(scenario.never_started());
}

/// Its host is killed and can say nothing: the plugin sees its input close
/// and is gone, on every system.
#[test]
fn a_packaged_plugin_ends_with_a_host_that_is_killed() {
    let packaged = Tailscale::new("");
    let host = Host::start(Host::command(&packaged.scenario, &["tailscale"]));
    assert_eq!(host.said, ["tailscale: loaded"]);
    assert_eq!(packaged.scenario.processes().len(), 1);
    host.signal("-KILL");
    wait_for("the plugin to be gone", || {
        packaged.scenario.processes().is_empty().then_some(())
    });
}
