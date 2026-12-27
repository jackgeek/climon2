//! climon2's own `devtunnel` plugin, packaged: the Plugin layer of DT-01
//! and DT-09, and of FP-01, FP-02, FP-04, FP-05, FP-07 and OUT-01 for it.
//! The host's real start code runs the executable a release ships from a
//! version folder, and only Microsoft's `devtunnel` program is a stand-in.
//! The plugin runs on the system's clock, so a test here waits for what it
//! says and never for a time; the times are held to in the plugin's own
//! tests.
use crate::{
    host_gone::{HUB, Host},
    packaged::{Packaged, SIGN_IN_NEEDED, Shown},
    support::{PORT, sentence},
    system,
};
use climon2_plugin_host::{Event, Reply, Report, Serving, Standing};
use climon2_plugin_stand_in::wait_for;
use climon2_provider_stand_in::{Program, ProviderStandIn};
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
};

const ROLES: [Serving; 3] = [
    Serving::Web { port: PORT },
    Serving::Relay { port: PORT },
    Serving::Hub,
];

/// What `devtunnel` says of itself in the roles that are not built yet
/// (#2422 and #2423).
const CANNOT_YET: &str = "it does not support this; \
                          the plugin says \"this climon2 cannot set up a dev tunnel yet\"";

const VERSION: &[&str] = &["--version"];
const USER: &[&str] = &["user", "show", "--json"];
const LOGIN: &[&str] = &["user", "login", "-d"];
const LOGIN_GITHUB: &[&str] = &["user", "login", "-d", "-g"];

/// The codes the scripts of the sign-in print: no log and no file of the
/// home may hold one.
const CODES: &[&str] = &["ABCD12345", "ABCD-1234"];

/// `devtunnel` packaged, with a stand-in that plays the version 1.0.2214,
/// `user` when it is asked who is signed in, and the sign-ins.
fn devtunnel(options: &str, user: &str) -> Packaged {
    let packaged = Packaged::new("devtunnel", Program::Devtunnel, options, CODES);
    packaged.plays(VERSION, "version");
    packaged.plays(USER, user);
    packaged.plays(LOGIN, "login-microsoft");
    packaged.plays(LOGIN_GITHUB, "login-github");
    packaged
}

/// What the user reads to sign in with a Microsoft account.
fn sign_in() -> Shown {
    Shown {
        text: "Sign in to dev tunnels with your Microsoft account: \
               open this address and enter the code."
            .to_owned(),
        url: Some("https://microsoft.com/devicelogin".to_owned()),
        code: Some("ABCD12345".to_owned()),
    }
}

/// Every run of the provider was one of `known`.
fn ran_only(packaged: &Packaged, known: &[&[&str]]) {
    for call in packaged.provider.calls() {
        let arguments = call.arguments();
        assert!(
            known.iter().any(|known| arguments == *known),
            "{arguments:?}"
        );
    }
}

/// FP-01: the plugin serves every role and end its metadata file states.
/// The hub end is up once a user is signed in; the others say that they
/// are not built, and run nothing.
#[test]
fn fp_01_the_packaged_devtunnel_is_loaded_in_every_role_and_end() {
    for serving in ROLES {
        let packaged = devtunnel("", "user-logged-in");
        let mut plugin = packaged.start(serving);
        let hub = serving == Serving::Hub;
        if hub {
            packaged.ready(&mut plugin);
        } else {
            assert_eq!(packaged.reported(&mut plugin), CANNOT_YET);
        }
        let program = system::as_a_plugin(&packaged.executable);
        assert_eq!(packaged.scenario.processes(), [program]);
        plugin.stop(packaged.scenario.now);
        packaged.scenario.finish(&mut plugin);
        assert_eq!(packaged.provider.calls().is_empty(), !hub);
        ran_only(&packaged, &[VERSION, USER]);
    }
}

/// FP-02 and DT-09: the user's options are accepted, and an unknown one, a
/// wrong type and a bad value are each named and stop the plugin.
#[test]
fn dt_09_the_users_options_are_accepted_and_a_bad_one_is_named() {
    let good = "account = \"github\"\nallow_anonymous = true\nlabel = \"work-laptop\"\n";
    let packaged = devtunnel(good, "user-logged-in");
    let mut plugin = packaged.start(ROLES[0]);
    assert_eq!(packaged.reported(&mut plugin), CANNOT_YET);
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);

    for (options, says) in [
        ("anonymous = true\n", "unknown option anonymous"),
        (
            "allow_anonymous = \"yes\"\n",
            "allow_anonymous must be true or false",
        ),
        ("account = 1\n", "account must be text that is not empty"),
        (
            "account = \"gitlab\"\n",
            "account must be microsoft or github",
        ),
        (
            "label = \"work laptop\"\n",
            "label must be 1 to 39 letters, digits, hyphens or underscores",
        ),
    ] {
        for serving in ROLES {
            let packaged = devtunnel(options, "user-logged-in");
            let mut plugin = packaged.start(serving);
            packaged.scenario.finish(&mut plugin);
            let expected = format!(
                "its options in transport-devtunnel.toml were not accepted; \
                 the plugin says \"{says}\""
            );
            assert_eq!(sentence(&plugin), expected);
            assert!(packaged.provider.calls().is_empty());
        }
    }
}

