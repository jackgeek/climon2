//! #1352 (spec #1300): what `c2 web` says of its addresses when it starts,
//! and the flags that replace a setting for one run, at the Web layer:
//! the packaged web monitor started by `c2 web`. The scenarios are rows of
//! the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`): WREQ-06 and WCMD-09.
//!
//! No transport plugin can be installed in this release. The halves of both
//! rows that need a plugin's report run on a test build, whose transport is
//! a file that lists addresses and says nothing of who reads or reaches
//! them; a release archive has none. The sentences for a plugin that does say
//! are proven at Contract (`climon2-web`'s `src/described.rs` and
//! `src/transport.rs`).
//!
//! Every expectation is written here from those rows and from resolutions
//! #235 (item 10), #1014 (item 31), #938 (item 34) and #1142 (items 6 and
//! 18), never taken from the code under test.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    browser::{Request, Visitor},
    web::{self, WebMonitor},
};
use std::{fs, path::PathBuf};
use support::{
    Package,
    library::archive,
    web::{config as web_config, listing, refusal, refused, unhurried, unhurried_command},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

const OK: &str = "200 OK";
const WRONG_ADDRESS: &str = "421 Misdirected Request";

/// Under an address the user listed: resolution #938, item 34, for what
/// is not known, and what the web monitor cannot tell (ADR 0017).
const LISTED: [&str; 2] = [
    "c2 web:       Treat this address as readable and changeable by a third party.",
    "c2 web:       The web monitor cannot tell whether this address is open to anyone; only a \
     paired browser gets in.",
];

/// Under an address that a transport reported and said nothing more of: the
/// worst sentence of each fact (#938, item 34).
const REPORTED: [&str; 2] = [
    LISTED[0],
    "c2 web:       Anyone who knows this address can reach it; only a paired browser gets in.",
];

/// What stops `c2 web` when its transport names no installed plugin.
fn not_installed(name: &str) -> String {
    format!(
        "climon2: error: no transport plugin named \"{name}\" is installed (the web.transport \
         setting, or --transport, names it; \"none\" starts no transport)\n"
    )
}

fn config_file(package: &Package) -> PathBuf {
    package.isolation.climon2_home().join("config.toml")
}

/// The status of the page asked for at `host` on the web monitor's own
/// loopback address.
fn page_at(web: &WebMonitor, host: &str) -> String {
    let visitor = Visitor::at(web.addresses()[0]);
    visitor.ask(&Request::new("GET", "/").host(host)).status
}

/// The lines a web monitor printed that stopped on Ctrl+C,
/// without their dates, after the line that it listens and before the
/// line of notifications and the line that it stopped.
fn said_of_addresses(web: WebMonitor) -> Vec<String> {
    let (port, last) = (web.port(), web.last_line());
    let stopped = web.stop(web::INTERRUPT);
    assert_eq!(stopped.status.code(), Some(130));
    assert_eq!(String::from_utf8(stopped.stderr).unwrap(), "");
    let mut lines = web::lines(&stopped.stdout);
    assert_eq!(lines.remove(0), web::start_line(port));
    assert_eq!(lines.pop().as_deref(), Some(last.as_str()));
    // What it says of notifications follows what it says of addresses.
    assert_eq!(lines.pop().as_deref(), Some(web::NOTIFICATIONS_LINE));
    lines
}

/// WREQ-06 (R10, A31), with no public address: the web monitor starts,
/// names `localhost` at its port, says what it cannot tell of that
/// address, and gives the advice to stop the transport when the web
/// monitor stops.
#[test]
fn wreq_06_with_no_public_address_c2_web_names_localhost_and_gives_the_advice() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let port = web.port();
    assert_eq!(page_at(&web, "localhost"), OK);
    let [address, forwarded] = web::localhost_lines(port);
    assert_eq!(
        said_of_addresses(web),
        [address, forwarded, web::ADVICE_LINE.to_owned()]
    );
    package.isolation.assert_clean();
}

