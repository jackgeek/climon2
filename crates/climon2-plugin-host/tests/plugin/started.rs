//! PLG-06 at the Plugin layer: how a plugin's program is run, and that
//! every value its user wrote reaches it in a message body.
use crate::support::{LOADED, Scenario};
use climon2_core::plugin::PluginName;
use climon2_plugin_host::{
    Files, Launch, MOST_UNWRITTEN, Pipes, Places, Programs, Read, Role, Serving,
};
use climon2_plugin_stand_in::{Behaviour, EVERYTHING, wait_for};
use std::{collections::BTreeMap, fs, io::ErrorKind};

/// Characters a shell would act on, were there one.
const SHELL: &str = "$(touch made) `touch made` ; touch made | & > made < ' \" \\ * ~ $HOME";

#[test]
fn plg_06_a_plugin_is_run_directly_with_one_argument_and_its_users_environment() {
    let scenario = Scenario::installed();
    let (mut plugin, run) = scenario.loaded();
    let started = run.started();

    assert_eq!(started.arguments, ["serve"]);
    let hosts: BTreeMap<String, String> = std::env::vars_os()
        .map(|(name, value)| {
            let lossy = |text: std::ffi::OsString| text.to_string_lossy().into_owned();
            (lossy(name), lossy(value))
        })
        .collect();
    assert_eq!(started.environment, hosts);
    assert_eq!(started.working_directory, scenario.home());
    // Its three pipes, and nothing else of its host's. `windows.rs` holds
    // what that is on Windows.
    let descriptors = cfg!(unix).then(|| vec![0, 1, 2]);
    assert_eq!(started.descriptors, descriptors);

    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
}

/// The options and a relay's label hold what a shell would act on. Each
/// arrives as it was written, in a message, and nothing ran it.
#[test]
fn plg_06_every_variable_value_arrives_in_a_message_body() {
    let scenario = Scenario::installed();
    let options = format!("greeting = {}\n", toml_string(SHELL));
    fs::write(scenario.options(), options).unwrap();
    let (mut plugin, run) = scenario.loaded_for(Serving::Hub);
    assert_eq!(run.started().arguments, ["serve"]);

    let start = run.wait_for_message("start");
    assert_eq!(start["params"]["options"]["greeting"], SHELL);

    let mut host = plugin.host().unwrap();
    assert!(host.resolve(scenario.now, 1, "relay.example:4455", SHELL));
    let resolve = run.wait_for_message("resolve");
    assert_eq!(resolve["params"]["label"], SHELL);
    assert_eq!(resolve["params"]["address"], "relay.example:4455");

    assert_eq!(plugin.standing(), LOADED);
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
    let made = [scenario.home(), scenario.plugins()].map(|folder| folder.join("made"));
    assert!(made.iter().all(|file| !file.exists()));
}

/// What a plugin has not taken yet is kept to the last byte of the bound,
/// and one byte more is refused whole.
#[test]
fn a_program_is_owed_at_most_the_bound() {
    let scenario = Scenario::new();
    let files = Files {
        executable: scenario.install(EVERYTHING),
        metadata: scenario.metadata(),
    };
    let mut program = Programs::new(&scenario.layout()).launch(&files).unwrap();
    let error = program.write(&vec![b'x'; MOST_UNWRITTEN + 1]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
    program.write(&vec![b'x'; MOST_UNWRITTEN]).unwrap();
}

/// `text` as a TOML basic string.
fn toml_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// #2435: run by hand a plugin gets no argument, so it says what it is and
/// exits.
#[test]
fn issue2435_a_plugin_run_by_hand_gets_no_argument() {
    let scenario = Scenario::installed();
    let places = Places::new(&scenario.version(), &scenario.layout());
    let name = PluginName::parse("foo").unwrap();
    let files = places.load(&name, Role::Web).unwrap();
    let mut program = Programs::new(&scenario.layout()).by_hand(&files).unwrap();
    let mut printed = Vec::new();
    wait_for("the plugin to exit", || match program.read() {
        Read::Bytes(bytes) => {
            printed.extend(bytes);
            None
        }
        Read::Nothing => None,
        Read::Closed => Some(()),
    });
    let line = "climon2-transport-foo is a climon2 transport plugin: climon2 starts it.\n";
    assert_eq!(String::from_utf8(printed).unwrap(), line);
    let started = scenario.stand_in.wait_for_run(1).started();
    assert_eq!(started.arguments, [""; 0]);
    assert_eq!(started.working_directory, scenario.home());
}

/// #2435: what a plugin started and has not ended is counted, and the
/// plugin itself is not.
#[test]
fn issue2435_what_a_plugin_left_running_is_counted() {
    use climon2_plugin_host::Launch;
    let scenario = Scenario::installed();
    let places = Places::new(&scenario.version(), &scenario.layout());
    let name = PluginName::parse("foo").unwrap();
    let files = places.load(&name, Role::Web).unwrap();
    let mut programs = Programs::new(&scenario.layout());
    for (behaviour, left) in [
        (Behaviour::exact(), 0),
        (Behaviour::exact().with_child(), 1),
    ] {
        scenario.stand_in.next(behaviour);
        let program = programs.launch(&files).unwrap();
        let run = scenario.stand_in.wait_for_run(left + 1);
        if left > 0 {
            run.wait_for_child();
        }
        assert_eq!(program.left_running().unwrap(), left);
    }
}
