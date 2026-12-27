//! climon2's own `ngrok` plugin, packaged: the Plugin layer of NG-01 and
//! NG-03, and of FP-01, FP-02, FP-04, FP-05, FP-07 and OUT-01 for it. The
//! host's real start code runs the executable a release ships from a
//! version folder, and only the `ngrok` program is a stand-in. The plugin
//! runs on the system's clock, so a test here waits for what it says and
//! never for a time; the times are held to in the plugin's own tests.
use crate::{
    host_gone::Host,
    packaged::{Packaged, SIGN_IN_NEEDED, Shown},
    support::{Kept, PORT, sentence},
};
use climon2_plugin_host::{Answer, Event, PromptNumber, Reply, Serving};
use climon2_plugin_stand_in::wait_for;
use climon2_provider_stand_in::{Program, ProviderStandIn};
use std::{
    env, fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// The roles and ends the plugin has.
const ROLES: [Serving; 2] = [Serving::Web { port: PORT }, Serving::Relay { port: PORT }];

/// What it says once ngrok has a login, until an endpoint is built (#2427
/// and #2428).
const CANNOT_YET: &str = "it does not support this; \
                          the plugin says \"this climon2 cannot open an ngrok endpoint yet\"";

const VERSION: &[&str] = &["version"];
const START: &[&str] = &["start", "--none", "--log", "stdout", "--log-format", "json"];
const SAVE: &[&str] = &["config", "add-authtoken"];

/// The authtoken every test here pastes. It is invented, and the scripts of
/// a failure and of a save repeat it, as ngrok might.
const TOKEN: &str = "2pastedInvented_Token00";

const MISSING: &str = "ngrok has no authtoken.";
const MALFORMED: &str = "The authtoken is malformed: it is not in the form of one.";
const REVOKED: &str = "The authtoken is not valid: it was reset or revoked.";

/// `ngrok` packaged, with a stand-in that plays the version 3.39.14, `start`
/// when it is started and a save, and with a home of its own in which ngrok
/// keeps its configuration.
fn ngrok(options: &str, start: &str) -> Packaged {
    let packaged = unsurrounded(options, start);
    let home = settings(&packaged);
    packaged.surrounded(&[("HOME", &home), ("XDG_CONFIG_HOME", &home)]);
    packaged
}

fn unsurrounded(options: &str, start: &str) -> Packaged {
    let packaged = Packaged::new("ngrok", Program::Ngrok, options, &[TOKEN]);
    packaged.plays(VERSION, "version");
    packaged.plays(START, start);
    packaged.plays(SAVE, "save");
    packaged
}

/// The folder that is the home of the plugin's user.
fn settings(packaged: &Packaged) -> PathBuf {
    packaged.scenario.elsewhere().join("user")
}

/// ngrok's configuration file changes, wherever this system has it.
fn configuration_changes(packaged: &Packaged) {
    for folder in ["ngrok", "Library/Application Support/ngrok"] {
        let folder = settings(packaged).join(folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("ngrok.yml"), "a token").unwrap();
    }
}

/// The question a login that is `wrong` brings.
fn asked_for(packaged: &Packaged, plugin: &mut Kept, wrong: &str) -> PromptNumber {
    let (number, text) = packaged.asked(plugin);
    let expected = format!(
        "{wrong} Copy yours from https://dashboard.ngrok.com/get-started/your-authtoken \
         and paste it here. ngrok saves it in its own configuration; climon2 does not keep it."
    );
    assert_eq!(text, expected);
    number
}

fn answers(plugin: &mut Kept, number: PromptNumber, reply: Reply) {
    assert!(plugin.host().unwrap().answer(number, reply));
}

fn stops(packaged: &Packaged, plugin: &mut Kept) {
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(plugin);
}

fn holds(arguments: &[String], words: &[&str]) -> bool {
    arguments.len() >= words.len() && arguments.iter().zip(words).all(|(is, word)| is == word)
}

/// Every run of the provider was one the plugin may make, and only a save
/// was given the token: `saves` of them.
fn ran_only(packaged: &Packaged, saves: usize) {
    let mut saved = 0;
    for call in packaged.provider.calls() {
        let arguments = call.arguments();
        if holds(&arguments, SAVE) {
            assert_eq!(arguments, [SAVE, &[TOKEN]].concat());
            saved += 1;
        } else {
            let known = arguments == VERSION || holds(&arguments, START);
            assert!(known, "{arguments:?}");
            assert!(!arguments.concat().contains(TOKEN), "{arguments:?}");
        }
    }
    assert_eq!(saved, saves);
}

/// FP-01: the plugin serves each role its metadata file states. Named for a
/// hub, which it does not claim, it is `Not loaded` and never started.
#[test]
fn fp_01_the_packaged_ngrok_is_loaded_in_its_roles_and_never_for_a_hub() {
    for serving in ROLES {
        let packaged = ngrok("", "start-signed-in");
        let mut plugin = packaged.start(serving);
        assert_eq!(packaged.reported(&mut plugin), CANNOT_YET);
        assert!(plugin.host().unwrap().prompt().is_none());
        stops(&packaged, &mut plugin);
        ran_only(&packaged, 0);
    }
    let packaged = ngrok("", "start-signed-in");
    let plugin = packaged.start(Serving::Hub);
    assert_eq!(sentence(&plugin), "it has no link role for a hub");
    assert!(packaged.scenario.processes().is_empty());
    assert!(packaged.provider.calls().is_empty());
}

/// FP-02 and NG-03: the user's options are accepted, and an unknown one, a
/// wrong type and a bad value are each named and stop the plugin before it
/// runs anything.
#[test]
fn ng_03_the_users_options_are_accepted_and_a_bad_one_is_named() {
    let good = "domain = \"example.ngrok.app\"\ntcp_address = \"1.tcp.ngrok.io:12345\"\n\
                allow_emails = [\"ada@example.com\"]\npublic = true\n";
    let packaged = ngrok(good, "start-signed-in");
    let mut plugin = packaged.start(ROLES[0]);
    assert_eq!(packaged.reported(&mut plugin), CANNOT_YET);
    stops(&packaged, &mut plugin);
    ran_only(&packaged, 0);

    let emails = "allow_emails must be a list of plain email addresses, such as you@example.com";
    for (options, says) in [
        (
            "oauth_provider = \"google\"\n",
            "unknown option oauth_provider",
        ),
        ("authtoken = \"x\"\n", "unknown option authtoken"),
        ("config = \"/tmp/x\"\n", "unknown option config"),
        ("public = \"yes\"\n", "public must be true or false"),
        (
            "domain = \"--config\"\n",
            "domain must be a host name alone, such as example.ngrok.app",
        ),
        (
            "tcp_address = \"1.tcp.ngrok.io\"\n",
            "tcp_address must be a host name and a port, such as 1.tcp.ngrok.io:12345",
        ),
        (
            "allow_emails = []\n",
            "allow_emails must be a list of one text or more, none empty",
        ),
        ("allow_emails = [\"a'b@example.com\"]\n", emails),
        ("allow_emails = ['a\"b@example.com']\n", emails),
        ("allow_emails = ['a\\b@example.com']\n", emails),
    ] {
        for serving in ROLES {
            let packaged = ngrok(options, "start-signed-in");
            let mut plugin = packaged.start(serving);
            packaged.scenario.finish(&mut plugin);
            let expected = format!(
                "its options in transport-ngrok.toml were not accepted; \
                 the plugin says \"{says}\""
            );
            assert_eq!(sentence(&plugin), expected);
            assert!(packaged.provider.calls().is_empty());
        }
    }
}

/// NG-01: no authtoken, then a malformed one, then a revoked one, then a
/// good one. Each is asked for once in a hidden prompt that says which, and
/// saved by ngrok's own command. The blanket checks find it in no log and in
/// no file of the home.
#[test]
fn ng_01_an_authtoken_is_asked_for_until_ngrok_has_a_good_one() {
    for serving in ROLES {
        let packaged = ngrok("", "start-no-token");
        let mut plugin = packaged.start(serving);
        for (wrong, next) in [
            (MISSING, "start-malformed"),
            (MALFORMED, "start-revoked"),
            (REVOKED, "start-signed-in"),
        ] {
            let number = asked_for(&packaged, &mut plugin, wrong);
            packaged.plays(START, next);
            answers(
                &mut plugin,
                number,
                Reply::Line(Answer::line(TOKEN).unwrap()),
            );
        }
        assert_eq!(packaged.reported(&mut plugin), CANNOT_YET);
        stops(&packaged, &mut plugin);
        ran_only(&packaged, 3);
    }
}

/// NG-01: after a cancel the plugin stays in `Sign-in needed` and does not
/// ask again. A token the user saves with ngrok itself is noticed.
#[test]
fn ng_01_a_cancelled_prompt_leaves_sign_in_needed_until_a_token_is_saved() {
    let packaged = ngrok("", "start-no-token");
    let mut plugin = packaged.start(ROLES[1]);
    let number = asked_for(&packaged, &mut plugin, MISSING);
    answers(&mut plugin, number, Reply::Cancelled);
    // Still none: the change brings a start, and no prompt.
    configuration_changes(&packaged);
    let scenario = &packaged.scenario;
    let events = scenario.until(&mut plugin, "ngrok to be started again", |_, _| {
        packaged
            .provider
            .calls()
            .iter()
            .filter(|call| holds(&call.arguments(), START))
            .count()
            > 1
    });
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Prompted(_)))
    );
    assert_eq!(plugin.standing(), SIGN_IN_NEEDED);
    assert!(plugin.host().unwrap().prompt().is_none());
    stops(&packaged, &mut plugin);
    ran_only(&packaged, 0);
}