/// WREQ-06 (R10, A31), with public addresses and the one transport this
/// release knows, `none`, named or left out: the web monitor always
/// starts, and serves each address. For each public address it prints
/// who can read its traffic: of an address the user listed it knows
/// nothing, so it says to treat it as readable and changeable by a third
/// party, and that it cannot tell whether the address is open to anyone.
/// It prints the advice last.
#[test]
fn wreq_06_c2_web_says_who_can_read_the_traffic_of_each_public_address() {
    let package = Package::new();
    let listed = [
        "https://web.example.com".to_owned(),
        "https://tunnel.example.net:8443".to_owned(),
    ];
    for transport in ["", "\nweb.transport = \"none\""] {
        let web = unhurried(&package, &format!("{}{transport}", listing(&listed)));
        for host in ["web.example.com", "tunnel.example.net:8443", "localhost"] {
            assert_eq!(page_at(&web, host), OK, "{host}");
        }
        let [address, forwarded] = web::localhost_lines(web.port());
        assert_eq!(
            said_of_addresses(web),
            [
                address.as_str(),
                forwarded.as_str(),
                "c2 web:   https://web.example.com",
                LISTED[0],
                LISTED[1],
                "c2 web:   https://tunnel.example.net:8443",
                LISTED[0],
                LISTED[1],
                web::ADVICE_LINE,
            ],
            "{transport:?}"
        );
    }
    package.isolation.assert_clean();
}

/// WREQ-06 (R10): `c2 web` starts whatever transport the user chose. A
/// `web.transport`, or a `--transport`, that names no installed plugin
/// stops it at start with a climon2 error that names the setting, and
/// nothing is served. No plugin can be installed yet, so every name but
/// `none` is such a name. `--transport none` in place of such a setting
/// starts.
#[test]
fn wreq_06_a_transport_that_is_not_installed_stops_c2_web_naming_the_setting() {
    let package = Package::new();
    let state = web::state_file(&package.isolation.climon2_home());
    for name in ["tailscale", "devtunnel", "ngrok", "ssh", "mytunnel"] {
        let setting = format!("web.transport = \"{name}\"\n");
        for (args, config) in [
            (&["web"][..], setting.as_str()),
            (&["web", "--transport", name], ""),
            (&["w", "-t", name], "web.transport = \"none\"\n"),
        ] {
            let said = refusal(&refused(&package, args, config));
            assert_eq!(said, not_installed(name), "{args:?} {config:?}");
            assert!(!state.exists(), "{args:?} {config:?}");
            assert_eq!(fs::read_to_string(config_file(&package)).unwrap(), config);
        }
    }
    let command = unhurried_command(&package, &["web", "-t", "none"]);
    let named = |port| format!("web.port = {port}\nweb.transport = \"tailscale\"\n");
    let web = WebMonitor::start_on_free_port(&package.isolation, &command, named)
        .unwrap_or_else(|refused| panic!("c2 web -t none did not start: {refused:?}"));
    let file = fs::read_to_string(config_file(&package)).unwrap();
    assert_eq!(file, named(web.port()), "the setting is as it was");
    web.stopped();
    package.isolation.assert_clean();
}

/// How many ports are tried before a start that finds each one taken is
/// given up.
const TRIES: usize = 5;

/// `c2 web` with `--port` and a port that was free a moment ago, in its
/// long or its short form, and then what `flags` gives, in a home whose
/// `config.toml` is as it is.
fn started_on_flag_port(package: &Package, short: bool, flags: &[&str]) -> WebMonitor {
    let mut last = None;
    for _ in 0..TRIES {
        let port = web::taken_port().0.to_string();
        let flag = if short { "-p" } else { "--port" };
        let args = [&["web", flag, port.as_str()][..], flags].concat();
        let command = unhurried_command(package, &args);
        match WebMonitor::start(&package.isolation, &command) {
            Ok(web) => {
                assert_eq!(web.port().to_string(), port, "{args:?}");
                return web;
            }
            Err(refused) => last = Some(refused),
        }
    }
    panic!("c2 web --port did not start: {last:?}");
}

