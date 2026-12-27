//! The Plugin layer of PLG-01, PLG-03 and PLG-04: the check before every
//! start on real files, with a real program that is never run when the
//! check refuses it. The other user's files of PLG-03 are the Host
//! layer's, where the test supplies each file's owner.
use crate::support::{LOADED, Scenario, sentence};
#[cfg(unix)]
use crate::{support::seconds, system::mode};
use climon2_plugin_host::Serving;
#[cfg(unix)]
use climon2_plugin_host::Standing;
use climon2_plugin_stand_in::EVERYTHING;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::{fs, path::Path};

const WEB: Serving = Serving::Web { port: 8080 };

/// The plugin `foo` is not loaded, with `expected` as the host's
/// sentence, and no program was run.
fn refused(scenario: &Scenario, serving: Serving, expected: &str) {
    let plugin = scenario.start(serving);
    assert_eq!(sentence(&plugin), expected);
    assert!(plugin.finished());
    assert!(scenario.never_started(), "{expected}");
}

/// Removes what is at `path` and makes a folder there.
fn folder_in_place_of(path: &Path) {
    fs::remove_file(path).unwrap();
    fs::create_dir(path).unwrap();
}

#[test]
fn plg_01_the_plugins_folder_is_never_created() {
    let scenario = Scenario::new();
    refused(&scenario, WEB, "not installed");
    assert!(!scenario.home().join("plugins").exists());
}

#[test]
fn plg_03_a_missing_file_leaves_the_plugin_not_loaded() {
    let scenario = Scenario::installed();
    fs::remove_file(scenario.metadata()).unwrap();
    refused(&scenario, WEB, "its metadata file is missing");

    let scenario = Scenario::new();
    let executable = scenario.install(EVERYTHING);
    fs::remove_file(executable).unwrap();
    refused(&scenario, WEB, "not installed");
}

#[test]
fn plg_03_a_directory_in_a_files_place_leaves_the_plugin_not_loaded() {
    let scenario = Scenario::new();
    folder_in_place_of(&scenario.install(EVERYTHING));
    refused(&scenario, WEB, "not a regular executable file");

    let scenario = Scenario::installed();
    folder_in_place_of(&scenario.metadata());
    refused(&scenario, WEB, "its metadata file cannot be read");
}

#[cfg(unix)]
#[test]
fn plg_03_a_plugin_that_is_not_executable_is_never_started() {
    let scenario = Scenario::new();
    mode(&scenario.install(EVERYTHING), 0o644);
    refused(&scenario, WEB, "not a regular executable file");
}

#[cfg(unix)]
#[test]
fn plg_03_a_file_or_folder_others_may_write_leaves_the_plugin_not_loaded() {
    for writable in [0o020, 0o002] {
        let scenario = Scenario::new();
        mode(&scenario.install(EVERYTHING), 0o755 | writable);
        refused(&scenario, WEB, "writable by group or others");

        let scenario = Scenario::installed();
        mode(&scenario.metadata(), 0o644 | writable);
        let expected = "its metadata file is writable by group or others";
        refused(&scenario, WEB, expected);

        let scenario = Scenario::installed();
        mode(&scenario.plugins(), 0o755 | writable);
        refused(&scenario, WEB, "in a directory writable by group or others");
        // The scenario's own folder is removable again.
        mode(&scenario.plugins(), 0o755);
    }
}

/// A symbolic link is resolved and its target is checked: one that passes
/// is run, and what is run is the file the check examined, not the link.
#[cfg(unix)]
#[test]
fn plg_03_a_link_to_a_file_that_passes_is_run() {
    let scenario = Scenario::new();
    let installed = scenario.install(EVERYTHING);
    // The stand-in takes its plugin's name from its file's, as it is run.
    let target = scenario.elsewhere().join(installed.file_name().unwrap());
    fs::rename(&installed, &target).unwrap();
    // The stand-in finds its test by where its file really is.
    scenario.stand_in.place(&target);
    symlink(&target, &installed).unwrap();

    let (mut plugin, run) = scenario.loaded();
    assert_eq!(run.started().program, target.canonicalize().unwrap());
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
}

#[cfg(unix)]
#[test]
fn plg_03_a_link_to_a_file_that_fails_is_never_started() {
    let scenario = Scenario::new();
    let installed = scenario.install(EVERYTHING);
    let target = scenario.elsewhere().join("target");
    fs::rename(&installed, &target).unwrap();
    scenario.stand_in.place(&target);
    mode(&target, 0o775);
    symlink(&target, &installed).unwrap();
    refused(&scenario, WEB, "writable by group or others");
}

/// The check runs again before a restart: a file damaged while the plugin
/// ran ends the restarts, and the damaged file is never run.
#[cfg(unix)]
#[test]
fn plg_03_the_check_runs_again_before_a_restart() {
    let mut scenario = Scenario::new();
    let executable = scenario.install(EVERYTHING);
    let (mut plugin, run) = scenario.loaded();

    mode(&executable, 0o775);
    run.crash();
    scenario.until(&mut plugin, "the crash to be seen", |plugin, _| {
        matches!(plugin.standing(), Standing::Restarting(_))
    });
    scenario.later(seconds(1));
    scenario.turn(&mut plugin);
    assert_eq!(sentence(&plugin), "writable by group or others");
    assert!(plugin.finished());
    assert_eq!(scenario.stand_in.runs().len(), 1);
}

#[test]
fn plg_04_a_metadata_file_that_cannot_be_used_leaves_the_plugin_not_loaded() {
    let oversized = format!("web = true\n#{}", "x".repeat(16_373));
    assert_eq!(oversized.len(), 16_385);
    for metadata in [oversized.as_str(), "web = "] {
        let scenario = Scenario::new();
        scenario.install(metadata);
        refused(&scenario, WEB, "its metadata file cannot be read");
    }
}

#[test]
fn plg_04_unknown_keys_in_the_metadata_file_are_ignored() {
    let scenario = Scenario::new();
    scenario.install("web = true\nshiny = \"very\"\n[later]\nkey = 1\n");
    let (mut plugin, _run) = scenario.loaded();
    assert_eq!(plugin.standing(), LOADED);
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
}

/// A plugin named for a role or end its file lacks is never started, even
/// though its program would have served it.
#[test]
fn plg_04_a_plugin_is_never_started_for_a_role_its_file_lacks() {
    let cases = [
        ("link = [\"hub\", \"relay\"]", WEB, "it has no web role"),
        (
            "web = true\nlink = [\"relay\"]",
            Serving::Hub,
            "it has no link role for a hub",
        ),
        (
            "web = true\nlink = [\"hub\"]",
            Serving::Relay { port: 4455 },
            "it has no link role for a relay",
        ),
    ];
    for (metadata, serving, expected) in cases {
        let scenario = Scenario::new();
        scenario.install(metadata);
        refused(&scenario, serving, expected);
    }
}