/// DT-01: signed out is `Sign-in needed`, with the address and the code in
/// one prompt of the host's. After a cancel the plugin stays in the state
/// and starts no other sign-in. A login made elsewhere brings it up. Exit
/// code 3 mid-run returns it to the state with one more prompt, which a
/// login withdraws. No relay is ever answered `not-signed-in`.
#[test]
fn dt_01_a_signed_out_user_is_signed_in_by_device_code_through_a_prompt() {
    let packaged = devtunnel("", "user-not-logged-in");
    let mut plugin = packaged.start(Serving::Hub);
    let (number, shown) = packaged.prompted(&mut plugin);
    assert_eq!(shown, sign_in());
    let login = packaged.provider.wait_for_call(LOGIN, 1);
    assert_eq!(login.arguments(), LOGIN);
    let refused = packaged.refused(&mut plugin, "joyful-horse-4mqvwdx.eun1");
    assert!(refused.contains("NotReady"), "{refused}");

    // The user backs out: the sign-in is gone, and the state stays.
    assert!(plugin.host().unwrap().answer(number, Reply::Cancelled));
    login.wait_for_end();
    assert_eq!(plugin.standing(), SIGN_IN_NEEDED);

    // Signed in with `devtunnel` itself, or by another instance.
    packaged.plays(USER, "user-logged-in");
    packaged.ready(&mut plugin);
    assert!(plugin.host().unwrap().prompt().is_none());
    assert_eq!(packaged.ran(LOGIN), 1);

    // The login runs out while the plugin runs.
    packaged.plays(USER, "user-login-required");
    let (_, shown) = packaged.prompted(&mut plugin);
    assert_eq!(shown, sign_in());
    let login = packaged.provider.wait_for_call(LOGIN, 2);
    login.release("signed-in");
    login.wait_for_end();
    packaged.plays(USER, "user-logged-in");
    packaged.withdrawn(&mut plugin, |_, events| events.contains(&Event::Ready));
    assert!(matches!(
        plugin.standing(),
        Standing::Running(Report::Up(_))
    ));

    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);
    assert_eq!(packaged.ran(LOGIN), 2);
    ran_only(&packaged, &[VERSION, USER, LOGIN]);
}

/// DT-01: a host with nowhere to prompt answers `unsupported`. The plugin
/// stays in `Sign-in needed`, leaves no sign-in running and starts no
/// other, also when a login comes and goes.
#[test]
fn dt_01_a_host_that_cannot_prompt_is_not_prompted_again() {
    let packaged = devtunnel("", "user-not-logged-in");
    let mut plugin = packaged.start(Serving::Hub);
    plugin.cannot_prompt();
    let scenario = &packaged.scenario;
    scenario.until(&mut plugin, "the sign-in to be ended", |_, _| {
        let calls = packaged.provider.calls();
        let mut logins = calls.iter().filter(|call| call.arguments() == LOGIN);
        logins.any(|login| login.end().is_some())
    });
    assert_eq!(plugin.standing(), SIGN_IN_NEEDED);
    assert!(plugin.host().unwrap().prompt().is_none());

    packaged.plays(USER, "user-logged-in");
    packaged.ready(&mut plugin);
    packaged.plays(USER, "user-not-logged-in");
    scenario.until(&mut plugin, "the login to be lost", |plugin, _| {
        plugin.standing() == SIGN_IN_NEEDED
    });
    packaged.plays(USER, "user-logged-in");
    packaged.ready(&mut plugin);
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
    assert_eq!(packaged.ran(LOGIN), 1);
}

/// DT-01: `account = "github"` signs in with `-g`, at GitHub's page.
#[test]
fn dt_01_a_github_account_signs_in_with_g() {
    let packaged = devtunnel("account = \"github\"\n", "user-not-logged-in");
    let mut plugin = packaged.start(Serving::Hub);
    let (_, shown) = packaged.prompted(&mut plugin);
    let github = Shown {
        text: "Sign in to dev tunnels with your GitHub account: \
               open this address and enter the code."
            .to_owned(),
        url: Some("https://github.com/login/device".to_owned()),
        code: Some("ABCD-1234".to_owned()),
    };
    assert_eq!(shown, github);
    let login = packaged.provider.wait_for_call(LOGIN_GITHUB, 1);
    assert_eq!(login.arguments(), LOGIN_GITHUB);
    // A sign-in that is still going on when its plugin is stopped ends
    // with it.
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);
    login.wait_for_end();
    ran_only(&packaged, &[VERSION, USER, LOGIN_GITHUB]);
}