/// WCMD-09 (C6): `-p`, `-a` and `-t`, in their short and their long
/// forms, each replace their setting for that run. The web monitor
/// listens on the flag's port and serves the flags' addresses, and none
/// of the file's. Nothing is written to `config.toml`: it is byte for
/// byte as it was, and where there was none, none is made. The next run,
/// with no flag, is as the file has it.
#[test]
fn wcmd_09_each_flag_replaces_its_setting_for_that_run_and_nothing_is_written() {
    let package = Package::new();
    let file = config_file(&package);
    for short in [false, true] {
        let (address, transport) = if short {
            ("-a", "-t")
        } else {
            ("--address", "--transport")
        };
        let flags = [
            address,
            "https://flag.example",
            transport,
            "none",
            address,
            "https://other.example:8443",
        ];

        // A file that names another port, another address and a transport
        // that is not installed.
        let filed_port = web::taken_port().0;
        let config = format!(
            "# mine\nweb.port = {filed_port}\nweb.addresses = [\"https://file.example\"]\n\
             web.transport = \"tailscale\"\n"
        );
        fs::write(&file, &config).unwrap();
        let web = started_on_flag_port(&package, short, &flags);
        assert_ne!(web.port(), filed_port);
        assert_eq!(web.listeners(), web.addresses());
        for host in ["flag.example", "other.example:8443", "localhost"] {
            assert_eq!(page_at(&web, host), OK, "{host}");
        }
        assert_eq!(page_at(&web, "file.example"), WRONG_ADDRESS);
        assert_eq!(fs::read_to_string(&file).unwrap(), config);
        let [localhost, forwarded] = web::localhost_lines(web.port());
        assert_eq!(
            said_of_addresses(web),
            [
                localhost.as_str(),
                forwarded.as_str(),
                "c2 web:   https://flag.example",
                LISTED[0],
                LISTED[1],
                "c2 web:   https://other.example:8443",
                LISTED[0],
                LISTED[1],
                web::ADVICE_LINE,
            ]
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), config);

        // One flag alone leaves the other settings as the file has them.
        let web = started_on_flag_port(&package, short, &[transport, "none"]);
        assert_eq!(page_at(&web, "file.example"), OK);
        assert_eq!(page_at(&web, "flag.example"), WRONG_ADDRESS);
        web.stopped();
        assert_eq!(fs::read_to_string(&file).unwrap(), config);

        // The next run has no flag: the file's transport stops it, as
        // before the flags.
        let said = refusal(&refused(&package, &["web"], &config));
        assert_eq!(said, not_installed("tailscale"));

        // With no file, none is made, and the next run has the defaults.
        fs::remove_file(&file).unwrap();
        let web = started_on_flag_port(&package, short, &flags);
        assert_eq!(page_at(&web, "flag.example"), OK);
        web.stopped();
        assert!(!file.exists(), "a flag made a config.toml");
    }
    let plain = unhurried(&package, "");
    assert_eq!(page_at(&plain, "flag.example"), WRONG_ADDRESS);
    let [localhost, forwarded] = web::localhost_lines(plain.port());
    assert_eq!(
        said_of_addresses(plain),
        [localhost, forwarded, web::ADVICE_LINE.to_owned()]
    );
    package.isolation.assert_clean();
}

/// WCMD-09 (C18) and WREQ-06 (R10): an address that the transport reports is
/// served for that run only, beside the one the settings list. `c2 web`
/// names the transport and says that a third party can read the traffic and
/// that anyone can reach the address. What it reports that is no `https`
/// origin is not served, and is said to be so in a line that repeats nothing
/// of it. Nothing is written to `config.toml`, and the next run, with no
/// transport, refuses the address.
#[test]
fn wcmd_09_an_address_that_a_transport_reports_is_served_for_that_run_only() {
    if archive() {
        return;
    }
    let package = Package::new();
    let reported = package.isolation.home().join("transport");
    fs::write(&reported, "https://reported.example\nhttp://plain.example").unwrap();
    let mut command = unhurried_command(&package, &["web", "--transport", "mytunnel"]);
    command.env("CLIMON2_WEB_TRANSPORT", &reported);
    let listed = listing(&["https://listed.example".to_owned()]);
    let web = WebMonitor::start_on_free_port(&package.isolation, &command, |port| {
        web_config(port, &listed)
    })
    .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    let config = web_config(web.port(), &listed);
    for (host, status) in [
        ("reported.example", OK),
        ("listed.example", OK),
        ("plain.example", WRONG_ADDRESS),
    ] {
        assert_eq!(page_at(&web, host), status, "{host}");
    }
    let [localhost, forwarded] = web::localhost_lines(web.port());
    assert_eq!(
        said_of_addresses(web),
        [
            localhost.as_str(),
            forwarded.as_str(),
            "c2 web:   https://listed.example",
            LISTED[0],
            LISTED[1],
            "c2 web:   https://reported.example        transport mytunnel",
            REPORTED[0],
            REPORTED[1],
            "c2 web:   transport mytunnel: an address it reported is not an \"https://\" origin \
             and is not served",
            web::ADVICE_LINE,
        ]
    );
    let file = config_file(&package);
    assert_eq!(fs::read_to_string(&file).unwrap(), config);

    let web = unhurried(&package, &listed);
    assert_eq!(page_at(&web, "reported.example"), WRONG_ADDRESS);
    assert_eq!(page_at(&web, "listed.example"), OK);
    web.stopped();
    package.isolation.assert_clean();
}
