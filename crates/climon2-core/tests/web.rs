//! #1325 (spec #1300, WCMD-01, Contract layer): what `c2 web` and `c2 w`
//! take, and the web monitor's place in a version folder. Every
//! expectation is written here from the command resolution (#1142, items
//! 1, 6 and 7), never taken from the code under test.
use climon2_core::{
    cli::{self, CliArgs, Problem},
    web::WebArgs,
};
use std::ffi::OsString;

fn parse(args: &[&str]) -> Result<CliArgs, cli::Usage> {
    CliArgs::parse(args.iter().map(OsString::from))
}

/// C1: `web` and its shortcut `w` run the web monitor, and take nothing
/// to do so but `--force` first.
#[test]
fn web_and_w_take_nothing_or_force() {
    for name in ["web", "w"] {
        assert_eq!(parse(&[name]).unwrap(), CliArgs::Web(WebArgs::Run));
        for force in ["--force", "-f"] {
            let (command, forced) = parse(&[name, force]).unwrap().unforced();
            assert_eq!((command, forced), (CliArgs::Web(WebArgs::Run), true));
        }
    }
    assert_eq!(WebArgs::parse([]).unwrap(), WebArgs::Run);
    assert_eq!(WebArgs::default(), WebArgs::Run);
    assert_eq!(WebArgs::Run.arguments(), Vec::<OsString>::new());
}

/// C6, C8: `pair` and its shortcut `p` pair a browser with the web monitor
/// that runs. The verb takes nothing yet, and is handed to the web
/// monitor's executable by its name.
#[test]
fn pair_and_p_are_the_verb_that_pairs_a_browser() {
    for name in ["web", "w"] {
        for verb in ["pair", "p"] {
            assert_eq!(parse(&[name, verb]).unwrap(), CliArgs::Web(WebArgs::Pair));
            let (command, forced) = parse(&[name, "-f", verb]).unwrap().unforced();
            assert_eq!((command, forced), (CliArgs::Web(WebArgs::Pair), true));
            let direct = WebArgs::parse([OsString::from(verb)]);
            assert_eq!(direct.unwrap(), WebArgs::Pair);
        }
    }
    assert_eq!(WebArgs::Pair.arguments(), [OsString::from("pair")]);
}

/// C1, C2, C4: `revoke` and its shortcut `r` take one browser, by its name
/// or its browser ID, as the user typed it, and nothing else: no
/// confirmation is asked, so there is no flag to skip one. What starts with
/// a hyphen is no browser: `--all` comes with its own ticket (#1357).
#[test]
fn revoke_and_r_take_one_browser() {
    for name in ["web", "w"] {
        for verb in ["revoke", "r"] {
            for browser in ["5f2c91ab", "My phone", "pair", "r", "a-b"] {
                let revoke = WebArgs::Revoke(browser.to_owned());
                assert_eq!(
                    parse(&[name, verb, browser]).unwrap(),
                    CliArgs::Web(revoke.clone())
                );
                let (command, forced) = parse(&[name, "-f", verb, browser]).unwrap().unforced();
                assert_eq!((command, forced), (CliArgs::Web(revoke.clone()), true));
                let direct = WebArgs::parse([verb, browser].map(OsString::from));
                assert_eq!(direct.unwrap(), revoke);
            }
        }
    }
    assert_eq!(
        WebArgs::Revoke("My phone".to_owned()).arguments(),
        ["revoke", "My phone"].map(OsString::from)
    );
}

