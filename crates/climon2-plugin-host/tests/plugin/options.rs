//! The Plugin layer of PLG-08: the options file reaches a real plugin
//! program whole, the same at every start of one host, and a file that
//! cannot be handed over keeps the program from being run.
use crate::support::{PORT, Scenario, seconds, sentence};
use climon2_plugin_host::{Serving, Standing};
use serde_json::json;
use std::fs;

const WEB: Serving = Serving::Web { port: PORT };

#[test]
fn plg_08_start_carries_the_whole_options_file_at_every_start_of_one_host() {
    let mut scenario = Scenario::installed();
    let written = "hostname = \"box\"\nport = 8443\n[tunnel]\npublic = false\n";
    fs::write(scenario.options(), written).unwrap();
    let (mut plugin, run) = scenario.loaded();
    let options = json!({"hostname": "box", "port": 8443, "tunnel": {"public": false}});
    let start = run.wait_for_message("start");
    assert_eq!(start["params"], json!({"port": PORT, "options": options}));

    // The user edits the file, and the plugin crashes.
    fs::write(scenario.options(), "hostname = \"other\"\n").unwrap();
    run.crash();
    scenario.until(&mut plugin, "the crash to be seen", |plugin, _| {
        matches!(plugin.standing(), Standing::Restarting(_))
    });
    scenario.later(seconds(1));
    scenario.load(&mut plugin);
    let again = scenario.stand_in.wait_for_run(2).wait_for_message("start");
    assert_eq!(again["params"]["options"], options);

    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
    // climon2 never changes the file.
    let held = fs::read_to_string(scenario.options()).unwrap();
    assert_eq!(held, "hostname = \"other\"\n");
}

/// With no options file `start` carries an empty object, a
/// `[transport.<name>]` table in `config.toml` is no options, and no file
/// is created.
#[test]
fn plg_08_no_options_file_is_an_empty_object() {
    let scenario = Scenario::installed();
    let config = "[transport.foo]\nhostname = \"box\"\n";
    fs::write(scenario.home().join("config.toml"), config).unwrap();
    let (mut plugin, run) = scenario.loaded();
    let start = run.wait_for_message("start");
    assert_eq!(start["params"]["options"], json!({}));
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
    assert!(!scenario.options().exists());
}

#[test]
fn plg_08_an_options_file_that_cannot_be_handed_over_keeps_the_plugin_from_starting() {
    let oversized = format!("a = 1\n#{}", "x".repeat(16_378));
    assert_eq!(oversized.len(), 16_385);
    let files = [
        oversized.as_str(),
        "a = ",
        "when = 1979-05-27\n",
        "much = nan\n",
        "much = inf\n",
        "much = 9007199254740993\n",
    ];
    for file in files {
        let scenario = Scenario::installed();
        fs::write(scenario.options(), file).unwrap();
        let plugin = scenario.start(WEB);
        let expected = "its options in transport-foo.toml were not accepted";
        assert_eq!(sentence(&plugin), expected, "{file:.20}");
        assert!(scenario.never_started());
        assert_eq!(fs::read_to_string(scenario.options()).unwrap(), file);
    }
}

#[cfg(unix)]
#[test]
fn plg_08_an_options_file_that_cannot_be_read_keeps_the_plugin_from_starting() {
    let scenario = Scenario::installed();
    fs::write(scenario.options(), "a = 1\n").unwrap();
    crate::system::mode(&scenario.options(), 0o000);
    let snapshot = climon2_plugin_host::Snapshot::take(&scenario.layout());
    crate::system::mode(&scenario.options(), 0o600);
    let plugin = scenario.start_with(&snapshot, WEB);
    assert_eq!(
        sentence(&plugin),
        "its options in transport-foo.toml were not accepted"
    );
    assert!(scenario.never_started());
}