/// NG-01: a host with nowhere to prompt answers `unsupported`, and the
/// plugin asks no more.
#[test]
fn ng_01_a_host_that_cannot_prompt_is_not_prompted_again() {
    let packaged = ngrok("", "start-no-token");
    let mut plugin = packaged.start(ROLES[1]);
    plugin.cannot_prompt();
    packaged
        .scenario
        .until(&mut plugin, "the state", |plugin, _| {
            plugin.standing() == SIGN_IN_NEEDED
        });
    packaged.plays(START, "start-signed-in");
    configuration_changes(&packaged);
    assert_eq!(packaged.reported(&mut plugin), CANNOT_YET);
    assert!(plugin.host().unwrap().prompt().is_none());
    stops(&packaged, &mut plugin);
    ran_only(&packaged, 0);
}

/// NG-01: ngrok takes `NGROK_AUTHTOKEN` from the environment climon2 passes
/// on. A good one needs no prompt; of a bad one the user is told where it
/// comes from.
#[test]
fn ng_01_the_environment_variable_works() {
    const VARIABLE: &str = "NGROK_AUTHTOKEN";
    let start = |script: &str| {
        let packaged = unsurrounded("", script);
        let home = settings(&packaged);
        let token = Path::new(TOKEN);
        let variables = [
            ("HOME", &*home),
            ("XDG_CONFIG_HOME", &*home),
            (VARIABLE, token),
        ];
        packaged.surrounded(&variables);
        packaged
    };
    let packaged = start("start-signed-in");
    let mut plugin = packaged.start(ROLES[0]);
    assert_eq!(packaged.reported(&mut plugin), CANNOT_YET);
    let call = packaged.provider.wait_for_call(START, 1);
    assert_eq!(call.environment(VARIABLE).as_deref(), Some(TOKEN));
    stops(&packaged, &mut plugin);
    ran_only(&packaged, 0);

    let packaged = start("start-revoked");
    let mut plugin = packaged.start(ROLES[0]);
    let (_, Shown { text, url, code }) = packaged.prompted(&mut plugin);
    assert!(text.starts_with(REVOKED), "{text}");
    assert!(text.contains(VARIABLE) && !text.contains(TOKEN), "{text}");
    assert_eq!((url, code), (None, None));
    stops(&packaged, &mut plugin);
    ran_only(&packaged, 0);
}