/// FP-07: two plugins run for one home and wait for the same sign-in. The
/// login is completed through one; the other notices, withdraws its prompt
/// and ends the sign-in it had started. Neither holds a port or a lock the
/// other needs.
#[test]
fn fp_07_two_instances_for_one_home_and_a_sign_in_completed_by_one() {
    let packaged = devtunnel("", "user-not-logged-in");
    let mut plugins = [(); 2].map(|()| packaged.start(Serving::Hub));
    for plugin in &mut plugins {
        assert_eq!(packaged.prompted(plugin).1, sign_in());
    }
    let logins = [1, 2].map(|nth| packaged.provider.wait_for_call(LOGIN, nth));
    logins[0].release("signed-in");
    logins[0].wait_for_end();
    packaged.plays(USER, "user-logged-in");
    for plugin in &mut plugins {
        packaged.withdrawn(plugin, |_, events| events.contains(&Event::Ready));
    }
    logins[1].wait_for_end();
    for plugin in &mut plugins {
        plugin.stop(packaged.scenario.now);
        packaged.scenario.finish(plugin);
    }
    assert_eq!(packaged.ran(LOGIN), 2);
}

/// FP-04 and DT-09, but for the 60 seconds, which are the plugin's own
/// tests': the sentence the user reads of a `devtunnel` older than
/// 1.0.2214.
#[test]
fn dt_09_a_program_that_is_too_old_is_told_with_what_to_do() {
    let packaged = devtunnel("", "user-logged-in");
    packaged.plays(VERSION, "version-too-old");
    let mut plugin = packaged.start(Serving::Hub);
    let why = packaged.reported(&mut plugin);
    let begins = "the program it drives is missing or too old; \
                  the plugin says \"devtunnel is version 1.0.2213, older than 1.0.2214; install";
    assert!(why.starts_with(begins), "{why}");
    assert!(why.contains("set the option program"), "{why}");
    assert!(why.chars().count() <= 500 && !why.contains('|'), "{why}");
    let refused = packaged.refused(&mut plugin, "joyful-horse-4mqvwdx.eun1");
    assert!(refused.contains("NotReady"), "{refused}");
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);
    ran_only(&packaged, &[VERSION]);
}

/// FP-05: a plugin whose options name no program finds the one on `PATH`,
/// and never the one in its working directory, which is the home. Its host
/// is then killed while the program runs, and both are gone.
#[test]
fn fp_05_devtunnel_is_found_on_path_and_ends_with_a_host_that_is_killed() {
    let packaged = devtunnel("", "user-logged-in");
    let scenario = &packaged.scenario;
    fs::remove_file(scenario.home().join("transport-devtunnel.toml")).unwrap();
    let decoy = ProviderStandIn::install(Program::Devtunnel, &scenario.home());
    let hangs = r#"{"program": "devtunnel", "source": {"by-hand": "a hung program"},
        "run": [], "then": "stays"}"#;
    let provider = &packaged.provider;
    let hangs = climon2_provider_stand_in::Script::parse(hangs).unwrap();
    provider.answer(USER, hangs);
    let mut command = Host::command(scenario, &["devtunnel"]);
    let path = [PathBuf::from("."), scenario.elsewhere()];
    command
        .env("PATH", env::join_paths(path).unwrap())
        .env(HUB, "1");
    let host = Host::start(command);
    let call = provider.wait_for_call(USER, 1);
    host.kill();
    call.wait_for_end();
    wait_for("the plugin to be gone", || {
        scenario.processes().is_empty().then_some(())
    });
    assert!(decoy.calls().is_empty());
}

/// OUT-01: the installed files run as nobody but their user.
#[cfg(unix)]
#[test]
fn out_01_the_installed_devtunnel_is_not_privileged() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let packaged = devtunnel("", "user-not-logged-in");
    let ours = fs::metadata(packaged.scenario.home()).unwrap().uid();
    for entry in fs::read_dir(packaged.scenario.version()).unwrap() {
        let metadata = entry.unwrap().metadata().unwrap();
        assert_eq!(metadata.permissions().mode() & 0o7022, 0);
        assert_eq!(metadata.uid(), ours);
    }
}

/// OUT-01: the program run by hand starts no provider, on `PATH` or anywhere, and
/// prints nothing but the one line that says what it is.
#[test]
fn out_01_the_installed_devtunnel_does_nothing_by_hand() {
    let packaged = devtunnel("", "user-not-logged-in");
    let about = "climon2-transport-devtunnel is a climon2 transport plugin: climon2 starts it.\n";
    let arguments: [(&[&str], &str); 4] = [
        (&[], about),
        (&["user", "login", "-d"], about),
        (&["login"], about),
        (&["serve"], ""),
    ];
    for (arguments, said) in arguments {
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
