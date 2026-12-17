/// #17: usage errors do not touch home or logs and stay distinct from own
/// errors: the problem on one line, then how to use c2 and where to read
/// more.
#[test]
fn missing_command_is_usage_error() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_climon2-cli"))
        .env_remove("CLIMON2_SESSION_ID")
        .env_remove("CLIMON2_SESSION_DEPTH")
        .output()
        .expect("run CLI");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "climon2: error: no command given\nusage: c2 <command> [options]\nRun 'c2 --help' for more.\n"
    );
}

/// Bare `c2` inside a session first says which climon2 session it is
/// within, by its depth, then shows the usage error.
#[test]
fn missing_command_inside_a_session_names_its_depth_first() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_climon2-cli"))
        .env("CLIMON2_SESSION_ID", "550e8400-e29b-41d4-a716-446655440000")
        .env("CLIMON2_SESSION_DEPTH", "2")
        .output()
        .expect("run CLI");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Within 2nd climon2 session\nclimon2: error: no command given\nusage: c2 <command> [options]\nRun 'c2 --help' for more.\n"
    );
}

/// A usage error names its problem and the usage of the command it
/// concerns; what a user typed is shown escaped, on the problem's one line.
#[test]
fn a_usage_error_names_the_problem_and_the_command_usage() {
    for (args, expected) in [
        (
            &["relay", "-z"][..],
            "climon2: error: unknown option '-z' for 'relay'\nusage: c2 relay [-f] [-l <ip>:<port>]...\nRun 'c2 relay --help' for more.\n",
        ),
        (
            &["r", "--listen"],
            "climon2: error: option '--listen' needs a value <ip>:<port>\nusage: c2 relay [-f] [-l <ip>:<port>]...\nRun 'c2 relay --help' for more.\n",
        ),
        (
            &["list", "extra"],
            "climon2: error: wrong arguments for 'list'\nusage: c2 list [-f] [-j]\nRun 'c2 list --help' for more.\n",
        ),
        (
            &["frob\nbar"],
            "climon2: error: unknown command 'frob\\nbar'\nusage: c2 <command> [options]\nRun 'c2 --help' for more.\n",
        ),
        (
            &["-V"],
            "climon2: error: unknown option '-V'\nusage: c2 <command> [options]\nRun 'c2 --help' for more.\n",
        ),
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_climon2-cli"))
            .args(args)
            .env("CLIMON2_HOME", "relative/home/is/invalid")
            .output()
            .expect("run CLI");
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            expected,
            "{args:?}"
        );
    }
}

/// Help only alone: before exec's command, `-h` or `--help` is an unknown
/// option, a usage error before any home is touched.
#[test]
fn help_before_execs_command_is_an_unknown_option() {
    for flag in ["-h", "--help"] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_climon2-cli"))
            .args(["exec", flag, "true"])
            .env("CLIMON2_HOME", "relative/home/is/invalid")
            .output()
            .expect("run CLI");
        assert_eq!(output.status.code(), Some(2), "{flag}");
        assert!(output.stdout.is_empty(), "{flag}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!(
                "climon2: error: unknown option '{flag}' for 'exec'\nusage: c2 exec [-f] [-k] [-d] [-n] [-N <name>] [-c <color>] [-m <text>] [--] <command> [args...]\nRun 'c2 exec --help' for more.\n"
            ),
            "{flag}"
        );
    }
}

/// #17: help and version are presentation-only: exact stdout, status 0, no
/// home resolution. Help is the overview, or one command's with `-h` alone
/// after it.
#[test]
fn help_and_version_print_exact_presentation_without_home() {
    let version = format!("climon2 {}\n", env!("CARGO_PKG_VERSION"));
    let overview = climon2_core::cli::help(None) + "\n";
    let relay = climon2_core::cli::help(Some("relay")) + "\n";
    for (args, expected) in [
        (&["--help"][..], &overview),
        (&["-h"], &overview),
        (&["relay", "--help"], &relay),
        (&["r", "-h"], &relay),
        (&["-h", "r"], &relay),
        (&["--help", "relay"], &relay),
        (&["--version"], &version),
        (&["-v"], &version),
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_climon2-cli"))
            .args(args)
            .env("CLIMON2_HOME", "relative/home/is/invalid")
            .output()
            .expect("run CLI");
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            *expected,
            "{args:?}"
        );
        assert!(output.stderr.is_empty(), "{args:?}");
    }
    assert!(overview.starts_with("usage: c2 <command> [options]\n\nCommands:\n"));
    assert!(relay.contains("  -l, --listen <ip>:<port>  "), "{relay}");
}