/// C7: anything else is a usage error (2) that names the command, whether
/// `c2` reads it or the web monitor's executable is handed it.
#[test]
fn anything_else_is_a_usage_error_for_web() {
    for tail in [
        &["extra"][..],
        &[""],
        &["--force", "--force"],
        &["--force", "extra"],
        &["--help", "extra"],
        &["-z"],
        &["--listen", "127.0.0.1:7280"],
        &["pair", "extra"],
        &["pair", "pair"],
        &["pair", "--address", "http://localhost:7280"],
        &["Pair"],
        &["pa"],
        &["pairs"],
        &["unpair"],
        &["list"],
        &["revoke"],
        &["r"],
        &["revoke", "one", "two"],
        &["revoke", "--all"],
        &["revoke", "-a"],
        &["revoke", "-"],
        &["revoke", ""],
        &["revoke", "--", "5f2c91ab"],
        &["revoke", "-5f2c91ab"],
        &["revoked", "5f2c91ab"],
        &["pair", "revoke", "5f2c91ab"],
    ] {
        for name in ["web", "w"] {
            let args = [&[name][..], tail].concat();
            let usage = parse(&args).unwrap_err();
            assert_eq!(usage.exit_code(), 2, "{args:?}");
            assert_eq!(usage.command(), Some("web"), "{args:?}");
        }
    }
    for tail in [
        &["extra"][..],
        &[""],
        &["--force"],
        &["pair", "extra"],
        &["p", "p"],
        &["pai"],
        &["revoke"],
        &["revoke", "one", "two"],
        &["revoke", "--all"],
        &["r", "-x"],
    ] {
        let direct = WebArgs::parse(tail.iter().map(OsString::from));
        assert_eq!(direct.unwrap_err().exit_code(), 2, "{tail:?}");
    }
    assert_eq!(
        parse(&["web", "-z"]).unwrap_err().problem,
        Problem::UnknownFlag("-z".to_owned())
    );
    assert_eq!(
        cli::Usage::wrong("web").to_string(),
        "wrong arguments for 'web'"
    );
}

/// `c2 web --help`, `c2 w -h` and `c2 --help web` show the command's help,
/// which names its shortcut, its verbs and its one option.
#[test]
fn web_has_help() {
    for args in [&["web", "--help"][..], &["w", "-h"], &["--help", "web"]] {
        assert_eq!(parse(args).unwrap(), CliArgs::Help(Some("web")), "{args:?}");
    }
    let help = cli::help(Some("web"));
    assert!(help.starts_with("usage: c2 web [-f] [<verb>]\n"), "{help}");
    assert!(help.contains("Shortcut: c2 w\n"), "{help}");
    assert!(
        help.contains(
            "\nVerbs:\n  pair, p    Pair a browser with the running web monitor\n  \
             revoke, r  Revoke a paired browser, by its name or browser ID, or a passkey, by its \
             passkey ID\n             <browser-or-passkey>\n"
        ),
        "{help}"
    );
    let overview = cli::help(None);
    assert!(
        overview.contains(
            "\n  web, w      Run the web monitor on this machine's loopback addresses, or pair \
             or revoke a browser\n"
        ),
        "{overview}"
    );
}

/// Where the web monitor is and where it keeps its files, in the paths of
/// macOS and Linux.
#[cfg(unix)]
mod places {
    use climon2_core::layout::{ExecutableLayout, HomeLayout, VersionBinary};
    use std::path::Path;

    /// Programs and crates: the web monitor's executable is `climon2-web`, in
    /// the version folder beside the CLI that starts it.
    #[test]
    fn the_web_monitor_is_climon2_web_in_the_version_folder() {
        let layout =
            ExecutableLayout::from_cli_path(Path::new("/opt/climon2/1.2.3/climon2-cli")).unwrap();
        assert_eq!(
            layout.binary(layout.version(), VersionBinary::Web),
            Path::new("/opt/climon2/1.2.3/climon2-web")
        );
        let around = ExecutableLayout::from_binary_path(
            Path::new("/opt/climon2/1.2.3/climon2-web"),
            VersionBinary::Web,
        )
        .unwrap();
        assert_eq!(around, layout);
        let other = Path::new("/opt/climon2/1.2.3/climon2-relay");
        assert!(ExecutableLayout::from_binary_path(other, VersionBinary::Web).is_err());
    }

    /// Serving: the web monitor's files are in a folder of their own in the
    /// climon2 home.
    #[test]
    fn the_web_monitors_files_are_in_the_homes_web_folder() {
        let home = HomeLayout::at(Path::new("/home/u/.climon2")).unwrap();
        assert_eq!(home.web(), Path::new("/home/u/.climon2/web"));
    }
}