/// FP-07: two plugins run for one home and wait for the same token. It is
/// pasted into one; the other notices that ngrok's configuration changed and
/// withdraws its prompt. Neither holds a port or a lock the other needs.
#[test]
fn fp_07_two_instances_for_one_home_and_a_token_pasted_into_one() {
    let packaged = ngrok("", "start-no-token");
    let mut plugins = [(); 2].map(|()| packaged.start(ROLES[1]));
    let [first, _] = [0, 1].map(|at| asked_for(&packaged, &mut plugins[at], MISSING));
    packaged.plays(START, "start-signed-in");
    answers(
        &mut plugins[0],
        first,
        Reply::Line(Answer::line(TOKEN).unwrap()),
    );
    assert_eq!(packaged.reported(&mut plugins[0]), CANNOT_YET);
    // As the real program does when it saves one.
    configuration_changes(&packaged);
    packaged.withdrawn(&mut plugins[1], |_, _| true);
    assert_eq!(packaged.reported(&mut plugins[1]), CANNOT_YET);
    for plugin in &mut plugins {
        stops(&packaged, plugin);
    }
    ran_only(&packaged, 1);
}

/// FP-04, but for the 60 seconds, which are the plugin's own tests': the
/// sentence the user reads of an `ngrok` older than 3.39.14.
#[test]
fn fp_04_a_program_that_is_too_old_is_told_with_what_to_do() {
    let packaged = ngrok("", "start-signed-in");
    packaged.plays(VERSION, "version-too-old");
    let mut plugin = packaged.start(ROLES[0]);
    let why = packaged.reported(&mut plugin);
    let begins = "the program it drives is missing or too old; \
                  the plugin says \"ngrok is version 3.39.13, older than 3.39.14; ";
    assert!(why.starts_with(begins), "{why}");
    assert!(why.contains("set the option program"), "{why}");
    assert!(why.chars().count() <= 500 && !why.contains('|'), "{why}");
    stops(&packaged, &mut plugin);
    assert_eq!(packaged.provider.calls().len(), 1);
}

/// FP-05: a plugin whose options name no program finds the one on `PATH`,
/// and never the one in its working directory, which is the home. Its host
/// is then killed while the program runs, and both are gone.
#[test]
fn fp_05_ngrok_is_found_on_path_and_ends_with_a_host_that_is_killed() {
    let packaged = ngrok("", "start-signed-in");
    let scenario = &packaged.scenario;
    fs::remove_file(scenario.home().join("transport-ngrok.toml")).unwrap();
    let decoy = ProviderStandIn::install(Program::Ngrok, &scenario.home());
    let hangs = r#"{"program": "ngrok", "source": {"by-hand": "a hung program"},
        "run": [], "then": "stays"}"#;
    let hangs = climon2_provider_stand_in::Script::parse(hangs).unwrap();
    packaged.provider.answer(START, hangs);
    let mut command = Host::command(scenario, &["ngrok"]);
    let path = [PathBuf::from("."), scenario.elsewhere()];
    command.env("PATH", env::join_paths(path).unwrap());
    let host = Host::start(command);
    let call = packaged.provider.wait_for_call(START, 1);
    host.signal("-KILL");
    call.wait_for_end();
    wait_for("the plugin to be gone", || {
        scenario.processes().is_empty().then_some(())
    });
    assert!(decoy.calls().is_empty());
}

/// OUT-01: the installed files run as nobody but their user, and the program
/// run by hand starts no provider, on `PATH` or anywhere, and prints nothing
/// but the one line that says what it is.
#[test]
fn out_01_the_installed_ngrok_does_nothing_by_hand_and_is_not_privileged() {
    let packaged = unsurrounded("", "start-no-token");
    let ours = fs::metadata(packaged.scenario.home()).unwrap().uid();
    for entry in fs::read_dir(packaged.scenario.version()).unwrap() {
        let metadata = entry.unwrap().metadata().unwrap();
        assert_eq!(metadata.permissions().mode() & 0o7022, 0);
        assert_eq!(metadata.uid(), ours);
    }
    let about = "climon2-transport-ngrok is a climon2 transport plugin: climon2 starts it.\n";
    let arguments: [(&[&str], &str); 4] = [
        (&[], about),
        (&["config", "add-authtoken", TOKEN], about),
        (&["start"], about),
        (&["serve"], ""),
    ];
    for (arguments, said) in arguments {
        let output = Command::new(&packaged.executable)
            .args(arguments)
            .env("PATH", packaged.scenario.elsewhere())
            .env("NGROK_AUTHTOKEN", TOKEN)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), said);
        assert!(output.stderr.is_empty());
    }
    assert!(packaged.provider.calls().is_empty());
}
